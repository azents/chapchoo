CREATE TEMP TABLE _standalone_boot_downgrade_guard (safe INTEGER NOT NULL CHECK (safe=1));
INSERT INTO _standalone_boot_downgrade_guard
SELECT NOT EXISTS (
    SELECT 1 FROM local_agent_executions WHERE boot_identity IS NOT NULL OR boot_signature IS NOT NULL
);
DROP TABLE _standalone_boot_downgrade_guard;

ALTER TABLE local_agent_executions DROP COLUMN boot_signature;
ALTER TABLE local_agent_executions DROP COLUMN boot_identity;
