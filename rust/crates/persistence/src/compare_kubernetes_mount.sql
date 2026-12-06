SELECT c.id, c.provider_id, p.pvc_uid, p.bound_volume, p.storage_class, s.ext4_root
FROM computers c
JOIN computer_providers provider ON provider.id=c.provider_id
JOIN computer_executions execution ON execution.computer_id=c.id
 AND execution.id=c.current_execution_id AND execution.retired_at IS NULL
JOIN chat_kubernetes_provider_mount_samples p ON p.computer_id=c.id
 AND p.provider_id=c.provider_id AND p.execution_id=execution.id AND p.request_id=c.current_request_id
JOIN chat_kubernetes_connector_mount_samples s ON s.computer_id=c.id
 AND s.execution_id=execution.id AND s.pod_uid=p.pod_uid
JOIN provider_connections pr ON pr.provider_id=c.provider_id AND pr.connection_id=p.connection_id
JOIN connector_connections sr ON sr.computer_id=c.id
 AND sr.connection_id=s.connection_id AND sr.session_id=s.session_id
JOIN control_instances pc ON pc.id=pr.control_id
JOIN control_instances sc ON sc.id=sr.control_id
JOIN provider_keys pk ON pk.provider_id=c.provider_id
JOIN connector_sessions sk ON sk.id=s.session_id AND sk.execution_id=execution.id AND sk.computer_id=c.id
CROSS JOIN observed_at t
WHERE c.id=? AND c.kind='CLOUD' AND c.desired_state='RUNNING'
  AND c.current_phase<>'RETIRING' AND c.cleanup_completed_at IS NULL
  AND provider.provider_kind='KUBERNETES'
  AND pc.draining=FALSE AND sc.draining=FALSE
  AND pc.expires_at>t.now_ms AND sc.expires_at>t.now_ms
  AND pr.expires_at>t.now_ms AND sr.expires_at>t.now_ms
  AND pk.revoked_at IS NULL AND pk.expires_at>t.now_ms
  AND sk.revoked_at IS NULL AND sk.expires_at>t.now_ms
  AND (pk.current_hash=pr.credential_hash OR
       (pk.previous_hash=pr.credential_hash AND pk.previous_valid_until>t.now_ms))
  AND (sk.current_hash=sr.credential_hash OR
       (sk.previous_hash=sr.credential_hash AND sk.previous_valid_until>t.now_ms))
  AND EXISTS (SELECT 1 FROM computer_resources pod WHERE pod.computer_id=c.id
       AND pod.provider_id=c.provider_id AND pod.execution_id=execution.id
       AND pod.resource_kind='POD' AND pod.resource_uid=p.pod_uid
       AND pod.presence='PRESENT' AND pod.absence_confirmed_at IS NULL)
  AND EXISTS (SELECT 1 FROM computer_resources pvc WHERE pvc.computer_id=c.id
       AND pvc.provider_id=c.provider_id AND pvc.execution_id IS NULL
       AND pvc.resource_kind='PVC' AND pvc.resource_uid=p.pvc_uid
       AND pvc.presence='PRESENT' AND pvc.absence_confirmed_at IS NULL)
