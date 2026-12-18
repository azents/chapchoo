//! Local device grants, separate from native signaling, work and Chat publication.
use super::*;
use crate::{DirectoryPolicy, OwnerAdmission, ResolvedRoute};
use diesel::sql_types::Bool;

#[derive(Debug)]
pub struct VoiceCallScope<'a> {
    pub agent_id: &'a str,
    pub conversation_id: &'a str,
    pub tab_id: &'a str,
}

#[derive(Debug)]
pub enum VoiceCallAction<'a> {
    ObserveRetirement {
        call: &'a str,
    },
    Inspect {
        call: &'a str,
        route: &'a ResolvedRoute,
    },
    Retain {
        call: &'a str,
        route: &'a ResolvedRoute,
        captions: &'a [RetainedCaption<'a>],
    },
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

pub struct RetainedCaption<'a> {
    pub segment: u32,
    pub assistant: bool,
    pub text: &'a str,
}

impl fmt::Debug for RetainedCaption<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RetainedCaption([REDACTED])")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum VoiceCallOutcome {
    Inspected {
        execution_id: String,
        expires_at: i64,
    },
    /// New admission only. A repeat does not authorize another native start.
    Admitted {
        call: String,
        expires_at: i64,
        remaining_ms: i64,
    },
    Current {
        call: String,
        expires_at: i64,
        remaining_ms: i64,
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

/// Original execution binding, disclosed only to its authenticated Connector.
pub struct VoiceExecutionGrant {
    pub snapshot: SnapshotId,
    pub native_session: NativeConversationId,
    pub operation_id: String,
    pub execution_id: String,
    pub authentication_id: String,
    pub remaining_ms: i64,
    pub startup: Option<VoiceStartup>,
}

#[derive(Clone, Copy, Default)]
pub enum VoiceContextRequest<'a> {
    #[default]
    Validate,
    ValidateApplied(&'a str),
    Prepare,
}
impl fmt::Debug for VoiceContextRequest<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VoiceContextRequest([REDACTED])")
    }
}

pub struct VoiceStartup {
    pub applied_operation_id: String,
    pub display_name: String,
    pub instructions: chapchoo_domain::ProjectInstructions,
    pub history: Vec<VoiceHistoryReceipt>,
}

pub struct VoiceHistoryReceipt {
    pub assistant: bool,
    pub caption: bool,
    pub abbreviated: bool,
    pub body: String,
}

impl fmt::Debug for VoiceStartup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VoiceStartup([REDACTED])")
    }
}

