//! A new pinned App Server and private empty project for one selection only.

use super::{call, initialize, wire};
use crate::runtime::task_judge::{DEADLINE, Decisions, GUIDANCE, schema};
use crate::{Error, NativeCredentials, NativeStorage, ProtocolStage};
use serde_json::json;
use std::{ffi::OsStr, path::Path, process::Stdio};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const PROFILE: &str = include_str!("judge.toml");

pub(in crate::runtime) async fn review(
    executable: &Path,
    search_path: &OsStr,
    parent: &Path,
    model: &str,
    credentials: &NativeCredentials,
    projection: &str,
) -> Result<Decisions, Error> {
    let temporary = tempfile::Builder::new()
        .prefix("task-judge-")
        .tempdir_in(parent)
        .map_err(|_| Error::Storage)?;
    let storage = NativeStorage::open(temporary.path())?;
    storage.publish_credentials(credentials)?;
    write_profile(&storage, model, PROFILE)?;
    run(executable, search_path, &storage, model, projection).await
}

fn write_profile(storage: &NativeStorage, model: &str, profile: &str) -> Result<(), Error> {
    let catalog = storage.state().join("judge-models.json");
    let value = json!({"models":[{
        "slug":model,"display_name":"Task Judge","description":"Isolated task selection",
        "default_reasoning_level":"low","supported_reasoning_levels":[{"effort":"low","description":"Low"}],
        "shell_type":"disabled","visibility":"list","supported_in_api":true,"priority":0,
        "base_instructions":GUIDANCE,"model_messages":null,"supports_reasoning_summaries":false,
        "supports_reasoning_summary_parameter":false,"support_verbosity":false,"default_verbosity":null,
        "apply_patch_tool_type":null,"web_search_tool_type":"text",
        "truncation_policy":{"mode":"tokens","limit":120000},"supports_parallel_tool_calls":false,
        "context_window":128000,"input_modalities":["text"],"experimental_supported_tools":[]
    }]});
    std::fs::write(
        &catalog,
        serde_json::to_vec(&value).map_err(|_| Error::Protocol)?,
    )
    .map_err(|_| Error::Storage)?;
    let path = serde_json::to_string(catalog.to_str().ok_or(Error::Storage)?)
        .map_err(|_| Error::Protocol)?;
    let model = serde_json::to_string(model).map_err(|_| Error::Protocol)?;
    std::fs::write(
        storage.state().join("config.toml"),
        format!("model_catalog_json={path}\nmodel={model}\n{profile}"),
    )
    .map_err(|_| Error::Storage)
}

async fn run(
    executable: &Path,
    search_path: &OsStr,
    storage: &NativeStorage,
    model: &str,
    projection: &str,
) -> Result<Decisions, Error> {
    let mut child = storage
        .command(executable)?
        .args(["app-server", "--listen", "stdio://"])
        .env("PATH", search_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| Error::Process)?;
    let input = child.stdout.take().ok_or(Error::Process)?;
    let output = child.stdin.take().ok_or(Error::Process)?;
    let (events, mut observed) = mpsc::channel(16);
    let stop = CancellationToken::new();
    let (link, driver) =
        wire::connect_with_requests(input, output, stop.clone(), move |_, frame| {
            if frame.get("id").is_some() {
                return Err(Error::TaskJudgeUnavailable);
            }
            let terminal = frame["method"] == "turn/completed";
            let item = matches!(
                frame["method"].as_str(),
                Some("item/started" | "item/completed")
            );
            if item {
                match frame["params"]["item"]["type"].as_str() {
                    Some("userMessage" | "agentMessage" | "reasoning") => {}
                    _ => return Err(Error::TaskJudgeUnavailable),
                }
            }
            if terminal
                || (frame["method"] == "item/completed"
                    && frame["params"]["item"]["type"] == "agentMessage")
            {
                events.try_send(frame).map_err(|_| Error::Protocol)?;
            }
            Ok(None)
        });
    let operation =
        async {
            initialize(&link, None).await?;
            let thread=call(&link,ProtocolStage::Session,"thread/start",json!({
            "cwd":storage.workspace(),"model":model,"ephemeral":true,"approvalPolicy":"never",
            "sandbox":"read-only","baseInstructions":GUIDANCE
        })).await?;
            let target = thread["thread"]["id"]
                .as_str()
                .filter(|id| super::valid_key(id))
                .ok_or(Error::Protocol)?;
            if thread["thread"]["ephemeral"] != true {
                return Err(Error::TaskJudgeUnavailable);
            }
            let turn=call(&link,ProtocolStage::Session,"turn/start",json!({
            "threadId":target,"input":[{"type":"text","text":projection}],"outputSchema":schema(),
        })).await?;
            let turn = turn["turn"]["id"]
                .as_str()
                .filter(|id| super::valid_key(id))
                .ok_or(Error::Protocol)?;
            let mut decision = None;
            while let Some(frame) = observed.recv().await {
                let params = &frame["params"];
                if params["threadId"] != target {
                    return Err(Error::Protocol);
                }
                if frame["method"] == "turn/completed" {
                    return if params["turn"]["id"] == turn
                        && params["turn"]["status"] == "completed"
                    {
                        decision.ok_or(Error::TaskJudgeUnavailable)
                    } else {
                        Err(Error::TaskJudgeUnavailable)
                    };
                }
                if params["turnId"] != turn {
                    return Err(Error::Protocol);
                }
                let reply = params["item"]["text"]
                    .as_str()
                    .filter(|reply| reply.len() <= 16 * 1024)
                    .ok_or(Error::TaskJudgeUnavailable)?;
                if decision.is_some() {
                    return Err(Error::TaskJudgeUnavailable);
                }
                decision = Some(
                    serde_json::from_str::<Decisions>(reply)
                        .map_err(|_| Error::TaskJudgeUnavailable)?,
                );
            }
            Err(Error::TaskJudgeUnavailable)
        };
    let result = tokio::select! {
        output=operation=>output,
        _=tokio::time::sleep(DEADLINE)=>Err(Error::TaskJudgeUnavailable),
        failure=driver=>failure.and(Err(Error::TaskJudgeUnavailable)),
    };
    stop.cancel();
    child.kill().await.map_err(|_| Error::Process)?;
    result
}
