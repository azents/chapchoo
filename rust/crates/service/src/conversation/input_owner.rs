//! Short product acceptance and process-owned input processing are separate lifetimes.
use super::{input_work::InputWork, *};
use crate::{AcceptanceTime, AttachmentRetryVerificationError, AttachmentRetryVerifier};
use chapchoo_crypto::SecretDigest;
use chapchoo_domain::ConversationTarget;
use chapchoo_persistence::{
    AcceptConversationInput, AttachmentRetryDisposition, BlobOverrides, ConversationInputAdmission,
    ConversationInputReceipt, IndependentInputParent, InputAdmissionPolicy, OwnerInputEpoch,
    RetryConversationInput,
};
use std::{future::Future, pin::Pin, sync::Arc};

#[derive(Clone)]
pub struct ConversationInputAcceptance {
    pub id: String,
    pub conversation_id: String,
    pub request_id: String,
    pub target: ConversationTarget,
    pub accepted_at: i64,
    pub expires_at: Option<i64>,
    pub lineage_id: Option<String>,
}
impl From<&ConversationInputReceipt> for ConversationInputAcceptance {
    fn from(receipt: &ConversationInputReceipt) -> Self {
        Self {
            id: receipt.id.clone(),
            conversation_id: receipt.conversation_id.clone(),
            request_id: receipt.request_id.clone(),
            target: receipt.target.clone(),
            accepted_at: receipt.accepted_at,
            expires_at: receipt.lineage_id.as_ref().map(|_| receipt.expires_at()),
            lineage_id: receipt.lineage_id.clone(),
        }
    }
}
impl From<chapchoo_persistence::ConversationInputReference> for ConversationInputAcceptance {
    fn from(receipt: chapchoo_persistence::ConversationInputReference) -> Self {
        Self {
            id: receipt.id,
            conversation_id: receipt.conversation_id,
            request_id: receipt.request_id,
            target: receipt.target,
            accepted_at: receipt.accepted_at,
            expires_at: None,
            lineage_id: None,
        }
    }
}
pub struct AcceptedConversationInput {
    pub deadline: tokio::time::Instant,
    pub(super) _payload: tokio::sync::OwnedSemaphorePermit,
    pub agent_id: String,
    pub receipt: ConversationInputReceipt,
    pub claim_id: String,
    pub epoch: chapchoo_persistence::OwnerInputEpoch,
    pub admission_order: u64,
}
impl AcceptedConversationInput {
    pub fn authority(&self) -> chapchoo_persistence::ConversationInputAuthority {
        chapchoo_persistence::ConversationInputAuthority {
            agent_id: self.agent_id.clone(),
            conversation_id: self.receipt.conversation_id.clone(),
            input_id: self.receipt.id.clone(),
            claim_id: self.claim_id.clone(),
        }
    }
}
enum Submission {
    New(SecretDigest, AcceptConversationInput),
    Local(
        chapchoo_persistence::LocalOwner,
        AcceptConversationInput,
        Vec<String>,
    ),
    Attached(SecretDigest, AcceptConversationInput, Vec<String>),
    Retry(SecretDigest, RetryConversationInput),
    LocalRetry(chapchoo_persistence::LocalOwner, RetryConversationInput),
    Independent(
        InputSubmitter,
        AcceptConversationInput,
        Vec<String>,
        Option<IndependentInputParent>,
    ),
}

#[derive(Debug)]
pub enum InputSubmitter {
    Session(SecretDigest),
    Local(chapchoo_persistence::LocalOwner),
}
impl InputSubmitter {
    fn admission(&self) -> chapchoo_persistence::OwnerAdmission<'_> {
        match self {
            Self::Session(actor) => actor.into(),
            Self::Local(owner) => owner.into(),
        }
    }
}
pub type ConversationInputFuture =
    Pin<Box<dyn Future<Output = Result<(), ServiceError>> + Send + 'static>>;
