//! Private derivative ownership for unfinished user uploads.
use super::*;

pub(super) struct PreviewKey {
    pub(super) attachment: EntityId,
    pub(super) pending: EntityId,
    pub(super) object: EntityId,
}

pub struct ReservedUserS3Preview(PreviewKey);
pub struct IssuedUserS3Preview(PreviewKey);
pub struct SettledUserS3Preview {
    pub(super) key: PreviewKey,
    pub(super) published: String,
}

pub struct ReservedUserFilesystemPreview(PreviewKey);

impl ReservedUserFilesystemPreview {
    pub fn object_key(&self) -> String {
        self.0.object.to_dto(EntityKind::ChatAttachmentObject)
    }
}

pub(super) enum SettledUserPreview {
    S3(SettledUserS3Preview),
    Filesystem(ReservedUserFilesystemPreview),
}

impl SettledUserPreview {
    pub(super) fn binding(&self) -> (&PreviewKey, Option<&str>) {
        match self {
            Self::S3(value) => (&value.key, Some(&value.published)),
            Self::Filesystem(value) => (&value.0, None),
        }
    }
}

macro_rules! redacted {
    ($($ty:ident),+) => {$(impl fmt::Debug for $ty {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(concat!(stringify!($ty), "([REDACTED])"))
        }
    })+};
}
redacted!(
    ReservedUserFilesystemPreview,
    ReservedUserS3Preview,
    IssuedUserS3Preview,
    SettledUserS3Preview
);

impl IssuedUserS3Preview {
    pub fn object_key(&self) -> String {
        self.0.object.to_dto(EntityKind::ChatAttachmentObject)
    }
}

