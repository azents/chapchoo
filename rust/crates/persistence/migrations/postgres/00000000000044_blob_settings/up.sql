ALTER TABLE installation_settings DROP CONSTRAINT installation_settings_section_check,
    ADD CONSTRAINT installation_settings_section_check CHECK (section IN ('SESSION_POLICY', 'BLOB_STORAGE'));
CREATE TABLE chat_attachment_blob_binding (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    location_digest BYTEA CHECK (octet_length(location_digest) = 32)
);
INSERT INTO chat_attachment_blob_binding(singleton) VALUES (1);
