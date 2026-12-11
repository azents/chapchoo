mod support;

use base64::{Engine, engine::general_purpose::URL_SAFE};
use chapchoo_crypto::{CredentialCipher, PasswordCost, RootKey};
use chapchoo_persistence::{Store, prepare_sqlite};
use chapchoo_protocol::{
    accounts::{
        authentication_client::AuthenticationClient,
        client_installation_client::ClientInstallationClient,
        installation_client::InstallationClient, team_management_client::TeamManagementClient,
    },
    control::{
        ProviderConnectionCheck, ProviderInvocation, peer_relay_client::PeerRelayClient,
        provider_authentication_client::ProviderAuthenticationClient,
    },
    conversations::{
        AttachmentPickupReport, AttachmentPickupRequest, ChatUploadFrame,
        chat_attachment_upload_client::ChatAttachmentUploadClient,
        connector_attachment_transfer_client::ConnectorAttachmentTransferClient,
    },
};
use chapchoo_rpc::{
    AccountServices, ComponentAuthenticationServices, ComponentConnectionServices, ServiceGroup,
    ServiceGroups, memory_transport,
};
use chapchoo_service::{
    AccountsConfig, AccountsService, AttachmentByteStore, ComputersService,
    ConnectorAttachmentData, FilesystemChatUploads, PasswordWork, SessionPolicy,
};
use std::{
    num::{NonZeroU64, NonZeroUsize},
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};
use tonic::{Code, transport::Server};
type Error = Box<dyn std::error::Error + Send + Sync>;
#[test]
fn selectable_group_unions_deduplicate_shared_services_and_exclude_peers() -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("groups.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([36; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    tokio::runtime::Runtime::new()?.block_on(support::scope(async |fixture| {
        let store = Store::connect_sqlite(path, cipher).await?;
        let expected_fingerprint = store.installation_fingerprint().await?;
        let account = AccountServices::new(Arc::new(AccountsService::new(
            store.clone(),
            PasswordWork::new(1, PasswordCost::new(10)?)?,
            None,
            AccountsConfig {
                general_web_url: "http://localhost:3000".into(),
                setup_proof: None,
                session_policy: SessionPolicy::default(),
            },
        )?));
        let authentication_service = Arc::new(chapchoo_service::AuthenticationService::new(
            store.clone(), Arc::new(support::authentication::Provider::default()), 1,
        )?);
        let authentication = chapchoo_rpc::AuthenticationServices::new(authentication_service.clone());
        let (execution_authentication,_)=support::authentication::execution(fixture,store.clone())?;
        let concurrency = NonZeroUsize::MIN;
        let deadline = Duration::from_secs(10);
        let bytes = AttachmentByteStore::Filesystem(FilesystemChatUploads::open(
            store.clone(), dir.path(), concurrency, NonZeroU64::MIN, deadline,
        )?);
        let capture=chapchoo_rpc::ConversationCaptureServices::new(Arc::new(chapchoo_service::ConversationService::new(store.clone())),Arc::new(AtomicBool::new(true)),execution_authentication)
            .with_attachment_data(ConnectorAttachmentData::new(
                store.clone(), bytes.clone(), concurrency, deadline,
            ).ok_or("Invalid attachment fixture")?);
        let core=Arc::new(chapchoo_service::ConversationService::new(store.clone()));
        let app = Arc::new(ComputersService::new(store.clone()));
        let admission=Arc::new(AtomicBool::new(true));
        let tools=chapchoo_rpc::ServerToolServices::new(
            chapchoo_service::ServerTools::new(Arc::new(chapchoo_service::ConversationToolBackend::new(core.clone()))),
            admission.clone());
        let processor=Arc::new(chapchoo_rpc::ConversationControlProcessor::new(app.clone(),core.clone(),chapchoo_rpc::PeerDelivery::new(app.clone()),admission.clone()));
        let conversations=chapchoo_rpc::ConversationServices::new(core.clone(),
            Arc::new(chapchoo_service::ConversationInputService::new(store.clone(),processor.clone(),4)?),
            Arc::new(chapchoo_service::ConversationStopService::new(store,processor.clone())?),
            Arc::new(chapchoo_service::ConversationAnswerService::new(core,processor)?),admission.clone())
            .with_attachment_uploads(chapchoo_rpc::ChatAttachmentUploadServices::new(
                bytes, admission, concurrency, deadline,
            ));
        let computers = chapchoo_rpc::ComputerServices::new(app.clone());
        let connections = ComponentConnectionServices::new(
            app.clone(),
            "control".into(),
            Arc::new(AtomicBool::new(true)),
        );
        let auth = ComponentAuthenticationServices::new(app, "control".into(), connections.clone());
        for (groups, pickup_enabled) in [
            (vec![ServiceGroup::Client], true),
            (vec![ServiceGroup::Admin], true),
            (vec![ServiceGroup::Control], false),
            (vec![ServiceGroup::Control], true),
            (vec![
                ServiceGroup::Client,
                ServiceGroup::Admin,
                ServiceGroup::Control,
                ServiceGroup::Client,
                ServiceGroup::Admin,
            ], true),
        ] {
            let groups = ServiceGroups::new(groups);
            let capture = if pickup_enabled { capture.clone().with_attachment_pickup() } else { capture.clone() };
            let (channel, incoming) = memory_transport();
            let stopped = fixture.shutdown();
            fixture.server(
                Server::builder()
                    .add_routes(groups.routes(
                        Some(&account),
                        Some(&computers),
                        Some(&authentication),
                        Some(&conversations),
                        Some((&auth, &connections,&capture,&tools)),
                    )?)
                    .serve_with_incoming_shutdown(incoming, async {
                        let _ = stopped.await;
                    }),
            );
            let shared = AuthenticationClient::new(channel.clone()).methods(()).await;
            assert_eq!(
                shared.is_ok(),
                groups.contains(ServiceGroup::Client) || groups.contains(ServiceGroup::Admin)
            );
            let fingerprint = ClientInstallationClient::new(channel.clone())
                .get_fingerprint(())
                .await;
            if groups.contains(ServiceGroup::Client) {
                assert_eq!(fingerprint?.into_inner().fingerprint, expected_fingerprint);
            } else {
                assert_eq!(
                    fingerprint.err().ok_or("Fingerprint RPC outside Client")?.code(),
                    Code::Unimplemented
                );
            }
            let admin = InstallationClient::new(channel.clone())
                .setup_status(())
                .await;
            assert_eq!(admin.is_ok(), groups.contains(ServiceGroup::Admin));
            let client = TeamManagementClient::new(channel.clone())
                .list_teams(())
                .await
                .err()
                .ok_or("Unauthenticated team request accepted")?;
            assert_eq!(
                client.code() == Code::Unimplemented,
                !groups.contains(ServiceGroup::Client)
            );
            let workspace =
                chapchoo_protocol::accounts::admin_workspaces_client::AdminWorkspacesClient::new(
                    channel.clone(),
                )
                .list_teams(())
                .await
                .err()
                .ok_or("Anonymous workspace request accepted")?;
            assert_eq!(
                workspace.code(),
                if groups.contains(ServiceGroup::Admin) {
                    Code::Unauthenticated
                } else {
                    Code::Unimplemented
                }
            );
            let provider = ProviderAuthenticationClient::new(channel.clone())
                .check_connection(ProviderConnectionCheck::default())
                .await
                .err()
                .ok_or("Anonymous component request accepted")?;
            let conversation=chapchoo_protocol::conversations::conversations_client::ConversationsClient::new(channel.clone())
                .current(chapchoo_protocol::conversations::OwnerConversationRequest::default()).await.err().ok_or("Anonymous conversation request accepted")?;
            assert_eq!(conversation.code(),if groups.contains(ServiceGroup::Client) {Code::Unauthenticated} else {Code::Unimplemented});
            let catalogue = chapchoo_protocol::authentication::authentications_client::AuthenticationsClient::new(channel.clone())
                .list(chapchoo_protocol::authentication::ListRequest::default())
                .await.err().ok_or("Anonymous catalogue request accepted")?;
            let captured=chapchoo_protocol::conversations::connector_capture_client::ConnectorCaptureClient::new(channel.clone())
                .inspect(chapchoo_protocol::conversations::CaptureRequest::default()).await.err().ok_or("Anonymous captured source accepted")?;
            assert_eq!(captured.code(),if groups.contains(ServiceGroup::Control) {Code::Unauthenticated} else {Code::Unimplemented});
            let pickup = chapchoo_protocol::conversations::connector_attachment_pickup_client::ConnectorAttachmentPickupClient::new(channel.clone())
                .report_attachment_pickup(AttachmentPickupReport::default()).await.err().ok_or("Default-off pickup reporting accepted")?;
            assert_eq!(pickup.code(), if pickup_enabled && groups.contains(ServiceGroup::Control) {
                Code::Unauthenticated
            } else {
                Code::Unimplemented
            });
            for (group, rejection) in [
                (
                    ServiceGroup::Client,
                    ChatAttachmentUploadClient::new(channel.clone())
                        .upload(tokio_stream::empty::<ChatUploadFrame>())
                        .await.err().ok_or("Anonymous upload accepted")?,
                ),
                (
                    ServiceGroup::Control,
                    ConnectorAttachmentTransferClient::new(channel.clone())
                        .manifest(AttachmentPickupRequest::default())
                        .await.err().ok_or("Anonymous attachment manifest accepted")?,
                ),
            ] {
                assert_eq!(
                    rejection.code(),
                    if groups.contains(group) { Code::Unauthenticated } else { Code::Unimplemented },
                    "{group:?} attachment route, selected {groups:?}",
                );
            }
            let server_tools=chapchoo_protocol::server_tools::server_tools_client::ServerToolsClient::new(channel.clone())
                .catalog(chapchoo_protocol::server_tools::CatalogRequest::default()).await.err().ok_or("Anonymous tool catalog accepted")?;
            assert_eq!(server_tools.code(),if groups.contains(ServiceGroup::Control) {Code::Unauthenticated} else {Code::Unimplemented});
            let credentials=chapchoo_protocol::conversations::connector_capture_client::ConnectorCaptureClient::new(channel.clone())
                .acquire_authentication(chapchoo_protocol::conversations::ExecutionAuthenticationReference::default()).await
                .err().ok_or("Anonymous execution credentials accepted")?;
            assert_eq!(credentials.code(),if groups.contains(ServiceGroup::Control) {Code::Unauthenticated} else {Code::Unimplemented});
            assert_eq!(catalogue.code(), if groups.contains(ServiceGroup::Client) { Code::Unauthenticated } else { Code::Unimplemented });
            assert_eq!(
                provider.code() == Code::Unimplemented,
                !groups.contains(ServiceGroup::Control)
            );
            assert_eq!(
                PeerRelayClient::new(channel.clone())
                    .invoke_provider(ProviderInvocation::default())
                    .await
                    .err()
                    .ok_or("Public peer service")?
                    .code(),
                Code::Unimplemented
            );
            drop(channel);
        }
        assert!(ServiceGroups::default().routes(None, None, None,None, None).is_err());
        assert!(
            ServiceGroups::new([ServiceGroup::Control])
                .routes(None, None, None,None, None)
                .is_err()
        );
        assert!(
            ServiceGroups::new([ServiceGroup::Client])
                .routes(None, None, None,None, None)
                .is_err()
        );
        authentication_service.finish().await?;
        conversations.finish().await?;
        tools.finish().await?;
        Ok(())
    }))
}
