ALTER TABLE project_instruction_evidence ADD COLUMN input_applied_connection_id UUID
    CHECK (input_applied_connection_id IS NULL OR applied_at IS NOT NULL);
