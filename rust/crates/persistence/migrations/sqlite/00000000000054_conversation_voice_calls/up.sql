-- Use the same non-owning original-source references as PostgreSQL.
CREATE TABLE conversation_voice_calls (
    id BLOB PRIMARY KEY NOT NULL CHECK(typeof(id)='blob' AND length(id)=16),
    conversation_id BLOB NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    owner_user_id BLOB NOT NULL CHECK(typeof(owner_user_id)='blob' AND length(owner_user_id)=16),
    owner_session_id BLOB CHECK(owner_session_id IS NULL OR (typeof(owner_session_id)='blob' AND length(owner_session_id)=16)),
    tab_id TEXT NOT NULL CHECK(length(tab_id) BETWEEN 1 AND 128),
    attempt_id TEXT NOT NULL CHECK(length(attempt_id) BETWEEN 1 AND 128),
    execution_id BLOB NOT NULL CHECK(typeof(execution_id)='blob' AND length(execution_id)=16),
    launch_operation_id BLOB NOT NULL CHECK(typeof(launch_operation_id)='blob' AND length(launch_operation_id)=16),
    authentication_id BLOB NOT NULL CHECK(typeof(authentication_id)='blob' AND length(authentication_id)=16),
    source_snapshot TEXT NOT NULL CHECK(length(source_snapshot) BETWEEN 1 AND 512),
    native_session_id TEXT NOT NULL CHECK(length(native_session_id) BETWEEN 1 AND 512),
    admitted_at BIGINT NOT NULL CHECK(typeof(admitted_at)='integer' AND admitted_at >= 0),
    expires_at BIGINT NOT NULL CHECK(typeof(expires_at)='integer' AND expires_at > admitted_at),
    retired_at BIGINT CHECK(retired_at IS NULL OR (typeof(retired_at)='integer' AND retired_at >= admitted_at)),
    UNIQUE(conversation_id,tab_id,attempt_id)
) WITHOUT ROWID;
CREATE UNIQUE INDEX one_active_voice_call ON conversation_voice_calls(conversation_id)
    WHERE retired_at IS NULL;
