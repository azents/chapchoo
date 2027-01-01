CREATE UNIQUE INDEX agent_tasks_agent_identity ON agent_tasks (agent_id, id);

CREATE TABLE work_session_assignments (
    id UUID PRIMARY KEY NOT NULL,
    agent_id UUID NOT NULL,
    task_id UUID NOT NULL,
    request_id TEXT NOT NULL CHECK(length(request_id) BETWEEN 1 AND 128),
    request_fingerprint BYTEA NOT NULL CHECK(octet_length(request_fingerprint)=32),
    created_at BIGINT NOT NULL,
    UNIQUE (agent_id, request_id),
    FOREIGN KEY (agent_id, task_id) REFERENCES agent_tasks (agent_id, id) ON DELETE CASCADE
);

CREATE INDEX work_session_assignments_task ON work_session_assignments (agent_id, task_id, id);

CREATE TABLE work_sessions (
    id UUID PRIMARY KEY NOT NULL,
    assignment_id UUID NOT NULL REFERENCES work_session_assignments (id) ON DELETE CASCADE,
    initial_session BOOLEAN NOT NULL CHECK(initial_session IN (TRUE, FALSE)),
    title TEXT NOT NULL CHECK(length(title) > 0),
    goal TEXT NOT NULL CHECK(length(goal) > 0),
    handover TEXT,
    requested_directory TEXT,
    created_at BIGINT NOT NULL
);

CREATE UNIQUE INDEX work_sessions_initial ON work_sessions (assignment_id) WHERE initial_session;
CREATE INDEX work_sessions_assignment ON work_sessions (assignment_id, id);

CREATE TABLE agent_work_session_limits (
    agent_id UUID PRIMARY KEY NOT NULL REFERENCES agents (id) ON DELETE CASCADE,
    maximum BIGINT NOT NULL CHECK(maximum BETWEEN 1 AND 4294967295)
);
