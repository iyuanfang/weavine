use axum::{
    http::{header::CACHE_CONTROL, HeaderValue, Request},
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, patch, post, put},
    Extension, Router,
};
use handlers::storage::{serve_file, LocalFsStorage, Storage};
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use tower_http::{
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};

mod api_key_crypto;
mod auth_keys;
mod auto_log_server;
mod business;
mod email;
mod handlers;
mod keep_in_touch_server;
mod extract;
mod llm;
mod rate_limit;
mod reminder_dispatcher;

const CHANGE_LOG_TTL_DAYS: i64 = 90;
const CHANGE_LOG_PRUNE_INTERVAL_SECS: u64 = 3600;

/// Archived (and tombstoned) rows older than this are hard-deleted and the
/// delete syncs out. Overridable per user via the `archive_retention_days`
/// setting (`0` = keep archived rows forever). See handlers::archive_purge.
const ARCHIVE_RETENTION_DAYS: i64 = 30;
const ARCHIVE_PURGE_INTERVAL_SECS: u64 = 6 * 3600;

/// Avatar/attachment uploads are real photos, not thumbnails: a modern phone
/// JPEG is 3-8 MB. Axum's default body limit is 2 MB, so without an explicit
/// limit here every large avatar upload fails with 413 before the handler even
/// runs.
const MEDIA_BODY_LIMIT_BYTES: usize = 20 * 1024 * 1024;

