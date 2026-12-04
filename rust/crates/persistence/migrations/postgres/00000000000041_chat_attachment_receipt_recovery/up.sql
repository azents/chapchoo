-- Preserve the accepted target after receipt creation removes the transient input.
-- Existing text receipts are unchanged. A row with a null snapshot denotes NotStarted.
CREATE TABLE chat_attachment_input_receipts (
    message_id UUID PRIMARY KEY REFERENCES conversation_messages(id) ON DELETE CASCADE,
    target_snapshot TEXT CHECK(target_snapshot IS NULL OR length(target_snapshot) BETWEEN 1 AND 512),
    pickup_key TEXT CHECK(octet_length(pickup_key) BETWEEN 1 AND 4096),
    native_message_id TEXT CHECK(pickup_key IS NOT NULL AND octet_length(native_message_id) BETWEEN 1 AND 512 OR native_message_id IS NULL),
    retry_of_input UUID,
    retry_of_request TEXT CHECK(octet_length(retry_of_request) BETWEEN 1 AND 128),
    CHECK((retry_of_input IS NULL)=(retry_of_request IS NULL))
);
ALTER TABLE conversation_input_delivery ADD COLUMN attachment_pickup_key TEXT
    CHECK(octet_length(attachment_pickup_key) BETWEEN 1 AND 4096);
ALTER TABLE conversation_inputs ADD COLUMN attachment_non_delivery_at BIGINT
    CHECK(attachment_non_delivery_at IS NULL OR (attachment_non_delivery_at>=accepted_at AND queue_state='ERROR'));
ALTER TABLE conversation_inputs ADD COLUMN attachment_retry_of_request TEXT
    CHECK(attachment_retry_of_request IS NULL OR (replaces_input_id IS NOT NULL AND octet_length(attachment_retry_of_request) BETWEEN 1 AND 128));
CREATE INDEX chat_attachment_retry_candidates ON conversation_inputs(attachment_non_delivery_at,id)
WHERE queue_state='ERROR' AND attachment_non_delivery_at IS NOT NULL;
ALTER TABLE chat_attachment_retirements ADD COLUMN retire_not_before BIGINT NOT NULL DEFAULT 0
    CHECK(retire_not_before>=0);
CREATE INDEX chat_attachment_retirement_schedule ON chat_attachment_retirements(retire_not_before,object_id);
ALTER TABLE chat_attachment_objects ADD COLUMN s3_issue_before BIGINT
    CHECK(s3_issue_before IS NULL OR (completed_at IS NULL AND write_context IS NOT NULL AND write_context='"Reserved"' AND s3_issue_before>write_started_at));
CREATE INDEX chat_attachment_s3_pregrant_expiry ON chat_attachment_objects(s3_issue_before,attachment_id)
WHERE s3_issue_before IS NOT NULL;
CREATE INDEX chat_attachment_source_request ON conversation_messages(conversation_id,source_input_request_id)
WHERE source_input_request_id IS NOT NULL;

-- Store only reference metadata, not authority to read from the recorded path.
CREATE UNIQUE INDEX chat_attachment_original_parent ON chat_attachments(id,message_id);
CREATE TABLE chat_attachment_originals (
    attachment_id UUID PRIMARY KEY,
    message_id UUID NOT NULL,
    computer_id UUID NOT NULL,
    original_path TEXT NOT NULL CHECK(left(original_path,1)='/' AND octet_length(original_path) BETWEEN 2 AND 4096),
    identity_kind TEXT NOT NULL CHECK(octet_length(identity_kind) BETWEEN 1 AND 64),
    volume_identity BYTEA NOT NULL CHECK(octet_length(volume_identity) BETWEEN 1 AND 1024),
    file_identity BYTEA NOT NULL CHECK(octet_length(file_identity) BETWEEN 1 AND 1024),
    FOREIGN KEY(attachment_id,message_id) REFERENCES chat_attachments(id,message_id) ON DELETE CASCADE
);
CREATE FUNCTION require_chat_attachment_original_scope() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' THEN
        RAISE EXCEPTION 'Chat original reference is immutable' USING ERRCODE='23514';
    END IF;
    IF NOT EXISTS(
        SELECT 1 FROM chat_attachments f JOIN conversations c ON c.id=f.conversation_id
        JOIN agents a ON a.id=c.agent_id
        WHERE f.id=NEW.attachment_id AND f.message_id=NEW.message_id AND a.computer_id=NEW.computer_id
    ) THEN
        RAISE EXCEPTION 'Chat original requires its exact receipt and Computer' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER require_chat_attachment_original_scope BEFORE INSERT OR UPDATE ON chat_attachment_originals
FOR EACH ROW EXECUTE FUNCTION require_chat_attachment_original_scope();

-- The ordered unpublished members of one owned Agent send. Preview objects
-- belong to these same attachment rows before and after publication.
CREATE TABLE chat_agent_attachment_stages (
    attachment_id UUID PRIMARY KEY REFERENCES chat_attachments(id) ON DELETE CASCADE,
    batch_id UUID NOT NULL,
    ordinal BIGINT NOT NULL CHECK(ordinal>=0),
    needs_preview BOOLEAN NOT NULL,
    UNIQUE(batch_id,ordinal)
);
