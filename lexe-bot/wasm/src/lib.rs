//! The clients' core for the web client, built for wasm32 with wasm-bindgen.
//! [`Client`] takes intents and calls back with updates, both as plain JS
//! objects in the JSON shapes that `types.ts` declares; the TypeScript
//! bindings carry those declarations. A file's bytes, and a live view's
//! frames, cross as a `Uint8Array`.

use std::{cell::Cell, rc::Rc};

use futures_util::{
    StreamExt,
    future::{self, AbortHandle},
};
use lexe_bot_client::{
    client, credit,
    desktop_view::{self, DesktopViewEvent},
    fake::WalletEnd,
    files::{self, FileRangeView},
    intent::{Intent, Secret},
    live_view::{self, LiveInput, LiveViewEvent},
    password, picture, qr,
    view::{AttachmentView, ErrorView, ExportParts},
    zones,
};
#[cfg(target_arch = "wasm32")]
use lexe_bot_core::deploy::Deployment;
use lexe_bot_core::{log::MAX_ATTACHMENTS, seal::MAX_BLOB_DATA_LEN};
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
mod logs;

/// The types of every intent, update and view model, which a test generates
/// from the Rust types and keeps current.
#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = include_str!("types.ts");

/// Whether the web shows connectors, and so the card of an agent's offer of
/// one, which each session tells the home.
#[cfg(target_arch = "wasm32")]
const SHOWS_CONNECTORS: bool = true;

/// The web can show the links a home publishes.
#[cfg(target_arch = "wasm32")]
const SHOWS_SHARED_LINKS: bool = true;

/// Runs as the module loads.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
fn start() {
    logs::init();
}

/// A client: send it the user's intents, and subscribe to its updates.
#[wasm_bindgen]
pub struct Client(client::Client);

/// A subscription to client updates or demo playback.
#[wasm_bindgen]
pub struct Subscription {
    closed: Rc<Cell<bool>>,
    demo: Option<AbortHandle>,
}

/// An open live view of a chat's tab, from [`Client::live_view`]: `close`
/// it when it closes. See `LiveView` in the client.
#[wasm_bindgen]
pub struct LiveView(live_view::LiveView);

/// An open view of a cloud home's desktop, from
/// [`Client::desktop_view`]: `close` it when it closes. See `DesktopView`
/// in the client.
#[wasm_bindgen]
pub struct DesktopView(desktop_view::DesktopView);

#[wasm_bindgen]
impl Client {
    /// A client of staging's servers. `device_name` tells the user's devices
    /// apart, e.g. "Firefox on Linux".
    #[cfg(target_arch = "wasm32")]
    pub fn staging(device_name: String) -> Client {
        Self::deployed(Deployment::Staging, device_name)
    }

    /// A client of prod's servers, `device_name` as for [`Client::staging`].
    #[cfg(target_arch = "wasm32")]
    pub fn prod(device_name: String) -> Client {
        Self::deployed(Deployment::Prod, device_name)
    }

    /// A client of a dev stack: lexe.bot's backend and lexe.cloud's at these
    /// URLs. Throws if lexe.cloud's URL names no site.
    #[cfg(target_arch = "wasm32")]
    pub fn dev(
        backend_url: String,
        cloud_url: String,
        device_name: String,
    ) -> Result<Client, JsError> {
        use lexe_bot_client::config::Config;
        let config = Config::dev(backend_url, cloud_url, device_name, web());
        Self::with_config(config)
            .map_err(|e| JsError::new(&format!("lexe.cloud's URL: {e}")))
    }

    /// A client of an in-memory account, with a scripted agent, for building
    /// and showing the UI with no server, starting as `scenario` says, e.g.
    /// `signed_out`. Throws if there is no such scenario. See
    /// `lexe_bot_client::fake`.
    #[cfg(target_arch = "wasm32")]
    pub fn fake(
        #[wasm_bindgen(unchecked_param_type = "FakeScenario")] scenario: &str,
    ) -> Result<Client, JsError> {
        use lexe_bot_client::platform::web::WebPlatform;
        Self::fake_on(WebPlatform::new(), scenario)
    }

    /// Play the demo from the page's tapes directory. Local previews
    /// can supply their own story list as JSON.
    #[cfg(target_arch = "wasm32")]
    pub fn demo(
        base: String,
        #[wasm_bindgen(js_name = storiesJson)] stories: Option<String>,
        #[wasm_bindgen(js_name = startIndex)] start_index: Option<f64>,
    ) -> Result<Client, JsError> {
        use std::sync::Arc;

        use lexe_bot_client::{fake::demo, platform::web::WebPlatform};

        let stories = match stories {
            Some(json) => serde_json::from_str(&json)?,
            None => demo::stories(),
        };
        // Use Web Locks where available, with a stand-in for tests on
        // versions of Node that lack them.
        #[allow(clippy::arc_with_non_send_sync)]
        let platform = Arc::new(WebPlatform::with_test_lease());
        let start = start_index.filter(|n| n.fract() == 0.0).unwrap_or(0.0);
        Ok(Self(client::Client::demo_from_at(
            platform,
            demo::Source::Web(base),
            stories,
            start as usize,
        )))
    }

