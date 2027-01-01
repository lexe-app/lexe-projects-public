//! What Dart calls: UniFFI generates the Dart side of this module.
//!
//! The bindings live in `../app_rs_dart/lib/ffi`: `app_rs.dart` for this
//! crate, and `lexe_bot_client.dart` for the client's views, intents and
//! updates, which cross through its `uniffi` feature. Regenerate them with
//! the app's `just rs-codegen` after changing this module or a client type
//! that crosses to Dart; the app's `just ci` fails while they are stale. An
//! exported function's doc comment is part of the checksum that
//! the bindings check the library against as they load, so changing one
//! needs a regeneration too.
//!
//! ## Crossing to Dart
//!
//! - Records and enums are copied across, strings re-encoded from UTF-8 to
//!   UTF-16. Dart gets immutable values, equal when their fields are.
//! - An object, such as [`AppClient`], crosses as a handle, which Dart frees
//!   with `dispose()`.
//! - A sync function runs on the calling isolate, the UI's, and so holds up its
//!   frame. Keep it short, as [`AppClient::dispatch`] does by handing the
//!   intent to a task.
//! - An async function's future is polled on the calling isolate's thread too,
//!   so computing in it holds up the UI as well. Thus [`check_password`] and
//!   [`AppClient::export_chat`], which could take longer than a frame, run
//!   their work on `RUNTIME`, as [`AppLiveView`]'s calls do, whose futures use
//!   the runtime's timer.
//! - Rust never calls into Dart. Instead, the app pulls the updates with
//!   [`AppClient::next_updates`], and Rust's logs with [`next_logs`].
//! - An error crosses as a `uniffi::Error` enum, which Dart throws as
//!   `<Name>Exception`.
//! - Bytes, such as a file's, cross as a `Uint8List`, copied each way.
//! - The generator lifts an async function's answer of a client's record with
//!   the client's buffer type, which doesn't compile. So such an answer is a
//!   record of this crate's, as [`FileRange`], [`Attached`], [`ChatExport`],
//!   [`LiveViewNext`] and [`DesktopViewNext`] are, or a list or an option of
//!   the client's.
//! - The generator ignores `#[uniffi::export(default(..))]`, so Dart passes
//!   every argument, `null` included.

use std::{
    path::Path,
    sync::{Arc, LazyLock},
};

use futures_util::{FutureExt, StreamExt};
use jiff::{Timestamp, tz::TimeZone};
use lexe_bot_client::{
    client::{Client, Updates},
    config::{Config, Pays},
    desktop_screen::{DesktopScreen, DesktopScreenEvent},
    fake::Scenario,
    files::{self, FileRangeView, FileWrittenView, TrashEntryView},
    intent::Intent,
    live_view::{LiveInput, LiveView, LiveViewEvent},
    password, picture,
    platform::native::NativePlatform,
    update::Update,
    view::{
        AppleOutcome, AttachmentView, ChatExportView, ErrorKind, ErrorView,
        ExportParts, SignupPolicy,
    },
};
use lexe_bot_core::{
    deploy::Deployment, log::MAX_ATTACHMENTS, seal::MAX_BLOB_DATA_LEN,
    version::Software,
};
use secrecy::Zeroize;
use tokio::{
    runtime::Runtime,
    sync::{Mutex, mpsc, watch},
};
use tracing::info;

use crate::{logger, secret_store};

/// Whether the app shows connectors, and so the card of an agent's offer of
/// one, which each session tells the home.
const SHOWS_CONNECTORS: bool = true;

/// Whether the app can show links to copies the home shares.
const SHOWS_SHARED_LINKS: bool = true;

/// The runtime that every client's tasks run on, with the timer, and the IO
/// that a real client's sockets need.
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("lexe-bot")
        .enable_all()
        .build()
        .expect("Failed to build the runtime")
});

/// Why a client couldn't be made.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum OpenError {
    /// What the device keeps couldn't be opened, or the fake has no such
    /// scenario.
    #[error("{}", error.message)]
    Failed { error: ErrorView },
}