impl fmt::Debug for VoiceHistoryReceipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VoiceHistoryReceipt([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct VoiceContextRow {
    #[diesel(sql_type=IdentitySql)]
    operation_id: EntityId,
    #[diesel(sql_type=Text)]
    name: String,
    #[diesel(sql_type=Text)]
    sources_json: String,
    #[diesel(sql_type=Nullable<Text>)]
    role: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    body: Option<String>,
    #[diesel(sql_type=Nullable<Bool>)]
    caption: Option<bool>,
    #[diesel(sql_type=Nullable<Bool>)]
    abbreviated: Option<bool>,
}

// The selected evidence, profile, and mutable caption bodies share one SQL
// snapshot on both databases. The left join distinguishes an empty Chat from
// missing or stale applied instructions.
macro_rules! read_voice_context {
    ($connection:expr, $dialect:expr, $cv:expr, $agent:expr, $call:expr, $intent:expr) => {{
        match $intent {
            VoiceContextRequest::Validate => None,
            intent => {
                let prepare = matches!(intent, VoiceContextRequest::Prepare);
                let rows = diesel::sql_query($dialect.query(
                    "WITH recent AS (
                         SELECT role, SUBSTR(body,1,4096) AS first_text,
                             SUBSTR(body,LENGTH(body)-2047,2048) AS last_text,
                             LENGTH(body)>4096 AS abbreviated,
                             caption_body IS NOT NULL AS caption, receipt_order
                         FROM conversation_chat_history
                         WHERE conversation_id=? ORDER BY receipt_order DESC LIMIT ?
                     )
                     SELECT e.operation_id, a.name, e.sources_json, recent.role,
                         CASE WHEN recent.abbreviated THEN
                             SUBSTR(recent.first_text,1,2048) || ' […] ' || recent.last_text
                         ELSE recent.first_text END AS body,
                         recent.caption, recent.abbreviated
                     FROM conversations c JOIN agents a ON a.id=c.agent_id
                     JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
                     JOIN project_instruction_evidence e ON e.operation_id=c.current_preparation_operation_id
                        AND e.agent_id=a.id AND e.conversation_id=c.id
                     LEFT JOIN recent ON TRUE
                     WHERE c.id=? AND a.id=? AND e.execution_id=? AND e.applied_at IS NOT NULL
                       AND e.applied_snapshot=? AND e.applied_native_session=?
                     ORDER BY recent.receipt_order DESC",
                ))
                .bind::<IdentitySql,_>($cv)
                .bind::<BigInt,_>(if prepare { 126 } else { 0 })
                .bind::<IdentitySql,_>($cv)
                .bind::<IdentitySql,_>($agent)
                .bind::<IdentitySql,_>($call.execution_id)
                .bind::<Text,_>(&$call.source_snapshot)
                .bind::<Text,_>(&$call.native_session_id)
                .load::<VoiceContextRow>($connection).await?;
                let first = rows.as_slice().first().ok_or(StoreError::InvalidTransition)?;
                let operation = first.operation_id.to_dto(EntityKind::ConversationOperation);
                if let VoiceContextRequest::ValidateApplied(expected) = intent {
                    if operation != expected {
                        return Err(StoreError::InvalidTransition);
                    }
                    None
                } else {
                    let instructions: chapchoo_domain::ProjectInstructions =
                        serde_json::from_str(&first.sources_json).map_err(|_| StoreError::Integrity)?;
                    instructions.validate().map_err(|_| StoreError::Integrity)?;
                    let display_name = first.name.clone();
                    let history = rows.into_iter().filter_map(|row| row.body.map(|body| {
                        let assistant = match row.role.as_deref() {
                            Some("AGENT") => true,
                            Some("USER") => false,
                            _ => return Err(StoreError::Integrity),
                        };
                        Ok(VoiceHistoryReceipt {
                            assistant,
                            caption: row.caption.ok_or(StoreError::Integrity)?,
                            abbreviated: row.abbreviated.ok_or(StoreError::Integrity)?,
                            body,
                        })
                    })).collect::<Result<_, StoreError>>()?;
                    Some(VoiceStartup { applied_operation_id: operation, display_name, instructions, history })
                }
            }
        }
    }};
}
impl fmt::Debug for VoiceExecutionGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VoiceExecutionGrant([REDACTED])")
    }
}

impl Store {
    /// Recheck the original binding without extending the browser lease.
    pub async fn voice_execution_grant(
        &self,
        source: &crate::ConnectorSource<'_>,
        agent_id: &str,
        conversation_id: &str,
        call_id: &str,
    ) -> Result<VoiceExecutionGrant, StoreError> {
        self.voice_execution_context(
            source,
            agent_id,
            conversation_id,
            call_id,
            VoiceContextRequest::Validate,
        )
        .await
    }

    pub async fn voice_execution_context(
        &self,
        source: &crate::ConnectorSource<'_>,
        agent_id: &str,
        conversation_id: &str,
        call_id: &str,
        context: VoiceContextRequest<'_>,
    ) -> Result<VoiceExecutionGrant, StoreError> {
        let (_, grant) = self
            .connector_voice_call(
                source,
                agent_id,
                conversation_id,
                Some(call_id),
                None,
                false,
                context,
            )
            .await?;
        Ok(grant)
    }

