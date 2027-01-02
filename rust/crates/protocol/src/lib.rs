//! Generated transport contract, independent of persistence and application code.
//!
//! Debug output deliberately omits every message field, including nested values.
//! Wire encoding and explicit field access remain the credential boundaries.
//!
//! ```compile_fail
//! use chapchoo_persistence::Store;
//! ```

/// Public carrier. Even encrypted records must remain out of diagnostics.
pub mod relay {
    tonic::include_proto!("chapchoo.relay");

    /// In-process metadata attached only after the inner session verifies the device.
    #[derive(Clone, Copy)]
    pub struct AuthenticatedPairing(pub [u8; 32]);

    impl std::fmt::Debug for AuthenticatedPairing {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("AuthenticatedPairing")
                .finish_non_exhaustive()
        }
    }

    macro_rules! redacted_debug {
        ($($message:ty),+ $(,)?) => {$(
            impl std::fmt::Debug for $message {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.debug_struct(stringify!($message)).finish_non_exhaustive()
                }
            }
        )+};
    }
    redacted_debug!(
        Chunk,
        Route,
        Ticket,
        HostRequest,
        Admission,
        Enrollment,
        Grant,
        Renewal,
        Hello,
        Invitation,
        Challenge,
        DeviceProof,
        Session,
    );
}

/// Component tool messages contain private arguments/results and sealed scope.
pub mod server_tools {
    tonic::include_proto!("chapchoo.server_tools");
    /// Canonical Rejection names on received pre-submission RPC errors.
    /// This marker is never attached after the effect owner accepts Submit.
    pub const NOT_EXECUTED_METADATA: &str = "chapchoo-tool-not-executed";
    /// A successful catalog response from a Control with derivative ingress.
    /// This is capability discovery, not authority to publish.
    pub const ATTACHMENT_SEND_METADATA: &str = "chapchoo-tool-attachment-send";
    /// Discovery only, not permission to end a call.
    pub const VOICE_HANGUP_METADATA: &str = "chapchoo-tool-voice-hang-up";
    macro_rules! redacted_debug {
        ($($message:ty),+ $(,)?) => {$(
            impl std::fmt::Debug for $message {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.debug_struct(stringify!($message)).finish_non_exhaustive()
                }
            }
        )+};
    }
    redacted_debug!(
        CallerScope,
        CatalogRequest,
        CatalogResponse,
        Submit,
        AttachmentLaunch,
        AttachmentOriginal,
        SubmitAttachment,
        PreviewIngress,
        PreviewHeader,
        PreviewFrame,
        preview_frame::Part,
        InvocationControl,
        invocation_control::Control,
        Final,
        ToolFailure,
        r#final::Outcome,
        InvocationObservation,
        invocation_observation::Observation,
        ExternalPreparation,
        ExternalReuse,
        ExternalReuseObservation,
        ExternalCatalogChunk,
        ExternalCatalogFrame,
        external_catalog_frame::Payload,
        ExternalCatalogEnd,
        ExternalInvocation,
        GitHubComputerProgram,
        GitHubComputerInspection,
        GitHubComputerInspectionResult,
        GitHubComputerActor,
        GitHubComputerCredentialRequest,
        GitHubComputerCredential,
    );
}

