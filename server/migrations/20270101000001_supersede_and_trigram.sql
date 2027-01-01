-- Correction chain (supersede) + trigram support for hybrid retrieval.
--
-- 1. `supersedes_id` / `superseded_at`
--    A newer row points at the row it replaces; the old row is stamped with
--    `superseded_at`. Retrieval can then mark outdated records and point the
--    reader at the correction — in GBrain's benchmark this single mechanism
--    moved a 36-task memory evaluation from 50% to 94.4%.
--
-- 2. pg_trgm
--    Chinese text has no word boundaries, so Postgres' default parser treats a
--    whole sentence as ONE token and tsvector/tsquery become useless for CJK.
--    Trigram similarity is character-based and works for Chinese and latin.
--    Installing an extension needs superuser, so this is best-effort: the
--    retrieval layer checks `pg_extension` and falls back to ILIKE.

ALTER TABLE note ADD COLUMN IF NOT EXISTS supersedes_id TEXT;
ALTER TABLE note ADD COLUMN IF NOT EXISTS superseded_at TEXT;
ALTER TABLE knowledge ADD COLUMN IF NOT EXISTS supersedes_id TEXT;
ALTER TABLE knowledge ADD COLUMN IF NOT EXISTS superseded_at TEXT;

CREATE INDEX IF NOT EXISTS ix_note_supersedes_id ON note (supersedes_id) WHERE supersedes_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_knowledge_supersedes_id ON knowledge (supersedes_id) WHERE supersedes_id IS NOT NULL;

DO $$
BEGIN
    CREATE EXTENSION IF NOT EXISTS pg_trgm;
EXCEPTION WHEN insufficient_privilege THEN
    RAISE NOTICE 'pg_trgm not installed (needs superuser); hybrid retrieval falls back to ILIKE';
END
$$;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_trgm') THEN
        CREATE INDEX IF NOT EXISTS ix_note_title_trgm ON note USING gin (title gin_trgm_ops);
        CREATE INDEX IF NOT EXISTS ix_knowledge_title_trgm ON knowledge USING gin (title gin_trgm_ops);
    END IF;
END
$$;