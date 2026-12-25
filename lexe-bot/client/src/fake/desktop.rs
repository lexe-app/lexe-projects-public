//! "Cloud"'s desktop in [`Scenario::DesktopShown`]: a host that agrees any
//! session and replays a screen recorded from a real Xvnc, the decoder's
//! `first_frame` fixture, sealed as hostd seals it. It answers each of the
//! client's requests for an update with the recording's next, then keeps
//! the stream open with the screen still, and drops the person's input.

use std::{future, mem};

use futures_channel::{mpsc, oneshot};
use futures_util::{
    StreamExt,
    future::{Either, select},
};
use lexe_cloud_core::{
    admission::DesktopWake,
    attest::Nonce,
    ids::ContainerId,
    keys::UserPk,
    session::{Direction, Opener, Sealer, SessionKey},
};

use super::*;
use crate::{
    desktop_view::{DesktopHost, DesktopStream},
    platform::{Socket, SocketMessage},
    rfb::Decoder,
};

/// The recording, cut where the client answers: the first part greets the
/// client, and each next one answers the client's answer to the last.
static RECORDING: LazyLock<Vec<&'static [u8]>> = LazyLock::new(|| {
    let stream: &[u8] = include_bytes!("../../tests/rfb/first_frame.rfb");
    let turns = Decoder::turns(stream);
    let starts = [0].into_iter().chain(turns.iter().copied());
    let ends = turns.iter().copied().chain([stream.len()]);
    starts
        .zip(ends)
        .filter_map(|(start, end)| stream.get(start..end))
        .filter(|part| !part.is_empty())
        .collect()
});

impl Ctx {
    /// The desktop's host, attested as far as the fake attests.
    pub(super) async fn desktop_host(
        &self,
        answer: DesktopAnswer<DesktopHost>,
    ) {
        if self.scenario != Scenario::Demo {
            self.platform.sleep(Self::LATENCY).await;
        }
        let host = DesktopHost {
            epoch: 0,
            wake: DesktopWake {
                owner: UserPk::new([0; 32]),
                instance_id: InstanceId::from_array([1; 16]),
                data_disk_id: DataDiskId::from_array([2; 16]),
                container_id: ContainerId::from_array([3; 16]),
            },
            floor: None,
            nonce: Nonce::new([0; 32]),
            cert_key: vec![4; 65],
        };
        let _ = answer.send(Ok(host));
    }

    /// The desktop's screen, under a session of a fixed key, replaying the
    /// recording until the client closes it.
    pub(super) async fn desktop_stream(
        &self,
        answer: DesktopAnswer<DesktopStream>,
    ) {
        self.platform.sleep(Self::LATENCY).await;
        self.open_desktop(answer, None);
    }

    pub(super) fn play_desktop(
        &self,
        answer: DesktopAnswer<DesktopStream>,
        chunks: mpsc::UnboundedReceiver<Vec<u8>>,
    ) -> oneshot::Sender<()> {
        let (tx, skip) = oneshot::channel();
        self.open_desktop(answer, Some((chunks, skip)));
        tx
    }

    fn open_desktop(
        &self,
        answer: DesktopAnswer<DesktopStream>,
        chunks: Option<(
            mpsc::UnboundedReceiver<Vec<u8>>,
            oneshot::Receiver<()>,
        )>,
    ) {
        let key = SessionKey::derive(b"fake", b"desktop");
        let sealer = Sealer::new(&key, Direction::HostToClient);
        let opener = Opener::new(&key, Direction::ClientToHost);
        let (tx, from_client) = mpsc::unbounded();
        let (to_client, rx) = mpsc::channel(Socket::QUEUE);
        let (chunks, skip) = chunks.unzip();
        let replay = replay(sealer, opener, from_client, to_client, chunks);
        self.platform.spawn(Box::pin(replay));
        let socket = Socket { tx, rx };
        let _ = answer.send(Ok(DesktopStream { socket, key, skip }));
    }
}

/// What the replay has read of the client's side of RFB: as far as it needs
/// to count the client's answers.
#[derive(Default)]
struct ClientSide {
    /// The handshake's messages read, of the version, the security type and
    /// ClientInit.
    greeted: u8,
    /// What the client sent that isn't read whole yet.
    held: Vec<u8>,
}