#[tokio::main]
async fn main() {
    let migrate_only = std::env::var("MIGRATE_ONLY").is_ok() || std::env::args().any(|a| a == "--migrate-only");

    let db_url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL must be set (postgres://weavine:pass@127.0.0.1/weavine)");
    let pool = PgPool::connect(&db_url)
        .await
        .expect("failed to connect to Postgres");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("failed to run migrations");

    if migrate_only {
        println!("Migrations complete. Exiting (MIGRATE_ONLY mode).");
        return;
    }

    let pool = Arc::new(pool);

    let storage_root = std::env::var("MEDIA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            std::path::PathBuf::from(std::env::var("WEAVINE_DATA_DIR").unwrap_or_else(|_| "/var/lib/weavine".into()))
                .join("media")
        });
    tokio::fs::create_dir_all(&storage_root).await.expect("create media dir");
    let storage: Arc<dyn Storage> = Arc::new(LocalFsStorage::new(storage_root));

    spawn_change_log_pruner(pool.clone());
    spawn_archive_purger(pool.clone());
    keep_in_touch_server::spawn_keep_in_touch_scheduler(pool.clone());
    reminder_dispatcher::spawn_reminder_dispatcher(pool.clone());

    // Initialize JWT keys from PEM files (RS256)
    handlers::JWT_KEYS
        .set(auth_keys::Keys::from_env().expect("Failed to load JWT keys from PEM files"))
        .expect("JWT_KEYS already initialized");
    // Shared service key for the zero-friction OCR/STT endpoints (WV_SERVICE_KEY).
    handlers::auth::init_service_key();
    // Email sender (defaults to log; SMTP if `smtp` feature + env vars set).
    email::init_sender();
    // In-process rate limiter for password-reset endpoints.
    handlers::auth::init_password_reset_rate_limiter();
    handlers::auth::init_ocr_voice_rate_limiter();

    // Media gets its own router purely to carry a body limit — axum's
    // DefaultBodyLimit is per-route, and the 2 MB default rejects a
    // phone-camera avatar before the handler sees it.
    let media = Router::new()
        .route("/api/media", post(handlers::media::upload).get(handlers::media::list_by_owner))
        .route("/api/media/:id", get(handlers::media::get_by_id).delete(handlers::media::delete))
        .route("/api/media/:id/blob", get(handlers::media::get_blob))
        .layer(axum::extract::DefaultBodyLimit::max(MEDIA_BODY_LIMIT_BYTES));

    let api = Router::new()
        .route("/api/health", get(|| async { "OK" }))
        // Auth
        .route("/api/auth/register", post(handlers::auth::register))
        .route("/api/auth/login", post(handlers::auth::login))
        .route("/api/auth/refresh", post(handlers::auth::refresh))
        .route("/api/auth/logout", post(handlers::auth::logout))
        .route("/api/auth/me", get(handlers::auth::me))
        .route("/api/auth/forgot-password", post(handlers::auth::forgot_password))
        .route("/api/auth/reset-password", post(handlers::auth::reset_password))
        // Activation tracking (anonymous, no auth required)
        .route("/api/activation/ping", post(handlers::activation::ping))
        // Diagnostic
        .route("/api/diagnostic/user", get(handlers::diagnostic::user))
        .route("/api/diagnostic/startup", get(handlers::diagnostic::startup))
        // Contacts
        .route("/api/contacts", get(handlers::contact::list).post(handlers::contact::create))
        .route("/api/contacts/:id", get(handlers::contact::get).put(handlers::contact::update).delete(handlers::contact::delete))
        .route("/api/notes", get(handlers::note::list).post(handlers::note::create))
        .route("/api/notes/backlinks", get(handlers::note::list_backlinks))
        .route("/api/notes/:id", get(handlers::note::get).put(handlers::note::update).delete(handlers::note::delete))
        .route("/api/notes/:id/entities", get(handlers::note::list_entity_links))
        .route("/api/notes/:id/successors", get(handlers::note::list_successors))
        // Local knowledge base (collected links; original text stays on device)
        .route("/api/knowledge", get(handlers::knowledge::list).post(handlers::knowledge::create))
        .route("/api/knowledge/extract", post(handlers::knowledge::extract))
        .route("/api/knowledge/:id", get(handlers::knowledge::get).put(handlers::knowledge::update).delete(handlers::knowledge::delete))
        // 知识库 hub：笔记 + 收藏链接 混合列表（web 端；桌面端另有挂载文件）
        .route("/api/hub", get(handlers::knowledge::hub))
        .route("/api/entities/:entity_type/:entity_id/graph", get(handlers::graph::entity_graph))
        .route("/api/graph/notes", get(handlers::graph::notes_graph))
        // Sharing (per-item links + anonymous event RSVP; public page at /s/:token)
        .route("/api/share", post(handlers::share::create))
        .route("/api/share/:token", delete(handlers::share::revoke).put(handlers::share::refresh))
        .route("/api/share/:token/meta", get(handlers::share::owner_meta))
        .route("/api/public/share/:token", get(handlers::share::public_get))
        .route("/api/public/share/:token/rsvp", post(handlers::share::public_rsvp))
        .route("/s/:token", get(handlers::share::public_page))
        // Events
        .route("/api/events/upcoming", get(handlers::event::upcoming))
        .route("/api/events", get(handlers::event::list).post(handlers::event::create))
        .route("/api/events/:id", get(handlers::event::get).put(handlers::event::update).delete(handlers::event::delete))
        .route("/api/events/:id/participants", get(handlers::event::list_participants).post(handlers::event::add_participant))
        .route("/api/events/:id/participants/:cid", patch(handlers::event::set_participant_role).delete(handlers::event::remove_participant))
        // Actions
        .route("/api/actions", get(handlers::action::list).post(handlers::action::create))
        .route("/api/actions/:id", get(handlers::action::get).put(handlers::action::update).delete(handlers::action::delete))
        // Projects
        .route("/api/projects", get(handlers::project::list).post(handlers::project::create))
        .route("/api/projects/stages", get(handlers::project::stages))
        .route("/api/projects/:id", get(handlers::project::get).put(handlers::project::update).delete(handlers::project::delete))
        .route("/api/projects/:id/contacts", get(handlers::project_contact::list).post(handlers::project_contact::add))
        .route("/api/projects/:id/contacts/:contact_id", delete(handlers::project_contact::remove))
        // Interactions
        .route("/api/interactions", get(handlers::interaction::list).post(handlers::interaction::create))
        .route("/api/interactions/:id", get(handlers::interaction::get).put(handlers::interaction::update).delete(handlers::interaction::delete))
        // Reminders
        .route("/api/reminders", get(handlers::reminder::list).post(handlers::reminder::create))
        .route("/api/reminders/:id", get(handlers::reminder::get).put(handlers::reminder::update).delete(handlers::reminder::delete))
        .route("/api/reminders/:id/dismiss", post(handlers::reminder::dismiss))
        // Tags
        .route("/api/tags", get(handlers::tag::list).post(handlers::tag::create))
        .route("/api/tags/:id", put(handlers::tag::update).delete(handlers::tag::delete))
        // Archive
        .route("/api/archive/summary", get(handlers::archive::archive_summary))
        .route("/api/archive/counts", get(handlers::archive::archive_counts))
        .route("/api/archive/list", get(handlers::archive::archive_list))
        .route("/api/archive/unarchive-one", post(handlers::archive::unarchive_one))
        .route("/api/archive/bulk-unarchive", post(handlers::archive::bulk_unarchive))
        .route("/api/archive/sweep", post(handlers::archive::sweep))
        // Settings
        .route("/api/settings/upsert", post(handlers::setting::upsert))
        .route("/api/settings", get(handlers::setting::list).delete(handlers::setting::delete))
        // Search
        .route("/api/search", get(handlers::search::query))
        .route("/api/api_keys", get(handlers::api_key::list).post(handlers::api_key::create))
        .route("/api/api_keys/:id", delete(handlers::api_key::revoke))
        .route("/api/api_keys/:id/plaintext", get(handlers::api_key::reveal))
        // Sync
        .route("/api/sync/manifest", post(handlers::sync::manifest))
        .route("/api/sync/push", post(handlers::sync::push))
        .route("/api/sync/pull", post(handlers::sync::pull))
        // First-sync / recovery bootstrap: current state per table, so a
        // device with no usable cursor does not replay the whole changelog.
        .route("/api/sync/snapshot", post(handlers::sync::snapshot))
        // Quick capture (Ctrl+K parser)
        .route("/api/quick/parse", post(handlers::quick::parse))
        .merge(media)
        .layer(SetResponseHeaderLayer::if_not_present(
            CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ));

    let files = Router::new().route("/files/*key", get(serve_file));

    let mut app = api.merge(files);

    #[cfg(feature = "ocr")]
    {
        app = app.merge(
            Router::new()
                .route("/api/cards/extract", post(handlers::ocr::extract_card))
                .layer(axum::extract::DefaultBodyLimit::max(20 * 1024 * 1024))
                .layer(tower_http::timeout::TimeoutLayer::new(Duration::from_secs(60))),
        );
    }

    #[cfg(feature = "stt")]
    {
        app = app.merge(Router::new().route("/api/voice/recognize", post(handlers::voice::recognize)));
    }

    let app = app
        // SPA fallback
        .fallback_service({
            let spa_dir =
                std::env::var("WEAVINE_SPA_DIR").unwrap_or_else(|_| "../apps/web-spa/dist".into());
            ServeDir::new(&spa_dir)
                .fallback(ServeFile::new(format!("{}/index.html", spa_dir.trim_end_matches('/'))))
        })
        .layer(axum::middleware::from_fn(log_requests))
        .layer(CorsLayer::permissive())
        .layer(Extension(storage))
        .with_state(pool);

    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".into());
    let addr = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    println!("weavine-server listening on http://{addr}");
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>())
        .await
        .unwrap();
}