    /// Control the playing story in the demo.
    #[wasm_bindgen(js_name = demoAction)]
    pub fn demo_action(
        &self,
        #[wasm_bindgen(
            unchecked_param_type = r#""pause" | "resume" | "skip" | "next""#
        )]
        action: &str,
    ) -> Result<(), JsError> {
        self.0.demo(serde_json::from_value(action.into())?);
        Ok(())
    }

    /// Ignore controls for a story that has already changed.
    #[wasm_bindgen(js_name = demoControl)]
    pub fn demo_control(
        &self,
        #[wasm_bindgen(js_name = chatId)] chat: &str,
        #[wasm_bindgen(
            unchecked_param_type = r#""pause" | "resume" | "next""#
        )]
        action: &str,
    ) -> Result<(), JsError> {
        self.0
            .demo_control(chat, serde_json::from_value(action.into())?);
        Ok(())
    }

    /// The demo's initial state and changes, even in another chat.
    #[wasm_bindgen(js_name = subscribeDemo)]
    pub fn subscribe_demo(
        &self,
        #[wasm_bindgen(unchecked_param_type = r#"(state: {
            chats: string[], index: number,
            phase: "empty" | "loading" | "playing"
                 | "paused" | "ended" | "failed"
        }) => void"#)]
        callback: js_sys::Function,
    ) -> Subscription {
        let updates = self.0.subscribe_demo();
        let closed = Rc::new(Cell::new(false));
        let stop = closed.clone();
        let (task, demo) = future::abortable(async move {
            let Some(mut updates) = updates else {
                return;
            };
            while let Some(state) = updates.next().await {
                if stop.get() {
                    return;
                }
                let _ = callback.call1(&JsValue::NULL, &to_js(&state));
            }
        });
        wasm_bindgen_futures::spawn_local(async move {
            let _ = task.await;
        });
        Subscription {
            closed,
            demo: Some(demo),
        }
    }

    /// [`Client::fake`] for tests in Node, which has no Web Locks: every
    /// such client gets the account, as no browser's may.
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = fakeForTests)]
    pub fn fake_for_tests(
        #[wasm_bindgen(unchecked_param_type = "FakeScenario")] scenario: &str,
    ) -> Result<Client, JsError> {
        use lexe_bot_client::platform::web::WebPlatform;
        Self::fake_on(WebPlatform::with_test_lease(), scenario)
    }

    #[cfg(target_arch = "wasm32")]
    fn fake_on(
        platform: lexe_bot_client::platform::web::WebPlatform,
        scenario: &str,
    ) -> Result<Client, JsError> {
        use std::sync::Arc;

        use lexe_bot_client::{config::Pays, fake::Scenario};
        let scenario =
            scenario.parse::<Scenario>().map_err(|e| JsError::new(&e))?;
        // `Client` takes an `Arc` on every target.
        #[allow(clippy::arc_with_non_send_sync)]
        let platform = Arc::new(platform);
        let fake = client::Client::fake(
            platform,
            scenario,
            Pays::Here,
            SHOWS_CONNECTORS,
        );
        Ok(Self(fake))
    }

    #[cfg(target_arch = "wasm32")]
    fn deployed(deployment: Deployment, device_name: String) -> Client {
        use lexe_bot_client::config::Config;
        let config = Config::deployed(deployment, device_name, web());
        Self::with_config(config).expect("Its lexe.cloud names its site")
    }

    #[cfg(target_arch = "wasm32")]
    fn with_config(
        config: lexe_bot_client::config::Config,
    ) -> Result<Client, lexe_bot_core::deploy::NoSiteName> {
        use std::sync::Arc;

        use lexe_bot_client::{config::Config, platform::web::WebPlatform};
        let config = Config {
            shows_connectors: SHOWS_CONNECTORS,
            shows_another_connector: SHOWS_CONNECTORS,
            shows_shared_links: SHOWS_SHARED_LINKS,
            ..config
        };
        // `Client` takes an `Arc` on every target.
        #[allow(clippy::arc_with_non_send_sync)]
        let platform = Arc::new(WebPlatform::new());
        Ok(Self(client::Client::new(config, platform)?))
    }

    /// Does what the user asked: `intent` is an `Intent`. Throws if it isn't
    /// one.
    pub fn dispatch(
        &self,
        #[wasm_bindgen(unchecked_param_type = "Intent")] intent: JsValue,
    ) -> Result<(), JsError> {
        let json = js_sys::JSON::stringify(&intent)
            .map_err(|_| JsError::new("The intent isn't JSON"))?;
        let intent = serde_json::from_str::<Intent>(&String::from(json))?;
        self.0.dispatch(intent);
        Ok(())
    }

    /// Ends what waits on a wallet as `end` says, a `FakeWalletEnd`: a flow
    /// that connects it, a charge, or an invoice, on the fake in its scenario
    /// `wallet_waits` alone. Throws if it isn't one.
    #[wasm_bindgen(js_name = endWallet)]
    pub fn end_wallet(
        &self,
        #[wasm_bindgen(unchecked_param_type = "FakeWalletEnd")] end: &str,
    ) -> Result<(), JsError> {
        let end = serde_json::from_value::<WalletEnd>(end.into())?;
        self.0.end_wallet(end);
        Ok(())
    }

    /// Calls `callback` with each `Update`: first one of each view as it is
    /// now, then each change, from the browser's event loop.
    pub fn subscribe(
        &self,
        #[wasm_bindgen(unchecked_param_type = "(update: Update) => void")]
        callback: js_sys::Function,
    ) -> Subscription {
        let mut updates = self.0.subscribe();
        let closed = Rc::new(Cell::new(false));
        let subscription = Subscription {
            closed: closed.clone(),
            demo: None,
        };
        wasm_bindgen_futures::spawn_local(async move {
            while let Some(update) = updates.next().await {
                if closed.get() {
                    return;
                }
                // The UI's exception is the UI's to report.
                let _ = callback.call1(&JsValue::NULL, &to_js(&update));
            }
        });
        subscription
    }

    // --- The reset by email --- //
    // Each returns a promise that rejects with an `ErrorView`.

    /// Asks lexe.bot to mail `email` a link that resets its account, if an
    /// account has this address. See `Client::ask_reset`.
    #[wasm_bindgen(js_name = askReset, unchecked_return_type = "Promise<void>")]
    pub fn ask_reset(&self, email: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.ask_reset(email).await })
    }

    /// What the mailed link `token` does. See `Client::look_at_link`.
    #[wasm_bindgen(
        js_name = lookAtLink,
        unchecked_return_type = "Promise<LinkView>"
    )]
    pub fn look_at_link(&self, token: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.look_at_link(Secret::new(token)).await })
    }

    /// Resets the account of the mailed link `token` under the new
    /// `password`, then the session shows its recovery code. See
    /// `Client::reset`.
    #[wasm_bindgen(unchecked_return_type = "Promise<void>")]
    pub fn reset(&self, token: String, password: String) -> js_sys::Promise {
        let client = self.0.clone();
        let (token, password) = (Secret::new(token), Secret::new(password));
        promise(async move { client.reset(token, password).await })
    }

    /// Stops the renewal of the plan of the mailed link `token`'s account.
    /// See `Client::stop_renewal`.
    #[wasm_bindgen(
        js_name = stopRenewal,
        unchecked_return_type = "Promise<RenewalView>"
    )]
    pub fn stop_renewal(&self, token: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.stop_renewal(Secret::new(token)).await })
    }

    // --- The waiting list --- //
    // Each returns a promise that rejects with an `ErrorView`.

    /// Whether signing up needs an invite. See `Client::signup_policy`.
    #[wasm_bindgen(
        js_name = signupPolicy,
        unchecked_return_type = "Promise<SignupPolicy>"
    )]
    pub fn signup_policy(&self) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.signup_policy().await })
    }

    /// Asks lexe.bot to mail `email` a link that confirms its place on the
    /// waiting list. See `Client::join_waitlist`.
    #[wasm_bindgen(
        js_name = joinWaitlist,
        unchecked_return_type = "Promise<void>"
    )]
    pub fn join_waitlist(&self, email: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.join_waitlist(email).await })
    }

    /// Puts the address of the mailed link `token` on the waiting list. See
    /// `Client::confirm_waitlist`.
    #[wasm_bindgen(
        js_name = confirmWaitlist,
        unchecked_return_type = "Promise<void>"
    )]
    pub fn confirm_waitlist(&self, token: String) -> js_sys::Promise {
        let client = self.0.clone();
        let token = Secret::new(token);
        promise(async move { client.confirm_waitlist(token).await })
    }

    /// Takes the address of the mailed link `token` off the waiting list.
    /// See `Client::leave_waitlist`.
    #[wasm_bindgen(
        js_name = leaveWaitlist,
        unchecked_return_type = "Promise<void>"
    )]
    pub fn leave_waitlist(&self, token: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.leave_waitlist(Secret::new(token)).await })
    }

    // --- A home's files --- //
    // Each but `cancelUpload` returns a promise that rejects with an
    // `ErrorView`. Offsets and lengths are whole numbers of bytes.

    /// Reads up to `len` bytes, at most 1 MiB, from `offset` of the file at
    /// `path` on `home`: its `data` is a `Uint8Array`. See
    /// `Client::read_file_range`.
    #[wasm_bindgen(
        js_name = readFileRange,
        unchecked_return_type = "Promise<FileRangeView>"
    )]
    pub fn read_file_range(
        &self,
        home: String,
        path: String,
        offset: f64,
        len: f64,
    ) -> js_sys::Promise {
        let client = self.0.clone();
        let (offset, len) = (offset as u64, len as u64);
        wasm_bindgen_futures::future_to_promise(async move {
            let read = client.read_file_range(home, path, offset, len).await;
            read.map(|range| file_range(&range)).map_err(|e| to_js(&e))
        })
    }

    /// Uploads `data` at `offset` of the file to be at `path` on `home`: a
    /// piece of upload `upload`, or of a new one without. See
    /// `Client::write_file`.
    #[wasm_bindgen(
        js_name = writeFile,
        unchecked_return_type = "Promise<FileWrittenView>"
    )]
    pub fn write_file(
        &self,
        home: String,
        path: String,
        upload: Option<String>,
        offset: f64,
        data: Vec<u8>,
        last: bool,
        replace: bool,
    ) -> js_sys::Promise {
        let client = self.0.clone();
        let offset = offset as u64;
        promise(async move {
            client
                .write_file(home, path, upload, offset, data, last, replace)
                .await
        })
    }

    /// Cancels upload `upload` to `home`. See `Client::cancel_upload`.
    #[wasm_bindgen(js_name = cancelUpload)]
    pub fn cancel_upload(&self, home: String, upload: String) {
        self.0.cancel_upload(home, upload);
    }

    /// Makes a folder at `path` on `home`. See `Client::make_folder`.
    #[wasm_bindgen(js_name = makeFolder, unchecked_return_type = "Promise<void>")]
    pub fn make_folder(&self, home: String, path: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.make_folder(home, path).await })
    }

    /// Renames the file or folder at `from` on `home` to `to`. See
    /// `Client::rename_file`.
    #[wasm_bindgen(js_name = renameFile, unchecked_return_type = "Promise<void>")]
    pub fn rename_file(
        &self,
        home: String,
        from: String,
        to: String,
    ) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.rename_file(home, from, to).await })
    }

    /// Removes the file or folder at `path` on `home`, a folder with what is
    /// in it if `recursive`. See `Client::remove_file`.
    #[wasm_bindgen(js_name = removeFile, unchecked_return_type = "Promise<void>")]
    pub fn remove_file(
        &self,
        home: String,
        path: String,
        recursive: bool,
    ) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.remove_file(home, path, recursive).await })
    }

    /// Moves the file or folder at `path` on `home` to its Trash. See
    /// `Client::trash_file`.
    #[wasm_bindgen(
        js_name = trashFile,
        unchecked_return_type = "Promise<TrashEntryView>"
    )]
    pub fn trash_file(&self, home: String, path: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.trash_file(home, path).await })
    }

    /// Puts entry `id` of `home`'s Trash back, giving where it went. See
    /// `Client::restore_trash`.
    #[wasm_bindgen(
        js_name = restoreTrash,
        unchecked_return_type = "Promise<string>"
    )]
    pub fn restore_trash(&self, home: String, id: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.restore_trash(home, id).await })
    }

    /// Deletes entry `id` of `home`'s Trash for good. See
    /// `Client::delete_trash`.
    #[wasm_bindgen(
        js_name = deleteTrash,
        unchecked_return_type = "Promise<void>"
    )]
    pub fn delete_trash(&self, home: String, id: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.delete_trash(home, id).await })
    }

    /// Deletes all that is in `home`'s Trash for good. See
    /// `Client::empty_trash`.
    #[wasm_bindgen(js_name = emptyTrash, unchecked_return_type = "Promise<void>")]
    pub fn empty_trash(&self, home: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.empty_trash(home).await })
    }

    // --- Attachments --- //
    // Each returns a promise that rejects with an `ErrorView`.

    /// Seals the file `name`, of `media_type` such as `image/png`, and
    /// uploads it: what a `send` intent's `attachments` take. Sealing runs
    /// on the page's thread. See `Client::attach`.
    #[wasm_bindgen(unchecked_return_type = "Promise<AttachmentView>")]
    pub fn attach(
        &self,
        name: String,
        #[wasm_bindgen(js_name = mediaType)] media_type: String,
        data: Vec<u8>,
    ) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.attach(name, media_type, data).await })
    }

    /// Adds image `name` to the draft of incognito chat `chat`, in memory
    /// alone. See `Client::attach_incognito`.
    #[wasm_bindgen(
        js_name = attachIncognito,
        unchecked_return_type = "Promise<AttachmentView>"
    )]
    pub fn attach_incognito(
        &self,
        chat: String,
        name: String,
        #[wasm_bindgen(js_name = mediaType)] media_type: String,
        data: Vec<u8>,
    ) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move {
            client.attach_incognito(&chat, name, &media_type, data)
        })
    }

    /// The bytes of the file attached as blob `hash`. See
    /// `Client::download`.
    #[wasm_bindgen(unchecked_return_type = "Promise<Uint8Array>")]
    pub fn download(&self, hash: String) -> js_sys::Promise {
        let client = self.0.clone();
        bytes_promise(async move { client.download(hash).await })
    }

    /// The bytes of picture `file`, an `AttachmentView`, if a device may
    /// draw them; throws if it isn't one. See `Client::picture`.
    #[wasm_bindgen(unchecked_return_type = "Promise<Uint8Array>")]
    pub fn picture(
        &self,
        #[wasm_bindgen(unchecked_param_type = "AttachmentView")] file: JsValue,
    ) -> Result<js_sys::Promise, JsError> {
        let file = attachment(&file)?;
        let client = self.0.clone();
        Ok(bytes_promise(async move { client.picture(file).await }))
    }

    /// The bytes of attachment `file`, an `AttachmentView`, if a device may
    /// draw them; throws if it can't. See `Client::attached_picture`.
    #[wasm_bindgen(
        js_name = attachedPicture,
        unchecked_return_type = "Promise<Uint8Array>"
    )]
    pub fn attached_picture(
        &self,
        #[wasm_bindgen(unchecked_param_type = "AttachmentView")] file: JsValue,
    ) -> Result<js_sys::Promise, JsError> {
        let file = attachment(&file)?;
        let client = self.0.clone();
        let picture = async move { client.attached_picture(file).await };
        Ok(bytes_promise(picture))
    }

    // --- Live view --- //

    /// Opens the live view of chat `chat`'s tab, with pictures at most
    /// `maxWidth` pixels wide. Throws an `ErrorView`. See
    /// `Client::live_view`.
    #[wasm_bindgen(js_name = liveView)]
    pub fn live_view(
        &self,
        chat: &str,
        #[wasm_bindgen(js_name = maxWidth)] max_width: u32,
    ) -> Result<LiveView, JsValue> {
        let view = self.0.live_view(chat, max_width);
        view.map(LiveView).map_err(|e| to_js(&e))
    }

    // --- Desktop view --- //

    /// Opens the view of home `home`'s desktop, and wakes the desktop if it
    /// sleeps. See `Client::desktop_view`.
    #[wasm_bindgen(js_name = desktopView)]
    pub fn desktop_view(&self, home: &str) -> DesktopView {
        DesktopView(self.0.desktop_view(home))
    }

    // --- Export --- //

    /// Chat `chat` as a Markdown file with `parts`, made from what this
    /// device holds. Throws an `ErrorView`. See `Client::export_chat`.
    #[wasm_bindgen(
        js_name = exportChat,
        unchecked_return_type = "ChatExportView"
    )]
    pub fn export_chat(
        &self,
        chat: &str,
        #[wasm_bindgen(unchecked_param_type = "ExportParts")] parts: JsValue,
    ) -> Result<JsValue, JsValue> {
        let json = js_sys::JSON::stringify(&parts)
            .map_err(|_| JsError::new("The parts aren't JSON"))?;
        let parts = serde_json::from_str::<ExportParts>(&String::from(json))
            .map_err(JsError::from)?;
        let export = self.0.export_chat(chat, parts).map_err(|e| to_js(&e))?;
        Ok(to_js(&export))
    }

    // --- Reports --- //

    /// Reports reply `node` to Lexe with `note`, which may be empty. Throws
    /// an `ErrorView`. See `Client::report_reply`.
    #[wasm_bindgen(
        js_name = reportReply,
        unchecked_return_type = "Promise<void>"
    )]
    pub fn report_reply(&self, node: String, note: String) -> js_sys::Promise {
        let client = self.0.clone();
        promise(async move { client.report_reply(node, note).await })
    }

    // --- Feedback --- //

    /// Sends Lexe feedback of `text` and `pictures`, each a picture's file,
    /// with chat `chat` whole if it is given. Throws if a picture isn't a
    /// `Uint8Array`; the promise rejects with an `ErrorView`. See
    /// `Client::send_feedback`.
    #[wasm_bindgen(
        js_name = sendFeedback,
        unchecked_return_type = "Promise<void>"
    )]
    pub fn send_feedback(
        &self,
        text: String,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array[]")] pictures: Vec<
            JsValue,
        >,
        chat: Option<String>,
    ) -> Result<js_sys::Promise, JsError> {
        let pictures = pictures
            .into_iter()
            .map(|picture| {
                let picture = picture.dyn_into::<js_sys::Uint8Array>()?;
                Ok(picture.to_vec())
            })
            .collect::<Result<Vec<_>, JsValue>>()
            .map_err(|_| JsError::new("A picture isn't a Uint8Array"))?;
        let client = self.0.clone();
        Ok(promise(async move {
            client.send_feedback(text, pictures, chat).await
        }))
    }
}

