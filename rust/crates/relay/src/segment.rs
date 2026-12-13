//! A logical byte stream outlives successive ordered Relay.Open calls.
//! A zero-length frame acknowledges one data frame on a negotiated call.
//! The absolute received count in each handshake covers lost acknowledgements.
use crate::{
    carrier::{CHUNK_LIMIT, MESSAGE_LIMIT},
    grant::{Id, denied, unavailable},
    placement,
};
use chapchoo_protocol::relay::{Chunk, relay_client::RelayClient};
use std::{collections::VecDeque, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc,
    time::{sleep, timeout},
};
use tokio_stream::{Stream, StreamExt, wrappers::ReceiverStream};
use tonic::{
    Status, Streaming,
    metadata::{MetadataMap, MetadataValue},
    transport::Channel,
};

pub(crate) const HEADER: &str = "x-chapchoo-segment-bin";
pub(crate) const WINDOW: usize = 8;
pub(crate) const GRACE: Duration = Duration::from_secs(10);
pub(crate) const ROTATE: Duration = Duration::from_secs(35);

pub(crate) fn header(headers: &MetadataMap) -> Result<Option<Vec<u8>>, Status> {
    let mut values = headers.get_all_bin(HEADER).iter();
    let Some(first) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(denied());
    }
    Ok(Some(first.to_bytes().map_err(|_| denied())?.to_vec()))
}

pub(crate) fn handshake(token: &Id, received: u64) -> Vec<u8> {
    [token.as_slice(), &received.to_be_bytes()].concat()
}

pub(crate) fn parse(bytes: &[u8]) -> Result<(Id, u64), Status> {
    if bytes.len() != 40 {
        return Err(denied());
    }
    Ok((
        bytes[..32].try_into().map_err(|_| denied())?,
        u64::from_be_bytes(bytes[32..].try_into().map_err(|_| denied())?),
    ))
}

#[derive(Default)]
pub(crate) struct Window {
    pub received: u64,
    confirmed: u64,
    sent: usize,
    pending: VecDeque<Chunk>,
}

impl Window {
    // An acknowledgement may cover bytes offered on a previous attempt
    // even when the last response headers never reached the caller.
    pub fn resume(&mut self, offset: u64) -> Result<(), Status> {
        let advance = offset.checked_sub(self.confirmed).ok_or_else(denied)?;
        let count = usize::try_from(advance).map_err(|_| denied())?;
        if count > self.sent {
            return Err(denied());
        }
        self.pending.drain(..count);
        self.confirmed = offset;
        self.sent = 0;
        Ok(())
    }

    pub async fn drive(
        &mut self,
        source: &mut (impl Stream<Item = Result<Chunk, Status>> + Unpin),
        sink: &mpsc::Sender<Chunk>,
        mut incoming: Streaming<Chunk>,
        wire: mpsc::Sender<Chunk>,
    ) -> Result<End, Status> {
        let mut staging = VecDeque::new();
        let mut acks = 0;
        loop {
            tokio::select! {
                () = sink.closed() => return Ok(End::Closed),
                () = wire.closed() => return Ok(End::Replace),
                next = source.next(), if self.pending.len() < WINDOW => {
                    let Some(chunk) = next.transpose()? else { return Ok(End::Closed) };
                    self.pending.push_back(chunk);
                }
                next = incoming.message() => match next {
                    Ok(None) => return Ok(End::Replace),
                    Err(err) if transient(&err) => return Ok(End::Replace),
                    Err(err) => return Err(err),
                    Ok(Some(chunk)) if chunk.data.is_empty() => {
                        self.sent = self.sent.checked_sub(1).ok_or_else(denied)?;
                        self.pending.pop_front().ok_or_else(denied)?;
                        self.confirmed = self.confirmed.checked_add(1).ok_or_else(denied)?;
                    }
                    Ok(Some(chunk)) => {
                        if chunk.data.len() > CHUNK_LIMIT || staging.len() + acks >= WINDOW {
                            return Err(denied());
                        }
                        staging.push_back(chunk);
                    }
                },
                permit = sink.reserve(), if !staging.is_empty() => {
                    permit.map_err(|_| unavailable())?.send(staging.pop_front().ok_or_else(denied)?);
                    self.received = self.received.checked_add(1).ok_or_else(denied)?;
                    acks += 1;
                }
                permit = wire.reserve(), if acks > 0 || self.sent < self.pending.len() => {
                    let Ok(permit) = permit else { return Ok(End::Replace) };
                    if acks > 0 {
                        permit.send(Chunk::default());
                        acks -= 1;
                    } else {
                        permit.send(self.pending[self.sent].clone());
                        self.sent += 1;
                    }
                }
            }
        }
    }
}

