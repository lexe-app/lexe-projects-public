//! The browser's platform: tasks on the page's event loop, the global
//! `fetch` and `WebSocket`, and storage in IndexedDB. A browser keeps nothing
//! safer than the page that reads it, so secrets go to IndexedDB too, as they
//! are, and the client keeps the account's seed there only while this
//! browser's user chooses to.
//!
//! It runs in a window, a worker, or Node, which has the same timers, clock,
//! `fetch` and `WebSocket`, but no IndexedDB.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use futures_channel::{mpsc, oneshot};
use futures_util::{
    StreamExt,
    future::{self, Either},
};
use js_sys::{Promise, Uint8Array};
use lexe_bot_core::ids::CopyId;
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortSignal, BinaryType, BroadcastChannel, CloseEvent, Headers, IdbCursor,
    IdbCursorDirection, IdbCursorWithValue, IdbDatabase, IdbFactory,
    IdbKeyRange, IdbObjectStore, IdbOpenDbRequest, IdbRequest, IdbTransaction,
    IdbTransactionMode, IdbVersionChangeEvent, MessageChannel, MessageEvent,
    ReadableStreamDefaultReader, Request, RequestInit, Response, WebSocket,
};

use crate::platform::{
    BoxFuture, CONNECT_TIMEOUT, HttpRequest, HttpResponse, Kept, KeptData,
    Lease, Method, Platform, PlatformError, SealedCopy, SeedKept, Socket,
    SocketMessage,
};

/// The browser's [`Platform`].
#[derive(Default)]
pub struct WebPlatform {
    db: Rc<RefCell<Database>>,
    /// Whether, where there are no Web Locks, every client gets a stand-in
    /// lease, as a test asks for: [`Self::with_test_lease`].
    test_lease: bool,
}

/// The database, as this tab has it.
#[derive(Default)]
struct Database {
    state: DbState,
    /// Told once a newer build in another tab opens the database.
    newer_layout: Vec<oneshot::Sender<()>>,
}

#[derive(Default)]
enum DbState {
    /// Not opened yet, or its last open failed.
    #[default]
    Closed,
    /// Opening, while another tab has it open in an older layout.
    Blocked,
    Open(IdbDatabase),
    /// In a newer build's layout, which this one can't read until a clear.
    Newer,
}

#[wasm_bindgen]
extern "C" {
    /// The global `setTimeout`.
    #[wasm_bindgen(js_name = setTimeout)]
    fn set_timeout(callback: &js_sys::Function, millis: f64) -> JsValue;

    /// The global `fetch`.
    #[wasm_bindgen(js_name = fetch)]
    fn fetch_request(request: &Request) -> Promise;
}

impl WebPlatform {
    const DB_NAME: &str = "lexe-bot";
    const DB_VERSION: u32 = 3;
    /// The Web Lock that is the lease, and the channel that asks for it.
    const LEASE: &str = "lexe-bot";
    const LOG: &str = "replica";
    const KV: &str = "kv";
    const SECRETS: &str = "secrets";
    /// Each copy's head and body, under `head/` and `body/` and its id.
    const COPIES: &str = "copies";
    const STORES: [&str; 4] =
        [Self::LOG, Self::KV, Self::SECRETS, Self::COPIES];

    pub fn new() -> Self {
        Self::default()
    }

    /// A platform for tests in Node, which has no Web Locks: there, every
    /// client gets the lease, as none may in a browser.
    pub fn with_test_lease() -> Self {
        Self {
            test_lease: true,
            ..Self::default()
        }
    }

    /// The page's Web Locks, where it has them.
    fn locks() -> Option<JsValue> {
        let navigator =
            js_sys::Reflect::get(&js_sys::global(), &"navigator".into())
                .ok()?;
        let locks = js_sys::Reflect::get(&navigator, &"locks".into()).ok()?;
        (!locks.is_undefined()).then_some(locks)
    }

    /// The database, opened and set up on first use. While another tab has
    /// it open in an older layout, this fails with
    /// [`PlatformError::Blocked`], and the open goes on, to be used once
    /// the other lets go.
    async fn database(
        db: Rc<RefCell<Database>>,
    ) -> Result<IdbDatabase, PlatformError> {
        match &db.borrow().state {
            DbState::Closed => (),
            DbState::Blocked => return Err(PlatformError::Blocked),
            DbState::Open(opened) => return Ok(opened.clone()),
            DbState::Newer => return Err(PlatformError::newer()),
        }
        let open = Self::factory()?
            .open_with_u32(Self::DB_NAME, Self::DB_VERSION)
            .map_err(storage)?;
        let upgrade = Closure::<dyn FnMut(IdbVersionChangeEvent)>::new({
            let open = open.clone();
            move |event: IdbVersionChangeEvent| {
                // Aborted, the open fails, and the database stays as it was.
                if Self::upgrade(&open, event.old_version()).is_err()
                    && let Some(tx) = open.transaction()
                {
                    let _ = tx.abort();
                }
            }
        });
        open.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
        let (blocked, held_up) = oneshot::channel();
        let on_blocked = Closure::once(move || {
            let _ = blocked.send(());
        });
        open.set_onblocked(Some(on_blocked.as_ref().unchecked_ref()));

        let opening = Box::pin({
            let db = db.clone();
            async move {
                let opened = helpers::done(&open).await;
                open.set_onupgradeneeded(None);
                open.set_onblocked(None);
                drop((upgrade, on_blocked));
                let newer = matches!(
                    open.error(),
                    Ok(Some(error)) if error.name() == "VersionError"
                );
                let (state, opened) = match opened {
                    Ok(opened) => {
                        let opened = opened.unchecked_into::<IdbDatabase>();
                        Self::close_for_newer(&db, &opened);
                        (DbState::Open(opened.clone()), Ok(opened))
                    }
                    Err(_) if newer =>
                        (DbState::Newer, Err(PlatformError::newer())),
                    Err(e) => (DbState::Closed, Err(e)),
                };
                db.borrow_mut().state = state;
                opened
            }
        });
        match future::select(opening, held_up).await {
            Either::Left((opened, _)) => opened,
            Either::Right((_, opening)) => {
                db.borrow_mut().state = DbState::Blocked;
                wasm_bindgen_futures::spawn_local(async move {
                    let _ = opening.await;
                });
                Err(PlatformError::Blocked)
            }
        }
    }