// Lock the existing upload owner before any derivative membership change.
// The final upload, abandonment and write settlement serialize on this row.
macro_rules! current_upload {
    ($store:expr, $connection:expr, $dialect:expr, $actor:expr, $scope:expr, $reservation:expr) => {{
        let agent = EntityId::from_dto(EntityKind::Agent, $scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, $scope.conversation_id)?;
        let (user, _, _) = upload_owner!(
            $store,
            $connection,
            $dialect,
            crate::OwnerAdmission::from($actor),
            agent,
            conversation
        );
        if $reservation.conversation != conversation || $reservation.user != user {
            return Err(StoreError::NotFound);
        }
        const OWNER: &str =
            "SELECT o.completed_at,o.size_bytes,o.sha256,o.write_context,o.s3_finalize_before
            FROM chat_attachment_objects o JOIN chat_attachments a ON a.id=o.attachment_id
            WHERE o.object_id=? AND o.namespace='PENDING' AND a.id=? AND a.conversation_id=?
              AND a.uploader_user_id=? AND a.input_id IS NULL AND a.message_id IS NULL
              AND o.completed_at IS NULL";
        let sql = match $dialect {
            Dialect::Postgres => format!("{OWNER} FOR UPDATE OF a"),
            Dialect::Sqlite => OWNER.to_owned(),
        };
        let owner = diesel::sql_query($dialect.query(&sql))
            .bind::<IdentitySql, _>($reservation.object)
            .bind::<IdentitySql, _>($reservation.attachment)
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(user)
            .get_result::<PendingObject>($connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
        if !matches!(
            serde_json::from_str(
                owner
                    .write_context
                    .as_deref()
                    .ok_or(StoreError::InvalidTransition)?
            )
            .map_err(|_| StoreError::Integrity)?,
            PendingS3Write::Published { .. }
        ) {
            return Err(StoreError::InvalidTransition);
        }
        let now = database_now!($connection, $dialect);
        let _ = crate::models::authenticate!($connection, $dialect, $actor, now);
        now
    }};
}

impl Store {
    pub async fn reserve_user_filesystem_preview(
        &self,
        owner: &crate::LocalOwner,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
    ) -> Result<ReservedUserFilesystemPreview, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        operation!(self, |connection, dialect| {
            let (user, now, _) = upload_owner!(
                self,
                connection,
                dialect,
                crate::OwnerAdmission::from(owner),
                agent,
                conversation
            );
            if reservation.conversation != conversation || reservation.user != user {
                return Err(StoreError::NotFound);
            }
            let object = EntityId::generate(now)?;
            let inserted = diesel::sql_query(dialect.query(
                "INSERT INTO chat_attachment_objects (object_id,attachment_id,namespace,write_started_at)
                 SELECT ?,a.id,'PREVIEW',? FROM chat_attachments a
                 JOIN chat_attachment_objects o ON o.attachment_id=a.id
                 WHERE a.id=? AND a.conversation_id=? AND a.uploader_user_id=?
                   AND a.input_id IS NULL AND a.message_id IS NULL AND o.object_id=?
                   AND o.namespace='PENDING' AND o.write_context IS NULL AND o.completed_at IS NULL
                 ON CONFLICT(attachment_id,namespace) DO NOTHING",
            ))
            .bind::<IdentitySql, _>(object).bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>(reservation.attachment).bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(user).bind::<IdentitySql, _>(reservation.object)
            .execute(connection).await?;
            if inserted != 1 {
                return Err(StoreError::Conflict);
            }
            Ok(ReservedUserFilesystemPreview(PreviewKey {
                object,
                attachment: reservation.attachment,
                pending: reservation.object,
            }))
        })
    }

    /// Confirm this unfinished derivative under its physical writer lock.
    pub async fn check_user_filesystem_preview_write(
        &self,
        owner: &crate::LocalOwner,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
        preview: &ReservedUserFilesystemPreview,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        if reservation.conversation != conversation
            || preview.0.attachment != reservation.attachment
            || preview.0.pending != reservation.object
        {
            return Err(StoreError::NotFound);
        }
        operation!(self, |connection, dialect| {
            let (user, _, _) = upload_owner!(
                self,
                connection,
                dialect,
                crate::OwnerAdmission::from(owner),
                agent,
                conversation
            );
            if reservation.user != user {
                return Err(StoreError::NotFound);
            }
            diesel::sql_query(dialect.query(
                "SELECT a.id FROM chat_attachments a
                 JOIN chat_attachment_objects p ON p.attachment_id=a.id
                 JOIN chat_attachment_objects o ON o.attachment_id=a.id
                 WHERE a.id=? AND a.conversation_id=? AND a.uploader_user_id=?
                   AND a.input_id IS NULL AND a.message_id IS NULL
                   AND p.object_id=? AND p.namespace='PENDING' AND p.write_context IS NULL AND p.completed_at IS NULL
                   AND o.object_id=? AND o.namespace='PREVIEW' AND o.write_context IS NULL AND o.completed_at IS NULL"
            ))
            .bind::<IdentitySql, _>(reservation.attachment)
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(user)
            .bind::<IdentitySql, _>(reservation.object)
            .bind::<IdentitySql, _>(preview.0.object)
            .get_result::<BoundUpload>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            Ok(())
        })
    }

    pub async fn reserve_user_s3_preview(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
        intake: std::time::Duration,
    ) -> Result<ReservedUserS3Preview, StoreError> {
        let intake = i64::try_from(intake.as_millis()).map_err(|_| StoreError::InvalidInput)?;
        if intake == 0 {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let now = current_upload!(self, connection, dialect, actor, scope, reservation);
            let issue_before = now.checked_add(intake).ok_or(StoreError::InvalidInput)?;
            let object = EntityId::generate(now)?;
            let inserted = diesel::sql_query(dialect.query(
                "INSERT INTO chat_attachment_objects
                 (object_id,attachment_id,namespace,write_started_at,write_context,s3_issue_before)
                 VALUES(?,?,'PREVIEW',?,'\"Reserved\"',?)
                 ON CONFLICT(attachment_id,namespace) DO NOTHING",
            ))
            .bind::<IdentitySql, _>(object)
            .bind::<IdentitySql, _>(reservation.attachment)
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(issue_before)
            .execute(connection)
            .await?;
            if inserted != 1 {
                return Err(StoreError::Conflict);
            }
            Ok(ReservedUserS3Preview(PreviewKey {
                object,
                attachment: reservation.attachment,
                pending: reservation.object,
            }))
        })
    }

    pub async fn issue_user_s3_preview(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
        preview: ReservedUserS3Preview,
    ) -> Result<IssuedUserS3Preview, StoreError> {
        let key = preview.0;
        if key.pending != reservation.object || key.attachment != reservation.attachment {
            return Err(StoreError::InvalidTransition);
        }
        operation!(self, |connection, dialect| {
            let now = current_upload!(self, connection, dialect, actor, scope, reservation);
            let changed = diesel::sql_query(dialect.query(
                "UPDATE chat_attachment_objects SET write_context='\"PutMayRun\"',s3_issue_before=NULL
                 WHERE object_id=? AND attachment_id=? AND namespace='PREVIEW' AND completed_at IS NULL
                   AND write_context='\"Reserved\"' AND s3_issue_before>?",
            ))
            .bind::<IdentitySql,_>(key.object)
            .bind::<IdentitySql,_>(key.attachment)
            .bind::<BigInt,_>(now)
            .execute(connection).await?;
            if changed != 1 {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })?;
        Ok(IssuedUserS3Preview(key))
    }

    /// Keep positive settlement even when the parent upload was removed.
    pub async fn settle_user_s3_preview(
        &self,
        preview: IssuedUserS3Preview,
        version_id: Option<String>,
    ) -> Result<SettledUserS3Preview, StoreError> {
        let next = PendingS3Write::Published { version_id };
        if !next.valid_after(Some(&PendingS3Write::PutMayRun)) {
            return Err(StoreError::InvalidInput);
        }
        let published = serde_json::to_string(&next).map_err(|_| StoreError::Integrity)?;
        let key = preview.0;
        operation!(self, |connection, dialect| {
            const LIVE: &str = "SELECT id FROM chat_attachments WHERE id=?";
            let sql = match dialect {
                Dialect::Postgres => format!("{LIVE} FOR UPDATE"),
                Dialect::Sqlite => LIVE.to_owned(),
            };
            let live = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(key.attachment)
                .get_result::<BoundUpload>(connection)
                .await
                .optional()?
                .is_some();
            let changed = if live {
                diesel::sql_query(dialect.query(
                    "UPDATE chat_attachment_objects SET write_context=? WHERE object_id=? AND attachment_id=?
                     AND namespace='PREVIEW' AND completed_at IS NULL AND write_context='\"PutMayRun\"'",
                ))
                .bind::<Text,_>(&published).bind::<IdentitySql,_>(key.object)
                .bind::<IdentitySql,_>(key.attachment).execute(connection).await?
            } else {
                diesel::sql_query(dialect.query(
                    "UPDATE chat_attachment_retirements SET write_context=? WHERE object_id=?
                     AND namespace='PREVIEW' AND write_context='\"PutMayRun\"'",
                ))
                .bind::<Text, _>(&published)
                .bind::<IdentitySql, _>(key.object)
                .execute(connection)
                .await?
            };
            if changed != 1 {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })?;
        Ok(SettledUserS3Preview { key, published })
    }
}

macro_rules! bind_preview {
    ($connection:expr, $dialect:expr, $reservation:expr, $preview:expr, $now:expr) => {{
        if let Some((preview, derivative)) = &$preview {
            let (key, context) = preview.binding();
            if key.pending != $reservation.object || key.attachment != $reservation.attachment {
                return Err(StoreError::InvalidTransition);
            }
            let size = i64::try_from(derivative.size_bytes).map_err(|_| StoreError::InvalidInput)?;
            if size == 0 {
                return Err(StoreError::InvalidInput);
            }
            let changed = diesel::sql_query($dialect.query(
                "UPDATE chat_attachment_objects SET completed_at=?,size_bytes=?,sha256=?
                 WHERE object_id=? AND attachment_id=? AND namespace='PREVIEW'
                   AND completed_at IS NULL AND (write_context=? OR (write_context IS NULL AND ? IS NULL))",
            ))
            .bind::<BigInt,_>($now).bind::<BigInt,_>(size)
            .bind::<Binary,_>(derivative.sha256.as_slice())
            .bind::<IdentitySql,_>(key.object)
            .bind::<IdentitySql,_>(key.attachment)
            .bind::<Nullable<Text>,_>(context).bind::<Nullable<Text>,_>(context).execute($connection).await?;
            if changed != 1 {
                return Err(StoreError::InvalidTransition);
            }
        } else {
            // A card cannot bypass a derivative already reserved for this
            // source. Expiry serializes with first grant on the preview key.
            let present = diesel::sql_query($dialect.query(
                "SELECT object_id AS id FROM chat_attachment_objects WHERE attachment_id=? AND namespace='PREVIEW'",
            ))
            .bind::<IdentitySql,_>($reservation.attachment)
            .get_result::<BoundUpload>($connection)
            .await.optional()?.is_some();
            if present {
                return Err(StoreError::InvalidTransition);
            }
        }
    }};
}
pub(super) use bind_preview;
