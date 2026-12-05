LOCK TABLE chat_attachment_objects,chat_agent_attachment_stages IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS(SELECT 1 FROM chat_attachment_objects WHERE completed_at IS NULL AND s3_finalize_before IS NOT NULL)
        OR EXISTS(SELECT 1 FROM chat_agent_attachment_stages WHERE owner_control_id IS NOT NULL) THEN
        RAISE EXCEPTION 'Cannot discard live Hosted attachment ownership';
    END IF;
END;
$$;
DROP INDEX chat_agent_attachment_stage_owner;
ALTER TABLE chat_agent_attachment_stages DROP COLUMN owner_control_id;
DROP INDEX chat_attachment_pending_finalize_expiry;
ALTER TABLE chat_attachment_objects DROP COLUMN s3_finalize_before;
