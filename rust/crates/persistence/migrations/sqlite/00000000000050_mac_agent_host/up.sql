CREATE TABLE mac_computer_bindings (
    computer_id BLOB PRIMARY KEY NOT NULL CHECK(typeof(computer_id)='blob' AND length(computer_id)=16),
    owner_user_id BLOB NOT NULL CHECK(typeof(owner_user_id)='blob' AND length(owner_user_id)=16),
    computer_kind TEXT NOT NULL DEFAULT 'LOCAL' CHECK(computer_kind='LOCAL'),
    proof_digest BLOB NOT NULL CHECK(length(proof_digest)=32),
    UNIQUE(owner_user_id,proof_digest),
    FOREIGN KEY(computer_id,owner_user_id,computer_kind)
        REFERENCES computers(id,owner_user_id,kind) ON DELETE CASCADE
);

CREATE TABLE mac_agent_workspaces (
    agent_id BLOB PRIMARY KEY NOT NULL CHECK(typeof(agent_id)='blob' AND length(agent_id)=16),
    computer_id BLOB NOT NULL CHECK(typeof(computer_id)='blob' AND length(computer_id)=16)
        REFERENCES mac_computer_bindings(computer_id),
    computer_kind TEXT NOT NULL DEFAULT 'LOCAL' CHECK(computer_kind='LOCAL'),
    state TEXT NOT NULL CHECK(state IN ('PENDING','READY','FAILED')),
    witness BLOB CHECK(witness IS NULL OR length(witness)=32),
    CHECK((state='READY')=(witness IS NOT NULL)),
    FOREIGN KEY(agent_id,computer_id,computer_kind)
        REFERENCES agents(id,computer_id,computer_kind) ON DELETE CASCADE
);

CREATE TABLE mac_execution_accounts (
    execution_id BLOB PRIMARY KEY NOT NULL REFERENCES computer_executions(id) ON DELETE CASCADE,
    agent_id BLOB NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    account_session_id BLOB REFERENCES auth_sessions(id) ON DELETE SET NULL,
    request_id TEXT NOT NULL,
    expected_execution_id BLOB,
    UNIQUE(agent_id,request_id)
);