pub(crate) enum End {
    Closed,
    Replace,
}

pub(crate) fn transient(status: &Status) -> bool {
    use tonic::Code;
    matches!(
        status.code(),
        Code::Unavailable
            | Code::Cancelled
            | Code::DeadlineExceeded
            | Code::Internal
            | Code::Unknown
    )
}

pub(crate) async fn connect(
    channel: Channel,
    route: Id,
    token: Id,
    socket: impl AsyncRead + AsyncWrite + Unpin,
    mut incoming: Streaming<Chunk>,
    mut wire: mpsc::Sender<Chunk>,
) -> Result<(), Status> {
    let (reader, mut writer) = tokio::io::split(socket);
    // Keep a partially polled read alive across calls. Do not restart a TLS
    // write after a transport error, even if only a prefix reached the socket.
    let mut source = Box::pin(futures_util::stream::try_unfold(
        reader,
        |mut reader| async move {
            let mut data = vec![0; CHUNK_LIMIT];
            let n = reader.read(&mut data).await.map_err(|_| unavailable())?;
            data.truncate(n);
            Ok((n != 0).then_some((Chunk { data }, reader)))
        },
    ));
    let (sink, mut accepted) = mpsc::channel::<Chunk>(WINDOW);
    let write = async {
        while let Some(chunk) = accepted.recv().await {
            writer
                .write_all(&chunk.data)
                .await
                .map_err(|_| unavailable())?;
        }
        Ok(())
    };
    let transport = async {
        let mut window = Window::default();
        let mut generation = 0u64;
        loop {
            match window.drive(&mut source, &sink, incoming, wire).await? {
                End::Closed => return Ok(()),
                End::Replace => {}
            }
            (wire, incoming) = timeout(GRACE, async {
                let mut delay = Duration::from_millis(100);
                loop {
                    generation = generation.checked_add(1).ok_or_else(denied)?;
                    let (tx, rx) = mpsc::channel(WINDOW);
                    let mut request = placement::routed(&route, ReceiverStream::new(rx))?;
                    let mut bytes = handshake(&token, window.received);
                    bytes.extend_from_slice(&generation.to_be_bytes());
                    request
                        .metadata_mut()
                        .insert_bin(HEADER, MetadataValue::from_bytes(&bytes));
                    match RelayClient::new(channel.clone())
                        .max_decoding_message_size(MESSAGE_LIMIT)
                        .open(request)
                        .await
                    {
                        Ok(response) => {
                            let bytes = header(response.metadata())?.ok_or_else(denied)?;
                            let (key, offset) = parse(&bytes)?;
                            if key != token {
                                return Err(denied());
                            }
                            window.resume(offset)?;
                            return Ok((tx, response.into_inner()));
                        }
                        Err(err) if transient(&err) => {
                            sleep(delay).await;
                            delay = (delay * 2).min(Duration::from_secs(1));
                        }
                        Err(err) => return Err(err),
                    }
                }
            })
            .await
            .map_err(|_| unavailable())??;
        }
    };
    tokio::select! {
        result = write => result,
        result = transport => result,
    }
}