    /// Lays out the database that `open` upgrades from version `old`.
    fn upgrade(open: &IdbOpenDbRequest, old: f64) -> Result<(), JsValue> {
        let db = open.result()?.unchecked_into::<IdbDatabase>();
        let old = old as u32;
        if old == 0 {
            for name in Self::STORES {
                db.create_object_store(name)?;
            }
            return Ok(());
        }
        // compat: Version 1, from before the replica, kept the log in `log`.
        if old < 2 {
            db.delete_object_store("log")?;
            db.create_object_store(Self::LOG)?;
        }
        // compat: Version 2 is from before the copies of homes' files.
        if old < 3 {
            db.create_object_store(Self::COPIES)?;
        }
        Ok(())
    }

    /// Closes `opened` once another tab asks to open it in a newer layout,
    /// which waits until then, and tells the `newer_layout` waiters. Deleted
    /// from another tab, it is opened anew at its next use.
    fn close_for_newer(db: &Rc<RefCell<Database>>, opened: &IdbDatabase) {
        let db = Rc::downgrade(db);
        let closing = opened.clone();
        let on_change =
            Closure::once_into_js(move |event: IdbVersionChangeEvent| {
                closing.close();
                let Some(db) = db.upgrade() else { return };
                let mut db = db.borrow_mut();
                if event.new_version().is_none() {
                    db.state = DbState::Closed;
                    return;
                }
                db.state = DbState::Newer;
                for waiter in db.newer_layout.drain(..) {
                    let _ = waiter.send(());
                }
            });
        opened.set_onversionchange(Some(on_change.unchecked_ref()));
    }

    /// Deletes the database, which its next use opens anew.
    async fn delete(db: Rc<RefCell<Database>>) -> Result<(), PlatformError> {
        let deleting = Self::factory()?
            .delete_database(Self::DB_NAME)
            .map_err(storage)?;
        helpers::done(&deleting).await?;
        db.borrow_mut().state = DbState::Closed;
        Ok(())
    }

    /// The page's IndexedDB.
    fn factory() -> Result<IdbFactory, PlatformError> {
        js_sys::Reflect::get(&js_sys::global(), &"indexedDB".into())
            .ok()
            .and_then(|factory| factory.dyn_into::<IdbFactory>().ok())
            .ok_or(PlatformError::Unsupported("IndexedDB"))
    }

