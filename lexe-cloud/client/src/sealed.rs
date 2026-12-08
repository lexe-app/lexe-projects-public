//! [`SealedStream`]: a desktop's stream as plain bytes, sealed on the wire
//! under its session's key (`lexe_cloud_core::session`) as hostd seals the
//! other end. What the caller writes goes to the host in sealed messages of at
//! most 64 KiB each, and what the host sends comes out opened, in order, so
//! that a protocol over TCP runs over it unchanged.

use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};

use anyhow::{Context as _, bail};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use lexe_cloud_core::session::{Direction, Opener, Sealer, SessionKey};
use lexe_tokio::task::LxTask;
use tokio::io::{
    AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream,
};
use tokio_tungstenite::tungstenite::{self, Message};

/// The most of the caller's bytes one message seals, as hostd's at most.
const MAX_PAYLOAD: usize = 64 * 1024;

/// A sealed stream to a desktop. Its end, read as EOF, is the host's; once
/// the caller shuts down writing or drops it, the stream closes.
pub struct SealedStream {
    io: DuplexStream,
    /// Carries the stream between `io` and the socket.
    pump: LxTask<anyhow::Result<()>>,
}

impl SealedStream {
    /// Carries `socket`, a stream opened under the session whose key is
    /// `key`.
    pub fn new<S>(socket: S, key: &SessionKey) -> Self
    where
        S: Sink<Message, Error = tungstenite::Error>
            + Stream<Item = Result<Message, tungstenite::Error>>
            + Send
            + Unpin
            + 'static,
    {
        let (io, pumped) = tokio::io::duplex(MAX_PAYLOAD);
        let sealer = Sealer::new(key, Direction::ClientToHost);
        let opener = Opener::new(key, Direction::HostToClient);
        let pump = pump(socket, pumped, sealer, opener);
        let pump = LxTask::spawn_unlogged("sealed stream", pump);
        Self { io, pump }
    }

    /// Closes the stream, and says why it failed if it did: a stream that
    /// ended early reads as EOF.
    pub async fn finish(self) -> anyhow::Result<()> {
        drop(self.io);
        self.pump.await.context("The stream's task failed")?
    }
}

/// Carries the stream until either end closes it: seals what the caller
/// writes to `io`, and writes to `io` what the host sends, opened.
async fn pump<S>(
    mut socket: S,
    io: DuplexStream,
    mut sealer: Sealer,
    mut opener: Opener,
) -> anyhow::Result<()>
where
    S: Sink<Message, Error = tungstenite::Error>
        + Stream<Item = Result<Message, tungstenite::Error>>
        + Unpin,
{
    let (mut reader, mut writer) = tokio::io::split(io);
    let mut buf = vec![0u8; MAX_PAYLOAD];
    loop {
        tokio::select! {
            read = reader.read(&mut buf) => {
                let len = read.context("Failed to read the caller's bytes")?;
                // The host has had all the caller writes.
                if len == 0 {
                    let _ = socket.close().await;
                    return Ok(());
                }
                let message = Message::binary(sealer.seal(&buf[..len]));
                socket.send(message).await.context("Failed to send")?;
            }
            message = socket.next() => {
                let Some(message) = message else { return Ok(()) };
                match message.context("Failed to receive")? {
                    Message::Binary(message) => {
                        let payload = opener.open(message.into())?;
                        // The caller may stop reading, as once it has all
                        // it asked for.
                        if writer.write_all(&payload).await.is_err() {
                            let _ = socket.close().await;
                            return Ok(());
                        }
                    }
                    Message::Close(_) => return Ok(()),
                    Message::Text(_) => bail!("The host sent text"),
                    Message::Ping(_) | Message::Pong(_) | Message::Frame(_) =>
                        (),
                }
            }
        }
    }
}

impl AsyncRead for SealedStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for SealedStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod test {
    use lexe_cloud_core::session::BadFrame;
    use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};

    use super::*;

    fn key() -> SessionKey {
        SessionKey::derive(&[7; 32], b"transcript")
    }

    /// The host's end of a stream, over memory.
    async fn host() -> (SealedStream, WebSocketStream<DuplexStream>) {
        let (client, host) = tokio::io::duplex(1 << 20);
        let client =
            WebSocketStream::from_raw_socket(client, Role::Client, None).await;
        let host =
            WebSocketStream::from_raw_socket(host, Role::Server, None).await;
        (SealedStream::new(client, &key()), host)
    }

    /// What the caller writes reaches the host sealed, at most 64 KiB in
    /// each message, and what the host sends comes back opened.
    #[tokio::test]
    async fn carries_bytes_sealed_both_ways() {
        let (mut stream, mut host) = host().await;
        let request = vec![1u8; MAX_PAYLOAD + 1];
        stream.write_all(&request).await.unwrap();

        let mut opener = Opener::new(&key(), Direction::ClientToHost);
        let mut received = Vec::new();
        while received.len() < request.len() {
            let message = host.next().await.unwrap().unwrap().into_data();
            assert!(message.len() <= MAX_PAYLOAD + 16);
            received.extend(opener.open(message.into()).unwrap());
        }
        assert_eq!(received, request);

        let mut sealer = Sealer::new(&key(), Direction::HostToClient);
        for part in [&b"rep"[..], b"ly"] {
            host.send(Message::binary(sealer.seal(part))).await.unwrap();
        }
        host.close(None).await.unwrap();
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).await.unwrap();
        assert_eq!(reply, b"reply");
        stream.finish().await.unwrap();
    }

    /// A message that doesn't open under the session's key ends the
    /// stream, which then says why.
    #[tokio::test]
    async fn a_bad_frame_ends_the_stream() {
        let (mut stream, mut host) = host().await;
        let other = SessionKey::derive(&[8; 32], b"transcript");
        let forged = Sealer::new(&other, Direction::HostToClient).seal(b"x");
        host.send(Message::binary(forged)).await.unwrap();

        let mut read = Vec::new();
        stream.read_to_end(&mut read).await.unwrap();
        assert!(read.is_empty());
        let err = stream.finish().await.unwrap_err();
        assert!(err.is::<BadFrame>(), "{err:#}");
    }
}
