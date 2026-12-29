//! Owner-scoped unread position and per-Agent notification preference.
use super::authority::{LockedTeam, product_owned_agent};
use super::*;
use diesel::sql_types::Bool;

#[derive(Debug)]
pub struct ReceiptPosition {
    pub receipt_id: String,
    pub order: i64,
}

#[derive(Debug)]
pub struct AgentNotificationState {
    pub agent_id: String,
    pub conversation_id: Option<String>,
    pub read_through: i64,
    pub first_unread: Option<ReceiptPosition>,
    pub unread_count: i64,
    pub muted: bool,
}

#[derive(Debug)]
pub struct NotificationStatePage {
    pub agents: Vec<AgentNotificationState>,
    pub next_agent_id: Option<String>,
    pub unread_total: i64,
}

#[derive(Debug)]
pub struct NotificationStateFilter<'a> {
    pub team_id: Option<&'a str>,
    pub agent_id: Option<&'a str>,
    pub after_agent_id: Option<&'a str>,
    pub limit: u32,
}

#[derive(Debug)]
pub struct ReadPositionAdvance<'a> {
    pub scope: ConversationMessageScope<'a>,
    pub through: Option<&'a ReceiptPosition>,
    pub visible: Option<(&'a ReceiptPosition, &'a ReceiptPosition)>,
}

#[derive(diesel::QueryableByName)]
struct StateRow {
    #[diesel(sql_type = Nullable<IdentitySql>)]
    agent_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    conversation_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<BigInt>)]
    read_through: Option<i64>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    first_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<BigInt>)]
    first_order: Option<i64>,
    #[diesel(sql_type = Nullable<BigInt>)]
    unread_count: Option<i64>,
    #[diesel(sql_type = Nullable<Bool>)]
    muted: Option<bool>,
    #[diesel(sql_type = BigInt)]
    unread_total: i64,
}

impl StateRow {
    fn into_agent(self) -> Result<AgentNotificationState, StoreError> {
        let first_unread = match (self.first_id, self.first_order) {
            (Some(id), Some(order)) => Some(ReceiptPosition {
                receipt_id: id.to_dto(EntityKind::ConversationMessage),
                order,
            }),
            (None, None) => None,
            _ => return Err(StoreError::Integrity),
        };
        Ok(AgentNotificationState {
            agent_id: self
                .agent_id
                .ok_or(StoreError::Integrity)?
                .to_dto(EntityKind::Agent),
            conversation_id: self
                .conversation_id
                .map(|id| id.to_dto(EntityKind::Conversation)),
            read_through: self.read_through.ok_or(StoreError::Integrity)?,
            first_unread,
            unread_count: self.unread_count.ok_or(StoreError::Integrity)?,
            muted: self.muted.ok_or(StoreError::Integrity)?,
        })
    }
}

// Totals and anchors share a statement snapshot, including on an empty page.
const SUMMARY_SQL: &str = "WITH args AS (
    SELECT ? AS owner_id, ? AS team_id, ? AS agent_id, ? AS after_id, ? AS local_owner
), scopes AS (
    SELECT a.id AS agent_id, c.conversation_id,
           COALESCE(r.receipt_order,0) AS read_through,
           (mu.agent_id IS NOT NULL) AS muted
    FROM args
    JOIN agents a ON a.owner_user_id=args.owner_id
    JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
    JOIN teams t ON t.id=a.team_id AND t.deletion_requested_at IS NULL
    JOIN computers co ON co.id=a.computer_id AND co.desired_state<>'DELETING'
    LEFT JOIN agent_conversations c ON c.agent_id=a.id
    LEFT JOIN conversation_read_positions r
        ON r.conversation_id=c.conversation_id AND r.owner_user_id=a.owner_user_id
    LEFT JOIN agent_notification_mutes mu ON mu.agent_id=a.id AND mu.owner_user_id=a.owner_user_id
    WHERE (args.team_id IS NULL OR a.team_id=args.team_id)
      AND (args.agent_id IS NULL OR a.id=args.agent_id)
      AND NOT EXISTS (SELECT 1 FROM mac_agent_workspaces w WHERE w.agent_id=a.id AND w.state<>'READY')
      AND (NOT args.local_owner OR EXISTS (
          SELECT 1 FROM standalone_agent_workspaces w WHERE w.agent_id=a.id AND w.state='READY'
      ))
), counts AS (
    SELECT s.*, (SELECT COUNT(*) FROM conversation_messages b
        WHERE b.conversation_id=s.conversation_id AND b.role='AGENT' AND b.receipt_order>s.read_through
    ) AS unread_count
    FROM scopes s
), totals AS (
    SELECT CAST(COALESCE(SUM(unread_count),0) AS BIGINT) AS unread_total FROM counts
), selected AS (
    SELECT c.* FROM counts c CROSS JOIN args
    WHERE args.after_id IS NULL OR c.agent_id>args.after_id
    ORDER BY c.agent_id LIMIT ?
)
SELECT s.*, first_message.id AS first_id, first_message.receipt_order AS first_order, totals.unread_total
FROM totals LEFT JOIN selected s ON TRUE
LEFT JOIN conversation_messages first_message ON first_message.id=(
    SELECT b.id FROM conversation_messages b
    WHERE b.conversation_id=s.conversation_id AND b.role='AGENT' AND b.receipt_order>s.read_through
    ORDER BY b.receipt_order LIMIT 1
)
ORDER BY s.agent_id";

