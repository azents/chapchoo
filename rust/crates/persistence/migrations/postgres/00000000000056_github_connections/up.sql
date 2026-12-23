CREATE TABLE github_user_grants (
    id UUID PRIMARY KEY,
    owner_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL CHECK (length(request_id) BETWEEN 1 AND 128),
    fingerprint BYTEA NOT NULL CHECK (octet_length(fingerprint) = 32),
    actor_id TEXT NOT NULL CHECK (length(actor_id) BETWEEN 1 AND 20),
    login TEXT NOT NULL CHECK (length(login) BETWEEN 1 AND 128),
    token_nonce BYTEA NOT NULL CHECK (octet_length(token_nonce) = 24),
    token_ciphertext BYTEA NOT NULL CHECK (octet_length(token_ciphertext) BETWEEN 17 AND 8208),
    created_at BIGINT NOT NULL CHECK (created_at >= 0),
    UNIQUE (owner_id, request_id),
    UNIQUE (id, owner_id)
);

CREATE TABLE agent_github_bindings (
    agent_id UUID PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
    integration_id UUID NOT NULL UNIQUE REFERENCES agent_integrations(id) ON DELETE CASCADE,
    owner_id UUID NOT NULL,
    grant_id UUID NOT NULL,
    computer_authentication BOOLEAN NOT NULL,
    FOREIGN KEY (grant_id, owner_id) REFERENCES github_user_grants(id, owner_id) ON DELETE CASCADE
);
CREATE INDEX agent_github_bindings_by_grant ON agent_github_bindings(grant_id);

CREATE TABLE agent_github_revisions (
    agent_id UUID PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
    revision TEXT NOT NULL CHECK (length(revision) BETWEEN 1 AND 128)
);
