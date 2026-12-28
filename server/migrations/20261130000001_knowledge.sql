-- Local knowledge base rows (collected links). The archived original text is
-- client-only and intentionally has no column here.
CREATE TABLE IF NOT EXISTS knowledge (
    id              TEXT PRIMARY KEY DEFAULT gen_random_uuid()::TEXT,
    user_id         TEXT NOT NULL REFERENCES user_account(id) ON DELETE CASCADE,
    title           TEXT NOT NULL,
    url             TEXT NOT NULL,
    summary         TEXT NOT NULL DEFAULT '',
    tags            TEXT NOT NULL DEFAULT '[]',
    source          TEXT NOT NULL DEFAULT 'manual',
    site_name       TEXT,
    server_revision BIGINT NOT NULL DEFAULT nextval('server_revision_seq'),
    deleted_at      TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_knowledge_user_updated ON knowledge (user_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS ix_knowledge_user_url    ON knowledge (user_id, url);
CREATE INDEX IF NOT EXISTS ix_knowledge_rev         ON knowledge (user_id, server_revision);

DROP TRIGGER IF EXISTS knowledge_sync ON knowledge;
CREATE TRIGGER knowledge_sync
BEFORE INSERT OR UPDATE OR DELETE ON knowledge
FOR EACH ROW EXECUTE FUNCTION sync_log_change();
