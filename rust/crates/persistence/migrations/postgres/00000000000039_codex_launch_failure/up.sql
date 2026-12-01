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
    conversation_id UUID PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE,
    operation_id UUID NOT NULL,
    execution_id UUID NOT NULL,
    failure_kind TEXT NOT NULL CHECK (failure_kind IN ('SPAWN_FAILED','EXECUTABLE_MISSING'))
);
