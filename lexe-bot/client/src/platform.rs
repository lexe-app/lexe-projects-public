//! What differs between the app and the browser: tasks and time, the
//! network, and storage. Everything else in the client compiles for both.
//!
//! - [`NativePlatform`](native::NativePlatform) is the app's, over tokio.
//! - `web::WebPlatform`, on wasm32, is the browser's, over its event loop.
//!
//! Nothing here needs threads: on wasm32 the futures and the platform needn't
//! be `Send`, and a task runs on the page's one thread.

use std::time::Duration;

use futures_channel::mpsc::{Receiver, UnboundedSender};
use lexe_bot_core::ids::CopyId;

#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

/// A client's hold on what its device keeps. Dropping it lets go.
pub struct Lease {
    _held: Box<dyn MaybeSendSync>,
}

impl Lease {
    pub fn new(held: impl MaybeSendSync + 'static) -> Self {
        Self {
            _held: Box::new(held),
        }
    }
}

/// The secret that is this device: its writer id and signing key. It stays
/// on the device that made it, out of backups and transfers, so that a
/// device restored from one is another device. The account's seed travels.
pub const DEVICE_SECRET: &str = "device";

/// The longest an API's request may take, its body read.
pub const HTTP_TIMEOUT: Duration = Duration::from_secs(60);
/// The longest opening a WebSocket may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// A boxed future: `Send`, except on wasm32.
#[cfg(not(target_arch = "wasm32"))]
pub type BoxFuture<'a, T> = futures_core::future::BoxFuture<'a, T>;
/// A boxed future: `Send`, except on wasm32.
#[cfg(target_arch = "wasm32")]
pub type BoxFuture<'a, T> = futures_core::future::LocalBoxFuture<'a, T>;

/// `Send + Sync`, except on wasm32.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSendSync: Send + Sync {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + Sync + ?Sized> MaybeSendSync for T {}
/// `Send + Sync`, except on wasm32.
#[cfg(target_arch = "wasm32")]
pub trait MaybeSendSync {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> MaybeSendSync for T {}

/// The services a [`Client`](crate::client::Client) runs on.
pub trait Platform: MaybeSendSync + 'static {
    // --- Tasks and time --- //

    /// Unix milliseconds.
    fn now_ms(&self) -> u64;