/// Why a call failed.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CallError {
    #[error("{}", error.message)]
    Failed { error: ErrorView },
}

/// The client's [`FileRangeView`]: a range of a file.
#[derive(uniffi::Record)]
pub struct FileRange {
    /// Where `data` starts in the file.
    pub offset: u64,
    /// The file's whole size as it is now.
    pub size: u64,
    /// Shorter than asked only at the file's end.
    pub data: Vec<u8>,
}

/// The client's [`FileWrittenView`]: how far an upload is.
#[derive(uniffi::Record)]
pub struct FileWritten {
    /// The upload's id, which its next pieces and `cancel_upload` give.
    pub upload: String,
    /// The bytes the home holds of it, which the next piece starts at.
    pub taken: u64,
}

/// What [`AppClient::trash_file`] moved to the Trash.
#[derive(uniffi::Record)]
pub struct Trashed {
    pub entry: TrashEntryView,
}

/// A file that [`AppClient::attach`] uploaded, or an image that
/// [`AppClient::attach_incognito`] added.
#[derive(uniffi::Record)]
pub struct Attached {
    pub attachment: AttachmentView,
}

/// The client's [`ChatExportView`]: a chat as a Markdown file.
#[derive(uniffi::Record)]
pub struct ChatExport {
    pub name: String,
    /// The text, as UTF-8.
    pub data: Vec<u8>,
}

/// What a live view shows next: see [`AppLiveView::next`].
#[derive(uniffi::Record)]
pub struct LiveViewNext {
    pub event: LiveViewEvent,
}

/// What a desktop view shows next: see [`AppDesktopView::next`].
#[derive(uniffi::Record)]
pub struct DesktopViewNext {
    pub event: DesktopScreenEvent,
}

/// The clients' core, as the app holds it: send it the user's intents, and
/// take its updates a batch at a time. Each constructor's `pays` says where
/// the app's user pays, as [`Config::pays`].
#[derive(uniffi::Object)]
pub struct AppClient {
    client: Client,
    backend_url: Option<String>,
    /// Intents, which a task hands the client in the order they were sent,
    /// off the UI's thread. The task ends when this is dropped.
    intents: mpsc::UnboundedSender<Intent>,
    updates: Mutex<Updates>,
    /// Whether [`close`](Self::close) ended the updates.
    closed: watch::Sender<bool>,
}

#[uniffi::export]
impl AppClient {
    /// A client of a dev stack, which runs lexe.bot's backend and
    /// lexe.cloud's at these URLs. It keeps what the device holds
    /// in `data_dir`, and copies of the files its user opened in `cache_dir`,
    /// the OS's, and fails if it can't open `data_dir`, or if lexe.cloud's
    /// URL names no site.
    #[uniffi::constructor]
    pub fn dev(
        backend_url: String,
        cloud_url: String,
        device_name: String,
        data_dir: String,
        cache_dir: String,
        pays: Pays,
    ) -> Result<Arc<Self>, OpenError> {
        let config = Config {
            pays,
            shows_connectors: SHOWS_CONNECTORS,
            shows_another_connector: SHOWS_CONNECTORS,
            shows_shared_links: SHOWS_SHARED_LINKS,
            ..Config::dev(backend_url, cloud_url, device_name, app())
        };
        Self::open(config, "dev", &data_dir, &cache_dir, false)
    }

    /// A client of staging's servers, which keeps what the device holds in
    /// `data_dir` and `cache_dir`, as [`Self::dev`] does. On macOS, it keeps
    /// the account's secrets in the login keychain if `mac_keychain`, as only
    /// a build signed for release may.
    #[uniffi::constructor]
    pub fn staging(
        device_name: String,
        data_dir: String,
        cache_dir: String,
        mac_keychain: bool,
        pays: Pays,
    ) -> Result<Arc<Self>, OpenError> {
        let config = Config {
            pays,
            shows_connectors: SHOWS_CONNECTORS,
            shows_another_connector: SHOWS_CONNECTORS,
            shows_shared_links: SHOWS_SHARED_LINKS,
            ..Config::deployed(Deployment::Staging, device_name, app())
        };
        Self::open(config, "staging", &data_dir, &cache_dir, mac_keychain)
    }

