-- Restoring NOT NULL fails while a local identity is still retained.
ALTER TABLE conversation_inputs DROP COLUMN submitting_local_user_id;
ALTER TABLE users ALTER COLUMN email_key SET NOT NULL;
ALTER TABLE users ALTER COLUMN delivery_email SET NOT NULL;
ALTER TABLE users ALTER COLUMN password_hash SET NOT NULL;
ALTER TABLE users DROP COLUMN identity_kind;
DROP TABLE standalone_agent_workspaces;
DROP TABLE standalone_installations;

CREATE TEMP TABLE _standalone_downgrade_guard (safe INTEGER NOT NULL CHECK (safe=1));
INSERT INTO _standalone_downgrade_guard
SELECT NOT EXISTS (SELECT 1 FROM connector_connections WHERE local_agent_id IS NOT NULL)
   AND NOT EXISTS (SELECT 1 FROM local_agent_executions);
DROP TABLE _standalone_downgrade_guard;

CREATE TABLE connector_connections_by_computer (
    computer_id BLOB PRIMARY KEY NOT NULL CHECK(typeof(computer_id)='blob' AND length(computer_id)=16)
        REFERENCES computers(id) ON DELETE CASCADE,
    session_id BLOB NOT NULL UNIQUE CHECK(typeof(session_id)='blob' AND length(session_id)=16),
    control_id BLOB NOT NULL CHECK(typeof(control_id)='blob' AND length(control_id)=16)
        REFERENCES control_instances(id),
    connection_id BLOB NOT NULL UNIQUE CHECK(typeof(connection_id)='blob' AND length(connection_id)=16),
    credential_hash BLOB NOT NULL CHECK(length(credential_hash)=32),
    expires_at BIGINT NOT NULL,
    FOREIGN KEY (session_id,computer_id) REFERENCES connector_sessions(id,computer_id) ON DELETE CASCADE
);
INSERT INTO connector_connections_by_computer(computer_id,session_id,control_id,connection_id,credential_hash,expires_at)
SELECT computer_id,session_id,control_id,connection_id,credential_hash,expires_at FROM connector_connections;
DROP TABLE connector_connections;
ALTER TABLE connector_connections_by_computer RENAME TO connector_connections;
DROP VIEW current_connector_executions;
DROP TABLE local_agent_executions;
DROP INDEX agents_local_execution_target;
