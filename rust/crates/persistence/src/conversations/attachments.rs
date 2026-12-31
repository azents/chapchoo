//! Database ownership of pending attachment writes. No store I/O occurs here.

use super::*;
use crate::directory::database_now;

pub use user_preview::{
    IssuedUserS3Preview, ReservedUserFilesystemPreview, ReservedUserS3Preview, SettledUserS3Preview,
};

pub struct ChatUploadScope<'a> {
    pub agent_id: &'a str,
    pub conversation_id: &'a str,
}

/// Names one storage write, not a pre-admitted Send.
pub struct ReservedPendingUpload {
    attachment: EntityId,
    object: EntityId,
    conversation: EntityId,
    user: EntityId,
}

impl ReservedPendingUpload {
    /// Only the Chapchoo byte adapter uses this key, under its pending namespace.
    pub fn object_key(&self) -> String {
        self.object.to_dto(EntityKind::ChatAttachmentObject)
    }
}

/// The byte adapter supplies observed length and checksum after verifying the
/// settled write. These are not values asserted by the browser.
pub struct VerifiedPendingBytes {
    pub size_bytes: u64,
    pub sha256: [u8; 32],
}

pub struct FinalizedPendingUpload {
    pub upload_id: String,
    pub completed_at: i64,
}

/// Where positive write evidence was recorded. Retirement is not an
/// authorization to issue more writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingS3WriteOwner {
    Live,
    Retired,
}

/// Durable evidence about issued S3 mutations, not an upload receipt.
#[derive(serde::Serialize, serde::Deserialize)]
pub enum PendingS3Write {
    /// No remote mutation has been authorized for this key.
    Reserved,
    PutMayRun,
    CreateMayRun,
    Parts {
        upload_id: String,
    },
    CompleteMayRun {
        upload_id: String,
    },
    Published {
        version_id: Option<String>,
    },
}

