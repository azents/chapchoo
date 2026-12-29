use chapchoo_domain::SettingSource;
use chapchoo_protocol::accounts as wire;
use chapchoo_service::{
    AcceptanceTime, BlobEdit, BlobField, BlobSettingsView, ComputerDisplaySettingsView,
    DomainReason, SessionDaysEdit, SessionDaysView, SessionPolicyEdits, SessionPolicyView,
    StartDelayEdit,
};
use std::{collections::BTreeMap, num::NonZeroU64};
use tonic::{Request, Response, Status};

use super::HandlerContext;
use crate::{ingress as input, mapping as output, status::status};

#[derive(Debug, Clone)]
pub struct InstallationAdapter {
    pub(super) context: HandlerContext,
}

#[tonic::async_trait]
impl wire::installation_server::Installation for InstallationAdapter {
    async fn push_delivery_settings(
        &self,
        request: Request<()>,
    ) -> Result<Response<wire::PushDeliveryPolicy>, Status> {
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let policy = self
            .context
            .service
            .admin_push_policy(&actor, input::now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(push_policy(policy)))
    }

    async fn update_push_delivery_settings(
        &self,
        request: Request<wire::UpdatePushDeliverySettingsRequest>,
    ) -> Result<Response<wire::PushDeliveryPolicy>, Status> {
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let update = request.into_inner();
        let revision = update
            .expected_revision
            .filter(|revision| *revision >= 0)
            .ok_or_else(|| {
                Status::invalid_argument("The expected settings revision is required")
            })?;
        let policy = self
            .context
            .service
            .update_push_policy(&actor, revision, update.enabled, input::now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(push_policy(policy)))
    }

    async fn computer_display_settings(
        &self,
        request: Request<()>,
    ) -> Result<Response<wire::ComputerDisplaySettingsView>, Status> {
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let view = self
            .context
            .service
            .admin_computer_display_settings(&actor, input::now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(computer_display_settings(view)))
    }

    async fn update_computer_display_settings(
        &self,
        request: Request<wire::UpdateComputerDisplaySettingsRequest>,
    ) -> Result<Response<wire::ComputerDisplaySettingsView>, Status> {
        use wire::update_computer_display_settings_request::StartDelay;
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let update = request.into_inner();
        let revision = update
            .expected_revision
            .filter(|value| *value >= 0)
            .ok_or_else(|| {
                Status::invalid_argument("The expected settings revision is required")
            })?;
        let edit = match update.start_delay {
            Some(StartDelay::SetMs(value)) if value > 0 => StartDelayEdit::Set(value),
            Some(StartDelay::Clear(())) => StartDelayEdit::Clear,
            _ => {
                return Err(Status::invalid_argument(
                    "A positive start delay or clear is required",
                ));
            }
        };
        let view = self
            .context
            .service
            .update_computer_display_settings(&actor, revision, edit, input::now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(computer_display_settings(view)))
    }

    async fn chat_blob_settings(
        &self,
        request: Request<()>,
    ) -> Result<Response<wire::ChatBlobSettingsView>, Status> {
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let view = self
            .context
            .service
            .admin_chat_blob_settings(&actor, input::now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(blob_settings(view)))
    }

    async fn update_chat_blob_settings(
        &self,
        request: Request<wire::UpdateChatBlobSettingsRequest>,
    ) -> Result<Response<wire::ChatBlobSettingsView>, Status> {
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let update = request.into_inner();
        let revision = update
            .expected_revision
            .filter(|value| *value >= 0)
            .ok_or_else(|| {
                Status::invalid_argument("The expected settings revision is required")
            })?;
        let edits = blob_edits(update.edits)?;
        let view = self
            .context
            .service
            .update_chat_blob_settings(&actor, revision, edits, input::now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(blob_settings(view)))
    }

    async fn session_lifetime_policy(
        &self,
        request: Request<()>,
    ) -> Result<Response<wire::SessionLifetimeSettings>, Status> {
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let policy = self
            .context
            .service
            .admin_session_policy(&actor, input::now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(session_settings(policy)))
    }