/// The largest file a message may carry, in bytes. See
/// `lexe_bot_core::seal::MAX_BLOB_DATA_LEN`.
#[wasm_bindgen(js_name = maxAttachmentBytes)]
pub fn max_attachment_bytes() -> f64 {
    MAX_BLOB_DATA_LEN as f64
}

/// The most files a message may carry. See
/// `lexe_bot_core::log::MAX_ATTACHMENTS`.
#[wasm_bindgen(js_name = maxAttachments)]
pub fn max_attachments() -> u32 {
    MAX_ATTACHMENTS as u32
}

/// How many of a file's first bytes `attachedPictureSize` reads. See
/// `lexe_bot_client::picture::ATTACHED_HEAD`.
#[wasm_bindgen(js_name = attachedPictureHead)]
pub fn attached_picture_head() -> u32 {
    picture::ATTACHED_HEAD as u32
}

/// The width and height, as stored, of a file of `mediaType` that the user
/// attaches, `len` bytes long and starting with `head`, if it is drawn as a
/// picture. See `lexe_bot_client::picture::attached_picture_size`.
#[wasm_bindgen(js_name = attachedPictureSize)]
pub fn attached_picture_size(
    #[wasm_bindgen(js_name = mediaType)] media_type: &str,
    head: &[u8],
    len: u64,
) -> Option<Vec<u32>> {
    let (width, height) =
        picture::attached_picture_size(media_type, head, len)?;
    Some(vec![width, height])
}

