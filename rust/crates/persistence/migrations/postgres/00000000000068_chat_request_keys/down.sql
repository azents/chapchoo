LOCK TABLE conversation_messages,conversation_inputs IN SHARE ROW EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM conversation_input_request_keys k
        WHERE NOT EXISTS (
            SELECT 1 FROM conversation_inputs i
            WHERE i.conversation_id=k.conversation_id AND i.request_id=k.request_id
              AND (k.operation_id IS NULL OR i.id=k.operation_id)
            UNION ALL
            SELECT 1 FROM conversation_messages m
            WHERE m.conversation_id=k.conversation_id AND m.source_input_request_id=k.request_id
              AND (k.operation_id IS NULL OR m.source_input_id=k.operation_id)
        )
    ) THEN
        RAISE EXCEPTION 'Cannot discard request keys for removed conversation inputs';
    END IF;
END;
$$;

DROP TRIGGER require_chat_request_key ON conversation_inputs;
DROP FUNCTION require_chat_request_key();
DROP TABLE conversation_input_request_keys;
