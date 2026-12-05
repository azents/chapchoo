CREATE TABLE chat_attachment_limits (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    file_bytes BIGINT NOT NULL CHECK(file_bytes>0),
    message_bytes BIGINT NOT NULL CHECK(message_bytes>0),
    attachment_count BIGINT NOT NULL CHECK(attachment_count>0)
);
INSERT INTO chat_attachment_limits VALUES(1,26214400,104857600,10);

-- Composite references cannot bind an attachment to a parent outside its conversation.
CREATE UNIQUE INDEX attachment_input_scope ON conversation_inputs(conversation_id,id);
CREATE UNIQUE INDEX attachment_message_scope ON conversation_messages(conversation_id,id);
CREATE TABLE chat_attachments (
    id UUID PRIMARY KEY,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    uploader_user_id UUID,
    input_id UUID,
    message_id UUID,
    ordinal BIGINT CHECK(ordinal>=0),
    display_name TEXT NOT NULL CHECK(length(display_name)>0),
    FOREIGN KEY(conversation_id,input_id) REFERENCES conversation_inputs(conversation_id,id) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,message_id) REFERENCES conversation_messages(conversation_id,id) ON DELETE CASCADE,
    CHECK((input_id IS NULL AND message_id IS NULL AND ordinal IS NULL)
        OR (input_id IS NOT NULL AND message_id IS NULL AND ordinal IS NOT NULL AND uploader_user_id IS NOT NULL)
        OR (input_id IS NULL AND message_id IS NOT NULL AND ordinal IS NOT NULL)),
    UNIQUE(input_id,ordinal),
    UNIQUE(message_id,ordinal)
);
CREATE INDEX chat_attachments_conversation ON chat_attachments(conversation_id);
CREATE FUNCTION keep_chat_attachment_scope() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.id,NEW.conversation_id,NEW.uploader_user_id) IS DISTINCT FROM
        (OLD.id,OLD.conversation_id,OLD.uploader_user_id) THEN
        RAISE EXCEPTION 'Chat attachment identity and scope are immutable' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER keep_chat_attachment_scope BEFORE UPDATE ON chat_attachments
FOR EACH ROW EXECUTE FUNCTION keep_chat_attachment_scope();

-- The generated key also names the write attempt. External writes cannot precede
-- this row. A completed row has a verified representation and no outstanding write.
CREATE TABLE chat_attachment_used_keys (object_id UUID PRIMARY KEY);
CREATE FUNCTION reject_chat_attachment_key_discard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'Chat attachment key reservations are append-only' USING ERRCODE='23514';
END;
$$;
CREATE TRIGGER keep_chat_attachment_key_reservations BEFORE UPDATE OR DELETE ON chat_attachment_used_keys
FOR EACH ROW EXECUTE FUNCTION reject_chat_attachment_key_discard();
CREATE TRIGGER keep_chat_attachment_key_reservations_on_truncate BEFORE TRUNCATE ON chat_attachment_used_keys
FOR EACH STATEMENT EXECUTE FUNCTION reject_chat_attachment_key_discard();
CREATE TABLE chat_attachment_objects (
    object_id UUID PRIMARY KEY,
    attachment_id UUID NOT NULL REFERENCES chat_attachments(id) ON DELETE CASCADE,
    namespace TEXT NOT NULL CHECK(namespace IN ('PENDING','PREVIEW')),
    write_started_at BIGINT NOT NULL,
    write_context TEXT,
    completed_at BIGINT CHECK(completed_at>=write_started_at),
    size_bytes BIGINT CHECK(size_bytes>=0),
    sha256 BYTEA CHECK(octet_length(sha256)=32),
    CHECK((completed_at IS NULL AND size_bytes IS NULL AND sha256 IS NULL)
        OR (completed_at IS NOT NULL AND size_bytes IS NOT NULL AND sha256 IS NOT NULL)),
    UNIQUE(attachment_id,namespace)
);
CREATE FUNCTION reserve_chat_attachment_key() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.namespace='PENDING' AND NOT EXISTS(
        SELECT 1 FROM chat_attachments WHERE id=NEW.attachment_id AND uploader_user_id IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'Pending Chat attachment requires an uploader' USING ERRCODE='23514';
    END IF;
    INSERT INTO chat_attachment_used_keys(object_id) VALUES(NEW.object_id);
    RETURN NEW;
END;
$$;
CREATE TRIGGER reserve_chat_attachment_key AFTER INSERT ON chat_attachment_objects
FOR EACH ROW EXECUTE FUNCTION reserve_chat_attachment_key();
CREATE FUNCTION keep_chat_attachment_key() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.object_id,NEW.namespace,NEW.attachment_id) IS DISTINCT FROM
        (OLD.object_id,OLD.namespace,OLD.attachment_id) THEN
        RAISE EXCEPTION 'Chat attachment object identity is immutable' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER keep_chat_attachment_key BEFORE UPDATE ON chat_attachment_objects
FOR EACH ROW EXECUTE FUNCTION keep_chat_attachment_key();

-- Deliberately independent of the removed ownership graph. A NULL completed_at
-- is not write-settlement evidence; the worker must reconcile it before delete.
CREATE TABLE chat_attachment_retirements (
    object_id UUID PRIMARY KEY,
    namespace TEXT NOT NULL CHECK(namespace IN ('PENDING','PREVIEW')),
    write_started_at BIGINT NOT NULL,
    write_context TEXT,
    completed_at BIGINT
);
CREATE FUNCTION keep_chat_attachment_retirement_key() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.object_id,NEW.namespace) IS DISTINCT FROM (OLD.object_id,OLD.namespace) THEN
        RAISE EXCEPTION 'Chat attachment retirement identity is immutable' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER keep_chat_attachment_retirement_key BEFORE UPDATE ON chat_attachment_retirements
FOR EACH ROW EXECUTE FUNCTION keep_chat_attachment_retirement_key();
CREATE FUNCTION retire_chat_attachment_object() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO chat_attachment_retirements(object_id,namespace,write_started_at,write_context,completed_at)
    VALUES(OLD.object_id,OLD.namespace,OLD.write_started_at,OLD.write_context,OLD.completed_at);
    RETURN OLD;
END;
$$;
CREATE TRIGGER retire_chat_attachment_object
BEFORE DELETE ON chat_attachment_objects
FOR EACH ROW EXECUTE FUNCTION retire_chat_attachment_object();
CREATE TRIGGER refuse_chat_attachment_object_truncate BEFORE TRUNCATE ON chat_attachment_objects
FOR EACH STATEMENT EXECUTE FUNCTION reject_chat_attachment_key_discard();