/// The composition supplies exact Control routing. Processing records durable
/// preparation/forwarding/result evidence before its native boundaries and
/// revalidates current authority there. It never waits for model completion.
pub trait ConversationInputProcessor: Send + Sync {
    fn process(&self, input: AcceptedConversationInput) -> ConversationInputFuture;
    fn wake(&self, wake: chapchoo_persistence::ConversationInputWake) -> ConversationInputFuture;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationInputOwnership {
    ProcessingHere,
    /// Missing local ownership is not proof of non-delivery and grants no replay.
    NotObservedHere,
}
pub struct ConversationInputStatus {
    pub acceptance: ConversationInputAcceptance,
    pub ownership: ConversationInputOwnership,
    pub delivery: Option<chapchoo_persistence::ConversationInputDelivery>,
    pub failed: bool,
}
#[derive(Clone)]
pub struct ConversationInputService {
    store: Store,
    attachment_retry: Option<AttachmentRetryVerifier>,
    live_blob: Option<Arc<BlobOverrides>>,
    work: Arc<InputWork>,
    admissions: Arc<InputWork>,
    consumer: Arc<super::input_consumer::Consumer>,
    dispatcher: Arc<super::input_dispatcher::Dispatcher>,
    drain: Arc<InputDrain>,
}
macro_rules! safe_debug {($($name:ty),+)=>{$(impl fmt::Debug for $name {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result {f.write_str(concat!(stringify!($name),"([REDACTED])"))}
})+};}
safe_debug!(
    ConversationInputAcceptance,
    AcceptedConversationInput,
    ConversationInputStatus,
    ConversationInputService
);
impl ConversationInputService {
    pub fn new(
        store: Store,
        processor: Arc<dyn ConversationInputProcessor>,
        capacity: usize,
    ) -> Result<Self, ServiceError> {
        Self::new_with_policy(store, processor, capacity, crate::ComputerPolicy::default())
    }
    pub fn new_with_policy(
        store: Store,
        processor: Arc<dyn ConversationInputProcessor>,
        capacity: usize,
        policy: crate::ComputerPolicy,
    ) -> Result<Self, ServiceError> {
        let admissions = Arc::new(InputWork::new(capacity)?);
        let work = Arc::new(InputWork::new(capacity)?);
        let consumer = Arc::new(super::input_consumer::Consumer::new(store.clone(), policy)?);
        let dispatcher = Arc::new(super::input_dispatcher::Dispatcher::new(
            store.clone(),
            processor,
            work.clone(),
            consumer.clone(),
        )?);
        Ok(Self {
            store,
            attachment_retry: None,
            live_blob: None,
            work,
            admissions,
            consumer,
            dispatcher,
            drain: Arc::default(),
        })
    }
    /// Unconfigured services retain the existing text-only Retry guard.
    pub fn with_attachment_retry(mut self, verifier: AttachmentRetryVerifier) -> Self {
        self.attachment_retry = Some(verifier);
        self
    }
    pub fn with_live_blob_admission(mut self, overrides: Arc<BlobOverrides>) -> Self {
        self.live_blob = Some(overrides);
        self
    }
    /// Capacity and task ownership precede database acceptance. The response
    /// contains a small reference, never the full submitted body or native result.
    pub async fn accept(
        &self,
        actor: SecretDigest,
        draft: AcceptConversationInput,
        clock: AcceptanceTime,
    ) -> Result<ConversationInputAcceptance, ServiceError> {
        let bytes = draft.text.as_str().len();
        self.enqueue(Submission::New(actor, draft), bytes, clock)
            .await
    }
    pub async fn accept_local(
        &self,
        owner: chapchoo_persistence::LocalOwner,
        draft: AcceptConversationInput,
        clock: AcceptanceTime,
    ) -> Result<ConversationInputAcceptance, ServiceError> {
        self.accept_local_with_uploads(owner, draft, Vec::new(), clock)
            .await
    }
    pub async fn accept_local_with_uploads(
        &self,
        owner: chapchoo_persistence::LocalOwner,
        draft: AcceptConversationInput,
        upload_ids: Vec<String>,
        clock: AcceptanceTime,
    ) -> Result<ConversationInputAcceptance, ServiceError> {
        let bytes = submission_bytes(&draft, &upload_ids);
        self.enqueue(Submission::Local(owner, draft, upload_ids), bytes, clock)
            .await
    }
    pub async fn accept_attached(
        &self,
        actor: SecretDigest,
        draft: AcceptConversationInput,
        upload_ids: Vec<String>,
        clock: AcceptanceTime,
    ) -> Result<ConversationInputAcceptance, ServiceError> {
        if upload_ids.is_empty() || draft.conversation_id.is_none() {
            return Err(ServiceError::domain(crate::DomainReason::InvalidInput));
        }
        let bytes = submission_bytes(&draft, &upload_ids);
        self.enqueue(Submission::Attached(actor, draft, upload_ids), bytes, clock)
            .await
    }
    pub async fn accept_independent(
        &self,
        actor: InputSubmitter,
        draft: AcceptConversationInput,
        upload_ids: Vec<String>,
        parent: Option<IndependentInputParent>,
        clock: AcceptanceTime,
    ) -> Result<ConversationInputAcceptance, ServiceError> {
        let bytes = submission_bytes(&draft, &upload_ids);
        self.enqueue(
            Submission::Independent(actor, draft, upload_ids, parent),
            bytes,
            clock,
        )
        .await
    }