/// Captured observations contain private conversation content, not Debug fields.
pub mod conversations {
    tonic::include_proto!("chapchoo.conversations");
    macro_rules! redacted_debug {
        ($($message:ty),+ $(,)?) => {$(
            impl std::fmt::Debug for $message {
                fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
                    f.debug_struct(stringify!($message)).finish_non_exhaustive()
                }
            }
        )+};
    }
    redacted_debug!(
        NotificationClient,
        NotificationPlatform,
        NotificationTransport,
        NotificationDeliveryChoice,
        NotificationDeliveryChoices,
        NotificationRegistration,
        BindNotificationDestinationRequest,
        NotificationReference,
        notification_reference::Source,
        LocalNotification,
        NativeTarget,
        ModelTarget,
        ModelChoice,
        ModelCapabilities,
        ModelTuning,
        ModelSpeed,
        PermissionMode,
        ModelOptions,
        OwnerConversationModel,
        ModelRecovery,
        OwnerModelSave,
        OwnerModelSaveResult,
        ModelSaveReceipt,
        OptionalModelSaveReceipt,
        ModelObservationReport,
        ModelStartTarget,
        ModelStartRequest,
        ReservedModelStart,
        ModelStartAdmission,
        model_start_admission::Outcome,
        ModelStartReport,
        model_start_report::Outcome,
        CurrentSystemPrompt,
        ProjectInstructionsRequest,
        ProjectInstructionEvidence,
        OptionalTaskReview,
        TaskReview,
        TaskReviewCandidate,
        TaskReviewWorkSession,
        TaskReviewReport,
        task_review_report::Result,
        TaskReviewDecisions,
        TaskReviewDecision,
        TaskDispatchRequest,
        OptionalTaskDispatch,
        TaskDispatch,
        TaskRunAssignment,
        task_run_assignment::Purpose,
        ScheduledTaskAction,
        TaskDispatchCheck,
        TaskDispatchDecline,
        TaskGuidanceMaterial,
        InstructionSource,
        NativeStateReport,
        NativeActivitySample,
        NativeHookReport,
        native_hook_report::Event,
        NativeNormalEnding,
        NativeHookOutcome,
        native_hook_outcome::Outcome,
        ContinuationHandoff,
        ContinuationGrant,
        GoalContextRequest,
        GoalContext,
        NativePreparation,
        WorkTarget,
        StopCommand,
        StopCheck,
        ConnectorCallLeaseCheck,
        ConnectorCallLeaseGrant,
        VoiceStartupContext,
        VoiceHistoryItem,
        StopReport,
        LiveRequestReport,
        LiveRequestObservation,
        InputCommand,
        InputPublicationGrant,
        ChatUploadHeader,
        ChatUploadFrame,
        chat_upload_frame::Part,
        ChatUploadReceipt,
        ChatPreviewRequest,
        ChatPreview,
        ChatOriginalRequest,
        ChatOriginalChunk,
        AttachmentPickupRequest,
        InputAttachmentManifest,
        InputAttachmentMember,
        PullInputAttachmentRequest,
        InputAttachmentFrame,
        VerifyInputAttachmentStaging,
        StagedInputAttachment,
        InputChunkRequest,
        StagedInputChunkRequest,
        InputChunk,
        InputReport,
        InputInsertionReport,
        InputPublicationDrain,
        AttachmentInsertionReport,
        input_insertion_report::Event,
        InputInsertionReceipt,
        AttachmentPickupReport,
        PickedUpOriginal,
        MacOriginalReference,
        InputReportAcknowledgement,
        AnswerCommand,
        AnswerChunkRequest,
        AnswerChunk,
        AnswerReport,
        ExecutionAuthenticationReference,
        BeginAuthenticationRequest,
        LaunchCapture,
        AppliedAuthentication,
        OptionalAppliedAuthentication,
        ExecutionCredentialDescriptor,
        AuthenticationPending,
        AuthenticationSettled,
        ExecutionAuthenticationProgress,
        execution_authentication_progress::State,
        AuthenticationReadRequest,
        AuthenticationPiece,
        AuthenticationHandoffCheck,
        input_report::Result,
        InitialNativeContext,
        HarnessSupply,
        harness_supply::Choice,
        SetupCommand,
        setup_command::Context,
        SetupCheck,
        SetupReport,
        setup_report::Result,
        CaptureSource,
        WorkSessionRoute,
        OptionalWorkSessionStart,
        WorkSessionStart,
        WorkSessionGeneration,
        WorkSessionLaunchAdmission,
        WorkSessionStarted,
        WorkSessionRebind,
        WorkSessionRequest,
        WorkSessionRequestAnswer,
        WorkSessionReport,
        WorkSessionReportReceipt,
        WorkInboxReceiver,
        OptionalWorkInboxNotice,
        WorkInboxNotice,
        WorkInboxDelivery,
        WorkInboxEligibility,
        WorkInboxSettlement,
        WorkSessionCapturePiece,
        WorkSessionStopStatus,
        OptionalWorkInstruction,
        WorkInstruction,
        WorkInstructionSettlement,
        WorkInstructionStart,
        WorkSessionEnded,
        OwnerConversationRequest,
        OwnerCallLeaseRequest,
        OwnerCallOffer,
        OwnerCallAnswer,
        CallCaptionRead,
        CallCaptionSegment,
        CallCaptionBatch,
        owner_call_lease_request::Action,
        ActiveCallLease,
        OwnerCallLeaseResult,
        owner_call_lease_result::Outcome,
        MessageScope,
        NotificationStateRequest,
        ReceiptPosition,
        AgentNotificationState,
        NotificationStatePage,
        VisibleReceiptRange,
        AdvanceReadPositionRequest,
        SetAgentMuteRequest,
        MessageAfter,
        MessageCacheHead,
        OwnerMessagesRequest,
        owner_messages_request::Window,
        MessageMetadata,
        MessageAttachment,
        MessageRegion,
        MessagePageFrame,
        message_page_frame::Part,
        OwnerConversation,
        ObservedNative,
        ChatProgress,
        ConversationWorkSummary,
        ConversationWorkTask,
        ConversationWorkTaskStatus,
        SavedSupply,
        OptionalSavedSupply,
        InputTarget,
        input_target::Target,
        OwnerInputPiece,
        OwnerAttachedInputPiece,
        OwnerIndependentInputPiece,
        OwnerInputAttemptKey,
        OwnerInputAttemptRead,
        OwnerInputAttemptClose,
        InputResultReference,
        OwnerInputAttempt,
        InputAttemptDisposition,
        InputAttemptFailure,
        InputAcceptance,
        OwnerInputProgress,
        owner_input_progress::Outcome,
        OwnerInputResultRequest,
        OwnerInputScope,
        InputAnchor,
        OwnerInputsRequest,
        RetainedInput,
        RetainedInputs,
        OwnerInputRead,
        OwnerDeleteInput,
        OwnerRetryInput,
        InputDelivery,
        input_delivery::Observation,
        OwnerInputStatus,
        InputPreparation,
        input_preparation::Observation,
        AnswerStrings,
        AnswerValue,
        answer_value::Value,
        AnswerField,
        AnswerFields,
        FormAcceptance,
        TypedAnswer,
        typed_answer::Answer,
        OwnerAnswerPiece,
        AnswerAcceptance,
        OwnerAnswerProgress,
        owner_answer_progress::Outcome,
        OwnerAnswerResultRequest,
        OwnerAnswerStatus,
        OwnerRequestAnswer,
        OwnerAnswerRead,
        OwnerLiveRequests,
        LiveRequest,
        LiveRequestList,
        RecordSource,
        RecordAnchor,
        OwnerRecordsRequest,
        RecordMetadata,
        RecordRegion,
        OwnerFieldsRequest,
        FieldMetadata,
        RecordFields,
        OwnerFieldRead,
        FieldChunk,
        SaveSupplyRequest,
        SupplySaveResultRequest,
        OwnerStopRequest,
        OwnerAllStopRequest,
        OwnerStopResultRequest,
        StopReceipt,
        OptionalStopReceipt,
        SourcePosition,
        CaptureRequest,
        CurrentCaptureRequest,
        CurrentCaptureState,
        CaptureState,
        BindCaptureRequest,
        CapturePiece,
        PieceAccepted,
        PairPublished,
        CapturePieceResult,
        capture_piece_result::Outcome,
        CompleteCaptureRequest,
    );
}
/// Backend catalogue and device acquisition; all messages omit fields in Debug.
pub mod authentication {
    tonic::include_proto!("chapchoo.authentication");
    macro_rules! redacted_debug {
        ($($message:ty),+ $(,)?) => {$(
            impl std::fmt::Debug for $message {
                fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.debug_struct(stringify!($message)).finish_non_exhaustive()
                }
            }
        )+};
    }
    redacted_debug!(
        Scope,
        scope::Owner,
        Authentication,
        ListRequest,
        AuthenticationList,
        RecordRequest,
        RegisterKeyRequest,
        ReplaceKeyRequest,
        RenameRequest,
        DeleteRequest,
        RecordIdentity,
        SelectionIdentity,
        DeviceIdentity,
        AcceptedResult,
        accepted_result::Result,
        DeleteResult,
        delete_result::Outcome,
        RequestResultRequest,
        HistoricalResult,
        ReauthenticateTarget,
        StartDeviceRequest,
        DeviceRequest,
        CancelDeviceRequest,
        PendingDevice,
        DeviceProgress,
        device_progress::State,
        ExpectedSelection,
        SelectAgentRequest,
        AgentSelection,
    );
}

