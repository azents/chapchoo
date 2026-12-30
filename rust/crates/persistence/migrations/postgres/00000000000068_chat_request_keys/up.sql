-- Keep accepted request keys when their temporary queue rows are removed.
CREATE TABLE conversation_input_request_keys (
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL CHECK(length(request_id) BETWEEN 1 AND 128),
    operation_id UUID UNIQUE,
    PRIMARY KEY(conversation_id,request_id)
);

-- Freeze both legacy write paths across the historical scan and trigger install.
-- Completion appends the receipt before deleting its outgoing row.
LOCK TABLE conversation_messages,conversation_inputs IN SHARE ROW EXCLUSIVE MODE;

-- Before this migration a nonce could name several operations. Reserve it
-- without guessing which one was intended. Existing receipts are untouched.
WITH historical_keys AS (
    SELECT conversation_id,request_id,id AS operation_id FROM conversation_inputs
    UNION
    SELECT conversation_id,source_input_request_id,source_input_id
    FROM conversation_messages WHERE role='USER'
), counted AS (
    SELECT conversation_id,request_id,operation_id,
           count(*) OVER (PARTITION BY conversation_id,request_id) AS occupants
    FROM historical_keys
)
INSERT INTO conversation_input_request_keys(conversation_id,request_id,operation_id)
SELECT DISTINCT conversation_id,request_id,CASE WHEN occupants=1 THEN operation_id END
FROM counted;

-- A process that passed its startup check before the migration still has to
-- prove it participates in reservation at the point of admission.
CREATE FUNCTION require_chat_request_key() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM conversation_input_request_keys k
        WHERE k.conversation_id=NEW.conversation_id AND k.request_id=NEW.request_id
          AND k.operation_id=NEW.id
    ) THEN
        RAISE EXCEPTION 'Conversation input requires its request key';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER require_chat_request_key
BEFORE INSERT ON conversation_inputs FOR EACH ROW EXECUTE FUNCTION require_chat_request_key();
