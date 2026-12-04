ALTER TABLE chat_attachment_objects ADD COLUMN s3_finalize_before INTEGER
    CHECK(s3_finalize_before IS NULL OR (typeof(s3_finalize_before)='integer' AND write_context IS NOT NULL AND s3_finalize_before>write_started_at));
CREATE INDEX chat_attachment_pending_finalize_expiry ON chat_attachment_objects(s3_finalize_before,attachment_id)
    WHERE namespace='PENDING' AND completed_at IS NULL AND s3_finalize_before IS NOT NULL;
ALTER TABLE chat_agent_attachment_stages ADD COLUMN owner_control_id BLOB REFERENCES control_instances(id);
CREATE INDEX chat_agent_attachment_stage_owner ON chat_agent_attachment_stages(owner_control_id,batch_id)
    WHERE ordinal=0 AND owner_control_id IS NOT NULL;
