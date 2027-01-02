LOCK TABLE work_session_assignments, work_sessions, work_session_executions IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM work_session_executions) THEN
        RAISE EXCEPTION 'Cannot downgrade while delegated work execution evidence exists';
    END IF;
END;
$$;

DROP TABLE work_session_capture_events;
DROP TABLE work_session_requests;
DROP TABLE work_session_executions;
DROP INDEX work_session_arrival;
ALTER TABLE work_session_assignments DROP COLUMN arrival;
ALTER TABLE connector_connections DROP COLUMN work_sessions;
