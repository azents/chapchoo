-- Restoring NOT NULL fails while a local identity is still retained.
ALTER TABLE conversation_inputs DROP COLUMN submitting_local_user_id;
ALTER TABLE users
    ALTER COLUMN email_key SET NOT NULL,
    ALTER COLUMN delivery_email SET NOT NULL,
    ALTER COLUMN password_hash SET NOT NULL,
    DROP CONSTRAINT user_identity_kind,
    DROP COLUMN identity_kind;
DROP TABLE standalone_agent_workspaces;
DROP TABLE standalone_installations;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM local_agent_executions)
        OR EXISTS (SELECT 1 FROM connector_connections WHERE local_agent_id IS NOT NULL) THEN
        RAISE EXCEPTION 'Cannot downgrade with retained local Connector authority';
    END IF;
END
$$;
DROP INDEX cloud_connector_routes;
ALTER TABLE connector_connections DROP COLUMN local_agent_id, ADD PRIMARY KEY (computer_id);
DROP VIEW current_connector_executions;
DROP TABLE local_agent_executions;
DROP INDEX agents_local_execution_target;
