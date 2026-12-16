CREATE TABLE caption_downgrade_guard (retained BIGINT NOT NULL CHECK(retained=0));
INSERT INTO caption_downgrade_guard SELECT count(*) FROM conversation_voice_captions;
DROP TABLE caption_downgrade_guard;
DROP VIEW conversation_chat_history;
DROP TABLE conversation_voice_captions;
DROP INDEX voice_call_chat_identity;