    pub async fn independent_status(
        &self,
        actor: chapchoo_persistence::OwnerAdmission<'_>,
        key: &chapchoo_persistence::IndependentInputKey<'_>,
        after: Option<i64>,
        now: i64,
    ) -> Result<Option<chapchoo_persistence::ConversationAdmissionStatus>, ServiceError> {
        Ok(self
            .store
            .independent_input_status(actor, key, after, now)
            .await?)
    }

    pub async fn close_independent(
        &self,
        actor: chapchoo_persistence::OwnerAdmission<'_>,
        key: &chapchoo_persistence::IndependentInputKey<'_>,
        operation: Option<&str>,
        target: &ConversationTarget,
        now: i64,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .close_independent_input(actor, key, operation, target, now)
            .await?)
    }

    pub async fn retry(
        &self,
        actor: SecretDigest,
        draft: RetryConversationInput,
        clock: AcceptanceTime,
    ) -> Result<ConversationInputAcceptance, ServiceError> {
        // Reserve the maximum retained body before loading it from storage.
        self.enqueue(Submission::Retry(actor, draft), 16 * 1024 * 1024, clock)
            .await
    }
    pub async fn retry_local(
        &self,
        owner: chapchoo_persistence::LocalOwner,
        draft: RetryConversationInput,
        clock: AcceptanceTime,
    ) -> Result<ConversationInputAcceptance, ServiceError> {
        self.enqueue(
            Submission::LocalRetry(owner, draft),
            16 * 1024 * 1024,
            clock,
        )
        .await
    }
    async fn enqueue(
        &self,
        draft: Submission,
        bytes: usize,
        clock: AcceptanceTime,
    ) -> Result<ConversationInputAcceptance, ServiceError> {
        let store = self.store.clone();
        let attachment_retry = self.attachment_retry.clone();
        let live_blob = self.live_blob.clone();
        let delivery = self.work.clone();
        let dispatcher = self.dispatcher.clone();
        self.admissions
            .run(bytes, move |_, sender| async move {
                let admission = delivery.admission();
                let result: Result<ConversationInputAdmission, ServiceError> = async {
                    Ok(match &draft {
                        Submission::New(actor, value) => {
                            store
                                .admit_conversation_input(actor, value, clock.now()?)
                                .await?
                        }
                        Submission::Local(owner, value, uploads) => {
                            store
                                .admit_local_input_with_uploads(owner, value, uploads, clock.now()?)
                                .await?
                        }
                        Submission::Attached(actor, value, uploads) => match live_blob.as_deref() {
                            Some(overrides) => {
                                store
                                    .admit_live_hosted_conversation_input(
                                        actor,
                                        value,
                                        uploads,
                                        clock.now()?,
                                        overrides,
                                    )
                                    .await?
                            }
                            None => {
                                store
                                    .admit_conversation_input_with_uploads(
                                        actor,
                                        value,
                                        uploads,
                                        clock.now()?,
                                    )
                                    .await?
                            }
                        },
                        Submission::Retry(actor, value) => {
                            admit_retry(
                                &store,
                                attachment_retry.as_ref(),
                                actor.into(),
                                value,
                                clock,
                                live_blob.as_deref(),
                            )
                            .await?
                        }
                        Submission::LocalRetry(owner, value) => {
                            admit_retry(
                                &store,
                                attachment_retry.as_ref(),
                                owner.into(),
                                value,
                                clock,
                                None,
                            )
                            .await?
                        }
                        Submission::Independent(actor, value, uploads, parent) => {
                            let overrides = match actor {
                                InputSubmitter::Session(_) => live_blob.as_deref(),
                                InputSubmitter::Local(_) => None,
                            };
                            store
                                .admit_configured_input(
                                    actor.admission(),
                                    value,
                                    uploads,
                                    clock.now()?,
                                    InputAdmissionPolicy {
                                        hosted_enabled: overrides.map(|_| true),
                                        blob_overrides: overrides,
                                        epoch: OwnerInputEpoch::Independent,
                                        retry_parent: parent.as_ref(),
                                    },
                                )
                                .await?
                        }
                    })
                }
                .await;
                let accepted = match result {
                    Ok(accepted) => accepted,
                    Err(error) => {
                        drop(admission);
                        return match sender.send(Err(error)) {
                            Err(Err(error)) => Err(error),
                            _ => Ok(()),
                        };
                    }
                };
                let receipt = match accepted {
                    ConversationInputAdmission::Existing(receipt) => {
                        drop(admission);
                        let _ = sender.send(Ok((&receipt).into()));
                        return Ok(());
                    }
                    ConversationInputAdmission::Accepted(receipt) => receipt,
                };
                drop(admission);
                dispatcher.input_accepted();
                let _ = sender.send(Ok((&receipt).into()));
                Ok(())
            })
            .await
    }
    /// Reads wait only for already-existing admission handoffs, then report
    /// ownership without dispatching or inventing native outcome evidence.
    pub async fn input<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent_id: &str,
        conversation_id: &str,
        request_id: &str,
        clock: AcceptanceTime,
    ) -> Result<Option<ConversationInputStatus>, ServiceError> {
        let actor = actor.into();
        self.work.reap();
        let receipt = self
            .store
            .conversation_input_reference(
                actor,
                agent_id,
                conversation_id,
                request_id,
                clock.now()?,
            )
            .await?;
        let Some(receipt) = receipt else {
            return Ok(None);
        };
        let ownership = if self.work.owns_after_admission(&receipt.id).await {
            ConversationInputOwnership::ProcessingHere
        } else {
            ConversationInputOwnership::NotObservedHere
        };
        let delivery = match self
            .store
            .conversation_input_delivery(
                actor,
                agent_id,
                conversation_id,
                &receipt.id,
                clock.now()?,
            )
            .await
        {
            Ok(value) => value,
            Err(chapchoo_persistence::StoreError::NotFound) => {
                if self
                    .store
                    .conversation_input_reference(
                        actor,
                        agent_id,
                        conversation_id,
                        request_id,
                        clock.now()?,
                    )
                    .await?
                    .is_none_or(|current| current.id != receipt.id)
                {
                    return Ok(None);
                }
                return Err(chapchoo_persistence::StoreError::NotFound.into());
            }
            Err(error) => return Err(error.into()),
        };
        Ok(Some(ConversationInputStatus {
            failed: self
                .store
                .conversation_input_failed_for_owner(conversation_id, &receipt.id)
                .await?,
            acceptance: receipt.into(),
            ownership,
            delivery,
        }))
    }
    pub fn close(&self) {
        self.dispatcher.close();
        self.admissions.close();
        self.work.close();
    }
    pub async fn finish(&self) -> Result<(), ServiceError> {
        self.close();
        self.drain
            .finish(
                self.dispatcher.finish(),
                async {
                    super::input_consumer::combine(
                        self.admissions.finish().await,
                        self.work.finish().await,
                    )
                },
                self.consumer.finish(),
            )
            .await
    }
}

