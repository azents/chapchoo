CREATE TEMP TABLE check_work_session_timeline (remaining INTEGER NOT NULL CHECK(remaining=0));
INSERT INTO check_work_session_timeline
SELECT EXISTS (SELECT 1 FROM work_session_timeline WHERE item_kind<>'ASSIGNMENT')
    OR EXISTS (SELECT 1 FROM agent_all_work_stops)
    OR EXISTS (SELECT 1 FROM notification_deliveries WHERE work_request_id IS NOT NULL);
DROP TABLE check_work_session_timeline;

CREATE TABLE scoped_notification_deliveries (
    id INTEGER PRIMARY KEY,
    registration_id BLOB NOT NULL,
    generation BIGINT NOT NULL,
    conversation_id BLOB NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    message_id BLOB,
    request_occurrence_id TEXT,
    due_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL CHECK(expires_at > due_at),
    claim_id BLOB,
    lease_until BIGINT,
    handing_off BOOLEAN NOT NULL DEFAULT FALSE,
    CHECK((message_id IS NULL) <> (request_occurrence_id IS NULL)),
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
SELECT id,registration_id,generation,conversation_id,message_id,request_occurrence_id,due_at,expires_at,claim_id,lease_until,handing_off FROM notification_deliveries WHERE work_request_id IS NULL;
DROP TABLE notification_deliveries;
ALTER TABLE scoped_notification_deliveries RENAME TO notification_deliveries;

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

DROP INDEX work_session_request_notification_id;
ALTER TABLE work_session_requests DROP COLUMN notification_id;

DROP TABLE agent_all_work_stops;
DROP TABLE work_session_timeline_fields;
DROP TABLE work_session_timeline;
