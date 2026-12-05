CREATE TABLE chat_attachment_limits (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    file_bytes BIGINT NOT NULL CHECK(typeof(file_bytes)='integer' AND file_bytes>0),
    message_bytes BIGINT NOT NULL CHECK(typeof(message_bytes)='integer' AND message_bytes>0),
    attachment_count BIGINT NOT NULL CHECK(typeof(attachment_count)='integer' AND attachment_count>0)
);
INSERT INTO chat_attachment_limits VALUES(1,26214400,104857600,10);

-- Composite references cannot bind an attachment to a parent outside its conversation.
CREATE UNIQUE INDEX attachment_input_scope ON conversation_inputs(conversation_id,id);
CREATE UNIQUE INDEX attachment_message_scope ON conversation_messages(conversation_id,id);
CREATE TABLE chat_attachments (
    id BLOB PRIMARY KEY NOT NULL CHECK(typeof(id)='blob' AND length(id)=16),
    conversation_id BLOB NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    uploader_user_id BLOB CHECK(uploader_user_id IS NULL OR (typeof(uploader_user_id)='blob' AND length(uploader_user_id)=16)),
    input_id BLOB,
    message_id BLOB,
    ordinal BIGINT CHECK(typeof(ordinal)='integer' AND ordinal>=0 OR ordinal IS NULL),
    display_name TEXT NOT NULL CHECK(typeof(display_name)='text' AND length(display_name)>0),
    FOREIGN KEY(conversation_id,input_id) REFERENCES conversation_inputs(conversation_id,id) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,message_id) REFERENCES conversation_messages(conversation_id,id) ON DELETE CASCADE,
    CHECK((input_id IS NULL AND message_id IS NULL AND ordinal IS NULL)
        OR (input_id IS NOT NULL AND message_id IS NULL AND ordinal IS NOT NULL AND uploader_user_id IS NOT NULL)
        OR (input_id IS NULL AND message_id IS NOT NULL AND ordinal IS NOT NULL)),
    UNIQUE(input_id,ordinal),
    UNIQUE(message_id,ordinal)
) WITHOUT ROWID;
CREATE INDEX chat_attachments_conversation ON chat_attachments(conversation_id);
CREATE TRIGGER refuse_chat_attachment_replacement BEFORE INSERT ON chat_attachments
FOR EACH ROW
WHEN EXISTS(SELECT 1 FROM chat_attachments WHERE id=NEW.id)
    OR EXISTS(SELECT 1 FROM chat_attachments WHERE input_id=NEW.input_id AND ordinal=NEW.ordinal)
    OR EXISTS(SELECT 1 FROM chat_attachments WHERE message_id=NEW.message_id AND ordinal=NEW.ordinal)
BEGIN
    SELECT RAISE(ABORT,'Chat attachment identity or slot already claimed');
END;
CREATE TRIGGER keep_chat_attachment_scope BEFORE UPDATE ON chat_attachments
FOR EACH ROW
WHEN NEW.id IS NOT OLD.id OR NEW.conversation_id IS NOT OLD.conversation_id OR NEW.uploader_user_id IS NOT OLD.uploader_user_id
    OR EXISTS(SELECT 1 FROM chat_attachments WHERE input_id=NEW.input_id AND ordinal=NEW.ordinal AND id<>OLD.id)
    OR EXISTS(SELECT 1 FROM chat_attachments WHERE message_id=NEW.message_id AND ordinal=NEW.ordinal AND id<>OLD.id)
BEGIN
    SELECT RAISE(ABORT,'Chat attachment identity, scope or slot conflict');
END;

-- The generated key also names the write attempt. External writes cannot precede
-- this row. A completed row has a verified representation and no outstanding write.
CREATE TABLE chat_attachment_used_keys (
    object_id BLOB PRIMARY KEY NOT NULL CHECK(typeof(object_id)='blob' AND length(object_id)=16)
) WITHOUT ROWID;
CREATE TRIGGER keep_chat_attachment_key_reservations_on_update BEFORE UPDATE ON chat_attachment_used_keys
BEGIN
    SELECT RAISE(ABORT,'Chat attachment key reservations are append-only');
END;
CREATE TRIGGER keep_chat_attachment_key_reservations_on_delete BEFORE DELETE ON chat_attachment_used_keys
BEGIN
    SELECT RAISE(ABORT,'Chat attachment key reservations are append-only');
