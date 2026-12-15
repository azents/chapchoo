-- Existing Mac placements must be explicitly reprovisioned before this epoch.
CREATE TABLE mac_workspace_epoch_guard (legacy_rows BIGINT NOT NULL CHECK (legacy_rows = 0));
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM mac_agent_workspaces;
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM standalone_agent_workspaces;
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM chat_attachment_originals o
    JOIN computers c ON c.id=o.computer_id WHERE c.kind='LOCAL' OR o.identity_kind='macos-token-v2';
DROP TABLE mac_workspace_epoch_guard;
ALTER TABLE mac_agent_workspaces RENAME COLUMN witness TO binding_digest;

CREATE TABLE mac_workspace_moves (
  computer_id BLOB NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
  move_id TEXT NOT NULL,
  request_digest BLOB NOT NULL,
  ended BOOLEAN NOT NULL,
  PRIMARY KEY (computer_id, move_id)
);
CREATE UNIQUE INDEX mac_workspace_one_move ON mac_workspace_moves(computer_id) WHERE NOT ended;

DROP TRIGGER require_chat_attachment_original_scope;
DROP TRIGGER keep_chat_attachment_original;
ALTER TABLE chat_attachment_originals RENAME TO prior_originals;
CREATE TABLE chat_attachment_originals (
    attachment_id BLOB PRIMARY KEY NOT NULL,
    message_id BLOB NOT NULL,
    computer_id BLOB NOT NULL CHECK(typeof(computer_id)='blob' AND length(computer_id)=16),
    original_path TEXT NOT NULL,
    identity_kind TEXT NOT NULL CHECK(typeof(identity_kind)='text' AND length(CAST(identity_kind AS BLOB)) BETWEEN 1 AND 64 AND instr(identity_kind,char(0))=0),
    volume_identity BLOB NOT NULL CHECK(typeof(volume_identity)='blob' AND length(volume_identity) BETWEEN 1 AND 1024),
    file_identity BLOB NOT NULL CHECK(typeof(file_identity)='blob' AND length(file_identity) BETWEEN 1 AND 1024),
    CHECK(typeof(original_path)='text' AND ((identity_kind='macos-token-v2' AND original_path='' AND length(volume_identity)=16 AND length(file_identity)=16) OR (identity_kind<>'macos-token-v2' AND substr(original_path,1,1)='/' AND length(CAST(original_path AS BLOB)) BETWEEN 2 AND 4096 AND instr(original_path,char(0))=0))),
    FOREIGN KEY(attachment_id,message_id) REFERENCES chat_attachments(id,message_id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE TRIGGER require_chat_attachment_original_scope BEFORE INSERT ON chat_attachment_originals
FOR EACH ROW
WHEN EXISTS(SELECT 1 FROM chat_attachment_originals WHERE attachment_id=NEW.attachment_id)
    OR NOT EXISTS(
        SELECT 1 FROM chat_attachments f JOIN conversations c ON c.id=f.conversation_id
        JOIN agents a ON a.id=c.agent_id
        WHERE f.id=NEW.attachment_id AND f.message_id=NEW.message_id AND a.computer_id=NEW.computer_id
          AND ((a.computer_kind='LOCAL')=(NEW.identity_kind='macos-token-v2'))
    )
BEGIN
    SELECT RAISE(ABORT,'Chat original requires its exact receipt and Computer');
END;
CREATE TRIGGER keep_chat_attachment_original BEFORE UPDATE ON chat_attachment_originals
BEGIN
    SELECT RAISE(ABORT,'Chat original reference is immutable');
END;
INSERT INTO chat_attachment_originals SELECT * FROM prior_originals;
DROP TABLE prior_originals;
