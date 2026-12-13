//! One owner per admitted endpoint. Replacing a transport fences its old
//! reader before reporting the exact offset to the replacement.
use super::{Broker, Incoming, Lane, Output, expired, opened, output, random};
use crate::{
    grant::{Id, denied, unavailable},
    placement::{OPEN, routing},
    segment::{self, End, GRACE, HEADER, ROTATE, WINDOW, Window},
};
use chapchoo_protocol::relay::Chunk;
use std::sync::Arc;
use tokio::{
    sync::{Semaphore, mpsc, oneshot},
    time::{sleep, sleep_until, timeout},
};
use tokio_stream::{StreamExt, wrappers::ReceiverStream};
use tonic::{Request, Response, Status, Streaming, metadata::MetadataValue};

pub(super) type Handle = mpsc::Sender<Attempt>;
pub(super) struct Attempt {
    generation: u64,
    offset: u64,
    incoming: Streaming<Chunk>,
    reply: oneshot::Sender<Response<Output>>,
}

impl Broker {
    pub(super) async fn dispatch(
        &self,
        request: Request<Streaming<Chunk>>,
    ) -> Result<Response<Output>, Status> {
        let Some(bytes) = segment::header(request.metadata())? else {
            let lane = self.admit(request.map(|stream| Box::pin(stream) as Incoming))?;
            return Ok(opened(lane.binding, output(lane)));
        };
        let (reply, response) = oneshot::channel();
        if bytes == [1] {
            let token = random()?;
            let (sink, accepted) = mpsc::channel(WINDOW);
            let (metadata, extensions, incoming) = request.into_parts();
            let input: Incoming = Box::pin(ReceiverStream::new(accepted).map(Ok));
            let lane = self.admit(Request::from_parts(metadata, extensions, input))?;
            let (handle, attempts) = mpsc::channel(1);
            self.lock()?
                .active
                .get_mut(&lane.id)
                .filter(|s| s.binding == lane.binding)
                .ok_or_else(unavailable)?
                .endpoints
                .insert(token, handle);
            let initial = Attempt {
                generation: 0,
                offset: 0,
                incoming,
                reply,
            };
            tokio::spawn(serve(lane, token, sink, attempts, initial));
        } else {
            if bytes.len() != 48 || request.metadata().contains_key(OPEN) {
                return Err(denied());
            }
            let (token, offset) = segment::parse(&bytes[..40])?;
            let generation = u64::from_be_bytes(bytes[40..].try_into().map_err(|_| denied())?);
            let route = routing(&request)?;
            self.lock()?
                .active
                .get(&route)
                .and_then(|slot| slot.endpoints.get(&token))
                .ok_or_else(denied)?
                .try_send(Attempt {
                    generation,
                    offset,
                    incoming: request.into_inner(),
                    reply,
                })
                .map_err(|_| unavailable())?;
        }
        timeout(GRACE, response)
            .await
            .map_err(|_| unavailable())?
            .map_err(|_| unavailable())
    }
}

async fn serve(
    lane: Lane,
    token: Id,
    sink: mpsc::Sender<Chunk>,
    mut attempts: mpsc::Receiver<Attempt>,
    mut call: Attempt,
) {
    let binding = lane.binding;
    let mut validity = lane.validity.clone();
    let capacity = lane.capacity.clone();
    let validity_for_body = lane.validity.clone();
    // A retired response can still be pinned by HTTP/2 flow control.
    // Allow one overlapping body and charge the lane until both are gone.
    let bodies = Arc::new(Semaphore::new(2));
    let mut source = output(lane);
    let mut window = Window::default();
    let monitor = async {
        loop {
            let deadline = *validity.borrow_and_update();
            if expired(deadline) {
                return;
            }
            tokio::select! {
                change = validity.changed() => if change.is_err() { return; },
                () = async {
                    if let Some((_, at)) = deadline { sleep_until(at).await; }
                    else { std::future::pending::<()>().await; }
                } => return,
            }
        }
    };
    tokio::pin!(monitor);
    loop {
        let generation = call.generation;
        if window.resume(call.offset).is_err() {
            return;
        }
        let (wire, rx) = mpsc::channel(WINDOW);
        let Ok(permit) = bodies.clone().try_acquire_owned() else {
            return;
        };
        let owner = Arc::new(());
        let active = Arc::downgrade(&owner);
        let lease = (permit, capacity.clone());
        let validity = validity_for_body.clone();
        let body = ReceiverStream::new(rx).take_while(move |_| {
            let _lease = &lease;
            active.strong_count() != 0
                && validity.has_changed().is_ok()
                && !expired(*validity.borrow())
        });
        let mut response = opened(binding, Box::pin(body.map(Ok)));
        response.metadata_mut().insert_bin(
            HEADER,
            MetadataValue::from_bytes(&segment::handshake(&token, window.received)),
        );
        let _ = call.reply.send(response);
        let replacement = async {
            while let Some(attempt) = attempts.recv().await {
                if attempt.generation > generation {
                    return Some(attempt);
                }
            }
            None
        };
        tokio::pin!(replacement);
        let next = tokio::select! {
            biased;
            () = &mut monitor => return,
            next = &mut replacement => match next { Some(value) => Some(value), None => return },
            () = sleep(ROTATE) => None,
            end = window.drive(&mut source, &sink, call.incoming, wire) => match end {
                Ok(End::Replace) => None,
                _ => return,
            },
        };
        drop(owner);
        call = match next {
            Some(next) => next,
            None => tokio::select! {
                () = &mut monitor => return,
                result = timeout(GRACE, &mut replacement) => match result {
                    Ok(Some(next)) => next,
                    _ => return,
                }
            },
        };
    }
}