/// Sends the recording's first part, then each next one as the client
/// answers, until the client closes the stream or a message fails to open.
async fn replay(
    mut sealer: Sealer,
    mut opener: Opener,
    mut from_client: mpsc::UnboundedReceiver<SocketMessage>,
    mut to_client: mpsc::Sender<SocketMessage>,
    chunks: Option<mpsc::UnboundedReceiver<Vec<u8>>>,
) {
    if let Some(chunks) = chunks {
        play(sealer, opener, from_client, to_client, chunks).await;
        return;
    }
    let mut parts = RECORDING.iter();
    let mut client = ClientSide::default();
    let mut due = 1;
    loop {
        for part in parts.by_ref().take(mem::take(&mut due)) {
            let sealed = SocketMessage::Binary(sealer.seal(part));
            let ready = future::poll_fn(|cx| to_client.poll_ready(cx)).await;
            if ready.and_then(|()| to_client.start_send(sealed)).is_err() {
                return;
            }
        }
        // The relay takes the reports of input, which are text.
        let sealed = match from_client.next().await {
            Some(SocketMessage::Binary(sealed)) => sealed,
            Some(SocketMessage::Text(_)) => continue,
            Some(SocketMessage::Close { .. }) | None => return,
        };
        let Ok(payload) = opener.open(sealed) else {
            return;
        };
        due = client.answers(&payload);
    }
}

/// The first four answers pace the greeting, including the full desktop
/// name. After that the clock alone sets the pace. Keep draining input so
/// a pointer move, a key or another update request can never advance it.
async fn play(
    mut sealer: Sealer,
    mut opener: Opener,
    mut input: mpsc::UnboundedReceiver<SocketMessage>,
    mut output: mpsc::Sender<SocketMessage>,
    mut chunks: mpsc::UnboundedReceiver<Vec<u8>>,
) {
    let mut client = ClientSide::default();
    let mut decoder = Some(Decoder::new());
    let mut turns = 0;
    let mut waiting = false;
    let mut bytes = Vec::new();
    let mut offset = 0;
    loop {
        if !waiting && offset < bytes.len() {
            let start = offset;
            if let Some(rfb) = &mut decoder {
                while offset < bytes.len() {
                    rfb.want_frame();
                    if rfb.feed(&bytes[offset..=offset]).is_err() {
                        return;
                    }
                    offset += 1;
                    if rfb.answered() {
                        turns += 1;
                        waiting = true;
                        break;
                    }
                }
                if turns == 4 {
                    decoder = None;
                }
            } else {
                offset = bytes.len();
            }
            let sealed =
                SocketMessage::Binary(sealer.seal(&bytes[start..offset]));
            let ready = future::poll_fn(|cx| output.poll_ready(cx)).await;
            if ready.and_then(|()| output.start_send(sealed)).is_err() {
                return;
            }
            continue;
        }
        let message = if waiting {
            input.next().await
        } else {
            match select(input.next(), chunks.next()).await {
                Either::Left((message, _)) => message,
                Either::Right((Some(chunk), _)) => {
                    bytes = chunk;
                    offset = 0;
                    continue;
                }
                Either::Right((None, _)) => return,
            }
        };
        match message {
            Some(SocketMessage::Binary(sealed)) => {
                let Ok(payload) = opener.open(sealed) else {
                    return;
                };
                waiting = waiting && client.answers(&payload) == 0;
            }
            Some(SocketMessage::Text(_)) => (),
            _ => return,
        }
    }
}

impl ClientSide {
    /// Reads `bytes` the client sent: how many of the server's turns they
    /// answer.
    fn answers(&mut self, bytes: &[u8]) -> usize {
        self.held.extend_from_slice(bytes);
        let mut answers = 0;
        while let Some((len, answer)) = self.next_message() {
            self.held.drain(..len);
            answers += usize::from(answer);
        }
        answers
    }

    /// The length of the next message, if it is held whole, and whether it
    /// answers a turn: the handshake's each do, and a request for an update.
    fn next_message(&mut self) -> Option<(usize, bool)> {
        let (len, answer) = match self.greeted {
            0 => (12, true),
            1 | 2 => (1, true),
            _ => match *self.held.first()? {
                // SetPixelFormat
                0 => (20, false),
                // SetEncodings: 4 bytes an encoding.
                2 => {
                    let n = self.held.get(2..4)?.try_into().ok()?;
                    let n = u16::from_be_bytes(n);
                    (4 + 4 * usize::from(n), false)
                }
                // FramebufferUpdateRequest
                3 => (10, true),
                // KeyEvent
                4 => (8, false),
                // PointerEvent
                5 => (6, false),
                // The client's decoder sends nothing else.
                _ => return None,
            },
        };
        if self.held.len() < len {
            return None;
        }
        self.greeted = self.greeted.saturating_add(1).min(3);
        Some((len, answer))
    }
}
