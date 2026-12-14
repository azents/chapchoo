//! Bridge a matched gRPC stream to a byte transport with bounded backpressure.
use chapchoo_protocol::relay::Chunk;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc,
};
use tokio_stream::{Stream, StreamExt, wrappers::ReceiverStream};
use tonic::Status;

pub const CHUNK_LIMIT: usize = 16 * 1024;
/// Allow room for protobuf field number and length, including unknown fields.
pub const MESSAGE_LIMIT: usize = CHUNK_LIMIT + 4;
pub const QUEUE_DEPTH: usize = 4;

/// Only the pump owns a strong sender. A dropped or cancelled pump fences
/// queued records before the gRPC transport can drain them on a retired call.
#[derive(Debug)]
pub struct Outbound(pub(crate) mpsc::Sender<Chunk>);

pub fn channel() -> (Outbound, impl Stream<Item = Chunk> + Unpin) {
    let (tx, rx) = mpsc::channel(QUEUE_DEPTH);
    let owner = tx.downgrade();
    (
        Outbound(tx),
        ReceiverStream::new(rx).take_while(move |_| owner.strong_count() != 0),
    )
}

/// The caller owns this future and its cancellation. Closing either direction
/// retires the entire tunnel, including a blocked read or write in the other half.
pub async fn pump(
    socket: impl AsyncRead + AsyncWrite + Unpin,
    mut incoming: impl Stream<Item = Result<Chunk, Status>> + Unpin,
    Outbound(outgoing): Outbound,
) -> Result<(), Status> {
    let (mut reader, mut writer) = tokio::io::split(socket);
    let send = async {
        let mut data = [0; CHUNK_LIMIT];
        loop {
            let count = reader.read(&mut data).await.map_err(|_| closed())?;
            if count == 0 {
                return Ok(());
            }
            outgoing
                .send(Chunk {
                    data: data[..count].to_vec(),
                })
                .await
                .map_err(|_| closed())?;
        }
    };
    let receive = async {
        while let Some(next) = incoming.next().await {
            let chunk = next?;
            if !(1..=CHUNK_LIMIT).contains(&chunk.data.len()) {
                return Err(Status::invalid_argument("Invalid relay chunk size"));
            }
            writer.write_all(&chunk.data).await.map_err(|_| closed())?;
        }
        Ok(())
    };
    tokio::select! {
        result = send => result,
        result = receive => result,
        () = outgoing.closed() => Err(closed()),
    }
}

fn closed() -> Status {
    Status::unavailable("Relay channel closed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failure_and_cancellation_fence_queued_records() -> Result<(), Status> {
        for cancel in [false, true] {
            let (tx, mut stalled) = channel();
            tx.0.try_send(Chunk { data: vec![42] })
                .map_err(|_| closed())?;
            let (wire, _peer) = tokio::io::duplex(1);
            let bridge = pump(wire, tokio_stream::once(Err(closed())), tx);
            if cancel {
                drop(bridge);
            } else {
                assert!(bridge.await.is_err());
            }
            assert!(stalled.next().await.is_none());
        }
        Ok(())
    }
}
