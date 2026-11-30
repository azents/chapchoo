CREATE TABLE conversation_chat_activity (
    conversation_id UUID PRIMARY KEY REFERENCES conversation_native_state(conversation_id) ON DELETE CASCADE,
    execution_id UUID NOT NULL,
    connection_id UUID NOT NULL,
    source_snapshot TEXT NOT NULL,
    native_session_id TEXT NOT NULL,
    position_ordinal BIGINT NOT NULL,
    work_id TEXT,
    sample_sequence BIGINT NOT NULL CHECK(sample_sequence > 0),
    expires_at BIGINT NOT NULL,
    activity TEXT CHECK(activity IN ('THINKING','COMPUTER','WRITING','EXTERNAL','OTHER_BUILTIN')),
    integration_id UUID,
    CHECK(integration_id IS NULL OR (activity IS NOT NULL AND activity='EXTERNAL')),
    CHECK(activity IS NULL OR work_id IS NOT NULL)
);