/// Computer domain contracts carry private names and identities; formatting is
/// field-free just like account and component messages.
pub mod computers {
    tonic::include_proto!("chapchoo.computers");
    macro_rules! redacted_debug {
        ($($message:ty),+ $(,)?) => {$(
            impl std::fmt::Debug for $message {
                fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
                    f.debug_struct(stringify!($message)).finish_non_exhaustive()
                }
            }
        )+};
    }
    redacted_debug!(
        Page,
        AgentRequest,
        AgentTaskPageRequest,
        AgentTaskPage,
        AgentTaskSummary,
        AgentTaskState,
        AgentTaskAttention,
        AgentTaskRequest,
        AgentTaskDetail,
        WorkSessionOwnerScope,
        WorkSessionRow,
        WorkSessionList,
        WorkSessionListRequest,
        WorkSessionCoordinationEvent,
        WorkSessionTimelineRequest,
        WorkSessionTimeline,
        WorkSessionTimelineItem,
        WorkSessionTimelineField,
        WorkSessionTimelineMore,
        WorkSessionOwnerInstruction,
        WorkSessionInstructionReceipt,
        WorkSessionOwnerStop,
        WorkSessionOwnerLimit,
        WorkSessionLimitStatus,
        WorkSessionApprovalCursor,
        WorkSessionApprovalQuery,
        WorkSessionLiveApprovals,
        WorkSessionLiveApproval,
        WorkSessionOwnerAnswer,
        AgentTaskDocumentField,
        AgentTaskDocumentRequest,
        AgentTaskDocumentChunk,
        PauseAgentTask,
        AgentTaskRecurrence,
        AgentTaskExecutionState,
        AgentTaskExecutionCause,
        AgentTaskActivityRequest,
        AgentTaskActivity,
        AgentTaskReviewSummary,
        AgentTaskReviewOutcome,
        AgentTaskSchedule,
        AgentTaskExecution,
        AgentTaskExecutionCommand,
        agent_task_execution_command::Action,
        AgentTaskExecutionReceipt,
        AgentTaskChange,
        agent_task_change::Action,
        AgentTaskChangeReceipt,
        TeamAgentRequest,
        UpdateAgentProfileRequest,
        ExpectedAgentProfile,
        SystemPrompt,
        SaveSystemPromptRequest,
        CreationResultRequest,
        HistoricalCreationResult,
        PresentCreation,
        historical_creation_result::Outcome,
        AgentListRequest,
        LocalInputRequest,
        LocalInputState,
        CreateAgentRequest,
        create_agent_request::Environment,
        CreateAgentResult,
        MacComputerProof,
        FinishMacWorkspaceRequest,
        MacMaintenanceRequest,
        MacMaintenanceResult,
        mac_maintenance_request::Participant,
        mac_maintenance_request::Action,
        MacAssignmentRequest,
        MacAssignment,
        MacAssignments,
        ReserveMacExecutionRequest,
        ReleaseMacExecutionRequest,
        MacExecutionSession,
        RemovedCreation,
        Agent,
        AgentList,
        AgentProfileImage,
        AgentProfileImages,
        AgentHandleRequest,
        HandleAvailability,
        ProviderChoice,
        ProviderChoices,
        ActionAvailability,
        Computer,
        LifecycleRequest,
        PreparationRetryRequest,
        ForceRemoveRequest,
        SaveGitHubAppRequest,
        ExistingGitHubApp,
        WithdrawGitHubAppRequest,
        GitHubAppRegistration,
        GitHubAppsRequest,
        GitHubApps,
        GitHubAppGrantsRequest,
        GitHubAppGrant,
        GitHubAppGrants,
        StartGitHubDeviceRequest,
        GitHubDeviceRequest,
        GitHubDeviceChallenge,
        GitHubDeviceAuthorized,
        GitHubDeviceFailure,
        GitHubDeviceSession,
        git_hub_device_session::State,
        GitHubPermission,
        GitHubAccess,
        GitHubPermissionGrant,
        GitHubRepositoryAccess,
        GitHubAppUserSelection,
        GitHubAppBotSelection,
        GitHubScopeChoicesRequest,
        git_hub_scope_choices_request::Source,
        GitHubScopeChoices,
        GitHubInstallationChoice,
        GitHubRepositoryChoice,
        SelectGitHubAppRequest,
        select_git_hub_app_request::Source,
        agent_git_hub_app::Source,
        GitHubAppUserIdentity,
        GitHubAppBotIdentity,
        AgentGitHubApp,
        AgentGitHubAppSelection,
        RegisterGitHubPatRequest,
        GitHubPatGrant,
        GitHubPatPageRequest,
        GitHubPatGrants,
        AgentGitHubPatSelection,
        AgentGitHubPat,
        SelectGitHubPat,
        ChangeGitHubPatRequest,
        GitHubComputerAuthentication,
        change_git_hub_pat_request::Change,
        AgentIntegrationListRequest,
        AgentIntegrationList,
        AgentIntegration,
        agent_integration::Settings,
        AgentMcpSettings,
        AgentMcpConnectionDraft,
        agent_mcp_connection_draft::Authentication,
        AgentMcpDraft,
        UpdateAgentMcp,
        AgentIntegrationChangeRequest,
        agent_integration_change_request::Change,
        AgentIntegrationReceipt,
        AgentIntegrationResultRequest,
        AgentIntegrationResult,
        TestMcpConnectionRequest,
        TestMcpConnectionResult,
        test_mcp_connection_result::Outcome,
        ProviderCapabilities,
        ProviderSummary,
        ProviderList,
        InventoryRequest,
        InventoryComputer,
        ComputerInventory,
        ResourceCursor,
        ResourcePage,
        InventoryResource,
        ResourceInventory,
        create_agent_result::Outcome,
    );
}

