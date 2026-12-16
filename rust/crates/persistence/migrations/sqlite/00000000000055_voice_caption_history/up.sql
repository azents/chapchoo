CREATE UNIQUE INDEX voice_call_chat_identity ON conversation_voice_calls(id, conversation_id);
CREATE TABLE conversation_voice_captions (
    id BLOB PRIMARY KEY NOT NULL CHECK(typeof(id)='blob' AND length(id)=16),
    conversation_id BLOB NOT NULL,
    call_id BLOB NOT NULL,
    segment BIGINT NOT NULL CHECK(typeof(segment)='integer' AND segment BETWEEN 1 AND 4294967295),
    role TEXT NOT NULL CHECK(role IN ('USER', 'AGENT')),
    body TEXT NOT NULL CHECK(typeof(body)='text' AND length(CAST(body AS BLOB)) BETWEEN 1 AND 2048),
    receipt_order BIGINT NOT NULL CHECK(typeof(receipt_order)='integer' AND receipt_order > 0),
    received_at BIGINT NOT NULL CHECK(typeof(received_at)='integer' AND received_at >= 0),
    UNIQUE(call_id, segment),
    UNIQUE(conversation_id, receipt_order),
    FOREIGN KEY(call_id, conversation_id)
        REFERENCES conversation_voice_calls(id, conversation_id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE VIEW conversation_chat_history AS
    SELECT id, conversation_id, role, body, receipt_order, received_at,
           source_input_id, source_input_request_id, original_accepted_at,
           CAST(NULL AS TEXT) AS caption_body
    FROM conversation_messages
    UNION ALL
    SELECT id, conversation_id, role, body, receipt_order, received_at,
           NULL, NULL, NULL, body
    FROM conversation_voice_captions;
