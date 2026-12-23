CREATE TABLE github_app_registrations (
    id BLOB PRIMARY KEY NOT NULL CHECK (typeof(id) = 'blob' AND length(id) = 16),
    owner_user_id BLOB REFERENCES users(id) ON DELETE CASCADE,
    owner_team_id BLOB REFERENCES teams(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 128),
    client_id TEXT NOT NULL CHECK (length(client_id) BETWEEN 1 AND 128),
    revision TEXT NOT NULL CHECK (length(revision) BETWEEN 1 AND 128),
    client_secret_nonce BLOB CHECK (length(client_secret_nonce) = 24),
    client_secret_ciphertext BLOB CHECK (length(client_secret_ciphertext) BETWEEN 17 AND 8208),
    withdrawn_at INTEGER,
    withdrawal_request_id TEXT,
    withdrawal_prior_revision TEXT,
    CHECK ((withdrawn_at IS NULL) = (client_secret_nonce IS NOT NULL)),
    CHECK ((client_secret_nonce IS NULL) = (client_secret_ciphertext IS NULL)),
    CHECK ((withdrawn_at IS NULL) = (withdrawal_request_id IS NULL)),
    CHECK ((withdrawal_request_id IS NULL) = (withdrawal_prior_revision IS NULL)),
    CHECK ((owner_user_id IS NOT NULL) <> (owner_team_id IS NOT NULL))
);
CREATE INDEX github_app_registrations_by_user ON github_app_registrations(owner_user_id,id);
CREATE INDEX github_app_registrations_by_team ON github_app_registrations(owner_team_id,id);

CREATE TABLE github_app_registration_requests (
    actor_user_id BLOB NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL CHECK (length(request_id) BETWEEN 1 AND 128),
    registration_id BLOB NOT NULL REFERENCES github_app_registrations(id) ON DELETE CASCADE,
    fingerprint BLOB NOT NULL CHECK (length(fingerprint) = 32),
    revision TEXT NOT NULL CHECK (length(revision) BETWEEN 1 AND 128),
    PRIMARY KEY (actor_user_id, request_id)
);

CREATE TABLE github_app_user_grants (
    id BLOB PRIMARY KEY NOT NULL CHECK (typeof(id) = 'blob' AND length(id) = 16),
    user_id BLOB NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    registration_id BLOB NOT NULL REFERENCES github_app_registrations(id) ON DELETE CASCADE,
    github_actor_id TEXT NOT NULL CHECK (length(github_actor_id) BETWEEN 1 AND 20),
    login TEXT NOT NULL CHECK (length(login) BETWEEN 1 AND 128),
    revision TEXT NOT NULL CHECK (length(revision) BETWEEN 1 AND 128),
    token_nonce BLOB NOT NULL CHECK (length(token_nonce) = 24),
    token_ciphertext BLOB NOT NULL CHECK (length(token_ciphertext) BETWEEN 17 AND 65552),
    expires_at INTEGER,
    refresh_until INTEGER,
    refresh_claim TEXT,
    refresh_dispatched INTEGER NOT NULL DEFAULT FALSE,
    refresh_failed INTEGER NOT NULL DEFAULT FALSE,
    CHECK ((refresh_claim IS NULL) = (refresh_until IS NULL)),
    CHECK (NOT refresh_dispatched OR refresh_claim IS NOT NULL),
    CHECK (NOT refresh_failed OR refresh_until IS NULL),
    UNIQUE (user_id, registration_id, github_actor_id)
);

CREATE TABLE github_device_sessions (
    id BLOB PRIMARY KEY NOT NULL CHECK (typeof(id) = 'blob' AND length(id) = 16),
    user_id BLOB NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL CHECK (length(request_id) BETWEEN 1 AND 128),
    registration_id BLOB NOT NULL REFERENCES github_app_registrations(id) ON DELETE CASCADE,
    registration_revision TEXT NOT NULL CHECK (length(registration_revision) BETWEEN 1 AND 128),
    original_grant_id BLOB REFERENCES github_app_user_grants(id) ON DELETE CASCADE,
    original_grant_revision TEXT,
    phase TEXT NOT NULL CHECK (phase IN ('ISSUING','PENDING','POLLING','SUCCEEDED','FAILED','CANCELLED')),
    expires_at INTEGER NOT NULL CHECK (expires_at >= 0),
    next_poll_at INTEGER NOT NULL CHECK (next_poll_at >= 0),
    interval_ms INTEGER NOT NULL CHECK (interval_ms BETWEEN 1000 AND 1800000),
    device_nonce BLOB,
    device_ciphertext BLOB,
    poll_id TEXT,
    poll_until BIGINT,
    grant_id BLOB REFERENCES github_app_user_grants(id) ON DELETE CASCADE,
    failure TEXT CHECK (failure IN ('EXPIRED','ACCESS','PROVIDER','SUPERSEDED','MISSING_RESULT','CONFIGURATION')),
    CHECK ((original_grant_id IS NULL) = (original_grant_revision IS NULL)),
    CHECK ((phase = 'POLLING') = (poll_id IS NOT NULL)),
    CHECK ((poll_id IS NULL) = (poll_until IS NULL)),
    CHECK ((phase = 'FAILED') = (failure IS NOT NULL)),
    CHECK ((phase = 'SUCCEEDED') = (grant_id IS NOT NULL)),
    CHECK ((phase IN ('PENDING','POLLING')) = (device_nonce IS NOT NULL AND device_ciphertext IS NOT NULL)),
    CHECK ((device_nonce IS NULL) = (device_ciphertext IS NULL)),
    CHECK (device_nonce IS NULL OR length(device_nonce) = 24),
    CHECK (device_ciphertext IS NULL OR length(device_ciphertext) BETWEEN 17 AND 65552),
    UNIQUE (user_id, request_id)
);
CREATE INDEX github_device_sessions_expiry ON github_device_sessions(expires_at,phase);

CREATE UNIQUE INDEX agent_github_integration_unique ON agent_integrations(agent_id) WHERE kind='GITHUB';
CREATE TABLE agent_github_app_bindings (
    agent_id BLOB PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
    integration_id BLOB NOT NULL UNIQUE REFERENCES agent_integrations(id) ON DELETE CASCADE,
    user_grant_id BLOB REFERENCES github_app_user_grants(id),
    app_id TEXT CHECK (length(app_id) BETWEEN 1 AND 20),
    private_key_nonce BLOB CHECK (length(private_key_nonce)=24),
    private_key_ciphertext BLOB CHECK (length(private_key_ciphertext) BETWEEN 17 AND 8208),
    installation_id TEXT NOT NULL CHECK (length(installation_id) BETWEEN 1 AND 20),
    scope TEXT NOT NULL CHECK (length(scope) BETWEEN 1 AND 16384),
    actor_id TEXT NOT NULL CHECK (length(actor_id) BETWEEN 1 AND 20),
    login TEXT NOT NULL CHECK (length(login) BETWEEN 1 AND 128),
    computer_authentication INTEGER NOT NULL,
    CHECK ((user_grant_id IS NULL) = (app_id IS NOT NULL)),
    CHECK ((app_id IS NOT NULL) = (private_key_nonce IS NOT NULL)),
    CHECK ((app_id IS NOT NULL) = (private_key_ciphertext IS NOT NULL))
);
CREATE INDEX agent_github_app_bindings_by_grant ON agent_github_app_bindings(user_grant_id);
