CREATE TABLE work_session_timeline (
    session_id UUID NOT NULL REFERENCES work_sessions(id) ON DELETE CASCADE,
    ordinal BIGINT NOT NULL CHECK(ordinal > 0),
    item_kind TEXT NOT NULL CHECK(item_kind IN ('ASSIGNMENT','OWNER','AGENT','ASSISTANT','TOOL','PLAN','NOTICE')),
    item_id TEXT NOT NULL,
    instruction_id UUID REFERENCES work_session_instructions(id) ON DELETE CASCADE,
    PRIMARY KEY(session_id,ordinal),
    UNIQUE(session_id,item_kind,item_id),
    CHECK((item_kind IN ('OWNER','AGENT')) = (instruction_id IS NOT NULL))
);

CREATE TABLE work_session_timeline_fields (
    session_id UUID NOT NULL,
    ordinal BIGINT NOT NULL,
    field TEXT NOT NULL,
    content BYTEA NOT NULL,
    PRIMARY KEY(session_id,ordinal,field),
    FOREIGN KEY(session_id,ordinal) REFERENCES work_session_timeline(session_id,ordinal) ON DELETE CASCADE
);

INSERT INTO work_session_timeline(session_id, ordinal, item_kind, item_id)
SELECT id, 1, 'ASSIGNMENT', 'assignment' FROM work_sessions;

CREATE TABLE agent_all_work_stops (
    agent_id UUID NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL,
    stop_id UUID REFERENCES conversation_stops(id) ON DELETE SET NULL,
    PRIMARY KEY(agent_id, request_id)
);

ALTER TABLE work_session_requests ADD COLUMN notification_id TEXT;
CREATE UNIQUE INDEX work_session_request_notification_id ON work_session_requests(notification_id);

CREATE TABLE scoped_notification_deliveries (
    id BIGSERIAL PRIMARY KEY,
    registration_id UUID NOT NULL,
    generation BIGINT NOT NULL,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    message_id UUID,
    request_occurrence_id TEXT,
    work_request_id TEXT REFERENCES work_session_requests(notification_id) ON DELETE CASCADE,
    due_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL CHECK(expires_at > due_at),
    claim_id UUID,
    lease_until BIGINT,
    handing_off BOOLEAN NOT NULL DEFAULT FALSE,
    CHECK((CASE WHEN message_id IS NULL THEN 0 ELSE 1 END)
        + (CASE WHEN request_occurrence_id IS NULL THEN 0 ELSE 1 END)
        + (CASE WHEN work_request_id IS NULL THEN 0 ELSE 1 END) = 1),
    CHECK((claim_id IS NULL) = (lease_until IS NULL)),
    CHECK(NOT handing_off OR claim_id IS NOT NULL),
    FOREIGN KEY(registration_id,generation)
        REFERENCES notification_registrations(id,generation) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,message_id)
        REFERENCES conversation_messages(conversation_id,id) ON DELETE CASCADE,
    FOREIGN KEY(conversation_id,request_occurrence_id)
        REFERENCES conversation_requests(conversation_id,occurrence_id) ON DELETE CASCADE
);
INSERT INTO scoped_notification_deliveries (id,registration_id,generation,conversation_id,message_id,request_occurrence_id,due_at,expires_at,claim_id,lease_until,handing_off)
SELECT id,registration_id,generation,conversation_id,message_id,request_occurrence_id,due_at,expires_at,claim_id,lease_until,handing_off FROM notification_deliveries;
DROP TABLE notification_deliveries;
ALTER TABLE scoped_notification_deliveries RENAME TO notification_deliveries;

SELECT setval(pg_get_serial_sequence('notification_deliveries','id'),
    COALESCE((SELECT MAX(id) FROM notification_deliveries),1),
    EXISTS(SELECT 1 FROM notification_deliveries));

CREATE UNIQUE INDEX delivered_generation_message
ON notification_deliveries(registration_id,generation,message_id)
WHERE message_id IS NOT NULL;

CREATE UNIQUE INDEX delivered_generation_request
ON notification_deliveries(registration_id,generation,conversation_id,request_occurrence_id)
WHERE request_occurrence_id IS NOT NULL;

CREATE INDEX notification_deliveries_by_due
ON notification_deliveries(due_at,id) WHERE NOT handing_off;

CREATE INDEX notification_deliveries_by_expiry
ON notification_deliveries(expires_at,id);

CREATE INDEX notification_deliveries_by_conversation
ON notification_deliveries(conversation_id);

CREATE UNIQUE INDEX delivered_generation_work_request
ON notification_deliveries(registration_id,generation,work_request_id)
WHERE work_request_id IS NOT NULL;