/// Generated Protobuf messages and Tonic clients/servers.
pub mod accounts {
    tonic::include_proto!("chapchoo.accounts");
    use chat_blob_setting_edit::Action as ChatBlobSettingEditAction;
    use chat_blob_setting_view::Source as ChatBlobSettingViewSource;
    use computer_display_settings_view::Source as ComputerDisplaySettingsSource;
    use session_lifetime_edit::Action as SessionLifetimeEditAction;
    use session_lifetime_field::Source as SessionLifetimeFieldSource;
    use update_computer_display_settings_request::StartDelay as ComputerStartDelayEdit;

    macro_rules! redacted_debug {
        ($($message:ident),+ $(,)?) => {
            $(
                impl std::fmt::Debug for $message {
                    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.debug_struct(stringify!($message)).finish_non_exhaustive()
                    }
                }
            )+
        };
    }

    // Adding a message requires explicitly choosing this secret-safe formatting
    // policy; the inherited missing_debug_implementations gate enforces it.
    redacted_debug!(
        User,
        DisplaySettings,
        DisplayPatch,
        InstallationFingerprint,
        ClientChange,
        LoginMethods,
        AuthSession,
        PasswordLoginRequest,
        SendCodeRequest,
        CodeChallenge,
        VerifyCodeRequest,
        RenewRequest,
        SignupEmailRequest,
        DeliveryAccepted,
        ProofRequest,
        ProofPreview,
        RedeemSignupRequest,
        RedeemPasswordResetRequest,
        SetupStatusResult,
        InitializeRequest,
        AttachmentPolicy,
        ChatBlobSetting,
        ChatBlobSettingView,
        ChatBlobSettingViewSource,
        ChatBlobSettingsView,
        ChatBlobSettingEdit,
        ChatBlobSettingEditAction,
        UpdateChatBlobSettingsRequest,
        PushDeliveryPolicy,
        UpdatePushDeliverySettingsRequest,
        ComputerDisplaySettingsView,
        ComputerDisplaySettingsSource,
        UpdateComputerDisplaySettingsRequest,
        ComputerStartDelayEdit,
        SessionLifetimeSettings,
        SessionLifetimeField,
        SessionLifetimeFieldSource,
        SessionLifetimeEdit,
        SessionLifetimeEditAction,
        UpdateSessionLifetimeSettings,
        Team,
        Teams,
        TeamRequest,
        TeamHandleRequest,
        TeamHandleAvailability,
        CreateTeamRequest,
        UpdateTeamRequest,
        Member,
        Members,
        MemberRequest,
        SetMemberRoleRequest,
        Invitation,
        Invitations,
        InviteMemberRequest,
        ProcessInvitationRequest,
        IssueGrantRequest,
        GrantRequest,
        ListGrantsRequest,
        Grant,
        Grants,
        IssuedGrant,
    );
}