    async fn update_session_lifetime_policy(
        &self,
        request: Request<wire::UpdateSessionLifetimeSettings>,
    ) -> Result<Response<wire::SessionLifetimeSettings>, Status> {
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let update = request.into_inner();
        let revision = update
            .expected_revision
            .filter(|value| *value >= 0)
            .ok_or_else(|| {
                Status::invalid_argument("The expected settings revision is required")
            })?;
        let edits = SessionPolicyEdits {
            validity: session_edit(update.validity)?,
            absolute: session_edit(update.absolute)?,
        };
        let policy = self
            .context
            .service
            .update_session_policy(&actor, revision, edits, input::now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(session_settings(policy)))
    }

    async fn chat_attachment_limits(
        &self,
        request: Request<()>,
    ) -> Result<Response<wire::AttachmentPolicy>, Status> {
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let limits = self
            .context
            .service
            .admin_attachment_limits(&actor, input::now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(attachment_policy(limits)))
    }

    async fn update_chat_attachment_limits(
        &self,
        request: Request<wire::AttachmentPolicy>,
    ) -> Result<Response<wire::AttachmentPolicy>, Status> {
        self.context.admit()?;
        let actor = input::actor(&request)?;
        let value = request.into_inner();
        let positive = |value| {
            NonZeroU64::new(value)
                .ok_or_else(|| Status::invalid_argument("Attachment limits must be positive"))
        };
        let limits = self
            .context
            .service
            .update_attachment_limits(
                &actor,
                chapchoo_domain::AttachmentLimits {
                    file_bytes: positive(value.file_bytes)?,
                    message_bytes: positive(value.message_bytes)?,
                    count: positive(value.count)?,
                },
                input::now()?,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(attachment_policy(limits)))
    }

    #[tracing::instrument(skip_all, fields(rpc = "setup_status"))]
    async fn setup_status(
        &self,
        _: Request<()>,
    ) -> Result<Response<wire::SetupStatusResult>, Status> {
        self.context.admit()?;
        let available = self.context.service.setup_status().await.map_err(status)?;
        Ok(Response::new(wire::SetupStatusResult { available }))
    }

    #[tracing::instrument(skip_all, fields(rpc = "initialize"))]
    async fn initialize(
        &self,
        request: Request<wire::InitializeRequest>,
    ) -> Result<Response<wire::AuthSession>, Status> {
        self.context.admit()?;
        let value = request.into_inner();
        let proof = input::bearer(value.installation_proof, DomainReason::InvalidProof)?;
        let email = input::email(&value.email)?;
        let password = input::password(value.password)?;
        let result = self
            .context
            .service
            .initialize(
                &proof,
                email,
                password,
                AcceptanceTime::System,
                input::display(value.display)?,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(output::session(result)?))
    }
}

const BLOB_FIELDS: [(wire::ChatBlobSetting, BlobField); 8] = [
    (wire::ChatBlobSetting::Endpoint, BlobField::Endpoint),
    (wire::ChatBlobSetting::Region, BlobField::Region),
    (wire::ChatBlobSetting::Bucket, BlobField::Bucket),
    (wire::ChatBlobSetting::Prefix, BlobField::Prefix),
    (wire::ChatBlobSetting::AccessKeyId, BlobField::AccessKeyId),
    (
        wire::ChatBlobSetting::SecretAccessKey,
        BlobField::SecretAccessKey,
    ),
    (wire::ChatBlobSetting::SessionToken, BlobField::SessionToken),
    (wire::ChatBlobSetting::Admission, BlobField::Admission),
];

#[allow(
    clippy::result_large_err,
    reason = "Tonic owns the ingress error representation"
)]
fn blob_edits(
    items: Vec<wire::ChatBlobSettingEdit>,
) -> Result<BTreeMap<BlobField, BlobEdit>, Status> {
    use wire::chat_blob_setting_edit::Action;
    let mut edits = BTreeMap::new();
    for item in items {
        let edit = match item.action {
            Some(Action::Set(value)) => BlobEdit::Set(value),
            Some(Action::Clear(())) => BlobEdit::Clear,
            None => {
                return Err(Status::invalid_argument(
                    "A Blob setting edit requires an action",
                ));
            }
        };
        let field = BLOB_FIELDS
            .iter()
            .find_map(|&(wire, field)| (wire as i32 == item.field).then_some(field))
            .ok_or_else(|| Status::invalid_argument("Unknown Blob setting field"))?;
        if edits.insert(field, edit).is_some() {
            return Err(Status::invalid_argument("Duplicate Blob setting field"));
        }
    }
    Ok(edits)
}

