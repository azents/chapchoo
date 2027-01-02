//! Owner entry points for private Task work sessions.

use super::*;
use chapchoo_persistence::{
    ConversationAnswer, OwnerAdmission, TaskOwnerScope, WorkApprovalPage, WorkApprovalQuery,
    WorkCoordinationEvent, WorkInstructionDraft, WorkRequestOwnerScope, WorkSessionOverview,
    WorkTimelineField, WorkTimelinePage, WorkTimelineRead,
};

impl ComputersService {
    pub async fn list_owner_work_sessions(
        &self,
        actor: OwnerAdmission<'_>,
        scope: &TaskOwnerScope<'_>,
        before: Option<&str>,
        limit: i64,
        clock: AcceptanceTime,
    ) -> Result<(Vec<WorkSessionOverview>, u32), ServiceError> {
        Ok(self
            .store
            .list_owner_work_sessions(actor, scope, before, limit, clock.now()?)
            .await?)
    }

    pub async fn owner_work_session(
        &self,
        actor: OwnerAdmission<'_>,
        scope: &TaskOwnerScope<'_>,
        session: &str,
        clock: AcceptanceTime,
    ) -> Result<WorkSessionOverview, ServiceError> {
        Ok(self
            .store
            .owner_work_session(actor, scope, session, clock.now()?)
            .await?)
    }

    pub async fn owner_work_coordination(
        &self,
        actor: OwnerAdmission<'_>,
        scope: &TaskOwnerScope<'_>,
        before: Option<&str>,
        limit: i64,
        clock: AcceptanceTime,
    ) -> Result<Vec<WorkCoordinationEvent>, ServiceError> {
        Ok(self
            .store
            .owner_work_coordination(actor, scope, before, limit, clock.now()?)
            .await?)
    }

    pub async fn owner_work_session_timeline(
        &self,
        actor: OwnerAdmission<'_>,
        read: &WorkTimelineRead<'_>,
        clock: AcceptanceTime,
    ) -> Result<WorkTimelinePage, ServiceError> {
        Ok(self
            .store
            .work_session_timeline(actor, read, clock.now()?)
            .await?)
    }

    pub async fn owner_work_session_field(
        &self,
        actor: OwnerAdmission<'_>,
        read: &WorkTimelineRead<'_>,
        ordinal: i64,
        field: &str,
        offset: u32,
        clock: AcceptanceTime,
    ) -> Result<WorkTimelineField, ServiceError> {
        Ok(self
            .store
            .work_session_timeline_field(actor, read, ordinal, field, offset, clock.now()?)
            .await?)
    }

    pub async fn owner_work_instruction(
        &self,
        actor: OwnerAdmission<'_>,
        draft: &WorkInstructionDraft<'_>,
        clock: AcceptanceTime,
    ) -> Result<String, ServiceError> {
        Ok(self
            .store
            .accept_owner_work_instruction(actor, draft, clock.now()?)
            .await?)
    }

    pub async fn stop_owner_work_session(
        &self,
        actor: OwnerAdmission<'_>,
        scope: TaskOwnerScope<'_>,
        session: &str,
        generation: Option<&str>,
        clock: AcceptanceTime,
    ) -> Result<(), ServiceError> {
        let now = clock.now()?;
        if let Some(generation) = generation {
            self.store
                .request_work_session_stop(actor, scope, session, generation, now)
                .await?;
        } else {
            self.store
                .stop_queued_work_session(actor, scope, session, now)
                .await?;
        }
        Ok(())
    }

    pub async fn owner_work_limit(
        &self,
        actor: OwnerAdmission<'_>,
        agent: &str,
        clock: AcceptanceTime,
    ) -> Result<(u32, bool), ServiceError> {
        let setting = self
            .store
            .work_session_limit_override(actor, agent, clock.now()?)
            .await?;
        Ok((
            setting.unwrap_or(chapchoo_persistence::DEFAULT_WORK_SESSION_LIMIT),
            setting.is_none(),
        ))
    }

    pub async fn set_owner_work_limit(
        &self,
        actor: OwnerAdmission<'_>,
        agent: &str,
        limit: Option<u32>,
        clock: AcceptanceTime,
    ) -> Result<(u32, bool), ServiceError> {
        self.store
            .set_work_session_limit(actor, agent, limit, clock.now()?)
            .await?;
        Ok((
            limit.unwrap_or(chapchoo_persistence::DEFAULT_WORK_SESSION_LIMIT),
            limit.is_none(),
        ))
    }

    pub async fn owner_work_requests(
        &self,
        actor: OwnerAdmission<'_>,
        agent: &str,
        query: WorkApprovalQuery<'_>,
        clock: AcceptanceTime,
    ) -> Result<WorkApprovalPage, ServiceError> {
        Ok(self
            .store
            .list_owner_work_requests(actor, agent, query, clock.now()?)
            .await?)
    }

    pub async fn answer_owner_work_request(
        &self,
        actor: OwnerAdmission<'_>,
        scope: &WorkRequestOwnerScope<'_>,
        answer: ConversationAnswer,
        clock: AcceptanceTime,
    ) -> Result<(), ServiceError> {
        crate::ConversationService::new(self.store.clone())
            .accept_work_answer(actor, scope, answer, clock.now()?)
            .await
    }
}
