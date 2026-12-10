ALTER TABLE conversation_inputs ADD COLUMN mac_execution_id UUID;
CREATE INDEX mac_conversation_input_execution ON conversation_inputs(mac_execution_id)
    WHERE mac_execution_id IS NOT NULL;
