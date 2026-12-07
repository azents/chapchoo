ALTER TABLE local_agent_executions ADD COLUMN boot_identity TEXT;
ALTER TABLE local_agent_executions ADD COLUMN boot_signature BYTEA;
