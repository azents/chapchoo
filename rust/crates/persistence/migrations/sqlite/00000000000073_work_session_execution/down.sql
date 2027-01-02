CREATE TEMP TABLE check_work_session_execution (remaining INTEGER NOT NULL CHECK(remaining=0));
INSERT INTO check_work_session_execution SELECT EXISTS (SELECT 1 FROM work_session_executions);
DROP TABLE check_work_session_execution;

DROP TABLE work_session_capture_events;
DROP TABLE work_session_requests;
DROP TABLE work_session_executions;
DROP INDEX work_session_arrival;
ALTER TABLE work_session_assignments DROP COLUMN arrival;
ALTER TABLE connector_connections DROP COLUMN work_sessions;
