use super::{input_work::InputWork, *};
use chapchoo_crypto::SecretDigest;
use chapchoo_persistence::{
    AcceptConversationStop, ConversationStopAdmission, ConversationStopReceipt,
    ConversationWorkTarget, LocalOwner, OwnerAdmission,
};
use std::{future::Future, pin::Pin, sync::Arc};
pub struct AcceptedConversationStop {
    actor: StopActor,
    pub agent_id: String,
    pub receipt: ConversationStopReceipt,
}
impl AcceptedConversationStop {
    pub fn admission(&self) -> OwnerAdmission<'_> {
        self.actor.admission()
    }
}
enum StopActor {
    Session(SecretDigest),
    Local(LocalOwner),
}
impl StopActor {
    fn admission(&self) -> OwnerAdmission<'_> {
        match self {
            Self::Session(actor) => actor.into(),
            Self::Local(owner) => owner.into(),
        }
    }
}
pub type ConversationStopFuture =
    Pin<Box<dyn Future<Output = Result<(), ServiceError>> + Send + 'static>>;
pub trait ConversationStopProcessor: Send + Sync {
    fn stop(&self, stop: AcceptedConversationStop) -> ConversationStopFuture;
}
#[derive(Clone)]
pub struct ConversationStopService {
    store: Store,
    processor: Arc<dyn ConversationStopProcessor>,
    work: Arc<InputWork>,
}
impl fmt::Debug for ConversationStopService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConversationStopService([REDACTED])")
    }
}
impl fmt::Debug for AcceptedConversationStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AcceptedConversationStop([REDACTED])")
    }
}
impl ConversationStopService {
    pub fn new(
        store: Store,
        processor: Arc<dyn ConversationStopProcessor>,
    ) -> Result<Self, ServiceError> {
        Ok(Self {
            store,
            processor,
            work: Arc::new(InputWork::new(16)?),
        })
    }
    pub async fn accept(
        &self,
        actor: SecretDigest,
        agent_id: String,
        conversation_id: String,
        request_id: String,
        target: ConversationWorkTarget,
        clock: crate::AcceptanceTime,
    ) -> Result<ConversationStopReceipt, ServiceError> {
        self.accept_for(
            StopActor::Session(actor),
            agent_id,
            request_id,
            Some((conversation_id, target)),
            clock,
        )
        .await?
        .ok_or_else(|| ServiceError::domain(crate::DomainReason::InvalidInput))
    }
    pub async fn accept_local(
        &self,
        owner: LocalOwner,
        agent_id: String,
        conversation_id: String,
        request_id: String,
        target: ConversationWorkTarget,
        clock: crate::AcceptanceTime,
    ) -> Result<ConversationStopReceipt, ServiceError> {
        self.accept_for(
            StopActor::Local(owner),
            agent_id,
            request_id,
            Some((conversation_id, target)),
            clock,
        )
        .await?
        .ok_or_else(|| ServiceError::domain(crate::DomainReason::InvalidInput))
    }
    pub async fn accept_all(
        &self,
        actor: SecretDigest,
        agent_id: String,
        request_id: String,
        clock: crate::AcceptanceTime,
    ) -> Result<Option<ConversationStopReceipt>, ServiceError> {
        self.accept_for(StopActor::Session(actor), agent_id, request_id, None, clock)
            .await
    }
    pub async fn accept_local_all(
        &self,
        owner: LocalOwner,
        agent_id: String,
        request_id: String,
        clock: crate::AcceptanceTime,
    ) -> Result<Option<ConversationStopReceipt>, ServiceError> {
        self.accept_for(StopActor::Local(owner), agent_id, request_id, None, clock)
            .await
    }
    async fn accept_for(
        &self,
        actor: StopActor,
        agent_id: String,
        request_id: String,
        main: Option<(String, ConversationWorkTarget)>,
        clock: crate::AcceptanceTime,
    ) -> Result<Option<ConversationStopReceipt>, ServiceError> {
        let store = self.store.clone();
        let processor = self.processor.clone();
        self.work
            .run(1, move |owner, sender| async move {
                let result: Result<Option<ConversationStopAdmission>, ServiceError> = async {
                    let now = clock.now()?;
                    match main {
                        Some((conversation_id, target)) => Ok(Some(
                            store
                                .accept_conversation_stop(
                                    actor.admission(),
                                    &AcceptConversationStop {
                                        agent_id: &agent_id,
                                        conversation_id: &conversation_id,
                                        request_id: &request_id,
                                        target: &target,
                                    },
                                    now,
                                )
                                .await?,
                        )),
                        None => Ok(store
                            .accept_agent_all_work_stop(
                                actor.admission(),
                                &agent_id,
                                &request_id,
                                now,
                            )
                            .await?),
                    }
                }
                .await;
                let accepted = match result {
                    Ok(Some(accepted)) => accepted,
                    Ok(None) => {
                        let _ = sender.send(Ok(None));
                        return Ok(());
                    }
                    Err(error) => {
                        return match sender.send(Err(error)) {
                            Err(Err(error)) => Err(error),
                            _ => Ok(()),
                        };
                    }
                };
                let receipt = match accepted {
                    ConversationStopAdmission::Existing(receipt) => {
                        let _ = sender.send(Ok(Some(receipt)));
                        return Ok(());
                    }
                    ConversationStopAdmission::Accepted(receipt) => receipt,
                };
                owner.mark(&receipt.id);
                let _ = sender.send(Ok(Some(receipt.clone())));
                processor
                    .stop(AcceptedConversationStop {
                        actor,
                        agent_id,
                        receipt,
                    })
                    .await
            })
            .await
    }
    pub async fn current<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent: &str,
        conversation: &str,
        request: &str,
        clock: crate::AcceptanceTime,
    ) -> Result<Option<ConversationStopReceipt>, ServiceError> {
        self.work.reap();
        Ok(self
            .store
            .conversation_stop(actor, agent, conversation, request, clock.now()?)
            .await?)
    }
    pub fn close(&self) {
        self.work.close();
    }
    pub async fn finish(&self) -> Result<(), ServiceError> {
        self.work.finish().await
    }
}