    /// Runs `operation` on object store `name` in a transaction of `mode`,
    /// and waits for the transaction to commit.
    fn with_store<T: 'static>(
        &self,
        name: &'static str,
        mode: IdbTransactionMode,
        operation: impl AsyncFnOnce(IdbObjectStore) -> Result<T, PlatformError>
        + 'static,
    ) -> BoxFuture<'static, Result<T, PlatformError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let db = Self::database(db).await?;
            let tx = db
                .transaction_with_str_and_mode(name, mode)
                .map_err(storage)?;
            let store = tx.object_store(name).map_err(storage)?;
            let committed = helpers::committed(&tx);
            let result = operation(store).await;
            if result.is_err() {
                let _ = tx.abort();
                return result;
            }
            committed.await?;
            result
        })
    }

    fn get(
        &self,
        name: &'static str,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        let mode = IdbTransactionMode::Readonly;
        self.with_store(name, mode, async move |store| {
            let request = store.get(&key.into()).map_err(storage)?;
            let value = helpers::done(&request).await?;
            let found = !value.is_undefined();
            Ok(found.then(|| Uint8Array::new(&value).to_vec()))
        })
    }

    fn set(
        &self,
        name: &'static str,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.set_all(name, vec![(key, value)])
    }

    /// Sets or deletes each key of `writes` in store `name`, in one
    /// transaction, which commits only if every request succeeds.
    fn set_all(
        &self,
        name: &'static str,
        writes: Vec<(String, Option<Vec<u8>>)>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let mode = IdbTransactionMode::Readwrite;
        self.with_store(name, mode, async move |store| {
            let mut last = None;
            for (key, value) in writes {
                let key = JsValue::from(key);
                let request = match value {
                    Some(value) => {
                        let value = Uint8Array::from(value.as_slice());
                        store.put_with_key(&value, &key)
                    }
                    None => store.delete(&key),
                };
                last = Some(request.map_err(storage)?);
            }
            // A transaction's requests complete in order, and one that
            // fails aborts the rest.
            match last {
                Some(last) => helpers::done(&last).await.map(drop),
                None => Ok(()),
            }
        })
    }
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
        let timeout = Promise::new(&mut |resolve, _reject| {
            set_timeout(&resolve, millis);
        });
        Box::pin(async move {
            // A timer's promise never rejects.
            let _ = JsFuture::from(timeout).await;
        })
    }

    /// A message posted to a port arrives as a task of its own, after what
    /// the event loop has queued, without the delay that browsers add to
    /// nested timers.
    fn yield_now(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {
            let channel = MessageChannel::new().expect("A message channel");
            let arrived = Promise::new(&mut |resolve, _reject| {
                channel.port1().set_onmessage(Some(&resolve));
            });
            let posted = channel.port2().post_message(&JsValue::UNDEFINED);
            posted.expect("Undefined posts");
            // The message's promise never rejects.
            let _ = JsFuture::from(arrived).await;
            // Node keeps running while a port listens.
            channel.port1().close();
        })
    }

    /// The page has one thread, so `work` runs at once.
    fn run_blocking(
        &self,
        work: Box<dyn FnOnce() + Send + 'static>,
    ) -> BoxFuture<'static, ()> {
        work();
        Box::pin(async {})
    }

    fn fetch(
        &self,
        request: HttpRequest,
    ) -> BoxFuture<'static, Result<HttpResponse, PlatformError>> {
        Box::pin(async move {
            let max = request.max_response_len;
            let init = RequestInit::new();
            init.set_method(match request.method {
                Method::Get => "GET",
                Method::Post => "POST",
                Method::Put => "PUT",
                Method::Delete => "DELETE",
            });
            let headers = Headers::new().map_err(network)?;
            for (name, value) in &request.headers {
                headers.append(name, value).map_err(network)?;
            }
            init.set_headers(&headers);
            if let Some(body) = &request.body {
                init.set_body(&Uint8Array::from(body.as_slice()));
            }
            // The deadline covers the body's read too.
            let timeout = request.timeout.as_millis() as u32;
            init.set_signal(Some(&AbortSignal::timeout_with_u32(timeout)));
            let request = Request::new_with_str_and_init(&request.url, &init)
                .map_err(network)?;
            let response = JsFuture::from(fetch_request(&request))
                .await
                .map_err(network)?
                .unchecked_into::<Response>();
            // The body is read as it arrives, and given up past `max`,
            // sooner if its length says so first.
            let declared = response.headers().get("content-length").ok();
            let declared = declared.flatten().and_then(|len| len.parse().ok());
            if declared.is_some_and(|len: usize| len > max) {
                return Err(PlatformError::TooLong { max });
            }
            let mut body = Vec::new();
            if let Some(stream) = response.body() {
                let reader = stream.get_reader();
                let reader =
                    reader.unchecked_into::<ReadableStreamDefaultReader>();
                loop {
                    let chunk = JsFuture::from(reader.read()).await;
                    let chunk = chunk.map_err(network)?;
                    let field = |name: &str| {
                        js_sys::Reflect::get(&chunk, &name.into())
                            .map_err(network)
                    };
                    if field("done")?.as_bool().unwrap_or(true) {
                        break;
                    }
                    let value = field("value")?.unchecked_into::<Uint8Array>();
                    if body.len() + value.length() as usize > max {
                        let _ = reader.cancel();
                        return Err(PlatformError::TooLong { max });
                    }
                    body.extend(value.to_vec());
                }
            }
            Ok(HttpResponse {
                status: response.status(),
                body,
            })
        })
    }

    /// A browser takes the whole of a message before the page sees it, so
    /// a message too long closes the socket once it has arrived.
    fn connect(
        &self,
        url: String,
        max_message_len: usize,
        read_idle: Duration,
    ) -> BoxFuture<'static, Result<Socket, PlatformError>> {
        Box::pin(async move {
            let socket = WebSocket::new(&url).map_err(network)?;
            socket.set_binary_type(BinaryType::Arraybuffer);
            let (in_tx, in_rx) = mpsc::channel(Socket::QUEUE);
            let (out_tx, out_rx) = mpsc::unbounded();

            // Hand on what arrives, and end the stream when the socket closes.
            let in_tx = Rc::new(RefCell::new(Some(in_tx)));
            let heard = Rc::new(Cell::new(js_sys::Date::now()));
            let on_message = Closure::<dyn FnMut(MessageEvent)>::new({
                let in_tx = in_tx.clone();
                let heard = heard.clone();
                let socket = socket.clone();
                move |event: MessageEvent| {
                    heard.set(js_sys::Date::now());
                    let data = event.data();
                    let too_long = || {
                        in_tx.borrow_mut().take();
                        let _ = socket.close();
                    };
                    // Checked before the message is copied into wasm memory:
                    // a string's UTF-16 units each take at least a byte as
                    // UTF-8, and its UTF-8 is checked once copied.
                    let len = match data.dyn_ref::<js_sys::JsString>() {
                        Some(text) => text.length() as usize,
                        None => data
                            .dyn_ref::<js_sys::ArrayBuffer>()
                            .map_or(0, |buffer| buffer.byte_length() as usize),
                    };
                    if len > max_message_len {
                        return too_long();
                    }
                    let message = match data.as_string() {
                        Some(text) => SocketMessage::Text(text),
                        None => SocketMessage::Binary(
                            Uint8Array::new(&data).to_vec(),
                        ),
                    };
                    let len = match &message {
                        SocketMessage::Text(text) => text.len(),
                        SocketMessage::Binary(data) => data.len(),
                        SocketMessage::Close { .. } => 0,
                    };
                    if len > max_message_len {
                        return too_long();
                    }
                    // A consumer too far behind loses the socket.
                    let mut in_tx = in_tx.borrow_mut();
                    let sent = in_tx.as_mut().map(|tx| tx.try_send(message));
                    if sent.is_some_and(|sent| sent.is_err()) {
                        in_tx.take();
                        let _ = socket.close();
                    }
                }
            });
            let on_close = Closure::<dyn FnMut(CloseEvent)>::new({
                let in_tx = in_tx.clone();
                move |event: CloseEvent| {
                    let Some(mut in_tx) = in_tx.borrow_mut().take() else {
                        return;
                    };
                    let _ = in_tx.try_send(SocketMessage::Close {
                        code: event.code(),
                        reason: event.reason(),
                    });
                }
            });
            socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
            socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));

            let opened = Promise::new(&mut |resolve, reject| {
                socket.set_onopen(Some(&resolve));
                socket.set_onerror(Some(&reject));
                set_timeout(&reject, CONNECT_TIMEOUT.as_millis() as f64);
            });
            if JsFuture::from(opened).await.is_err() {
                helpers::let_go(&socket);
                let error = format!("{url} refused, or took too long to open");
                return Err(PlatformError::Network(error));
            }
            socket.set_onopen(None);
            socket.set_onerror(None);

            // A page sees no pings, so the server's keepalive messages are
            // what it hears of a socket that is alive.
            let open = in_tx.clone();
            wasm_bindgen_futures::spawn_local({
                let socket = socket.clone();
                let read_idle = read_idle.as_millis() as f64;
                async move {
                    while in_tx.borrow().is_some() {
                        let tick = Promise::new(&mut |resolve, _reject| {
                            set_timeout(&resolve, read_idle / 2.0);
                        });
                        let _ = JsFuture::from(tick).await;
                        if js_sys::Date::now() - heard.get() > read_idle {
                            in_tx.borrow_mut().take();
                            let _ = socket.close();
                        }
                    }
                }
            });

            // Send what the client sends, and close once it's done. The
            // browser may still fire an event after `close`, so the handlers
            // are unset before their closures go, with this task.
            wasm_bindgen_futures::spawn_local(async move {
                let mut out_rx = out_rx;
                while let Some(message) = out_rx.next().await {
                    let sent = match message {
                        SocketMessage::Text(text) =>
                            socket.send_with_str(&text),
                        SocketMessage::Binary(data) =>
                            socket.send_with_u8_array(&data),
                        SocketMessage::Close { .. } => break,
                    };
                    if sent.is_err() {
                        break;
                    }
                }
                open.borrow_mut().take();
                helpers::let_go(&socket);
                drop((on_message, on_close));
            });

            Ok(Socket {
                tx: out_tx,
                rx: in_rx,
            })
        })
    }

    /// Through a cursor, so that a page stops at its bytes before more is
    /// read.
    fn load_log(
        &self,
        after: u64,
        limit: u32,
        max_bytes: usize,
    ) -> BoxFuture<'static, Result<Vec<Kept>, PlatformError>> {
        let mode = IdbTransactionMode::Readonly;
        self.with_store(Self::LOG, mode, async move |store| {
            let after = JsValue::from(after as f64);
            let range = IdbKeyRange::lower_bound_with_open(&after, true)
                .map_err(storage)?;
            let request =
                store.open_cursor_with_range(&range).map_err(storage)?;
            let mut entries = Vec::new();
            let mut bytes = 0;
            while entries.len() < limit as usize {
                let cursor = helpers::done(&request).await?;
                let Ok(cursor) = cursor.dyn_into::<IdbCursorWithValue>() else {
                    break;
                };
                let entry = helpers::entry(&cursor.value().map_err(storage)?)?;
                bytes += entry.data.size();
                if bytes > max_bytes && !entries.is_empty() {
                    break;
                }
                entries.push(entry);
                cursor.continue_().map_err(storage)?;
            }
            Ok(entries)
        })
    }

    fn last_log(
        &self,
    ) -> BoxFuture<'static, Result<Option<Kept>, PlatformError>> {
        let mode = IdbTransactionMode::Readonly;
        self.with_store(Self::LOG, mode, async move |store| {
            let prev = IdbCursorDirection::Prev;
            let request = store
                .open_cursor_with_range_and_direction(&JsValue::NULL, prev)
                .map_err(storage)?;
            let cursor = helpers::done(&request).await?;
            let Ok(cursor) = cursor.dyn_into::<IdbCursorWithValue>() else {
                return Ok(None);
            };
            helpers::entry(&cursor.value().map_err(storage)?).map(Some)
        })
    }

    fn append_log(
        &self,
        entries: Vec<Kept>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let mode = IdbTransactionMode::Readwrite;
        self.with_store(Self::LOG, mode, async move |store| {
            let next = helpers::last_seq(&store).await? + 1;

            // Every add is made before any is awaited, so that none finds the
            // transaction committed.
            let mut adds = Vec::new();
            for (expected, entry) in (next..).zip(&entries) {
                if entry.seq != expected {
                    let message = format!("The replica wants {expected} next");
                    return Err(PlatformError::Storage(message));
                }
                let key = JsValue::from(entry.seq as f64);
                let value = helpers::entry_value(entry);
                adds.push(store.add_with_key(&value, &key).map_err(storage)?);
            }
            for add in adds {
                helpers::done(&add).await?;
            }
            Ok(())
        })
    }

    /// The replica holds every entry up to its last, so an entry it holds
    /// is one no later than that. A browser frees what an entry held as it
    /// sees fit.
    fn replace_log(
        &self,
        entries: Vec<Kept>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let mode = IdbTransactionMode::Readwrite;
        self.with_store(Self::LOG, mode, async move |store| {
            let last = helpers::last_seq(&store).await?;
            let missing = entries.iter().find(|e| !(1..=last).contains(&e.seq));
            if let Some(Kept { seq, .. }) = missing {
                let message = format!("The replica holds no entry {seq}");
                return Err(PlatformError::Storage(message));
            }

            // Every put is made before any is awaited, as in `append_log`.
            let mut puts = Vec::new();
            for entry in &entries {
                let key = JsValue::from(entry.seq as f64);
                let value = helpers::entry_value(entry);
                puts.push(store.put_with_key(&value, &key).map_err(storage)?);
            }
            for put in puts {
                helpers::done(&put).await?;
            }
            Ok(())
        })
    }

    fn clear_log(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        let mode = IdbTransactionMode::Readwrite;
        self.with_store(Self::LOG, mode, async |store| {
            let request = store.clear().map_err(storage)?;
            helpers::done(&request).await.map(drop)
        })
    }

    fn load(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        self.get(Self::KV, key)
    }

    fn store(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.set(Self::KV, key, value)
    }

    fn store_all(
        &self,
        writes: Vec<(String, Option<Vec<u8>>)>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.set_all(Self::KV, writes)
    }

    fn seed_kept(&self) -> SeedKept {
        SeedKept::Chosen
    }

    fn load_secret(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        self.get(Self::SECRETS, key)
    }

    fn store_secret(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.set(Self::SECRETS, key, value)
    }

    /// Every store in one transaction, so that a clear that fails leaves
    /// all as it was. IndexedDB runs the transactions on a store in the
    /// order they were made, so what was asked before this is cleared with
    /// the rest. A newer build's database, which this one can't open, is
    /// deleted.
    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        let db = self.db.clone();
        Box::pin(async move {
            let opened = Self::database(db.clone()).await;
            if matches!(db.borrow().state, DbState::Newer) {
                return Self::delete(db).await;
            }
            let db = opened?;
            let stores = Self::STORES.map(JsValue::from).into_iter();
            let stores = stores.collect::<js_sys::Array>();
            let mode = IdbTransactionMode::Readwrite;
            let tx = db
                .transaction_with_str_sequence_and_mode(&stores, mode)
                .map_err(storage)?;
            let committed = helpers::committed(&tx);
            for name in Self::STORES {
                let store = tx.object_store(name).map_err(storage)?;
                store.clear().map_err(storage)?;
            }
            committed.await
        })
    }

    fn copy_heads(
        &self,
    ) -> BoxFuture<'static, Result<Vec<(CopyId, Vec<u8>)>, PlatformError>> {
        let mode = IdbTransactionMode::Readonly;
        self.with_store(Self::COPIES, mode, async move |store| {
            // `0` follows `/`.
            let [from, to] = ["head/", "head0"].map(JsValue::from);
            let range = IdbKeyRange::bound(&from, &to).map_err(storage)?;
            let request =
                store.open_cursor_with_range(&range).map_err(storage)?;
            let mut heads = Vec::new();
            loop {
                let cursor = helpers::done(&request).await?;
                let Ok(cursor) = cursor.dyn_into::<IdbCursorWithValue>() else {
                    return Ok(heads);
                };
                let key = cursor.key().map_err(storage)?.as_string();
                let id = key.as_deref().and_then(|k| k.strip_prefix("head/"));
                if let Some(id) = id.and_then(|id| id.parse().ok()) {
                    let head = cursor.value().map_err(storage)?;
                    heads.push((id, Uint8Array::new(&head).to_vec()));
                }
                cursor.continue_().map_err(storage)?;
            }
        })
    }

    fn copy_body(
        &self,
        id: CopyId,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        self.get(Self::COPIES, format!("body/{id}"))
    }

    fn store_copies(
        &self,
        copies: Vec<SealedCopy>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let writes =
            copies
                .into_iter()
                .flat_map(|SealedCopy { id, head, body }| {
                    let head = (format!("head/{id}"), Some(head));
                    let body =
                        body.map(|body| (format!("body/{id}"), Some(body)));
                    [Some(head), body].into_iter().flatten()
                });
        self.set_all(Self::COPIES, writes.collect())
    }

    fn remove_copies(
        &self,
        ids: Vec<CopyId>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let keys = ids.iter().flat_map(|id| {
            [format!("head/{id}"), format!("body/{id}")].map(|key| (key, None))
        });
        self.set_all(Self::COPIES, keys.collect())
    }

    /// A Web Lock, held until the promise its callback gives settles, which
    /// dropping the lease does. A browser without Web Locks is unsupported,
    /// as it can't keep two tabs from writing as the same device.
    fn lease(
        &self,
    ) -> BoxFuture<'static, Result<Option<Lease>, PlatformError>> {
        let test_lease = self.test_lease;
        Box::pin(async move {
            let Some(locks) = Self::locks() else {
                return match test_lease {
                    true => Ok(Some(Lease::new(()))),
                    false => Err(PlatformError::Unsupported(
                        "Web Locks, without which this browser can't keep \
                         the account open in one tab at a time",
                    )),
                };
            };
            let mut release = None;
            let held = Promise::new(&mut |resolve, _reject| {
                release = Some(resolve);
            });
            let release = release.expect("Set at once");
            let (granted, got) = oneshot::channel();
            let callback = Closure::once_into_js(move |lock: JsValue| {
                let granted_now = !lock.is_null();
                let _ = granted.send(granted_now);
                match granted_now {
                    true => JsValue::from(held),
                    false => JsValue::UNDEFINED,
                }
            });
            let options = js_sys::Object::new();
            let available = js_sys::Reflect::set(
                &options,
                &"ifAvailable".into(),
                &JsValue::TRUE,
            );
            available.map_err(storage)?;
            let request = js_sys::Reflect::get(&locks, &"request".into());
            let request = request.map_err(storage)?;
            let request = request.unchecked_into::<js_sys::Function>();
            let name = JsValue::from(Self::LEASE);
            request
                .call3(&locks, &name, &options, &callback)
                .map_err(storage)?;
            match got.await {
                Ok(true) => Ok(Some(Lease::new(WebLease(release)))),
                _ => Ok(None),
            }
        })
    }

    fn ask_for_lease(&self) {
        if Self::locks().is_none() {
            return;
        }
        if let Ok(channel) = BroadcastChannel::new(Self::LEASE) {
            let _ = channel.post_message(&"release".into());
            channel.close();
        }
    }

    fn newer_layout(&self) -> BoxFuture<'static, ()> {
        let (waiter, heard) = oneshot::channel();
        self.db.borrow_mut().newer_layout.push(waiter);
        Box::pin(async {
            if heard.await.is_err() {
                future::pending::<()>().await;
            }
        })
    }

    /// Where there are no Web Locks, nobody asks; Node, besides, would keep
    /// running while a channel listens.
    fn lease_asked(&self) -> BoxFuture<'static, ()> {
        let channel = match Self::locks() {
            Some(_) => BroadcastChannel::new(Self::LEASE).ok(),
            None => None,
        };
        let Some(channel) = channel else {
            return Box::pin(future::pending());
        };
        // A demo may drop the wait without receiving a request.
        struct Requests(BroadcastChannel);
        impl Drop for Requests {
            fn drop(&mut self) {
                self.0.close();
            }
        }
        Box::pin(async move {
            let requests = Requests(channel);
            let asked = Promise::new(&mut |resolve, _reject| {
                requests.0.set_onmessage(Some(&resolve));
            });
            let _ = JsFuture::from(asked).await;
        })
    }
}

