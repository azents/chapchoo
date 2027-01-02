LOCK TABLE work_session_timeline, agent_all_work_stops, notification_deliveries IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM work_session_timeline WHERE item_kind<>'ASSIGNMENT')
        OR EXISTS (SELECT 1 FROM agent_all_work_stops)
        OR EXISTS (SELECT 1 FROM notification_deliveries WHERE work_request_id IS NOT NULL) THEN
        RAISE EXCEPTION 'Cannot downgrade while work session history, stop or notification evidence exists';
    END IF;
END;
$$;

CREATE TABLE scoped_notification_deliveries (
    id BIGSERIAL PRIMARY KEY,
    registration_id UUID NOT NULL,
    generation BIGINT NOT NULL,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    message_id UUID,
    request_occurrence_id TEXT,
    due_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL CHECK(expires_at > due_at),
    claim_id UUID,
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

DROP INDEX work_session_request_notification_id;
ALTER TABLE work_session_requests DROP COLUMN notification_id;

DROP TABLE agent_all_work_stops;
DROP TABLE work_session_timeline_fields;
DROP TABLE work_session_timeline;