/// Computer component and trusted per-call peer contracts.
pub mod control {
    tonic::include_proto!("chapchoo.control");
    macro_rules! redacted_debug {
        ($($message:path),+ $(,)?) => {
            $(impl std::fmt::Debug for $message {
                fn fmt(&self,f:&mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.debug_struct(stringify!($message)).finish_non_exhaustive()
                }
            })+
        };
    }
    redacted_debug!(
        ProviderKeyRequest,
        ProviderAuthenticationRequest,
        provider_authentication_request::Evidence,
        ProviderConnectionCheck,
        ConnectorConnectionCheck,
        ProviderCommandCheck,
        ProviderCommandAdmission,
        ProviderReport,
        ProviderSavedMount,
        ConnectorCommandCheck,
        ProviderCapabilities,
        ProviderConfiguration,
        ComponentKey,
        ProviderCredentials,
        ConnectorSessionRequest,
        ConnectorSession,
        RevokeConnectorSessionRequest,
        ConnectorKeyRequest,
        ProviderHello,
        ConnectorHello,
        Connected,
        Heartbeat,
        ConnectorSavedMount,
        HeartbeatAccepted,
        CallIdentity,
        CancelCall,
        ComputerContext,
        ManagedResource,
        NativeAllocationWitness,
        DockerContainerNative,
        DockerVolumeNative,
        DockerVolumeIdentity,
        managed_resource::Native,
        OwnedPresent,
        owned_present::NativeIdentity,
        DefinitivelyAbsent,
        definitively_absent::ExpectedNativeIdentity,
        UnknownResource,
        ResourceEvidence,
        resource_evidence::Evidence,
        ResourceObservation,
        ExecutionObservation,
        ConnectorObservation,
        ObserveResources,
        PrepareExecution,
        DockerPreparation,
        RetireExecution,
        CleanupResources,
        ProviderCommand,
        provider_command::Operation,
        ObserveConnector,
        StageInputAttachments,
        ObserveStagedAttachments,
        StagedAttachmentSet,
        ReadSharedOriginal,
        OriginalLocation,
        ReadSharedOriginalResult,
        VoiceOffer,
        ForwardStagedAttachments,
        ConnectorCommand,
        connector_command::Operation,
        ProviderResult,
        ConnectorResult,
        ProviderFrame,
        provider_frame::Payload,
        ConnectorFrame,
        connector_frame::Payload,
        ControlFrame,
        control_frame::Payload,
        UserAuthority,
        QueuedInputAuthority,
        ReconciliationAuthority,
        PeerAuthority,
        peer_authority::Context,
        ExpectedOwner,
        ProviderInvocation,
        ProviderConvergence,
        ConnectorInvocation,
        ProviderInvocationResult,
        ConnectorInvocationResult,
    );
}