impl PendingS3Write {
    fn valid_after(&self, previous: Option<&Self>) -> bool {
        match (previous, self) {
            (Some(Self::Reserved), Self::PutMayRun | Self::CreateMayRun) => true,
            (Some(Self::CreateMayRun), Self::Parts { upload_id }) => {
                !upload_id.is_empty() && upload_id.len() <= 4096
            }
            (
                Some(Self::Parts {
                    upload_id: previous,
                }),
                Self::CompleteMayRun { upload_id },
            ) => previous == upload_id,
            (
                Some(Self::PutMayRun | Self::CompleteMayRun { .. }),
                Self::Published { version_id },
            ) => version_id
                .as_ref()
                .is_none_or(|value| !value.is_empty() && value.len() <= 4096),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatObjectNamespace {
    Pending,
    Preview,
}

impl ChatObjectNamespace {
    fn stored(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Preview => "PREVIEW",
        }
    }
}

/// Backend cleanup authority for an object whose database owner ended.
pub struct RetiredChatObject {
    object: EntityId,
    namespace: ChatObjectNamespace,
    s3_write: Option<PendingS3Write>,
    stored_write: Option<String>,
}

impl RetiredChatObject {
    pub fn object_key(&self) -> String {
        self.object.to_dto(EntityKind::ChatAttachmentObject)
    }

    pub fn namespace(&self) -> ChatObjectNamespace {
        self.namespace
    }

    pub fn s3_write(&self) -> Option<&PendingS3Write> {
        self.s3_write.as_ref()
    }
}

#[derive(diesel::QueryableByName)]
struct RetirementRow {
    #[diesel(sql_type = IdentitySql)]
    object_id: EntityId,
    #[diesel(sql_type = Text)]
    namespace: String,
    #[diesel(sql_type = Nullable<Text>)]
    write_context: Option<String>,
}

impl RetirementRow {
    fn object(self) -> Result<RetiredChatObject, StoreError> {
        let namespace = match self.namespace.as_str() {
            "PENDING" => ChatObjectNamespace::Pending,
            "PREVIEW" => ChatObjectNamespace::Preview,
            _ => return Err(StoreError::Integrity),
        };
        Ok(RetiredChatObject {
            object: self.object_id,
            namespace,
            s3_write: self
                .write_context
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(|_| StoreError::Integrity)?,
            stored_write: self.write_context,
        })
    }
}

macro_rules! redacted_debug {
    ($($kind:ty),+ $(,)?) => {
        $(impl fmt::Debug for $kind {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(concat!(stringify!($kind), "([REDACTED])"))
            }
        })+
    };
}

redacted_debug!(
    ChatUploadScope<'_>,
    ReservedPendingUpload,
    VerifiedPendingBytes,
    FinalizedPendingUpload,
    PendingS3Write,
    RetiredChatObject,
);

#[derive(diesel::QueryableByName)]
struct PendingObject {
    #[diesel(sql_type = Nullable<BigInt>)]
    s3_finalize_before: Option<i64>,
    #[diesel(sql_type = Nullable<BigInt>)]
    completed_at: Option<i64>,
    #[diesel(sql_type = Nullable<BigInt>)]
    size_bytes: Option<i64>,
    #[diesel(sql_type = Nullable<Binary>)]
    sha256: Option<Vec<u8>>,
    #[diesel(sql_type = Nullable<Text>)]
    write_context: Option<String>,
}

#[derive(diesel::QueryableByName)]
pub(super) struct BoundUpload {
    #[diesel(sql_type = IdentitySql)]
    pub(super) id: EntityId,
}

#[derive(diesel::QueryableByName)]
pub(super) struct EligibleUpload {
    #[diesel(sql_type = BigInt)]
    pub(super) completed_at: i64,
    #[diesel(sql_type = BigInt)]
    pub(super) size_bytes: i64,
    #[diesel(sql_type = Text)]
    pub(super) display_name: String,
    #[diesel(sql_type = diesel::sql_types::Bool)]
    pub(super) retained: bool,
}

pub(super) const UNBOUND_UPLOAD_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;
const RETIREMENT_BACKOFF_MS: i64 = 30 * 1000;

pub(super) fn parse_uploads(upload_ids: &[String]) -> Result<Vec<EntityId>, StoreError> {
    let mut seen = std::collections::BTreeSet::new();
    upload_ids
        .iter()
        .map(|id| {
            let id = EntityId::from_dto(EntityKind::ChatAttachment, id)?;
            if !seen.insert(id) {
                return Err(StoreError::InvalidInput);
            }
            Ok(id)
        })
        .collect()
}

macro_rules! input_uploads {
    ($connection:expr, $dialect:expr, $input:expr) => {{
        diesel::sql_query(
            $dialect.query("SELECT attachment_id AS id FROM chat_input_file_links WHERE operation_id=? ORDER BY ordinal"),
        )
        .bind::<IdentitySql, _>($input)
        .load::<super::attachments::BoundUpload>($connection)
        .await?
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>()
    }};
}
pub(super) use input_uploads;

macro_rules! validate_input_uploads {
    ($store:expr, $connection:expr, $dialect:expr, $actor:expr, $conversation:expr, $uploads:expr, $body:expr, $parent:expr) => {{
        let limits = crate::attachment_limits::lock_attachment_limits!($connection, $dialect);
        let uploads = $uploads;
        if u64::try_from(uploads.len()).map_or(true, |count| count > limits.count.get()) {
            return Err(chapchoo_domain::AttachmentLimitExceeded::Count.into());
        }
        let now = crate::directory::database_now!($connection, $dialect);
        let user = crate::models::admit_owner!($store, $connection, $dialect, $actor, now);
        let user_id = EntityId::from_dto(EntityKind::User, &user)?;
        let parent: Option<EntityId> = $parent;
        const ELIGIBLE: &str = "SELECT o.completed_at,o.size_bytes,a.display_name,
            EXISTS (SELECT 1 FROM chat_request_files r WHERE r.attachment_id=a.id AND r.operation_id=?) AS retained
            FROM chat_attachments a JOIN chat_attachment_objects o ON o.attachment_id=a.id AND o.namespace='PENDING'
            WHERE a.id=? AND a.conversation_id=? AND a.uploader_user_id=?
                AND a.input_id IS NULL AND a.message_id IS NULL AND o.completed_at IS NOT NULL
                AND (NOT EXISTS (SELECT 1 FROM chat_spent_uploads r WHERE r.attachment_id=a.id)
                  OR EXISTS (SELECT 1 FROM chat_request_files r WHERE r.attachment_id=a.id AND r.operation_id=?))";
        let sql = match $dialect {
            Dialect::Postgres => format!("{ELIGIBLE} FOR UPDATE OF a"),
            Dialect::Sqlite => ELIGIBLE.to_owned(),
        };
        let mut sizes = Vec::with_capacity(uploads.len());
        let mut names = Vec::with_capacity(uploads.len());
        let mut oldest = i64::MAX;
        for upload in uploads {
            let eligible = diesel::sql_query($dialect.query(&sql))
                .bind::<Nullable<IdentitySql>, _>(parent)
                .bind::<IdentitySql, _>(*upload)
                .bind::<IdentitySql, _>($conversation)
                .bind::<IdentitySql, _>(user_id)
                .bind::<Nullable<IdentitySql>, _>(parent)
                .get_result::<super::attachments::EligibleUpload>($connection)
                .await
                .optional()?
                .ok_or(StoreError::AttachmentReselectionRequired)?;
            if !eligible.retained {
                oldest = oldest.min(eligible.completed_at);
            }
            sizes.push(u64::try_from(eligible.size_bytes).map_err(|_| StoreError::Integrity)?);
            names.push(eligible.display_name);
        }
        let now = crate::directory::database_now!($connection, $dialect);
        let _ = crate::models::admit_owner!($store, $connection, $dialect, $actor, now);
        if !super::attachments::unbound_upload_is_live(oldest, now) {
            return Err(StoreError::AttachmentReselectionRequired);
        }
        limits.check_new_message(&sizes)?;
        chapchoo_domain::check_attachment_input_budget($body, names.iter().map(String::as_str))
            .map_err(|_| StoreError::InvalidInput)?;
        now
    }};
}
pub(super) use validate_input_uploads;

pub(super) fn unbound_upload_is_live(completed_at: i64, now: i64) -> bool {
    now < completed_at.saturating_add(UNBOUND_UPLOAD_LIFETIME_MS)
}

macro_rules! upload_owner {
    ($store:expr, $connection:expr, $dialect:expr, $actor:expr, $agent:expr, $conversation:expr) => {{
        let now = database_now!($connection, $dialect);
        let owner = super::authority::product_owned_agent!(
            $store,
            $connection,
            $dialect,
            $actor,
            $agent,
            now
        );
        let row = conversation!($connection, $dialect, $conversation);
        if row.agent_id != $agent {
            return Err(StoreError::NotFound);
        }
        if owner.desired_state == "DELETING" {
            return Err(StoreError::InvalidTransition);
        }
        let now = database_now!($connection, $dialect);
        let user = crate::models::admit_owner!($store, $connection, $dialect, $actor, now);
        (
            EntityId::from_dto(EntityKind::User, &user)?,
            now,
            owner.computer_id,
        )
    }};
}

mod user_preview;

impl Store {
    pub async fn advance_pending_s3_write(
        &self,
        reservation: &ReservedPendingUpload,
        previous: Option<&PendingS3Write>,
        next: &PendingS3Write,
    ) -> Result<(), StoreError> {
        // Creation settlement must observe whether the upload is still live.
        if matches!(next, PendingS3Write::Parts { .. }) {
            return Err(StoreError::InvalidTransition);
        }
        self.transition_pending_s3_write(reservation, previous, next)
            .await?;
        Ok(())
    }

