ALTER TABLE agent_tasks ADD COLUMN schedule_cutoff BIGINT;

CREATE TABLE agent_task_schedules (
    id BLOB PRIMARY KEY NOT NULL CHECK((typeof(id)='blob' AND length(id)=16)),
    task_id BLOB NOT NULL REFERENCES agent_tasks(id) ON DELETE CASCADE CHECK((typeof(task_id)='blob' AND length(task_id)=16)),
    request_id TEXT NOT NULL CHECK(length(request_id) BETWEEN 1 AND 128),
    definition TEXT NOT NULL,
    next_at BIGINT,
    pending_at BIGINT,
    calendar_problem TEXT CHECK(calendar_problem IS NULL OR calendar_problem='LOCAL_TIME_REQUIRES_RESOLUTION'),
    UNIQUE(task_id,request_id),
    UNIQUE(task_id,id),
    CHECK(next_at IS NULL OR pending_at IS NULL OR next_at > pending_at)
);

CREATE INDEX agent_task_schedules_next ON agent_task_schedules(next_at) WHERE next_at IS NOT NULL;
CREATE INDEX agent_task_schedules_pending ON agent_task_schedules(pending_at) WHERE pending_at IS NOT NULL;

CREATE TABLE agent_task_runs (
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

CREATE UNIQUE INDEX agent_task_runs_busy_schedule ON agent_task_runs(schedule_id) WHERE finished_at IS NULL;
CREATE INDEX agent_task_runs_pending_reminders ON agent_task_runs(due_at) WHERE server_publishable=TRUE AND finished_at IS NULL;
CREATE INDEX agent_task_runs_task_activity ON agent_task_runs(task_id,admitted_at DESC,id DESC);

ALTER TABLE conversation_requests ADD COLUMN approval_deadline_at BIGINT;
ALTER TABLE conversation_requests ADD COLUMN approval_expired_at BIGINT;
-- Previously issued permissions have no retained issue instant. Treat unanswered
-- requests as expired at cutover rather than granting them a fresh window.
UPDATE conversation_requests SET approval_deadline_at=0, approval_expired_at=0
WHERE request_kind='PERMISSION' AND is_open=TRUE AND NOT EXISTS (
    SELECT 1 FROM conversation_answers a WHERE a.conversation_id=conversation_requests.conversation_id
      AND a.responder_token=conversation_requests.responder_token
);
ALTER TABLE conversation_requests ADD COLUMN approval_work_id TEXT;
ALTER TABLE conversation_continuation_inputs ADD COLUMN approval_guidance BOOLEAN NOT NULL DEFAULT FALSE;
