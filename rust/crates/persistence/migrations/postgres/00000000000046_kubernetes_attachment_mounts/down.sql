-- First trust and quarantine are durable. Dropping either could turn a
-- replacement mount into a fresh trusted allocation after re-upgrade.
LOCK TABLE chat_kubernetes_pinned_mounts IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM chat_kubernetes_pinned_mounts) THEN
        RAISE EXCEPTION 'Cannot downgrade with retained Kubernetes attachment mounts';
    END IF;
END
$$;

DROP TABLE chat_kubernetes_connector_mount_samples;
DROP TABLE chat_kubernetes_pinned_mounts;
DROP TABLE chat_kubernetes_provider_mount_samples;
