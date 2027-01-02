ALTER TABLE work_session_assignments ADD COLUMN recovery_consumed BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE work_sessions ADD COLUMN replaces_session_id UUID REFERENCES work_sessions(id) ON DELETE CASCADE;
ALTER TABLE work_sessions ADD COLUMN starts_stopped_at BIGINT;

CREATE TABLE work_session_instructions (
    id UUID NOT NULL PRIMARY KEY,
    session_id UUID NOT NULL REFERENCES work_sessions(id) ON DELETE CASCADE,
    author TEXT NOT NULL CHECK(author IN ('OWNER','AGENT')),
    request_id TEXT NOT NULL,
    text TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('PENDING','POSSIBLE','DELIVERED','FAILED','UNCERTAIN','STOPPED')),
    generation_id UUID REFERENCES work_session_executions(id) ON DELETE CASCADE,
    replacement_for UUID UNIQUE REFERENCES work_session_instructions(id) ON DELETE CASCADE,
    accepted_at BIGINT NOT NULL,
    UNIQUE(session_id,author,request_id),
    CHECK(state NOT IN ('POSSIBLE','DELIVERED','UNCERTAIN') OR generation_id IS NOT NULL)
);
CREATE INDEX work_session_pending_instruction ON work_session_instructions (session_id,accepted_at,id)
WHERE state='PENDING';

CREATE TABLE work_session_inbox (
    id UUID NOT NULL PRIMARY KEY,
    session_id UUID NOT NULL REFERENCES work_sessions(id) ON DELETE CASCADE,
    report_generation_id UUID REFERENCES work_session_executions(id) ON DELETE CASCADE,
    instruction_id UUID REFERENCES work_session_instructions(id) ON DELETE CASCADE,
    source_event_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('PROGRESS','QUESTION','RESULT','FAILURE','OWNER_INSTRUCTION')),
    body TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('PENDING','RESERVED','POSSIBLE','DELIVERED','UNCERTAIN','STOPPED')),
    receiver_attempt_id UUID,
    receiver_execution_id UUID,
    receiver_snapshot_id TEXT,
    reservation_until BIGINT,
    accepted_at BIGINT NOT NULL,
    UNIQUE(report_generation_id,source_event_id),
    UNIQUE(instruction_id),
    CHECK((report_generation_id IS NULL) <> (instruction_id IS NULL)),
    CHECK((kind='OWNER_INSTRUCTION') = (instruction_id IS NOT NULL)),
    CHECK((receiver_execution_id IS NULL) = (receiver_snapshot_id IS NULL)),
    CHECK((receiver_execution_id IS NULL) = (receiver_attempt_id IS NULL)),
    CHECK(state NOT IN ('RESERVED','POSSIBLE','DELIVERED','UNCERTAIN') OR receiver_execution_id IS NOT NULL),
    CHECK((state='RESERVED') = (reservation_until IS NOT NULL))
);
CREATE INDEX work_session_pending_inbox ON work_session_inbox (session_id,accepted_at,id)
WHERE state='PENDING';

CREATE TABLE work_session_recoveries (
    assignment_id UUID NOT NULL REFERENCES work_session_assignments(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL,
    failed_session_id UUID NOT NULL REFERENCES work_sessions(id) ON DELETE CASCADE,
    replacement_session_id UUID NOT NULL REFERENCES work_sessions(id) ON DELETE CASCADE,
    reason TEXT NOT NULL,
    PRIMARY KEY(assignment_id,request_id)
);
