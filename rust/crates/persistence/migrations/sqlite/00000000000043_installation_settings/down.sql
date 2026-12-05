CREATE TEMP TABLE installation_settings_downgrade_guard (
    safe INTEGER NOT NULL CHECK (safe = 1)
);
INSERT INTO installation_settings_downgrade_guard
SELECT NOT EXISTS (SELECT 1 FROM installation_settings);
DROP TABLE installation_settings_downgrade_guard;
DROP TABLE installation_settings;
