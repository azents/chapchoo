//! Connector-owned retained outcomes for model-governed starts.

use super::*;
use chapchoo_domain::{ConversationModelTuning, ConversationPermissionMode, ConversationSpeed};
use chapchoo_harness::{
    ContinuationRoute, Error, NativeModelAuthority, NativeModelChoice, NativeModelDispatch,
    NativeModelFuture, NativeModelObservation, NativeModelReservation, NativeModelStart,
    NativeModelStartOutcome, NativeTextTarget,
};
use chapchoo_protocol::conversations::{
    self as wire, connector_capture_client::ConnectorCaptureClient,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub(super) struct Reports(
    Arc<Mutex<BTreeMap<String, (NativeModelStart, NativeModelStartOutcome)>>>,
);

struct Authority {
    reports: Reports,
    channel: Channel,
    origin: wire::CaptureSource,
    key: BearerSecret,
}

fn client(channel: Channel) -> ConnectorCaptureClient<Channel> {
    ConnectorCaptureClient::new(channel)
        .max_decoding_message_size(64 * 1024)
        .max_encoding_message_size(64 * 1024)
}
fn target(conversation: &str, launch: &str, native: &NativeTextTarget) -> wire::ModelTarget {
    wire::ModelTarget {
        conversation_id: conversation.into(),
        native: Some(wire::NativeTarget {
            snapshot_id: native.snapshot.as_str().into(),
            native_session_id: native.native_session.as_str().into(),
        }),
        launch_operation_id: launch.into(),
    }
}
fn start_target(start: &NativeModelStart) -> wire::ModelStartTarget {
    wire::ModelStartTarget {
        model_target: Some(target(
            &start.conversation_id,
            &start.launch_operation_id,
            &start.target,
        )),
        operation_id: start.operation_id.clone(),
    }
}
fn wire_choice(value: NativeModelChoice) -> wire::ModelChoice {
    wire::ModelChoice {
        id: value.id,
        label: value.label,
        capabilities: value.capabilities.map(|options| wire::ModelCapabilities {
            efforts: options.efforts,
            speeds: options
                .speeds
                .into_iter()
                .map(|speed| {
                    (match speed {
                        ConversationSpeed::Standard => wire::ModelSpeed::Standard,
                        ConversationSpeed::Fast => wire::ModelSpeed::Fast,
                        ConversationSpeed::Ultrafast => wire::ModelSpeed::Ultrafast,
                    }) as i32
                })
                .collect(),
        }),
    }
}

fn from_wire_tuning(value: Option<wire::ModelTuning>) -> Result<ConversationModelTuning, Error> {
    let value = value.unwrap_or_default();
    let speed = value
        .speed
        .map(|speed| match wire::ModelSpeed::try_from(speed) {
            Ok(wire::ModelSpeed::Standard) => Ok(ConversationSpeed::Standard),
            Ok(wire::ModelSpeed::Fast) => Ok(ConversationSpeed::Fast),
            Ok(wire::ModelSpeed::Ultrafast) => Ok(ConversationSpeed::Ultrafast),
            _ => Err(Error::Protocol),
        })
        .transpose()?;
    Ok(ConversationModelTuning {
        effort: value.effort,
        speed,
        permission_mode: value
            .permission_mode
            .map(|mode| match wire::PermissionMode::try_from(mode) {
                Ok(wire::PermissionMode::ApproveForMe) => {
                    Ok(ConversationPermissionMode::ApproveForMe)
                }
                Ok(wire::PermissionMode::FullAccess) => Ok(ConversationPermissionMode::FullAccess),
                Ok(wire::PermissionMode::AskForApproval) => {
                    Ok(ConversationPermissionMode::AskForApproval)
                }
                _ => Err(Error::Protocol),
            })
            .transpose()?,
    })
}

pub(super) async fn observe(
    client: &mut ConnectorCaptureClient<Channel>,
    origin: &wire::CaptureSource,
    key: &BearerSecret,
    conversation: &str,
    native: &NativeTextTarget,
    seen: NativeModelObservation,
) -> Result<(), AppError> {
    let (current, options) = seen.options.map_or((None, None), |option| {
        (
            option.current.map(wire_choice),
            Some(wire::ModelOptions {
                choices: option.options.into_iter().map(wire_choice).collect(),
                permission_modes: option
                    .permission_modes
                    .into_iter()
                    .map(|mode| {
                        (match mode {
                            ConversationPermissionMode::ApproveForMe => {
                                wire::PermissionMode::ApproveForMe
                            }
                            ConversationPermissionMode::FullAccess => {
                                wire::PermissionMode::FullAccess
                            }
                            ConversationPermissionMode::AskForApproval => {
                                wire::PermissionMode::AskForApproval
                            }
                        }) as i32
                    })
                    .collect(),
            }),
        )
    });
    client
        .report_model(request(
            wire::ModelObservationReport {
                source: Some(origin.clone()),
                target: Some(target(conversation, &seen.launch_operation_id, native)),
                order: seen.order,
                current,
                options,
                api_key_source: seen.api_key_source.map(|value| value.to_vec()),
            },
            key,
        )?)
        .await?;
    Ok(())
}

impl Reports {
    pub(super) fn dispatch(
        &self,
        channel: Channel,
        origin: wire::CaptureSource,
        key: &BearerSecret,
        route: ContinuationRoute,
    ) -> Result<NativeModelDispatch, AppError> {
        Ok(NativeModelDispatch {
            route,
            authority: Arc::new(Authority {
                reports: self.clone(),
                channel,
                origin,
                key: BearerSecret::parse(key.expose().to_owned())?,
            }),
        })
    }

    pub(super) async fn flush(
        &self,
        channel: Channel,
        origin: &wire::CaptureSource,
        key: &BearerSecret,
    ) -> Result<(), AppError> {
        let pending = self
            .0
            .lock()
            .map_err(|_| "Retained model results are unavailable")?
            .clone();
        let mut client = client(channel);
        for (id, (start, outcome)) in pending {
            use wire::model_start_report::Outcome;
            let report = match &outcome {
                NativeModelStartOutcome::Inserted(id) => Outcome::InsertedMessageId(id.clone()),
                NativeModelStartOutcome::NotPublished => Outcome::NotPublished(()),
                NativeModelStartOutcome::ModelUnavailableBeforeStart(model) => {
                    Outcome::ModelUnavailableBeforeStart(model.clone())
                }
            };
            let result = client
                .settle_model_start(request(
                    wire::ModelStartReport {
                        source: Some(origin.clone()),
                        target: Some(start_target(&start)),
                        outcome: Some(report),
                    },
                    key,
                )?)
                .await;
            // Control records an exact terminal non-publication tombstone even
            // if Reserve itself arrived late or its response was lost.
            if result.is_ok() {
                self.0
                    .lock()
                    .map_err(|_| "Retained model results are unavailable")?
                    .remove(&id);
            }
        }
        Ok(())
    }
}

impl NativeModelAuthority for Authority {
    fn check_task<'a>(
        &'a self,
        start: &'a NativeModelStart,
    ) -> chapchoo_harness::NativeAuthenticationFuture<'a, ()> {
        Box::pin(async move {
            let mut client = client(self.channel.clone());
            client
                .check_task_dispatch(
                    request(
                        wire::TaskDispatchCheck {
                            request: Some(wire::TaskDispatchRequest {
                                source: Some(self.origin.clone()),
                                target: Some(target(
                                    &start.conversation_id,
                                    &start.launch_operation_id,
                                    &start.target,
                                )),
                            }),
                            operation_id: start.operation_id.clone(),
                        },
                        &self.key,
                    )
                    .map_err(|_| Error::NotAdmitted)?,
                )
                .await
                .map_err(|_| Error::NotAdmitted)?;
            Ok(())
        })
    }

    fn reserve<'a>(
        &'a self,
        start: &'a NativeModelStart,
        observed: NativeModelObservation,
        capable: bool,
        independent: bool,
    ) -> NativeModelFuture<'a> {
        Box::pin(async move {
            let mut client = client(self.channel.clone());
            if !independent {
                // Legacy starts share the conversation's reservation fence.
                self.reports
                    .flush(self.channel.clone(), &self.origin, &self.key)
                    .await
                    .map_err(|_| Error::DeliveryUncertain)?;
            }
            observe(
                &mut client,
                &self.origin,
                &self.key,
                &start.conversation_id,
                &start.target,
                observed,
            )
            .await
            .map_err(|_| Error::NotAdmitted)?;
            let response = client
                .reserve_model_start(
                    request(
                        wire::ModelStartRequest {
                            source: Some(self.origin.clone()),
                            target: Some(start_target(start)),
                            capable,
                            permission_mode_capable: capable,
                        },
                        &self.key,
                    )
                    .map_err(|_| Error::NotAdmitted)?,
                )
                .await
                .map_err(|_| Error::DeliveryUncertain)?
                .into_inner();
            match response.outcome {
                Some(wire::model_start_admission::Outcome::Ungoverned(())) => {
                    Ok(NativeModelReservation::Ungoverned)
                }
                Some(wire::model_start_admission::Outcome::Reserved(reserved)) => {
                    Ok(NativeModelReservation::Reserved {
                        model: reserved.model_id,
                        tuning: from_wire_tuning(reserved.tuning)?,
                    })
                }
                None => Err(Error::Protocol),
            }
        })
    }

    fn retain(&self, start: &NativeModelStart, outcome: NativeModelStartOutcome) {
        if let Ok(mut reports) = self.reports.0.lock() {
            reports
                .entry(start.operation_id.clone())
                .or_insert_with(|| (start.clone(), outcome));
        }
    }
}
