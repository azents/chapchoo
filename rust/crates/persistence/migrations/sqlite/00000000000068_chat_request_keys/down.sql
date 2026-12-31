CREATE TEMP TABLE chat_request_key_downgrade (safe INTEGER NOT NULL CHECK(safe=1));
INSERT INTO chat_request_key_downgrade
SELECT NOT EXISTS (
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
);
DROP TABLE chat_request_key_downgrade;

DROP TRIGGER require_chat_request_key;
DROP TABLE conversation_input_request_keys;
