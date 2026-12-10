CREATE TEMP TABLE _mac_input_downgrade (safe INTEGER NOT NULL CHECK(safe=1));
INSERT INTO _mac_input_downgrade SELECT NOT EXISTS (SELECT 1 FROM conversation_inputs WHERE mac_execution_id IS NOT NULL);
DROP TABLE _mac_input_downgrade;
DROP INDEX mac_conversation_input_execution;
ALTER TABLE conversation_inputs DROP COLUMN mac_execution_id;
