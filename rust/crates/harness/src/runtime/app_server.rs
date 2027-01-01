//! Versioned operations for the official Codex App Server.
pub(super) mod events;
mod forms;
pub(in crate::runtime) mod judge;
mod live;
pub(super) mod progress;
pub(super) use live::{Connection, InitializedConnection, LiveThread};
mod permissions;
mod questions;
mod sandbox;
mod tools;
mod voice_capture;
mod voice_signal;
mod wire;

use crate::{Error, ProtocolStage};
use chapchoo_domain::{
    ConversationModelCapabilities, ConversationSpeed, ConversationText, NativeConversationId,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

use wire::{CallFailure, Client, Reply};

struct Thread<'a> {
    link: &'a Client,
    id: NativeConversationId,
    model: Option<String>,
    full_access: bool,
    identified_idle: bool,
}

async fn call(
    link: &Client,
    stage: ProtocolStage,
    method: &str,
    params: impl Serialize,
) -> Result<Value, Error> {
    link.enqueue(method, params)?
        .receive()
        .await
        .map_err(|error| match error {
            CallFailure::Rejected(code) => Error::ProtocolRejected { stage, code },
            CallFailure::Uncertain => Error::Protocol,
        })
}

async fn initialize(link: &Client, initial_key: Option<&str>) -> Result<(), Error> {
    call(
        link,
        ProtocolStage::Initialize,
        "initialize",
        json!({
            "clientInfo": {"name": "chapchoo", "version": env!("CARGO_PKG_VERSION")},
            "capabilities": {"experimentalApi": true}
        }),
    )
    .await?;
    link.initialized()?;
    if let Some(api_key) = initial_key {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct KeyLogin<'a> {
            #[serde(rename = "type")]
            kind: &'static str,
            api_key: &'a str,
        }
        call(
            link,
            ProtocolStage::Authentication,
            "account/login/start",
            KeyLogin {
                kind: "apiKey",
                api_key,
            },
        )
        .await?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelPage {
    data: Vec<Model>,
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    model: String,
    display_name: String,
    supported_reasoning_efforts: Vec<Effort>,
    default_reasoning_effort: String,
    service_tiers: Vec<Tier>,
    default_service_tier: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Effort {
    reasoning_effort: String,
}

#[derive(Deserialize)]
struct Tier {
    id: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Candidate {
    id: String,
    label: String,
    efforts: Vec<String>,
    default_effort: Option<String>,
    tiers: Vec<String>,
    default_tier: Option<String>,
}

impl Candidate {
    fn capabilities(&self) -> ConversationModelCapabilities {
        // The per-turn baseline is supported independently of the paid tiers
        // listed by the applied connection.
        let mut speeds = vec![ConversationSpeed::Standard];
        if self.tiers.iter().any(|tier| tier == "priority") {
            speeds.push(ConversationSpeed::Fast);
        }
        if self.tiers.iter().any(|tier| tier == "ultrafast") {
            speeds.push(ConversationSpeed::Ultrafast);
        }
        ConversationModelCapabilities {
            efforts: self.efforts.clone(),
            speeds,
        }
    }
}

fn service_tier(speed: ConversationSpeed) -> &'static str {
    match speed {
        ConversationSpeed::Standard => "default",
        ConversationSpeed::Fast => "priority",
        ConversationSpeed::Ultrafast => "ultrafast",
    }
}

#[derive(Default)]
struct TurnOptions<'a> {
    model: Option<&'a str>,
    effort: Option<&'a str>,
    tier: Option<&'a str>,
    permissions: Option<permissions::Preset>,
    task: Option<super::task_guidance::TaskInput<'a>>,
    publication: Option<Publication<'a>>,
}

#[derive(Clone, Copy)]
struct Publication<'a> {
    capture: &'a crate::CaptureLog,
    target: &'a crate::NativeTextTarget,
    grant: &'a crate::InputPublication,
    deadline: tokio::time::Instant,
}

const MAX_NATIVE_KEY_BYTES: usize = 256;
const TURN_START: &str = "turn/start";
const TURN_STEER: &str = "turn/steer";

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum InputPart<'a> {
    Text { text: &'a str },
    Skill { name: &'static str, path: &'a Path },
}

