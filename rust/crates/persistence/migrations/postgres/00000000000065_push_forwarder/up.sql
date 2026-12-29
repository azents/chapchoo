CREATE TABLE push_forwarder_destinations (
    grant_hash BYTEA PRIMARY KEY NOT NULL,
    sender TEXT NOT NULL,
    installation TEXT NOT NULL,
    recipient TEXT NOT NULL,
    protected_token BYTEA NOT NULL,
    expires_at BIGINT NOT NULL,
    bound BOOLEAN NOT NULL DEFAULT FALSE,
    rate_window BIGINT NOT NULL DEFAULT 0,
    rate_count BIGINT NOT NULL DEFAULT 0
);
CREATE INDEX push_forwarder_destination_expiry ON push_forwarder_destinations (expires_at);
