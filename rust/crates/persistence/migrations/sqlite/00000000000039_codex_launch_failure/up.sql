ALTER TABLE conversation_input_preparation ADD COLUMN launch_failure TEXT CHECK (
    launch_failure IS NULL OR (
        launch_failure IN ('SPAWN_FAILED','EXECUTABLE_MISSING') AND
        preparation_state='FAILED' AND failure_kind IS NOT NULL AND failure_kind='BEFORE_NATIVE_LAUNCH'
    )
);
ALTER TABLE conversation_startups ADD COLUMN launch_failure TEXT CHECK (
    launch_failure IS NULL OR (
        launch_failure IN ('SPAWN_FAILED','EXECUTABLE_MISSING') AND
        preparation_state='FAILED' AND failure_kind IS NOT NULL AND failure_kind='BEFORE_NATIVE_LAUNCH'
    )
);
CREATE TABLE conversation_codex_launch_failures (
    conversation_id BLOB PRIMARY KEY NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    operation_id BLOB NOT NULL CHECK (typeof(operation_id)='blob' AND length(operation_id)=16),
    execution_id BLOB NOT NULL CHECK (typeof(execution_id)='blob' AND length(execution_id)=16),
    failure_kind TEXT NOT NULL CHECK (failure_kind IN ('SPAWN_FAILED','EXECUTABLE_MISSING'))
);
