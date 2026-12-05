LOCK TABLE chat_attachment_limits,chat_attachments,chat_attachment_objects,chat_attachment_retirements,chat_attachment_used_keys IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS(SELECT 1 FROM chat_attachments)
        OR EXISTS(SELECT 1 FROM chat_attachment_objects)
        OR EXISTS(SELECT 1 FROM chat_attachment_retirements)
        OR EXISTS(SELECT 1 FROM chat_attachment_used_keys)
        OR EXISTS(SELECT 1 FROM chat_attachment_limits WHERE file_bytes<>26214400 OR message_bytes<>104857600 OR attachment_count<>10)
    THEN
        RAISE EXCEPTION 'Cannot discard Chat attachment ownership, retirement work or configured limits';
    END IF;
END;
$$;
DROP TRIGGER retire_chat_attachment_object ON chat_attachment_objects;
DROP FUNCTION retire_chat_attachment_object();
DROP TRIGGER reserve_chat_attachment_key ON chat_attachment_objects;
DROP FUNCTION reserve_chat_attachment_key();
DROP TRIGGER keep_chat_attachment_key ON chat_attachment_objects;
DROP FUNCTION keep_chat_attachment_key();
DROP TABLE chat_attachment_retirements;
DROP FUNCTION keep_chat_attachment_retirement_key();
DROP TABLE chat_attachment_objects;
DROP TABLE chat_attachment_used_keys;
DROP TRIGGER keep_chat_attachment_scope ON chat_attachments;
DROP FUNCTION keep_chat_attachment_scope();
DROP FUNCTION reject_chat_attachment_key_discard();
DROP TABLE chat_attachments;
DROP INDEX attachment_message_scope;
DROP INDEX attachment_input_scope;
DROP TABLE chat_attachment_limits;