    /// A client of prod's servers, which keeps what the device holds in
    /// `data_dir` and `cache_dir`, as [`Self::dev`] does. On macOS, it keeps
    /// the account's secrets in the login keychain, as every prod build is
    /// signed for release.
    #[uniffi::constructor]
    pub fn prod(
        device_name: String,
        data_dir: String,
        cache_dir: String,
        pays: Pays,
    ) -> Result<Arc<Self>, OpenError> {
        let config = Config {
            pays,
            shows_connectors: SHOWS_CONNECTORS,
            shows_another_connector: SHOWS_CONNECTORS,
            shows_shared_links: SHOWS_SHARED_LINKS,
            ..Config::deployed(Deployment::Prod, device_name, app())
        };
        Self::open(config, "prod", &data_dir, &cache_dir, true)
    }

    /// A client of an in-memory account with a scripted agent, for showing
    /// the UI with no server, starting as `scenario` says, e.g.
    /// `signed_out`; an error if there is no such scenario. See
    /// `lexe_bot_client::fake::Scenario`.
    #[uniffi::constructor]
    pub fn fake(scenario: String, pays: Pays) -> Result<Arc<Self>, OpenError> {
        let scenario = scenario.parse::<Scenario>().map_err(failed)?;
        let platform = NativePlatform::new(RUNTIME.handle().clone());
        let client =
            Client::fake(Arc::new(platform), scenario, pays, SHOWS_CONNECTORS);
        info!(?scenario, "Started the fake");
        Ok(Self::with_client(client, None))
    }

    /// lexe.bot's backend, e.g. `https://app.lexe.bot`, which the client's
    /// config names; none for the fake.
    pub fn backend_url(&self) -> Option<String> {
        self.backend_url.clone()
    }

    /// Does what the user asked. Returns at once: the updates that follow
    /// show what came of it.
    pub fn dispatch(&self, intent: Intent) {
        // The receiving task runs while this sender lives, so this can't fail.
        let _ = self.intents.send(intent);
    }

    /// The next updates, in order. Waits for one, then takes the others that
    /// are ready too, so a streamed reply costs one call per batch. The first
    /// are each view as it is now. None once the updates have ended, as after
    /// [`close`](Self::close).
    pub async fn next_updates(&self) -> Vec<Update> {
        let mut closed = self.closed.subscribe();
        let mut updates = self.updates.lock().await;
        // Closing wins over an update that is ready too.
        let first = tokio::select! {
            biased;
            _ = closed.wait_for(|closed| *closed) => None,
            update = updates.next() => update,
        };
        let Some(first) = first else {
            return Vec::new();
        };
        let mut batch = vec![first];
        while let Some(Some(update)) = updates.next().now_or_never() {
            batch.push(update);
        }
        batch
    }

    /// Ends the updates, so the pending `next_updates` and every later one
    /// return none at once. A pending call holds the client, so this lets it
    /// go once Dart has disposed of it.
    pub fn close(&self) {
        self.closed.send_replace(true);
    }

    /// Asks lexe.bot to mail `email` a link that resets its account, if an
    /// account has this address: why it couldn't, if it couldn't. See
    /// `Client::ask_reset`.
    pub async fn ask_reset(&self, email: String) -> Option<ErrorView> {
        self.client.ask_reset(email).await.err()
    }

    /// Whether signing up needs an invite: none if lexe.bot couldn't say.
    /// See `Client::signup_policy`.
    pub async fn signup_policy(&self) -> Option<SignupPolicy> {
        self.client.signup_policy().await.ok()
    }

    /// Asks lexe.bot to mail `email` a link that confirms its place on the
    /// waiting list: why it couldn't, if it couldn't. The link opens in the
    /// browser. See `Client::join_waitlist`.
    pub async fn join_waitlist(&self, email: String) -> Option<ErrorView> {
        self.client.join_waitlist(email).await.err()
    }