    /// Runs `task` to completion in the background.
    fn spawn(&self, task: BoxFuture<'static, ()>);

    /// Completes after `duration`.
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()>;

    /// Lets the platform's other work run, then completes: on the web, the
    /// event loop's, such as input and rendering.
    fn yield_now(&self) -> BoxFuture<'static, ()>;

    /// Runs `work`, which takes a while without awaiting anything, such as
    /// stretching a password, where it holds up no task if the platform has
    /// such a place.
    fn run_blocking(
        &self,
        work: Box<dyn FnOnce() + Send + 'static>,
    ) -> BoxFuture<'static, ()>;

    // --- Network --- //

    /// Makes an HTTP request.
    fn fetch(
        &self,
        request: HttpRequest,
    ) -> BoxFuture<'static, Result<HttpResponse, PlatformError>>;

    /// Opens a WebSocket to `url` (`wss://` or `ws://`), unless that takes
    /// longer than [`CONNECT_TIMEOUT`]. It closes, as if the server had
    /// closed it, on a message longer than `max_message_len`, and once it
    /// has heard nothing for `read_idle`, as a dead connection doesn't.
    fn connect(
        &self,
        url: String,
        max_message_len: usize,
        read_idle: Duration,
    ) -> BoxFuture<'static, Result<Socket, PlatformError>>;

    // --- Storage --- //

    /// The replica: its entries after sequence number `after`, in order, at
    /// most `limit` of them, and no more than take `max_bytes`, except that
    /// the first is given whatever it takes.
    fn load_log(
        &self,
        after: u64,
        limit: u32,
        max_bytes: usize,
    ) -> BoxFuture<'static, Result<Vec<Kept>, PlatformError>>;

    /// The replica's last entry, if it has any.
    fn last_log(
        &self,
    ) -> BoxFuture<'static, Result<Option<Kept>, PlatformError>>;

    /// Adds `entries`, which follow those stored, to the replica.
    fn append_log(
        &self,
        entries: Vec<Kept>,
    ) -> BoxFuture<'static, Result<(), PlatformError>>;

    /// Puts each of `entries` in place of the replica's entry of its
    /// sequence number, which it must hold, as one: a husk where a record
    /// was erased. What it replaced is overwritten where the store can.
    fn replace_log(
        &self,
        entries: Vec<Kept>,
    ) -> BoxFuture<'static, Result<(), PlatformError>>;

    /// Deletes the replica's entries, as one.
    fn clear_log(&self) -> BoxFuture<'static, Result<(), PlatformError>>;

    /// A value the client stored under `key`, such as the device's id.
    fn load(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>>;

    /// Stores `value` under `key`, or deletes the key for `None`.
    fn store(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>>;

    /// Stores each of `writes` as [`Self::store`] does, all or none.
    fn store_all(
        &self,
        writes: Vec<(String, Option<Vec<u8>>)>,
    ) -> BoxFuture<'static, Result<(), PlatformError>>;

    /// When the client keeps the account's seed across restarts, and so
    /// stays unlocked. Otherwise it keeps the seed in memory only.
    ///
    /// Secrets last as long as the rest of what is stored, except that a
    /// platform may lose them alone, and the client then starts as a new
    /// device.
    fn seed_kept(&self) -> SeedKept;

    /// A secret the client stored under `key`, such as the device's key.
    fn load_secret(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>>;

    /// Stores a secret under `key`, or deletes it for `None`.
    fn store_secret(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>>;

    /// Deletes everything stored: the copies, the replica, values and
    /// secrets. One that fails must keep the replica and values whole, so
    /// that the client can tell from a kept value that it must clear again.
    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>>;

    // --- The copies of homes' files --- //
    // Apart from the rest, as a home has what they hold: they stay out of
    // the device's backups, and the OS may delete them to make room.

    /// Each copy kept, by its sealed head.
    fn copy_heads(
        &self,
    ) -> BoxFuture<'static, Result<Vec<(CopyId, Vec<u8>)>, PlatformError>>;

    /// The sealed body of copy `id`, if it is kept.
    fn copy_body(
        &self,
        id: CopyId,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>>;

    /// Keeps `copies`, all or none, each in place of any under its id.
    fn store_copies(
        &self,
        copies: Vec<SealedCopy>,
    ) -> BoxFuture<'static, Result<(), PlatformError>>;

    /// Deletes the copies `ids`, if they are kept.
    fn remove_copies(
        &self,
        ids: Vec<CopyId>,
    ) -> BoxFuture<'static, Result<(), PlatformError>>;

    // --- The lease --- //

    /// Takes the lease on what this device keeps of the account, which one
    /// client holds at a time, so that no two write as this device: `None`
    /// while another holds it.
    fn lease(&self)
    -> BoxFuture<'static, Result<Option<Lease>, PlatformError>>;

    /// Asks the client that holds the lease to let it go, where clients can
    /// ask: on the web, but not between processes.
    fn ask_for_lease(&self);

    /// Completes once another client asks this one to let go of the lease.
    fn lease_asked(&self) -> BoxFuture<'static, ()>;

    /// Completes once another client opens what this device keeps in a
    /// newer layout, as a newer build's tab can on the web. This one then
    /// can't read it until it reloads.
    fn newer_layout(&self) -> BoxFuture<'static, ()>;
}

/// Runs `work` by [`Platform::run_blocking`], and gives back its result:
/// `None` if it never finished.
pub(crate) async fn blocking<T: Send + 'static>(
    platform: &dyn Platform,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = futures_channel::oneshot::channel();
    let work = Box::new(move || {
        let _ = tx.send(work());
    });
    platform.run_blocking(work).await;
    rx.await.ok()
}

/// A copy of a home's file or folder, as a [`Platform`] keeps it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SealedCopy {
    pub id: CopyId,
    pub head: Vec<u8>,
    /// `None` for that of the copy already kept.
    pub body: Option<Vec<u8>>,
}

/// When a [`Platform`]'s client keeps the account's seed across restarts.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SeedKept {
    /// Always, as secrets stored here are kept where only this user and app
    /// can read them, such as the OS keychain.
    Always,
    /// While this device's user chooses, as secrets stored here are kept no
    /// safer than the rest, as in a browser, which a user may share.
    Chosen,
}

/// An entry of the log, as the replica keeps it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Kept {
    pub seq: u64,
    /// When the server appended it, in unix seconds.
    pub at: u64,
    pub data: KeptData,
}

/// What the replica keeps of a record, by the model's verdict on it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KeptData {
    /// One its writer signed: sealed, as the server sent it.
    Signed(Vec<u8>),
    /// The SHA-256 of what the server sent, of one nobody signed: dropped
    /// for a signature not its writer's, or unreadable.
    Unsigned { hash: [u8; 32], dropped: bool },
    /// The entry's hash, of one its writer signed that the model rejected
    /// without counting it, as a replay: the SHA-256 of the record as the
    /// server first sent it, which its husk names once it is erased
    /// ([`erase::entry_hash`](lexe_bot_core::log::erase::entry_hash)).
    Uncounted { hash: [u8; 32] },
}

impl KeptData {
    /// What it takes in storage, in bytes.
    pub fn size(&self) -> usize {
        match self {
            Self::Signed(sealed) => sealed.len(),
            Self::Unsigned { .. } | Self::Uncounted { .. } => 32,
        }
    }

