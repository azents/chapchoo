use chapchoo_protocol::accounts as wire;
use chapchoo_service::{AcceptanceTime, DomainReason};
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
