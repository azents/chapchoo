CREATE TABLE conversation_chat_activity (
    conversation_id BLOB PRIMARY KEY NOT NULL REFERENCES conversation_native_state(conversation_id) ON DELETE CASCADE CHECK(typeof(conversation_id)='blob' AND length(conversation_id)=16),
    execution_id BLOB NOT NULL CHECK(typeof(execution_id)='blob' AND length(execution_id)=16),
    connection_id BLOB NOT NULL CHECK(typeof(connection_id)='blob' AND length(connection_id)=16),
    source_snapshot TEXT NOT NULL,
    native_session_id TEXT NOT NULL,
    position_ordinal INTEGER NOT NULL,
    work_id TEXT,
    sample_sequence INTEGER NOT NULL CHECK(sample_sequence > 0),
    expires_at INTEGER NOT NULL,
    activity TEXT CHECK(activity IN ('THINKING','COMPUTER','WRITING','EXTERNAL','OTHER_BUILTIN')),
    integration_id BLOB CHECK(integration_id IS NULL OR (typeof(integration_id)='blob' AND length(integration_id)=16 AND activity IS NOT NULL AND activity='EXTERNAL')),
    CHECK(activity IS NULL OR work_id IS NOT NULL)
);
