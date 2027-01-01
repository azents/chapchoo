CREATE UNIQUE INDEX agent_tasks_agent_identity ON agent_tasks (agent_id, id);

CREATE TABLE work_session_assignments (
    id BLOB PRIMARY KEY NOT NULL CHECK(typeof(id)='blob' AND length(id)=16),
    agent_id BLOB NOT NULL CHECK(typeof(agent_id)='blob' AND length(agent_id)=16),
    task_id BLOB NOT NULL CHECK(typeof(task_id)='blob' AND length(task_id)=16),
    request_id TEXT NOT NULL CHECK(length(request_id) BETWEEN 1 AND 128),
    request_fingerprint BLOB NOT NULL CHECK(length(request_fingerprint)=32),
    created_at BIGINT NOT NULL,
    UNIQUE (agent_id, request_id),
    FOREIGN KEY (agent_id, task_id) REFERENCES agent_tasks (agent_id, id) ON DELETE CASCADE
);

CREATE INDEX work_session_assignments_task ON work_session_assignments (agent_id, task_id, id);

CREATE TABLE work_sessions (
    id BLOB PRIMARY KEY NOT NULL CHECK(typeof(id)='blob' AND length(id)=16),
    assignment_id BLOB NOT NULL REFERENCES work_session_assignments (id) ON DELETE CASCADE CHECK(typeof(assignment_id)='blob' AND length(assignment_id)=16),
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
    agent_id BLOB PRIMARY KEY NOT NULL REFERENCES agents (id) ON DELETE CASCADE CHECK(typeof(agent_id)='blob' AND length(agent_id)=16),
    maximum BIGINT NOT NULL CHECK(maximum BETWEEN 1 AND 4294967295)
);
