//! What differs between the app and the browser: tasks and time, the
//! network, and storage. Everything else in the client compiles for both.
//!
//! - [`NativePlatform`](native::NativePlatform) is the app's, over tokio.
//! - `web::WebPlatform`, on wasm32, is the browser's, over its event loop.
//!
//! Nothing here needs threads: on wasm32 the futures and the platform needn't
//! be `Send`, and a task runs on the page's one thread.

use std::time::Duration;

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender};
use lexe_bot_core::api::LogEntry;

#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(target_arch = "wasm32")]
pub mod web;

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

    /// Opens a WebSocket to `url` (`wss://` or `ws://`), which closes, as if
    /// the server had closed it, on a message longer than
    /// `max_message_len`.
    fn connect(
        &self,
        url: String,
        max_message_len: usize,
    ) -> BoxFuture<'static, Result<Socket, PlatformError>>;

    // --- Storage --- //

    /// The replica: the log's records stored after sequence number `after`,
    /// sealed and in order, at most `limit` of them.
    fn load_log(
        &self,
        after: u64,
        limit: u32,
    ) -> BoxFuture<'static, Result<Vec<LogEntry>, PlatformError>>;

    /// The replica's last record, if it has any.
    fn last_log(
        &self,
    ) -> BoxFuture<'static, Result<Option<LogEntry>, PlatformError>>;

    /// Adds `entries`, which follow those stored, to the replica.
    fn append_log(
        &self,
        entries: Vec<LogEntry>,
    ) -> BoxFuture<'static, Result<(), PlatformError>>;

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

    /// Whether secrets stored here are kept where only this user and app
    /// can read them, such as the OS keychain. If so, the client keeps the
    /// account's seed across restarts, and stays unlocked; if not, it keeps
    /// the seed in memory only.
    fn keeps_secrets(&self) -> bool;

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

    /// Deletes everything stored: the replica, values and secrets.
    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>>;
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
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Method {
    Get,
    Post,
    Put,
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
    /// Messages received. It ends when the socket closes.
    pub rx: UnboundedReceiver<SocketMessage>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SocketMessage {
    Text(String),
    Binary(Vec<u8>),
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
}
