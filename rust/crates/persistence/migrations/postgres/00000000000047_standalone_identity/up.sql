ALTER TABLE users
    ALTER COLUMN email_key DROP NOT NULL,
    ALTER COLUMN delivery_email DROP NOT NULL,
    ALTER COLUMN password_hash DROP NOT NULL,
    ADD COLUMN identity_kind TEXT NOT NULL DEFAULT 'ACCOUNT',
    ADD CONSTRAINT user_identity_kind CHECK (
        (identity_kind='ACCOUNT' AND email_key IS NOT NULL AND delivery_email IS NOT NULL AND password_hash IS NOT NULL)
        OR (identity_kind='LOCAL' AND email_key IS NULL AND delivery_email IS NULL AND password_hash IS NULL AND NOT is_admin)
    );

CREATE TABLE standalone_installations (
    singleton INTEGER PRIMARY KEY CHECK (singleton=1),
    user_id UUID NOT NULL UNIQUE REFERENCES users(id),
    computer_id UUID NOT NULL UNIQUE,
    computer_kind TEXT NOT NULL DEFAULT 'LOCAL' CHECK (computer_kind='LOCAL'),
    codex_source TEXT NOT NULL DEFAULT 'MANAGED' CHECK (codex_source IN ('MANAGED','LOCAL')),
    FOREIGN KEY (computer_id,user_id,computer_kind) REFERENCES computers(id,owner_user_id,kind)
);

CREATE TABLE standalone_agent_workspaces (
    agent_id UUID PRIMARY KEY NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('PENDING','READY','FAILED'))
);

CREATE UNIQUE INDEX agents_local_execution_target ON agents(id,computer_id,computer_kind);
CREATE TABLE local_agent_executions (
    agent_id UUID PRIMARY KEY NOT NULL,
    computer_id UUID NOT NULL,
    computer_kind TEXT NOT NULL DEFAULT 'LOCAL' CHECK (computer_kind='LOCAL'),
    execution_id UUID NOT NULL UNIQUE,
    FOREIGN KEY (agent_id,computer_id,computer_kind) REFERENCES agents(id,computer_id,computer_kind),
    FOREIGN KEY (execution_id,computer_id) REFERENCES computer_executions(id,computer_id)
);
CREATE VIEW current_connector_executions AS
    SELECT current_execution_id AS execution_id,id AS computer_id,CAST(NULL AS UUID) AS local_agent_id
    FROM computers WHERE kind='CLOUD' AND current_execution_id IS NOT NULL
    UNION ALL
    SELECT execution_id,computer_id,agent_id AS local_agent_id FROM local_agent_executions;

ALTER TABLE connector_connections
    DROP CONSTRAINT connector_connections_pkey,
    ADD COLUMN local_agent_id UUID UNIQUE REFERENCES agents(id) ON DELETE CASCADE;
CREATE UNIQUE INDEX cloud_connector_routes ON connector_connections(computer_id) WHERE local_agent_id IS NULL;

ALTER TABLE conversation_inputs ADD COLUMN submitting_local_user_id UUID REFERENCES users(id)
    CHECK (submitting_local_user_id IS NULL OR submitting_session_id IS NULL);
