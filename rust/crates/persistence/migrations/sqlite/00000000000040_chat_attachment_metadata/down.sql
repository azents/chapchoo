CREATE TEMP TABLE attachment_downgrade_guard (safe INTEGER NOT NULL CHECK(safe=1));
INSERT INTO attachment_downgrade_guard
SELECT NOT (
    EXISTS(SELECT 1 FROM chat_attachments)
    OR EXISTS(SELECT 1 FROM chat_attachment_objects)
    OR EXISTS(SELECT 1 FROM chat_attachment_retirements)
    OR EXISTS(SELECT 1 FROM chat_attachment_used_keys)
    OR EXISTS(SELECT 1 FROM chat_attachment_limits WHERE file_bytes<>26214400 OR message_bytes<>104857600 OR attachment_count<>10)
);
DROP TABLE attachment_downgrade_guard;
DROP TRIGGER retire_chat_attachment_object;
DROP TRIGGER check_new_chat_attachment_key;
DROP TRIGGER reserve_chat_attachment_key;
DROP TRIGGER keep_chat_attachment_key;
DROP TABLE chat_attachment_retirements;
DROP TABLE chat_attachment_objects;
DROP TABLE chat_attachment_used_keys;
DROP TRIGGER keep_chat_attachment_scope;
DROP TABLE chat_attachments;
DROP INDEX attachment_message_scope;
DROP INDEX attachment_input_scope;
DROP TABLE chat_attachment_limits;
