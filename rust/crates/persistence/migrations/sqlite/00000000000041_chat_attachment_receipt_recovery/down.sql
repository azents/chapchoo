CREATE TEMP TABLE attachment_receipt_downgrade_guard (safe INTEGER NOT NULL CHECK(safe=1));
INSERT INTO attachment_receipt_downgrade_guard
SELECT NOT EXISTS(SELECT 1 FROM chat_attachment_input_receipts)
    AND NOT EXISTS(SELECT 1 FROM chat_attachment_originals)
    AND NOT EXISTS(SELECT 1 FROM conversation_input_delivery WHERE attachment_pickup_key IS NOT NULL)
    AND NOT EXISTS(SELECT 1 FROM conversation_inputs WHERE attachment_non_delivery_at IS NOT NULL OR attachment_retry_of_request IS NOT NULL)
    AND NOT EXISTS(SELECT 1 FROM chat_agent_attachment_stages);
DROP TABLE attachment_receipt_downgrade_guard;
DROP TABLE chat_attachment_originals;
DROP TABLE chat_agent_attachment_stages;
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