fn spawn_change_log_pruner(pool: Arc<PgPool>) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        run_prune(&pool).await;
        let mut ticker = tokio::time::interval(Duration::from_secs(CHANGE_LOG_PRUNE_INTERVAL_SECS));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            run_prune(&pool).await;
        }
    });
}

async fn run_prune(pool: &PgPool) {
    match handlers::sync::prune_change_log(pool, CHANGE_LOG_TTL_DAYS).await {
        Ok(n) if n > 0 => println!("[sync-prune] deleted {n} change_log rows older than {CHANGE_LOG_TTL_DAYS} days"),
        Err(e) => eprintln!("[sync-prune] error: {e}"),
        Ok(_) => {}
    }
}

/// Archived rows never leave the tables on their own, and each one also keeps
/// a change-log entry alive. Sweep them out on a timer (the delete propagates
/// to every device through the sync trigger).
fn spawn_archive_purger(pool: Arc<PgPool>) {
    tokio::spawn(async move {
        // Start well after boot: the pruner and reminder dispatcher are
        // already doing work, and this sweep is never urgent.
        tokio::time::sleep(Duration::from_secs(600)).await;
        run_archive_purge(&pool).await;
        let mut ticker = tokio::time::interval(Duration::from_secs(ARCHIVE_PURGE_INTERVAL_SECS));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            run_archive_purge(&pool).await;
        }
    });
}

async fn run_archive_purge(pool: &PgPool) {
    match handlers::archive_purge::purge_archived_rows(pool, ARCHIVE_RETENTION_DAYS).await {
        Ok(0) => {}
        Ok(n) => println!("[archive-purge] deleted {n} archived row(s) older than {ARCHIVE_RETENTION_DAYS} days"),
        Err(e) => eprintln!("[archive-purge] error: {e}"),
    }
}

/// Longest request URI echoed into the log. See `truncate_for_log`.
const LOG_URI_MAX_CHARS: usize = 256;

/// Clamp request-controlled text before it reaches the log, on a char boundary.
///
/// The request line (and the `*key` segment of `/files/*`) is attacker-supplied
/// and arrives *before* any auth, so writing a log line is one of the few things
/// an anonymous caller can make the server do. hyper accepts a request line in
/// the hundreds of kilobytes, so every byte of query string becomes a byte of
/// stderr — free amplification against the disk. 256 chars keeps every real
/// route+query readable while bounding a line to a few hundred bytes.
pub fn truncate_for_log(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Log every incoming request (method + path) BEFORE auth runs, so we can
/// see requests that fail with 401 at the auth layer (which never reach the
/// handler-level logs in media.rs / storage.rs). The URI is clamped — see
/// `truncate_for_log`.
async fn log_requests(req: Request<axum::body::Body>, next: Next) -> Response {
    let method = req.method().clone();
    let target = req.uri().to_string();
    let target = truncate_for_log(&target, LOG_URI_MAX_CHARS);
    eprintln!("[req] {method} {target}");
    next.run(req).await
}
