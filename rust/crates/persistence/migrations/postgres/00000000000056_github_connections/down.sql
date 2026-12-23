CREATE TABLE github_connection_downgrade_guard (retained BIGINT NOT NULL CHECK (retained = 0));
INSERT INTO github_connection_downgrade_guard
    SELECT (SELECT count(*) FROM github_user_grants) + (SELECT count(*) FROM agent_github_bindings)
           + (SELECT count(*) FROM agent_github_revisions);
DROP TABLE github_connection_downgrade_guard;
DROP TABLE agent_github_revisions;
DROP TABLE agent_github_bindings;
DROP TABLE github_user_grants;
