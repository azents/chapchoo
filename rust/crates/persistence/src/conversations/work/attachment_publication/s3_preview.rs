//! Hosted derivative writes have separate issue, settlement and binding facts.
use super::filesystem_preview::{PreviewMember, lock_member};
use super::*;
use std::time::Duration;

pub struct ReservedAgentS3Preview(PreviewMember);

pub struct IssuedAgentS3Preview(PreviewMember);

pub struct SettledAgentS3Preview {
    member: PreviewMember,
    published: String,
}

impl fmt::Debug for ReservedAgentS3Preview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReservedAgentS3Preview([REDACTED])")
    }
}

impl fmt::Debug for IssuedAgentS3Preview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IssuedAgentS3Preview([REDACTED])")
    }
}

impl fmt::Debug for SettledAgentS3Preview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SettledAgentS3Preview([REDACTED])")
    }
}

impl IssuedAgentS3Preview {
    pub fn object_key(&self) -> String {
        self.0.object.to_dto(EntityKind::ChatAttachmentObject)
    }
}

impl Store {
    /// Expire only exact derivative reservations that never granted a PUT.
    /// The object deletion trigger records the unchanged Reserved write fact.
    /// For an unfinished user upload, also withdraw the original so an
    /// expired derivative cannot convert a recognized raster into a card.
    /// No Computer original or published attachment is removed.
    pub async fn expire_unissued_s3_previews(&self, limit: i64) -> Result<usize, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            const RESERVED: &str = "namespace='PREVIEW' AND completed_at IS NULL
                AND write_context='\"Reserved\"' AND s3_issue_before<=?";
            let user_lock = match dialect {
                Dialect::Postgres => " FOR UPDATE OF a SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            let users = diesel::sql_query(dialect.query(&format!(
                "SELECT a.id FROM chat_attachment_objects o JOIN chat_attachments a ON a.id=o.attachment_id
                 WHERE {RESERVED} AND a.uploader_user_id IS NOT NULL
                   AND a.input_id IS NULL AND a.message_id IS NULL
                 ORDER BY o.s3_issue_before,a.id LIMIT ?{user_lock}"
            )))
            .bind::<BigInt,_>(now).bind::<BigInt,_>(limit)
            .load::<crate::conversations::attachments::BoundUpload>(connection).await?;
            let mut expired = 0_usize;
            for owner in users {
                expired += diesel::sql_query(dialect.query(&format!(
                    "DELETE FROM chat_attachments WHERE id=? AND input_id IS NULL AND message_id IS NULL
                     AND EXISTS (SELECT 1 FROM chat_attachment_objects WHERE attachment_id=chat_attachments.id AND {RESERVED})"
                )))
                .bind::<IdentitySql,_>(owner.id).bind::<BigInt,_>(now)
                .execute(connection).await?;
            }
            let remaining = limit - i64::try_from(expired).map_err(|_| StoreError::Integrity)?;
            if remaining == 0 {
                return Ok(expired);
            }
            let lock = match dialect {
                Dialect::Postgres => " FOR UPDATE SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            let sql = format!(
                "DELETE FROM chat_attachment_objects WHERE {RESERVED} AND object_id IN (
                    SELECT object_id FROM chat_attachment_objects WHERE {RESERVED}
                    AND EXISTS (SELECT 1 FROM chat_attachments
                        WHERE id=chat_attachment_objects.attachment_id AND uploader_user_id IS NULL)
                    ORDER BY s3_issue_before,object_id LIMIT ?{lock}
                )"
            );
            Ok(expired
                + diesel::sql_query(dialect.query(&sql))
                    .bind::<BigInt, _>(now)
                    .bind::<BigInt, _>(now)
                    .bind::<BigInt, _>(remaining)
                    .execute(connection)
                    .await?)
        })
    }

    /// Own a key and first-grant deadline before permitting a remote write.
    pub async fn reserve_agent_s3_preview(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        ordinal: usize,
        intake: Duration,
    ) -> Result<ReservedAgentS3Preview, StoreError> {
        let millis = i64::try_from(intake.as_millis()).map_err(|_| StoreError::InvalidInput)?;
        Ok(ReservedAgentS3Preview(
            self.reserve_agent_preview_member(source, send, ordinal, Some(millis))
                .await?,
        ))
    }

    /// Issue one conditional PUT. Without a definitive response, retirement
    /// must continue to treat this write as possible.
    pub async fn issue_agent_s3_preview_put(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        reservation: ReservedAgentS3Preview,
    ) -> Result<IssuedAgentS3Preview, StoreError> {
        let member = reservation.0;
        member.check(source, send)?;
        let ids = &send.ids;
        operation!(self, |connection, dialect| {
            let _ = publication_owner!(connection, dialect, source, &send.target, ids);
            lock_member!(
                connection,
                dialect,
                ids,
                send,
                member.attachment,
                member.ordinal
            );
            let now = crate::directory::database_now!(connection, dialect);
            let changed = diesel::sql_query(dialect.query(
                "UPDATE chat_attachment_objects SET write_context='\"PutMayRun\"',s3_issue_before=NULL
                 WHERE object_id=? AND attachment_id=? AND namespace='PREVIEW' AND completed_at IS NULL
                 AND write_context='\"Reserved\"' AND s3_issue_before>?",
            ))
            .bind::<IdentitySql,_>(member.object).bind::<IdentitySql,_>(member.attachment)
            .bind::<BigInt,_>(now).execute(connection).await?;
            if changed != 1 {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })?;
        Ok(IssuedAgentS3Preview(member))
    }

    /// Record positive provider acknowledgement for the issued key. If the
    /// owner ended, only the exact retirement receives the evidence.
    pub async fn settle_agent_s3_preview_put(
        &self,
        issued: IssuedAgentS3Preview,
        version_id: Option<String>,
    ) -> Result<SettledAgentS3Preview, StoreError> {
        if version_id
            .as_ref()
            .is_some_and(|version| version.is_empty() || version.len() > 4096)
        {
            return Err(StoreError::InvalidInput);
        }
        let published = serde_json::to_string(&PendingS3Write::Published { version_id })
            .map_err(|_| StoreError::Integrity)?;
        let member = issued.0;
        operation!(self, |connection, dialect| {
            let sql = match dialect {
                Dialect::Postgres => "SELECT id FROM chat_attachments WHERE id=? FOR UPDATE",
                Dialect::Sqlite => "SELECT id FROM chat_attachments WHERE id=?",
            };
            let live = diesel::sql_query(dialect.query(sql))
                .bind::<IdentitySql, _>(member.attachment)
                .get_result::<crate::conversations::attachments::BoundUpload>(connection)
                .await
                .optional()?
                .is_some();
            // The owner lock serializes with cancellation and the deletion
            // cascade that moves this exact write state to retirement.
            let changed = if live {
                diesel::sql_query(dialect.query(
                    "UPDATE chat_attachment_objects SET write_context=? WHERE object_id=? AND attachment_id=?
                     AND namespace='PREVIEW' AND completed_at IS NULL AND write_context='\"PutMayRun\"'",
                ))
                .bind::<Text,_>(&published).bind::<IdentitySql,_>(member.object)
                .bind::<IdentitySql,_>(member.attachment).execute(connection).await?
            } else {
                diesel::sql_query(dialect.query(
                    "UPDATE chat_attachment_retirements SET write_context=? WHERE object_id=?
                     AND namespace='PREVIEW' AND write_context='\"PutMayRun\"'",
                ))
                .bind::<Text, _>(&published)
                .bind::<IdentitySql, _>(member.object)
                .execute(connection)
                .await?
            };
            if changed != 1 {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })?;
        Ok(SettledAgentS3Preview { member, published })
    }

    /// Bind independently verified bytes to the same still-live member.
    pub async fn finalize_agent_s3_preview(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        settled: SettledAgentS3Preview,
        verified: &VerifiedPendingBytes,
    ) -> Result<(), StoreError> {
        let member = settled.member;
        member.check(source, send)?;
        let ids = &send.ids;
        let size = i64::try_from(verified.size_bytes).map_err(|_| StoreError::InvalidInput)?;
        if size == 0 {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let _ = publication_owner!(connection, dialect, source, &send.target, ids);
            lock_member!(
                connection,
                dialect,
                ids,
                send,
                member.attachment,
                member.ordinal
            );
            let now = crate::directory::database_now!(connection, dialect);
            let changed = diesel::sql_query(dialect.query(
                "UPDATE chat_attachment_objects SET completed_at=?,size_bytes=?,sha256=? WHERE object_id=?
                 AND attachment_id=? AND namespace='PREVIEW' AND completed_at IS NULL AND write_context=?",
            ))
            .bind::<BigInt,_>(now).bind::<BigInt,_>(size).bind::<Binary,_>(verified.sha256.as_slice())
            .bind::<IdentitySql,_>(member.object).bind::<IdentitySql,_>(member.attachment)
            .bind::<Text,_>(&settled.published).execute(connection).await?;
            if changed != 1 {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })
    }
}
