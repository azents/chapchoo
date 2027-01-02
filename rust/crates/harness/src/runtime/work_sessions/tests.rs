use super::*;
use chapchoo_crypto::ExternalSecret;
use std::os::unix::fs::PermissionsExt;

const FIXTURE: &str = r#"#!/usr/bin/env python3
import json
import os
import sys

def send(value):
    print(json.dumps(value), flush=True)

def event(method, params):
    send({"method": method, "params": params})

for line in sys.stdin:
    request = json.loads(line)
    method = request["method"]
    params = request.get("params", {})
    if method == "initialized":
        continue
    if method == "thread/start":
        name = os.path.basename(params["cwd"])
        result = {"thread": {"id": f"{name}-{os.getpid()}"}, "model": "fixture"}
    elif method == "configRequirements/read":
        result = {"requirements": None}
    elif method == "permissionProfile/list":
        result = {"data": [{"id": ":workspace", "allowed": True}], "nextCursor": None}
    elif method in ("model/list", "experimentalFeature/list", "mcpServerStatus/list"):
        result = {"data": [], "nextCursor": None}
    elif method == "turn/start":
        assert params["permissions"] == ":workspace"
        assert params["approvalPolicy"] == "on-request"
        thread = params["threadId"]
        turn = {"id": "shared-turn-identifier", "status": "inProgress"}
        event("turn/started", {"threadId": thread, "turn": turn})
        event("item/started", {
            "threadId": thread, "turnId": turn["id"],
            "item": {"type": "userMessage", "id": "input",
                     "clientId": params["clientUserMessageId"], "content": params["input"]}
        })
        result = {"turn": turn}
    elif method == "turn/interrupt":
        event("turn/completed", {"threadId": params["threadId"],
                                 "turn": {"id": params["turnId"], "status": "interrupted"}})
        result = {}
    elif method in ("initialize", "account/login/start", "thread/name/set"):
        result = {}
    else:
        sys.exit(1)
    send({"id": request["id"], "result": result})
"#;

#[tokio::test]
async fn worker_process_shares_a_socket_and_can_stop_one_of_two_sessions()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let storage = NativeStorage::open(&root)?;
    let exe = root.join("codex-fixture");
    fs::write(&exe, FIXTURE)?;
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700))?;
    fs::create_dir(storage.workspace().join("inspect"))?;
    fs::create_dir(storage.workspace().join("review"))?;
    let binding = NativeAuthenticationBinding {
        agent_id: "agent".into(),
        conversation_id: "main-fixture".into(),
        operation_id: "main-start".into(),
        execution_id: "execution-fixture".into(),
        authentication_id: "fixture-auth".into(),
        source: [7; 24],
    };
    let prepared = NativeWorkerPreparation {
        owner: binding.clone(),
        storage,
        executable: exe,
        search_path: std::env::var_os("PATH").ok_or("Python fixture PATH is unavailable")?,
        #[cfg(target_os = "macos")]
        mac: false,
    };
    let group = prepared
        .start(crate::NativeAuthentication {
            binding: binding.clone(),
            credentials: crate::NativeCredentials::api_key(ExternalSecret::new(
                b"synthetic-worker-test-key".to_vec(),
            )?)?,
        })
        .await?;
    let result = tokio::time::timeout(Duration::from_secs(12), async {
        let a = format!("WS{}A", "A".repeat(21));
        let b = format!("WS{}A", "Q".repeat(21));
        let (first, second) = tokio::try_join!(
            group.open(&binding, &a, Some("inspect"), None, &[]),
            group.open(&binding, &b, Some("review"), None, &[])
        )?;
        let first_target = first.target()?;
        let second_target = second.target()?;
        let first_process = first_target
            .native_session
            .as_str()
            .strip_prefix("inspect-")
            .ok_or("Missing first fixture process")?;
        let second_process = second_target
            .native_session
            .as_str()
            .strip_prefix("review-")
            .ok_or("Missing second fixture process")?;
        assert_eq!(first_process, second_process);
        assert_ne!(first_target.snapshot, second_target.snapshot);
        let a_goal = ConversationText::parse("Investigate the fixture".into())?;
        let b_goal = ConversationText::parse("Review the fixture".into())?;
        let (left, right) = tokio::try_join!(first.send(&a_goal), second.send(&b_goal))?;
        assert_eq!(left, right);
        let original = first.observation()?.work.ok_or("Missing first turn")?;
        let peer = second.observation()?.work.ok_or("Missing second turn")?;
        assert!(first.stop(&peer).await.is_err());
        first.stop(&original).await?;
        while first.observation()?.work.is_some() {
            first.observations.wait_change().await;
        }
        assert_eq!(second.observation()?.work, Some(peer));
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await;
    group.finish().await?;
    result??;
    Ok(())
}
