use chapchoo_domain::SettingSource;
use chapchoo_protocol::accounts as wire;
use chapchoo_service::{
    AcceptanceTime, DomainReason, SessionDaysEdit, SessionDaysView, SessionPolicyEdits,
    SessionPolicyView,
};
use std::num::NonZeroU64;
use tonic::{Request, Response, Status};

use super::HandlerContext;
use crate::{ingress as input, mapping as output, status::status};

#[derive(Debug, Clone)]
pub struct InstallationAdapter {
    pub(super) context: HandlerContext,
}

#[tonic::async_trait]
impl wire::installation_server::Installation for InstallationAdapter {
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