    // --- A home's files --- //
    // Each but `cancel_upload` throws `CallException` with why it failed.

    /// Reads up to `len` bytes, at most 1 MiB, from `offset` of the file at
    /// `path` on `home`. See `Client::read_file_range`.
    pub async fn read_file_range(
        &self,
        home: String,
        path: String,
        offset: u64,
        len: u64,
    ) -> Result<FileRange, CallError> {
        let read = self.client.read_file_range(home, path, offset, len);
        let FileRangeView { offset, size, data } =
            read.await.map_err(call_failed)?;
        Ok(FileRange { offset, size, data })
    }

    /// Uploads `data` at `offset` of the file to be at `path` on `home`: a
    /// piece of upload `upload`, or of a new one without. See
    /// `Client::write_file`.
    pub async fn write_file(
        &self,
        home: String,
        path: String,
        upload: Option<String>,
        offset: u64,
        data: Vec<u8>,
        last: bool,
        replace: bool,
    ) -> Result<FileWritten, CallError> {
        let FileWrittenView { upload, taken } = self
            .client
            .write_file(home, path, upload, offset, data, last, replace)
            .await
            .map_err(call_failed)?;
        Ok(FileWritten { upload, taken })
    }

    /// Cancels upload `upload` to `home`. See `Client::cancel_upload`.
    pub fn cancel_upload(&self, home: String, upload: String) {
        self.client.cancel_upload(home, upload);
    }

    /// Makes a folder at `path` on `home`. See `Client::make_folder`.
    pub async fn make_folder(
        &self,
        home: String,
        path: String,
    ) -> Result<(), CallError> {
        let made = self.client.make_folder(home, path);
        made.await.map_err(call_failed)
    }

    /// Renames the file or folder at `from` on `home` to `to`. See
    /// `Client::rename_file`.
    pub async fn rename_file(
        &self,
        home: String,
        from: String,
        to: String,
    ) -> Result<(), CallError> {
        let renamed = self.client.rename_file(home, from, to);
        renamed.await.map_err(call_failed)
    }

    /// Removes the file or folder at `path` on `home`, a folder with what is
    /// in it if `recursive`. See `Client::remove_file`.
    pub async fn remove_file(
        &self,
        home: String,
        path: String,
        recursive: bool,
    ) -> Result<(), CallError> {
        let removed = self.client.remove_file(home, path, recursive);
        removed.await.map_err(call_failed)
    }

    /// Moves the file or folder at `path` on `home` to its Trash. See
    /// `Client::trash_file`.
    pub async fn trash_file(
        &self,
        home: String,
        path: String,
    ) -> Result<Trashed, CallError> {
        let trashed = self.client.trash_file(home, path);
        let entry = trashed.await.map_err(call_failed)?;
        Ok(Trashed { entry })
    }

    /// Puts entry `id` of `home`'s Trash back, giving where it went. See
    /// `Client::restore_trash`.
    pub async fn restore_trash(
        &self,
        home: String,
        id: String,
    ) -> Result<String, CallError> {
        let restored = self.client.restore_trash(home, id);
        restored.await.map_err(call_failed)
    }

    /// Deletes entry `id` of `home`'s Trash for good. See
    /// `Client::delete_trash`.
    pub async fn delete_trash(
        &self,
        home: String,
        id: String,
    ) -> Result<(), CallError> {
        let deleted = self.client.delete_trash(home, id);
        deleted.await.map_err(call_failed)
    }

    /// Deletes all that is in `home`'s Trash for good. See
    /// `Client::empty_trash`.
    pub async fn empty_trash(&self, home: String) -> Result<(), CallError> {
        let emptied = self.client.empty_trash(home);
        emptied.await.map_err(call_failed)
    }

    // --- Attachments --- //
    // Each throws `CallException` with why it failed.

