CREATE TEMP TABLE attachment_finalization_downgrade_guard (safe INTEGER NOT NULL CHECK(safe=1));
INSERT INTO attachment_finalization_downgrade_guard
SELECT NOT EXISTS(SELECT 1 FROM chat_attachment_objects WHERE completed_at IS NULL AND s3_finalize_before IS NOT NULL)
    AND NOT EXISTS(SELECT 1 FROM chat_agent_attachment_stages WHERE owner_control_id IS NOT NULL);
DROP TABLE attachment_finalization_downgrade_guard;
DROP INDEX chat_agent_attachment_stage_owner;
ALTER TABLE chat_agent_attachment_stages DROP COLUMN owner_control_id;
DROP INDEX chat_attachment_pending_finalize_expiry;
ALTER TABLE chat_attachment_objects DROP COLUMN s3_finalize_before;
