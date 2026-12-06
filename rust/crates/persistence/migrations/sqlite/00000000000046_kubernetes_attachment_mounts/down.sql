-- Refuse to erase either trusted or quarantined retained mount evidence.
CREATE TEMP TABLE kubernetes_attachment_downgrade_guard (safe INTEGER NOT NULL CHECK (safe = 1));
INSERT INTO kubernetes_attachment_downgrade_guard
SELECT NOT EXISTS (SELECT 1 FROM chat_kubernetes_pinned_mounts);
DROP TABLE kubernetes_attachment_downgrade_guard;

DROP TABLE chat_kubernetes_connector_mount_samples;
DROP TABLE chat_kubernetes_pinned_mounts;
DROP TABLE chat_kubernetes_provider_mount_samples;