    /// Seals the file `name`, of `media_type` such as `image/png`, and
    /// uploads it: its `attachment` is what a `send` intent's
    /// `attachments` take. The sealing and the upload run on the runtime,
    /// off the UI's thread. See `Client::attach`.
    pub async fn attach(
        &self,
        name: String,
        media_type: String,
        data: Vec<u8>,
    ) -> Result<Attached, CallError> {
        let attached = self.client.attach(name, media_type, data);
        let attachment = attached.await.map_err(call_failed)?;
        Ok(Attached { attachment })
    }

    /// Adds image `name` to the draft of incognito chat `chat`, in memory
    /// alone. See `Client::attach_incognito`.
    pub async fn attach_incognito(
        &self,
        chat: String,
        name: String,
        media_type: String,
        data: Vec<u8>,
    ) -> Result<Attached, CallError> {
        let attached =
            self.client.attach_incognito(&chat, name, &media_type, data);
        let attachment = attached.map_err(call_failed)?;
        Ok(Attached { attachment })
    }

    /// The bytes of the file attached as blob `hash`. See
    /// `Client::download`.
    pub async fn download(&self, hash: String) -> Result<Vec<u8>, CallError> {
        self.client.download(hash).await.map_err(call_failed)
    }

    /// The bytes of picture `file`, if a device may draw them. See
    /// `Client::picture`.
    pub async fn picture(
        &self,
        file: AttachmentView,
    ) -> Result<Vec<u8>, CallError> {
        self.client.picture(file).await.map_err(call_failed)
    }

    /// The bytes of attachment `file`, if a device may draw them. See
    /// `Client::attached_picture`.
    pub async fn attached_picture(
        &self,
        file: AttachmentView,
    ) -> Result<Vec<u8>, CallError> {
        let picture = self.client.attached_picture(file);
        picture.await.map_err(call_failed)
    }

    // --- Live view --- //

    /// Opens the live view of chat `chat`'s tab, with pictures at most
    /// `max_width` pixels wide. Throws `CallException` with why it can't.
    /// See `Client::live_view`.
    pub fn live_view(
        &self,
        chat: String,
        max_width: u32,
    ) -> Result<Arc<AppLiveView>, CallError> {
        let view = self.client.live_view(&chat, max_width);
        Ok(Arc::new(AppLiveView(view.map_err(call_failed)?)))
    }

    // --- Desktop view --- //

    /// Opens the view of home `home`'s desktop, its screen drawn here, and
    /// wakes the desktop if it sleeps. See `Client::desktop_screen`.
    pub fn desktop_view(&self, home: String) -> Arc<AppDesktopView> {
        Arc::new(AppDesktopView(self.client.desktop_screen(&home)))
    }

    // --- Export --- //

    /// Chat `chat` as a Markdown file with `parts`, made on the runtime
    /// from what this device holds. Throws `CallException` with why it
    /// failed. See `Client::export_chat`.
    pub async fn export_chat(
        &self,
        chat: String,
        parts: ExportParts,
    ) -> Result<ChatExport, CallError> {
        let client = self.client.clone();
        let ChatExportView { name, text } = RUNTIME
            .spawn_blocking(move || client.export_chat(&chat, parts))
            .await
            .expect("The export doesn't panic")
            .map_err(call_failed)?;
        let data = text.into_bytes();
        Ok(ChatExport { name, data })
    }

    // --- Reports --- //

    /// Reports reply `node` to Lexe with `note`, which may be empty: why it
    /// couldn't, if it couldn't. See `Client::report_reply`.
    pub async fn report_reply(
        &self,
        node: String,
        note: String,
    ) -> Option<ErrorView> {
        self.client.report_reply(node, note).await.err()
    }

    // --- Feedback --- //

    /// Sends Lexe feedback of `text`, `pictures`, each a picture's file, and
    /// chat `chat`, whole, if the user included it, made and sealed on the
    /// runtime: why it couldn't, if it couldn't. See
    /// `Client::send_feedback`.
    pub async fn send_feedback(
        &self,
        text: String,
        pictures: Vec<Vec<u8>>,
        chat: Option<String>,
    ) -> Option<ErrorView> {
        let client = self.client.clone();
        let send =
            async move { client.send_feedback(text, pictures, chat).await };
        RUNTIME
            .spawn(send)
            .await
            .expect("Sending feedback doesn't panic")
            .err()
    }