#[derive(Default)]
struct InputDrain(tokio::sync::Mutex<[Option<ServiceError>; 3]>);
impl InputDrain {
    async fn finish(
        &self,
        dispatcher: impl Future<Output = Result<(), ServiceError>>,
        work: impl Future<Output = Result<(), ServiceError>>,
        consumer: impl Future<Output = Result<(), ServiceError>>,
    ) -> Result<(), ServiceError> {
        let mut retained = self.0.lock().await;
        // Keep completed failures in the owner before polling any later stage.
        if let Err(error) = dispatcher.await {
            retained[0] = Some(error);
        }
        if let Err(error) = work.await {
            retained[1] = Some(error);
        }
        if let Err(error) = consumer.await {
            retained[2] = Some(error);
        }
        let [dispatcher, work, consumer] =
            std::mem::take(&mut *retained).map(|e| e.map_or(Ok(()), Err));
        use super::input_consumer::combine;
        combine(dispatcher, combine(work, consumer))
    }
}

#[cfg(test)]
mod drain_tests;

fn submission_bytes(draft: &AcceptConversationInput, upload_ids: &[String]) -> usize {
    upload_ids
        .iter()
        .fold(draft.text.as_str().len(), |total, id| {
            total
                .saturating_add(id.len())
                .saturating_add(std::mem::size_of::<String>())
        })
}

