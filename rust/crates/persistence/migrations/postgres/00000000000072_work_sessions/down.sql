LOCK TABLE agent_tasks, work_session_assignments, work_sessions, agent_work_session_limits
    IN ACCESS EXCLUSIVE MODE;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM work_session_assignments)
        OR EXISTS (SELECT 1 FROM work_sessions)
        OR EXISTS (SELECT 1 FROM agent_work_session_limits) THEN
        RAISE EXCEPTION 'Cannot downgrade while delegated work or session settings exist';
    END IF;
END;
$$;

DROP TABLE agent_work_session_limits;
DROP TABLE work_sessions;
DROP TABLE work_session_assignments;
DROP INDEX agent_tasks_agent_identity;
