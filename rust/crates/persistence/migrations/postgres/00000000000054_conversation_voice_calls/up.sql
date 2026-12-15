-- Active device leases and retained original-call attribution share one identity.
-- Native and session references do not own the row: retirement does not erase it.
CREATE TABLE conversation_voice_calls (
    id UUID PRIMARY KEY,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    owner_user_id UUID NOT NULL,
    owner_session_id UUID,
    tab_id TEXT NOT NULL CHECK(length(tab_id) BETWEEN 1 AND 128),
    attempt_id TEXT NOT NULL CHECK(length(attempt_id) BETWEEN 1 AND 128),
    execution_id UUID NOT NULL,
    launch_operation_id UUID NOT NULL,
    authentication_id UUID NOT NULL,
    source_snapshot TEXT NOT NULL CHECK(length(source_snapshot) BETWEEN 1 AND 512),
    native_session_id TEXT NOT NULL CHECK(length(native_session_id) BETWEEN 1 AND 512),
    admitted_at BIGINT NOT NULL CHECK(admitted_at >= 0),
    expires_at BIGINT NOT NULL CHECK(expires_at > admitted_at),
    retired_at BIGINT CHECK(retired_at >= admitted_at),
    UNIQUE(conversation_id,tab_id,attempt_id)
);
CREATE UNIQUE INDEX one_active_voice_call ON conversation_voice_calls(conversation_id)
    WHERE retired_at IS NULL;
