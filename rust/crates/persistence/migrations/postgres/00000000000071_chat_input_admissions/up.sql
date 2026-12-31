-- Independent admission outlives the outgoing operation and its payload.
ALTER TABLE connector_connections ADD COLUMN independent_input BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE conversation_inputs ADD COLUMN publication_ready_connection_id UUID;
ALTER TABLE conversation_inputs ADD COLUMN failure_cause TEXT CHECK(failure_cause IN (
    'MISSING_DELIVERY_EVIDENCE','AUTHORIZATION_LOST','PREPARATION_FAILED',
    'TRANSPORT_UNAVAILABLE','ATTACHMENT_UNAVAILABLE'
));
CREATE INDEX chat_waiting_inputs_in_order ON conversation_inputs(accepted_at,conversation_id,COALESCE(input_order,0),id)
WHERE queue_state='PENDING' AND (readiness_waiting=TRUE OR wake_predecessor IS NOT NULL);
CREATE INDEX chat_inputs_ready_to_publish ON conversation_inputs(conversation_id,publication_ready_connection_id,input_order)
WHERE queue_state='PENDING' AND readiness_waiting=FALSE AND publication_ready_connection_id IS NOT NULL;

CREATE TABLE chat_input_admissions (
    id UUID PRIMARY KEY NOT NULL,
    agent_id UUID NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    owner_user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    conversation_id UUID REFERENCES conversations(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL CHECK(length(request_id) BETWEEN 1 AND 128),
    first_send BOOLEAN NOT NULL,
    target_snapshot TEXT,
    fingerprint BYTEA CHECK(length(fingerprint)=32),
    accepted_at BIGINT,
    expires_at BIGINT,
    replaces_admission_id UUID UNIQUE,
    lineage_id UUID,
    CHECK (first_send OR conversation_id IS NOT NULL),
    CHECK (
        (accepted_at IS NULL AND expires_at IS NULL AND fingerprint IS NULL AND lineage_id IS NULL)
        OR (accepted_at IS NOT NULL AND expires_at IS NOT NULL AND expires_at>=accepted_at
            AND fingerprint IS NOT NULL AND conversation_id IS NOT NULL AND lineage_id IS NOT NULL)
    )
);
CREATE UNIQUE INDEX chat_input_admission_scope ON chat_input_admissions(conversation_id,request_id);
CREATE UNIQUE INDEX chat_input_first_send ON chat_input_admissions(agent_id,request_id) WHERE first_send;

CREATE TABLE chat_input_publication_drains (
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    execution_id UUID NOT NULL REFERENCES computer_executions(id) ON DELETE CASCADE,
    connection_id UUID NOT NULL,
    source_snapshot TEXT NOT NULL,
    native_session_id TEXT NOT NULL,
    settled_count BIGINT NOT NULL CHECK(settled_count>=0),
    PRIMARY KEY(conversation_id,execution_id,source_snapshot,native_session_id)
);
CREATE TABLE chat_input_dispatch_handoffs (
    publication_id UUID PRIMARY KEY NOT NULL REFERENCES conversation_input_text_grants(publication_id) ON DELETE CASCADE,
    connection_id UUID NOT NULL,
    expires_at BIGINT NOT NULL,
    checked_call_id TEXT
);

CREATE TABLE chat_input_ready_preparations (
    conversation_id UUID PRIMARY KEY NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    operation_id UUID NOT NULL UNIQUE,
    execution_id UUID NOT NULL,
    connection_id UUID NOT NULL,
    selection_request_id TEXT,
    ready_snapshot TEXT NOT NULL,
    ready_native_session TEXT NOT NULL
);

-- Shared upload metadata and bytes can outlive an outgoing attempt.
CREATE UNIQUE INDEX chat_attachment_uploader_scope ON chat_attachments(conversation_id,uploader_user_id,id);
CREATE TABLE chat_spent_uploads (
    attachment_id UUID PRIMARY KEY NOT NULL REFERENCES chat_attachments(id) ON DELETE CASCADE
);
CREATE TABLE chat_request_files (
    conversation_id UUID NOT NULL,
    operation_id UUID NOT NULL,
    attachment_id UUID NOT NULL,
    owner_user_id UUID NOT NULL,
    ordinal BIGINT NOT NULL CHECK(ordinal>=0),
    size_bytes BIGINT NOT NULL CHECK(size_bytes>=0),
    sha256 BYTEA NOT NULL CHECK(length(sha256)=32),
    PRIMARY KEY(operation_id,ordinal),
    UNIQUE(operation_id,attachment_id),
    FOREIGN KEY(conversation_id,operation_id) REFERENCES conversation_inputs(conversation_id,id) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,owner_user_id,attachment_id) REFERENCES chat_attachments(conversation_id,uploader_user_id,id) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX chat_request_files_by_attachment ON chat_request_files(attachment_id);

CREATE TABLE chat_publication_file_sets (
    conversation_id UUID NOT NULL,
    operation_id UUID NOT NULL,
    stage_call_id TEXT NOT NULL,
    mount_identity BYTEA,
    PRIMARY KEY(conversation_id,operation_id),
    FOREIGN KEY(conversation_id,operation_id) REFERENCES conversation_input_text_grants(conversation_id,operation_id) ON DELETE CASCADE
);
CREATE TABLE chat_publication_files (
    conversation_id UUID NOT NULL,
    operation_id UUID NOT NULL,
    attachment_id UUID NOT NULL,
    owner_user_id UUID NOT NULL,
    ordinal BIGINT NOT NULL CHECK(ordinal>=0),
    pending_object_id UUID NOT NULL,
    size_bytes BIGINT NOT NULL CHECK(size_bytes>=0),
    sha256 BYTEA NOT NULL CHECK(length(sha256)=32),
    PRIMARY KEY(operation_id,ordinal),
    UNIQUE(operation_id,attachment_id),
    FOREIGN KEY(conversation_id,operation_id) REFERENCES chat_publication_file_sets(conversation_id,operation_id) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,owner_user_id,attachment_id) REFERENCES chat_attachments(conversation_id,uploader_user_id,id) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX chat_publication_files_by_attachment ON chat_publication_files(attachment_id);

CREATE TABLE chat_result_files (
    conversation_id UUID NOT NULL,
    message_id UUID NOT NULL,
    attachment_id UUID NOT NULL,
    owner_user_id UUID NOT NULL,
    ordinal BIGINT NOT NULL CHECK(ordinal>=0),
    computer_id UUID NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    original_path TEXT NOT NULL,
    identity_kind TEXT NOT NULL,
    volume_identity BYTEA NOT NULL,
    file_identity BYTEA NOT NULL,
    PRIMARY KEY(message_id,ordinal),
    UNIQUE(message_id,attachment_id),
    FOREIGN KEY(conversation_id,message_id) REFERENCES conversation_messages(conversation_id,id) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,owner_user_id,attachment_id) REFERENCES chat_attachments(conversation_id,uploader_user_id,id) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX chat_result_files_by_attachment ON chat_result_files(attachment_id);

CREATE VIEW chat_input_file_links AS
SELECT conversation_id,input_id AS operation_id,id AS attachment_id,ordinal FROM chat_attachments WHERE input_id IS NOT NULL
UNION ALL
SELECT conversation_id,operation_id,attachment_id,ordinal FROM chat_request_files;
CREATE VIEW chat_message_file_links AS
SELECT conversation_id,message_id,id AS attachment_id,ordinal FROM chat_attachments WHERE message_id IS NOT NULL
UNION ALL
SELECT conversation_id,message_id,attachment_id,ordinal FROM chat_result_files;
CREATE VIEW chat_message_original_links AS
SELECT a.conversation_id,o.message_id,o.attachment_id,o.computer_id,o.original_path,o.identity_kind,o.volume_identity,o.file_identity
FROM chat_attachment_originals o JOIN chat_attachments a ON a.id=o.attachment_id AND a.message_id=o.message_id
UNION ALL
SELECT conversation_id,message_id,attachment_id,computer_id,original_path,identity_kind,volume_identity,file_identity FROM chat_result_files;
CREATE VIEW chat_independent_file_references AS
SELECT attachment_id FROM chat_request_files
UNION ALL SELECT attachment_id FROM chat_publication_files
UNION ALL SELECT attachment_id FROM chat_result_files;
