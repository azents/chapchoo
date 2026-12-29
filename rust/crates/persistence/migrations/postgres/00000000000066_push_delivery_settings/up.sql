ALTER TABLE installation_settings DROP CONSTRAINT installation_settings_section_check,
    ADD CONSTRAINT installation_settings_section_check
        CHECK (section IN ('SESSION_POLICY', 'BLOB_STORAGE', 'COMPUTER_DISPLAY', 'PUSH_DELIVERY'));
