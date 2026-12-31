//! Claim-scoped pre-forward manifest and authenticated staging evidence.

use super::attachments::PendingS3Write;
use super::*;

pub struct AttachmentPickup<'a> {
    pub operation: &'a ConversationOperationForwarding<'a>,
    pub claim_id: &'a str,
}

/// A pre-forward classification, never a native delivery grant.
pub enum QueuedAttachmentPreparation {
    TextOnly,
    AlreadyAttempted,
    Stage {
        computer_id: String,
        execution_id: String,
    },
}

impl fmt::Debug for QueuedAttachmentPreparation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QueuedAttachmentPreparation([REDACTED])")
    }
}

/// Only the backend byte reader receives the private storage location.
#[derive(Clone, PartialEq, Eq)]
pub struct PendingAttachment {
    pub attachment_id: String,
    pub display_name: String,
    pub size_bytes: u64,
    pub sha256: [u8; 32],
    object_key: String,
    s3_version: Option<Option<String>>,
}

impl PendingAttachment {
    pub fn object_key(&self) -> &str {
        &self.object_key
    }

    /// None denotes filesystem storage; Some(None) denotes unversioned S3.
    pub fn s3_version(&self) -> Option<Option<&str>> {
        self.s3_version.as_ref().map(|version| version.as_deref())
    }
}

/// Length and SHA-256 measured from the privately staged originals.
pub struct StagedAttachment {
    pub attachment_id: String,
    pub size_bytes: u64,
    pub sha256: [u8; 32],
}

pub(super) fn matches_manifest(
    expected: &[PendingAttachment],
    reported: &[StagedAttachment],
) -> bool {
    !expected.is_empty()
        && expected.len() == reported.len()
        && expected.iter().zip(reported).all(|(expected, actual)| {
            expected.attachment_id == actual.attachment_id
                && expected.size_bytes == actual.size_bytes
                && expected.sha256 == actual.sha256
        })
}

/// Process-local evidence only; does not grant a native effect or a byte read.
pub struct VerifiedAttachmentPickup {
    agent_id: String,
    conversation_id: String,
    operation_id: String,
    claim_id: String,
    execution_id: String,
    session_id: String,
    control_id: String,
    connection_id: String,
    target: ConversationDeliveryTarget,
    stage_call_id: Option<String>,
}

impl VerifiedAttachmentPickup {
    /// Connector manifest verification alone is not a queued observation.
    pub(super) fn matches_stage(&self, call: &str) -> bool {
        self.stage_call_id.as_deref() == Some(call)
    }

    /// This binding must be checked alongside the live claim and route before
    /// forwarding. A new route or a new consumer must restage or reverify.
    pub fn binds(
        &self,
        draft: &ConversationOperationForwarding<'_>,
        claim_id: &str,
        execution_id: &str,
        connector_session_id: &str,
        route: &crate::ComponentRoute,
    ) -> bool {
        self.agent_id == draft.agent_id
            && self.conversation_id == draft.conversation_id
            && self.operation_id == draft.operation_id
            && &self.target == draft.target
            && self.claim_id == claim_id
            && self.execution_id == execution_id
            && self.session_id == connector_session_id
            && self.control_id == route.control_id
            && self.connection_id == route.connection_id
    }
}

macro_rules! safe_debug {
    ($($kind:ty),+ $(,)?) => {$(
        impl fmt::Debug for $kind {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($kind), "([REDACTED])"))
            }
        }
    )+};
}
safe_debug!(
    AttachmentPickup<'_>,
    PendingAttachment,
    StagedAttachment,
    VerifiedAttachmentPickup
);

#[derive(diesel::QueryableByName)]
pub(super) struct ManifestRow {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    display_name: String,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    object_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<BigInt>)]
    size_bytes: Option<i64>,
    #[diesel(sql_type = Nullable<Binary>)]
    sha256: Option<Vec<u8>>,
    #[diesel(sql_type = Nullable<Text>)]
    write_context: Option<String>,
}