/// What a UI says of how long a home's Trash keeps what is in it. See
/// `lexe_bot_client::files::trash_note`.
#[wasm_bindgen(js_name = trashNote)]
pub fn trash_note() -> String {
    files::trash_note()
}

/// Checks a new password, as the user types it: the error that signing up
/// would give, or `null` if it passes. `email`, if the user gives one, counts
/// against the password's strength.
#[wasm_bindgen(js_name = checkPassword, unchecked_return_type = "ErrorView | null")]
pub fn check_password(password: &str, email: Option<String>) -> JsValue {
    match password::check_password(password, email.as_deref()) {
        Ok(()) => JsValue::NULL,
        Err(error) => to_js(&error),
    }
}

/// A balance of `micro` USD micro-dollars in words, as `credits` shows it:
/// `12,340 credits`, `−2 credits`, or `under 1 credit`. See
/// `lexe_bot_client::credit::words`.
#[wasm_bindgen(js_name = creditWords)]
pub fn credit_words(micro: f64) -> String {
    // Within 2^53 micro-dollars, a JS number holds them exactly.
    credit::words(micro as i64)
}

/// A price of `cents` USD cents in words: `$25`, `$12.50`, `$1,000`. See
/// `lexe_bot_client::credit::dollars`.
#[wasm_bindgen(js_name = dollarWords)]
pub fn dollar_words(cents: f64) -> String {
    credit::dollars(cents as i64)
}

