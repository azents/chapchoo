-- Preserve the accepted target after receipt creation removes the transient input.
-- Existing text receipts are unchanged. A row with a null snapshot denotes NotStarted.
CREATE TABLE chat_attachment_input_receipts (
    message_id BLOB PRIMARY KEY NOT NULL REFERENCES conversation_messages(id) ON DELETE CASCADE,
    target_snapshot TEXT CHECK(target_snapshot IS NULL OR (typeof(target_snapshot)='text' AND length(target_snapshot) BETWEEN 1 AND 512)),
    pickup_key TEXT CHECK(pickup_key IS NULL OR (typeof(pickup_key)='text' AND length(CAST(pickup_key AS BLOB)) BETWEEN 1 AND 4096)),
    native_message_id TEXT CHECK(native_message_id IS NULL OR (pickup_key IS NOT NULL AND typeof(native_message_id)='text' AND length(CAST(native_message_id AS BLOB)) BETWEEN 1 AND 512)),
    retry_of_input BLOB CHECK(retry_of_input IS NULL OR (typeof(retry_of_input)='blob' AND length(retry_of_input)=16)),
    retry_of_request TEXT CHECK(retry_of_request IS NULL OR (typeof(retry_of_request)='text' AND length(CAST(retry_of_request AS BLOB)) BETWEEN 1 AND 128)),
    CHECK((retry_of_input IS NULL)=(retry_of_request IS NULL))
) WITHOUT ROWID;
ALTER TABLE conversation_input_delivery ADD COLUMN attachment_pickup_key TEXT
    CHECK(attachment_pickup_key IS NULL OR (typeof(attachment_pickup_key)='text' AND length(CAST(attachment_pickup_key AS BLOB)) BETWEEN 1 AND 4096));
ALTER TABLE conversation_inputs ADD COLUMN attachment_non_delivery_at INTEGER
    CHECK(attachment_non_delivery_at IS NULL OR (typeof(attachment_non_delivery_at)='integer' AND attachment_non_delivery_at>=accepted_at AND queue_state='ERROR'));
ALTER TABLE conversation_inputs ADD COLUMN attachment_retry_of_request TEXT
    CHECK(attachment_retry_of_request IS NULL OR (replaces_input_id IS NOT NULL AND typeof(attachment_retry_of_request)='text' AND length(CAST(attachment_retry_of_request AS BLOB)) BETWEEN 1 AND 128));
CREATE INDEX chat_attachment_retry_candidates ON conversation_inputs(attachment_non_delivery_at,id)
WHERE queue_state='ERROR' AND attachment_non_delivery_at IS NOT NULL;
ALTER TABLE chat_attachment_retirements ADD COLUMN retire_not_before INTEGER NOT NULL DEFAULT 0
    CHECK(typeof(retire_not_before)='integer' AND retire_not_before>=0);
CREATE INDEX chat_attachment_retirement_schedule ON chat_attachment_retirements(retire_not_before,object_id);
ALTER TABLE chat_attachment_objects ADD COLUMN s3_issue_before INTEGER
    CHECK(s3_issue_before IS NULL OR (typeof(s3_issue_before)='integer' AND completed_at IS NULL AND write_context IS NOT NULL AND write_context='"Reserved"' AND s3_issue_before>write_started_at));
CREATE INDEX chat_attachment_s3_pregrant_expiry ON chat_attachment_objects(s3_issue_before,attachment_id)
WHERE s3_issue_before IS NOT NULL;
CREATE INDEX chat_attachment_source_request ON conversation_messages(conversation_id,source_input_request_id)
WHERE source_input_request_id IS NOT NULL;

-- Store only reference metadata. This representation does not qualify a
-- platform's identity mechanism or authorize access to the recorded path.
CREATE UNIQUE INDEX chat_attachment_original_parent ON chat_attachments(id,message_id);
CREATE TABLE chat_attachment_originals (
    attachment_id BLOB PRIMARY KEY NOT NULL,
    message_id BLOB NOT NULL,
    computer_id BLOB NOT NULL CHECK(typeof(computer_id)='blob' AND length(computer_id)=16),
    original_path TEXT NOT NULL CHECK(typeof(original_path)='text' AND substr(original_path,1,1)='/' AND length(CAST(original_path AS BLOB)) BETWEEN 2 AND 4096 AND instr(original_path,char(0))=0),
    identity_kind TEXT NOT NULL CHECK(typeof(identity_kind)='text' AND length(CAST(identity_kind AS BLOB)) BETWEEN 1 AND 64 AND instr(identity_kind,char(0))=0),
    volume_identity BLOB NOT NULL CHECK(typeof(volume_identity)='blob' AND length(volume_identity) BETWEEN 1 AND 1024),
    file_identity BLOB NOT NULL CHECK(typeof(file_identity)='blob' AND length(file_identity) BETWEEN 1 AND 1024),
    FOREIGN KEY(attachment_id,message_id) REFERENCES chat_attachments(id,message_id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE TRIGGER require_chat_attachment_original_scope BEFORE INSERT ON chat_attachment_originals
FOR EACH ROW
WHEN EXISTS(SELECT 1 FROM chat_attachment_originals WHERE attachment_id=NEW.attachment_id)
    OR NOT EXISTS(
        SELECT 1 FROM chat_attachments f JOIN conversations c ON c.id=f.conversation_id
        JOIN agents a ON a.id=c.agent_id
        WHERE f.id=NEW.attachment_id AND f.message_id=NEW.message_id AND a.computer_id=NEW.computer_id
    )
BEGIN
    SELECT RAISE(ABORT,'Chat original requires its exact receipt and Computer');
END;
CREATE TRIGGER keep_chat_attachment_original BEFORE UPDATE ON chat_attachment_originals
BEGIN
    SELECT RAISE(ABORT,'Chat original reference is immutable');
END;
CREATE TABLE chat_agent_attachment_stages (
    attachment_id BLOB PRIMARY KEY NOT NULL REFERENCES chat_attachments(id) ON DELETE CASCADE,
    batch_id BLOB NOT NULL CHECK(typeof(batch_id)='blob' AND length(batch_id)=16),
    ordinal INTEGER NOT NULL CHECK(typeof(ordinal)='integer' AND ordinal>=0),
    needs_preview INTEGER NOT NULL CHECK(needs_preview IN (0,1)),
    UNIQUE(batch_id,ordinal)
) WITHOUT ROWID;