    /// Preserve the upload ID from the one issued Create request even if
    /// its key moved to retirement before the positive response arrived.
    pub async fn record_pending_s3_creation(
        &self,
        reservation: &ReservedPendingUpload,
        upload_id: String,
    ) -> Result<PendingS3WriteOwner, StoreError> {
        self.transition_pending_s3_write(
            reservation,
            Some(&PendingS3Write::CreateMayRun),
            &PendingS3Write::Parts { upload_id },
        )
        .await
    }

    async fn transition_pending_s3_write(
        &self,
        reservation: &ReservedPendingUpload,
        previous: Option<&PendingS3Write>,
        next: &PendingS3Write,
    ) -> Result<PendingS3WriteOwner, StoreError> {
        if !next.valid_after(previous) {
            return Err(StoreError::InvalidTransition);
        }
        let before = previous
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| StoreError::Integrity)?;
        let after = serde_json::to_string(next).map_err(|_| StoreError::Integrity)?;
        operation!(self, |connection, dialect| {
            const LIVE: &str = "SELECT id FROM chat_attachments WHERE id=? AND conversation_id=? AND uploader_user_id=? AND input_id IS NULL AND message_id IS NULL";
            let sql = match dialect {
                Dialect::Postgres => format!("{LIVE} FOR UPDATE"),
                Dialect::Sqlite => LIVE.to_owned(),
            };
            let owner = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(reservation.attachment)
                .bind::<IdentitySql, _>(reservation.conversation)
                .bind::<IdentitySql, _>(reservation.user)
                .get_result::<BoundUpload>(connection)
                .await
                .optional()?;
            let live = owner.is_some();
            let changed = if live {
                let first_grant = matches!(previous, Some(PendingS3Write::Reserved));
                let now = database_now!(connection, dialect);
                diesel::sql_query(dialect.query(
                    "UPDATE chat_attachment_objects SET write_context=?,s3_issue_before=NULL WHERE object_id=? AND attachment_id=? AND namespace='PENDING' AND completed_at IS NULL AND COALESCE(write_context,'')=? AND (?=FALSE OR s3_issue_before>?)",
                ))
                .bind::<Text,_>(&after)
                .bind::<IdentitySql,_>(reservation.object)
                .bind::<IdentitySql,_>(reservation.attachment)
                .bind::<Text,_>(before.as_deref().unwrap_or_default())
                .bind::<diesel::sql_types::Bool,_>(first_grant)
                .bind::<BigInt,_>(now)
                .execute(connection).await?
            } else if matches!(
                next,
                PendingS3Write::Published { .. } | PendingS3Write::Parts { .. }
            ) {
                // A positive acknowledgement remains evidence after removal,
                // but it never recreates attachment ownership.
                diesel::sql_query(dialect.query(
                    "UPDATE chat_attachment_retirements SET write_context=? WHERE object_id=? AND namespace='PENDING' AND COALESCE(write_context,'')=?",
                ))
                .bind::<Text,_>(&after)
                .bind::<IdentitySql,_>(reservation.object)
                .bind::<Text,_>(before.as_deref().unwrap_or_default())
                .execute(connection).await?
            } else {
                return Err(StoreError::NotFound);
            };
            if changed != 1 {
                return Err(StoreError::Conflict);
            }
            Ok(if live {
                PendingS3WriteOwner::Live
            } else {
                PendingS3WriteOwner::Retired
            })
        })
    }