    // --- Apple --- //

    /// Sends `transactions`, the JWSs of the purchases that StoreKit gave
    /// the app, to lexe.bot: what became of each, in order. Throws
    /// `CallException` with why it failed, in which case none is finished
    /// at Apple. See `Client::apple_transactions`.
    pub async fn apple_transactions(
        &self,
        transactions: Vec<String>,
    ) -> Result<Vec<AppleOutcome>, CallError> {
        let sent = self.client.apple_transactions(transactions).await;
        sent.map_err(call_failed)
    }
}

/// An open live view of a chat's tab, from [`AppClient::live_view`]: the
/// app closes it, or disposes of it, when the view closes. See `LiveView`
/// in the client.
#[derive(uniffi::Object)]
pub struct AppLiveView(LiveView);

#[uniffi::export]
impl AppLiveView {
    /// What the view shows next: a frame's `data` is a JPEG. The app asks
    /// again as each comes. See `LiveView::next`.
    pub async fn next(&self) -> LiveViewNext {
        let view = self.0.clone();
        let event = RUNTIME.spawn(async move { view.next().await }).await;
        LiveViewNext {
            event: event.expect("The view doesn't panic"),
        }
    }

    /// Takes the tab's control. Throws `CallException` with the home's
    /// refusal. See `LiveView::take_control`.
    pub async fn take_control(&self) -> Result<(), CallError> {
        let view = self.0.clone();
        let taken = RUNTIME.spawn(async move { view.take_control().await });
        taken
            .await
            .expect("The view doesn't panic")
            .map_err(call_failed)
    }

    /// Gives back the tab's control. Throws `CallException` with why it
    /// couldn't. See `LiveView::give_back`.
    pub async fn give_back(&self) -> Result<(), CallError> {
        let view = self.0.clone();
        let given = RUNTIME.spawn(async move { view.give_back().await });
        given
            .await
            .expect("The view doesn't panic")
            .map_err(call_failed)
    }

    /// Sends the person's `events`, in order. See `LiveView::input`.
    pub fn input(&self, events: Vec<LiveInput>) {
        self.0.input(events);
    }

    /// Says whether the view is hidden. See `LiveView::set_hidden`.
    pub fn set_hidden(&self, hidden: bool) {
        self.0.set_hidden(hidden);
    }

    /// Resumes a paused view. See `LiveView::go_on`.
    pub fn go_on(&self) {
        self.0.go_on();
    }

    /// Asks for pictures at most `max_width` pixels wide from now on. See
    /// `LiveView::resize`.
    pub fn resize(&self, max_width: u32) {
        self.0.resize(max_width);
    }

    /// Closes the view. See `LiveView::close`.
    pub fn close(&self) {
        self.0.close();
    }
}

/// An open view of a cloud home's desktop, from
/// [`AppClient::desktop_view`]: the app closes it, or disposes of it, when
/// the view closes. See `DesktopScreen` in the client.
#[derive(uniffi::Object)]
pub struct AppDesktopView(DesktopScreen);

#[uniffi::export]
impl AppDesktopView {
    /// What the view shows next: a frame's `pixels` are RGBA8. The app asks
    /// again as each comes. See `DesktopScreen::next`.
    pub async fn next(&self) -> DesktopViewNext {
        let screen = self.0.clone();
        let event = RUNTIME.spawn(async move { screen.next().await }).await;
        DesktopViewNext {
            event: event.expect("The view doesn't panic"),
        }
    }

    /// Sends the person's `events`, in order. See `DesktopScreen::input`.
    pub fn input(&self, events: Vec<LiveInput>) {
        self.0.input(events);
    }

    /// Takes control of the desktop, or gives it back, as `take` says. See
    /// `DesktopScreen::set_control`.
    pub fn set_control(&self, take: bool) {
        self.0.set_control(take);
    }

    /// Says whether the view is hidden. See `DesktopScreen::set_hidden`.
    pub fn set_hidden(&self, hidden: bool) {
        self.0.set_hidden(hidden);
    }

