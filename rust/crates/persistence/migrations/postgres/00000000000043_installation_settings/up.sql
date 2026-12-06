CREATE TABLE installation_settings (
    section TEXT PRIMARY KEY CHECK (section = 'SESSION_POLICY'),
    schema_version INTEGER NOT NULL CHECK (schema_version > 0),
    revision BIGINT NOT NULL CHECK (revision > 0),
    public_payload TEXT NOT NULL CHECK (length(public_payload) BETWEEN 2 AND 65536),
    ciphertext BYTEA,
    nonce BYTEA,
    field_metadata TEXT NOT NULL CHECK (length(field_metadata) BETWEEN 2 AND 65536),
    CHECK ((ciphertext IS NULL) = (nonce IS NULL)),
    CHECK (nonce IS NULL OR octet_length(nonce) = 24),
    CHECK (ciphertext IS NULL OR octet_length(ciphertext) BETWEEN 17 AND 65552)
);