    pub async fn chat_object_retirements(
        &self,
        limit: i64,
    ) -> Result<Vec<RetiredChatObject>, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            diesel::sql_query(dialect.query(
                "SELECT object_id,namespace,write_context FROM chat_attachment_retirements ORDER BY object_id LIMIT ?",
            ))
            .bind::<BigInt, _>(limit)
            .load::<RetirementRow>(connection)
            .await?
            .into_iter()
            .map(RetirementRow::object)
            .collect()
        })
    }

    /// Schedule the next bounded visit before handing exact keys to a worker.
    /// The delay is not a write fence or evidence of any external effect.
    pub async fn take_chat_retirement_batch(
        &self,
        limit: i64,
    ) -> Result<Vec<RetiredChatObject>, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let now = database_now!(connection, dialect);
            const CANDIDATES: &str = "SELECT object_id FROM chat_attachment_retirements
                WHERE retire_not_before<=? ORDER BY retire_not_before,object_id LIMIT ?";
            let lock = match dialect {
                Dialect::Postgres => " FOR UPDATE SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            let sql = format!(
                "UPDATE chat_attachment_retirements SET retire_not_before=?
                 WHERE object_id IN ({CANDIDATES}{lock})
                 RETURNING object_id,namespace,write_context",
            );
            diesel::sql_query(dialect.query(&sql))
                .bind::<BigInt, _>(now.saturating_add(RETIREMENT_BACKOFF_MS))
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(limit)
                .load::<RetirementRow>(connection)
                .await?
                .into_iter()
                .map(RetirementRow::object)
                .collect()
        })
    }

    /// Acknowledge only the exact observed write state after removal is
    /// confirmed (or before any remote write was granted). An already
    /// acknowledged record is a no-op; an unresolved write is never eligible.
    pub async fn acknowledge_chat_object_retirement(
        &self,
        object: &RetiredChatObject,
    ) -> Result<(), StoreError> {
        if !matches!(
            object.s3_write(),
            None | Some(PendingS3Write::Reserved | PendingS3Write::Published { .. })
        ) {
            return Err(StoreError::InvalidTransition);
        }
        operation!(self, |connection, dialect| {
            diesel::sql_query(dialect.query(
                "DELETE FROM chat_attachment_retirements WHERE object_id=? AND namespace=?
                 AND COALESCE(write_context,'')=?",
            ))
            .bind::<IdentitySql, _>(object.object)
            .bind::<Text, _>(object.namespace.stored())
            .bind::<Text, _>(object.stored_write.as_deref().unwrap_or_default())
            .execute(connection)
            .await?;
            Ok(())
        })
    }

    /// Persist exact write ownership before the byte adapter starts any write.
    pub async fn reserve_pending_chat_upload<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
    ) -> Result<ReservedPendingUpload, StoreError> {
        self.reserve_upload(actor, scope, display_name, None, None)
            .await
    }

    /// Reserve the exact key and the time-bounded right to request its first
    /// remote write together. No bytes can be sent under `Reserved` itself.
    pub async fn reserve_pending_s3_upload(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
        intake: std::time::Duration,
    ) -> Result<ReservedPendingUpload, StoreError> {
        self.reserve_s3_upload(actor, scope, display_name, intake, None)
            .await
    }

    pub async fn reserve_checked_pending_s3_upload(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
        intake: std::time::Duration,
        admission: &crate::BlobAdmission<'_>,
    ) -> Result<ReservedPendingUpload, StoreError> {
        self.reserve_s3_upload(actor, scope, display_name, intake, Some(admission))
            .await
    }

    async fn reserve_s3_upload(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
        intake: std::time::Duration,
        admission: Option<&crate::BlobAdmission<'_>>,
    ) -> Result<ReservedPendingUpload, StoreError> {
        let millis = i64::try_from(intake.as_millis()).map_err(|_| StoreError::InvalidInput)?;
        if millis == 0 {
            return Err(StoreError::InvalidInput);
        }
        self.reserve_upload(actor, scope, display_name, Some(millis), admission)
            .await
    }

    async fn reserve_upload<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
        s3_intake_millis: Option<i64>,
        admission: Option<&crate::BlobAdmission<'_>>,
    ) -> Result<ReservedPendingUpload, StoreError> {
        if display_name.trim().is_empty()
            || display_name.len() > 1024
            || display_name.chars().any(char::is_control)
        {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let (user, now, _) =
                upload_owner!(self, connection, dialect, actor, agent, conversation);
            if let Some(admission) = admission {
                crate::blob_settings::require_blob_admission!(
                    connection,
                    dialect,
                    &self.cipher,
                    admission.overrides,
                    Some(admission.selection)
                );
            }
            let issue_before = s3_intake_millis
                .map(|millis| now.checked_add(millis).ok_or(StoreError::InvalidInput))
                .transpose()?;
            let context = issue_before
                .map(|_| serde_json::to_string(&PendingS3Write::Reserved))
                .transpose()
                .map_err(|_| StoreError::Integrity)?;
            let attachment = EntityId::generate(now)?;
            let object = EntityId::generate(now)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO chat_attachments(id,conversation_id,uploader_user_id,display_name) VALUES(?,?,?,?)",
            ))
            .bind::<IdentitySql, _>(attachment)
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(user)
            .bind::<Text, _>(display_name)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "INSERT INTO chat_attachment_objects(object_id,attachment_id,namespace,write_started_at,write_context,s3_issue_before,s3_finalize_before) VALUES(?,?,'PENDING',?,?,?,?)",
            ))
            .bind::<IdentitySql, _>(object)
            .bind::<IdentitySql, _>(attachment)
            .bind::<BigInt, _>(now)
            .bind::<Nullable<Text>, _>(context.as_deref())
            .bind::<Nullable<BigInt>, _>(issue_before)
            .bind::<Nullable<BigInt>, _>(issue_before)
            .execute(connection)
            .await?;
            Ok(ReservedPendingUpload {
                attachment,
                object,
                conversation,
                user,
            })
        })
    }

    /// Recheck pending write authority after acquiring the storage fence.
    pub async fn check_pending_chat_write<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let (user, _, _) = upload_owner!(self, connection, dialect, actor, agent, conversation);
            if reservation.conversation != conversation || reservation.user != user {
                return Err(StoreError::NotFound);
            }
            diesel::sql_query(dialect.query(
                "SELECT o.completed_at,o.size_bytes,o.sha256,o.write_context,o.s3_finalize_before FROM chat_attachment_objects o JOIN chat_attachments a ON a.id=o.attachment_id WHERE o.object_id=? AND o.namespace='PENDING' AND a.id=? AND a.conversation_id=? AND a.uploader_user_id=? AND a.input_id IS NULL AND a.message_id IS NULL AND o.completed_at IS NULL AND o.write_context IS NULL",
            ))
            .bind::<IdentitySql, _>(reservation.object)
            .bind::<IdentitySql, _>(reservation.attachment)
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(user)
            .get_result::<PendingObject>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            Ok(())
        })
    }

    /// Records the settled representation, not Send or a wake.
    pub async fn finalize_pending_chat_upload<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
        verified: &VerifiedPendingBytes,
    ) -> Result<FinalizedPendingUpload, StoreError> {
        self.finalize_upload(actor, scope, reservation, verified, None)
            .await
    }

    pub async fn finalize_s3_upload_with_preview(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
        verified: &VerifiedPendingBytes,
        preview: SettledUserS3Preview,
        derivative: &VerifiedPendingBytes,
    ) -> Result<FinalizedPendingUpload, StoreError> {
        self.finalize_upload(
            actor,
            scope,
            reservation,
            verified,
            Some((user_preview::SettledUserPreview::S3(preview), derivative)),
        )
        .await
    }

    pub async fn finalize_local_upload_with_preview(
        &self,
        owner: &crate::LocalOwner,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
        verified: &VerifiedPendingBytes,
        preview: ReservedUserFilesystemPreview,
        derivative: &VerifiedPendingBytes,
    ) -> Result<FinalizedPendingUpload, StoreError> {
        self.finalize_upload(
            owner,
            scope,
            reservation,
            verified,
            Some((
                user_preview::SettledUserPreview::Filesystem(preview),
                derivative,
            )),
        )
        .await
    }

    async fn finalize_upload<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
        verified: &VerifiedPendingBytes,
        preview: Option<(user_preview::SettledUserPreview, &VerifiedPendingBytes)>,
    ) -> Result<FinalizedPendingUpload, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let size_bytes =
            i64::try_from(verified.size_bytes).map_err(|_| StoreError::InvalidInput)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let (user, _, _) = upload_owner!(self, connection, dialect, actor, agent, conversation);
            if reservation.conversation != conversation || reservation.user != user {
                return Err(StoreError::NotFound);
            }
            const SCOPE: &str = "SELECT o.completed_at,o.size_bytes,o.sha256,o.write_context,o.s3_finalize_before FROM chat_attachment_objects o JOIN chat_attachments a ON a.id=o.attachment_id WHERE o.object_id=? AND o.namespace='PENDING' AND a.id=? AND a.conversation_id=? AND a.uploader_user_id=? AND a.input_id IS NULL AND a.message_id IS NULL";
            let sql = match dialect {
                Dialect::Postgres => format!("{SCOPE} FOR UPDATE OF a"),
                Dialect::Sqlite => SCOPE.to_owned(),
            };
            let object = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(reservation.object)
                .bind::<IdentitySql, _>(reservation.attachment)
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(user)
                .get_result::<PendingObject>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let now = database_now!(connection, dialect);
            let _ = crate::models::admit_owner!(self, connection, dialect, actor, now);
            if let Some(context) = object.write_context.as_deref()
                && !matches!(
                    serde_json::from_str(context).map_err(|_| StoreError::Integrity)?,
                    PendingS3Write::Published { .. }
                )
            {
                return Err(StoreError::InvalidTransition);
            }
            let completed_at = if let Some(completed_at) = object.completed_at {
                if object.size_bytes != Some(size_bytes)
                    || object.sha256.as_deref() != Some(verified.sha256.as_slice())
                {
                    return Err(StoreError::Conflict);
                }
                if preview.is_some() {
                    return Err(StoreError::InvalidTransition);
                }
                completed_at
            } else {
                if object.s3_finalize_before.is_some_and(|end| end <= now) {
                    return Err(StoreError::InvalidTransition);
                }
                user_preview::bind_preview!(connection, dialect, reservation, preview, now);
                diesel::sql_query(dialect.query(
                    "UPDATE chat_attachment_objects SET completed_at=?,size_bytes=?,sha256=? WHERE object_id=?",
                ))
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(size_bytes)
                .bind::<Binary, _>(verified.sha256.as_slice())
                .bind::<IdentitySql, _>(reservation.object)
                .execute(connection)
                .await?;
                now
            };
            Ok(FinalizedPendingUpload {
                upload_id: reservation.attachment.to_dto(EntityKind::ChatAttachment),
                completed_at,
            })
        })
    }

    /// Record exact retirement of a failed filesystem reservation. Only its
    /// adapter may supply the reservation; physical deletion still needs the
    /// filesystem fence. A committed finalization is never dropped here.
    pub async fn abandon_unfinished_filesystem_upload(
        &self,
        reservation: &ReservedPendingUpload,
    ) -> Result<(), StoreError> {
        self.abandon_unfinished_upload(reservation, None).await
    }

    /// Retire only if no Hosted mutation was authorized.
    pub async fn abandon_unissued_s3_upload(
        &self,
        reservation: &ReservedPendingUpload,
    ) -> Result<(), StoreError> {
        let reserved =
            serde_json::to_string(&PendingS3Write::Reserved).map_err(|_| StoreError::Integrity)?;
        self.abandon_unfinished_upload(reservation, Some(&reserved))
            .await
    }

    /// A known failed finalization can retire the exact settled original
    /// and its owned derivative. Neither a completed upload nor an issued
    /// but unsettled derivative becomes eligible for physical deletion here.
    pub async fn abandon_settled_s3_upload(
        &self,
        reservation: &ReservedPendingUpload,
        version_id: Option<String>,
    ) -> Result<(), StoreError> {
        let context = serde_json::to_string(&PendingS3Write::Published { version_id })
            .map_err(|_| StoreError::Integrity)?;
        self.abandon_unfinished_upload(reservation, Some(&context))
            .await
    }

    async fn abandon_unfinished_upload(
        &self,
        reservation: &ReservedPendingUpload,
        write_context: Option<&str>,
    ) -> Result<(), StoreError> {
        operation!(self, |connection, dialect| {
            const OWNER: &str = "SELECT id FROM chat_attachments WHERE id=? AND conversation_id=? AND uploader_user_id=? AND input_id IS NULL AND message_id IS NULL";
            let sql = match dialect {
                Dialect::Postgres => format!("{OWNER} FOR UPDATE"),
                Dialect::Sqlite => OWNER.to_owned(),
            };
            #[derive(diesel::QueryableByName)]
            struct OwnerId {
                #[diesel(sql_type=IdentitySql)]
                id: EntityId,
            }
            let owner = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(reservation.attachment)
                .bind::<IdentitySql, _>(reservation.conversation)
                .bind::<IdentitySql, _>(reservation.user)
                .get_result::<OwnerId>(connection)
                .await
                .optional()?;
            if let Some(owner) = owner {
                diesel::sql_query(dialect.query(
                    "DELETE FROM chat_attachments WHERE id=? AND EXISTS(SELECT 1 FROM chat_attachment_objects WHERE attachment_id=chat_attachments.id AND object_id=? AND namespace='PENDING' AND completed_at IS NULL AND COALESCE(write_context,'')=?)",
                ))
                .bind::<IdentitySql, _>(owner.id)
                .bind::<IdentitySql, _>(reservation.object)
                .bind::<Text, _>(write_context.unwrap_or_default())
                .execute(connection)
                .await?;
            }
            Ok(())
        })
    }

    /// End only unbound Hosted reservations whose first-grant window elapsed.
    /// Once any remote grant exists, this operation cannot touch that key.
    pub async fn expire_unissued_s3_uploads(&self, limit: i64) -> Result<usize, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        let reserved =
            serde_json::to_string(&PendingS3Write::Reserved).map_err(|_| StoreError::Integrity)?;
        operation!(self, |connection, dialect| {
            let now = database_now!(connection, dialect);
            const SELECT: &str = "SELECT a.id FROM chat_attachment_objects o JOIN chat_attachments a ON a.id=o.attachment_id
                WHERE o.s3_issue_before<=? AND o.write_context=? AND o.namespace='PENDING' AND o.completed_at IS NULL
                AND a.input_id IS NULL AND a.message_id IS NULL ORDER BY o.s3_issue_before,a.id LIMIT ?";
            let lock = match dialect {
                Dialect::Postgres => " FOR UPDATE OF a SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            let rows = diesel::sql_query(dialect.query(&format!("{SELECT}{lock}")))
                .bind::<BigInt, _>(now)
                .bind::<Text, _>(&reserved)
                .bind::<BigInt, _>(limit)
                .load::<BoundUpload>(connection)
                .await?;
            let mut expired = 0_usize;
            for row in rows {
                // Use a fresh statement under the owner lock to see a newly
                // committed first grant before attempting deletion.
                expired += diesel::sql_query(dialect.query(
                    "DELETE FROM chat_attachments WHERE id=? AND input_id IS NULL AND message_id IS NULL
                    AND EXISTS(SELECT 1 FROM chat_attachment_objects
                        WHERE attachment_id=chat_attachments.id AND namespace='PENDING'
                        AND completed_at IS NULL AND write_context=? AND s3_issue_before<=?)",
                ))
                .bind::<IdentitySql, _>(row.id)
                .bind::<Text, _>(&reserved)
                .bind::<BigInt, _>(now)
                .execute(connection)
                .await?;
            }
            Ok(expired)
        })
    }

    /// Recover expired Hosted finalization owners without a live waiter.
    /// Time ends finalization authority; it does not settle a remote write.
    pub async fn expire_settled_unfinished_s3_uploads(
        &self,
        limit: i64,
    ) -> Result<usize, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        #[derive(diesel::QueryableByName)]
        struct Candidate {
            #[diesel(sql_type = IdentitySql)]
            id: EntityId,
            #[diesel(sql_type = IdentitySql)]
            object_id: EntityId,
            #[diesel(sql_type = Text)]
            write_context: String,
        }
        operation!(self, |connection, dialect| {
            let now = database_now!(connection, dialect);
            let lock = match dialect {
                Dialect::Postgres => " FOR UPDATE OF a SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            let candidates = diesel::sql_query(dialect.query(&format!(
                "SELECT a.id,o.object_id,o.write_context FROM chat_attachment_objects o
                 JOIN chat_attachments a ON a.id=o.attachment_id
                 WHERE o.namespace='PENDING' AND o.completed_at IS NULL AND o.s3_finalize_before<=?
                 AND (o.write_context LIKE ? OR o.write_context=?) AND a.uploader_user_id IS NOT NULL
                 AND a.input_id IS NULL AND a.message_id IS NULL
                 ORDER BY o.s3_finalize_before,a.id LIMIT ?{lock}"
            )))
            .bind::<BigInt, _>(now)
            .bind::<Text, _>(r#"{"Published":{"version_id":"_%"}}"#)
            .bind::<Text, _>(r#"{"Published":{"version_id":null}}"#)
            .bind::<BigInt, _>(limit)
            .load::<Candidate>(connection)
            .await?;
            let mut removed = 0;
            for row in candidates {
                if !matches!(serde_json::from_str(&row.write_context),
                    Ok(PendingS3Write::Published { version_id }) if version_id.as_deref().is_none_or(|version| !version.is_empty())
                ) {
                    return Err(StoreError::Integrity);
                }
                // Recheck under the owner lock used by finalization too.
                // The trigger records each exact object being retired.
                removed += diesel::sql_query(dialect.query(
                    "DELETE FROM chat_attachments WHERE id=? AND uploader_user_id IS NOT NULL
                     AND input_id IS NULL AND message_id IS NULL AND EXISTS (
                         SELECT 1 FROM chat_attachment_objects WHERE object_id=? AND attachment_id=chat_attachments.id
                         AND namespace='PENDING' AND completed_at IS NULL AND s3_finalize_before<=? AND write_context=?
                     )",
                ))
                .bind::<IdentitySql, _>(row.id)
                .bind::<IdentitySql, _>(row.object_id)
                .bind::<BigInt, _>(now)
                .bind::<Text, _>(row.write_context)
                .execute(connection).await?;
            }
            Ok(removed)
        })
    }

    /// Retire abandoned filesystem reservations left by a cancelled writer or
    /// process exit. The cutoff exceeds an active upload's bounded lifetime.
    pub async fn expire_unfinished_filesystem_uploads(
        &self,
        limit: i64,
    ) -> Result<usize, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let cutoff =
                database_now!(connection, dialect).saturating_sub(UNBOUND_UPLOAD_LIFETIME_MS);
            const SELECT: &str = "SELECT a.id FROM chat_attachments a JOIN chat_attachment_objects o ON o.attachment_id=a.id
                WHERE o.namespace='PENDING' AND o.completed_at IS NULL AND o.write_context IS NULL AND o.write_started_at<=?
                AND a.uploader_user_id IS NOT NULL AND a.input_id IS NULL AND a.message_id IS NULL
                ORDER BY o.write_started_at,a.id LIMIT ?";
            let lock = match dialect {
                Dialect::Postgres => " FOR UPDATE OF a SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            let sql = format!(
                "DELETE FROM chat_attachments WHERE id IN ({SELECT}{lock}) AND input_id IS NULL AND message_id IS NULL
                 AND EXISTS (SELECT 1 FROM chat_attachment_objects WHERE attachment_id=chat_attachments.id
                             AND namespace='PENDING' AND completed_at IS NULL AND write_context IS NULL)"
            );
            Ok(diesel::sql_query(dialect.query(&sql))
                .bind::<BigInt, _>(cutoff)
                .bind::<BigInt, _>(limit)
                .execute(connection)
                .await?)
        })
    }

    /// End ownership of completed, unbound uploads in bounded batches. The
    /// deletion trigger queues exact retirement; this never touches storage.
    pub async fn expire_completed_chat_uploads(&self, limit: i64) -> Result<usize, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let cutoff =
                database_now!(connection, dialect).saturating_sub(UNBOUND_UPLOAD_LIFETIME_MS);
            const SELECT: &str = "SELECT a.id FROM chat_attachment_objects o JOIN chat_attachments a ON a.id=o.attachment_id
                WHERE o.namespace='PENDING' AND o.completed_at<=? AND a.input_id IS NULL AND a.message_id IS NULL
                  AND NOT EXISTS (SELECT 1 FROM chat_independent_file_references r WHERE r.attachment_id=a.id)
                ORDER BY o.completed_at,a.id LIMIT ?";
            let lock = match dialect {
                Dialect::Postgres => " FOR UPDATE OF a SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            let sql = format!(
                "DELETE FROM chat_attachments WHERE id IN ({SELECT}{lock}) AND input_id IS NULL AND message_id IS NULL
                  AND NOT EXISTS (SELECT 1 FROM chat_independent_file_references r WHERE r.attachment_id=chat_attachments.id)"
            );
            Ok(diesel::sql_query(dialect.query(&sql))
                .bind::<BigInt, _>(cutoff)
                .bind::<BigInt, _>(limit)
                .execute(connection)
                .await?)
        })
    }

    /// Completed publication retains its exact proof and message originals.
    /// The temporary upload bytes can be reclaimed once every remaining
    /// reference is to a verified result or an already-completed publication.
    pub async fn retire_delivered_chat_uploads(&self, limit: i64) -> Result<usize, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            const ELIGIBLE: &str = "p.namespace='PENDING' AND p.completed_at IS NOT NULL
                AND EXISTS (SELECT 1 FROM chat_result_files r WHERE r.attachment_id=p.attachment_id)
                AND NOT EXISTS (SELECT 1 FROM chat_request_files r WHERE r.attachment_id=p.attachment_id)
                AND NOT EXISTS (SELECT 1 FROM chat_publication_files f
                    JOIN conversation_input_text_grants g
                      ON g.conversation_id=f.conversation_id AND g.operation_id=f.operation_id
                    WHERE f.attachment_id=p.attachment_id AND g.first_message_id IS NULL)";
            let lock = match dialect {
                Dialect::Postgres => " FOR UPDATE OF a SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            let query = format!(
                "DELETE FROM chat_attachment_objects p WHERE p.object_id IN (
                    SELECT p.object_id FROM chat_attachment_objects p
                    JOIN chat_attachments a ON a.id=p.attachment_id
                    WHERE {ELIGIBLE} ORDER BY p.object_id LIMIT ?{lock}
                 ) AND {ELIGIBLE}"
            );
            let query = match dialect {
                Dialect::Postgres => query,
                Dialect::Sqlite => query.replace(
                    "DELETE FROM chat_attachment_objects p",
                    "DELETE FROM chat_attachment_objects AS p",
                ),
            };
            Ok(diesel::sql_query(dialect.query(&query))
                .bind::<BigInt, _>(limit)
                .execute(connection)
                .await?)
        })
    }
}
