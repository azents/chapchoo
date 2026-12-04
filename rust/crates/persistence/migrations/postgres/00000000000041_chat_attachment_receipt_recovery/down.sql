LOCK TABLE conversation_inputs,conversation_input_delivery,chat_attachment_input_receipts,chat_attachment_originals,chat_agent_attachment_stages IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS(SELECT 1 FROM chat_attachment_input_receipts) OR EXISTS(SELECT 1 FROM chat_attachment_originals)
        OR EXISTS(SELECT 1 FROM conversation_input_delivery WHERE attachment_pickup_key IS NOT NULL)
        OR EXISTS(SELECT 1 FROM conversation_inputs WHERE attachment_non_delivery_at IS NOT NULL OR attachment_retry_of_request IS NOT NULL)
        OR EXISTS(SELECT 1 FROM chat_agent_attachment_stages) THEN
        RAISE EXCEPTION 'Cannot discard retained attachment delivery or original evidence';
    END IF;
END;
$$;
DROP TABLE chat_attachment_originals;
DROP TABLE chat_agent_attachment_stages;
DROP FUNCTION require_chat_attachment_original_scope();
DROP INDEX chat_attachment_original_parent;
DROP TABLE chat_attachment_input_receipts;
DROP INDEX chat_attachment_source_request;
ALTER TABLE conversation_input_delivery DROP COLUMN attachment_pickup_key;
DROP INDEX chat_attachment_retry_candidates;
ALTER TABLE conversation_inputs DROP COLUMN attachment_non_delivery_at;
ALTER TABLE conversation_inputs DROP COLUMN attachment_retry_of_request;
DROP INDEX chat_attachment_retirement_schedule;
ALTER TABLE chat_attachment_retirements DROP COLUMN retire_not_before;
DROP INDEX chat_attachment_s3_pregrant_expiry;
ALTER TABLE chat_attachment_objects DROP COLUMN s3_issue_before;
