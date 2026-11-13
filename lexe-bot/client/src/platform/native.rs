//! The app's platform, over tokio.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lexe_bot_core::api::LogEntry;
use tokio::runtime::Handle;

use crate::platform::{
    BoxFuture, HttpRequest, HttpResponse, Platform, PlatformError, Socket,
};

/// The app's [`Platform`]: tasks on a tokio runtime.
// TODO(ai): The network and storage: reqwest, tokio-tungstenite, SQLite and
// the keychain.
pub struct NativePlatform {
    runtime: Handle,
}

impl NativePlatform {
    /// Spawns tasks on `runtime`, which needs its timer enabled.
    pub fn new(runtime: Handle) -> Self {
        Self { runtime }
    }
}

impl Platform for NativePlatform {
    fn now_ms(&self) -> u64 {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("The clock is after 1970");
        u64::try_from(since_epoch.as_millis()).expect("Before the year 500M")
    }

    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.runtime.spawn(task);
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        Box::pin(tokio::time::sleep(duration))
    }

    fn fetch(
        &self,
        _request: HttpRequest,
    ) -> BoxFuture<'static, Result<HttpResponse, PlatformError>> {
        unsupported("HTTP")
    }

    fn connect(
        &self,
        _url: String,
    ) -> BoxFuture<'static, Result<Socket, PlatformError>> {
        unsupported("WebSockets")
    }

    fn load_log(
        &self,
    ) -> BoxFuture<'static, Result<Vec<LogEntry>, PlatformError>> {
        unsupported("the replica")
    }

    fn append_log(
        &self,
        _entries: Vec<LogEntry>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        unsupported("the replica")
    }

    fn load(
        &self,
        _key: &'static str,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        unsupported("storage")
    }

    fn store(
        &self,
        _key: &'static str,
        _value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        unsupported("storage")
    }

    fn load_secret(
        &self,
        _key: &'static str,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        unsupported("secrets")
    }

    fn store_secret(
        &self,
        _key: &'static str,
        _value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        unsupported("secrets")
    }

    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        unsupported("storage")
    }
}

fn unsupported<T: Send + 'static>(
    what: &'static str,
) -> BoxFuture<'static, Result<T, PlatformError>> {
    Box::pin(async move { Err(PlatformError::Unsupported(what)) })
}
