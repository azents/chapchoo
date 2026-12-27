CREATE TEMP TABLE task_dispatch_down_guard (empty INTEGER NOT NULL CHECK(empty=0));
INSERT INTO task_dispatch_down_guard SELECT count(*) FROM agent_task_dispatches;
INSERT INTO task_dispatch_down_guard SELECT count(*) FROM agent_task_reviews;
INSERT INTO task_dispatch_down_guard SELECT count(*) FROM agent_tasks WHERE review_enabled=TRUE;
INSERT INTO task_dispatch_down_guard SELECT count(*) FROM agent_task_runs
WHERE cause_kind<>'SCHEDULE' OR continuation_count>0 OR follow_up_pending=TRUE OR result_fingerprint IS NOT NULL
    OR stop_request_id IS NOT NULL OR connection_wait_started_at IS NOT NULL OR connection_wait_ms>0 OR report_body IS NOT NULL;
INSERT INTO task_dispatch_down_guard SELECT count(*) FROM agent_task_occurrence_moves;
INSERT INTO task_dispatch_down_guard SELECT count(*) FROM agent_tasks WHERE last_checked_at IS NOT NULL;
DROP TABLE task_dispatch_down_guard;
DROP TABLE agent_task_occurrence_moves;
DROP TABLE agent_task_dispatch_runs;
DROP TABLE agent_task_dispatches;
CREATE TABLE agent_task_runs_replacement (
    id BLOB PRIMARY KEY NOT NULL CHECK((typeof(id)='blob' AND length(id)=16)),
    task_id BLOB NOT NULL REFERENCES agent_tasks(id) ON DELETE CASCADE CHECK((typeof(task_id)='blob' AND length(task_id)=16)),
    schedule_id BLOB NOT NULL CHECK((typeof(schedule_id)='blob' AND length(schedule_id)=16)),
    due_at BIGINT NOT NULL,
    admitted_at BIGINT NOT NULL CHECK(admitted_at >= due_at),
    schedule_definition TEXT NOT NULL,
    fixed_reminder BOOLEAN NOT NULL CHECK(fixed_reminder IN (TRUE,FALSE)),
    server_publishable BOOLEAN NOT NULL CHECK(server_publishable IN (TRUE,FALSE) AND (server_publishable=FALSE OR fixed_reminder=TRUE)),
    finished_at BIGINT CHECK(finished_at >= admitted_at),
    result TEXT CHECK(result IN ('SUCCEEDED','FAILED','CANCELLED','SKIPPED')),
    result_evidence TEXT,
    chat_message_id BLOB REFERENCES conversation_messages(id) ON DELETE SET NULL CHECK(chat_message_id IS NULL OR (typeof(chat_message_id)='blob' AND length(chat_message_id)=16)),
    FOREIGN KEY(task_id,schedule_id) REFERENCES agent_task_schedules(task_id,id) ON DELETE CASCADE,
    UNIQUE(schedule_id,due_at),
    CHECK((finished_at IS NULL AND result IS NULL AND result_evidence IS NULL)
       OR (finished_at IS NOT NULL AND result IS NOT NULL AND result_evidence IS NOT NULL))
);

INSERT INTO agent_task_runs_replacement (id,task_id,schedule_id,due_at,admitted_at,schedule_definition,fixed_reminder,server_publishable,finished_at,result,result_evidence,chat_message_id) SELECT id,task_id,schedule_id,due_at,admitted_at,schedule_definition,fixed_reminder,server_publishable,finished_at,result,result_evidence,chat_message_id FROM agent_task_runs;
DROP TABLE agent_task_runs;
ALTER TABLE agent_task_runs_replacement RENAME TO agent_task_runs;

CREATE UNIQUE INDEX agent_task_runs_busy_schedule ON agent_task_runs(schedule_id) WHERE finished_at IS NULL;
CREATE INDEX agent_task_runs_pending_reminders ON agent_task_runs(due_at) WHERE server_publishable=TRUE AND finished_at IS NULL;
CREATE INDEX agent_task_runs_task_activity ON agent_task_runs(task_id,admitted_at DESC,id DESC);

ALTER TABLE agent_tasks DROP COLUMN review_enabled;
ALTER TABLE agent_task_schedules DROP COLUMN agent_action;
DROP TABLE agent_task_review_members;
DROP TABLE agent_task_reviews;
DROP TABLE agent_task_review_clocks;
ALTER TABLE agent_tasks DROP COLUMN review_regular_at;
ALTER TABLE agent_tasks DROP COLUMN review_early_at;
ALTER TABLE agent_tasks DROP COLUMN last_checked_at;