    /// Bind before dispatch; an invocation must never repeat this selection.
    pub async fn bind_voice_hangup(
        &self,
        source: &crate::ConnectorSource<'_>,
        agent_id: &str,
        conversation_id: &str,
        launch: &str,
    ) -> Result<String, StoreError> {
        let (id, _) = self
            .connector_voice_call(
                source,
                agent_id,
                conversation_id,
                None,
                Some(launch),
                false,
                VoiceContextRequest::Validate,
            )
            .await?;
        Ok(id.to_dto(EntityKind::VoiceCall))
    }

    pub async fn retire_bound_voice_call(
        &self,
        source: &crate::ConnectorSource<'_>,
        agent_id: &str,
        conversation_id: &str,
        call_id: &str,
        launch: &str,
    ) -> Result<(), StoreError> {
        self.connector_voice_call(
            source,
            agent_id,
            conversation_id,
            Some(call_id),
            Some(launch),
            true,
            VoiceContextRequest::Validate,
        )
        .await?;
        Ok(())
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Voice scope and context intent are separate"
    )]
    async fn connector_voice_call(
        &self,
        source: &crate::ConnectorSource<'_>,
        agent_id: &str,
        conversation_id: &str,
        call_id: Option<&str>,
        launch: Option<&str>,
        retire: bool,
        context: VoiceContextRequest<'_>,
    ) -> Result<(EntityId, VoiceExecutionGrant), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let cv = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
        let call = call_id
            .map(|id| EntityId::from_dto(EntityKind::VoiceCall, id))
            .transpose()?;
        let launch = launch
            .map(|id| EntityId::from_dto(EntityKind::ConversationOperation, id))
            .transpose()?;
        operation!(self, |connection, dialect| {
            let observed = authority::observed_connector!(connection, dialect, source);
            let owner =
                "SELECT u.id FROM users u JOIN agents a ON a.owner_user_id=u.id WHERE a.id=?";
            let locked = match dialect {
                Dialect::Postgres => format!("{owner} FOR NO KEY UPDATE OF u"),
                Dialect::Sqlite => owner.to_owned(),
            };
            diesel::sql_query(dialect.query(&locked))
                .bind::<IdentitySql, _>(agent)
                .get_result::<authority::LockedTeam>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let row = records::source_conversation!(connection, dialect, source, cv);
            if row.agent_id != agent
                || !authority::input_ready!(connection, dialect, observed.computer_id, Some(agent))
            {
                return Err(StoreError::NotFound);
            }
            let now = crate::directory::database_now!(connection, dialect);
            let valid=diesel::sql_query(dialect.query(
                "SELECT k.* FROM conversation_voice_calls k JOIN conversations v ON v.id=k.conversation_id
                 JOIN agent_conversations c ON c.agent_id=v.agent_id AND c.conversation_id=v.id
                 JOIN agents a ON a.id=v.agent_id AND a.owner_user_id=k.owner_user_id
                 JOIN teams t ON t.id=a.team_id AND t.deletion_requested_at IS NULL
                 JOIN execution_authentication_applications x ON x.execution_id=k.execution_id AND x.conversation_id=v.id
                   AND x.agent_id=a.id AND x.operation_id=k.launch_operation_id AND x.authentication_id=k.authentication_id AND x.is_current=TRUE
                 JOIN external_authentications h ON h.id=x.authentication_id
                 WHERE (? IS NULL OR k.id=?) AND v.id=? AND a.id=? AND k.execution_id=? AND k.retired_at IS NULL AND k.expires_at>?
                   AND v.source_state='READY' AND k.native_session_id=v.native_session_id AND k.source_snapshot=v.source_snapshot
                   AND NOT EXISTS(SELECT 1 FROM mac_agent_workspaces w WHERE w.agent_id=a.id AND w.state<>'READY')
                   AND ((k.owner_session_id IS NOT NULL AND EXISTS(SELECT 1 FROM auth_sessions s WHERE s.id=k.owner_session_id AND s.user_id=k.owner_user_id AND s.revoked_at IS NULL AND s.expires_at>?))
                     OR (k.owner_session_id IS NULL AND EXISTS(SELECT 1 FROM standalone_installations l JOIN standalone_agent_workspaces w ON w.agent_id=a.id AND w.state='READY' WHERE l.user_id=k.owner_user_id AND l.singleton=1)))"
            )).bind::<Nullable<IdentitySql>,_>(call).bind::<Nullable<IdentitySql>,_>(call)
              .bind::<IdentitySql,_>(cv).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(observed._execution_id)
              .bind::<BigInt,_>(now).bind::<BigInt,_>(now).get_result::<CallRow>(connection).await.optional()?.ok_or(StoreError::NotFound)?;
            if launch.is_some_and(|launch| launch != valid.launch_operation_id) {
                return Err(StoreError::NotFound);
            }
            let startup = read_voice_context!(connection, dialect, cv, agent, valid, context);
            if retire {
                if call != Some(valid.id) {
                    return Err(StoreError::Integrity);
                }
                let count = diesel::sql_query(dialect.query(
                    "UPDATE conversation_voice_calls SET retired_at=? WHERE id=? AND retired_at IS NULL",
                )).bind::<BigInt,_>(now).bind::<IdentitySql,_>(valid.id)
                  .execute(connection).await?;
                if count != 1 {
                    return Err(StoreError::Conflict);
                }
            }
            Ok((
                valid.id,
                VoiceExecutionGrant {
                    snapshot: SnapshotId::parse(valid.source_snapshot)
                        .map_err(|_| StoreError::Integrity)?,
                    native_session: NativeConversationId::parse(valid.native_session_id)
                        .map_err(|_| StoreError::Integrity)?,
                    operation_id: valid
                        .launch_operation_id
                        .to_dto(EntityKind::ConversationOperation),
                    execution_id: valid.execution_id.to_dto(EntityKind::Execution),
                    authentication_id: valid.authentication_id.to_dto(EntityKind::Authentication),
                    remaining_ms: valid.expires_at
                        - crate::directory::database_now!(connection, dialect),
                    startup,
                },
            ))
        })
    }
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
        let renew = matches!(action, VoiceCallAction::Renew { .. });
        let observe = matches!(action, VoiceCallAction::ObserveRetirement { .. });
        let inspect = observe
            || matches!(
                action,
                VoiceCallAction::Inspect { .. } | VoiceCallAction::Retain { .. }
            );
        let captions = match action {
            VoiceCallAction::Retain { captions, .. } => captions,
            _ => &[],
        };
        if captions.len() > 12
            || captions
                .iter()
                .any(|c| c.segment == 0 || c.text.len() > 2048 || c.text.contains('\0'))
            || captions
                .windows(2)
                .any(|pair| pair[0].segment >= pair[1].segment)
        {
            return Err(StoreError::InvalidInput);
        }
        let (route, call, attempt) = match action {
            VoiceCallAction::Start { attempt, route } => {
                request_id(attempt)?;
                (Some(route), None, Some(attempt))
            }
            VoiceCallAction::Inspect { call, route }
            | VoiceCallAction::Retain { call, route, .. }
            | VoiceCallAction::Renew { call, route } => (
                Some(route),
                Some(EntityId::from_dto(EntityKind::VoiceCall, call)?),
                None,
            ),
            VoiceCallAction::End { call } | VoiceCallAction::ObserveRetirement { call } => (
                None,
                Some(EntityId::from_dto(EntityKind::VoiceCall, call)?),
                None,
            ),
        };
        operation!(self, notify_after changes, |connection, dialect| {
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
                // This dispatch check authenticates the Connector, not the
                // caller. Only the owner checks may invalidate a Web session.
                let (route, _) = async {
                    Ok(delivery::dispatch_route!(
                        connection,
                        dialect,
                        route,
                        context.computer_id,
                        agent
                    ))
                }
                .await
                .map_err(|error| match error {
                    StoreError::Unauthenticated => StoreError::Conflict,
                    other => other,
                })?;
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
            if !inspect {
                diesel::sql_query(dialect.query("UPDATE conversation_voice_calls SET retired_at=expires_at WHERE conversation_id=? AND retired_at IS NULL AND expires_at<=?"))
                    .bind::<IdentitySql,_>(conversation).bind::<BigInt,_>(now).execute(connection).await?;
            }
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
                if observe {
                    return Ok(if row.retired_at.is_some() {
                        VoiceCallOutcome::Retired
                    } else {
                        VoiceCallOutcome::Inspected {
                            execution_id: row.execution_id.to_dto(EntityKind::Execution),
                            expires_at: row.expires_at,
                        }
                    });
                }
                if row.retired_at.is_some() || row.expires_at <= now {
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
                    if inspect {
                        return Ok(VoiceCallOutcome::Retired);
                    }
                    diesel::sql_query(dialect.query("UPDATE conversation_voice_calls SET retired_at=? WHERE id=? AND retired_at IS NULL"))
                        .bind::<BigInt,_>(now).bind::<IdentitySql,_>(row.id).execute(connection).await?;
                    return Ok(VoiceCallOutcome::Retired);
                }
                if inspect {
                    let mut changed = false;
                    for caption in captions.iter().filter(|c| !c.text.trim().is_empty()) {
                        let role = if caption.assistant { "AGENT" } else { "USER" };
                        let segment = i64::from(caption.segment);
                        #[derive(diesel::QueryableByName)]
                        struct SavedCaption {
                            #[diesel(sql_type=Text)]
                            role: String,
                            #[diesel(sql_type=Text)]
                            body: String,
                        }
                        let previous = diesel::sql_query(dialect.query(
                            "SELECT role,body FROM conversation_voice_captions WHERE call_id=? AND segment=?",
                        ))
                        .bind::<IdentitySql,_>(row.id).bind::<BigInt,_>(segment)
                        .get_result::<SavedCaption>(connection).await.optional()?;
                        if let Some(previous) = previous {
                            if previous.role != role {
                                return Err(StoreError::Integrity);
                            }
                            // Native deltas grow a segment. Ignore identical polls
                            // and late strict prefixes of already retained text.
                            if previous.body.starts_with(caption.text) {
                                continue;
                            }
                            diesel::sql_query(dialect.query(
                                "UPDATE conversation_voice_captions SET body=? WHERE call_id=? AND segment=?",
                            )).bind::<Text,_>(caption.text)
                              .bind::<IdentitySql,_>(row.id).bind::<BigInt,_>(segment)
                              .execute(connection).await?;
                        } else {
                            let id = EntityId::generate(now)?;
                            let order = super::messages::allocate_message_order!(connection,dialect,conversation);
                            diesel::sql_query(dialect.query(
                                "INSERT INTO conversation_voice_captions
                                 (id,conversation_id,call_id,segment,role,body,receipt_order,received_at) VALUES(?,?,?,?,?,?,?,?)",
                            )).bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(conversation)
                              .bind::<IdentitySql,_>(row.id).bind::<BigInt,_>(segment)
                              .bind::<Text,_>(role).bind::<Text,_>(caption.text)
                              .bind::<BigInt,_>(order).bind::<BigInt,_>(now)
                              .execute(connection).await?;
                        }
                        changed = true;
                    }
                    if changed {
                        changes.push(chapchoo_changes::Change::Conversation(scope.conversation_id.to_owned()));
                    }
                    return Ok(VoiceCallOutcome::Inspected {
                        execution_id: row.execution_id.to_dto(EntityKind::Execution),
                        expires_at: row.expires_at,
                    });
                }
                let expires_at = if renew {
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
                    remaining_ms: expires_at - now,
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
                    remaining_ms: expires_at - now,
                }
            } else {
                VoiceCallOutcome::Busy
            })
        })
    }
}
