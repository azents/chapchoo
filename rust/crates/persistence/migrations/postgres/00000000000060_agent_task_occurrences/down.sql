DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM agent_task_runs) OR EXISTS (SELECT 1 FROM agent_task_schedules)
       OR EXISTS (SELECT 1 FROM conversation_requests r
WHERE r.approval_expired_at > 0 OR (r.approval_deadline_at IS NOT NULL AND r.is_open=TRUE AND NOT EXISTS (
    SELECT 1 FROM conversation_answers a WHERE a.conversation_id=r.conversation_id AND a.responder_token=r.responder_token
))) THEN
        RAISE EXCEPTION 'Task occurrence downgrade would discard schedules or admitted runs';
    END IF;
END $$;
DROP TABLE agent_task_runs;
DROP TABLE agent_task_schedules;
ALTER TABLE agent_tasks DROP COLUMN schedule_cutoff;
ALTER TABLE conversation_requests DROP COLUMN approval_expired_at;
ALTER TABLE conversation_requests DROP COLUMN approval_deadline_at;
ALTER TABLE conversation_continuation_inputs DROP COLUMN approval_guidance;
ALTER TABLE conversation_requests DROP COLUMN approval_work_id;
