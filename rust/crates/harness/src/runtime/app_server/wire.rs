//! Local App Server JSONL: independent request ownership and ordered ingress.
use crate::Error;
use futures_util::{
    SinkExt, StreamExt,
    future::{AbortHandle, Abortable},
    stream::FuturesUnordered,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{Notify, mpsc, oneshot},
};
use tokio_util::{
    codec::{FramedRead, FramedWrite, LinesCodec},
    sync::CancellationToken,
};
use zeroize::Zeroizing;

const CAPACITY: usize = 32;

#[derive(Serialize)]
pub(super) struct Request<'a, P> {
    pub id: u64,
    pub method: &'a str,
    pub params: P,
}

/// Measure with the writer's JSON encoding without allocating a second frame.
pub(super) fn check_frame(frame: impl Serialize) -> Result<(), Error> {
    struct Budget(usize);
    impl std::io::Write for Budget {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or(std::io::ErrorKind::FileTooLarge)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Budget(super::super::MAX_LINE), &frame).map_err(|error| {
        if error.io_error_kind() == Some(std::io::ErrorKind::FileTooLarge) {
            Error::NotAdmitted
        } else {
            Error::Protocol
        }
    })
}

pub(super) struct Client {
    next_id: Mutex<u64>,
    commands: mpsc::Sender<Outbound>,
    reply_changed: Arc<Notify>,
    ingress_drain: IngressDrain,
}

#[derive(Clone, Default)]
pub(in crate::runtime) struct IngressDrain {
    requested: CancellationToken,
    exhausted: Arc<AtomicBool>,
}
impl IngressDrain {
    pub(in crate::runtime) fn exhausted(&self) -> bool {
        self.exhausted.load(Ordering::Acquire)
    }
}
impl Client {
    pub(super) fn begin_ingress_drain(&self) -> IngressDrain {
        self.ingress_drain.requested.cancel();
        self.ingress_drain.clone()
    }
}
struct Outbound {
    line: Zeroizing<String>,
    reply: Option<(u64, oneshot::Sender<Result<Value, i32>>)>,
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub(super) enum CallFailure {
    #[error("App Server explicitly rejected the request ({0})")]
    Rejected(i32),
    #[error("App Server disconnected before an attributed reply")]
    Uncertain,
}

pub(super) struct Reply {
    receiver: oneshot::Receiver<Result<Value, i32>>,
    modified: Arc<Notify>,
}

#[derive(Clone, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(untagged)]
pub(super) enum RequestId {
    Number(i64),
    String(String),
}

pub(super) enum ServerReply {
    #[cfg(test)]
    Immediate(Value),
    Deferred(oneshot::Receiver<Result<Value, i32>>),
    Expiring {
        reply: oneshot::Receiver<Result<Value, i32>>,
        deadline: tokio::time::Instant,
        on_expiry: Result<Value, i32>,
    },
}

impl ServerReply {
    pub(super) async fn receive(self) -> Result<Result<Value, i32>, oneshot::error::RecvError> {
        match self {
            Self::Deferred(reply) => reply.await,
            Self::Expiring {
                reply,
                deadline,
                on_expiry,
            } => tokio::time::timeout_at(deadline, reply)
                .await
                .unwrap_or(Ok(on_expiry)),
            #[cfg(test)]
            Self::Immediate(value) => Ok(Ok(value)),
        }
    }
}

struct PendingServerRequest {
    generation: u64,
    thread: String,
    abort: AbortHandle,
}

impl Drop for PendingServerRequest {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

impl Reply {
    pub(super) async fn receive(mut self) -> Result<Value, CallFailure> {
        (&mut self.receiver)
            .await
            .map_err(|_| CallFailure::Uncertain)?
            .map_err(CallFailure::Rejected)
    }
}
impl Drop for Reply {
    fn drop(&mut self) {
        self.receiver.close();
        self.modified.notify_one();
    }
}

impl Client {
    pub(super) fn is_closed(&self) -> bool {
        self.commands.is_closed()
    }

    /// A successful return means publication to this connection's unique
    /// writer, not native acceptance. Dropping Reply does not withdraw it.
    pub(super) fn enqueue(&self, method: &str, params: impl Serialize) -> Result<Reply, Error> {
        // The writer sees a contiguous sequence of accepted publications.
        let mut next_id = self.next_id.lock().map_err(|_| Error::Protocol)?;
        let id = *next_id;
        let next = id.checked_add(1).ok_or(Error::NotAdmitted)?;
        let (send, receive) = oneshot::channel();
        self.publish(Request { id, method, params }, Some((id, send)))?;
        *next_id = next;
        Ok(Reply {
            receiver: receive,
            modified: self.reply_changed.clone(),
        })
    }