    /// Its byte for storage, then its bytes.
    pub fn kind(&self) -> (u8, &[u8]) {
        match self {
            Self::Signed(sealed) => (0, sealed),
            Self::Unsigned {
                hash,
                dropped: true,
            } => (1, hash),
            Self::Unsigned {
                hash,
                dropped: false,
            } => (2, hash),
            Self::Uncounted { hash } => (3, hash),
        }
    }

    /// From its byte for storage, and its bytes.
    pub fn from_kind(kind: u8, data: Vec<u8>) -> Option<Self> {
        let hash = || <[u8; 32]>::try_from(data.as_slice()).ok();
        match kind {
            0 => Some(Self::Signed(data)),
            1 => Some(Self::Unsigned {
                hash: hash()?,
                dropped: true,
            }),
            2 => Some(Self::Unsigned {
                hash: hash()?,
                dropped: false,
            }),
            3 => Some(Self::Uncounted { hash: hash()? }),
            _ => None,
        }
    }
}

/// An HTTP request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    /// e.g. `("authorization", "Bearer …")`.
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    /// The longest response body taken. A longer one fails, read no
    /// further where the platform can stop it.
    pub max_response_len: usize,
    /// The longest the request may take, its response's body read:
    /// [`HTTP_TIMEOUT`] for an API's.
    pub timeout: Duration,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

/// An HTTP response, whatever its status.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// An open WebSocket, as two channels.
pub struct Socket {
    /// Messages to send. Dropping it closes the socket.
    pub tx: UnboundedSender<SocketMessage>,
    /// Messages received, at most [`Self::QUEUE`] of them waiting: the
    /// socket closes on a consumer that falls further behind. It ends when
    /// the socket closes.
    pub rx: Receiver<SocketMessage>,
}

impl Socket {
    pub const QUEUE: usize = 64;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SocketMessage {
    Text(String),
    Binary(Vec<u8>),
    /// The close frame the server ended with, the socket's last message;
    /// sent, a close.
    Close {
        code: u16,
        reason: String,
    },
}

/// Why a platform service failed.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum PlatformError {
    /// No connection, or it broke.
    #[error("Network error: {0}")]
    Network(String),
    #[error("Storage error: {0}")]
    Storage(String),
    /// The server sent more than the client takes.
    #[error("The server sent more than {max} bytes")]
    TooLong { max: usize },
    /// This platform doesn't offer the service.
    #[error("Not supported on this platform: {0}")]
    Unsupported(&'static str),
    /// Storage waits on a client that has it open in an older layout, and
    /// opens once that one lets go.
    #[error("lexe.bot is open in another tab that must be reloaded first")]
    Blocked,
}

impl PlatformError {
    /// What a client finds where a newer build laid out what the device
    /// keeps, which it can't read.
    pub fn newer() -> Self {
        let message = "A newer version of lexe.bot saved the data on this \
                       device, in a form that this version can't read";
        Self::Storage(message.to_owned())
    }

    /// What a build without a secret store finds where an earlier build
    /// moved the secrets into one, as the Mac app signed for release does.
    pub fn in_store() -> Self {
        let message = "This install keeps its keys in the keychain, but \
                       this build of lexe.bot doesn't use the keychain. Open \
                       the install with a build that uses the keychain, such \
                       as the build you downloaded.";
        Self::Storage(message.to_owned())
    }
}
