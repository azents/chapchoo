LOCK TABLE installation_settings IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM installation_settings WHERE section = 'PUSH_DELIVERY') THEN
        RAISE EXCEPTION 'Cannot downgrade with retained push delivery settings';
    END IF;
END $$;
ALTER TABLE installation_settings DROP CONSTRAINT installation_settings_section_check,
    ADD CONSTRAINT installation_settings_section_check
        CHECK (section IN ('SESSION_POLICY', 'BLOB_STORAGE', 'COMPUTER_DISPLAY'));
