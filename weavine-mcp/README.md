# weavine-mcp

MCP server (`stdio` JSON-RPC) wrapping weavine-server's REST API. Lets any
MCP client (Codex IDE/CLI, OpenCode, Claude Desktop) drive contacts,
events, actions, projects, and reminders through tool calls authenticated
by a long-lived `X-API-Key`.

## Quick start

```bash
# 1. Build the binary (release recommended for real use)
cargo build --release -p weavine-mcp
# → ./target/release/weavine-mcp

# 2. Bring up weavine-server (separate terminal)
DATABASE_URL=postgres://weavine:pass@127.0.0.1/weavine \
  cargo run --release -p weavine-server

# 3. Create an API key (one-time, plaintext shown only here):
curl -s -X POST http://127.0.0.1:8080/api/api_keys \
  -H "Authorization: Bearer <your-jwt>" \
  -H "Content-Type: application/json" \
  -d '{"name":"codex"}'
# → {"id":"...","key":"wvk_...","name":"codex",...}

# 4. Configure your MCP client (see ../../../.codex/config.toml or
#    ../../../.opencode/mcp.json) with WEAVINE_MCP_API_KEY=wvk_...

# 5. From the MCP client, the tools are now available as `weavine.*`
#    e.g. `weavine.list_contacts({"limit": 10})`.
```

## Local mounted-file index (desktop, no API key needed)

When the desktop SQLite index exists (`%APPDATA%/com.weavine.desktop/dev.db` on
Windows, `~/Library/Application Support/com.weavine.desktop/dev.db` on macOS,
with the `MountedFolder` table initialized by Weavine v1.9.1+), `weavine-mcp`
automatically exposes 4 extra tools — no cloud server and no `wvk_` API key
required. Set `WEAVINE_LOCAL_DB=/abs/path/to/weavine.db` to override the path
(or to enable the tools before the desktop app has initialized the index).

These tools call `weavine_lib::business::mounted_files` directly:

| Tool | Args | Behavior |
|------|------|----------|
| `mounted_list_folders` | — | Mounted folders + indexed `.md` count |
| `mounted_search` | `{query}` | Search title, tags and cached body (LIKE, max 200, newest first) |
| `mounted_read` | `{path}` | Read an indexed `.md` file; rejects paths outside mounted folders |
| `mounted_rescan` | — | Incremental mtime-based rescan of mounted folders; refreshes the index only |

**Files are never moved, renamed or rewritten.** `list/search/read` open the DB
read-only; `mounted_rescan` writes only `MountedFileIndex` / `MountedFolder`.
Tools are hidden entirely when no local index is available, so existing
deployments are unaffected.

## Tiers

| Tier     | Trigger env                  | Tools |
|----------|------------------------------|-------|
| Default  | (unset) or `WEAVINE_MCP_TIER=default` | 39 (contact, event, action, project, reminder, note, quick) |
| Full     | `WEAVINE_MCP_TIER=full`      | 57 (adds auth_jwt, diagnostic, tag, interaction, setting, search, sync) |
| +Local   | local index detected or `WEAVINE_LOCAL_DB` set | +4 (`mounted_*`, independent of tier/key) |

Tier selection is per-process: change the env var and restart the MCP
server.

## Auth model

Every authenticated request sends `X-API-Key: <wvk_…>` on every call.
The server hashes incoming keys with argon2 against the `api_key` table
and resolves the owning user (matches `extract_auth` in
`server/src/handlers/auth.rs`). Keys are formatted as `wvk_<54
base62>` characters. Only argon2 hashes are stored — plaintext is shown
exactly once at create time.

Public tools (auth_register / auth_login / auth_logout / Tier 2) omit
the header so a key can be created before authentication exists.

## Configuration

