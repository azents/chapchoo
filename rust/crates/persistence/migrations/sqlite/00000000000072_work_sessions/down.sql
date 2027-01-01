CREATE TEMP TABLE check_work_sessions (remaining INTEGER NOT NULL CHECK(remaining=0));
INSERT INTO check_work_sessions
SELECT EXISTS (SELECT 1 FROM work_session_assignments)
    OR EXISTS (SELECT 1 FROM work_sessions)
    OR EXISTS (SELECT 1 FROM agent_work_session_limits);
DROP TABLE check_work_sessions;

DROP TABLE agent_work_session_limits;
DROP TABLE work_sessions;
DROP TABLE work_session_assignments;
DROP INDEX agent_tasks_agent_identity;
