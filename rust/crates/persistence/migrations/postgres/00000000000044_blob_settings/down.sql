LOCK TABLE chat_attachment_blob_binding, installation_settings IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM installation_settings WHERE section = 'BLOB_STORAGE')
        OR EXISTS (SELECT 1 FROM chat_attachment_blob_binding WHERE location_digest IS NOT NULL) THEN
        RAISE EXCEPTION 'Cannot downgrade with retained Blob settings or attachment storage binding';
    END IF;
END $$;
ALTER TABLE installation_settings DROP CONSTRAINT installation_settings_section_check,
    ADD CONSTRAINT installation_settings_section_check CHECK (section = 'SESSION_POLICY');
DROP TABLE chat_attachment_blob_binding;
