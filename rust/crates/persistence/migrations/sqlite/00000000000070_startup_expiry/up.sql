-- The original admission owns the generation's deadline, including legacy rows.
ALTER TABLE conversation_startups ADD COLUMN expires_at BIGINT GENERATED ALWAYS AS (admitted_at + 300000) VIRTUAL;
CREATE INDEX conversation_startups_expiry ON conversation_startups(expires_at, operation_id) WHERE preparation_state = 'POSSIBLE';
-- Treat older writers and retained possibilities conservatively.
ALTER TABLE conversation_startups ADD COLUMN native_admitted BOOLEAN NOT NULL DEFAULT TRUE CHECK(native_admitted IN (TRUE,FALSE));

-- Independent commands retain an immutable launch snapshot per operation.
ALTER TABLE conversation_model_starts ADD COLUMN independent BOOLEAN NOT NULL DEFAULT FALSE CHECK (independent IN (TRUE,FALSE));
DROP INDEX conversation_model_one_pending_start;
CREATE UNIQUE INDEX conversation_model_one_pending_start ON conversation_model_starts(conversation_id)
    WHERE settlement IS NULL AND independent = FALSE;
