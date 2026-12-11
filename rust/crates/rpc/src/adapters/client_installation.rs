use chapchoo_protocol::accounts as wire;
use tonic::{Request, Response, Status};

use super::HandlerContext;
use crate::status::status;

#[derive(Debug, Clone)]
pub struct ClientInstallationAdapter {
    pub(super) context: HandlerContext,
}

#[tonic::async_trait]
impl wire::client_installation_server::ClientInstallation for ClientInstallationAdapter {
    #[tracing::instrument(skip_all, fields(rpc = "get_fingerprint"))]
    async fn get_fingerprint(
        &self,
        _: Request<()>,
    ) -> Result<Response<wire::InstallationFingerprint>, Status> {
        self.context.admit()?;
        let fingerprint = self
            .context
            .service
            .installation_fingerprint()
            .await
            .map_err(status)?;
        Ok(Response::new(wire::InstallationFingerprint {
            fingerprint: fingerprint.into(),
        }))
    }
}
