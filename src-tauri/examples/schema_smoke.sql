CREATE TABLE "User" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "name" TEXT, "email" TEXT, "email_verified" DATETIME, "image" TEXT,
    "wechat_union_id" TEXT, "openid_web" TEXT, "openid_mini" TEXT,
    "password_hash" TEXT,
    "is_local" INTEGER NOT NULL DEFAULT 0,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at" DATETIME NOT NULL
);

CREATE TABLE "Account" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL,
    "type" TEXT NOT NULL, "provider" TEXT NOT NULL, "provider_account_id" TEXT NOT NULL,
    "refresh_token" TEXT, "access_token" TEXT, "expires_at" INTEGER,
    "token_type" TEXT, "scope" TEXT, "id_token" TEXT, "session_state" TEXT
);

CREATE TABLE "Session" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "session_token" TEXT NOT NULL,
    "user_id" TEXT NOT NULL,
    "expires" DATETIME NOT NULL
);

CREATE TABLE "VerificationToken" (
    "identifier" TEXT NOT NULL,
    "token" TEXT NOT NULL,
    "expires" DATETIME NOT NULL
);

CREATE TABLE "Contact" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL,
    "nickname" TEXT NOT NULL,
    "name" TEXT, "company" TEXT, "title" TEXT, "address" TEXT,
    "email" TEXT, "phone" TEXT, "wechat" TEXT,
    "importance" TEXT NOT NULL DEFAULT 'normal',
    "last_interaction_at" DATETIME,
    "keep_in_touch_cadence_days" INTEGER,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at" DATETIME NOT NULL,
    "deleted_at" TEXT,
    "avatar_storage_key" TEXT, "avatar_mime" TEXT,
    "avatar_width" INTEGER, "avatar_height" INTEGER, "avatar_alt_text" TEXT,
    FOREIGN KEY ("user_id") REFERENCES "User" ("id") ON DELETE CASCADE
);

CREATE TABLE "Tag" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL,
    "name" TEXT NOT NULL,
    "color" TEXT,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY ("user_id") REFERENCES "User" ("id") ON DELETE CASCADE
);

CREATE TABLE "ContactTag" (
    "user_id" TEXT NOT NULL,
    "contact_id" TEXT NOT NULL,
    "tag_id" TEXT NOT NULL,
    PRIMARY KEY ("contact_id", "tag_id"),
    FOREIGN KEY ("contact_id") REFERENCES "Contact" ("id") ON DELETE CASCADE,
    FOREIGN KEY ("tag_id") REFERENCES "Tag" ("id") ON DELETE CASCADE
);

CREATE TABLE "Event" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL, "contact_id" TEXT,
    "title" TEXT NOT NULL,
    "event_type" TEXT NOT NULL DEFAULT 'event',
    "start_at" DATETIME NOT NULL, "end_at" DATETIME,
    "location" TEXT,
    "notes" TEXT,
    "reminder_enabled" INTEGER NOT NULL DEFAULT 1,
    "reminder_at" DATETIME,
    "project_id" TEXT REFERENCES "Project"("id") ON DELETE SET NULL,
    "reminder_lead_minutes" INTEGER,
    "archived_at" TEXT,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at" DATETIME NOT NULL,
    FOREIGN KEY ("user_id") REFERENCES "User" ("id") ON DELETE CASCADE,
    FOREIGN KEY ("contact_id") REFERENCES "Contact" ("id") ON DELETE SET NULL
);

CREATE TABLE "Action" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL, "contact_id" TEXT,
    "parent_action_id" TEXT,
    "title" TEXT NOT NULL,
    "description" TEXT,
    "status" TEXT NOT NULL DEFAULT 'open',
    "priority" TEXT,
    "category" TEXT,
    "due_at" DATETIME,
    "completed_at" DATETIME,
    "project_id" TEXT REFERENCES "Project"("id") ON DELETE SET NULL,
    "archived_at" TEXT,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at" DATETIME NOT NULL,
    FOREIGN KEY ("user_id") REFERENCES "User" ("id") ON DELETE CASCADE,
    FOREIGN KEY ("contact_id") REFERENCES "Contact" ("id") ON DELETE SET NULL
);