    pub(super) fn initialized(&self) -> Result<(), Error> {
        self.publish(json!({"method": "initialized"}), None)
    }

    fn publish(
        &self,
        frame: impl Serialize,
        reply: Option<(u64, oneshot::Sender<Result<Value, i32>>)>,
    ) -> Result<(), Error> {
        let slot = self
            .commands
            .try_reserve()
            .map_err(|_| Error::NotAdmitted)?;
        let line = Zeroizing::new(serde_json::to_string(&frame).map_err(|_| Error::Protocol)?);
        if line.len() > super::super::MAX_LINE {
            return Err(Error::NotAdmitted);
        }
        slot.send(Outbound { line, reply });
        Ok(())
    }
}

/// The caller owns the task returned by the driver and the physical child.
/// Non-reply messages reach the consumer synchronously, in wire order.
#[cfg(test)]
pub(super) fn connect(
    read: impl AsyncRead + Unpin,
    write: impl AsyncWrite + Unpin,
    done: CancellationToken,
    mut ingress: impl FnMut(Value) -> Result<Option<Value>, Error>,
) -> (Client, impl Future<Output = Result<(), Error>>) {
    connect_with_requests(read, write, done, move |_, message| {
        ingress(message).map(|reply| reply.map(ServerReply::Immediate))
    })
}

/// The ordered ingress callback may retain a responder without blocking
/// reads. It receives the actual wire bytes, not a reserialized envelope.
pub(super) fn connect_with_requests(
    read: impl AsyncRead + Unpin,
    write: impl AsyncWrite + Unpin,
    done: CancellationToken,
    ingress: impl FnMut(&str, Value) -> Result<Option<ServerReply>, Error>,
) -> (Client, impl Future<Output = Result<(), Error>>) {
    let (commands, outbound) = mpsc::channel(CAPACITY);
    let reply_changed = Arc::new(Notify::new());
    let ingress_drain = IngressDrain::default();
    (
        Client {
            next_id: Mutex::new(1),
            commands,
            reply_changed: reply_changed.clone(),
            ingress_drain: ingress_drain.clone(),
        },
        drive(
            read,
            write,
            done,
            outbound,
            reply_changed,
            ingress_drain,
            ingress,
        ),
    )
}

async fn drive(
    read: impl AsyncRead + Unpin,
    write: impl AsyncWrite + Unpin,
    done: CancellationToken,
    mut outbound: mpsc::Receiver<Outbound>,
    reply_changed: Arc<Notify>,
    drain: IngressDrain,
    mut ingress: impl FnMut(&str, Value) -> Result<Option<ServerReply>, Error>,
) -> Result<(), Error> {
    let codec = || LinesCodec::new_with_max_length(super::super::MAX_LINE);
    let mut input = FramedRead::new(read, codec());
    let mut output = FramedWrite::new(write, codec());
    let mut pending = BTreeMap::<u64, oneshot::Sender<Result<Value, i32>>>::new();
    let mut issued_through = 0u64;
    let mut incoming = BTreeMap::<RequestId, PendingServerRequest>::new();
    let mut answers = FuturesUnordered::new();
    let mut generation = 0_u64;
    let mut read_only = false;
    loop {
        pending.retain(|_, reply| !reply.is_closed());
        tokio::select! {
            () = done.cancelled() => return Ok(()),
            () = drain.requested.cancelled(), if !read_only => {
                read_only = true;
                outbound.close();
            }
            () = reply_changed.notified() => {},
            command = outbound.recv(), if !read_only && pending.len() < CAPACITY => {
                let Some(command) = command else { return Ok(()) };
                if let Some((id, reply)) = command.reply {
                    if issued_through.checked_add(1) != Some(id) {
                        return Err(Error::Protocol);
                    }
                    issued_through = id;
                    if !reply.is_closed() {
                        pending.insert(id, reply);
                    }
                }
                // Cancellation while writing leaves an uncertain result. The
                // owner must retire this process before admitting a successor.
                tokio::select! {
                    () = done.cancelled() => return Ok(()),
                    () = drain.requested.cancelled() => {
                        read_only = true;
                        outbound.close();
                    }
                    result = output.send(command.line.as_str()) => result.map_err(|_| Error::Protocol)?,
                }
            }
            line = input.next() => {
                let Some(line) = line else {
                    if drain.requested.is_cancelled() {
                        drain.exhausted.store(true, Ordering::Release);
                        return Ok(());
                    }
                    return Err(Error::Protocol);
                };
                let line = line.map_err(|_| Error::Protocol)?;
                let message: Value = serde_json::from_str(&line).map_err(|_| Error::Protocol)?;
                if !message.is_object() {
                    return Err(Error::Protocol);
                }
                if message.get("method").is_some() {
                    if !message["method"].is_string() || message.get("result").is_some() || message.get("error").is_some() {
                        return Err(Error::Protocol);
                    }
                    let id = message.get("id").map(request_id).transpose()?;
                    if id.is_some() && drain.requested.is_cancelled() {
                        continue;
                    }
                    if id.as_ref().is_some_and(|id| incoming.contains_key(id)) {
                        return Err(Error::Protocol);
                    }
                    if message["method"] == "serverRequest/resolved" {
                        if id.is_some() {
                            return Err(Error::Protocol);
                        }
                        let scope = &message["params"];
                        let resolved = request_id(&scope["requestId"])?;
                        if incoming.get(&resolved).is_some_and(|target| {
                            scope["threadId"].as_str() == Some(target.thread.as_str())
                        }) {
                            incoming.remove(&resolved);
                        }
                    }
                    // Reject over-capacity requests before allowing them to be
                    // captured as user-answerable. Do not drop an open request.
                    if let Some(id) = &id && answers.len() >= CAPACITY {
                        send_response(&mut output, &done, &drain.requested, &error_response(id, -32603)).await?;
                        continue;
                    }
                    let thread = id.as_ref().and_then(|_| {
                        message["params"]["threadId"].as_str().filter(|id| super::valid_key(id)).map(str::to_owned)
                    });
                    match (id, ingress(&line, message)?) {
                        #[cfg(test)]
                        (Some(_), Some(ServerReply::Immediate(response))) => {
                            send_response(&mut output, &done, &drain.requested, &response).await?;
                        }
                        (Some(id), Some(answer)) => {
                            let thread = thread.ok_or(Error::Protocol)?;
                            generation = generation.checked_add(1).ok_or(Error::Protocol)?;
                            let epoch = generation;
                            let (abort, registration) = AbortHandle::new_pair();
                            incoming.insert(id.clone(), PendingServerRequest {
                                generation: epoch, thread, abort,
                            });
                            answers.push(async move {
                                (id, epoch, Abortable::new(answer.receive(), registration).await)
                            });
                        }
                        (Some(id), None) => {
                            send_response(&mut output, &done, &drain.requested, &error_response(&id, -32601)).await?;
                        }
                        (None, None) => {}
                        (None, Some(_)) => return Err(Error::Protocol),
                    }
                } else {
                    let id = message["id"].as_u64().ok_or(Error::Protocol)?;
                    let result = match (message.get("result"), message.get("error")) {
                        (Some(result), None) => Ok(result.clone()),
                        (None, Some(error)) => Err(error["code"]
                            .as_i64()
                            .and_then(|code| i32::try_from(code).ok())
                            .ok_or(Error::Protocol)?),
                        _ => return Err(Error::Protocol),
                    };
                    if let Some(reply) = pending.remove(&id) {
                        let _ = reply.send(result);
                    } else if id == 0 || id > issued_through {
                        return Err(Error::Protocol);
                    }
                }
            }
            answer = answers.next(), if !read_only && !answers.is_empty() => {
                let Some((id, epoch, answer)) = answer else { return Err(Error::Protocol) };
                if !incoming.get(&id).is_some_and(|entry| entry.generation == epoch) {
                    continue;
                }
                incoming.remove(&id);
                let response = match answer {
                    Ok(Ok(Ok(result))) => json!({"id": id, "result": result}),
                    Ok(Ok(Err(code))) => error_response(&id, code),
                    Ok(Err(_)) => error_response(&id, -32603),
                    Err(_) => continue,
                };
                send_response(&mut output, &done, &drain.requested, &response).await?;
            }
        }
    }
}

pub(super) fn request_id(value: &Value) -> Result<RequestId, Error> {
    let id = serde_json::from_value(value.clone()).map_err(|_| Error::Protocol)?;
    if matches!(&id, RequestId::String(s) if !super::valid_key(s)) {
        return Err(Error::Protocol);
    }
    Ok(id)
}

fn error_response(id: &RequestId, code: i32) -> Value {
    json!({"id": id, "error": {"code": code, "message": "Request not handled"}})
}

async fn send_response(
    output: &mut FramedWrite<impl AsyncWrite + Unpin, LinesCodec>,
    done: &CancellationToken,
    draining: &CancellationToken,
    response: &Value,
) -> Result<(), Error> {
    let line = Zeroizing::new(serde_json::to_string(response).map_err(|_| Error::Protocol)?);
    if line.len() > super::super::MAX_LINE {
        return Err(Error::Protocol);
    }
    tokio::select! {
        biased;
        () = done.cancelled() => Ok(()),
        () = draining.cancelled() => Ok(()),
        result = output.send(line.as_str()) => result.map_err(|_| Error::Protocol),
    }
}