/// A held Web Lock, which dropping lets go.
struct WebLease(js_sys::Function);

impl Drop for WebLease {
    fn drop(&mut self) {
        let _ = self.0.call0(&JsValue::NULL);
    }
}

fn network(error: JsValue) -> PlatformError {
    PlatformError::Network(helpers::describe(&error))
}

fn storage(error: JsValue) -> PlatformError {
    PlatformError::Storage(helpers::describe(&error))
}

mod helpers {
    use super::*;

    /// Unsets `socket`'s handlers, then closes it: what the browser fires
    /// after that reaches no closure, so its closures may then be dropped.
    pub(super) fn let_go(socket: &WebSocket) {
        socket.set_onopen(None);
        socket.set_onerror(None);
        socket.set_onmessage(None);
        socket.set_onclose(None);
        let _ = socket.close();
    }

    /// The sequence number of the replica's last entry in `store`, or 0 if
    /// it holds none.
    pub(super) async fn last_seq(
        store: &IdbObjectStore,
    ) -> Result<u64, PlatformError> {
        let prev = IdbCursorDirection::Prev;
        let request = store
            .open_key_cursor_with_range_and_direction(&JsValue::NULL, prev)
            .map_err(storage)?;
        let cursor = done(&request).await?;
        let last = match cursor.dyn_into::<IdbCursor>() {
            Ok(cursor) => cursor.key().map_err(storage)?.as_f64(),
            Err(_) => None,
        };
        Ok(last.map_or(0, |last| last as u64))
    }