END;
CREATE TABLE chat_attachment_objects (
    object_id BLOB PRIMARY KEY NOT NULL CHECK(typeof(object_id)='blob' AND length(object_id)=16),
    attachment_id BLOB NOT NULL REFERENCES chat_attachments(id) ON DELETE CASCADE,
    namespace TEXT NOT NULL CHECK(namespace IN ('PENDING','PREVIEW')),
    write_started_at BIGINT NOT NULL CHECK(typeof(write_started_at)='integer'),
    write_context TEXT,
    completed_at BIGINT CHECK(typeof(completed_at)='integer' AND completed_at>=write_started_at OR completed_at IS NULL),
    size_bytes BIGINT CHECK(typeof(size_bytes)='integer' AND size_bytes>=0 OR size_bytes IS NULL),
    sha256 BLOB CHECK(typeof(sha256)='blob' AND length(sha256)=32 OR sha256 IS NULL),
    CHECK((completed_at IS NULL AND size_bytes IS NULL AND sha256 IS NULL)
        OR (completed_at IS NOT NULL AND size_bytes IS NOT NULL AND sha256 IS NOT NULL)),
    UNIQUE(attachment_id,namespace)
) WITHOUT ROWID;
-- Reject implicit replacement as well as reuse of a previously retired key.
CREATE TRIGGER check_new_chat_attachment_key BEFORE INSERT ON chat_attachment_objects
FOR EACH ROW
WHEN EXISTS(SELECT 1 FROM chat_attachment_used_keys WHERE object_id=NEW.object_id)
    OR EXISTS(SELECT 1 FROM chat_attachment_objects WHERE attachment_id=NEW.attachment_id AND namespace=NEW.namespace)
BEGIN
    SELECT RAISE(ABORT,'Chat attachment object key or slot already claimed');
END;
CREATE TRIGGER reserve_chat_attachment_key AFTER INSERT ON chat_attachment_objects
FOR EACH ROW
BEGIN
    SELECT RAISE(ABORT,'Pending Chat attachment requires an uploader')
        WHERE NEW.namespace='PENDING' AND NOT EXISTS(
            SELECT 1 FROM chat_attachments WHERE id=NEW.attachment_id AND uploader_user_id IS NOT NULL
        );
    INSERT INTO chat_attachment_used_keys(object_id) VALUES(NEW.object_id);
END;
CREATE TRIGGER keep_chat_attachment_key BEFORE UPDATE ON chat_attachment_objects
FOR EACH ROW
WHEN NEW.object_id IS NOT OLD.object_id OR NEW.namespace IS NOT OLD.namespace OR NEW.attachment_id IS NOT OLD.attachment_id
BEGIN
    SELECT RAISE(ABORT,'Chat attachment object identity is immutable');
END;

-- Deliberately independent of the removed ownership graph.
CREATE TABLE chat_attachment_retirements (
    object_id BLOB PRIMARY KEY NOT NULL CHECK(typeof(object_id)='blob' AND length(object_id)=16),
    namespace TEXT NOT NULL CHECK(namespace IN ('PENDING','PREVIEW')),
    write_started_at BIGINT NOT NULL CHECK(typeof(write_started_at)='integer'),
    write_context TEXT,
    completed_at BIGINT
) WITHOUT ROWID;
CREATE TRIGGER refuse_chat_attachment_retirement_replacement BEFORE INSERT ON chat_attachment_retirements
FOR EACH ROW
WHEN EXISTS(SELECT 1 FROM chat_attachment_retirements WHERE object_id=NEW.object_id)
BEGIN
    SELECT RAISE(ABORT,'Chat attachment retirement already exists');
END;
CREATE TRIGGER keep_chat_attachment_retirement_key BEFORE UPDATE ON chat_attachment_retirements
FOR EACH ROW
WHEN NEW.object_id IS NOT OLD.object_id OR NEW.namespace IS NOT OLD.namespace
BEGIN
    SELECT RAISE(ABORT,'Chat attachment retirement identity is immutable');
END;
CREATE TRIGGER retire_chat_attachment_object
BEFORE DELETE ON chat_attachment_objects
FOR EACH ROW
BEGIN
    INSERT INTO chat_attachment_retirements(object_id,namespace,write_started_at,write_context,completed_at)
    VALUES(OLD.object_id,OLD.namespace,OLD.write_started_at,OLD.write_context,OLD.completed_at);
END;
