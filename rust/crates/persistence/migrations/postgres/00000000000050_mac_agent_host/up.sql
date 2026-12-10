CREATE TABLE mac_computer_bindings (
    computer_id UUID PRIMARY KEY NOT NULL,
    owner_user_id UUID NOT NULL,
    computer_kind TEXT NOT NULL DEFAULT 'LOCAL' CHECK(computer_kind='LOCAL'),
    proof_digest BYTEA NOT NULL CHECK(length(proof_digest)=32),
    UNIQUE(owner_user_id,proof_digest),
    FOREIGN KEY(computer_id,owner_user_id,computer_kind)
        REFERENCES computers(id,owner_user_id,kind) ON DELETE CASCADE
);

CREATE TABLE mac_agent_workspaces (
    agent_id UUID PRIMARY KEY NOT NULL,
    computer_id UUID NOT NULL
        REFERENCES mac_computer_bindings(computer_id),
    computer_kind TEXT NOT NULL DEFAULT 'LOCAL' CHECK(computer_kind='LOCAL'),
    state TEXT NOT NULL CHECK(state IN ('PENDING','READY','FAILED')),
    witness BYTEA CHECK(witness IS NULL OR length(witness)=32),
    CHECK((state='READY')=(witness IS NOT NULL)),
    FOREIGN KEY(agent_id,computer_id,computer_kind)
        REFERENCES agents(id,computer_id,computer_kind) ON DELETE CASCADE
);

CREATE TABLE mac_execution_accounts (
    execution_id UUID PRIMARY KEY NOT NULL REFERENCES computer_executions(id) ON DELETE CASCADE,
    agent_id UUID NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    account_session_id UUID REFERENCES auth_sessions(id) ON DELETE SET NULL,
    request_id TEXT NOT NULL,
    expected_execution_id UUID,
    UNIQUE(agent_id,request_id)
);