    /// What `request` gave, once it succeeds.
    pub(super) async fn done(
        request: &IdbRequest,
    ) -> Result<JsValue, PlatformError> {
        let finished = Promise::new(&mut |resolve, reject| {
            request.set_onsuccess(Some(&resolve));
            request.set_onerror(Some(&reject));
        });
        let finished = JsFuture::from(finished).await;
        request.set_onsuccess(None);
        request.set_onerror(None);
        match finished {
            Ok(_) => request.result().map_err(storage),
            Err(_) => Err(match request.error() {
                Ok(Some(error)) => PlatformError::Storage(error.message()),
                _ => PlatformError::Storage("A request failed".to_owned()),
            }),
        }
    }

    /// Completes once `tx` commits, or fails if it aborts.
    pub(super) fn committed(
        tx: &IdbTransaction,
    ) -> impl Future<Output = Result<(), PlatformError>> + use<> {
        let finished = Promise::new(&mut |resolve, reject| {
            tx.set_oncomplete(Some(&resolve));
            tx.set_onerror(Some(&reject));
            tx.set_onabort(Some(&reject));
        });
        async move {
            JsFuture::from(finished).await.map(drop).map_err(|_| {
                PlatformError::Storage("A transaction failed".to_owned())
            })
        }
    }

    /// A replica entry as stored: its sequence number and time, 8 bytes
    /// each, big-endian, then its data's kind byte and bytes.
    pub(super) fn entry_value(entry: &Kept) -> Uint8Array {
        let (kind, data) = entry.data.kind();
        let bytes = [
            entry.seq.to_be_bytes().as_slice(),
            &entry.at.to_be_bytes(),
            &[kind],
            data,
        ]
        .concat();
        Uint8Array::from(bytes.as_slice())
    }