impl ManifestRow {
    pub(super) fn attachment(self) -> Result<PendingAttachment, StoreError> {
        // A settled loss or retirement leaves the ordered attachment record
        // but removes its pending representation. This is an unavailable set,
        // not malformed metadata for a representation that still exists.
        let object = self.object_id.ok_or(StoreError::InvalidTransition)?;
        let sha256 = self
            .sha256
            .ok_or(StoreError::Integrity)?
            .try_into()
            .map_err(|_| StoreError::Integrity)?;
        let s3_version = match self.write_context {
            Some(context) => {
                match serde_json::from_str(&context).map_err(|_| StoreError::Integrity)? {
                    PendingS3Write::Published { version_id } => Some(version_id),
                    _ => return Err(StoreError::Integrity),
                }
            }
            None => None,
        };
        Ok(PendingAttachment {
            attachment_id: self.id.to_dto(EntityKind::ChatAttachment),
            display_name: self.display_name,
            size_bytes: u64::try_from(self.size_bytes.ok_or(StoreError::Integrity)?)
                .map_err(|_| StoreError::Integrity)?,
            sha256,
            object_key: object.to_dto(EntityKind::ChatAttachmentObject),
            s3_version,
        })
    }
}

// A missing pending object must fail the complete set, not shorten it.
macro_rules! pending_manifest {
    ($connection:expr,$dialect:expr,$conversation:expr,$input:expr) => {{
        use $crate::conversations::attachment_pickup::ManifestRow;
        diesel::sql_query($dialect.query(
            "SELECT a.id,a.display_name,o.object_id,o.size_bytes,o.sha256,o.write_context
             FROM chat_input_file_links l JOIN chat_attachments a ON a.id=l.attachment_id AND a.conversation_id=l.conversation_id
             LEFT JOIN chat_attachment_objects o ON o.attachment_id=a.id AND o.namespace='PENDING' AND o.completed_at IS NOT NULL
             WHERE l.conversation_id=? AND l.operation_id=? ORDER BY l.ordinal",
        ))
        .bind::<IdentitySql,_>($conversation)
        .bind::<IdentitySql,_>($input)
        .load::<ManifestRow>($connection).await?
        .into_iter()
        .map(ManifestRow::attachment)
        .collect::<Result<Vec<_>,_>>()?
    }};
}
pub(super) use pending_manifest;

#[derive(diesel::QueryableByName)]
pub(super) struct PickupScopeCount {
    #[diesel(sql_type = BigInt)]
    pub(super) n: i64,
}

/// Non-locking prequalification; follow with queued owner and locked route
/// validation, in that order.
macro_rules! observed_pickup_computer {
    ($connection:expr,$dialect:expr,$source:expr,$conversation:expr,$agent:expr) => {{
        let observed = $crate::conversations::authority::observed_connector!($connection, $dialect, $source);
        let scope = diesel::sql_query($dialect.query(
            "SELECT CAST(count(*) AS BIGINT) AS n FROM conversations c JOIN agents a ON a.id=c.agent_id WHERE c.id=? AND a.id=? AND a.computer_id=?",
        ))
        .bind::<IdentitySql,_>($conversation)
        .bind::<IdentitySql,_>($agent)
        .bind::<IdentitySql,_>(observed.computer_id)
        .get_result::<$crate::conversations::attachment_pickup::PickupScopeCount>($connection).await?;
        if scope.n != 1 || !observed.matches_agent($agent, observed.computer_id) {
            return Err(StoreError::NotFound);
        }
        observed.computer_id
    }};
}
pub(super) use observed_pickup_computer;

enum PickupRoute<'a> {
    Connector(&'a crate::ConnectorSource<'a>),
    Queued {
        expected: &'a crate::ResolvedRoute,
        execution: EntityId,
    },
}

impl Store {
    /// Classify a Ready input using its exact, still-live submitting claim.
    /// Attachment input never takes the ordinary text lane.
    pub async fn queued_attachment_preparation(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
        request_id: &str,
    ) -> Result<QueuedAttachmentPreparation, StoreError> {
        self.queued_attachment_preparation_for_storage(
            authority, expected, draft, request_id, false,
        )
        .await
    }

