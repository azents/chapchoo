-- Existing Mac placements must be explicitly reprovisioned before this epoch.
CREATE TABLE mac_workspace_epoch_guard (legacy_rows BIGINT NOT NULL CHECK (legacy_rows = 0));
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM mac_agent_workspaces;
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM standalone_agent_workspaces;
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM chat_attachment_originals o
    JOIN computers c ON c.id=o.computer_id WHERE c.kind='LOCAL' OR o.identity_kind='macos-token-v2';
DROP TABLE mac_workspace_epoch_guard;
ALTER TABLE mac_agent_workspaces RENAME COLUMN witness TO binding_digest;

CREATE TABLE mac_workspace_moves (
  computer_id UUID NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
  move_id TEXT NOT NULL,
  request_digest BYTEA NOT NULL,
  ended BOOLEAN NOT NULL,
  PRIMARY KEY (computer_id, move_id)
);
CREATE UNIQUE INDEX mac_workspace_one_move ON mac_workspace_moves(computer_id) WHERE NOT ended;

ALTER TABLE chat_attachment_originals DROP CONSTRAINT chat_attachment_originals_original_path_check;
ALTER TABLE chat_attachment_originals ADD CONSTRAINT original_location_shape CHECK (
    (identity_kind='macos-token-v2' AND original_path='' AND length(volume_identity)=16 AND length(file_identity)=16)
    OR (identity_kind<>'macos-token-v2' AND left(original_path,1)='/' AND octet_length(original_path) BETWEEN 2 AND 4096)
);
CREATE FUNCTION enforce_mac_original_kind() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM computers WHERE id=NEW.computer_id AND ((kind='LOCAL')=(NEW.identity_kind='macos-token-v2'))) THEN
        RAISE EXCEPTION 'Original reference does not match Computer kind';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER check_mac_original_kind BEFORE INSERT ON chat_attachment_originals
FOR EACH ROW EXECUTE FUNCTION enforce_mac_original_kind();