    pub(super) fn entry(value: &JsValue) -> Result<Kept, PlatformError> {
        let bytes = Uint8Array::new(value).to_vec();
        let malformed = || PlatformError::Storage("A malformed entry".into());
        let (seq, rest) =
            bytes.split_first_chunk::<8>().ok_or_else(malformed)?;
        let (at, rest) = rest.split_first_chunk::<8>().ok_or_else(malformed)?;
        let (kind, data) = rest.split_first().ok_or_else(malformed)?;
        let data = KeptData::from_kind(*kind, data.to_vec());
        Ok(Kept {
            seq: u64::from_be_bytes(*seq),
            at: u64::from_be_bytes(*at),
            data: data.ok_or_else(malformed)?,
        })
    }

    /// A JS error's message, or the value as JS prints it.
    pub(super) fn describe(error: &JsValue) -> String {
        error
            .dyn_ref::<js_sys::Error>()
            .map(|error| String::from(error.message()))
            .or_else(|| error.as_string())
            .unwrap_or_else(|| format!("{error:?}"))
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use wasm_bindgen_test::wasm_bindgen_test;

    use super::*;
    use crate::platform::HTTP_TIMEOUT;

    #[wasm_bindgen(inline_js = r#"
        const http = globalThis.process?.getBuiltinModule?.("node:http");
        const crypto = globalThis.process?.getBuiltinModule?.("node:crypto");
        const errors = [];

        // Under Node, a WebSocket server on localhost that, once a client
        // connects, sends to it every few milliseconds whatever the client
        // does, then closes it after 300 ms; and records every error that
        // nothing caught, as a page's `pageerror` would. Null elsewhere.
        export function chattySocket() {
            if (!http) return Promise.resolve(null);
            process.on("uncaughtException", (e) => errors.push(String(e)));
            return new Promise((resolve) => {
                const server = http.createServer();
                server.on("upgrade", (req, socket) => {
                    socket.on("error", () => {});
                    socket.on("data", () => {});
                    const accept = crypto
                        .createHash("sha1")
                        .update(req.headers["sec-websocket-key"]
                            + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11")
                        .digest("base64");
                    const crlf = String.fromCharCode(13, 10);
                    socket.write([
                        "HTTP/1.1 101 Switching Protocols",
                        "Upgrade: websocket",
                        "Connection: Upgrade",
                        `Sec-WebSocket-Accept: ${accept}`,
                        "",
                        "",
                    ].join(crlf));
                    const frame = (op, payload) =>
                        Buffer.concat([
                            Buffer.from([0x80 | op, payload.length]),
                            payload,
                        ]);
                    const text = Buffer.from('{"keepalive":true}');
                    const timer = setInterval(() => {
                        if (!socket.destroyed) socket.write(frame(1, text));
                    }, 5);
                    setTimeout(() => {
                        clearInterval(timer);
                        if (socket.destroyed) return;
                        socket.write(frame(8, Buffer.from([0x03, 0xe8])));
                        socket.end();
                    }, 300);
                });
                server.listen(0, "127.0.0.1", () => {
                    server.unref();
                    resolve(`ws://127.0.0.1:${server.address().port}`);
                });
            });
        }

        export function uncaughtErrors() {
            return errors.slice();
        }
    "#)]
    extern "C" {
        #[wasm_bindgen(js_name = chattySocket)]
        fn chatty_socket() -> Promise;
        #[wasm_bindgen(js_name = uncaughtErrors)]
        fn uncaught_errors() -> js_sys::Array;
    }

    /// A socket whose peer sends and then closes after the client let go of
    /// it fires into no closure that the client dropped. Under Node, where
    /// the test serves its own peer.
    #[wasm_bindgen_test]
    async fn lets_go_of_a_socket() {
        let url = JsFuture::from(chatty_socket()).await.unwrap();
        let Some(url) = url.as_string() else {
            return;
        };
        let platform = WebPlatform::new();
        let read_idle = Duration::from_secs(1);
        let socket = platform.connect(url, 1024, read_idle).await.unwrap();
        let Socket { tx, mut rx } = socket;
        assert!(rx.next().await.is_some());
        drop(tx);
        drop(rx);

        platform.sleep(Duration::from_millis(600)).await;
        assert_eq!(uncaught_errors().to_vec(), Vec::<JsValue>::new());
    }

    #[wasm_bindgen_test]
    async fn sleeps_and_spawns() {
        let platform = WebPlatform::new();
        let start = platform.now_ms();
        platform.sleep(Duration::from_millis(20)).await;
        assert!(platform.now_ms() >= start + 20);
        platform.yield_now().await;

        let (tx, mut rx) = mpsc::unbounded();
        platform.spawn(Box::pin(async move {
            tx.unbounded_send(7).unwrap();
        }));
        assert_eq!(rx.next().await, Some(7));
    }

    #[wasm_bindgen_test]
    async fn fetches() {
        let platform = WebPlatform::new();
        let request = HttpRequest {
            method: Method::Get,
            url: "data:text/plain,hello".to_owned(),
            headers: vec![("accept".to_owned(), "text/plain".to_owned())],
            body: None,
            max_response_len: 5,
            timeout: HTTP_TIMEOUT,
        };
        let response = platform.fetch(request.clone()).await.unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"hello");
        // A body longer than its cap is given up as it is read.
        let capped = HttpRequest {
            max_response_len: 4,
            ..request
        };
        let error = platform.fetch(capped).await.unwrap_err();
        assert!(
            matches!(error, PlatformError::TooLong { max: 4 }),
            "{error}"
        );

        let refused = HttpRequest {
            method: Method::Post,
            url: "http://127.0.0.1:1/".to_owned(),
            headers: Vec::new(),
            body: Some(b"{}".to_vec()),
            max_response_len: 100,
            timeout: HTTP_TIMEOUT,
        };
        let error = platform.fetch(refused).await.unwrap_err();
        assert!(matches!(error, PlatformError::Network(_)), "{error}");
        let refused = platform.connect(
            "ws://127.0.0.1:1/".to_owned(),
            100,
            Duration::from_secs(60),
        );
        let error = refused.await;
        assert!(matches!(error, Err(PlatformError::Network(_))));
    }

    /// One client at a time holds the lease, where there are Web Locks, as
    /// in a browser. Elsewhere, only a test gets one.
    #[wasm_bindgen_test]
    async fn leases_one_at_a_time() {
        let platform = WebPlatform::new();
        if WebPlatform::locks().is_none() {
            let error = platform.lease().await.err();
            assert!(matches!(error, Some(PlatformError::Unsupported(_))));
            let test = WebPlatform::with_test_lease();
            assert!(test.lease().await.unwrap().is_some());
            assert!(test.lease().await.unwrap().is_some());
            return;
        }
        let lease = platform.lease().await.unwrap();
        assert!(lease.is_some());
        assert!(platform.lease().await.unwrap().is_none());
        drop(lease);
        platform.sleep(Duration::from_millis(10)).await;
        assert!(platform.lease().await.unwrap().is_some());
    }

    /// Where there is IndexedDB, as in a browser: elsewhere, storage says
    /// it is unsupported.
    #[wasm_bindgen_test]
    async fn stores() {
        let platform = WebPlatform::new();
        if let Err(PlatformError::Unsupported(_)) = platform.last_log().await {
            return;
        }
        platform.clear().await.unwrap();
        let entry = |seq: u64| Kept {
            seq,
            at: 1_700_000_000 + seq,
            data: match (seq % 2, seq % 3) {
                (0, _) => KeptData::Signed(vec![seq as u8; 3]),
                (_, 1) => KeptData::Uncounted {
                    hash: [seq as u8; 32],
                },
                (_, n) => KeptData::Unsigned {
                    hash: [seq as u8; 32],
                    dropped: n == 0,
                },
            },
        };
        let entries = (1..=5).map(entry).collect::<Vec<_>>();
        platform.append_log(entries[..3].to_vec()).await.unwrap();
        platform.append_log(entries[3..].to_vec()).await.unwrap();
        platform.append_log(vec![entry(7)]).await.unwrap_err();
        platform.append_log(vec![entry(5)]).await.unwrap_err();
        let load = |after, limit, max| platform.load_log(after, limit, max);
        assert_eq!(load(0, 100, usize::MAX).await.unwrap(), entries);
        assert_eq!(load(1, 2, usize::MAX).await.unwrap(), entries[1..3]);
        // By bytes: 32, then 3, then 32 would pass 40.
        assert_eq!(load(0, 100, 40).await.unwrap(), entries[..2]);
        assert_eq!(load(0, 100, 1).await.unwrap(), entries[..1]);
        assert_eq!(platform.last_log().await.unwrap(), Some(entry(5)));

        // Entries are replaced in place, as one, and only those it holds.
        let mut entries = entries;
        let husk = |seq| Kept {
            seq,
            at: 1_700_000_000 + seq,
            data: KeptData::Signed(vec![0xee; 2]),
        };
        let missing = vec![husk(2), husk(6)];
        platform.replace_log(missing).await.unwrap_err();
        assert_eq!(load(0, 100, usize::MAX).await.unwrap(), entries);
        platform.replace_log(vec![husk(2), husk(4)]).await.unwrap();
        entries[1] = husk(2);
        entries[3] = husk(4);
        assert_eq!(load(0, 100, usize::MAX).await.unwrap(), entries);

        let key = || "device".to_owned();
        platform.store(key(), Some(vec![1])).await.unwrap();
        platform.store_secret(key(), Some(vec![2])).await.unwrap();
        assert_eq!(platform.load(key()).await.unwrap(), Some(vec![1]));
        assert_eq!(platform.load_secret(key()).await.unwrap(), Some(vec![2]));
        platform.store(key(), None).await.unwrap();
        assert_eq!(platform.load(key()).await.unwrap(), None);

        let [one, two] = [1, 2].map(|id| CopyId::from_array([id; 16]));
        let copy = |id, head: u8, body: Option<u8>| SealedCopy {
            id,
            head: vec![head],
            body: body.map(|body| vec![body]),
        };
        let copies = vec![copy(one, 10, Some(11)), copy(two, 20, Some(21))];
        platform.store_copies(copies).await.unwrap();
        platform
            .store_copies(vec![copy(two, 22, None)])
            .await
            .unwrap();
        let heads = platform.copy_heads().await.unwrap();
        assert_eq!(heads, [(one, vec![10]), (two, vec![22])]);
        let body = platform.copy_body(two).await.unwrap();
        assert_eq!(body, Some(vec![21]));
        platform.remove_copies(vec![one]).await.unwrap();
        assert_eq!(platform.copy_body(one).await.unwrap(), None);

        platform.clear().await.unwrap();
        assert_eq!(platform.copy_heads().await.unwrap(), []);
        assert_eq!(platform.last_log().await.unwrap(), None);
        assert_eq!(platform.load_secret(key()).await.unwrap(), None);
    }
}