    pub async fn queued_attachment_preparation_for_storage(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
        request_id: &str,
        hosted: bool,
    ) -> Result<QueuedAttachmentPreparation, StoreError> {
        if authority.agent_id != draft.agent_id
            || authority.conversation_id != draft.conversation_id
            || authority.input_id != draft.operation_id
        {
            return Err(StoreError::InvalidInput);
        }
        let (agent, conversation, operation) = super::delivery::ids(draft)?;
        operation!(self, |connection, dialect| {
            let Some((owner, _)) =
                super::waiting::queued_owned_agent!(connection, dialect, authority)
            else {
                return Err(StoreError::InvalidTransition);
            };
            if super::attachments::input_uploads!(connection, dialect, operation).is_empty() {
                return Ok(QueuedAttachmentPreparation::TextOnly);
            }
            let attempts = diesel::sql_query(dialect.query(
                "SELECT CAST(count(*) AS BIGINT) AS n FROM conversation_input_delivery WHERE operation_id=?",
            )).bind::<IdentitySql,_>(operation).get_result::<PickupScopeCount>(connection).await?;
            if attempts.n != 0 {
                return Ok(QueuedAttachmentPreparation::AlreadyAttempted);
            }
            let (route, _) = super::delivery::dispatch_route!(
                connection,
                dialect,
                expected,
                owner.computer_id,
                agent
            );
            let row = conversation!(connection, dialect, conversation);
            super::delivery::current(&row, agent, draft.target)?;
            if row.source_state != "READY"
                || !super::authority::input_ready!(
                    connection,
                    dialect,
                    route.computer_id,
                    Some(agent)
                )
            {
                return Err(StoreError::InvalidTransition);
            }
            let exact = diesel::sql_query(dialect.query(
                "SELECT CAST(count(*) AS BIGINT) AS n FROM computers c
                 JOIN current_connector_executions e ON e.computer_id=c.id
                 JOIN conversation_inputs i ON i.conversation_id=? AND i.id=?
                 WHERE c.id=? AND c.current_request_id=? AND e.execution_id=?
                 AND (e.local_agent_id IS NULL OR e.local_agent_id=?)
                 AND (i.target_snapshot IS NULL OR i.target_snapshot=?)",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(operation)
            .bind::<IdentitySql, _>(route.computer_id)
            .bind::<Text, _>(request_id)
            .bind::<IdentitySql, _>(route._execution_id)
            .bind::<IdentitySql, _>(agent)
            .bind::<Text, _>(draft.target.snapshot.as_str())
            .get_result::<PickupScopeCount>(connection)
            .await?;
            if exact.n != 1 {
                return Err(StoreError::Conflict);
            }
            // Before issuing a staging call, let the current Kubernetes
            // route finish its mount observation. This is a retryable
            // pre-effect transition, never a rejection of the accepted input.
            if hosted {
                crate::kubernetes_mounts::require_live_hosted_mount!(
                    connection,
                    dialect,
                    route.computer_id,
                    &expected.component.connection_id
                );
            }
            Ok(QueuedAttachmentPreparation::Stage {
                computer_id: route.computer_id.to_dto(EntityKind::Computer),
                execution_id: route._execution_id.to_dto(EntityKind::Execution),
            })
        })
    }

    pub async fn connector_attachment_manifest(
        &self,
        source: &crate::ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
    ) -> Result<Vec<PendingAttachment>, StoreError> {
        self.connector_attachment_manifest_for_storage(source, pickup, false)
            .await
    }

    pub async fn connector_attachment_manifest_for_storage(
        &self,
        source: &crate::ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
        hosted: bool,
    ) -> Result<Vec<PendingAttachment>, StoreError> {
        Ok(self
            .attachment_pickup_snapshot(PickupRoute::Connector(source), pickup, None, hosted)
            .await?
            .0)
    }

    /// The backend byte reader observed exact storage absence. No Connector
    /// request can assert this evidence. Re-check the live claim, original
    /// route, full manifest and absence of a grant in the same transaction.
    pub async fn confirm_missing_pending_attachment(
        &self,
        source: &crate::ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
        observed_manifest: &[PendingAttachment],
        missing: &PendingAttachment,
    ) -> Result<(), StoreError> {
        self.confirm_missing_pending_attachment_for_storage(
            source,
            pickup,
            observed_manifest,
            missing,
            false,
        )
        .await
    }

    pub async fn confirm_missing_pending_attachment_for_storage(
        &self,
        source: &crate::ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
        observed_manifest: &[PendingAttachment],
        missing: &PendingAttachment,
        hosted: bool,
    ) -> Result<(), StoreError> {
        self.attachment_pickup_snapshot(
            PickupRoute::Connector(source),
            pickup,
            Some((observed_manifest, missing)),
            hosted,
        )
        .await?;
        Ok(())
    }

    pub async fn verify_connector_attachment_pickup(
        &self,
        source: &crate::ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
        reported: &[StagedAttachment],
    ) -> Result<VerifiedAttachmentPickup, StoreError> {
        self.verify_connector_attachment_pickup_for_storage(source, pickup, reported, false)
            .await
    }

    pub async fn verify_connector_attachment_pickup_for_storage(
        &self,
        source: &crate::ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
        reported: &[StagedAttachment],
        hosted: bool,
    ) -> Result<VerifiedAttachmentPickup, StoreError> {
        let (manifest, authority) = self
            .attachment_pickup_snapshot(PickupRoute::Connector(source), pickup, None, hosted)
            .await?;
        if !matches_manifest(&manifest, reported) {
            return Err(StoreError::Conflict);
        }
        Ok(authority)
    }

    /// Recheck the measured set returned by the pinned Connector against the
    /// live submitting authority and current manifest. This grants no effect.
    pub async fn verify_queued_attachment_observation(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        expected_execution: &str,
        draft: &ConversationOperationForwarding<'_>,
        stage_call_id: &str,
        reported: &[StagedAttachment],
    ) -> Result<VerifiedAttachmentPickup, StoreError> {
        self.verify_queued_attachment_observation_for_storage(
            authority,
            expected,
            expected_execution,
            draft,
            (stage_call_id, reported),
            false,
        )
        .await
    }

    pub async fn verify_queued_attachment_observation_for_storage(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        expected_execution: &str,
        draft: &ConversationOperationForwarding<'_>,
        observation: (&str, &[StagedAttachment]),
        hosted: bool,
    ) -> Result<VerifiedAttachmentPickup, StoreError> {
        let (stage_call_id, reported) = observation;
        if authority.agent_id != draft.agent_id
            || authority.conversation_id != draft.conversation_id
            || authority.input_id != draft.operation_id
            || !super::delivery::valid_stage_call_id(stage_call_id)
        {
            return Err(StoreError::InvalidInput);
        }
        let pickup = AttachmentPickup {
            operation: draft,
            claim_id: &authority.claim_id,
        };
        let (manifest, mut proof) = self
            .attachment_pickup_snapshot(
                PickupRoute::Queued {
                    expected,
                    execution: EntityId::from_dto(EntityKind::Execution, expected_execution)?,
                },
                &pickup,
                None,
                hosted,
            )
            .await?;
        if !matches_manifest(&manifest, reported) {
            return Err(StoreError::Conflict);
        }
        proof.stage_call_id = Some(stage_call_id.into());
        Ok(proof)
    }

    async fn attachment_pickup_snapshot(
        &self,
        pickup_route: PickupRoute<'_>,
        pickup: &AttachmentPickup<'_>,
        missing_in_manifest: Option<(&[PendingAttachment], &PendingAttachment)>,
        require_live_mount: bool,
    ) -> Result<(Vec<PendingAttachment>, VerifiedAttachmentPickup), StoreError> {
        let draft = pickup.operation;
        let (agent, conversation, operation) = super::delivery::ids(draft)?;
        let authority = ConversationInputAuthority {
            agent_id: draft.agent_id.to_owned(),
            conversation_id: draft.conversation_id.to_owned(),
            input_id: draft.operation_id.to_owned(),
            claim_id: pickup.claim_id.to_owned(),
        };
        operation!(self, |connection, dialect| {
            let prequalified = if let PickupRoute::Connector(source) = &pickup_route {
                Some(observed_pickup_computer!(
                    connection,
                    dialect,
                    *source,
                    conversation,
                    agent
                ))
            } else {
                None
            };
            // Match the queued grant's User -> Team -> Computer lock order,
            // so sign-out, owner withdrawal and forwarding serialize here.
            let Some((owner, _)) =
                super::waiting::queued_owned_agent!(connection, dialect, &authority)
            else {
                return Err(StoreError::InvalidTransition);
            };
            if prequalified.is_some_and(|id| id != owner.computer_id) {
                return Err(StoreError::NotFound);
            }
            let (route, session_id, control_id, connection_id) = match pickup_route {
                PickupRoute::Connector(source) => (
                    connector!(connection, dialect, source),
                    source.session_id.to_owned(),
                    source.control_id,
                    source.connection_id,
                ),
                PickupRoute::Queued {
                    expected,
                    execution,
                } => {
                    let (route, session_id) = super::delivery::dispatch_route!(
                        connection,
                        dialect,
                        expected,
                        owner.computer_id,
                        agent
                    );
                    if route._execution_id != execution {
                        return Err(StoreError::Conflict);
                    }
                    (
                        route,
                        session_id,
                        expected.component.control_id.as_str(),
                        expected.component.connection_id.as_str(),
                    )
                }
            };
            if !route.matches_agent(agent, owner.computer_id) {
                return Err(StoreError::NotFound);
            }
            if require_live_mount {
                crate::kubernetes_mounts::require_live_hosted_mount!(
                    connection,
                    dialect,
                    route.computer_id,
                    connection_id
                );
            }
            let row = conversation!(connection, dialect, conversation);
            super::delivery::current(&row, agent, draft.target)?;
            if row.source_state != "READY"
                || !super::authority::input_ready!(
                    connection,
                    dialect,
                    route.computer_id,
                    Some(agent)
                )
            {
                return Err(StoreError::InvalidTransition);
            }
            super::input_queue::require_consumer!(connection, dialect, operation, pickup.claim_id);
            let scope = diesel::sql_query(dialect.query(
                "SELECT CAST(count(*) AS BIGINT) AS n FROM conversation_inputs i WHERE i.id=? AND i.conversation_id=? AND (i.target_snapshot IS NULL OR i.target_snapshot=?) AND NOT EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=i.id)",
            ))
            .bind::<IdentitySql,_>(operation)
            .bind::<IdentitySql,_>(conversation)
            .bind::<Text,_>(draft.target.snapshot.as_str())
            .get_result::<PickupScopeCount>(connection).await?;
            if scope.n != 1 {
                return Err(StoreError::InvalidTransition);
            }
            let manifest = pending_manifest!(connection, dialect, conversation, operation);
            if let Some((observed, missing)) = missing_in_manifest {
                if manifest != observed || !manifest.contains(missing) {
                    return Err(StoreError::Conflict);
                }
                if !missing
                    .s3_version()
                    .is_some_and(|version| version.is_none_or(|version| !version.is_empty()))
                {
                    return Err(StoreError::InvalidInput);
                }
                let confirmed_at = crate::directory::database_now!(connection, dialect);
                // require_consumer locked this input before checking grants.
                // This closes the current attempt without deleting any bytes.
                let changed = diesel::sql_query(dialect.query(
                    "UPDATE conversation_inputs SET queue_state='ERROR',failure_cause='ATTACHMENT_UNAVAILABLE',
                         attachment_non_delivery_at=? WHERE id=? AND queue_state='PENDING' AND attachment_non_delivery_at IS NULL",
                ))
                .bind::<BigInt, _>(confirmed_at)
                .bind::<IdentitySql, _>(operation)
                .execute(connection)
                .await?;
                if changed != 1 {
                    return Err(StoreError::InvalidTransition);
                }
                // Keep the attachment/order and all other objects. The
                // missing member's metadata goes through ordinary exact
                // retirement so a later Retry cannot resurrect this set.
                let object =
                    EntityId::from_dto(EntityKind::ChatAttachmentObject, missing.object_key())?;
                let attachment =
                    EntityId::from_dto(EntityKind::ChatAttachment, &missing.attachment_id)?;
                let removed = diesel::sql_query(dialect.query(
                    "DELETE FROM chat_attachment_objects WHERE object_id=? AND attachment_id=? AND namespace='PENDING' AND completed_at IS NOT NULL",
                ))
                .bind::<IdentitySql, _>(object)
                .bind::<IdentitySql, _>(attachment)
                .execute(connection)
                .await?;
                if removed != 1 {
                    return Err(StoreError::Conflict);
                }
            }
            Ok((
                manifest,
                VerifiedAttachmentPickup {
                    agent_id: draft.agent_id.to_owned(),
                    conversation_id: draft.conversation_id.to_owned(),
                    operation_id: draft.operation_id.to_owned(),
                    claim_id: pickup.claim_id.to_owned(),
                    execution_id: route._execution_id.to_dto(EntityKind::Execution),
                    session_id,
                    control_id: control_id.to_owned(),
                    connection_id: connection_id.to_owned(),
                    target: draft.target.clone(),
                    stage_call_id: None,
                },
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickup_requires_the_entire_ordered_and_measured_set() {
        let expected: Vec<_> = ["one", "two"]
            .into_iter()
            .map(|id| PendingAttachment {
                attachment_id: id.to_owned(),
                display_name: id.to_owned(),
                size_bytes: 11,
                sha256: [7; 32],
                object_key: String::new(),
                s3_version: None,
            })
            .collect();
        let mut reported: Vec<_> = expected
            .iter()
            .map(|entry| StagedAttachment {
                attachment_id: entry.attachment_id.clone(),
                size_bytes: entry.size_bytes,
                sha256: entry.sha256,
            })
            .collect();
        assert!(!matches_manifest(&expected, &reported[..1]));
        assert!(matches_manifest(&expected, &reported));
        reported.swap(0, 1);
        assert!(!matches_manifest(&expected, &reported));
        reported.swap(0, 1);
        reported[1].sha256[0] = 1;
        assert!(!matches_manifest(&expected, &reported));
        reported[1].sha256[0] = 7;
        reported[0].size_bytes -= 1;
        assert!(!matches_manifest(&expected, &reported));
    }
}
