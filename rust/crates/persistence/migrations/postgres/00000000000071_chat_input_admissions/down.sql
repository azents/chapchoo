-- Dropping an admission would reopen a spent request or lose its original target.
LOCK TABLE chat_input_admissions IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM chat_input_admissions) THEN
        RAISE EXCEPTION 'Cannot downgrade while independent owner admissions exist';
    END IF;
END;
$$;
DROP VIEW chat_independent_file_references;
DROP VIEW chat_message_original_links;
DROP VIEW chat_message_file_links;
DROP VIEW chat_input_file_links;
DROP TABLE chat_result_files;
DROP TABLE chat_publication_files;
DROP TABLE chat_publication_file_sets;
DROP TABLE chat_request_files;
DROP TABLE chat_spent_uploads;
DROP INDEX chat_attachment_uploader_scope;
DROP TABLE chat_input_admissions;
DROP TABLE chat_input_publication_drains;
DROP TABLE chat_input_dispatch_handoffs;
DROP TABLE chat_input_ready_preparations;
ALTER TABLE connector_connections DROP COLUMN independent_input;
DROP INDEX chat_waiting_inputs_in_order;
DROP INDEX chat_inputs_ready_to_publish;
ALTER TABLE conversation_inputs DROP COLUMN failure_cause;
ALTER TABLE conversation_inputs DROP COLUMN publication_ready_connection_id;
