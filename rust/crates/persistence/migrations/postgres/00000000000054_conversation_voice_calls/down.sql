CREATE TABLE voice_downgrade_guard (retained BIGINT NOT NULL CHECK(retained=0));
INSERT INTO voice_downgrade_guard SELECT count(*) FROM conversation_voice_calls;
DROP TABLE voice_downgrade_guard;
DROP TABLE conversation_voice_calls;
