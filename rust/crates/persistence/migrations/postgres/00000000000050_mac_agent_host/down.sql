DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM mac_computer_bindings) THEN
        RAISE EXCEPTION 'Cannot downgrade with retained Mac Computer assignments';
    END IF;
END
$$;
DROP TABLE mac_execution_accounts;
DROP TABLE mac_agent_workspaces;
DROP TABLE mac_computer_bindings;
