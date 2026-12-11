CREATE TABLE installation_identity (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    fingerprint BYTEA NOT NULL CHECK (octet_length(fingerprint) = 16)
);
INSERT INTO installation_identity(singleton, fingerprint) VALUES (1, pg_catalog.uuid_send(pg_catalog.gen_random_uuid()));
