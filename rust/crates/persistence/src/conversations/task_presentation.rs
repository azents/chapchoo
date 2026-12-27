//! Ordered owner task pages using the same calendar projection as task activity.

use super::{
    authority::product_owned_agent,
    task_activity::{Move, Schedule},
    tasks::{
        AgentTaskPage, AgentTaskState, AgentTaskSummary, MAX_PAGE_SIZE, SUMMARY_COLUMNS, SummaryRow,
    },
    *,
};
use crate::OwnerAdmission;
use diesel::{QueryableByName, sql_types::Bool};
use std::collections::BTreeMap;

#[derive(diesel::QueryableByName)]
struct OwnerRow {
    #[diesel(embed)]
    task: SummaryRow,
    #[diesel(sql_type=Bool)]
    running: bool,
}

#[derive(diesel::QueryableByName)]
struct OwnedSchedule {
    #[diesel(sql_type=IdentitySql)]
    task_id: EntityId,
    #[diesel(embed)]
    schedule: Schedule,
}

type Order = (u8, i64, String);

fn sort_key(task: &AgentTaskSummary) -> Order {
    let recent = task.changed_at_ms.saturating_neg();
    let (group, time) = match task.state {
        AgentTaskState::Completed => (
            4,
            task.completed_at_ms
                .unwrap_or(task.changed_at_ms)
                .saturating_neg(),
        ),
        AgentTaskState::Paused { .. } => (3, recent),
        AgentTaskState::Active if task.running == Some(true) => (0, recent),
        AgentTaskState::Active => task.next_at_ms.map_or((2, recent), |next| (1, next)),
    };
    (group, time, task.id.clone())
}

fn parse_cursor(cursor: &str) -> Result<Order, StoreError> {
    let mut parts = cursor.splitn(3, ':');
    let group = parts
        .next()
        .and_then(|p| p.parse::<u8>().ok())
        .filter(|g| *g <= 4);
    let time = parts.next().and_then(|p| p.parse::<i64>().ok());
    let id = parts.next();
    match (group, time, id) {
        (Some(group), Some(time), Some(id)) => {
            EntityId::from_dto(EntityKind::AgentTask, id)?;
            Ok((group, time, id.to_owned()))
        }
        _ => Err(StoreError::InvalidInput),
    }
}

impl Store {
    pub(super) async fn owner_agent_task_page(
        &self,
        actor: OwnerAdmission<'_>,
        agent_id: &str,
        before: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<AgentTaskPage, StoreError> {
        if !(1..=MAX_PAGE_SIZE).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        let limit = usize::try_from(limit).map_err(|_| StoreError::InvalidInput)?;
        let cursor = before.map(parse_cursor).transpose()?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        operation!(self, |connection, dialect| {
            let context = product_owned_agent!(self, connection, dialect, actor, agent, now);
            if context.desired_state == "DELETING" {
                return Err(StoreError::NotFound);
            }
            let mut open_count = 0u32;
            let mut completed_count = 0u32;
            let mut page = BTreeMap::<Order, AgentTaskSummary>::new();
            let mut after = None;
            loop {
                let rows = diesel::sql_query(dialect.query(&format!(
                    "SELECT {SUMMARY_COLUMNS},EXISTS(
                         SELECT 1 FROM agent_task_runs r
                         JOIN agent_task_dispatch_runs x ON x.run_id=r.id AND x.current=TRUE
                         JOIN agent_task_dispatches d ON d.id=x.dispatch_id AND d.accepted_work IS NOT NULL AND d.ended_at IS NULL
                         WHERE r.task_id=agent_tasks.id AND r.finished_at IS NULL AND r.connection_wait_started_at IS NULL
                     ) AS running FROM agent_tasks
                     WHERE agent_id=? AND (? IS NULL OR id>?) ORDER BY id LIMIT 100"
                )))
                .bind::<IdentitySql,_>(agent)
                .bind::<Nullable<IdentitySql>,_>(after)
                .bind::<Nullable<IdentitySql>,_>(after)
                .load::<OwnerRow>(connection).await?;
                let (Some(first), Some(last)) = (rows.as_slice().first(), rows.as_slice().last())
                else {
                    break;
                };
                let mut moved = BTreeMap::<EntityId, Vec<Move>>::new();
                for movement in diesel::sql_query(dialect.query(
                    "SELECT m.schedule_id,m.original_at,m.moved_at,m.consumed
                     FROM agent_task_occurrence_moves m JOIN agent_task_schedules s ON s.id=m.schedule_id
                     JOIN agent_tasks t ON t.id=s.task_id
                     WHERE t.agent_id=? AND t.id BETWEEN ? AND ? AND t.state='ACTIVE' AND m.is_current=TRUE
                     ORDER BY m.original_at"
                )).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(first.task.id)
                  .bind::<IdentitySql,_>(last.task.id).load::<Move>(connection).await? {
                    moved.entry(movement.schedule_id).or_default().push(movement);
                }
                let mut next = BTreeMap::<EntityId, i64>::new();
                for item in diesel::sql_query(dialect.query(
                    "SELECT s.task_id,s.id,s.definition,s.next_at,s.pending_at,s.calendar_problem
                     FROM agent_task_schedules s JOIN agent_tasks t ON t.id=s.task_id
                     WHERE t.agent_id=? AND t.id BETWEEN ? AND ? AND t.state='ACTIVE'
                       AND (s.next_at IS NOT NULL OR EXISTS (
                         SELECT 1 FROM agent_task_occurrence_moves m WHERE m.schedule_id=s.id
                         AND m.is_current=TRUE AND m.consumed=FALSE))",
                ))
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(first.task.id)
                .bind::<IdentitySql, _>(last.task.id)
                .load::<OwnedSchedule>(connection)
                .await?
                {
                    let moves = moved.get(&item.schedule.id).map_or(&[][..], Vec::as_slice);
                    if let Some(at) = item.schedule.presentation(moves)?.next_at {
                        next.entry(item.task_id)
                            .and_modify(|value| *value = (*value).min(at))
                            .or_insert(at);
                    }
                }
                after = Some(last.task.id);
                for row in rows {
                    let next_at = next.remove(&row.task.id);
                    let mut task = row.task.into_summary()?;
                    task.running = Some(row.running);
                    task.next_at_ms = next_at;
                    if task.state == AgentTaskState::Completed {
                        completed_count = completed_count.saturating_add(1);
                    } else {
                        open_count = open_count.saturating_add(1);
                    }
                    let key = sort_key(&task);
                    if cursor.as_ref().is_none_or(|cursor| &key > cursor) {
                        page.insert(key, task);
                        if page.len() > limit + 1 {
                            page.pop_last();
                        }
                    }
                }
            }
            let next_cursor = if page.len() > limit {
                page.pop_last();
                page.last_key_value()
                    .map(|((group, time, id), _)| format!("{group}:{time}:{id}"))
            } else {
                None
            };
            Ok(AgentTaskPage {
                tasks: page.into_values().collect(),
                next_cursor,
                open_count: Some(open_count),
                completed_count: Some(completed_count),
            })
        })
    }
}