/// The credit a top-up of `cents` USD cents buys, in words:
/// `25,000 credits`. See `lexe_bot_client::credit::top_up_words`.
#[wasm_bindgen(js_name = topUpCreditWords)]
pub fn top_up_credit_words(cents: f64) -> String {
    credit::top_up_words(cents as i64)
}

/// `data` as a QR code's modules, which the UI paints with a margin of 4
/// modules or more, or `null` past 2,953 bytes. See
/// `lexe_bot_client::qr::encode`.
#[wasm_bindgen(js_name = qrCode, unchecked_return_type = "QrCode | null")]
pub fn qr_code(data: &str) -> JsValue {
    match qr::encode(data) {
        Some(qr) => to_js(&qr),
        None => JsValue::NULL,
    }
}

/// Every country, by name, with its time zones, for the user to pick theirs
/// from. See `lexe_bot_client::zones::countries`.
#[wasm_bindgen(unchecked_return_type = "CountryView[]")]
pub fn countries() -> JsValue {
    to_js(&zones::countries())
}

/// Where the IANA time zone `zone` is, or `null` for a zone of no country,
/// such as `UTC`. See `lexe_bot_client::zones::zone_view`.
#[wasm_bindgen(js_name = zoneView, unchecked_return_type = "ZoneView | null")]
pub fn zone_view(zone: &str) -> JsValue {
    match zones::zone_view(zone) {
        Some(view) => to_js(&view),
        None => JsValue::NULL,
    }
}