// All three transports share the same exclusive location contract. An empty
// path is the internal representation of a token-backed Mac reference.
macro_rules! original_location {
    ($message:ty,$path:ident) => {
        impl $message {
            pub fn encode_location(mut self) -> Self {
                if self.identity_kind == "macos-token-v2" {
                    self.$path.clear();
                    self.identity_kind.clear();
                    self.mac_reference = Some(conversations::MacOriginalReference {
                        binding: std::mem::take(&mut self.volume_identity),
                        token: std::mem::take(&mut self.file_identity),
                    });
                }
                self
            }
            pub fn decode_location(mut self) -> Option<Self> {
                if let Some(reference) = self.mac_reference.take() {
                    if !self.$path.is_empty()
                        || !self.identity_kind.is_empty()
                        || !self.volume_identity.is_empty()
                        || !self.file_identity.is_empty()
                        || reference.binding.len() != 16
                        || reference.token.len() != 16
                    {
                        return None;
                    }
                    self.identity_kind = "macos-token-v2".into();
                    self.volume_identity = reference.binding;
                    self.file_identity = reference.token;
                } else if self.identity_kind == "macos-token-v2" || !self.$path.starts_with('/') {
                    return None;
                }
                Some(self)
            }
        }
    };
}
original_location!(conversations::PickedUpOriginal, path);
original_location!(server_tools::AttachmentOriginal, original_path);
original_location!(control::OriginalLocation, path);