async fn admit_retry(
    store: &Store,
    verifier: Option<&AttachmentRetryVerifier>,
    actor: chapchoo_persistence::OwnerAdmission<'_>,
    draft: &RetryConversationInput,
    clock: AcceptanceTime,
    live_blob: Option<&BlobOverrides>,
) -> Result<ConversationInputAdmission, ServiceError> {
    let Some(verifier) = verifier else {
        return Ok(store
            .retry_failed_conversation_input(actor, draft, clock.now()?)
            .await?);
    };
    match store.attachment_retry_disposition(actor, draft).await? {
        AttachmentRetryDisposition::Existing(receipt) => {
            Ok(ConversationInputAdmission::Existing(receipt))
        }
        AttachmentRetryDisposition::Text => Ok(store
            .retry_failed_conversation_input(actor, draft, clock.now()?)
            .await?),
        AttachmentRetryDisposition::Verify(plan) => {
            let hosted = match (actor, live_blob) {
                (chapchoo_persistence::OwnerAdmission::Session(digest), Some(overrides)) => {
                    if !store
                        .hosted_chat_attachment_target(digest, &draft.agent_id)
                        .await?
                    {
                        return Err(ServiceError::domain(crate::DomainReason::InvalidTransition));
                    }
                    Some((digest, overrides))
                }
                (_, None) => None,
                _ => return Err(ServiceError::domain(crate::DomainReason::InvalidTransition)),
            };
            let measured = match verifier.verify(&plan).await {
                Ok(measured) => measured,
                Err(error) => {
                    // Another exact Retry may have committed and retired its
                    // pending bytes while this attempt was reading them.
                    if let Some(receipt) = store.recover_attachment_retry(actor, draft).await? {
                        return Ok(ConversationInputAdmission::Existing(receipt));
                    }
                    return Err(match error {
                        AttachmentRetryVerificationError::Missing
                        | AttachmentRetryVerificationError::Mismatch => {
                            ServiceError::domain(crate::DomainReason::InvalidTransition)
                        }
                        AttachmentRetryVerificationError::Busy => {
                            ServiceError::domain(crate::DomainReason::CapacityExhausted)
                        }
                        error => ServiceError::infrastructure(error),
                    });
                }
            };
            Ok(match hosted {
                Some((digest, overrides)) => {
                    store
                        .commit_live_hosted_attachment_retry(digest, &plan, &measured, overrides)
                        .await?
                }
                None => {
                    store
                        .commit_attachment_retry(actor, &plan, &measured)
                        .await?
                }
            })
        }
    }
}
