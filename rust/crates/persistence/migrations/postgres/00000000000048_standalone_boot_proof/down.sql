DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM local_agent_executions WHERE boot_identity IS NOT NULL OR boot_signature IS NOT NULL) THEN
        RAISE EXCEPTION 'Cannot downgrade with retained Standalone boot evidence';
    END IF;
END
$$;

ALTER TABLE local_agent_executions DROP COLUMN boot_signature;
ALTER TABLE local_agent_executions DROP COLUMN boot_identity;
