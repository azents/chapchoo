CREATE TABLE agent_tasks (
    id UUID PRIMARY KEY NOT NULL,
    agent_id UUID NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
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
    agent_id UUID NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL CHECK(length(request_id) BETWEEN 1 AND 128),
    payload_hash BYTEA NOT NULL CHECK(length(payload_hash)=32),
    task_id UUID NOT NULL,
    revision BIGINT NOT NULL CHECK(revision > 0),
    deleted BOOLEAN NOT NULL CHECK(deleted IN (TRUE,FALSE)),
    PRIMARY KEY(agent_id, request_id)
);
