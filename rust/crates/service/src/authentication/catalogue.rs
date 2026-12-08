use super::AuthenticationService;
use crate::ServiceError;
use chapchoo_crypto::SecretDigest;
use chapchoo_persistence::{
    AuthenticationAcceptedResult, AuthenticationRequestResult, AuthenticationScope,
    AuthenticationSummary, DeleteAuthentication, DeleteAuthenticationOutcome, OwnerAdmission,
    RegisterApiKey, RenameAuthentication, ReplaceApiKey, SelectAgentAuthentication,
};

impl AuthenticationService {
    pub async fn list<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &AuthenticationScope,
        after: Option<&str>,
        limit: u32,
        now: i64,
    ) -> Result<Vec<AuthenticationSummary>, ServiceError> {
        Ok(self
            .store
            .external_authentications(actor, scope, after, limit, now)
            .await?)
    }
    pub async fn get<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &AuthenticationScope,
        id: &str,
        now: i64,
    ) -> Result<AuthenticationSummary, ServiceError> {
        Ok(self
            .store
            .external_authentication(actor, scope, id, now)
            .await?)
    }
    pub async fn request_result<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        request: &str,
        now: i64,
    ) -> Result<Option<AuthenticationRequestResult>, ServiceError> {
        Ok(self
            .store
            .external_authentication_request_result(actor, request, now)
            .await?)
    }
    pub async fn register_key<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        draft: &RegisterApiKey,
        now: i64,
    ) -> Result<AuthenticationAcceptedResult, ServiceError> {
        Ok(self
            .store
            .register_external_api_key(actor, draft, now)
            .await?)
    }
    pub async fn replace_key<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        draft: &ReplaceApiKey,
        now: i64,
    ) -> Result<AuthenticationAcceptedResult, ServiceError> {
        Ok(self
            .store
            .replace_external_api_key(actor, draft, now)
            .await?)
    }
    pub async fn rename<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        draft: &RenameAuthentication,
        now: i64,
    ) -> Result<AuthenticationAcceptedResult, ServiceError> {
        Ok(self
            .store
            .rename_external_authentication(actor, draft, now)
            .await?)
    }
    pub async fn delete<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        draft: &DeleteAuthentication,
        now: i64,
    ) -> Result<DeleteAuthenticationOutcome, ServiceError> {
        Ok(self
            .store
            .delete_external_authentication(actor, draft, now)
            .await?)
    }
    pub async fn select_agent(
        &self,
        actor: &SecretDigest,
        draft: &SelectAgentAuthentication,
        now: i64,
    ) -> Result<AuthenticationAcceptedResult, ServiceError> {
        Ok(self
            .store
            .select_agent_authentication(actor, draft, now)
            .await?)
    }
}
