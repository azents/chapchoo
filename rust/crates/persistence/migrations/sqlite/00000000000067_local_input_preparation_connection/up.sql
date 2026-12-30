ALTER TABLE project_instruction_evidence ADD COLUMN input_applied_connection_id BLOB
    CHECK (input_applied_connection_id IS NULL OR
           (typeof(input_applied_connection_id) = 'blob' AND length(input_applied_connection_id) = 16 AND applied_at IS NOT NULL));
