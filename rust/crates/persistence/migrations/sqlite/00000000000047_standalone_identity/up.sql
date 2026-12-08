ALTER TABLE users ALTER COLUMN email_key DROP NOT NULL;
ALTER TABLE users ALTER COLUMN delivery_email DROP NOT NULL;
ALTER TABLE users ALTER COLUMN password_hash DROP NOT NULL;
ALTER TABLE users ADD COLUMN identity_kind TEXT NOT NULL DEFAULT 'ACCOUNT'
    CHECK ((identity_kind='ACCOUNT' AND email_key IS NOT NULL AND delivery_email IS NOT NULL AND password_hash IS NOT NULL)
        OR (identity_kind='LOCAL' AND email_key IS NULL AND delivery_email IS NULL AND password_hash IS NULL AND NOT is_admin));

CREATE TABLE standalone_installations (
    singleton INTEGER PRIMARY KEY CHECK (singleton=1),
    user_id BLOB NOT NULL UNIQUE REFERENCES users(id),
    computer_id BLOB NOT NULL UNIQUE,
    computer_kind TEXT NOT NULL DEFAULT 'LOCAL' CHECK (computer_kind='LOCAL'),
    codex_source TEXT NOT NULL DEFAULT 'MANAGED' CHECK (codex_source IN ('MANAGED','LOCAL')),
    FOREIGN KEY (computer_id,user_id,computer_kind) REFERENCES computers(id,owner_user_id,kind)
);

CREATE TABLE standalone_agent_workspaces (
    agent_id BLOB PRIMARY KEY NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('PENDING','READY','FAILED'))
);

CREATE UNIQUE INDEX agents_local_execution_target ON agents(id,computer_id,computer_kind);
CREATE TABLE local_agent_executions (
    agent_id BLOB PRIMARY KEY NOT NULL,
    computer_id BLOB NOT NULL,
    computer_kind TEXT NOT NULL DEFAULT 'LOCAL' CHECK (computer_kind='LOCAL'),
    execution_id BLOB NOT NULL UNIQUE,
    FOREIGN KEY (agent_id,computer_id,computer_kind) REFERENCES agents(id,computer_id,computer_kind),
    FOREIGN KEY (execution_id,computer_id) REFERENCES computer_executions(id,computer_id)
);
CREATE VIEW current_connector_executions AS
    SELECT current_execution_id AS execution_id,id AS computer_id,CAST(NULL AS BLOB) AS local_agent_id
    FROM computers WHERE kind='CLOUD' AND current_execution_id IS NOT NULL
    UNION ALL
    SELECT execution_id,computer_id,agent_id AS local_agent_id FROM local_agent_executions;

CREATE TABLE connector_connections_scoped (
    computer_id BLOB NOT NULL CHECK(typeof(computer_id)='blob' AND length(computer_id)=16)
        REFERENCES computers(id) ON DELETE CASCADE,
    session_id BLOB PRIMARY KEY NOT NULL CHECK(typeof(session_id)='blob' AND length(session_id)=16),
    control_id BLOB NOT NULL CHECK(typeof(control_id)='blob' AND length(control_id)=16)
        REFERENCES control_instances(id),
    connection_id BLOB NOT NULL UNIQUE CHECK(typeof(connection_id)='blob' AND length(connection_id)=16),
    credential_hash BLOB NOT NULL CHECK(length(credential_hash)=32),
    expires_at BIGINT NOT NULL,
    local_agent_id BLOB UNIQUE REFERENCES agents(id) ON DELETE CASCADE,
    FOREIGN KEY (session_id,computer_id) REFERENCES connector_sessions(id,computer_id) ON DELETE CASCADE
);
INSERT INTO connector_connections_scoped(computer_id,session_id,control_id,connection_id,credential_hash,expires_at)
SELECT computer_id,session_id,control_id,connection_id,credential_hash,expires_at FROM connector_connections;
DROP TABLE connector_connections;
ALTER TABLE connector_connections_scoped RENAME TO connector_connections;
CREATE UNIQUE INDEX cloud_connector_routes ON connector_connections(computer_id) WHERE local_agent_id IS NULL;

ALTER TABLE conversation_inputs ADD COLUMN submitting_local_user_id BLOB REFERENCES users(id)
    CHECK (submitting_local_user_id IS NULL OR submitting_session_id IS NULL);