macro_rules! read_rows {
    ($dialect:expr, $user:expr, $team:expr, $agent:expr, $after:expr, $local:expr, $limit:expr) => {
        diesel::sql_query($dialect.query(SUMMARY_SQL))
            .bind::<IdentitySql, _>($user)
            .bind::<Nullable<IdentitySql>, _>($team)
            .bind::<Nullable<IdentitySql>, _>($agent)
            .bind::<Nullable<IdentitySql>, _>($after)
            .bind::<Bool, _>($local)
            .bind::<BigInt, _>($limit)
    };
}

macro_rules! scope_owner {
    ($store:expr, $connection:expr, $dialect:expr, $actor:expr, $agent:expr, $now:expr) => {{
        let owner = product_owned_agent!($store, $connection, $dialect, $actor, $agent, $now);
        if owner.desired_state == "DELETING" {
            return Err(StoreError::NotFound);
        }
        diesel::sql_query($dialect.query("SELECT owner_user_id AS id FROM agents WHERE id=?"))
            .bind::<IdentitySql, _>($agent)
            .get_result::<LockedTeam>($connection)
            .await?
            ._id
    }};
}

macro_rules! checked_receipt {
    ($connection:expr, $dialect:expr, $conversation:expr, $receipt:expr) => {{
        let id = EntityId::from_dto(EntityKind::ConversationMessage, &$receipt.receipt_id)?;
        diesel::sql_query($dialect.query(
            "SELECT id FROM conversation_chat_history WHERE conversation_id=? AND id=? AND receipt_order=?",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<IdentitySql, _>(id)
        .bind::<BigInt, _>($receipt.order)
        .get_result::<LockedTeam>($connection)
        .await
        .optional()?
        .ok_or(StoreError::NotFound)?;
    }};
}

impl Store {
    pub async fn notification_state(
        &self,
        actor: crate::OwnerAdmission<'_>,
        filter: NotificationStateFilter<'_>,
        now: i64,
    ) -> Result<NotificationStatePage, StoreError> {
        let team = filter
            .team_id
            .map(|id| EntityId::from_dto(EntityKind::Team, id))
            .transpose()?;
        let agent = filter
            .agent_id
            .map(|id| EntityId::from_dto(EntityKind::Agent, id))
            .transpose()?;
        let after = filter
            .after_agent_id
            .map(|id| EntityId::from_dto(EntityKind::Agent, id))
            .transpose()?;
        let limit = match filter.limit {
            0 => 50,
            1..=100 => usize::try_from(filter.limit).map_err(|_| StoreError::InvalidInput)?,
            _ => return Err(StoreError::InvalidInput),
        };
        let query_limit = i64::try_from(limit).map_err(|_| StoreError::InvalidInput)? + 1;
        if agent.is_some() && after.is_some() {
            return Err(StoreError::InvalidInput);
        }
        let local = matches!(actor, crate::OwnerAdmission::Local(_));
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let user = EntityId::from_dto(EntityKind::User, &user)?;
            let mut rows = read_rows!(dialect, user, team, agent, after, local, query_limit)
                .load::<StateRow>(connection)
                .await?;
            let unread_total = rows
                .as_slice()
                .first()
                .ok_or(StoreError::Integrity)?
                .unread_total;
            if agent.is_some() && rows[0].agent_id.is_none() {
                return Err(StoreError::NotFound);
            }
            let next_agent_id = if rows.len() > limit {
                rows.truncate(limit);
                rows.last()
                    .and_then(|row| row.agent_id)
                    .map(|id| id.to_dto(EntityKind::Agent))
            } else {
                None
            };
            let agents = rows
                .into_iter()
                .filter(|row| row.agent_id.is_some())
                .map(StateRow::into_agent)
                .collect::<Result<_, _>>()?;
            Ok(NotificationStatePage {
                agents,
                unread_total,
                next_agent_id,
            })
        })
    }

    pub async fn advance_read_position(
        &self,
        actor: crate::OwnerAdmission<'_>,
        request: ReadPositionAdvance<'_>,
        now: i64,
    ) -> Result<AgentNotificationState, StoreError> {
        if (request.through.is_none() && request.visible.is_none())
            || request.through.is_some_and(|p| p.order <= 0)
            || request
                .visible
                .is_some_and(|(first, last)| first.order <= 0 || last.order < first.order)
        {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, request.scope.agent_id)?;
        let conversation =
            EntityId::from_dto(EntityKind::Conversation, request.scope.conversation_id)?;
        let local = matches!(actor, crate::OwnerAdmission::Local(_));
        operation!(self, notify_after events, |connection, dialect| {
            let user = scope_owner!(self, connection, dialect, actor, agent, now);
            diesel::sql_query(dialect.query(
                "SELECT conversation_id AS id FROM agent_conversations WHERE agent_id=? AND conversation_id=?",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(conversation)
            .get_result::<LockedTeam>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            if let Some((first, last)) = request.visible {
                checked_receipt!(connection, dialect, conversation, first);
                checked_receipt!(connection, dialect, conversation, last);
                diesel::sql_query(dialect.query(
                    "DELETE FROM notification_deliveries
                     WHERE conversation_id=? AND NOT handing_off AND due_at>?
                       AND registration_id IN (SELECT id FROM notification_registrations WHERE owner_user_id=?)
                       AND message_id IN (
                         SELECT id FROM conversation_messages
                         WHERE conversation_id=? AND receipt_order BETWEEN ? AND ?
                       )"
                ))
                .bind::<IdentitySql, _>(conversation)
                .bind::<BigInt, _>(crate::directory::database_now!(connection, dialect))
                .bind::<IdentitySql, _>(user)
                .bind::<IdentitySql, _>(conversation)
                .bind::<BigInt, _>(first.order)
                .bind::<BigInt, _>(last.order)
                .execute(connection).await?;
            }
            if let Some(through) = request.through {
                checked_receipt!(connection, dialect, conversation, through);
                let changed = diesel::sql_query(dialect.query(
                    "INSERT INTO conversation_read_positions(owner_user_id,conversation_id,receipt_order)
                     VALUES(?,?,?) ON CONFLICT(conversation_id,owner_user_id) DO UPDATE
                     SET receipt_order=excluded.receipt_order
                     WHERE conversation_read_positions.receipt_order<excluded.receipt_order",
                ))
                .bind::<IdentitySql, _>(user)
                .bind::<IdentitySql, _>(conversation)
                .bind::<BigInt, _>(through.order)
                .execute(connection)
                .await?;
                if changed != 0 {
                    events.push(chapchoo_changes::Change::Conversation(request.scope.conversation_id.to_owned()));
                }
            }
            read_rows!(dialect, user, None::<EntityId>, Some(agent), None::<EntityId>, local, 1_i64)
                .get_result::<StateRow>(connection).await?.into_agent()
        })
    }

    pub async fn set_agent_mute(
        &self,
        actor: crate::OwnerAdmission<'_>,
        agent_id: &str,
        muted: bool,
        now: i64,
    ) -> Result<AgentNotificationState, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let local = matches!(actor, crate::OwnerAdmission::Local(_));
        operation!(self, notify_after events, |connection, dialect| {
            let user = scope_owner!(self, connection, dialect, actor, agent, now);
            let query = if muted {
                "INSERT INTO agent_notification_mutes(agent_id,owner_user_id) VALUES(?,?)
                 ON CONFLICT(agent_id,owner_user_id) DO NOTHING"
            } else {
                "DELETE FROM agent_notification_mutes WHERE agent_id=? AND owner_user_id=?"
            };
            let changed = diesel::sql_query(dialect.query(query))
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(user)
                .execute(connection)
                .await?;
            if changed != 0 {
                if muted {
                    diesel::sql_query(dialect.query(
                        "DELETE FROM notification_deliveries WHERE NOT handing_off
                         AND conversation_id IN (SELECT id FROM conversations WHERE agent_id=?)
                         AND registration_id IN (SELECT id FROM notification_registrations WHERE owner_user_id=?)"
                    ))
                    .bind::<IdentitySql, _>(agent).bind::<IdentitySql, _>(user)
                    .execute(connection).await?;
                }
                events.push(chapchoo_changes::Change::Agent(agent_id.to_owned()));
            }
            read_rows!(dialect, user, None::<EntityId>, Some(agent), None::<EntityId>, local, 1_i64)
                .get_result::<StateRow>(connection).await?.into_agent()
        })
    }
}