fn input_parts<'a>(text: &'a str, skill: Option<&'a Path>) -> Vec<InputPart<'a>> {
    let mut parts = vec![InputPart::Text { text }];
    if let Some(path) = skill {
        parts.push(InputPart::Skill {
            name: super::task_guidance::NAME,
            path,
        });
    }
    parts
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Start<'a> {
    thread_id: &'a str,
    client_user_message_id: &'a str,
    input: Vec<InputPart<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    service_tier_for_turn: Option<&'a str>,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    permissions: Option<permissions::Preset>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Steer<'a> {
    thread_id: &'a str,
    expected_turn_id: &'a str,
    client_user_message_id: &'a str,
    input: Vec<InputPart<'a>>,
}

/// Conservative preflight for both turn shapes. The writer still checks the
/// exact encoded frame with live turn/model/permission values.
pub fn check_codex_attachment_prompt_budget(
    thread_id: &NativeConversationId,
    prompt: &str,
) -> Result<(), Error> {
    let max_key = "\\".repeat(MAX_NATIVE_KEY_BYTES);
    let marker = super::observations::token("insertion")?;
    for mode in chapchoo_domain::ConversationPermissionMode::DEFAULT_ORDER {
        wire::check_frame(wire::Request {
            id: u64::MAX,
            method: TURN_START,
            params: Start {
                thread_id: thread_id.as_str(),
                client_user_message_id: &marker,
                input: input_parts(prompt, None),
                model: Some(&max_key),
                effort: Some(&max_key),
                service_tier_for_turn: Some(service_tier(ConversationSpeed::Ultrafast)),
                permissions: Some(mode.into()),
            },
        })?;
    }
    wire::check_frame(wire::Request {
        id: u64::MAX,
        method: TURN_STEER,
        params: Steer {
            thread_id: thread_id.as_str(),
            expected_turn_id: &max_key,
            client_user_message_id: &marker,
            input: input_parts(prompt, None),
        },
    })
}

const MAX_CANDIDATES: usize = 128;
const MAX_OPTIONS: usize = 32;

async fn model_catalog(link: &Client) -> Result<Vec<Candidate>, Error> {
    let mut candidates = Vec::new();
    let mut cursors = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut cursor: Option<String> = None;
    loop {
        let page: ModelPage = serde_json::from_value(
            call(
                link,
                ProtocolStage::Session,
                "model/list",
                json!({"limit": MAX_CANDIDATES, "cursor": cursor, "includeHidden": false}),
            )
            .await?,
        )
        .map_err(|_| Error::Protocol)?;
        if candidates.len() + page.data.len() > MAX_CANDIDATES {
            return Err(Error::Protocol);
        }
        for model in page.data {
            let valid_label = !model.display_name.trim().is_empty()
                && model.display_name.len() <= 256
                && !model.display_name.chars().any(char::is_control);
            if !valid_key(&model.model) || !valid_label || !ids.insert(model.model.clone()) {
                return Err(Error::Protocol);
            }
            let efforts = validate_options(
                model
                    .supported_reasoning_efforts
                    .into_iter()
                    .map(|effort| effort.reasoning_effort),
            )?;
            let tiers = validate_options(model.service_tiers.into_iter().map(|tier| tier.id))?;
            let default_effort = efforts
                .contains(&model.default_reasoning_effort)
                .then_some(model.default_reasoning_effort);
            let default_tier = model
                .default_service_tier
                .filter(|tier| tiers.contains(tier));
            candidates.push(Candidate {
                id: model.model,
                label: model.display_name,
                efforts,
                default_effort,
                tiers,
                default_tier,
            });
        }
        let Some(next) = page.next_cursor else {
            return Ok(candidates);
        };
        if next.is_empty()
            || next.len() > 4096
            || cursors.len() == MAX_OPTIONS
            || !cursors.insert(next.clone())
        {
            return Err(Error::Protocol);
        }
        cursor = Some(next);
    }
}

fn validate_options(values: impl ExactSizeIterator<Item = String>) -> Result<Vec<String>, Error> {
    if values.len() > MAX_OPTIONS {
        return Err(Error::Protocol);
    }
    let values: Vec<_> = values.collect();
    let mut unique = BTreeSet::new();
    if values
        .iter()
        .any(|key| !valid_key(key) || !unique.insert(key))
    {
        return Err(Error::Protocol);
    }
    Ok(values)
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_NATIVE_KEY_BYTES
        && key.bytes().all(|byte| byte.is_ascii_graphic())
}

impl<'a> Thread<'a> {
    #[cfg(test)]
    async fn resume(
        link: &'a Client,
        id: &NativeConversationId,
        cwd: &Path,
    ) -> Result<Self, Error> {
        Self::open(link, cwd, Some(id), &[], true).await
    }

    async fn open(
        link: &'a Client,
        cwd: &Path,
        existing: Option<&NativeConversationId>,
        mcp: &[&crate::NativeMcpDeclaration],
        hosted_permissions: bool,
    ) -> Result<Self, Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Open<'a> {
            cwd: &'a Path,
            #[serde(skip_serializing_if = "Option::is_none")]
            thread_id: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            exclude_turns: Option<bool>,
            #[serde(skip_serializing_if = "Option::is_none")]
            approval_policy: Option<&'static str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            approvals_reviewer: Option<&'static str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            config: Option<tools::Config<'a>>,
        }
        let prepared = (!mcp.is_empty()).then(|| tools::Prepared::new(mcp));
        let response = call(
            link,
            ProtocolStage::Session,
            if existing.is_some() {
                "thread/resume"
            } else {
                "thread/start"
            },
            Open {
                cwd,
                thread_id: existing.map(NativeConversationId::as_str),
                exclude_turns: existing.map(|_| true),
                approval_policy: (hosted_permissions && prepared.is_some()).then_some("on-request"),
                approvals_reviewer: (hosted_permissions && prepared.is_some()).then_some("user"),
                config: prepared.as_ref().map(tools::Prepared::config),
            },
        )
        .await?;
        let id = response["thread"]["id"].as_str().ok_or(Error::Protocol)?;
        if existing.is_some_and(|existing| existing.as_str() != id) {
            return Err(Error::CaptureConflict);
        }
        Ok(Self {
            link,
            id: NativeConversationId::parse(id.to_owned()).map_err(|_| Error::Protocol)?,
            model: response["model"].as_str().map(str::to_owned),
            full_access: response["sandbox"]["type"] == "dangerFullAccess",
            identified_idle: response["thread"]["status"]["type"] == "idle",
        })
    }

    #[cfg(test)]
    fn submit(
        &self,
        insertions: &events::Insertions,
        input: &ConversationText,
        service_tier_for_turn: Option<&str>,
    ) -> Result<impl Future<Output = Result<events::Inserted, Error>> + use<>, Error> {
        self.submit_with_options(
            insertions,
            input,
            TurnOptions {
                tier: service_tier_for_turn,
                ..TurnOptions::default()
            },
        )
    }

    fn submit_with_options(
        &self,
        insertions: &events::Insertions,
        input: &ConversationText,
        options: TurnOptions<'_>,
    ) -> Result<impl Future<Output = Result<events::Inserted, Error>> + use<>, Error> {
        let task = options
            .task
            .map(|task| (insertions.clone(), task.operation.to_owned()));
        let publication = options.publication;
        let enqueue = |marker: &str| self.enqueue_start(marker, input, options);
        let (reply, receipt) = match publication {
            Some(publication) => insertions.publish_verified(
                publication.capture,
                publication.target,
                publication.grant,
                None,
                publication.deadline,
                enqueue,
            )?,
            None => insertions.publish_marked(
                None,
                task.as_ref().map(|(_, marker)| marker.as_str()),
                enqueue,
            )?,
        };
        Ok(attributed_insertion(reply, receipt, "/turn/id", task))
    }

    fn present_private_notice(
        &self,
        insertions: &events::Insertions,
        marker: &str,
        text: &ConversationText,
        permission: permissions::Preset,
    ) -> Result<impl Future<Output = Result<events::Inserted, Error>> + use<>, Error> {
        if !marker.starts_with(chapchoo_domain::WORK_INBOX_INSERTION_PREFIX)
            && !marker.starts_with(chapchoo_domain::WORK_INSTRUCTION_INSERTION_PREFIX)
        {
            return Err(Error::NotAdmitted);
        }
        let (reply, receipt) = insertions.publish_marked(None, Some(marker), |id| {
            self.enqueue_start(
                id,
                text,
                TurnOptions {
                    permissions: Some(permission),
                    ..TurnOptions::default()
                },
            )
        })?;
        Ok(attributed_insertion(
            reply,
            receipt,
            "/turn/id",
            Some((insertions.clone(), marker.to_owned())),
        ))
    }

    fn steer_work_instruction(
        &self,
        insertions: &events::Insertions,
        expected_turn: &str,
        marker: &str,
        text: &ConversationText,
    ) -> Result<impl Future<Output = Result<events::Inserted, Error>> + use<>, Error> {
        if !valid_key(expected_turn)
            || !marker.starts_with(chapchoo_domain::WORK_INSTRUCTION_INSERTION_PREFIX)
        {
            return Err(Error::NotAdmitted);
        }
        let (reply, receipt) =
            insertions.publish_marked(Some(expected_turn), Some(marker), |id| {
                self.link.enqueue(
                    TURN_STEER,
                    Steer {
                        thread_id: self.id.as_str(),
                        expected_turn_id: expected_turn,
                        client_user_message_id: id,
                        input: input_parts(text.as_str(), None),
                    },
                )
            })?;
        Ok(attributed_insertion(
            reply,
            receipt,
            "/turnId",
            Some((insertions.clone(), marker.to_owned())),
        ))
    }

    fn steer(
        &self,
        insertions: &events::Insertions,
        expected_turn: &str,
        input: &ConversationText,
        publication: Option<Publication<'_>>,
    ) -> Result<impl Future<Output = Result<events::Inserted, Error>> + use<>, Error> {
        self.steer_with_options(insertions, expected_turn, input, None, publication)
    }

    #[cfg(test)]
    fn steer_with_task(
        &self,
        insertions: &events::Insertions,
        expected_turn: &str,
        input: &ConversationText,
        task: Option<super::task_guidance::TaskInput<'_>>,
    ) -> Result<impl Future<Output = Result<events::Inserted, Error>> + use<>, Error> {
        self.steer_with_options(insertions, expected_turn, input, task, None)
    }

    fn steer_with_options(
        &self,
        insertions: &events::Insertions,
        expected_turn: &str,
        input: &ConversationText,
        task: Option<super::task_guidance::TaskInput<'_>>,
        publication: Option<Publication<'_>>,
    ) -> Result<impl Future<Output = Result<events::Inserted, Error>> + use<>, Error> {
        if !valid_key(expected_turn) {
            return Err(Error::NotAdmitted);
        }
        let enqueue = |marker: &str| {
            self.link.enqueue(
                TURN_STEER,
                Steer {
                    thread_id: self.id.as_str(),
                    expected_turn_id: expected_turn,
                    client_user_message_id: marker,
                    input: input_parts(input.as_str(), task.map(|task| task.skill)),
                },
            )
        };
        let (reply, receipt) = match publication {
            Some(publication) => insertions.publish_verified(
                publication.capture,
                publication.target,
                publication.grant,
                Some(expected_turn),
                publication.deadline,
                enqueue,
            )?,
            None => insertions.publish_marked(
                Some(expected_turn),
                task.map(|task| task.operation),
                enqueue,
            )?,
        };
        let task = task.map(|task| (insertions.clone(), task.operation.to_owned()));
        Ok(attributed_insertion(reply, receipt, "/turnId", task))
    }

    fn interrupt(&self, exact_turn: &str) -> Result<Reply, Error> {
        if !valid_key(exact_turn) {
            return Err(Error::NotAdmitted);
        }
        self.link.enqueue(
            "turn/interrupt",
            json!({"threadId": self.id.as_str(), "turnId": exact_turn}),
        )
    }

    fn enqueue_start(
        &self,
        client_message_id: &str,
        input: &ConversationText,
        options: TurnOptions<'_>,
    ) -> Result<Reply, Error> {
        self.link.enqueue(
            TURN_START,
            Start {
                thread_id: self.id.as_str(),
                client_user_message_id: client_message_id,
                input: input_parts(input.as_str(), options.task.map(|task| task.skill)),
                model: options.model,
                effort: options.effort,
                service_tier_for_turn: options.tier,
                permissions: options.permissions,
            },
        )
    }
}

async fn attributed_insertion(
    reply: Reply,
    receipt: tokio::sync::oneshot::Receiver<events::Inserted>,
    turn_pointer: &'static str,
    task: Option<(events::Insertions, String)>,
) -> Result<events::Inserted, Error> {
    // The notification may arrive on either side of the RPC reply. The reply
    // alone doesn't prove insertion or a new turn.
    let response = match reply.receive().await {
        Ok(response) => response,
        Err(wire::CallFailure::Rejected(-32600 | -32602)) => {
            if let Some((insertions, marker)) = task
                && insertions.clear_rejected_task(&marker)?
            {
                return Err(Error::NotAdmitted);
            }
            return Err(Error::DeliveryUncertain);
        }
        Err(_) => return Err(Error::DeliveryUncertain),
    };
    let turn = response
        .pointer(turn_pointer)
        .and_then(Value::as_str)
        .ok_or(Error::DeliveryUncertain)?;
    let inserted = receipt.await.map_err(|_| Error::DeliveryUncertain)?;
    if inserted.turn != turn {
        return Err(Error::DeliveryUncertain);
    }
    Ok(inserted)
}

#[cfg(test)]
mod tests;