/// A promise of `answer`'s value, or its error, each as a plain JS object.
fn promise<T: Serialize>(
    answer: impl Future<Output = Result<T, ErrorView>> + 'static,
) -> js_sys::Promise {
    wasm_bindgen_futures::future_to_promise(async move {
        answer
            .await
            .map(|value| to_js(&value))
            .map_err(|e| to_js(&e))
    })
}

/// A promise of `answer`'s bytes, as a `Uint8Array`, or its error as a
/// plain JS object.
fn bytes_promise(
    answer: impl Future<Output = Result<Vec<u8>, ErrorView>> + 'static,
) -> js_sys::Promise {
    wasm_bindgen_futures::future_to_promise(async move {
        let bytes = answer.await.map_err(|e| to_js(&e))?;
        Ok(js_sys::Uint8Array::from(bytes.as_slice()).into())
    })
}

/// `file`, an `AttachmentView` from JS.
fn attachment(file: &JsValue) -> Result<AttachmentView, JsError> {
    let json = js_sys::JSON::stringify(file)
        .map_err(|_| JsError::new("The file isn't JSON"))?;
    Ok(serde_json::from_str::<AttachmentView>(&String::from(json))?)
}

/// `range` as the `FileRangeView` that `types.ts` declares: its `data` a
/// `Uint8Array`, which JSON can't carry.
fn file_range(range: &FileRangeView) -> JsValue {
    object([
        ("offset", JsValue::from(range.offset as f64)),
        ("size", JsValue::from(range.size as f64)),
        (
            "data",
            js_sys::Uint8Array::from(range.data.as_slice()).into(),
        ),
    ])
}

