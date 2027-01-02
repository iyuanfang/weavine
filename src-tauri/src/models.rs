use serde::{Deserialize, Serialize};

// ──────────────────────────────────────────────
// Domain models
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub name: Option<String>,
    pub email: Option<String>,
    pub email_verified: Option<String>,
    pub image: Option<String>,
    pub password_hash: Option<String>,
    pub is_local: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalUser {
    pub id: String,
    pub name: Option<String>,
    pub email: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Contact {
    pub id: String,
    pub user_id: String,
    pub nickname: String,
    pub name: Option<String>,
    pub company: Option<String>,
    pub title: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub wechat: Option<String>,
    pub importance: String,
    pub last_interaction_at: String,
    pub keep_in_touch_cadence_days: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub deleted_at: Option<String>,
    #[cfg_attr(feature = "sqlx", sqlx(skip))]
    pub tags: Vec<Tag>,
    pub avatar_storage_key: Option<String>,
    pub avatar_mime: Option<String>,
    pub avatar_width: Option<i64>,
    pub avatar_height: Option<i64>,
    pub avatar_alt_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Tag {
    pub id: String,
    pub user_id: String,
    pub name: String,
    pub color: Option<String>,
    pub created_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Event {
    pub id: String,
    pub user_id: String,
    pub title: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub start_at: String,
    pub end_at: Option<String>,
    pub location: Option<String>,
    pub contact_id: Option<String>,
    pub project_id: Option<String>,
    pub reminder_lead_minutes: Option<i64>,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub deleted_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub contact_nickname: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub project_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Interaction {
    pub id: String,
    pub user_id: String,
    pub contact_id: Option<String>,
    pub action_id: Option<String>,
    pub event_id: Option<String>,
    pub occurred_at: String,
    pub channel: Option<String>,
    pub summary: String,
    #[serde(default = "default_interaction_source")]
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub source_ref: Option<String>,
    pub created_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub deleted_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub contact_nickname: Option<String>,
}

fn default_interaction_source() -> String {
    "manual".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Project {
    pub id: String,
    pub user_id: String,
    pub title: String,
    pub template: String,
    pub stage: String,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub completed_at: Option<String>,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Action {
    pub id: String,
    pub user_id: String,
    pub title: String,
    pub status: String,
    pub priority: i64,
    pub category: Option<String>,
    pub due_at: Option<String>,
    pub contact_id: Option<String>,
    pub project_id: Option<String>,
    pub completed_at: Option<String>,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub deleted_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub contact_nickname: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub project_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectContact {
    pub user_id: String,
    pub project_id: String,
    pub contact_id: String,
    pub role: Option<String>,
    pub added_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct EntityLink {
    pub id: String,
    pub user_id: String,
    pub from_type: String,
    pub from_id: String,
    pub to_type: String,
    pub to_id: String,
    pub relation_type: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Media {
    pub id: String,
    pub user_id: String,
    pub kind: String,
    pub owner_type: String,
    pub owner_id: String,
    pub mime: String,
    pub size_bytes: i64,
    pub storage_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectContactWithContact {
    pub contact: Contact,
    pub role: Option<String>,
    pub added_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReminderKind {
    Time,
    Cadence,
}

impl Default for ReminderKind {
    fn default() -> Self {
        Self::Time
    }
}

impl std::fmt::Display for ReminderKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Time => write!(f, "time"),
            Self::Cadence => write!(f, "cadence"),
        }
    }
}

impl std::str::FromStr for ReminderKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "time" => Ok(Self::Time),
            "cadence" => Ok(Self::Cadence),
            _ => Err(format!("invalid ReminderKind: {s}")),
        }
    }
}

#[cfg(feature = "sqlx")]
impl sqlx::Type<sqlx::Postgres> for ReminderKind {
    fn type_info() -> sqlx::postgres::PgTypeInfo {
        <&str as sqlx::Type<sqlx::Postgres>>::type_info()
    }
    fn compatible(ty: &sqlx::postgres::PgTypeInfo) -> bool {
        <&str as sqlx::Type<sqlx::Postgres>>::compatible(ty)
    }
}

#[cfg(feature = "sqlx")]
impl sqlx::Encode<'_, sqlx::Postgres> for ReminderKind {
    fn encode_by_ref(
        &self,
        buf: &mut sqlx::postgres::PgArgumentBuffer,
    ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
        let s = self.to_string();
        <&str as sqlx::Encode<sqlx::Postgres>>::encode_by_ref(&s.as_str(), buf)
    }
}

#[cfg(feature = "sqlx")]
impl sqlx::Decode<'_, sqlx::Postgres> for ReminderKind {
    fn decode(value: sqlx::postgres::PgValueRef<'_>) -> Result<Self, sqlx::error::BoxDynError> {
        let s = <&str as sqlx::Decode<sqlx::Postgres>>::decode(value)?;
        s.parse().map_err(|e: String| -> sqlx::error::BoxDynError { e.into() })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Reminder {
    pub id: String,
    pub user_id: String,
    pub contact_id: Option<String>,
    pub event_id: Option<String>,
    pub trigger_at: String,
    pub kind: ReminderKind,
    pub dispatched: bool,
    pub dismissed: bool,
    pub invitation_token: Option<String>,
    pub created_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub deleted_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub contact_nickname: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Setting {
    pub id: String,
    pub user_id: String,
    pub key: String,
    pub value: String,
    pub updated_at: String,
}

// ──────────────────────────────────────────────
// Query DTOs
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListContactsParams {
    pub user_id: String,
    pub tag_id: Option<String>,
    pub search: Option<String>,
    pub importance: Option<String>,
    #[serde(default = "default_contact_sort")]
    pub sort_by: String,
    #[serde(default = "default_contact_limit")]
    pub limit: i64,
    pub cursor: Option<String>,
}

pub const CONTACT_SORT_WHITELIST: &[(&str, &str)] = &[
    ("last_interaction_at", "last_interaction_at DESC NULLS LAST, created_at DESC, id ASC"),
    ("created_at",         "created_at DESC, id ASC"),
    ("nickname",           "nickname COLLATE NOCASE ASC, id ASC"),
];

pub const DEFAULT_CONTACT_SORT: &str = "last_interaction_at";
pub const DEFAULT_CONTACT_LIMIT: i64 = 20;
pub const MAX_CONTACT_LIMIT: i64 = 200;

fn default_contact_sort() -> String {
    DEFAULT_CONTACT_SORT.to_string()
}

fn default_contact_limit() -> i64 {
    DEFAULT_CONTACT_LIMIT
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateContactInput {
    pub user_id: String,
    pub nickname: String,
    pub name: Option<String>,
    pub company: Option<String>,
    pub title: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub wechat: Option<String>,
    pub importance: Option<String>,
    pub tag_ids: Option<Vec<String>>,
    /// Optional override for the keep-in-touch cadence (days). `None` or `0`
    /// falls back to the importance-derived default (high=30, medium=90, low=180).
    pub keep_in_touch_cadence_days: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateContactInput {
    #[serde(default)]
    pub id: String,
    pub nickname: Option<String>,
    pub name: Option<String>,
    pub company: Option<String>,
    pub title: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub wechat: Option<String>,
    pub importance: Option<String>,
    pub tag_ids: Option<Vec<String>>,
    /// Sentiment is "set to this value": `None` = leave unchanged,
    /// `Some(0)` = clear the override (use importance default), `Some(n>0)` =
    /// set the cadence override to `n` days.
    pub keep_in_touch_cadence_days: Option<i64>,
}

// ──────────────────────────────────────────────
// Search
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResults {
    pub contacts: Vec<Contact>,
    pub interactions: Vec<Interaction>,
    pub events: Vec<Event>,
    pub actions: Vec<Action>,
    pub projects: Vec<Project>,
    pub notes: Vec<Note>,
    /// 收藏链接（知识库里的 URL 条目）
    #[serde(default)]
    pub knowledge: Vec<Knowledge>,
    /// 挂载文件夹里匹配的本地文件（桌面专属；web 端始终为空）
    #[serde(default)]
    pub mounted_files: Vec<IndexedFile>,
}

// ──────────────────────────────────────────────
// Action inputs
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateActionInput {
    pub user_id: String,
    pub title: String,
    pub status: Option<String>,
    pub priority: Option<i64>,
    pub category: Option<String>,
    pub due_at: Option<String>,
    pub contact_id: Option<String>,
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateActionInput {
    #[serde(default)]
    pub id: String,
    pub title: Option<String>,
    pub status: Option<String>,
    pub priority: Option<i64>,
    pub category: Option<String>,
    pub due_at: Option<String>,
    pub contact_id: Option<String>,
    pub project_id: Option<String>,
    pub completed_at: Option<String>,
    pub archived_at: Option<String>,
}

// ──────────────────────────────────────────────
// Event inputs
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateEventInput {
    pub user_id: String,
    pub title: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub start_at: String,
    pub end_at: Option<String>,
    pub location: Option<String>,
    pub contact_id: Option<String>,
    pub project_id: Option<String>,
    pub reminder_lead_minutes: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateEventInput {
    #[serde(default)]
    pub id: String,
    pub title: Option<String>,
    #[serde(rename = "type")]
    pub event_type: Option<String>,
    pub start_at: Option<String>,
    pub end_at: Option<String>,
    pub location: Option<String>,
    pub contact_id: Option<String>,
    pub project_id: Option<String>,
    pub reminder_lead_minutes: Option<i64>,
    pub archived_at: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

// ──────────────────────────────────────────────
// Interaction inputs
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateInteractionInput {
    pub user_id: String,
    pub contact_id: Option<String>,
    pub action_id: Option<String>,
    pub event_id: Option<String>,
    pub occurred_at: String,
    pub channel: Option<String>,
    pub summary: String,
    #[serde(default = "default_interaction_source")]
    pub source: String,
    #[serde(default)]
    pub source_ref: Option<String>,
}

impl Default for CreateInteractionInput {
    fn default() -> Self {
        Self {
            user_id: String::new(),
            contact_id: None,
            action_id: None,
            event_id: None,
            occurred_at: String::new(),
            channel: None,
            summary: String::new(),
            source: default_interaction_source(),
            source_ref: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInteractionInput {
    #[serde(default)]
    pub id: String,
    pub contact_id: Option<String>,
    pub action_id: Option<String>,
    pub event_id: Option<String>,
    pub occurred_at: Option<String>,
    pub channel: Option<String>,
    pub summary: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub source_ref: Option<String>,
}

// ──────────────────────────────────────────────
// Project inputs
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateProjectInput {
    pub user_id: String,
    pub title: String,
    pub template: String,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProjectInput {
    #[serde(default)]
    pub id: String,
    pub title: Option<String>,
    pub stage: Option<String>,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub completed_at: Option<String>,
    pub archived_at: Option<String>,
}

// ──────────────────────────────────────────────
// Reminder inputs
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateReminderInput {
    pub user_id: String,
    pub contact_id: Option<String>,
    pub event_id: Option<String>,
    pub trigger_at: String,
    pub kind: Option<ReminderKind>,
    pub invitation_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateReminderInput {
    #[serde(default)]
    pub id: String,
    pub trigger_at: Option<String>,
    pub kind: Option<ReminderKind>,
    pub dispatched: Option<bool>,
    pub dismissed: Option<bool>,
}

// ──────────────────────────────────────────────
// Tag inputs
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTagInput {
    pub user_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateTagInput {
    #[serde(default)]
    pub id: String,
    pub name: Option<String>,
}

// ──────────────────────────────────────────────
// Notes
// ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Note {
    pub id: String,
    pub user_id: String,
    pub title: String,
    pub body: String,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub deleted_at: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub imported_from: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub imported_at: Option<String>,
    /// 这条笔记取代的旧笔记（更正链）。旧笔记会被写入 `superseded_at`。
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub supersedes_id: Option<String>,
    /// 被更新的时间；非空表示这条已过时（应跟随 `superseded_by` 找新版本）。
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub superseded_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct NoteEntity {
    pub id: String,
    pub note_id: String,
    pub user_id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteEntityLink {
    pub entity_type: String,
    pub entity_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CreateNoteInput {
    #[serde(default)]
    pub user_id: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub entity_links: Vec<NoteEntityLink>,
    /// 这条笔记取代的旧笔记 id（更正链）。
    #[serde(default)]
    pub supersedes_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UpdateNoteInput {
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub id: String,
    pub title: Option<String>,
    pub body: Option<String>,
    #[serde(default)]
    pub entity_links: Option<Vec<NoteEntityLink>>,
    #[serde(default)]
    pub supersedes_id: Option<String>,
}

// ──────────────────────────────────────────────
// Local knowledge base (collected links + downloaded original text)
// ──────────────────────────────────────────────

/// One collected link.
///
/// `tags` is a JSON-encoded `String[]` so tags travel with the row in the
/// normal LWW sync (no junction table). `file_path` is desktop-only: it points
/// at `<app_data_dir>/knowledge/<id>.md`, never leaves the device and is
/// excluded from sync pushes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "sqlx", derive(sqlx::FromRow))]
pub struct Knowledge {
    pub id: String,
    pub user_id: String,
    pub title: String,
    pub url: String,
    pub summary: String,
    pub tags: String,
    pub source: String,
    pub site_name: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub deleted_at: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(skip))]
    pub file_path: Option<String>,
    /// 这条收藏取代的旧条目（更正链）。
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub supersedes_id: Option<String>,
    /// 被更新的时间；非空表示这条已过时。
    #[serde(default)]
    #[cfg_attr(feature = "sqlx", sqlx(default))]
    pub superseded_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CreateKnowledgeInput {
    #[serde(default)]
    pub user_id: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default = "default_knowledge_source")]
    pub source: String,
    #[serde(default)]
    pub site_name: Option<String>,
    /// Desktop-only: save the fetched original text next to the row.
    #[serde(default)]
    pub save_file: bool,
    #[serde(default)]
    pub text: Option<String>,
    /// 这条收藏取代的旧条目 id（更正链）。
    #[serde(default)]
    pub supersedes_id: Option<String>,
}

fn default_knowledge_source() -> String {
    "manual".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UpdateKnowledgeInput {
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub id: String,
    pub title: Option<String>,
    pub url: Option<String>,
    pub summary: Option<String>,
    pub tags: Option<Vec<String>>,
    pub site_name: Option<String>,
    /// 这条收藏取代的旧条目 id（更正链）。
    #[serde(default)]
    pub supersedes_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListKnowledgeInput {
    #[serde(default)]
    pub user_id: String,
    pub cursor: Option<String>,
    pub query: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetKnowledgeInput {
    #[serde(default)]
    pub user_id: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteKnowledgeInput {
    #[serde(default)]
    pub user_id: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchKnowledgeInput {
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchedKnowledge {
    pub title: String,
    pub summary: String,
    pub site_name: Option<String>,
    pub text: String,
}

/// One-shot handoff from the Android share sheet (Kotlin writes the JSON file).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeSharePayload {
    pub url: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListNotesInput {
    #[serde(default)]
    pub user_id: String,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetNoteInput {
    #[serde(default)]
    pub user_id: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteSuccessorsInput {
    #[serde(default)]
    pub user_id: String,
    pub note_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteNoteInput {
    #[serde(default)]
    pub user_id: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListNoteBacklinksInput {
    #[serde(default)]
    pub user_id: String,
    pub entity_type: String,
    pub entity_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListNoteEntitiesInput {
    #[serde(default)]
    pub user_id: String,
    pub note_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityGraphInput {
    #[serde(default)]
    pub user_id: String,
    pub entity_type: String,
    pub entity_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesGraphInput {
    #[serde(default)]
    pub user_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteBacklink {
    pub note_id: String,
    pub note_title: String,
    pub snippet: String,
    pub updated_at: String,
}

// ── 挂载文件夹索引（桌面专属，不进同步）────────────────────────────────
// 文件不动位置，织遇只建索引：文件是唯一事实源，DB 只存元数据 + 搜索缓存。

#[derive(serde::Serialize, Clone)]
pub struct MountedFolderInfo {
    pub path: String,
    pub added_at: String,
    pub last_scan_at: Option<String>,
    pub file_count: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct IndexedFile {
    pub path: String,
    pub folder_path: String,
    pub title: String,
    pub tags: String,
    pub mtime_ms: i64,
    pub size_bytes: i64,
    pub missing: bool,
}

// ──────────────────────────────────────────────
// 知识库 Hub（笔记 + 收藏链接 + 挂载文件 的统一视图）
// ──────────────────────────────────────────────

/// 知识库 hub 的一条混合条目。
/// `kind`: `"note"`（手写笔记） | `"link"`（收藏的链接） | `"file"`（挂载的本地 md）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HubItem {
    pub kind: String,
    /// note id / knowledge id / 挂载文件的绝对路径
    pub id: String,
    pub title: String,
    pub snippet: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// 文件节点：相对挂载文件夹的路径；链接：站点名
    #[serde(default)]
    pub subtitle: Option<String>,
    pub updated_at: String,
    /// 被更新的时间；非空表示这条已过时，应跟随 supersedes_id 找新版本。
    #[serde(default)]
    pub superseded_at: Option<String>,
    #[serde(default)]
    pub supersedes_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HubListInput {
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub query: Option<String>,
    /// 只取某一类："note" | "link" | "file"；None = 全部三类。
    #[serde(default)]
    pub kind: Option<String>,
    /// 分页：每页条数（默认 50）与偏移。
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolveMountedLinkInput {
    #[serde(default)]
    pub user_id: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MountedFileBacklinksInput {
    #[serde(default)]
    pub user_id: String,
    pub path: String,
}