CREATE TABLE "Interaction" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL, "contact_id" TEXT NOT NULL,
    "action_id" TEXT, "event_id" TEXT,
    "occurred_at" DATETIME NOT NULL,
    "channel" TEXT NOT NULL,
    "summary" TEXT NOT NULL,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY ("user_id") REFERENCES "User" ("id") ON DELETE CASCADE,
    FOREIGN KEY ("contact_id") REFERENCES "Contact" ("id") ON DELETE CASCADE
);

CREATE TABLE "Project" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL,
    "title" TEXT NOT NULL, "description" TEXT,
    "template" TEXT NOT NULL, "stage" TEXT NOT NULL,
    "start_at" DATETIME, "due_at" DATETIME, "completed_at" DATETIME,
    "archived_at" TEXT,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at" DATETIME NOT NULL,
    FOREIGN KEY ("user_id") REFERENCES "User" ("id") ON DELETE CASCADE
);

CREATE TABLE "Reminder" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL, "contact_id" TEXT NOT NULL,
    "kind" TEXT NOT NULL, "title" TEXT NOT NULL,
    "due_at" DATETIME, "dismissed_at" DATETIME,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY ("user_id") REFERENCES "User" ("id") ON DELETE CASCADE,
    FOREIGN KEY ("contact_id") REFERENCES "Contact" ("id") ON DELETE CASCADE
);

CREATE TABLE "Setting" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL,
    "key" TEXT NOT NULL,
    "value" TEXT,
    "updated_at" DATETIME NOT NULL,
    FOREIGN KEY ("user_id") REFERENCES "User" ("id") ON DELETE CASCADE
);

CREATE TABLE "PushSubscription" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL,
    "endpoint" TEXT NOT NULL,
    "p256dh" TEXT NOT NULL,
    "auth" TEXT NOT NULL,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY ("user_id") REFERENCES "User" ("id") ON DELETE CASCADE
);

-- ── LWW sync era columns (mirrors migration 20260705+ on the real schema).
-- This fixture is applied via execute_batch; appending ALTERs keeps the
-- CREATE TABLE blocks above readable while letting integration tests use the
-- columns the production queries now expect.
ALTER TABLE "Tag" ADD COLUMN "deleted_at" TEXT;
ALTER TABLE "Tag" ADD COLUMN "server_revision" INTEGER;
ALTER TABLE "Event" ADD COLUMN "deleted_at" TEXT;
ALTER TABLE "Event" ADD COLUMN "server_revision" INTEGER;
ALTER TABLE "Action" ADD COLUMN "deleted_at" TEXT;
ALTER TABLE "Action" ADD COLUMN "server_revision" INTEGER;
ALTER TABLE "Interaction" ADD COLUMN "deleted_at" TEXT;
ALTER TABLE "Interaction" ADD COLUMN "source" TEXT NOT NULL DEFAULT '';
ALTER TABLE "Interaction" ADD COLUMN "source_ref" TEXT;
ALTER TABLE "Interaction" ADD COLUMN "server_revision" INTEGER;
ALTER TABLE "Project" ADD COLUMN "deleted_at" TEXT;
ALTER TABLE "Project" ADD COLUMN "server_revision" INTEGER;
ALTER TABLE "Reminder" ADD COLUMN "deleted_at" TEXT;

-- Knowledge (collected links; original text lives as a desktop sidecar file)
CREATE TABLE "Knowledge" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL,
    "title" TEXT NOT NULL,
    "url" TEXT NOT NULL,
    "summary" TEXT NOT NULL DEFAULT '',
    "tags" TEXT NOT NULL DEFAULT '[]',
    "source" TEXT NOT NULL DEFAULT 'manual',
    "site_name" TEXT,
    "file_path" TEXT,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at" DATETIME NOT NULL,
    "deleted_at" TEXT
);

-- Note (markdown notes; the md editor + notes list tests need this)
CREATE TABLE "Note" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "user_id" TEXT NOT NULL,
    "title" TEXT,
    "body" TEXT,
    "imported_from" TEXT,
    "imported_at" DATETIME,
    "archived_at" TEXT,
    "created_at" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updated_at" DATETIME NOT NULL,
    "deleted_at" TEXT
);