/// `event` as the `LiveViewEvent` that `types.ts` declares: a frame's
/// `data` a `Uint8Array`, which JSON can't carry.
fn live_event(event: LiveViewEvent) -> JsValue {
    match event {
        LiveViewEvent::Frame {
            data,
            width,
            height,
            view,
        } => object([
            ("kind", "frame".into()),
            ("data", js_sys::Uint8Array::from(data.as_slice()).into()),
            ("width", width.into()),
            ("height", height.into()),
            ("view", to_js(&view)),
        ]),
        LiveViewEvent::State { view } =>
            object([("kind", "state".into()), ("view", to_js(&view))]),
        LiveViewEvent::Closed { why } =>
            object([("kind", "closed".into()), ("why", why.into())]),
        LiveViewEvent::Paused => object([("kind", "paused".into())]),
    }
}

/// `event` as JS, a stream's data as a `Uint8Array`.
fn desktop_event(event: DesktopViewEvent) -> JsValue {
    match event {
        DesktopViewEvent::Step { step } =>
            object([("kind", "step".into()), ("step", to_js(&step))]),
        DesktopViewEvent::Data { data } => object([
            ("kind", "data".into()),
            ("data", js_sys::Uint8Array::from(data.as_slice()).into()),
        ]),
        DesktopViewEvent::Closed { cause, why } => object([
            ("kind", "closed".into()),
            ("cause", to_js(&cause)),
            ("why", why.into()),
        ]),
    }
}

/// A plain JS object of `fields`.
fn object<const N: usize>(fields: [(&str, JsValue); N]) -> JsValue {
    let object = js_sys::Object::new();
    for (key, value) in fields {
        js_sys::Reflect::set(&object, &key.into(), &value)
            .expect("A plain object takes a field");
    }
    object.into()
}

/// `value` as a plain JS object, in the JSON shape that `types.ts` declares.
fn to_js(value: &impl Serialize) -> JsValue {
    let json = serde_json::to_string(value).expect("Views serialize");
    js_sys::JSON::parse(&json).expect("JSON parses")
}

/// What the web client says it is.
#[cfg(target_arch = "wasm32")]
fn web() -> lexe_bot_core::version::Software {
    use lexe_bot_core::version::Software;
    Software::this_build(Software::WEB, "web")
}

#[wasm_bindgen]
impl Subscription {
    /// Stops the calls.
    pub fn close(&self) {
        self.closed.set(true);
        if let Some(demo) = &self.demo {
            demo.abort();
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if self.demo.is_some() {
            self.close();
        }
    }
}

#[wasm_bindgen]
impl LiveView {
    /// What the view shows next: a frame's `data` is a `Uint8Array`. See
    /// `LiveView::next`.
    #[wasm_bindgen(unchecked_return_type = "Promise<LiveViewEvent>")]
    pub fn next(&self) -> js_sys::Promise {
        let view = self.0.clone();
        wasm_bindgen_futures::future_to_promise(async move {
            Ok(live_event(view.next().await))
        })
    }

    /// Takes the tab's control. Rejects with an `ErrorView` of the home's
    /// refusal. See `LiveView::take_control`.
    #[wasm_bindgen(js_name = takeControl, unchecked_return_type = "Promise<void>")]
    pub fn take_control(&self) -> js_sys::Promise {
        let view = self.0.clone();
        promise(async move { view.take_control().await })
    }

    /// Gives back the tab's control. See `LiveView::give_back`.
    #[wasm_bindgen(js_name = giveBack, unchecked_return_type = "Promise<void>")]
    pub fn give_back(&self) -> js_sys::Promise {
        let view = self.0.clone();
        promise(async move { view.give_back().await })
    }

    /// Sends the person's `events`, in order; throws if one isn't a
    /// `LiveInput`. See `LiveView::input`.
    pub fn input(
        &self,
        #[wasm_bindgen(unchecked_param_type = "LiveInput[]")] events: JsValue,
    ) -> Result<(), JsError> {
        // The error names no event, which may carry what the person typed.
        let not_input = || JsError::new("The input isn't a LiveInput[]");
        let json = js_sys::JSON::stringify(&events).map_err(|_| not_input())?;
        let events =
            serde_json::from_str::<Vec<LiveInput>>(&String::from(json))
                .map_err(|_| not_input())?;
        self.0.input(events);
        Ok(())
    }

    /// Says whether the view is hidden. See `LiveView::set_hidden`.
    #[wasm_bindgen(js_name = setHidden)]
    pub fn set_hidden(&self, hidden: bool) {
        self.0.set_hidden(hidden);
    }

    /// Resumes a paused view. See `LiveView::go_on`.
    #[wasm_bindgen(js_name = goOn)]
    pub fn go_on(&self) {
        self.0.go_on();
    }

