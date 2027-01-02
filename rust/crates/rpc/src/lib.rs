//! Per-call authenticated gRPC boundary over application services.
mod adapters;
mod attachment_original;
mod attachment_publication_client;
mod attachment_staging;
mod attachment_transfer;
mod attachment_upload;
mod authentication;
mod component_auth;
mod computers;
mod connection_startup;
mod control_calls;
mod control_streams;
mod conversation_capture;
mod conversation_models;
mod conversation_processor;
mod conversations;
mod delivery;
#[cfg(feature = "server-routes")]
mod groups;
mod ingress;
mod mapping;
mod memory;
mod native_resources;
mod peer;
mod project_instructions;
mod provider_authentication;
mod reports;
mod server_tools;
mod staged_input_body;
mod status;
#[cfg(test)]
#[path = "../tests/support/mod.rs"]
pub(crate) mod test_support;

pub use adapters::AccountServices;
pub use attachment_publication_client::{
    AttachmentPublicationClient, AttachmentPublicationError, AttachmentPublicationOutcome,
    PreparedAttachmentPublication, PreviewDerivative,
};
pub use attachment_staging::{
    AttachmentStagingClient, PreparedStagedOriginals, StagedInput, StagedNativePrompt,
    StagedOriginalIdentifier, StagedOriginalIdentity, StagingError,
};
pub use attachment_transfer::ConnectorAttachmentServices;
pub use attachment_upload::ChatAttachmentUploadServices;
pub use authentication::AuthenticationServices;
pub use authentication::summary as authentication_summary;
pub use component_auth::ComponentAuthenticationServices;
pub use computers::ComputerServices;
pub use connection_startup::reconcile_connection_startups;
pub use control_streams::ComponentConnectionServices;
pub use conversation_capture::{
    ATTACHMENT_PICKUP_REPORT_BYTES, AttachmentPickupServices, ConversationCaptureServices,
};
pub use conversation_processor::{ConversationControlProcessor, PreparedAttachmentObservation};
pub use conversations::ConversationServices;
pub use delivery::PeerDelivery;
#[cfg(feature = "server-routes")]
pub use groups::{ServiceGroup, ServiceGroups};
pub use memory::{MemoryIncoming, memory_transport, memory_transport_pair};
pub use peer::PeerServices;
pub use provider_authentication::{
    ProviderAuthenticator, ProviderBootstrapConfig, ReviewedServiceAccount, ServiceAccountReviewer,
};
pub use server_tools::{AgentAttachmentPreviewServices, ServerToolServices};
pub use staged_input_body::StagedInputBody;
pub use status::DOMAIN_REASON_METADATA;

pub use computers::{GitHubClient, TaskClient};

pub use conversations::owners_stop_all_local;
