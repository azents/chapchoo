ALTER TABLE connector_connections ADD COLUMN work_sessions BOOLEAN NOT NULL DEFAULT FALSE;

ALTER TABLE work_session_assignments ADD COLUMN arrival BIGINT NOT NULL DEFAULT 0 CHECK(arrival >= 0);
WITH ordered AS (
    SELECT id, row_number() OVER (PARTITION BY agent_id ORDER BY created_at,id) AS arrival
    FROM work_session_assignments
)
UPDATE work_session_assignments
SET arrival=(SELECT ordered.arrival FROM ordered WHERE ordered.id=work_session_assignments.id);
CREATE UNIQUE INDEX work_session_arrival ON work_session_assignments (agent_id, arrival);

CREATE TABLE work_session_executions (
    id BLOB NOT NULL CHECK(typeof(id)='blob' AND length(id)=16) PRIMARY KEY,
    session_id BLOB NOT NULL CHECK(typeof(session_id)='blob' AND length(session_id)=16) REFERENCES work_sessions(id) ON DELETE CASCADE,
    execution_id BLOB NOT NULL CHECK(typeof(execution_id)='blob' AND length(execution_id)=16),
    connection_id BLOB NOT NULL CHECK(typeof(connection_id)='blob' AND length(connection_id)=16),
    state TEXT NOT NULL CHECK(state IN ('RESERVED','STARTING','RUNNING','FINISHED','FAILED','UNCERTAIN','STOPPED','INTERRUPTED')),
    lease_until BIGINT NOT NULL,
    attempt BIGINT NOT NULL CHECK(attempt > 0),
    stop_requested_at BIGINT,
    thread_id TEXT,
    snapshot_id TEXT,
    CHECK((thread_id IS NULL) = (snapshot_id IS NULL)),
    CHECK(state NOT IN ('RUNNING','FINISHED') OR thread_id IS NOT NULL),
    CHECK(state NOT IN ('RESERVED','STARTING') OR thread_id IS NULL)
);
CREATE UNIQUE INDEX work_session_active_execution ON work_session_executions (session_id)
WHERE state IN ('RESERVED','STARTING','RUNNING','UNCERTAIN');

CREATE UNIQUE INDEX work_session_execution_history ON work_session_executions (session_id,attempt);

CREATE TABLE work_session_capture_events (
    session_id BLOB NOT NULL REFERENCES work_sessions(id) ON DELETE CASCADE,
    snapshot_id TEXT NOT NULL,
    ordinal BIGINT NOT NULL CHECK(ordinal > 0),
    occurrence TEXT NOT NULL,
    fingerprint BLOB NOT NULL CHECK(length(fingerprint)=32),
    display_records BLOB NOT NULL,
    PRIMARY KEY (session_id,snapshot_id,ordinal),
    UNIQUE (session_id,snapshot_id,occurrence)
);

CREATE TABLE work_session_requests (
    generation_id BLOB NOT NULL REFERENCES work_session_executions(id) ON DELETE CASCADE,
    responder_token TEXT NOT NULL,
    ordinal BIGINT NOT NULL CHECK(ordinal > 0),
    occurrence TEXT NOT NULL,
    request_kind TEXT NOT NULL CHECK(request_kind IN ('PERMISSION','FORM')),
    question BLOB NOT NULL,
    deadline_at BIGINT,
    closed BOOLEAN NOT NULL DEFAULT FALSE,
    answer BLOB,
    claimed BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (generation_id,responder_token),
    UNIQUE (generation_id,ordinal,occurrence),
    CHECK((request_kind='PERMISSION')=(deadline_at IS NOT NULL)),
    CHECK(NOT claimed OR answer IS NOT NULL)
);
