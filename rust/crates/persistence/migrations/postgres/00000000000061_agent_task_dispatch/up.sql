ALTER TABLE agent_task_schedules ADD COLUMN agent_action BOOLEAN NOT NULL DEFAULT FALSE CHECK(agent_action IN (TRUE,FALSE));
UPDATE agent_task_schedules SET agent_action=TRUE WHERE definition::jsonb#>>'{purpose,kind}'='agent_action';
ALTER TABLE agent_tasks ADD COLUMN review_enabled BOOLEAN NOT NULL DEFAULT FALSE CHECK(review_enabled IN (TRUE,FALSE));

CREATE TABLE agent_task_runs_replacement (
    id UUID PRIMARY KEY NOT NULL,
    task_id UUID NOT NULL REFERENCES agent_tasks(id) ON DELETE CASCADE,
    schedule_id UUID,
    due_at BIGINT NOT NULL,
    admitted_at BIGINT NOT NULL CHECK(admitted_at >= due_at),
    schedule_definition TEXT,
    fixed_reminder BOOLEAN NOT NULL CHECK(fixed_reminder IN (TRUE,FALSE)),
    server_publishable BOOLEAN NOT NULL CHECK(server_publishable IN (TRUE,FALSE) AND (server_publishable=FALSE OR fixed_reminder=TRUE)),
    finished_at BIGINT CHECK(finished_at >= admitted_at),
    result TEXT CHECK(result IN ('SUCCEEDED','FAILED','CANCELLED','SKIPPED')),
    result_evidence TEXT,
    chat_message_id UUID REFERENCES conversation_messages(id) ON DELETE SET NULL,
    cause_kind TEXT NOT NULL DEFAULT 'SCHEDULE' CHECK(cause_kind IN ('SCHEDULE','MANUAL','REVIEW','EVENT')),
    cause_key TEXT CHECK(length(cause_key) BETWEEN 1 AND 128),
    continuation_count INTEGER NOT NULL DEFAULT 0 CHECK(continuation_count BETWEEN 0 AND 3),
    follow_up_pending BOOLEAN NOT NULL DEFAULT FALSE CHECK(follow_up_pending IN (TRUE,FALSE)),
    stop_request_id TEXT,
    stop_notice_at BIGINT,
    connection_wait_started_at BIGINT,
    connection_wait_ms BIGINT NOT NULL DEFAULT 0 CHECK(connection_wait_ms >= 0),
    result_fingerprint BYTEA CHECK(length(result_fingerprint)=32),
    report_body TEXT,
    silence_reason TEXT,
    document_preserved BOOLEAN NOT NULL DEFAULT FALSE CHECK(document_preserved IN (TRUE,FALSE)),
    report_priority TEXT CHECK(report_priority IN ('PROMPT','ROUTINE')),
    CHECK((cause_kind='SCHEDULE' AND schedule_id IS NOT NULL AND schedule_definition IS NOT NULL AND cause_key IS NULL)
       OR (cause_kind<>'SCHEDULE' AND schedule_id IS NULL AND schedule_definition IS NULL AND cause_key IS NOT NULL AND fixed_reminder=FALSE)),
    CHECK((report_body IS NULL) = (report_priority IS NULL)),
    FOREIGN KEY(task_id,schedule_id) REFERENCES agent_task_schedules(task_id,id) ON DELETE CASCADE,
    UNIQUE(schedule_id,due_at),
    UNIQUE(task_id,cause_kind,cause_key),
    CHECK((finished_at IS NULL AND result IS NULL AND result_evidence IS NULL)
       OR (finished_at IS NOT NULL AND result IS NOT NULL AND result_evidence IS NOT NULL))
);

INSERT INTO agent_task_runs_replacement (id,task_id,schedule_id,due_at,admitted_at,schedule_definition,fixed_reminder,server_publishable,finished_at,result,result_evidence,chat_message_id) SELECT id,task_id,schedule_id,due_at,admitted_at,schedule_definition,fixed_reminder,server_publishable,finished_at,result,result_evidence,chat_message_id FROM agent_task_runs;
DROP TABLE agent_task_runs;
ALTER TABLE agent_task_runs_replacement RENAME TO agent_task_runs;

CREATE UNIQUE INDEX agent_task_runs_busy_schedule ON agent_task_runs(schedule_id) WHERE finished_at IS NULL;
CREATE INDEX agent_task_runs_pending_reminders ON agent_task_runs(due_at) WHERE server_publishable=TRUE AND finished_at IS NULL;
CREATE INDEX agent_task_runs_task_activity ON agent_task_runs(task_id,admitted_at DESC,id DESC);

ALTER TABLE agent_task_runs RENAME CONSTRAINT agent_task_runs_replacement_pkey TO agent_task_runs_pkey;

CREATE INDEX agent_task_runs_pending_reports ON agent_task_runs(finished_at,id)
WHERE report_body IS NOT NULL AND chat_message_id IS NULL;
CREATE INDEX agent_task_runs_pending_dispatch ON agent_task_runs(admitted_at,id)
WHERE server_publishable=FALSE AND finished_at IS NULL;

