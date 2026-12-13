//! Translate internal routing hints to current, authorized Agent scopes.
use crate::{
    Store, StoreError,
    entity_id::{EntityId, EntityKind, IdentitySql},
    models::admit_owner,
    store::operation,
};
use chapchoo_changes::Change;
use diesel_async::RunQueryDsl;

#[derive(diesel::QueryableByName)]
struct Visible {
    #[diesel(sql_type = IdentitySql)]
    agent_id: EntityId,
}

impl Store {
    pub async fn visible_agents<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        change: &Change,
        now: i64,
    ) -> Result<Vec<String>, StoreError> {
        let actor = actor.into();
        let (predicate, target) = match change {
            Change::Conversation(id) => (
                "a.id IN (SELECT agent_id FROM conversations WHERE id=?)",
                EntityId::from_dto(EntityKind::Conversation, id)?,
            ),
            Change::Agent(id) => ("a.id=?", EntityId::from_dto(EntityKind::Agent, id)?),
            Change::Connector(id) => (
                "a.computer_id IN (SELECT computer_id FROM connector_sessions WHERE id=?)",
                EntityId::from_dto(EntityKind::ConnectorSession, id)?,
            ),
            Change::Computer(id) => (
                "a.computer_id=?",
                EntityId::from_dto(EntityKind::Computer, id)?,
            ),
            _ => return Err(StoreError::InvalidInput),
        };
        operation!(self, |connection, dialect| {
            let user_id = admit_owner!(self, connection, dialect, actor, now);
            let sql = format!("SELECT a.id AS agent_id FROM agents a
                JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
                JOIN teams t ON t.id=a.team_id AND t.deletion_requested_at IS NULL
                WHERE a.owner_user_id=? AND {predicate}
                AND NOT EXISTS (SELECT 1 FROM mac_agent_workspaces w WHERE w.agent_id=a.id AND w.state<>'READY')
                ORDER BY a.id LIMIT 257");
            let rows = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user_id)?)
                .bind::<IdentitySql, _>(target)
                .load::<Visible>(connection)
                .await?;
            // Failing the stream forces full authorized reconciliation rather
            // than silently omitting any Agents on a shared Computer.
            if rows.len() > 256 {
                return Err(StoreError::Integrity);
            }
            Ok(rows
                .into_iter()
                .map(|row| row.agent_id.to_dto(EntityKind::Agent))
                .collect())
        })
    }
}
