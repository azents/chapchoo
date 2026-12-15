CREATE TABLE mac_workspace_epoch_guard (active_rows BIGINT NOT NULL CHECK (active_rows = 0));
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM mac_workspace_moves;
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM mac_agent_workspaces;
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM standalone_agent_workspaces;
INSERT INTO mac_workspace_epoch_guard SELECT COUNT(*) FROM chat_attachment_originals o
    JOIN computers c ON c.id=o.computer_id WHERE c.kind='LOCAL' OR o.identity_kind='macos-token-v2';
DROP TABLE mac_workspace_epoch_guard;
DROP TABLE mac_workspace_moves;
ALTER TABLE mac_agent_workspaces RENAME COLUMN binding_digest TO witness;

DROP TRIGGER check_mac_original_kind ON chat_attachment_originals;
DROP FUNCTION enforce_mac_original_kind();
ALTER TABLE chat_attachment_originals DROP CONSTRAINT original_location_shape;
ALTER TABLE chat_attachment_originals ADD CONSTRAINT chat_attachment_originals_original_path_check
    CHECK(left(original_path,1)='/' AND octet_length(original_path) BETWEEN 2 AND 4096);