    /// Closes the view. See `DesktopScreen::close`.
    pub fn close(&self) {
        self.0.close();
    }
}

impl AppClient {
    /// A client of `env`, such as `staging`, which keeps what the device
    /// holds in `data_dir`, but for the copies of files in `cache_dir`, and
    /// its secrets where [`secret_store::open`] says.
    fn open(
        config: Config,
        env: &str,
        data_dir: &str,
        cache_dir: &str,
        mac_keychain: bool,
    ) -> Result<Arc<Self>, OpenError> {
        let runtime = RUNTIME.handle().clone();
        let dir = Path::new(data_dir);
        let platform = secret_store::open(runtime, env, dir, mac_keychain)
            .map_err(|e| failed(e.to_string()))?
            .with_copies_in(Path::new(cache_dir));
        info!(data_dir, mac_keychain, "Opened what the device keeps");
        let backend_url = Some(config.backend_url.clone());
        let client = Client::new(config, Arc::new(platform))
            .map_err(|e| failed(format!("lexe.cloud's URL: {e}")))?;
        Ok(Self::with_client(client, backend_url))
    }

    fn with_client(client: Client, backend_url: Option<String>) -> Arc<Self> {
        let updates = Mutex::new(client.subscribe());
        let (intents, mut rx) = mpsc::unbounded_channel();
        let dispatcher = client.clone();
        RUNTIME.spawn(async move {
            while let Some(intent) = rx.recv().await {
                dispatcher.dispatch(intent);
            }
        });
        Arc::new(Self {
            client,
            backend_url,
            intents,
            updates,
            closed: watch::Sender::new(false),
        })
    }
}

/// What the app says it is: this build, on the OS it runs on.
fn app() -> Software {
    Software::this_build(Software::APP, std::env::consts::OS)
}

fn call_failed(error: ErrorView) -> CallError {
    CallError::Failed { error }
}

fn failed(message: String) -> OpenError {
    OpenError::Failed {
        error: ErrorView {
            kind: ErrorKind::Other,
            message,
        },
    }
}

/// Why `password` breaks the rules for a new password, or none if it
/// doesn't: the verdict that signing up, recovering and changing the
/// password give, for the user as they type. `email`, if any, counts against
/// its strength. Rust's copy of `password` is zeroized once checked.
#[uniffi::export]
pub async fn check_password(
    password: String,
    email: Option<String>,
) -> Option<ErrorView> {
    RUNTIME
        .spawn_blocking(move || {
            let mut password = password;
            let verdict =
                password::check_password(&password, email.as_deref()).err();
            password.zeroize();
            verdict
        })
        .await
        .expect("The check doesn't panic")
}

/// The largest file a message may carry, in bytes. See
/// `lexe_bot_core::seal::MAX_BLOB_DATA_LEN`.
#[uniffi::export]
pub fn max_attachment_bytes() -> u64 {
    MAX_BLOB_DATA_LEN as u64
}

/// The most files a message may carry. See
/// `lexe_bot_core::log::MAX_ATTACHMENTS`.
#[uniffi::export]
pub fn max_attachments() -> u32 {
    MAX_ATTACHMENTS as u32
}

/// How many of a file's first bytes `is_attached_picture` reads. See
/// `lexe_bot_client::picture::ATTACHED_HEAD`.
#[uniffi::export]
pub fn attached_picture_head() -> u32 {
    picture::ATTACHED_HEAD as u32
}

/// Whether a file of `media_type` that the user attaches, `len` bytes long
/// and starting with `head`, is drawn as a picture. See
/// `lexe_bot_client::picture::attached_picture_size`.
#[uniffi::export]
pub fn is_attached_picture(
    media_type: String,
    head: Vec<u8>,
    len: u64,
) -> bool {
    picture::attached_picture_size(&media_type, &head, len).is_some()
}

/// What a UI says of how long a home's Trash keeps what is in it. See
/// `lexe_bot_client::files::trash_note`.
#[uniffi::export]
pub fn trash_note() -> String {
    files::trash_note()
}

