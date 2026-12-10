ALTER TABLE conversation_inputs ADD COLUMN mac_execution_id BLOB CHECK(mac_execution_id IS NULL OR (typeof(mac_execution_id)='blob' AND length(mac_execution_id)=16));
CREATE INDEX mac_conversation_input_execution ON conversation_inputs(mac_execution_id)
    WHERE mac_execution_id IS NOT NULL;
