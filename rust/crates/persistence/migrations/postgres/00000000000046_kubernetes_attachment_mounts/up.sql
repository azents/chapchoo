CREATE TABLE chat_kubernetes_provider_mount_samples (
    computer_id UUID PRIMARY KEY NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    provider_id UUID NOT NULL REFERENCES computer_providers(id),
    request_id TEXT NOT NULL,
    execution_id UUID NOT NULL,
    connection_id UUID NOT NULL,
    pod_uid TEXT NOT NULL CHECK (length(pod_uid) BETWEEN 1 AND 253),
    pvc_uid TEXT NOT NULL CHECK (length(pvc_uid) BETWEEN 1 AND 253),
    bound_volume TEXT NOT NULL CHECK (length(bound_volume) BETWEEN 1 AND 253),
    storage_class TEXT NOT NULL CHECK (length(storage_class) BETWEEN 1 AND 253),
    FOREIGN KEY (execution_id, computer_id) REFERENCES computer_executions(id, computer_id) ON DELETE CASCADE
);
CREATE TABLE chat_kubernetes_connector_mount_samples (
    computer_id UUID PRIMARY KEY NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    execution_id UUID NOT NULL,
    session_id UUID NOT NULL,
    connection_id UUID NOT NULL,
    pod_uid TEXT NOT NULL CHECK (length(pod_uid) BETWEEN 1 AND 128),
    ext4_root BYTEA NOT NULL CHECK (length(ext4_root) = 20),
    FOREIGN KEY (execution_id, computer_id) REFERENCES computer_executions(id, computer_id) ON DELETE CASCADE,
    FOREIGN KEY (session_id, computer_id) REFERENCES connector_sessions(id, computer_id) ON DELETE CASCADE
);
CREATE TABLE chat_kubernetes_pinned_mounts (
    computer_id UUID PRIMARY KEY NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    provider_id UUID NOT NULL REFERENCES computer_providers(id),
    pvc_uid TEXT NOT NULL,
    bound_volume TEXT NOT NULL,
    storage_class TEXT NOT NULL,
    ext4_root BYTEA NOT NULL CHECK (length(ext4_root) = 20),
    quarantined BOOLEAN NOT NULL DEFAULT FALSE
);