/// This device's time zone, by its IANA name such as `Europe/Berlin`;
/// `None` if the device won't say.
#[uniffi::export]
pub fn local_time_zone() -> Option<String> {
    iana_time_zone::get_timezone().ok()
}

/// The offset from UTC, in seconds, of the IANA time zone `zone` at `unix_ms`;
/// `None` for a zone that the bundled database doesn't know.
#[uniffi::export]
pub fn time_zone_offset(zone: String, unix_ms: i64) -> Option<i32> {
    let zone = TimeZone::get(&zone).ok()?;
    let at = Timestamp::from_millisecond(unix_ms).ok()?;
    Some(zone.to_offset(at).seconds())
}

/// Starts Rust's logs at the levels that `rust_log` names, as `RUST_LOG`
/// does; at `info` if it names none. A later call, as after a hot restart,
/// changes nothing.
#[uniffi::export]
pub fn init_logs(rust_log: String) {
    logger::init(&rust_log);
}

/// Rust's next log lines, formatted, in order: waits for one, then takes the
/// others that are ready too. Lines logged before [`init_logs`] are lost.
#[uniffi::export]
pub async fn next_logs() -> Vec<String> {
    logger::next().await
}

#[cfg(test)]
mod test {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    /// A zone's offset follows its daylight saving time.
    #[test]
    fn time_zone_offset_follows_the_season() {
        let offset = |zone: &str, at: &str| {
            let at = at.parse::<Timestamp>().unwrap().as_millisecond();
            time_zone_offset(zone.to_owned(), at)
        };
        let chicago = "America/Chicago";
        assert_eq!(offset(chicago, "2026-12-16T12:00:00Z"), Some(-6 * 3600));
        assert_eq!(offset(chicago, "2026-07-01T12:00:00Z"), Some(-5 * 3600));
        assert_eq!(offset("Mars/Base", "2026-12-16T12:00:00Z"), None);
    }

    /// `close` ends a pending `next_updates`, and every later one, even with
    /// updates ready; then nothing holds the client once the app lets go of
    /// it.
    #[tokio::test]
    async fn close_ends_updates_and_frees_the_client() {
        let platform = NativePlatform::new(RUNTIME.handle().clone());
        let client = Client::fake(
            Arc::new(platform),
            Scenario::SignedIn,
            Pays::Here,
            false,
        );
        let mut watcher = client.subscribe();
        let app = AppClient::with_client(client, None);

        // Takes the views as they were, then those the fake's start changed,
        // which end with the settings, noting a chat to open later. Unasked,
        // the fake sends nothing more, so the next call waits.
        let mut chat = None;
        let start = async {
            loop {
                for update in app.next_updates().await {
                    match update {
                        Update::Chats { chats } =>
                            if let Some(summary) = chats.into_iter().next() {
                                chat = Some(summary.id);
                            },
                        Update::Settings { settings: Some(_) } => return,
                        _ => (),
                    }
                }
            }
        };
        timeout(Duration::from_secs(30), start).await.unwrap();
        let mut pending = Box::pin(app.next_updates());
        let wait = Duration::from_millis(100);
        assert!(timeout(wait, &mut pending).await.is_err(), "It waits");

        app.close();
        let second = Duration::from_secs(1);
        assert_eq!(timeout(second, pending).await.unwrap(), Vec::new());

        // Opening a chat sends updates to each stream in turn, so the app's
        // are ready shortly after the watcher has one.
        while let Some(Some(_)) = watcher.next().now_or_never() {}
        app.dispatch(Intent::OpenChat {
            chat: Some(chat.expect("The fake has chats")),
        });
        timeout(second, watcher.next()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        // Unbiased, `select!` would pick between ready branches at random,
        // so this tries many times.
        for _ in 0..20 {
            assert_eq!(app.next_updates().await, Vec::new());
        }

        // The client is dropped, which ends every stream of its updates.
        drop(app);
        let drained = async { while watcher.next().await.is_some() {} };
        timeout(Duration::from_secs(5), drained).await.unwrap();
    }
}
