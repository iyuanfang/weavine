-- Align knowledge timestamps with the codebase convention: ALL migration
-- columns are TEXT (AGENTS.md, sync v0.2.0b) so sqlx bindings stay &String.
-- The initial knowledge migration (20261130000001) used TIMESTAMPTZ, and the
-- handler binds now_str() text → INSERT failed with
-- "column created_at is of type timestamptz but expression is of type text".
--
-- Prod has zero knowledge rows at conversion time; to_char normalizes any
-- future/stray rows into the same ISO-8601 shape now_str() produces so
-- lexicographic cursor ordering stays correct.
ALTER TABLE knowledge
    ALTER COLUMN created_at TYPE TEXT
        USING to_char(created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"');
ALTER TABLE knowledge
    ALTER COLUMN updated_at TYPE TEXT
        USING to_char(updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"');
