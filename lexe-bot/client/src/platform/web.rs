//! The browser's platform, over its event loop. It also runs in Node, which
//! has the same timers and clock.

use std::time::Duration;

use lexe_bot_core::api::LogEntry;
use wasm_bindgen::{JsCast, prelude::*};

use crate::platform::{
    BoxFuture, HttpRequest, HttpResponse, Platform, PlatformError, Socket,
};

/// The browser's [`Platform`]: tasks on the page's event loop.
// TODO(ai): The network and storage: fetch, WebSocket and IndexedDB.
pub struct WebPlatform;

#[wasm_bindgen]
extern "C" {
    /// The global `setTimeout`, in a window, a worker or Node.
    #[wasm_bindgen(js_name = setTimeout)]
    fn set_timeout(callback: &js_sys::Function, millis: f64) -> JsValue;
}

impl Platform for WebPlatform {
    fn now_ms(&self) -> u64 {
        // Whole milliseconds since 1970: exact in an f64.
        js_sys::Date::now() as u64
    }

    fn spawn(&self, task: BoxFuture<'static, ()>) {
        wasm_bindgen_futures::spawn_local(task);
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let millis = duration.as_secs_f64() * 1000.0;
        let timeout = js_sys::Promise::new(&mut |resolve, _reject| {
            set_timeout(resolve.unchecked_ref(), millis);
        });
        Box::pin(async move {
            // A timer's promise never rejects.
            let _ = wasm_bindgen_futures::JsFuture::from(timeout).await;
        })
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

fn unsupported<T: 'static>(
    what: &'static str,
) -> BoxFuture<'static, Result<T, PlatformError>> {
    Box::pin(async move { Err(PlatformError::Unsupported(what)) })
}
