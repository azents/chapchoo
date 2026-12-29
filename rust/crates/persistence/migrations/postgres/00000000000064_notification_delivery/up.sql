CREATE TABLE notification_registrations (
    id UUID PRIMARY KEY NOT NULL,
    owner_user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    session_id UUID REFERENCES auth_sessions(id) ON DELETE CASCADE,
    connection_id TEXT NOT NULL CHECK(length(connection_id) BETWEEN 1 AND 128),
    installation_id TEXT NOT NULL CHECK(length(installation_id) BETWEEN 1 AND 128),
    generation BIGINT NOT NULL CHECK(generation > 0),
    transport TEXT NOT NULL CHECK(transport IN ('LOCAL','APNS','FORWARDER')),
    choice_id TEXT NOT NULL CHECK(length(choice_id) BETWEEN 1 AND 128),
    envelope_key BYTEA,
    provider_registration BYTEA,
    expires_at BIGINT NOT NULL,
    UNIQUE(owner_user_id,connection_id,installation_id),
    UNIQUE(id,generation),
    CHECK(
        (transport='LOCAL' AND envelope_key IS NULL AND provider_registration IS NULL)
        OR (transport<>'LOCAL' AND envelope_key IS NOT NULL AND provider_registration IS NOT NULL)
    )
);

CREATE INDEX notification_registrations_by_owner
ON notification_registrations(owner_user_id,expires_at);

CREATE TABLE notification_deliveries (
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
