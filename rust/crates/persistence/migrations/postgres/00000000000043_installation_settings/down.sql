LOCK TABLE installation_settings IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM installation_settings) THEN
        RAISE EXCEPTION 'Cannot downgrade with retained installation settings';
    END IF;
END $$;
DROP TABLE installation_settings;
