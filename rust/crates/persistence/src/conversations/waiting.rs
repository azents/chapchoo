//! Durable readiness waiting and exact processing ownership on the outgoing row.
use super::*;
use diesel::{QueryableByName, sql_types::Bool};

#[derive(Clone)]
pub struct ConversationInputCandidate {
    pub id: String,
    pub agent_id: String,
    pub conversation_id: String,
}
#[derive(Clone, PartialEq, Eq)]
pub struct QueuedInputCursor {
    accepted_at: i64,
    conversation_id: EntityId,
    input_order: i64,
    id: EntityId,
}
pub struct QueuedInputEntry {
    pub candidate: ConversationInputCandidate,
    pub cursor: QueuedInputCursor,
}
/// Internal references to an issued claim, never standalone account authority.
#[derive(Clone)]
pub struct ConversationInputAuthority {
    pub agent_id: String,
    pub conversation_id: String,
    pub input_id: String,
    pub claim_id: String,
}
pub struct ClaimedConversationInput {
    pub deadline: std::time::Instant,
    pub agent_id: String,
    pub receipt: ConversationInputReceipt,
    pub claim_id: String,
    pub epoch: OwnerInputEpoch,
    pub admission_order: u64,
}
pub struct ConversationInputWake {
    pub agent_id: String,
    pub input_id: String,
    pub predecessor: String,
}
macro_rules! redacted { ($($t:ty),+) => {$(impl fmt::Debug for $t {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(concat!(stringify!($t),"([REDACTED])")) }
})+}; }
redacted!(
    ConversationInputCandidate,
    QueuedInputCursor,
    QueuedInputEntry,
    ConversationInputAuthority,
    ClaimedConversationInput,
    ConversationInputWake
);

pub(super) enum QueueSubmission<'a> {
    Session(&'a SecretDigest),
    Local(EntityId),
}

impl<'a> From<&'a SecretDigest> for QueueSubmission<'a> {
    fn from(digest: &'a SecretDigest) -> Self {
        Self::Session(digest)
    }
}