fn blob_settings(view: BlobSettingsView) -> wire::ChatBlobSettingsView {
    use wire::chat_blob_setting_view::Source;
    let field_id = |field| {
        BLOB_FIELDS
            .iter()
            .find_map(|&(wire, domain)| (domain == field).then_some(wire as i32))
            .unwrap_or(wire::ChatBlobSetting::Unspecified as i32)
    };
    wire::ChatBlobSettingsView {
        revision: view.revision,
        invalid_field: view.invalid.map(field_id),
        configuration_complete: view.connection_configured,
        location_bound: Some(view.location_bound),
        fields: view
            .fields
            .into_iter()
            .map(|item| {
                let (source, environment_variable) = match item.source {
                    None => (Source::Unspecified, None),
                    Some(SettingSource::Unset) => (Source::Unset, None),
                    Some(SettingSource::Admin) => (Source::Admin, None),
                    Some(SettingSource::Environment(name)) => {
                        (Source::Environment, Some(name.to_owned()))
                    }
                };
                wire::ChatBlobSettingView {
                    field: field_id(item.field),
                    source: source.into(),
                    writable: item.writable,
                    configured: item.configured,
                    environment_variable,
                    saved_at_ms: item.saved_at,
                    value: if item.field.is_secret() {
                        None
                    } else {
                        item.value
                    },
                }
            })
            .collect(),
    }
}

fn attachment_policy(limits: chapchoo_domain::AttachmentLimits) -> wire::AttachmentPolicy {
    wire::AttachmentPolicy {
        file_bytes: limits.file_bytes.get(),
        message_bytes: limits.message_bytes.get(),
        count: limits.count.get(),
    }
}

fn session_edit(field: Option<wire::SessionLifetimeEdit>) -> Result<SessionDaysEdit, Status> {
    use wire::session_lifetime_edit::Action;
    match field.map(|field| field.action) {
        None => Ok(SessionDaysEdit::Keep),
        Some(Some(Action::Days(days))) => Ok(SessionDaysEdit::Set(days)),
        Some(Some(Action::Clear(()))) => Ok(SessionDaysEdit::Clear),
        Some(None) => Err(Status::invalid_argument(
            "A lifetime edit requires an action",
        )),
    }
}

fn computer_display_settings(
    value: ComputerDisplaySettingsView,
) -> wire::ComputerDisplaySettingsView {
    use wire::computer_display_settings_view::Source;
    let (source, environment_variable) = match value.source {
        SettingSource::Unset => (Source::Default, None),
        SettingSource::Admin => (Source::Admin, None),
        SettingSource::Environment(name) => (Source::Environment, Some(name.into())),
    };
    wire::ComputerDisplaySettingsView {
        revision: value.revision,
        start_delay_ms: value.start_delay_ms,
        source: source as i32,
        writable: value.writable,
        environment_variable,
        saved_at_ms: value.saved_at,
    }
}

fn session_settings(value: SessionPolicyView) -> wire::SessionLifetimeSettings {
    fn field(value: SessionDaysView) -> wire::SessionLifetimeField {
        use wire::session_lifetime_field::Source;
        let (source, environment_variable) = match value.source {
            SettingSource::Unset => (Source::Default, None),
            SettingSource::Admin => (Source::Admin, None),
            SettingSource::Environment(name) => (Source::Environment, Some(name.to_owned())),
        };
        wire::SessionLifetimeField {
            effective_days: value.effective_days,
            source: source.into(),
            writable: value.writable,
            environment_variable,
            saved_at_ms: value.saved_at,
        }
    }
    wire::SessionLifetimeSettings {
        revision: value.revision,
        max_days: value.max_days,
        validity: Some(field(value.validity)),
        absolute: Some(field(value.absolute)),
    }
}

fn push_policy(value: chapchoo_service::PushPolicy) -> wire::PushDeliveryPolicy {
    wire::PushDeliveryPolicy {
        revision: value.revision,
        enabled: value.enabled,
        writable: value.writable,
        environment_variable: match value.source {
            SettingSource::Environment(name) => Some(name.to_owned()),
            _ => None,
        },
        saved_at_ms: value.saved_at,
    }
}
