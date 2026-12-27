CREATE TABLE agent_tasks (
    id BLOB PRIMARY KEY NOT NULL CHECK(typeof(id)='blob' AND length(id)=16),
    agent_id BLOB NOT NULL REFERENCES agents(id) ON DELETE CASCADE CHECK(typeof(agent_id)='blob' AND length(agent_id)=16),
    revision BIGINT NOT NULL CHECK(revision > 0),
    title TEXT NOT NULL CHECK(length(title) > 0),
    instruction TEXT NOT NULL CHECK(length(instruction) > 0),
    working_document TEXT,
    handover TEXT,
    change_summary TEXT,
    due_at BIGINT,
    observation_until BIGINT,
    state TEXT NOT NULL CHECK(state IN ('ACTIVE','PAUSED','COMPLETED')),
    resume_at BIGINT CHECK(state='PAUSED' OR resume_at IS NULL),
    created_at BIGINT NOT NULL,
    changed_at BIGINT NOT NULL CHECK(changed_at >= created_at)
);

CREATE INDEX agent_tasks_owner_page ON agent_tasks(agent_id, id DESC);
CREATE INDEX agent_tasks_timed_resume ON agent_tasks(resume_at) WHERE resume_at IS NOT NULL;

-- Command receipts belong to the Agent and retain no task content.
CREATE TABLE agent_task_commands (
    agent_id BLOB NOT NULL REFERENCES agents(id) ON DELETE CASCADE CHECK(typeof(agent_id)='blob' AND length(agent_id)=16),
    request_id TEXT NOT NULL CHECK(length(request_id) BETWEEN 1 AND 128),
    payload_hash BLOB NOT NULL CHECK(length(payload_hash)=32),
    task_id BLOB NOT NULL CHECK(typeof(task_id)='blob' AND length(task_id)=16),
    revision BIGINT NOT NULL CHECK(revision > 0),
    deleted BOOLEAN NOT NULL CHECK(deleted IN (TRUE,FALSE)),
    PRIMARY KEY(agent_id, request_id)
);
