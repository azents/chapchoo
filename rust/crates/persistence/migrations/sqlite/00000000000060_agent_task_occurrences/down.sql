CREATE TEMP TABLE task_occurrences_down_guard (empty INTEGER NOT NULL CHECK(empty=0));
INSERT INTO task_occurrences_down_guard SELECT count(*) FROM agent_task_runs;
INSERT INTO task_occurrences_down_guard SELECT count(*) FROM agent_task_schedules;
INSERT INTO task_occurrences_down_guard SELECT count(*) FROM conversation_requests r
WHERE r.approval_expired_at > 0 OR (r.approval_deadline_at IS NOT NULL AND r.is_open=TRUE AND NOT EXISTS (
    SELECT 1 FROM conversation_answers a WHERE a.conversation_id=r.conversation_id AND a.responder_token=r.responder_token
));
DROP TABLE task_occurrences_down_guard;
DROP TABLE agent_task_runs;
DROP TABLE agent_task_schedules;
ALTER TABLE agent_tasks DROP COLUMN schedule_cutoff;
ALTER TABLE conversation_requests DROP COLUMN approval_expired_at;
ALTER TABLE conversation_requests DROP COLUMN approval_deadline_at;
ALTER TABLE conversation_continuation_inputs DROP COLUMN approval_guidance;
ALTER TABLE conversation_requests DROP COLUMN approval_work_id;
