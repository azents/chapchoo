//! Local device grants, separate from native signaling, work and Chat publication.
use super::*;
use crate::{DirectoryPolicy, OwnerAdmission, ResolvedRoute};

#[derive(Debug)]
pub struct VoiceCallScope<'a> {
    pub agent_id: &'a str,
    pub conversation_id: &'a str,
    pub tab_id: &'a str,
}

#[derive(Debug)]
pub enum VoiceCallAction<'a> {
    Start {
        attempt: &'a str,
        route: &'a ResolvedRoute,
    },
    Renew {
        call: &'a str,
        route: &'a ResolvedRoute,
    },
    End {
        call: &'a str,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum VoiceCallOutcome {
    /// New admission only. A repeat does not authorize another native start.
    Admitted {
        call: String,
        expires_at: i64,
    },
    Current {
        call: String,
        expires_at: i64,
    },
    Busy,
    Retired,
}

#[derive(diesel::QueryableByName)]
struct CallRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    owner_user_id: EntityId,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    owner_session_id: Option<EntityId>,
    #[diesel(sql_type=IdentitySql)]
    execution_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    launch_operation_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    authentication_id: EntityId,
    #[diesel(sql_type=Text)]
    source_snapshot: String,
    #[diesel(sql_type=Text)]
    native_session_id: String,
    #[diesel(sql_type=BigInt)]
    expires_at: i64,
    #[diesel(sql_type=Nullable<BigInt>)]
    retired_at: Option<i64>,
}

#[derive(diesel::QueryableByName)]
struct Source {
    #[diesel(sql_type=IdentitySql)]
    launch_operation_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    authentication_id: EntityId,
    #[diesel(sql_type=Text)]
    source_snapshot: String,
    #[diesel(sql_type=Text)]
    native_session_id: String,
}

#[derive(diesel::QueryableByName)]
struct Account {
    #[diesel(sql_type=IdentitySql)]
    user_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    session_id: EntityId,
}