    /// Asks for pictures at most `maxWidth` pixels wide from now on. See
    /// `LiveView::resize`.
    pub fn resize(&self, #[wasm_bindgen(js_name = maxWidth)] max_width: u32) {
        self.0.resize(max_width);
    }

    /// Closes the view. See `LiveView::close`.
    pub fn close(&self) {
        self.0.close();
    }
}

#[wasm_bindgen]
impl DesktopView {
    /// What the view shows next: a stream's `data` is a `Uint8Array`. See
    /// `DesktopView::next`.
    #[wasm_bindgen(unchecked_return_type = "Promise<DesktopViewEvent>")]
    pub fn next(&self) -> js_sys::Promise {
        let view = self.0.clone();
        wasm_bindgen_futures::future_to_promise(async move {
            Ok(desktop_event(view.next().await))
        })
    }

    /// Sends the host `data`, what the VNC client sends. See
    /// `DesktopView::send`.
    pub fn send(&self, data: &[u8]) {
        self.0.send(data);
    }

    /// The person gave input. See `DesktopView::input`.
    pub fn input(&self) {
        self.0.input();
    }

    /// Says whether the view is hidden. See `DesktopView::set_hidden`.
    #[wasm_bindgen(js_name = setHidden)]
    pub fn set_hidden(&self, hidden: bool) {
        self.0.set_hidden(hidden);
    }

    /// Says whether the person has control. See `DesktopView::set_control`.
    #[wasm_bindgen(js_name = setControl)]
    pub fn set_control(&self, take: bool) {
        self.0.set_control(take);
    }

    /// Closes the view. See `DesktopView::close`.
    pub fn close(&self) {
        self.0.close();
    }
}

#[cfg(test)]
mod test {
    use std::{any::TypeId, collections::BTreeMap, fs, path::Path};

    use lexe_bot_client::{config::Config, update::Update};
    use ts_rs::{TS, TypeVisitor};

    use super::*;

    /// Collects the declarations of a type and of every type it uses.
    struct Declarations {
        config: ts_rs::Config,
        seen: Vec<TypeId>,
        /// By name, so that they print in a stable order.
        decls: BTreeMap<String, String>,
    }

    impl TypeVisitor for Declarations {
        fn visit<T: TS + 'static + ?Sized>(&mut self) {
            if self.seen.contains(&TypeId::of::<T>()) {
                return;
            }
            self.seen.push(TypeId::of::<T>());
            // Only the API's own types are declared; the rest are built in.
            if T::output_path().is_some() {
                let docs = T::docs().unwrap_or_default();
                let decl = T::decl(&self.config);
                let decl = format!("{docs}export {decl}");
                self.decls.insert(T::ident(&self.config), decl);
            }
            T::visit_generics(self);
            T::visit_dependencies(self);
        }
    }

    /// The TypeScript declarations of every intent, update and view model.
    fn declarations() -> String {
        let mut declarations = Declarations {
            // Times and sizes fit in a JS number.
            config: ts_rs::Config::new().with_large_int("number"),
            seen: Vec::new(),
            decls: BTreeMap::new(),
        };
        declarations.visit::<Intent>();
        declarations.visit::<Update>();
        declarations.visit::<Config>();
        declarations.visit::<WalletEnd>();
        declarations.visit::<lexe_bot_client::fake::Scenario>();
        declarations.visit::<lexe_bot_client::qr::QrCode>();
        declarations.visit::<lexe_bot_client::view::ChatExportView>();
        declarations.visit::<ExportParts>();
        declarations.visit::<lexe_bot_client::view::LinkView>();
        declarations.visit::<lexe_bot_client::view::SignupPolicy>();
        declarations.visit::<lexe_bot_client::zones::CountryView>();
        declarations.visit::<lexe_bot_client::zones::ZoneView>();
        declarations.visit::<FileRangeView>();
        declarations.visit::<lexe_bot_client::files::FileWrittenView>();
        declarations.visit::<LiveViewEvent>();
        declarations.visit::<LiveInput>();
        declarations.visit::<DesktopViewEvent>();
        let header = "// The types of lexe-bot-client's API, as JSON. \
                      Generated by `cargo test -p\n// lexe-bot-wasm`, \
                      which fails while this file is out of date: run it \
                      with\n// `LEXE_BOT_UPDATE_TYPES=1` to update it.\n";
        let decls = declarations.decls.into_values().collect::<Vec<_>>();
        format!("{header}\n{}\n", decls.join("\n\n"))
    }

    /// `types.ts` declares the API's types as they are.
    #[test]
    fn types_are_current() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/types.ts");
        let generated = declarations();
        if std::env::var_os("LEXE_BOT_UPDATE_TYPES").is_some() {
            fs::write(&path, &generated).unwrap();
            return;
        }
        let checked_in = fs::read_to_string(&path).unwrap_or_default();
        assert!(
            checked_in == generated,
            "src/types.ts is out of date: run `LEXE_BOT_UPDATE_TYPES=1 \
             cargo test -p lexe-bot-wasm`",
        );
    }
}