macro_rules! insert_waiting_input {
    ($connection:expr,$dialect:expr,$id:expr,$conversation:expr,$actor:expr,$computer:expr,$agent:expr,$request:expr,$target:expr,$text:expr,$now:expr,$replaces:expr) => {{
        let reserved = diesel::sql_query($dialect.query(
            "INSERT INTO conversation_input_request_keys(conversation_id,request_id,operation_id)
             VALUES(?,?,?) ON CONFLICT(conversation_id,request_id) DO NOTHING",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<Text, _>($request)
        .bind::<IdentitySql, _>($id)
        .execute($connection)
        .await?;
        if reserved != 1 {
            return Err(StoreError::Conflict);
        }
        #[derive(diesel::QueryableByName)]
        struct Context {
            #[diesel(sql_type=IdentitySql)] session_id: EntityId,
            #[diesel(sql_type=Text)] kind: String,
            #[diesel(sql_type=Text)] desired_state: String,
            #[diesel(sql_type=Text)] current_request_id: String,
            #[diesel(sql_type=diesel::sql_types::Bool)] mac_hosted: bool,
        }
        let (session, local_owner, wake, mac_execution) = match $crate::conversations::waiting::QueueSubmission::from($actor) {
            $crate::conversations::waiting::QueueSubmission::Session(actor) => {
                let context=diesel::sql_query($dialect.query("SELECT s.id AS session_id,c.kind,c.desired_state,c.current_request_id,EXISTS (SELECT 1 FROM mac_computer_bindings m WHERE m.computer_id=c.id) AS mac_hosted FROM auth_sessions s CROSS JOIN computers c WHERE c.id=? AND s.revoked_at IS NULL AND s.expires_at>? AND (s.current_hash=? OR (s.previous_hash=? AND s.previous_valid_until>?))"))
                    .bind::<IdentitySql,_>($computer).bind::<BigInt,_>($now)
                    .bind::<Binary,_>(actor.as_bytes().as_slice()).bind::<Binary,_>(actor.as_bytes().as_slice()).bind::<BigInt,_>($now)
                    .get_result::<Context>($connection).await?;
                let wake=(context.kind=="CLOUD" && context.desired_state=="STOPPED").then_some(context.current_request_id);
                let mac_execution = if context.mac_hosted {
                    let now = $crate::directory::database_now!($connection, $dialect);
                    Some($crate::conversations::authority::online_mac_execution!($connection, $dialect, $computer, $agent, now)
                        .ok_or(StoreError::InvalidTransition)?)
                } else {
                    None
                };
                (Some(context.session_id),None,wake,mac_execution)
            }
            $crate::conversations::waiting::QueueSubmission::Local(owner) => (None,Some(owner),None,None),
        };
        #[derive(diesel::QueryableByName)]
        struct Order { #[diesel(sql_type=BigInt)] next_order:i64 }
        let order=diesel::sql_query($dialect.query("SELECT CAST(COALESCE(MAX(input_order),0)+1 AS BIGINT) AS next_order FROM conversation_inputs WHERE conversation_id=?"))
            .bind::<IdentitySql,_>($conversation).get_result::<Order>($connection).await?;
        diesel::sql_query($dialect.query("INSERT INTO conversation_inputs(id,conversation_id,request_id,target_snapshot,submitted_text,accepted_at,replaces_input_id,queue_state,consumer_expires_at,readiness_waiting,submitting_session_id,submitting_local_user_id,input_order,wake_predecessor,mac_execution_id) VALUES(?,?,?,?,?,?,?,'PENDING',0,TRUE,?,?,?,?,?)"))
            .bind::<IdentitySql,_>($id).bind::<IdentitySql,_>($conversation).bind::<Text,_>($request)
            .bind::<Nullable<Text>,_>($target).bind::<Text,_>($text).bind::<BigInt,_>($now)
            .bind::<Nullable<IdentitySql>,_>($replaces).bind::<Nullable<IdentitySql>,_>(session)
            .bind::<Nullable<IdentitySql>,_>(local_owner)
            .bind::<BigInt,_>(order.next_order).bind::<Nullable<Text>,_>(wake.as_deref())
            .bind::<Nullable<IdentitySql>,_>(mac_execution).execute($connection).await?;
    }};
}
pub(super) use insert_waiting_input;

#[derive(diesel::QueryableByName)]
struct CandidateRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    agent_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    conversation_id: EntityId,
}
#[derive(diesel::QueryableByName)]
struct OrderedCandidateRow {
    #[diesel(embed)]
    candidate: CandidateRow,
    #[diesel(sql_type=BigInt)]
    accepted_at: i64,
    #[diesel(sql_type=BigInt)]
    input_order: i64,
}
impl OrderedCandidateRow {
    fn cursor(&self) -> QueuedInputCursor {
        QueuedInputCursor {
            accepted_at: self.accepted_at,
            conversation_id: self.candidate.conversation_id,
            input_order: self.input_order,
            id: self.candidate.id,
        }
    }
}
#[derive(diesel::QueryableByName)]
pub(super) struct ActorRow {
    #[diesel(sql_type=Binary)]
    pub(super) current_hash: Vec<u8>,
}
#[derive(diesel::QueryableByName)]
pub(super) struct PendingBinding {
    #[diesel(sql_type=IdentitySql)]
    pub(super) agent_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    pub(super) conversation_id: EntityId,
    #[diesel(sql_type=Text)]
    pub(super) queue_state: String,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    pub(super) mac_execution_id: Option<EntityId>,
}
#[derive(diesel::QueryableByName)]
struct WaitingRow {
    #[diesel(sql_type=BigInt)]
    accepted_at: i64,
    #[diesel(sql_type=Text)]
    queue_state: String,
    #[diesel(sql_type=Bool)]
    readiness_waiting: bool,
    #[diesel(sql_type=Nullable<BigInt>)]
    input_order: Option<i64>,
    #[diesel(sql_type=Nullable<Text>)]
    wake_predecessor: Option<String>,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    mac_execution_id: Option<EntityId>,
}

pub(super) enum QueuedOwner {
    Session(SecretDigest),
    Local(EntityId),
}

pub(super) const LOCAL_QUEUE_OWNER: &str = "SELECT l.user_id FROM conversation_inputs i
     JOIN standalone_installations l ON l.user_id=i.submitting_local_user_id
     JOIN users u ON u.id=l.user_id AND u.identity_kind='LOCAL'
     JOIN conversations c ON c.id=i.conversation_id
     JOIN agents a ON a.id=c.agent_id AND a.owner_user_id=l.user_id AND a.computer_id=l.computer_id
     JOIN standalone_agent_workspaces w ON w.agent_id=a.id AND w.state='READY'
     WHERE i.id=?";

macro_rules! queued_actor {
    ($connection:expr,$dialect:expr,$input:expr) => {{
        let local = diesel::sql_query($dialect.query($crate::conversations::waiting::LOCAL_QUEUE_OWNER))
        .bind::<IdentitySql,_>($input)
        .get_result::<crate::models::UserId>($connection).await.optional()?;
        if let Some(local) = local {
            Some($crate::conversations::waiting::QueuedOwner::Local(local.user_id))
        } else {
        let bound = diesel::sql_query($dialect.query("SELECT s.user_id FROM conversation_inputs i JOIN auth_sessions s ON s.id=i.submitting_session_id WHERE i.id=?"))
            .bind::<IdentitySql,_>($input).get_result::<crate::models::UserId>($connection).await.optional()?;
        if let Some(bound) = bound {
            // Session mutation takes User before Session. Load the current
            // digest after that lock so concurrent rotation is not withdrawal.
            let user = diesel::sql_query($dialect.query($dialect.user_lock()))
                .bind::<IdentitySql,_>(bound.user_id).get_result::<crate::models::UserRow>($connection).await.optional()?;
            if user.is_some() {
                let now = crate::directory::database_now!($connection, $dialect);
                let row = diesel::sql_query($dialect.query("SELECT s.current_hash FROM conversation_inputs i JOIN auth_sessions s ON s.id=i.submitting_session_id WHERE i.id=? AND s.user_id=? AND s.revoked_at IS NULL AND s.expires_at>?"))
                    .bind::<IdentitySql,_>($input).bind::<IdentitySql,_>(bound.user_id).bind::<BigInt,_>(now)
                    .get_result::<$crate::conversations::waiting::ActorRow>($connection).await.optional()?;
                row.map(|r| r.current_hash.as_slice().try_into().map(SecretDigest::from_bytes).map($crate::conversations::waiting::QueuedOwner::Session).map_err(|_|StoreError::Integrity)).transpose()?
            } else { None }
        } else { None }
        }
    }};
}
pub(super) use queued_actor;

macro_rules! admit_queued_owner {
    ($connection:expr,$dialect:expr,$actor:expr,$agent:expr,$now:expr) => {{
        match $actor {
            $crate::conversations::waiting::QueuedOwner::Session(digest) => {
                $crate::conversations::authority::owned_agent!(
                    $connection,
                    $dialect,
                    digest,
                    $agent,
                    $now
                )
            }
            $crate::conversations::waiting::QueuedOwner::Local(owner) => {
                $crate::conversations::authority::owned_agent_user!(
                    $connection,
                    $dialect,
                    *owner,
                    $agent
                )
            }
        }
    }};
}
pub(super) use admit_queued_owner;

/// Qualify only this issued claim inside the caller's completed operation.
/// The resolved digest never leaves persistence or survives these authority locks.
macro_rules! queued_owned_agent {
    ($connection:expr,$dialect:expr,$authority:expr) => {{
        'qualified: {
            let authority = $authority;
            let agent = EntityId::from_dto(EntityKind::Agent, &authority.agent_id)?;
            let conversation = EntityId::from_dto(EntityKind::Conversation, &authority.conversation_id)?;
            let input = EntityId::from_dto(EntityKind::ConversationOperation, &authority.input_id)?;
            let read = "SELECT c.agent_id,i.conversation_id,i.queue_state,i.mac_execution_id FROM conversation_inputs i JOIN conversations c ON c.id=i.conversation_id WHERE i.id=?";
            let binding = diesel::sql_query($dialect.query(read))
                .bind::<IdentitySql,_>(input)
                .get_result::<$crate::conversations::waiting::PendingBinding>($connection).await.optional()?;
            let Some(binding) = binding else { break 'qualified None; };
            if binding.agent_id != agent || binding.conversation_id != conversation {
                return Err(StoreError::NotFound);
            }
            if binding.queue_state != "PENDING" { break 'qualified None; }
            let actor = $crate::conversations::waiting::queued_actor!($connection, $dialect, input);
            let Some(actor) = actor else {
                let retained = diesel::sql_query($dialect.query(read)).bind::<IdentitySql,_>(input)
                    .get_result::<$crate::conversations::waiting::PendingBinding>($connection).await.optional()?;
                if retained.is_none_or(|row| row.queue_state != "PENDING") { break 'qualified None; }
                return Err(StoreError::Unauthenticated);
            };
            let now = crate::directory::database_now!($connection, $dialect);
            let owned: Result<_, StoreError> = async {
                Ok($crate::conversations::waiting::admit_queued_owner!($connection, $dialect, &actor, agent, now))
            }.await;
            let retained = diesel::sql_query($dialect.query(read)).bind::<IdentitySql,_>(input)
                .get_result::<$crate::conversations::waiting::PendingBinding>($connection).await.optional()?;
            if retained.is_none_or(|row| row.queue_state != "PENDING") {
                match owned {
                    Ok(_) | Err(StoreError::Unauthenticated | StoreError::NotFound) => break 'qualified None,
                    Err(error) => return Err(error),
                }
            }
            let owner = owned?;
            if let Some(saved) = binding.mac_execution_id
                && $crate::conversations::authority::current_agent_execution!($connection, $dialect, owner.computer_id, agent) != Some(saved)
            {
                return Err(StoreError::InvalidTransition);
            }
            $crate::conversations::input_queue::require_consumer!($connection, $dialect, input, &authority.claim_id);
            let now = crate::directory::database_now!($connection, $dialect);
            if $crate::conversations::waiting::queued_actor!($connection, $dialect, input).is_none() {
                return Err(StoreError::Unauthenticated);
            }
            break 'qualified Some((owner, now));
        }
    }};
}
pub(super) use queued_owned_agent;

macro_rules! waiting_owner {
    ($connection:expr,$dialect:expr,$input:expr,$actor:expr,$agent:expr,$now:expr) => {{
        let owner: Result<_, StoreError> = async {
            Ok(admit_queued_owner!($connection, $dialect, $actor, $agent, $now))
        }.await;
        match owner {
            Ok(owner) => owner,
            Err(StoreError::Unauthenticated | StoreError::NotFound) => {
                diesel::sql_query($dialect.query("UPDATE conversation_inputs SET queue_state='ERROR',failure_cause='AUTHORIZATION_LOST',wake_predecessor=NULL WHERE id=? AND readiness_waiting=TRUE AND queue_state='PENDING' AND conversation_id IN (SELECT id FROM conversations WHERE agent_id=?)"))
                    .bind::<IdentitySql,_>($input).bind::<IdentitySql,_>($agent).execute($connection).await?;
                return Ok(None);
            }
            Err(error) => return Err(error),
        }
    }};
}
impl Store {
    pub async fn ordered_waiting_input_frontier(
        &self,
    ) -> Result<Option<QueuedInputCursor>, StoreError> {
        operation!(self, |connection, dialect| {
            Ok(diesel::sql_query(dialect.query(
                "SELECT i.id,c.agent_id,i.conversation_id,i.accepted_at,COALESCE(i.input_order,0) AS input_order
                 FROM conversation_inputs i JOIN conversations c ON c.id=i.conversation_id
                 WHERE i.queue_state='PENDING' AND (i.readiness_waiting=TRUE OR i.wake_predecessor IS NOT NULL)
                 ORDER BY i.accepted_at DESC,i.conversation_id DESC,COALESCE(i.input_order,0) DESC,i.id DESC LIMIT 1",
            )).get_result::<OrderedCandidateRow>(connection).await.optional()?.map(|row| row.cursor()))
        })
    }

    pub async fn ordered_waiting_input_page(
        &self,
        after: Option<&QueuedInputCursor>,
        through: &QueuedInputCursor,
    ) -> Result<Vec<QueuedInputEntry>, StoreError> {
        operation!(self, |connection, dialect| {
            let rows = diesel::sql_query(dialect.query(
                "SELECT i.id,c.agent_id,i.conversation_id,i.accepted_at,COALESCE(i.input_order,0) AS input_order
                 FROM conversation_inputs i JOIN conversations c ON c.id=i.conversation_id
                 WHERE i.queue_state='PENDING' AND (i.readiness_waiting=TRUE OR i.wake_predecessor IS NOT NULL)
                   AND (? OR (i.accepted_at,i.conversation_id,COALESCE(i.input_order,0),i.id)>(?,?,?,?))
                   AND (i.accepted_at,i.conversation_id,COALESCE(i.input_order,0),i.id)<=(?,?,?,?)
                 ORDER BY i.accepted_at,i.conversation_id,COALESCE(i.input_order,0),i.id LIMIT 32",
            ))
            .bind::<Bool, _>(after.is_none())
            .bind::<Nullable<BigInt>, _>(after.map(|bound| bound.accepted_at))
            .bind::<Nullable<IdentitySql>, _>(after.map(|bound| bound.conversation_id))
            .bind::<Nullable<BigInt>, _>(after.map(|bound| bound.input_order))
            .bind::<Nullable<IdentitySql>, _>(after.map(|bound| bound.id))
            .bind::<BigInt, _>(through.accepted_at)
            .bind::<IdentitySql, _>(through.conversation_id)
            .bind::<BigInt, _>(through.input_order)
            .bind::<IdentitySql, _>(through.id)
            .load::<OrderedCandidateRow>(connection)
            .await?;
            Ok(rows
                .into_iter()
                .map(|row| QueuedInputEntry {
                    cursor: row.cursor(),
                    candidate: ConversationInputCandidate {
                        id: row.candidate.id.to_dto(EntityKind::ConversationOperation),
                        agent_id: row.candidate.agent_id.to_dto(EntityKind::Agent),
                        conversation_id: row
                            .candidate
                            .conversation_id
                            .to_dto(EntityKind::Conversation),
                    },
                })
                .collect())
        })
    }
    /// A projection qualified by the exact issued claim and current bound session.
    pub async fn queued_conversation_agent(
        &self,
        authority: &ConversationInputAuthority,
    ) -> Result<crate::AgentSummary, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, &authority.agent_id)?;
        operation!(self, |connection, dialect| {
            let (_, now) = queued_owned_agent!(connection, dialect, authority)
                .ok_or(StoreError::InvalidTransition)?;
            let query = format!("{} WHERE a.id=?", crate::computers::agent_query());
            diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(agent)
                .get_result::<crate::computers::AgentComputerRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?
                .summary(now)
        })
    }

    /// Admit queue-owned Start through the shared lifecycle transaction with
    /// final bound-input/session qualification under its ownership locks.
    pub async fn start_waiting_conversation_input(
        &self,
        wake: &ConversationInputWake,
    ) -> Result<crate::AgentSummary, StoreError> {
        self.admit_lifecycle(
            &wake.agent_id,
            &crate::LifecycleRequest {
                request_id: wake.input_id.clone(),
                expected_request_id: wake.predecessor.clone(),
                action: chapchoo_domain::LifecycleAction::Start,
            },
            crate::computers::LifecycleAuthority::WaitingInput(&wake.input_id),
        )
        .await
    }

    /// Freeze an observational scan frontier so arrivals cannot postpone its wrap.
    pub async fn waiting_conversation_input_frontier(&self) -> Result<Option<String>, StoreError> {
        operation!(self, |connection, dialect| {
            let row = diesel::sql_query(dialect.query("SELECT i.id,c.agent_id,i.conversation_id FROM conversation_inputs i JOIN conversations c ON c.id=i.conversation_id WHERE i.queue_state='PENDING' AND (i.readiness_waiting=TRUE OR i.wake_predecessor IS NOT NULL) ORDER BY i.id DESC LIMIT 1"))
                .get_result::<CandidateRow>(connection).await.optional()?;
            Ok(row.map(|row| row.id.to_dto(EntityKind::ConversationOperation)))
        })
    }

    /// Bounded metadata within one finite scan; neither bound grants processing authority.
    pub async fn waiting_conversation_inputs(
        &self,
        after: Option<&str>,
        through: &str,
    ) -> Result<Vec<ConversationInputCandidate>, StoreError> {
        let after = after
            .map(|v| EntityId::from_dto(EntityKind::ConversationOperation, v))
            .transpose()?;
        let through = EntityId::from_dto(EntityKind::ConversationOperation, through)?;
        operation!(self, |connection, dialect| {
            let rows = diesel::sql_query(dialect.query("SELECT i.id,c.agent_id,i.conversation_id FROM conversation_inputs i JOIN conversations c ON c.id=i.conversation_id WHERE i.queue_state='PENDING' AND (i.readiness_waiting=TRUE OR i.wake_predecessor IS NOT NULL) AND (? IS NULL OR i.id>?) AND i.id<=? ORDER BY i.id LIMIT 32"))
                .bind::<Nullable<IdentitySql>,_>(after).bind::<Nullable<IdentitySql>,_>(after).bind::<IdentitySql,_>(through).load::<CandidateRow>(connection).await?;
            Ok(rows
                .into_iter()
                .map(|r| ConversationInputCandidate {
                    id: r.id.to_dto(EntityKind::ConversationOperation),
                    agent_id: r.agent_id.to_dto(EntityKind::Agent),
                    conversation_id: r.conversation_id.to_dto(EntityKind::Conversation),
                })
                .collect())
        })
    }
    pub async fn conversation_input_wake(
        &self,
        candidate: &ConversationInputCandidate,
    ) -> Result<Option<ConversationInputWake>, StoreError> {
        let id = EntityId::from_dto(EntityKind::ConversationOperation, &candidate.id)?;
        let agent = EntityId::from_dto(EntityKind::Agent, &candidate.agent_id)?;
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let Some(actor) = queued_actor!(connection, dialect, id) else {
                return Ok(None);
            };
            let owner = waiting_owner!(connection, dialect, id, &actor, agent, now);
            #[derive(diesel::QueryableByName)]
            struct Power {
                #[diesel(sql_type=Text)]
                kind: String,
                #[diesel(sql_type=Text)]
                current_request_id: String,
            }
            let power = diesel::sql_query(
                dialect.query("SELECT kind,current_request_id FROM computers WHERE id=?"),
            )
            .bind::<IdentitySql, _>(owner.computer_id)
            .get_result::<Power>(connection)
            .await?;
            let row=diesel::sql_query(dialect.query("SELECT accepted_at,queue_state,readiness_waiting,input_order,wake_predecessor,mac_execution_id FROM conversation_inputs WHERE id=?"))
                .bind::<IdentitySql,_>(id).get_result::<WaitingRow>(connection).await.optional()?;
            let Some(row) = row else { return Ok(None) };
            if row
                .accepted_at
                .saturating_add(super::input_queue::INPUT_LIFETIME_MS)
                <= now
            {
                return Ok(None);
            }
            let Some(predecessor) = row.wake_predecessor else {
                return Ok(None);
            };
            if row.queue_state != "PENDING"
                || power.kind != "CLOUD"
                || owner.desired_state == "DELETING"
                || (power.current_request_id != predecessor
                    && power.current_request_id != candidate.id)
            {
                diesel::sql_query(
                    dialect
                        .query("UPDATE conversation_inputs SET wake_predecessor=NULL WHERE id=?"),
                )
                .bind::<IdentitySql, _>(id)
                .execute(connection)
                .await?;
                return Ok(None);
            }
            Ok(Some(ConversationInputWake {
                agent_id: candidate.agent_id.clone(),
                input_id: candidate.id.clone(),
                predecessor,
            }))
        })
    }
    pub async fn settle_conversation_input_wake(
        &self,
        input: &str,
        predecessor: &str,
    ) -> Result<(), StoreError> {
        let id = EntityId::from_dto(EntityKind::ConversationOperation, input)?;
        operation!(self, |connection, dialect| {
            diesel::sql_query(dialect.query("UPDATE conversation_inputs SET wake_predecessor=NULL WHERE id=? AND wake_predecessor=?"))
                .bind::<IdentitySql,_>(id).bind::<Text,_>(predecessor).execute(connection).await?;
            Ok(())
        })
    }
    /// Claim eligible work under current owner/session authority before loading its body.
    pub async fn claim_conversation_input(
        &self,
        candidate: &ConversationInputCandidate,
        policy: crate::DirectoryPolicy,
    ) -> Result<Option<ClaimedConversationInput>, StoreError> {
        let id = EntityId::from_dto(EntityKind::ConversationOperation, &candidate.id)?;
        let agent = EntityId::from_dto(EntityKind::Agent, &candidate.agent_id)?;
        let conversation =
            EntityId::from_dto(EntityKind::Conversation, &candidate.conversation_id)?;
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let Some(actor) = queued_actor!(connection, dialect, id) else {
                diesel::sql_query(dialect.query("UPDATE conversation_inputs SET queue_state='ERROR',failure_cause='AUTHORIZATION_LOST',wake_predecessor=NULL WHERE id=? AND readiness_waiting=TRUE AND queue_state='PENDING'"))
                    .bind::<IdentitySql,_>(id).execute(connection).await?;
                return Ok(None);
            };
            let owner = waiting_owner!(connection, dialect, id, &actor, agent, now);
            if !super::authority::input_ready!(connection, dialect, owner.computer_id, Some(agent))
            {
                return Ok(None);
            };
            let current = conversation!(connection, dialect, conversation);
            if current.agent_id != agent {
                return Err(StoreError::NotFound);
            };
            let sql = match dialect {
                Dialect::Postgres => {
                    "SELECT accepted_at,queue_state,readiness_waiting,input_order,wake_predecessor,mac_execution_id FROM conversation_inputs WHERE id=? AND conversation_id=? FOR UPDATE"
                }
                Dialect::Sqlite => {
                    "SELECT accepted_at,queue_state,readiness_waiting,input_order,wake_predecessor,mac_execution_id FROM conversation_inputs WHERE id=? AND conversation_id=?"
                }
            };
            let Some(row) = diesel::sql_query(dialect.query(sql))
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(conversation)
                .get_result::<WaitingRow>(connection)
                .await
                .optional()?
            else {
                return Ok(None);
            };
            if row.queue_state != "PENDING" || !row.readiness_waiting {
                return Ok(None);
            };
            let independent = super::input_admissions::is_independent_admission!(
                connection,
                dialect,
                conversation,
                id
            );
            let order = row.input_order.ok_or(StoreError::Integrity)?;
            let epoch = if independent {
                OwnerInputEpoch::Independent
            } else {
                let earlier = diesel::sql_query(dialect.query(
                    "SELECT EXISTS(SELECT 1 FROM conversation_inputs
                     WHERE conversation_id=? AND queue_state='PENDING'
                       AND (input_order IS NULL OR input_order<?)) AS ready",
                ))
                .bind::<IdentitySql, _>(conversation)
                .bind::<BigInt, _>(order)
                .get_result::<super::authority::InputReadiness>(connection)
                .await?;
                if earlier.ready {
                    return Ok(None);
                }
                OwnerInputEpoch::Legacy
            };
            let now = crate::directory::database_now!(connection, dialect);
            // Ownership locks can wait beyond session expiry or rotation.
            // Qualify the current session again before loading original text.
            let Some(actor) = queued_actor!(connection, dialect, id) else {
                diesel::sql_query(dialect.query("UPDATE conversation_inputs SET queue_state='ERROR',failure_cause='AUTHORIZATION_LOST',wake_predecessor=NULL WHERE id=? AND readiness_waiting=TRUE AND queue_state='PENDING'"))
                    .bind::<IdentitySql,_>(id).execute(connection).await?;
                return Ok(None);
            };
            let owner = waiting_owner!(connection, dialect, id, &actor, agent, now);
            if !super::authority::input_ready!(connection, dialect, owner.computer_id, Some(agent))
            {
                return Ok(None);
            }
            if let Some(saved) = row.mac_execution_id
                && super::authority::online_mac_execution!(
                    connection,
                    dialect,
                    owner.computer_id,
                    agent,
                    now
                ) != Some(saved)
            {
                return Ok(None);
            }
            let started = std::time::Instant::now();
            let now = crate::directory::database_now!(connection, dialect);
            let expires = row
                .accepted_at
                .saturating_add(super::input_queue::INPUT_LIFETIME_MS);
            if expires <= now {
                return Ok(None);
            }
            let deadline = started + std::time::Duration::from_millis(expires.abs_diff(now));
            let claim = EntityId::generate(now)?;
            let ready_connection = if independent {
                diesel::sql_query(dialect.query(
                    "SELECT r.connection_id AS id FROM connector_connections r
                     JOIN control_instances ctl ON ctl.id=r.control_id
                     JOIN connector_sessions cs ON cs.id=r.session_id
                     JOIN current_connector_executions x ON x.execution_id=cs.execution_id AND x.computer_id=r.computer_id
                     JOIN conversations c ON c.id=?
                     JOIN conversation_inputs i ON i.id=? AND i.conversation_id=c.id
                     LEFT JOIN conversation_startups s ON s.operation_id=c.current_preparation_operation_id
                     LEFT JOIN chat_input_ready_preparations p
                       ON p.conversation_id=c.id AND p.operation_id=c.current_preparation_operation_id
                     LEFT JOIN project_instruction_evidence e ON e.operation_id=c.current_preparation_operation_id
                     LEFT JOIN agent_system_prompts prompt ON prompt.agent_id=c.agent_id
                     WHERE r.computer_id=? AND r.independent_input AND (r.local_agent_id IS NULL OR r.local_agent_id=?)
                       AND ctl.draining=FALSE AND ctl.expires_at>? AND r.expires_at>?
                       AND c.source_state='READY' AND (i.target_snapshot IS NULL OR i.target_snapshot=c.source_snapshot)
                       AND e.applied_snapshot=c.source_snapshot AND e.applied_native_session=c.native_session_id
                       AND e.owner_content=COALESCE(prompt.content,'')
                       AND ((p.connection_id=r.connection_id AND p.execution_id=x.execution_id)
                         OR (s.preparation_state='READY' AND s.ready_connection_id=r.connection_id AND s.execution_id=x.execution_id))
                       AND NOT EXISTS (SELECT 1 FROM chat_input_file_links f WHERE f.operation_id=i.id)",
                ))
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(owner.computer_id)
                .bind::<IdentitySql, _>(agent)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .get_result::<super::authority::LockedTeam>(connection)
                .await
                .optional()?
                .map(|row| row._id)
            } else {
                None
            };
            diesel::sql_query(dialect.query("UPDATE conversation_inputs SET readiness_waiting=FALSE,consumer_claim_id=?,consumer_expires_at=?,publication_ready_connection_id=? WHERE id=?"))
                .bind::<IdentitySql,_>(claim).bind::<BigInt,_>(policy.expiry(now,true)?.min(expires))
                .bind::<Nullable<IdentitySql>,_>(ready_connection).bind::<IdentitySql,_>(id).execute(connection).await?;
            let receipt =
                diesel::sql_query(dialect.query("SELECT * FROM conversation_inputs WHERE id=?"))
                    .bind::<IdentitySql, _>(id)
                    .get_result::<super::inputs::InputRow>(connection)
                    .await?
                    .receipt()?;
            Ok(Some(ClaimedConversationInput {
                deadline,
                agent_id: candidate.agent_id.clone(),
                receipt,
                claim_id: claim.to_dto(EntityKind::ConversationOperation),
                epoch,
                admission_order: order.try_into().map_err(|_| StoreError::Integrity)?,
            }))
        })
    }
    /// Observe retained work under its actual submitting session. Consumption
    /// ends this observation before a vanished binding could look like withdrawal.
    pub async fn queued_conversation_input_pending(
        &self,
        authority: &ConversationInputAuthority,
    ) -> Result<bool, StoreError> {
        operation!(self, |connection, dialect| {
            Ok(queued_owned_agent!(connection, dialect, authority).is_some())
        })
    }
    /// Observe an acknowledged forwarding attempt across Control stream replacement.
    /// The original current execution and owner claim still fence observation.
    pub async fn queued_execution_input_pending(
        &self,
        authority: &ConversationInputAuthority,
        execution: &str,
    ) -> Result<bool, StoreError> {
        let execution = EntityId::from_dto(EntityKind::Execution, execution)?;
        let input = EntityId::from_dto(EntityKind::ConversationOperation, &authority.input_id)?;
        let agent = EntityId::from_dto(EntityKind::Agent, &authority.agent_id)?;
        operation!(self, |connection, dialect| {
            let Some((owner, _)) = queued_owned_agent!(connection, dialect, authority) else {
                return Ok(false);
            };
            #[derive(diesel::QueryableByName)]
            struct PendingOnExecution {
                #[diesel(sql_type=Bool)]
                pending: bool,
            }
            let row = diesel::sql_query(dialect.query(
                "SELECT EXISTS(SELECT 1 FROM computers c
                 JOIN current_connector_executions b ON b.computer_id=c.id AND (b.local_agent_id IS NULL OR b.local_agent_id=?)
                 JOIN computer_executions e ON e.id=b.execution_id AND e.retired_at IS NULL
                 JOIN conversation_input_delivery d ON d.execution_id=e.id AND d.delivery_state='POSSIBLE'
                 WHERE c.id=? AND e.id=? AND d.operation_id=? AND (b.local_agent_id IS NOT NULL OR c.desired_state='RUNNING')) AS pending",
            ))
            .bind::<IdentitySql,_>(agent)
            .bind::<IdentitySql,_>(owner.computer_id).bind::<IdentitySql,_>(execution)
            .bind::<IdentitySql,_>(input).get_result::<PendingOnExecution>(connection).await?;
            Ok(row.pending)
        })
    }
    /// Stale workers cannot finalize or release a successor's ownership. Native uncertainty is never reclaimable.
    pub async fn release_conversation_input_claim(
        &self,
        conversation: &str,
        input: &str,
        claim: &str,
        failed: bool,
    ) -> Result<super::input_queue::ConversationInputQueueState, StoreError> {
        let conversation = EntityId::from_dto(EntityKind::Conversation, conversation)?;
        let input = EntityId::from_dto(EntityKind::ConversationOperation, input)?;
        let claim = EntityId::from_dto(EntityKind::ConversationOperation, claim)?;
        operation!(self, notify_after events, |connection, dialect| {
            let sql=match dialect {
                Dialect::Postgres=>"SELECT accepted_at,queue_state,consumer_expires_at,readiness_waiting,consumer_claim_id FROM conversation_inputs WHERE id=? AND conversation_id=? FOR UPDATE",
                Dialect::Sqlite=>"SELECT accepted_at,queue_state,consumer_expires_at,readiness_waiting,consumer_claim_id FROM conversation_inputs WHERE id=? AND conversation_id=?"
            };
            let locked=diesel::sql_query(dialect.query(sql)).bind::<IdentitySql,_>(input).bind::<IdentitySql,_>(conversation)
              .get_result::<super::input_queue::QueueRow>(connection).await.optional()?;
            let now=crate::directory::database_now!(connection,dialect);
            let Some(locked) = locked.filter(|row|
                row.consumer_claim_id == Some(claim)
                    && row.consumer_expires_at > now
                    && row.deadline() > now
            ) else {
                return Ok(super::input_queue::ConversationInputQueueState::Absent);
            };
            // Publication ownership persists to the original deadline even
            // when the short-lived dispatcher can no longer observe an ACK.
            let handoff = diesel::sql_query(dialect.query(
                "UPDATE conversation_inputs SET consumer_expires_at=?
                 WHERE id=? AND queue_state='PENDING' AND EXISTS (
                     SELECT 1 FROM conversation_input_text_grants g JOIN chat_input_admissions a
                       ON a.id=g.operation_id AND a.conversation_id=g.conversation_id
                     WHERE g.operation_id=conversation_inputs.id
                       AND g.publication_id=conversation_inputs.consumer_claim_id
                 )",
            ))
            .bind::<BigInt, _>(locked.deadline())
            .bind::<IdentitySql, _>(input)
            .execute(connection)
            .await?;
            if handoff == 1 {
                return Ok(super::input_queue::ConversationInputQueueState::Pending);
            }
            let changed = diesel::sql_query(dialect.query("UPDATE conversation_inputs SET readiness_waiting=CASE WHEN ?=FALSE AND NOT EXISTS(SELECT 1 FROM conversation_input_preparation p WHERE p.operation_id=conversation_inputs.id) AND NOT EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=conversation_inputs.id) THEN TRUE ELSE FALSE END,queue_state=CASE WHEN ?=TRUE OR EXISTS(SELECT 1 FROM conversation_input_preparation p WHERE p.operation_id=conversation_inputs.id) OR EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=conversation_inputs.id) THEN 'ERROR' ELSE 'PENDING' END,consumer_claim_id=NULL,consumer_expires_at=0 WHERE id=? AND conversation_id=? AND consumer_claim_id=? AND queue_state='PENDING'"))
                .bind::<Bool,_>(failed).bind::<Bool,_>(failed).bind::<IdentitySql,_>(input).bind::<IdentitySql,_>(conversation).bind::<IdentitySql,_>(claim).execute(connection).await?;
            if changed == 0 {
                return Ok(super::input_queue::ConversationInputQueueState::Absent);
            }
            let row = diesel::sql_query(dialect.query("SELECT accepted_at,queue_state,consumer_expires_at,readiness_waiting,consumer_claim_id FROM conversation_inputs WHERE id=?"))
                .bind::<IdentitySql,_>(input).get_result::<super::input_queue::QueueRow>(connection).await?;
            if row.queue_state=="ERROR" {
                diesel::sql_query(dialect.query(
                    "UPDATE conversation_inputs SET failure_cause=COALESCE(failure_cause,'PREPARATION_FAILED') WHERE id=?",
                )).bind::<IdentitySql,_>(input).execute(connection).await?;
                super::input_queue::close_failed_input!(connection,dialect,input,now);
                events.push(chapchoo_changes::Change::Conversation(conversation.to_dto(EntityKind::Conversation)));
            }
            row.state()
        })
    }
}
