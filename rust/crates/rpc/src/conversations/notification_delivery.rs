use super::*;
use chapchoo_protocol::relay::AuthenticatedPairing;
use chapchoo_service::{
    DeliveryRegistration, NotificationAudience, NotificationEvent, Notifications, PushEnrollment,
    PushTransport,
};

struct DeliveryCaller {
    owner: Caller,
    pairing: Option<String>,
    placement: String,
}

impl DeliveryCaller {
    fn audience(&self) -> NotificationAudience<'_> {
        match (&self.owner, &self.pairing) {
            (Caller::Session(digest), _) => NotificationAudience::Hosted(digest),
            (Caller::Local(owner, _), Some(pairing)) => {
                NotificationAudience::PairedMac { owner, pairing }
            }
            (Caller::Local(owner, _), None) => NotificationAudience::Standalone {
                owner,
                presentation: &self.placement,
            },
        }
    }
}

fn admission<'a, T>(
    services: &'a ConversationServices,
    request: &Request<T>,
) -> Result<(&'a Notifications, DeliveryCaller), Status> {
    services.admit()?;
    let notifications = services
        .notifications
        .as_ref()
        .ok_or_else(|| Status::unimplemented("Notification delivery is unavailable"))?;
    let owner = services.caller(request)?;
    let pairing = request
        .extensions()
        .get::<AuthenticatedPairing>()
        .map(|identity| hex(&identity.0));
    let placement = match &owner {
        Caller::Local(_, identity) if pairing.is_none() => hex(identity),
        _ => String::new(),
    };
    Ok((
        notifications,
        DeliveryCaller {
            owner,
            pairing,
            placement,
        },
    ))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn local_choice(client: &wire::NotificationClient, caller: &DeliveryCaller) -> bool {
    client.platform == wire::NotificationPlatform::Mac as i32
        && client.application_id == "com.chapchoo.desktop"
        && client.provider_environment.is_empty()
        && caller.pairing.is_none()
}

fn registration(value: wire::NotificationRegistration) -> DeliveryRegistration {
    DeliveryRegistration {
        id: value.id,
        generation: value.generation,
    }
}

pub(super) async fn choices(
    services: &ConversationServices,
    request: Request<wire::NotificationClient>,
) -> Result<Response<wire::NotificationDeliveryChoices>, Status> {
    let (notifications, caller) = admission(services, &request)?;
    notifications
        .authorize(&caller.audience())
        .await
        .map_err(status)?;
    let client = request.get_ref();
    let mut choices: Vec<_> = local_choice(client, &caller)
        .then(|| wire::NotificationDeliveryChoice {
            id: "local".to_owned(),
            transport: wire::NotificationTransport::Local as i32,
            name: "This Mac".to_owned(),
            enrollment_origin: None,
            sender_key: Vec::new(),
        })
        .into_iter()
        .collect();
    if client.platform == wire::NotificationPlatform::Ios as i32
        && notifications.push_enabled().await.map_err(status)?
    {
        choices.extend(
            notifications
                .choices(&client.application_id, &client.provider_environment)
                .into_iter()
                .map(|choice| wire::NotificationDeliveryChoice {
                    id: choice.id.clone(),
                    transport: match choice.transport {
                        PushTransport::Apns => wire::NotificationTransport::Apns as i32,
                        PushTransport::Forwarder => wire::NotificationTransport::Forwarder as i32,
                    },
                    name: choice.name.clone(),
                    enrollment_origin: choice.enrollment_origin.as_ref().map(ToString::to_string),
                    sender_key: choice.sender_key.clone(),
                }),
        );
    }
    Ok(Response::new(wire::NotificationDeliveryChoices { choices }))
}

pub(super) async fn bind(
    services: &ConversationServices,
    request: Request<wire::BindNotificationDestinationRequest>,
) -> Result<Response<wire::NotificationRegistration>, Status> {
    let (notifications, caller) = admission(services, &request)?;
    let request = request.into_inner();
    let client = request
        .client
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Notification client is required"))?;
    let previous = request.previous.map(registration);
    let value = if request.choice_id == "local" && local_choice(client, &caller) {
        if !request.provider_registration.is_empty() || !request.recipient_key.is_empty() {
            return Err(Status::invalid_argument("Invalid local registration"));
        }
        notifications
            .bind_local(
                &caller.audience(),
                &request.installation_id,
                previous.as_ref(),
            )
            .await
    } else if client.platform == wire::NotificationPlatform::Ios as i32 {
        let proof = chapchoo_crypto::ExternalSecret::new(request.provider_registration)
            .map_err(|_| Status::invalid_argument("Invalid push registration"))?;
        notifications
            .bind_push(
                &caller.audience(),
                PushEnrollment {
                    choice_id: &request.choice_id,
                    application_id: &client.application_id,
                    environment: &client.provider_environment,
                    installation_id: &request.installation_id,
                    previous: previous.as_ref(),
                    recipient_key: &request.recipient_key,
                    proof,
                },
            )
            .await
    } else {
        return Err(Status::failed_precondition(
            "Notification route is unavailable",
        ));
    }
    .map_err(status)?;
    Ok(Response::new(wire::NotificationRegistration {
        id: value.id,
        generation: value.generation,
    }))
}

pub(super) async fn remove(
    services: &ConversationServices,
    request: Request<wire::NotificationRegistration>,
) -> Result<Response<()>, Status> {
    let (notifications, caller) = admission(services, &request)?;
    notifications
        .remove(&caller.audience(), &registration(request.into_inner()))
        .await
        .map_err(status)?;
    Ok(Response::new(()))
}

pub(super) async fn wait(
    services: &ConversationServices,
    request: Request<wire::NotificationRegistration>,
) -> Result<Response<wire::LocalNotification>, Status> {
    let (notifications, caller) = admission(services, &request)?;
    let result = notifications
        .wait_local(&caller.audience(), &registration(request.into_inner()))
        .await
        .map_err(status)?;
    Ok(Response::new(match result {
        Some(result) => {
            use wire::notification_reference::Source;
            let source = match result.event {
                NotificationEvent::Message { receipt_id } => Source::ReceiptId(receipt_id),
                NotificationEvent::Permission { occurrence_id } => {
                    Source::PermissionOccurrenceId(occurrence_id)
                }
            };
            wire::LocalNotification {
                reference: Some(wire::NotificationReference {
                    agent_id: result.agent_id,
                    conversation_id: result.conversation_id,
                    team_id: result.team_id,
                    receipt_order: result.receipt_order,
                    source: Some(source),
                }),
                expires_at: result.expires_at,
                agent_name: result.agent_name,
                preview: result.preview,
            }
        }
        None => wire::LocalNotification::default(),
    }))
}
