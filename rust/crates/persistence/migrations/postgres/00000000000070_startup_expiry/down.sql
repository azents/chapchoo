DROP INDEX conversation_model_one_pending_start;
CREATE UNIQUE INDEX conversation_model_one_pending_start ON conversation_model_starts(conversation_id)
    WHERE settlement IS NULL;
ALTER TABLE conversation_model_starts DROP COLUMN independent;

DROP INDEX conversation_startups_expiry;
ALTER TABLE conversation_startups DROP COLUMN native_admitted;
ALTER TABLE conversation_startups DROP COLUMN expires_at;
