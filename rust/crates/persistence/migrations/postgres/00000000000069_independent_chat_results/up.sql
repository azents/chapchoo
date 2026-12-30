ALTER TABLE conversation_messages DROP CONSTRAINT conversation_messages_source_input_id_key;
CREATE INDEX conversation_messages_by_source_input ON conversation_messages(conversation_id,source_input_id);

CREATE TABLE conversation_input_results (
    conversation_id UUID NOT NULL,
    source_snapshot TEXT NOT NULL CHECK(length(source_snapshot) BETWEEN 1 AND 512),
    native_session_id TEXT NOT NULL CHECK(length(native_session_id) BETWEEN 1 AND 512),
    event_kind TEXT NOT NULL CHECK(event_kind IN ('ITEM','JOURNAL')),
    event_id TEXT NOT NULL CHECK(length(event_id) BETWEEN 1 AND 512),
    operation_id UUID NOT NULL,
    message_id UUID NOT NULL UNIQUE,
    PRIMARY KEY(conversation_id,source_snapshot,native_session_id,event_kind,event_id),
    FOREIGN KEY(conversation_id,message_id) REFERENCES conversation_messages(conversation_id,id) ON DELETE CASCADE
);
CREATE INDEX conversation_input_results_by_operation
ON conversation_input_results(conversation_id,operation_id);

CREATE TABLE conversation_input_text_grants (
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    operation_id UUID NOT NULL,
    publication_id UUID NOT NULL UNIQUE,
    execution_id UUID NOT NULL,
    source_snapshot TEXT NOT NULL CHECK(length(source_snapshot) BETWEEN 1 AND 512),
    native_session_id TEXT NOT NULL CHECK(length(native_session_id) BETWEEN 1 AND 512),
    request_id TEXT NOT NULL CHECK(length(request_id) BETWEEN 1 AND 128),
    accepted_at BIGINT NOT NULL,
    reply_work_key TEXT,
    submitted_text TEXT,
    first_message_id UUID,
    PRIMARY KEY(conversation_id,operation_id),
    FOREIGN KEY(conversation_id,first_message_id) REFERENCES conversation_messages(conversation_id,id) ON DELETE CASCADE,
    CHECK((submitted_text IS NOT NULL AND first_message_id IS NULL)
       OR (submitted_text IS NULL AND first_message_id IS NOT NULL))
);

ALTER TABLE conversation_inputs ADD COLUMN reply_work_key TEXT;