impl Store {
    pub async fn voice_call(
        &self,
        actor: OwnerAdmission<'_>,
        scope: VoiceCallScope<'_>,
        action: VoiceCallAction<'_>,
        policy: DirectoryPolicy,
    ) -> Result<VoiceCallOutcome, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        request_id(scope.tab_id)?;
        let (route, call, attempt) = match action {
            VoiceCallAction::Start { attempt, route } => {
                request_id(attempt)?;
                (Some(route), None, Some(attempt))
            }
            VoiceCallAction::Renew { call, route } => (
                Some(route),
                Some(EntityId::from_dto(EntityKind::VoiceCall, call)?),
                None,
            ),
            VoiceCallAction::End { call } => (
                None,
                Some(EntityId::from_dto(EntityKind::VoiceCall, call)?),
                None,
            ),
        };
        operation!(self, |connection, dialect| {
            let first = crate::directory::database_now!(connection, dialect);
            let context =
                authority::product_owned_agent!(self, connection, dialect, actor, agent, first);
            let _ = diesel::sql_query(dialect.query(
                "SELECT conversation_id AS id FROM agent_conversations WHERE agent_id=? AND conversation_id=?",
            )).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(conversation)
              .get_result::<authority::LockedTeam>(connection).await.optional()?.ok_or(StoreError::NotFound)?;
            let binding = if let Some(route) = route {
                if !authority::input_ready!(connection, dialect, context.computer_id, Some(agent)) {
                    return Err(StoreError::InvalidTransition);
                }
                let (route, _) = delivery::dispatch_route!(
                    connection,
                    dialect,
                    route,
                    context.computer_id,
                    agent
                );
                let execution = route._execution_id;
                let source=diesel::sql_query(dialect.query(
                    "SELECT x.operation_id AS launch_operation_id,x.authentication_id,v.source_snapshot,v.native_session_id
                     FROM conversations v JOIN execution_authentication_applications x
                     ON x.conversation_id=v.id AND x.agent_id=v.agent_id AND x.is_current=TRUE
                     JOIN external_authentications a ON a.id=x.authentication_id
                     WHERE v.id=? AND v.agent_id=? AND v.source_state='READY' AND x.execution_id=?",
                )).bind::<IdentitySql,_>(conversation).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(execution)
                  .get_result::<Source>(connection).await.optional()?.ok_or(StoreError::InvalidTransition)?;
                Some((execution, source))
            } else {
                None
            };
            // The User, Team, Computer and (for start/renew) exact route are
            // locked. Use fresh DB time after waits for session and lease expiry.
            let now = crate::directory::database_now!(connection, dialect);
            let (user, session) = match actor {
                OwnerAdmission::Session(token) => {
                    let account=diesel::sql_query(dialect.query(
                        "SELECT s.id AS session_id,s.user_id FROM auth_sessions s
                         JOIN agents a ON a.owner_user_id=s.user_id
                         WHERE a.id=? AND s.revoked_at IS NULL AND s.expires_at>?
                         AND (s.current_hash=? OR (s.previous_hash=? AND s.previous_valid_until>?))",
                    )).bind::<IdentitySql,_>(agent).bind::<BigInt,_>(now)
                    .bind::<Binary,_>(token.as_bytes().as_slice()).bind::<Binary,_>(token.as_bytes().as_slice())
                    .bind::<BigInt,_>(now).get_result::<Account>(connection).await.optional()?.ok_or(StoreError::Unauthenticated)?;
                    (account.user_id, Some(account.session_id))
                }
                OwnerAdmission::Local(owner) => (self.local_owner_identity(owner)?, None),
            };
            diesel::sql_query(dialect.query("UPDATE conversation_voice_calls SET retired_at=expires_at WHERE conversation_id=? AND retired_at IS NULL AND expires_at<=?"))
                .bind::<IdentitySql,_>(conversation).bind::<BigInt,_>(now).execute(connection).await?;
            let existing = if let Some(call) = call {
                Some(diesel::sql_query(dialect.query("SELECT * FROM conversation_voice_calls WHERE conversation_id=? AND id=? AND tab_id=?"))
                    .bind::<IdentitySql,_>(conversation).bind::<IdentitySql,_>(call).bind::<Text,_>(scope.tab_id)
                    .get_result::<CallRow>(connection).await.optional()?.ok_or(StoreError::NotFound)?)
            } else {
                diesel::sql_query(dialect.query("SELECT * FROM conversation_voice_calls WHERE conversation_id=? AND tab_id=? AND attempt_id=?"))
                    .bind::<IdentitySql,_>(conversation).bind::<Text,_>(scope.tab_id).bind::<Text,_>(attempt.ok_or(StoreError::Integrity)?)
                    .get_result::<CallRow>(connection).await.optional()?
            };
            if let Some(row) = existing {
                if row.owner_user_id != user || row.owner_session_id != session {
                    return Err(StoreError::NotFound);
                }
                if row.retired_at.is_some() {
                    return Ok(VoiceCallOutcome::Retired);
                }
                let same = binding.as_ref().is_some_and(|(execution, src)| {
                    *execution == row.execution_id
                        && src.launch_operation_id == row.launch_operation_id
                        && src.authentication_id == row.authentication_id
                        && src.source_snapshot == row.source_snapshot
                        && src.native_session_id == row.native_session_id
                });
                if !same {
                    diesel::sql_query(dialect.query("UPDATE conversation_voice_calls SET retired_at=? WHERE id=? AND retired_at IS NULL"))
                        .bind::<BigInt,_>(now).bind::<IdentitySql,_>(row.id).execute(connection).await?;
                    return Ok(VoiceCallOutcome::Retired);
                }
                let expires_at = if call.is_some() {
                    let until = policy.expiry(now, true)?;
                    diesel::sql_query(dialect.query("UPDATE conversation_voice_calls SET expires_at=? WHERE id=? AND retired_at IS NULL"))
                        .bind::<BigInt,_>(until).bind::<IdentitySql,_>(row.id).execute(connection).await?;
                    until
                } else {
                    row.expires_at
                };
                return Ok(VoiceCallOutcome::Current {
                    call: row.id.to_dto(EntityKind::VoiceCall),
                    expires_at,
                });
            }
            let (execution, src) = binding.ok_or(StoreError::Integrity)?;
            let expires_at = policy.expiry(now, true)?;
            let id = EntityId::generate(now)?;
            let inserted=diesel::sql_query(dialect.query("INSERT INTO conversation_voice_calls
                (id,conversation_id,owner_user_id,owner_session_id,tab_id,attempt_id,execution_id,launch_operation_id,authentication_id,source_snapshot,native_session_id,admitted_at,expires_at)
                VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT (conversation_id) WHERE retired_at IS NULL DO NOTHING"))
                .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(conversation).bind::<IdentitySql,_>(user)
                .bind::<Nullable<IdentitySql>,_>(session).bind::<Text,_>(scope.tab_id).bind::<Text,_>(attempt.ok_or(StoreError::Integrity)?)
                .bind::<IdentitySql,_>(execution).bind::<IdentitySql,_>(src.launch_operation_id).bind::<IdentitySql,_>(src.authentication_id)
                .bind::<Text,_>(src.source_snapshot).bind::<Text,_>(src.native_session_id)
                .bind::<BigInt,_>(now).bind::<BigInt,_>(expires_at).execute(connection).await?;
            Ok(if inserted == 1 {
                VoiceCallOutcome::Admitted {
                    call: id.to_dto(EntityKind::VoiceCall),
                    expires_at,
                }
            } else {
                VoiceCallOutcome::Busy
            })
        })
    }
}
