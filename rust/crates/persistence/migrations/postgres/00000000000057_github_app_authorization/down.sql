CREATE TABLE github_app_downgrade_guard (retained BIGINT NOT NULL CHECK (retained = 0));
INSERT INTO github_app_downgrade_guard
    SELECT (SELECT count(*) FROM github_app_registrations) + (SELECT count(*) FROM github_app_registration_requests)
           + (SELECT count(*) FROM agent_github_app_bindings) + (SELECT count(*) FROM github_app_user_grants) + (SELECT count(*) FROM github_device_sessions);
DROP TABLE github_app_downgrade_guard;
DROP TABLE agent_github_app_bindings;
DROP INDEX agent_github_integration_unique;
DROP TABLE github_device_sessions;
DROP TABLE github_app_user_grants;
DROP TABLE github_app_registration_requests;
DROP TABLE github_app_registrations;
