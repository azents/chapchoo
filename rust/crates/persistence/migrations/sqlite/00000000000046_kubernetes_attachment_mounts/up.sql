CREATE TABLE chat_kubernetes_provider_mount_samples (
    computer_id BLOB PRIMARY KEY NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    provider_id BLOB NOT NULL REFERENCES computer_providers(id),
    request_id TEXT NOT NULL,
    execution_id BLOB NOT NULL,
    connection_id BLOB NOT NULL,
    pod_uid TEXT NOT NULL CHECK (length(pod_uid) BETWEEN 1 AND 253),
    pvc_uid TEXT NOT NULL CHECK (length(pvc_uid) BETWEEN 1 AND 253),
    bound_volume TEXT NOT NULL CHECK (length(bound_volume) BETWEEN 1 AND 253),
    storage_class TEXT NOT NULL CHECK (length(storage_class) BETWEEN 1 AND 253),
    FOREIGN KEY (execution_id, computer_id) REFERENCES computer_executions(id, computer_id) ON DELETE CASCADE
);
CREATE TABLE chat_kubernetes_connector_mount_samples (
    computer_id BLOB PRIMARY KEY NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    execution_id BLOB NOT NULL,
    session_id BLOB NOT NULL,
    connection_id BLOB NOT NULL,
    pod_uid TEXT NOT NULL CHECK (length(pod_uid) BETWEEN 1 AND 128),
    ext4_root BLOB NOT NULL CHECK (typeof(ext4_root) = 'blob' AND length(ext4_root) = 20),
    FOREIGN KEY (execution_id, computer_id) REFERENCES computer_executions(id, computer_id) ON DELETE CASCADE,
    FOREIGN KEY (session_id, computer_id) REFERENCES connector_sessions(id, computer_id) ON DELETE CASCADE
);
CREATE TABLE chat_kubernetes_pinned_mounts (
    computer_id BLOB PRIMARY KEY NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    provider_id BLOB NOT NULL REFERENCES computer_providers(id),
    pvc_uid TEXT NOT NULL,
    bound_volume TEXT NOT NULL,
    storage_class TEXT NOT NULL,
    ext4_root BLOB NOT NULL CHECK (typeof(ext4_root) = 'blob' AND length(ext4_root) = 20),
    quarantined BOOLEAN NOT NULL DEFAULT FALSE CHECK (quarantined IN (0, 1))
);