#[cfg(test)]
mod tests {
    use super::accounts::*;
    #[test]
    fn mac_originals_have_no_file_path_and_reject_mixed_locations() {
        let original = super::control::OriginalLocation {
            identity_kind: "macos-token-v2".into(),
            volume_identity: vec![1; 16],
            file_identity: vec![2; 16],
            ..Default::default()
        };
        assert!(original.clone().decode_location().is_none());
        let wire = original.clone().encode_location();
        assert!(
            wire.path.is_empty()
                && wire.file_identity.is_empty()
                && wire.volume_identity.is_empty()
                && wire.identity_kind.is_empty()
        );
        assert_eq!(wire.clone().decode_location(), Some(original));
        let mut mixed = wire.clone();
        mixed.path = "/private".into();
        assert!(mixed.decode_location().is_none());
        let mut malformed = wire;
        if let Some(location) = &mut malformed.mac_reference {
            location.token.pop();
        }
        assert!(malformed.decode_location().is_none());
    }

    #[test]
    fn execution_credential_wire_debug_omits_bytes_and_nested_metadata() {
        use super::conversations as c;
        let descriptor = c::ExecutionCredentialDescriptor {
            account_id: Some("private-account-marker".into()),
            credential_source: vec![91; 24],
            ..Default::default()
        };
        let values: Vec<Box<dyn std::fmt::Debug>> = vec![
            Box::new(c::AuthenticationPiece {
                descriptor: Some(descriptor.clone()),
                content: b"private-key-marker".to_vec(),
                offset: 0,
            }),
            Box::new(c::execution_authentication_progress::State::Current(
                descriptor.clone(),
            )),
            Box::new(c::ExecutionAuthenticationProgress {
                state: Some(c::execution_authentication_progress::State::Current(
                    descriptor,
                )),
            }),
        ];
        for value in values {
            let rendered = format!("{value:?}");
            assert!(rendered.ends_with("{ .. }"));
            for field in [
                "content",
                "credential_source",
                "private-account-marker",
                "private-key-marker",
            ] {
                assert!(!rendered.contains(field));
            }
        }
    }

