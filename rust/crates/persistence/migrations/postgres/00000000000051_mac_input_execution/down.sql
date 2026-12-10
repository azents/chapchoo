DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM conversation_inputs WHERE mac_execution_id IS NOT NULL) THEN
        RAISE EXCEPTION 'Retained Mac input execution bindings prevent downgrade';
    END IF;
END;
$$;
DROP INDEX mac_conversation_input_execution;
ALTER TABLE conversation_inputs DROP COLUMN mac_execution_id;