CREATE TABLE agent_task_dispatches (
    id UUID PRIMARY KEY NOT NULL,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    execution_id UUID NOT NULL,
    launch_operation_id UUID NOT NULL,
    connection_id UUID NOT NULL,
    authentication_id UUID NOT NULL,
    auth_selection TEXT NOT NULL,
    stop_notice BOOLEAN NOT NULL DEFAULT FALSE CHECK(stop_notice IN (TRUE,FALSE)),
    source_snapshot TEXT NOT NULL,
    native_session_id TEXT NOT NULL,
    expected_work TEXT,
    accepted_work TEXT,
    item_id TEXT,
    insertion_ordinal BIGINT,
    abnormal_ordinal BIGINT CHECK(abnormal_ordinal IS NULL OR abnormal_ordinal>insertion_ordinal),
    issued_at BIGINT NOT NULL,
    run_count BIGINT NOT NULL CHECK(run_count BETWEEN 1 AND 8),
    ended_at BIGINT,
    ending TEXT CHECK(ending IN ('NORMAL','NATIVE_FAILED','APPROVAL_INTERRUPTED','DECLINED','REPLACED','BOUND_EXHAUSTED')),
    CHECK((ending IS NULL)=(ended_at IS NULL)),
    UNIQUE(conversation_id,source_snapshot,insertion_ordinal),
    CHECK((accepted_work IS NULL AND item_id IS NULL AND insertion_ordinal IS NULL)
       OR (accepted_work IS NOT NULL AND item_id IS NOT NULL AND insertion_ordinal IS NOT NULL)),
    CHECK(expected_work IS NULL OR accepted_work IS NULL OR expected_work=accepted_work)
);

CREATE INDEX agent_task_dispatches_current ON agent_task_dispatches(conversation_id,accepted_work)
WHERE ended_at IS NULL;
CREATE INDEX agent_task_dispatches_offered_notices ON agent_task_dispatches(conversation_id,issued_at)
WHERE stop_notice=TRUE AND accepted_work IS NULL AND ended_at IS NULL;

CREATE TABLE agent_task_dispatch_runs (
    dispatch_id UUID NOT NULL REFERENCES agent_task_dispatches(id) ON DELETE CASCADE,
    run_id UUID NOT NULL REFERENCES agent_task_runs(id) ON DELETE CASCADE,
    task_revision BIGINT NOT NULL CHECK(task_revision > 0),
    current BOOLEAN NOT NULL DEFAULT TRUE CHECK(current IN (TRUE,FALSE)),
    PRIMARY KEY(dispatch_id,run_id)
);
CREATE UNIQUE INDEX agent_task_dispatch_runs_current ON agent_task_dispatch_runs(run_id) WHERE current=TRUE;

ALTER TABLE agent_task_runs RENAME CONSTRAINT agent_task_runs_replacement_schedule_id_due_at_key TO agent_task_runs_schedule_id_due_at_key;
ALTER TABLE agent_task_runs RENAME CONSTRAINT agent_task_runs_replacement_task_id_cause_kind_cause_key_key TO agent_task_runs_task_id_cause_kind_cause_key_key;

ALTER TABLE agent_tasks ADD COLUMN review_regular_at BIGINT;
ALTER TABLE agent_tasks ADD COLUMN review_early_at BIGINT;
ALTER TABLE agent_tasks ADD COLUMN last_checked_at BIGINT;

CREATE TABLE agent_task_review_clocks (
    agent_id UUID PRIMARY KEY NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    anchor_at BIGINT NOT NULL
);

CREATE TABLE agent_task_reviews (
    id UUID PRIMARY KEY NOT NULL,
    agent_id UUID NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    execution_id UUID NOT NULL,
    launch_operation_id UUID NOT NULL,
    connection_id UUID NOT NULL,
    created_at BIGINT NOT NULL,
    finished_at BIGINT,
    failure TEXT CHECK(failure IN ('REVIEW_FAILED','REVIEW_TIMED_OUT')),
    CHECK(failure IS NULL OR finished_at IS NOT NULL)
);
CREATE UNIQUE INDEX agent_task_review_live ON agent_task_reviews(agent_id) WHERE finished_at IS NULL;

CREATE TABLE agent_task_review_members (
    review_id UUID NOT NULL REFERENCES agent_task_reviews(id) ON DELETE CASCADE,
    task_id UUID NOT NULL REFERENCES agent_tasks(id) ON DELETE CASCADE,
    revision BIGINT NOT NULL CHECK(revision>0),
    outcome TEXT CHECK(outcome IN ('SELECTED','WAIT','SUPERSEDED')),
    reason TEXT,
    PRIMARY KEY(review_id,task_id)
);


CREATE TABLE agent_task_occurrence_moves (
    schedule_id UUID NOT NULL REFERENCES agent_task_schedules(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL,
    original_at BIGINT NOT NULL,
    moved_at BIGINT NOT NULL,
    is_current BOOLEAN NOT NULL DEFAULT TRUE CHECK(is_current IN (TRUE,FALSE)),
    consumed BOOLEAN NOT NULL DEFAULT FALSE CHECK(consumed IN (TRUE,FALSE)),
    PRIMARY KEY(schedule_id,request_id)
);
CREATE UNIQUE INDEX agent_task_occurrence_moves_current ON agent_task_occurrence_moves(schedule_id,original_at)
WHERE is_current=TRUE;
CREATE UNIQUE INDEX agent_task_occurrence_moves_due ON agent_task_occurrence_moves(schedule_id,moved_at)
WHERE is_current=TRUE AND consumed=FALSE;
