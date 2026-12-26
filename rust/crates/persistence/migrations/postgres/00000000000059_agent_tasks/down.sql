DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM agent_task_commands) OR EXISTS (SELECT 1 FROM agent_tasks) THEN
        RAISE EXCEPTION 'Agent task downgrade would discard retained work or command receipts';
    END IF;
END $$;
DROP TABLE agent_task_commands;
DROP TABLE agent_tasks;
