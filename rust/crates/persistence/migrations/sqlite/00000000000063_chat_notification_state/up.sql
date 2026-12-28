CREATE TABLE conversation_read_positions (
    owner_user_id BLOB NOT NULL CHECK(typeof(owner_user_id)='blob' AND length(owner_user_id)=16) REFERENCES users(id) ON DELETE CASCADE,
    conversation_id BLOB NOT NULL CHECK(typeof(conversation_id)='blob' AND length(conversation_id)=16) REFERENCES conversations(id) ON DELETE CASCADE,
    receipt_order BIGINT NOT NULL CHECK(receipt_order >= 0),
    PRIMARY KEY(conversation_id, owner_user_id)
);

-- The migration records a baseline without emitting notifications for history.
INSERT INTO conversation_read_positions(owner_user_id,conversation_id,receipt_order)
SELECT a.owner_user_id,c.id,COALESCE(h.last_order,0)
FROM conversations c
JOIN agents a ON a.id=c.agent_id
LEFT JOIN conversation_message_heads h ON h.conversation_id=c.id;

CREATE INDEX incoming_messages_by_conversation
ON conversation_messages(conversation_id,receipt_order)
WHERE role='AGENT';

CREATE TABLE agent_notification_mutes (
    owner_user_id BLOB NOT NULL CHECK(typeof(owner_user_id)='blob' AND length(owner_user_id)=16) REFERENCES users(id) ON DELETE CASCADE,
    agent_id BLOB NOT NULL CHECK(typeof(agent_id)='blob' AND length(agent_id)=16) REFERENCES agents(id) ON DELETE CASCADE,
    PRIMARY KEY(agent_id, owner_user_id)
);
