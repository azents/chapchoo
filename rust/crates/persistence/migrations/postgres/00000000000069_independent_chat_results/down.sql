LOCK TABLE conversation_messages,conversation_input_results,conversation_input_text_grants IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM conversation_input_results)
       OR EXISTS (SELECT 1 FROM conversation_input_text_grants) THEN
        RAISE EXCEPTION 'Cannot discard independent delivery result identities';
    END IF;
END;
$$;
DROP TABLE conversation_input_results;
DROP TABLE conversation_input_text_grants;
ALTER TABLE conversation_inputs DROP COLUMN reply_work_key;
DROP INDEX conversation_messages_by_source_input;
ALTER TABLE conversation_messages ADD UNIQUE (source_input_id);