| Env var                 | Default                       | Notes |
|-------------------------|-------------------------------|-------|
| `WEAVINE_MCP_BASE_URL`  | `http://127.0.0.1:3000`       | weavine-server origin |
| `WEAVINE_MCP_API_KEY`   | (empty)                       | `wvk_…` key (`WV_MCP_KEY` alias). Omit for auth-only or local-only use. |
| `WEAVINE_MCP_TIER`      | `default`                     | `default` / `full` |
| `WEAVINE_MCP_TRANSPORT` | `stdio`                       | `stdio` / `http` |
| `WEAVINE_MCP_HTTP_BIND` | `127.0.0.1:3001`              | bind address in HTTP mode |
| `WEAVINE_LOCAL_DB`      | auto-detect desktop `dev.db`  | explicit path to `weavine.db`; enables `mounted_*` tools |
| `RUST_LOG`              | `info`                        | tracing-subscriber picks this up |

## Tools inventory

```
contact (Tier 1)        list / get / create / update / delete
event (Tier 1)          upcoming / list / get / create / update / delete
action (Tier 1)         list / get / create / update / delete
project (Tier 1)        list / get / create / update / delete /
                        list_project_contacts / add_project_contact /
                        remove_project_contact
reminder (Tier 1)       list / get / create / update / delete
note (Tier 1)           list / get / create / update / delete /
                        list_note_backlinks / list_note_entity_links
quick (Tier 1)          quick_parse

auth_jwt (Tier 2)       auth_register / auth_login / auth_logout
diagnostic (Tier 2)     diagnostic_user / diagnostic_startup
tag (Tier 2)            list / create / update / delete
interaction (Tier 2)    list / get / create / update / delete
setting (Tier 2)        list_settings / upsert_setting / delete_setting
search (Tier 2)         search
sync (Tier 2)           sync_manifest / sync_pull
mounted (Local)         list_folders / search / read / rescan
```

Tool return types are the underlying JSON bodies from weavine-server.

## Smoke test

`docs/superpowers/smoke/mcp-smoke.sh` exercises the server end-to-end:
creates an api key, lists it, then revokes it — proving the round trip
works through both MCP and REST.

## Architecture

- `src/main.rs`             — stdio transport, env-load + tracing
- `src/config.rs`           — env-driven Config + Tier enum
- `src/error.rs`            — McpError (incl. From → rmcp::Error mapping)
- `src/client.rs`           — reqwest + X-API-Key + retry + typed
                              `get_json` / `post_json` / `put_json`
                              wrappers; post_public / delete_with_body
                              for endpoints needing them
- `src/server.rs`           — manual call_tool dispatch + list_tools;
                              Tier 1 always-on, Tier 2 opt-in; `parse()`
                              rejects empty `*_id` / `id` / `*_ids` fields
- `src/tools/contact.rs`    — Tier 1 (5)
- `src/tools/event.rs`      — Tier 1 (6)
- `src/tools/action.rs`     — Tier 1 (5)
- `src/tools/project.rs`    — Tier 1 (8)
- `src/tools/reminder.rs`   — Tier 1 (5)
- `src/tools/note.rs`       — Tier 1 (7) — CRUD + backlinks + entity_links
- `src/tools/quick.rs`      — Tier 1 (1) — Ctrl+K-style free-form parse
- `src/tools/auth_jwt.rs`   — Tier 2 (3) — public
- `src/tools/diagnostic.rs` — Tier 2 (2)
- `src/tools/tag.rs`        — Tier 2 (4)
- `src/tools/interaction.rs`— Tier 2 (5)
- `src/tools/setting.rs`    — Tier 2 (3)
- `src/tools/search.rs`     — Tier 2 (1)
- `src/tools/sync.rs`       — Tier 2 (2)
- `src/tools/mounted_files.rs` — Local (4) — direct desktop SQLite via `weavine_lib`

All tool handlers carry `#[tracing::instrument(skip_all, fields(tool
= stringify!(name)))]`, so every MCP call shows up as a span named
after the handler.