    #[test]
    fn component_and_peer_oneof_debug_never_exposes_fields() {
        use super::control as c;
        let secret = "component-secret-that-must-not-appear";
        let prepare = c::PrepareExecution {
            connector_initial_key: secret.into(),
            ..Default::default()
        };
        let command = c::ProviderCommand {
            operation: Some(c::provider_command::Operation::Prepare(prepare.clone())),
            ..Default::default()
        };
        let values: Vec<Box<dyn std::fmt::Debug>> = vec![
            Box::new(c::ComponentKey {
                token: secret.into(),
                ..Default::default()
            }),
            Box::new(c::ConnectorSession {
                initial_key: secret.into(),
                ..Default::default()
            }),
            Box::new(prepare.clone()),
            Box::new(c::provider_command::Operation::Prepare(prepare)),
            Box::new(command.clone()),
            Box::new(c::control_frame::Payload::Provider(command.clone())),
            Box::new(c::ControlFrame {
                payload: Some(c::control_frame::Payload::Provider(command)),
            }),
            Box::new(c::peer_authority::Context::User(c::UserAuthority {
                session_credential_digest: secret.as_bytes().to_vec(),
            })),
            Box::new(c::peer_authority::Context::QueuedInput(
                c::QueuedInputAuthority {
                    agent_id: secret.into(),
                    conversation_id: secret.into(),
                    input_id: secret.into(),
                    claim_id: secret.into(),
                },
            )),
        ];
        for value in values {
            let rendered = format!("{value:?}");
            assert!(!rendered.contains(secret));
            assert!(!rendered.contains("session_credential_digest"));
            assert!(rendered.ends_with("{ .. }"));
        }
    }

    #[test]
    fn credential_debug_never_exposes_fields() {
        let credential = "secret-that-must-not-appear";
        let messages: Vec<Box<dyn std::fmt::Debug>> = vec![
            Box::new(PasswordLoginRequest {
                email: credential.into(),
                password: credential.into(),
            }),
            Box::new(AuthSession {
                token: credential.into(),
                user: Some(User {
                    email: credential.into(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            Box::new(CodeChallenge {
                binding: credential.into(),
                ..Default::default()
            }),
            Box::new(VerifyCodeRequest {
                email: credential.into(),
                binding: credential.into(),
                code: credential.into(),
            }),
            Box::new(RenewRequest {
                token: credential.into(),
            }),
            Box::new(ProofRequest {
                proof: credential.into(),
            }),
            Box::new(RedeemSignupRequest {
                proof: credential.into(),
                email: credential.into(),
                password: credential.into(),
                display: None,
            }),
            Box::new(RedeemPasswordResetRequest {
                proof: credential.into(),
                password: credential.into(),
            }),
            Box::new(InitializeRequest {
                installation_proof: credential.into(),
                email: credential.into(),
                password: credential.into(),
                display: None,
            }),
            Box::new(IssuedGrant {
                proof: credential.into(),
                url: credential.into(),
                ..Default::default()
            }),
        ];
        for message in messages {
            let rendered = format!("{message:?}");
            assert!(!rendered.contains(credential));
            assert!(rendered.ends_with("{ .. }"));
        }
    }
}
