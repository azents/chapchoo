CREATE TEMP TABLE blob_settings_downgrade_guard (safe INTEGER NOT NULL CHECK (safe = 1));
INSERT INTO blob_settings_downgrade_guard
SELECT NOT EXISTS (SELECT 1 FROM installation_settings WHERE section = 'BLOB_STORAGE')
    AND NOT EXISTS (SELECT 1 FROM chat_attachment_blob_binding WHERE location_digest IS NOT NULL);
DROP TABLE blob_settings_downgrade_guard;
ALTER TABLE installation_settings RENAME TO installation_settings_previous;
CREATE TABLE installation_settings (
    section TEXT NOT NULL PRIMARY KEY CHECK (section = 'SESSION_POLICY'),
    schema_version INTEGER NOT NULL CHECK (typeof(schema_version) = 'integer' AND schema_version BETWEEN 1 AND 2147483647),
    revision INTEGER NOT NULL CHECK (typeof(revision) = 'integer' AND revision > 0),
    public_payload TEXT NOT NULL CHECK (typeof(public_payload) = 'text' AND length(public_payload) BETWEEN 2 AND 65536),
    ciphertext BLOB,
    nonce BLOB,
    field_metadata TEXT NOT NULL CHECK (typeof(field_metadata) = 'text' AND length(field_metadata) BETWEEN 2 AND 65536),
    CHECK ((ciphertext IS NULL) = (nonce IS NULL)),
    CHECK (nonce IS NULL OR (typeof(nonce) = 'blob' AND length(nonce) = 24)),
    CHECK (ciphertext IS NULL OR (typeof(ciphertext) = 'blob' AND length(ciphertext) BETWEEN 17 AND 65552))
);
INSERT INTO installation_settings (section, schema_version, revision, public_payload, ciphertext, nonce, field_metadata)
SELECT section, schema_version, revision, public_payload, ciphertext, nonce, field_metadata FROM installation_settings_previous;
DROP TABLE installation_settings_previous;
DROP TABLE chat_attachment_blob_binding;
