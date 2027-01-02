//! The agent session: a client's end-to-end encrypted channel to a home,
//! through the backend's relay or a machine home's local socket. It carries
//! what need not last (streamed tokens, run states, hints, the files on the
//! home's computer, read and changed live); everything that must last goes
//! through the log.
//!
//! 1. Handshake: `Noise_NNpsk0_25519_ChaChaPoly_SHA256`, the client initiating,
//!    with the home's [`SessionPsk`] and the prologue `lexe.bot/session/v1`
//!    followed by the home id. Only a holder of the agent secret completes it.
//! 2. The client's first message is [`ToHome::Auth`]: the account key's and the
//!    device's own key's signatures over `lexe.bot/session-auth/v1` followed by
//!    the handshake hash. The home takes nothing else until the account's
//!    passes. A machine home also wants the device paired; an unpaired device
//!    may only pair.
//! 3. A session message is JSON. Each WebSocket message is one Noise transport
//!    message whose plaintext is a flag byte, 1 on a message's last piece and 0
//!    before it, and up to [`PIECE_LEN`] bytes of it.
//!
//! **Pairing** a device with a machine home: the home shows a [`PairingCode`],
//! and the two run SPAKE2 (Ed25519 group) over it, the device as A with its
//! key as identity and the home as B with its id. Each confirms the shared key
//! with an HMAC over its role, the device's key and the handshake hash, so
//! that no confirmation counts in another session or for another device.
//!
//! Both ends are state machines without I/O: the caller feeds each WebSocket
//! message to `recv`, sends what `outgoing` returns, and owns the socket. Any
//! error but a failed pairing ends the session.

use std::{cell::Cell, fmt, mem};

use lexe_byte_array::ByteArray;
use lexe_crypto::{
    ed25519, hmac,
    rng::{Crng, RngExt},
};
use lexe_serde::{base64_or_bytes, hexstr_or_bytes};
use lexe_std::array;
use secrecy::{ExposeSecret, Secret};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_with::{DefaultOnError, DisplayFromStr, serde_as};
use snow::{
    HandshakeState, TransportState,
    params::{CipherChoice, DHChoice, HashChoice, NoiseParams},
    resolvers::{CryptoResolver, DefaultResolver},
    types,
};
use spake2::{Ed25519Group, Identity, Password, Spake2};

use crate::{
    enclave::{Enclaves, PrivacyLevel},
    ids::{
        BlobHash, ChatId, ConnectFlowId, ConnectionId, ConnectorId, Effort,
        FileHash, HomeId, ModelId, NodeId, UploadId,
    },
    keys::SessionPsk,
    log::{
        ConnectionProvider, Grant, Node, PrivacyRevision, RecordRef, SecretUse,
        SignedRecord,
    },
    release::Release,
    secret::Refusal,
    share::ShareId,
    text,
    version::Software,
};

/// The most of a message one WebSocket message carries.
pub const PIECE_LEN: usize = 65_000;
/// The most a message may take, in pieces.
pub const MAX_MESSAGE_LEN: usize = 4 * 1024 * 1024;
/// The largest file a `file` message carries: its base64 fits in a message.
pub const MAX_FILE_LEN: u64 = 2 * 1024 * 1024;
/// The most encoded JSON bytes in one incognito request.
pub const MAX_INCOGNITO_MESSAGE_LEN: usize = 1024 * 1024;
/// The most encoded JSON bytes across an incognito path transfer.
pub const MAX_INCOGNITO_PATH_LEN: usize = 16 * 1024 * 1024;
/// The most entries a `files` message lists.
pub const MAX_FILE_ENTRIES: usize = 1000;
/// The most of a file that a `read_file_range` reads, or a `write_file`
/// carries. Its base64 is about a third of a message, in about 22 pieces,
/// so that one in flight fits in the relay's queue of 64 messages.
pub const MAX_FILE_CHUNK_LEN: u64 = 1024 * 1024;
/// The most files a `watch_files` names.
pub const MAX_WATCHED_FILES: usize = 1000;
/// The largest file that a client keeps a copy of, and thus the most that a
/// home reads of one it watches.
pub const MAX_COPY_LEN: u64 = 32 * 1024 * 1024;
/// How many days what is in a cloud home's Trash stays before the home
/// deletes it for good, as it starts.
pub const TRASH_DAYS: u64 = 30;
/// The longest a home takes to list a connector's tools or call one, its
/// retries included, in seconds.
pub const CONNECTOR_WAIT_SECS: u64 = 60;

// --- Messages --- //

/// A message from a client, tagged by its `kind`.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // Few, and short-lived
pub enum ToHome {
    /// The first message: the client's proof that it holds the account key,
    /// and the key the device signs with. Sent by [`ClientSession`].
    Auth {
        device_pk: ed25519::PublicKey,
        /// Hex.
        #[serde_as(as = "DisplayFromStr")]
        account_sig: ed25519::Signature,
        /// Hex.
        #[serde_as(as = "DisplayFromStr")]
        device_sig: ed25519::Signature,
        /// What the client says it is, which the home logs. Unsigned, as
        /// it proves nothing.
        // compat: Absent from builds before numbered releases.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client: Option<Software>,
        /// The client says how far it has read the log, in `seen`, in this
        /// session. Absent when false.
        // compat: Absent from a client older than the field.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        sends_seen: bool,
        /// The client shows a connector's offer. Absent when false.
        // compat: Absent from a client older than the field.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        shows_connectors: bool,
        /// The client shows offers to add another account to a connector.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        shows_another_connector: bool,
        /// The client can read incognito events on this session.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reads_incognito: bool,
    },
    /// Stream this chat's run to me; `None` to stop.
    Watch { chat: Option<ChatId> },
    /// The composer has focus: be ready.
    Focus { chat: Option<ChatId> },
    /// The first keystroke: prefill the provider's cache.
    Typing { chat: ChatId },
    /// Interrupt the chat's turns through the request that `turn` names, if
    /// it names one, which the home may not have read yet: the turn running,
    /// and each the home begins until that request ends. With none, the turn
    /// open.
    Stop {
        chat: ChatId,
        // compat: Absent from a client older than the field. A home older
        // than it stops the turn open.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<RecordRef>,
    },
    /// SPAKE2's message A. Sent by [`ClientSession::pair`].
    PairStart {
        #[serde(with = "hexstr_or_bytes")]
        msg: Vec<u8>,
    },
    /// The device's confirmation. Sent by [`ClientSession`].
    PairConfirm {
        #[serde(with = "hexstr_or_bytes")]
        confirm: [u8; 32],
    },
    /// Start connecting the user's mail or calendar at `provider`.
    Connect {
        flow: ConnectFlowId,
        provider: ConnectionProvider,
        grants: Vec<Grant>,
    },
    /// Start connecting `target`, a service's MCP server, as a `connect`
    /// does a provider: the home answers alike. With `token`, an API token
    /// the person pasted, the home connects by it in place of a sign-in.
    // compat: A home older than connectors ignores it, so a client sends
    // it only to a home whose `connections` list services.
    ConnectConnector {
        flow: ConnectFlowId,
        target: ConnectorTarget,
        // compat: A home older than pasted tokens ignores it, and asks for
        // a sign-in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<SecretValue>,
    },
    /// Forget the flow.
    ConnectCancel { flow: ConnectFlowId },
    /// List the folder at `path` on the computer. On the cloud home, it
    /// resolves as the agent's tools resolve theirs: a relative path against
    /// the agent's working directory, and `""` to that directory. On a
    /// machine home, `""` is the top, which lists the folders the computer
    /// shares with the agent, and any other path is from `~`, the user's
    /// home folder, or absolute; the home serves only what is in a shared
    /// folder. The answer, `files`, echoes `request`.
    ListFiles {
        request: u64,
        path: String,
        /// List the folder from just after this entry, in the listing's
        /// order, whether or not it is still there: the last of the part
        /// before. Absent, from the folder's start.
        // compat: Absent from a client older than the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<FileAfter>,
    },
    /// Read the file at `path`, resolved as for `list_files`. The answer,
    /// `file`, echoes `request`.
    ReadFile { request: u64, path: String },
    /// Read up to `len` bytes, at most [`MAX_FILE_CHUNK_LEN`], from `offset`
    /// of the file at `path`, resolved as for `list_files`. The answer,
    /// `file_range`, echoes `request`.
    ReadFileRange {
        request: u64,
        path: String,
        offset: u64,
        len: u64,
        /// The client reads by itself, to refresh its copy of the file, so
        /// this isn't a person's act. Absent when false, and sent only to a
        /// home whose status says `watches_files`.
        // compat: Absent from a client older than the field.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        refresh: bool,
    },
    /// Report, as `file_differs`, each of `files`, the files this client
    /// has copies of, that differs from its copy. It is the whole set, in
    /// place of the one before: an empty one ends the watch, as the
    /// session's end does. The home ignores those past the first
    /// [`MAX_WATCHED_FILES`]. Unanswered, not a person's act, and sent only
    /// to a home whose status says `watches_files`.
    WatchFiles { files: Vec<WatchedFile> },
    /// A piece of upload `upload`, the file to be at `path`, resolved as for
    /// `list_files`: `data` at `offset`. Its pieces come in order, one at a
    /// time, the first at 0 and each where the one before ended. The home
    /// gathers them in a file beside `path`, which takes `path`'s name as the
    /// `last` is written, so that no file is seen half written. A file at
    /// `path` fails the upload, unless `replace` or `base`. An upload that
    /// saves a file its client read names its `base` on every piece, and is
    /// checked against it at the `last`. An upload that fails, that
    /// `write_cancel` cancels, or whose client goes, leaves nothing. The
    /// answer, `file_written`, echoes `request`.
    WriteFile {
        request: u64,
        path: String,
        upload: UploadId,
        offset: u64,
        /// At most [`MAX_FILE_CHUNK_LEN`] bytes: base64 in JSON.
        #[serde(with = "base64_or_bytes")]
        data: Vec<u8>,
        last: bool,
        replace: bool,
        /// What the file at `path` held as the client read it. The upload
        /// takes that file's place, whatever its `replace`, and keeps its
        /// permission bits, or fails as `changed` if the file holds anything
        /// else or is gone. A link at `path` fails it. Sent only to a home
        /// whose status says `checks_writes`.
        // compat: Absent from a client older than the field. A home older
        // than it goes by `replace` alone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<FileHash>,
    },
    /// Cancel upload `upload`, unanswered.
    WriteCancel { upload: UploadId },
    /// Make a folder at `path`, resolved as for `list_files`, in a folder
    /// that is there; anything at `path` fails it. The answer,
    /// `file_changed`, echoes `request`.
    MakeFolder { request: u64, path: String },
    /// Rename the file or folder at `from` to `to`, both resolved as for
    /// `list_files`, which may be in another folder; anything at `to` fails
    /// it, and is never replaced. The answer, `file_changed`, echoes
    /// `request`.
    RenameFile {
        request: u64,
        from: String,
        to: String,
    },
    /// Remove the file at `path`, resolved as for `list_files`, or the
    /// folder: with what is in it if `recursive`, else only if empty. The
    /// answer, `file_changed`, echoes `request`.
    RemoveFile {
        request: u64,
        path: String,
        recursive: bool,
    },
    /// Move the file or folder at `path`, resolved as for `list_files`, to
    /// the Trash, which the computer's file manager shares: only what is in
    /// the home folder, and only on a home whose status says `has_trash`.
    /// The answer, `file_trashed`, echoes `request`.
    TrashFile { request: u64, path: String },
    /// List what is in the Trash. The answer, `trash_listed`, echoes
    /// `request`.
    ListTrash { request: u64 },
    /// Put the Trash's entry `id` back where it was: in its old folder,
    /// made again if gone, under a new name if its own is taken. The answer,
    /// `trash_restored`, echoes `request`.
    RestoreTrash { request: u64, id: String },
    /// Delete the Trash's entry `id` for good, or with no `id`, all that is
    /// in the Trash. The answer, `file_changed`, echoes `request`.
    DeleteTrash {
        request: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// Take the server's log as it is now: the halted home forgets what it
    /// read, a machine home's replica or a cloud home's mark, and starts
    /// again, reading the log anew. Its sessions close as it stops, and the
    /// clients connect again. A home that hasn't halted answers
    /// `start_over_refused`, and one older than the message ignores it.
    StartOver,
    /// Restart into the release the status's `update` names: the machine
    /// home's `lexebot` switches to it and restarts. Its sessions close as
    /// it stops, and the clients connect again. A home with no update ready
    /// answers `update_refused`, and one older than the message ignores it.
    Update,
    /// Keep secret `name` with `value`, for `uses`, and with `sites` for
    /// the `request` use, in place of any secret of that name. Only a cloud
    /// home keeps secrets. The answer, `secret_changed`, echoes `request`;
    /// a home older than the message ignores it.
    PutSecret {
        request: u64,
        name: String,
        value: SecretValue,
        uses: Vec<SecretUse>,
        sites: Vec<String>,
    },
    /// Use secret `name` for `uses`, with `sites` for the `request` and
    /// `page` uses, keeping its value, which no device need send again. The
    /// answer, `secret_changed`, echoes `request`; a home older than the
    /// message ignores it.
    SetSecretUses {
        request: u64,
        name: String,
        uses: Vec<SecretUse>,
        sites: Vec<String>,
    },
    /// Delete secret `name`. The answer, `secret_changed`, echoes `request`.
    DeleteSecret { request: u64, name: String },
    /// A picture of `chat`'s tab in the agent's browser, newer than the one
    /// the device shows, whose `seq` is `after`. The home answers at once
    /// if it has one, or else once one comes, or `same` after
    /// [`BrowserFrameOutcome::WAIT_SECS`]. The device asks for the next
    /// only once it has the answer. A second ask of the device's for the
    /// chat replaces the first, which is answered `same`. The answer,
    /// `browser_frame`, echoes `request`. An ask counts as the person's act.
    BrowserFrame {
        request: u64,
        chat: ChatId,
        after: Option<u64>,
        /// The widest picture the device takes, in pixels, as
        /// [`BrowserFrameOutcome::clamp_width`] takes it.
        max_width: u32,
    },
    /// Take control of `chat`'s tab in the agent's browser, which moves it
    /// from any other device of the account, or give it back. The answer,
    /// `browser_control`, echoes `request`.
    BrowserControl {
        request: u64,
        chat: ChatId,
        take: bool,
    },
    /// The person's input to `chat`'s tab in the agent's browser, in order,
    /// at most [`BrowserInput::MAX_EVENTS`]. Unanswered, and ignored unless
    /// this device holds the tab's control.
    BrowserInput {
        chat: ChatId,
        events: Vec<BrowserInput>,
    },
    /// The person took control of the cloud home's desktop on this device,
    /// or gave it back, as `take` says. While any device holds it, the
    /// agent's browser calls wait. A take lapses unless repeated, so the
    /// device repeats it while the person's input goes on. Unanswered. A
    /// machine home, and one older than the message, ignore it.
    DesktopControl { take: bool },
    /// How far this device has read the log: `None` if it holds none of it
    /// to vouch for, as a new device. A client whose `auth` says
    /// `sends_seen` sends it to a cloud home as the session opens, and again
    /// as its copy of the log grows. Unanswered. A machine home, and one
    /// older than the message, ignore it.
    Seen { read: Option<SeenMark> },
    /// This device can read shared links from the sealed log.
    ShareReceiver,
    /// Publish one copy at the person's request in Files. Never replayed.
    ShareFile { request: NodeId, path: String },
    /// A request on a session whose status advertises incognito.
    Incognito { request: IncognitoRequest },
    /// The device turned the account's lock on. It sends the signed record to
    /// a cloud home as it writes it, and again as each session opens until it
    /// has read the record in the log, so that a server that withholds the
    /// record can't keep the home's outside route open. Unanswered but for a
    /// new status ([`ToClient::Status`]'s `privacy_edit`). A machine home,
    /// and one older than the message, ignore it.
    Relock { record: Relock },
    /// A kind this version doesn't know, which the home ignores.
    #[serde(other)]
    Unknown,
}

/// A message from a home, tagged by its `kind`.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToClient {
    /// The computer and each running chat, sent on connect and on change.
    Status {
        computer: ComputerState,
        runs: Vec<Run>,
        /// A machine home's sandbox. `None` from the cloud home, and from a
        /// machine home older than the field.
        #[serde(default)]
        sandbox: Option<SandboxState>,
        /// The home's `lexebot`, as it names itself.
        // compat: Absent from builds before numbered releases.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lexebot: Option<Software>,
        /// A newer release this machine's `lexebot` has downloaded and
        /// verified, and restarts into when a client asks. Absent unless one
        /// is, and from a home older than the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        update: Option<Release>,
        /// Why the home halted, if it has, in words for its user. A halted
        /// home found the server's log other than it read, or past one of
        /// its limits, so it runs and writes nothing, and the requests to
        /// it wait. Absent while it runs, and from a home older than the
        /// field, which says nothing of a halt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        halted: Option<String>,
        /// The computer's disk, as the cloud home last measured it. Absent
        /// from a machine home, whose disk is its user's own, and until the
        /// first measure. A status goes out for the first measure and as the
        /// disk crosses into [`DiskUse::almost_full`] or out of it; any other
        /// change waits for the next.
        // compat: Absent from a home older than the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        disk: Option<DiskUse>,
        /// The home takes `read_file_range`, `write_file`, `write_cancel`,
        /// `make_folder`, `rename_file` and `remove_file`. Absent when
        /// false.
        // compat: Absent from a home older than these messages, which
        // ignores them.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        changes_files: bool,
        /// The home takes a `base` in a `write_file`. Absent when false.
        // compat: Absent from a home older than the field, which ignores a
        // `base` and goes by `replace` alone.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        checks_writes: bool,
        /// The home takes `watch_files`, and `refresh` in a
        /// `read_file_range`. Only a cloud home does. Absent when false.
        // compat: Absent from a home older than these, which ignores them.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        watches_files: bool,
        /// The home takes `trash_file`, `list_trash`, `restore_trash` and
        /// `delete_trash`. Only a cloud home does. Absent when false.
        // compat: Absent from a home older than these, which ignores them.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        has_trash: bool,
        /// The home takes `set_secret_uses`. Only a cloud home does. Absent
        /// when false.
        // compat: Absent from a home older than the message, which ignores
        // it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        sets_secret_uses: bool,
        /// The home stops a chat's turns through the request that a `stop`'s
        /// `turn` names, and so takes the same stop again harmlessly. Absent
        /// when false.
        // compat: Absent from a home older than the name, which reads such
        // a stop as one of the turn open.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        stops_through: bool,
        /// The home takes `set_effort` and a new chat's `effort`. Absent when
        /// false.
        // compat: Absent from a home older than efforts, which refuses the
        // one and ignores the other.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        sets_effort: bool,
        /// The home takes `select_model` with its conditional writer. Absent
        /// when false.
        // compat: Absent from an older home, which refuses the request.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        selects_model: bool,
        /// The home takes file shares and stop requests.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        shares_files: bool,
        /// The home started without its computer, as on a plan with none:
        /// `computer` stays `absent`, and it takes no file, Trash or desktop
        /// message. Absent when false.
        // compat: Absent from a home older than the field.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_computer: bool,
        /// What the home's checkers last verified of the enclaves it calls.
        /// `None` if it isn't [`Enclaves`], so that the status still reads.
        // compat: Absent from a home older than the field.
        #[serde_as(as = "DefaultOnError")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enclaves: Option<Enclaves>,
        /// The home enforces the account's TEE-only and shared-memory
        /// preferences. Absent when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        enforces_tee_only: bool,
        /// This home can run incognito turns on this session.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        incognito: bool,
        /// The privacy edit the home acts on: the last [`ToHome::Relock`]
        /// whose record it hasn't read in the log, or else the last effective
        /// edit it read there. Absent before the first, and from a home older
        /// than the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        privacy_edit: Option<RecordRef>,
        /// A cloud home that enforces the account's lock and has the outside
        /// route ([`outside`](crate::outside)), whether the lock is on or off
        /// and whatever models the server offers. Absent when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reaches_outside_tee: bool,
    },
    /// A reply or turn event for the incognito chat's owning session.
    Incognito { event: IncognitoEvent },
    /// More of an item still being made. After `watch`, a first delta per
    /// open item carries all of it so far.
    Delta {
        chat: ChatId,
        item: NodeId,
        /// `field` because the message's own tag is `kind`.
        field: DeltaField,
        text: String,
    },
    /// The item is finished and in the log.
    Item { chat: ChatId, node: NodeId },
    /// A chat's run changed state.
    Run(Run),
    /// The device must pair before anything else. Sent by
    /// [`HomeSession`].
    PairRequired,
    /// SPAKE2's message B, and the home's confirmation. Sent by
    /// [`HomeSession::pair`].
    PairReply {
        #[serde(with = "hexstr_or_bytes")]
        msg: Vec<u8>,
        #[serde(with = "hexstr_or_bytes")]
        confirm: [u8; 32],
    },
    /// The device is paired, and a full client. Sent by [`HomeSession`].
    Paired,
    /// The code was wrong, expired or used up. Sent by [`HomeSession`].
    PairFailed,
    /// What the home can connect, sent on connect and on change.
    Connections { state: ConnectionsState },
    /// The home is at work on flow `flow`, which the client sent. Sent
    /// before anything else of the flow, each time a client sends it, so
    /// that the client leaves the flow's end to the home. When the home
    /// halted, the flow ended lately or too many flows are open, the client
    /// gets the flow's end alone.
    // compat: A home older than it says nothing of a flow before its link
    // or its end.
    ConnectBegun { flow: ConnectFlowId },
    /// Open `url` in the device's browser, until `expires_at`, in unix
    /// seconds. Whoever has it could sign in with an account of their own
    /// in the user's place, so it goes nowhere else.
    ConnectOpen {
        flow: ConnectFlowId,
        url: ConnectUrl,
        expires_at: u64,
    },
    /// How the flow ended.
    ConnectEnded {
        flow: ConnectFlowId,
        outcome: ConnectOutcome,
    },
    /// The answer to `list_files` `request`, to the client that asked
    /// alone.
    Files { request: u64, outcome: FilesOutcome },
    /// The answer to `read_file` `request`, to the client that asked alone.
    File { request: u64, outcome: FileOutcome },
    /// The answer to `read_file_range` `request`, to the client that asked
    /// alone.
    FileRange {
        request: u64,
        outcome: FileRangeOutcome,
    },
    /// The answer to `write_file` `request`, to the client that asked
    /// alone.
    FileWritten {
        request: u64,
        outcome: FileWrittenOutcome,
    },
    /// The answer to `make_folder`, `rename_file`, `remove_file` or
    /// `delete_trash` `request`, to the client that asked alone.
    FileChanged {
        request: u64,
        outcome: FileChangedOutcome,
    },
    /// The answer to `trash_file` `request`, to the client that asked
    /// alone.
    FileTrashed {
        request: u64,
        outcome: FileTrashedOutcome,
    },
    /// The answer to `list_trash` `request`, to the client that asked
    /// alone.
    TrashListed {
        request: u64,
        outcome: TrashListedOutcome,
    },
    /// The answer to `restore_trash` `request`, to the client that asked
    /// alone.
    TrashRestored {
        request: u64,
        outcome: TrashRestoredOutcome,
    },
    /// The file at `path`, as a `watch_files` names it, differs from the
    /// copy whose hash that gave, then from what was last reported. Sent
    /// once per difference, to the client that watches alone.
    FileDiffers { path: String, change: FileChange },
    /// Why the home didn't start over, as `start_over` asked, in words for
    /// its user, to the client that asked alone. The home changed nothing.
    StartOverRefused { why: String },
    /// Why the home didn't update, as `update` asked, in words for its
    /// user, to the client that asked alone. The home changed nothing.
    UpdateRefused { why: String },
    /// The answer to `put_secret`, `set_secret_uses` or `delete_secret`
    /// `request`, to the client that asked alone.
    SecretChanged {
        request: u64,
        outcome: SecretOutcome,
    },
    /// The answer to `browser_frame` `request`, to the client that asked
    /// alone.
    BrowserFrame {
        request: u64,
        outcome: BrowserFrameOutcome,
    },
    /// The answer to `browser_control` `request`, to the client that asked
    /// alone.
    BrowserControl {
        request: u64,
        outcome: BrowserControlOutcome,
    },
    /// The answer to a Files share, only to the device that asked.
    ShareFinished {
        request: NodeId,
        outcome: ShareOutcome,
    },
    /// A kind this version doesn't know, which the client ignores.
    #[serde(other)]
    Unknown,
}

/// An incognito chat's commands on its owning session.
#[serde_as]
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IncognitoRequest {
    /// A fragment of the serialized path. Start at offset zero with a new
    /// transfer ID. Wait for `PathTaken` before sending the next fragment
    /// or starting the run.
    Path {
        transfer: NodeId,
        /// Bytes of the path already acknowledged for this transfer.
        offset: usize,
        #[serde(with = "base64_or_bytes")]
        data: Vec<u8>,
        last: bool,
    },
    Run {
        transfer: NodeId,
        run: IncognitoRun,
    },
    Approve {
        transfer: NodeId,
        run: IncognitoRun,
        call: NodeId,
        receipt: NodeId,
        allow: bool,
        /// The account key's signature over
        /// [`approval_message`](crate::log::Request::approval_message),
        /// for a call that waits for a signed approval. Hex.
        #[serde_as(as = "Option<DisplayFromStr>")]
        #[serde(skip_serializing_if = "Option::is_none")]
        sig: Option<ed25519::Signature>,
    },
    Stop {
        chat: ChatId,
        turn: NodeId,
    },
    /// A private request from a newer device, which the session skips.
    #[serde(other)]
    Unknown,
}

/// An incognito path, serialized once and split across `Path` requests.
#[derive(Clone, Serialize, Deserialize)]
pub struct IncognitoPath {
    pub nodes: Vec<Node>,
    /// Images in attachment order, tied to user nodes of this path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<IncognitoImage>,
}

/// A user image sent inside an incognito transfer.
#[derive(Clone, Serialize, Deserialize)]
pub struct IncognitoImage {
    pub node: NodeId,
    pub media_type: String,
    #[serde(with = "base64_or_bytes")]
    pub data: Vec<u8>,
}

/// A new turn or a continuation after approval.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct IncognitoRun {
    pub chat: ChatId,
    /// The ID of the user node that opened the turn.
    pub turn: NodeId,
    pub model: ModelId,
    pub effort: Option<Effort>,
    pub privacy: IncognitoPrivacy,
    pub tz: Option<String>,
    pub cache: IncognitoCache,
}

/// The route and account privacy settings the device confirmed.
#[derive(Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct IncognitoPrivacy {
    pub level: PrivacyLevel,
    pub revision: Option<FileHash>,
    /// The device confirmed sending on a route outside a TEE.
    pub confirmed: bool,
}

impl IncognitoPrivacy {
    /// An opaque name for the revision of the account's privacy settings.
    pub fn revision(revision: Option<PrivacyRevision>) -> Option<FileHash> {
        revision.map(|revision| {
            let bytes =
                serde_json::to_vec(&revision).expect("Revision serializes");
            FileHash::of(&bytes)
        })
    }
}

/// Random values kept by the owning device for the chat's provider cache.
#[derive(Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct IncognitoCache {
    #[serde(with = "hexstr_or_bytes")]
    pub key: [u8; 16],
    #[serde(with = "hexstr_or_bytes")]
    pub namespace: [u8; 32],
}

/// Incognito replies and turn events, sent only to the requesting session.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IncognitoEvent {
    PathTaken {
        transfer: NodeId,
        taken: usize,
    },
    PathRefused {
        transfer: NodeId,
        why: IncognitoRefusal,
    },
    Delta {
        chat: ChatId,
        turn: NodeId,
        item: NodeId,
        field: DeltaField,
        text: String,
    },
    Node {
        chat: ChatId,
        turn: NodeId,
        node: Node,
    },
    /// A picture of the tool result that comes after it, which names it by
    /// `hash` in a [`Part::Blob`](crate::log::Part::Blob). The device alone
    /// keeps it: nothing can be downloaded by that hash, and a later path
    /// carries only the node.
    Picture {
        chat: ChatId,
        turn: NodeId,
        /// Random, so it says nothing of the picture.
        hash: BlobHash,
        #[serde(with = "base64_or_bytes")]
        data: Vec<u8>,
    },
    Finished {
        chat: ChatId,
        turn: NodeId,
        outcome: IncognitoOutcome,
    },
    Refused {
        chat: ChatId,
        turn: NodeId,
        why: IncognitoRefusal,
    },
    /// A better title for the chat, once its first turn is done. It may come
    /// before or after that turn's [`Self::Finished`], or never.
    Title {
        chat: ChatId,
        turn: NodeId,
        title: String,
    },
    /// A private event from a newer home.
    #[serde(other)]
    Unknown,
}

impl fmt::Debug for IncognitoRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IncognitoRequest(..)")
    }
}

impl fmt::Debug for IncognitoEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IncognitoEvent(..)")
    }
}

/// The result of a turn that began.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IncognitoOutcome {
    Done,
    Cut,
    Stopped,
    Approval {
        call: NodeId,
        receipt: NodeId,
    },
    Failed {
        why: IncognitoRefusal,
    },
    #[serde(other)]
    Unknown,
}

/// A private request failure that carries no content from the turn.
#[derive(
    Copy,
    Clone,
    Debug,
    Eq,
    PartialEq,
    Serialize,
    Deserialize,
    thiserror::Error
)]
#[serde(rename_all = "snake_case")]
pub enum IncognitoRefusal {
    #[error("This home doesn't offer incognito chats.")]
    Unsupported,
    #[error(
        "This incognito chat is too large to continue. Try sending fewer or \
         smaller images, or start a new incognito chat."
    )]
    TooLarge,
    #[error("This incognito path is incomplete or invalid.")]
    Path,
    #[error("This attachment can't be used in the incognito turn.")]
    Attachment,
    #[error(
        "The incognito chat already has a turn, or the home has too many running."
    )]
    Busy,
    #[error("This incognito approval is no longer available.")]
    Approval,
    #[error("This home's account log isn't ready.")]
    Checking,
    #[error("The incognito model or privacy choice is no longer available.")]
    Model,
    #[error("The account is out of credit.")]
    NoCredit,
    #[error("The incognito turn couldn't finish.")]
    Turn,
    #[error("The home refused the incognito request.")]
    #[serde(other)]
    Unknown,
}

/// The computer the agent's tools act on.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComputerState {
    /// Asleep, or not started.
    Absent,
    Starting,
    Ready,
    Failed,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShareOutcome {
    /// Read the link from this copy's record in the sealed account log.
    Done {
        id: ShareId,
    },
    Failed {
        why: String,
    },
    #[serde(other)]
    Unknown,
}

/// The computer's disk: the filesystem that holds the agent's home.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DiskUse {
    pub total_bytes: u64,
    /// The total less what an unprivileged user may still write.
    pub used_bytes: u64,
}

/// Whether a machine home's commands run in its sandbox, tagged by its
/// `state`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SandboxState {
    /// They do, so in `auto` mode they run without asking.
    InForce,
    /// The sandbox can't run, or doesn't hold, as `why` says, so every
    /// command asks for approval, whatever the mode.
    Off { why: String },
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// A chat's run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub chat: ChatId,
    pub state: RunState,
    /// Why the run ended, if it failed.
    pub error: Option<String>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Idle,
    /// The model is answering.
    Thinking,
    /// A tool runs.
    Tool,
    /// A tool call waits for an `approve` request.
    WaitingApproval,
    /// The computer is starting for a tool call.
    Waking,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What a home can connect, tagged by its `state`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ConnectionsState {
    /// It connects `providers`, as its backend configured it, each with
    /// what `connectable` says it grants there. An older home sends no
    /// `connectable`, and a newer one an entry per provider.
    Ready {
        providers: Vec<ConnectionProvider>,
        #[serde(default)]
        connectable: Vec<Connectable>,
        /// The services it offers connectors to; `None` from a home that
        /// connects none.
        // compat: Absent from a home older than connectors.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        listed: Option<Vec<ListedConnector>>,
        /// Whether the home accepts [`ConnectorTarget::Another`].
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        another_connector: bool,
    },
    /// It hasn't read its vault yet, so it can't tell. A flow begun now
    /// waits for the read.
    Starting,
    /// Neither connects nor uses a connection, as `why` says.
    Unavailable { why: String },
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

impl ConnectionsState {
    /// Ready to connect `providers`, each with what this version grants
    /// there, and connectors to `listed`.
    pub fn ready(
        providers: Vec<ConnectionProvider>,
        listed: Vec<ListedConnector>,
    ) -> Self {
        let connectable = providers.iter().map(|&provider| Connectable {
            provider,
            grants: provider.grants().to_vec(),
        });
        let connectable = connectable.collect();
        Self::Ready {
            providers,
            connectable,
            listed: Some(listed),
            another_connector: true,
        }
    }
}

/// A provider a home can connect, and what a connection there can grant.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Connectable {
    pub provider: ConnectionProvider,
    pub grants: Vec<Grant>,
}

/// A service that a home offers a connector to.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ListedConnector {
    /// Names it in a [`ConnectorTarget::Listed`].
    pub key: String,
    pub name: String,
    /// Its server's host.
    pub host: String,
    /// Who runs its server.
    pub run_by: String,
    /// What the agent reaches through it, such as "mail, calendar and
    /// to-dos".
    pub what: String,
    /// Where a person makes an API token that its server takes in place of
    /// a sign-in, if it takes one, such as "In the web app: Settings >
    /// Account & Security > API Token".
    // compat: Absent from a home older than pasted tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_at: Option<String>,
}

/// What a `connect_connector` connects, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectorTarget {
    /// The listed service of `key`.
    Listed { key: String },
    /// The server at `url`, an https URL, named `name`, else by its host.
    Address { url: String, name: Option<String> },
    /// Connector `connector`, which signs in again.
    Again { connector: ConnectorId },
    /// A new account at `connector`'s server, with its own name.
    Another {
        connector: ConnectorId,
        name: String,
    },
    /// A target this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// A secret's value, as a client sends it to its home, which alone keeps
/// it: its `Debug` shows none of it.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretValue(String);

/// How a `put_secret`, a `set_secret_uses` or a `delete_secret` ended,
/// tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SecretOutcome {
    /// The vault and the log have it.
    Done,
    /// The home changed nothing, as the refusal says.
    Refused(Refusal),
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// A connect flow's sign-in link. Whoever has it could sign in with an
/// account of their own in the user's place, so its `Debug` shows none of
/// it.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConnectUrl(String);

/// How a flow that connects the user's mail or calendar ended, tagged by
/// its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectOutcome {
    /// The log has the connection's record.
    Connected {
        connection: ConnectionId,
    },
    /// The log has the connector's record.
    ConnectorConnected {
        connector: ConnectorId,
    },
    /// As `why` says, for the user.
    Failed {
        why: String,
    },
    Expired,
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `list_files`, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FilesOutcome {
    /// The folder at `path`, as it resolved, holds `entries`: folders
    /// first, then by name, at most [`MAX_FILE_ENTRIES`] from just after
    /// `after`. `more` says it holds others after them. At the top of a
    /// machine home's files, the entries are its shared folders, in the
    /// list's order, each a folder named by its path, whatever `after` was
    /// asked.
    Listed {
        path: String,
        entries: Vec<FileEntry>,
        more: bool,
        /// On a machine home, the shared folder that holds it, by its path;
        /// `None` at the top, and on the cloud home.
        // compat: Absent from a home older than the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        share: Option<String>,
        /// Nothing in it may be changed: the top of a machine home's files,
        /// or a folder shared to read only. Absent when false.
        // compat: Absent from a home older than the field.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        read_only: bool,
        /// The `after` that this part answers, as asked. Absent from the
        /// folder's start, at the top of a machine home's files, and from a
        /// home older than the field, which lists from the start whatever
        /// it was asked: so a client tells that it got the start again.
        // compat: Absent from a home older than the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<FileAfter>,
    },
    /// As `why` says, for the user.
    Failed { why: String },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// An entry of a folder on the computer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub kind: FileKind,
    /// In bytes, for a file alone.
    pub size: Option<u64>,
}

/// An entry of a folder that a listing goes on from: the last that the
/// part before it gave.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FileAfter {
    pub name: String,
    /// It was a folder, which sorts before what isn't.
    pub dir: bool,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    File,
    Dir,
    /// A link, a socket or a device, which a client doesn't open.
    Other,
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `read_file`, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileOutcome {
    /// The file at `path`, as it resolved: its `size` bytes, `data`, base64
    /// in JSON.
    Read {
        path: String,
        size: u64,
        #[serde(with = "base64_or_bytes")]
        data: Vec<u8>,
    },
    /// The file is `size` bytes, over the `limit` a message carries,
    /// [`MAX_FILE_LEN`].
    TooLarge { size: u64, limit: u64 },
    /// As `why` says, for the user.
    Failed { why: String },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `read_file_range`, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileRangeOutcome {
    /// `data`, base64 in JSON, read from `offset` of the file, which is
    /// `size` bytes as it is now. It is shorter than asked only at the
    /// file's end.
    Read {
        offset: u64,
        size: u64,
        #[serde(with = "base64_or_bytes")]
        data: Vec<u8>,
    },
    /// As `why` says, for the user.
    Failed { why: String },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `write_file`, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileWrittenOutcome {
    /// The upload holds `taken` bytes. After its last piece, they are the
    /// file at its path.
    Written { taken: u64 },
    /// The file at its path isn't the upload's `base`: it holds something
    /// else, or is gone. `why` says so, for the user. The upload is gone.
    // compat: A client older than the kind sends no `base`.
    Changed { why: String },
    /// As `why` says, for the user. The upload is gone.
    Failed { why: String },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `make_folder`, `rename_file`, `remove_file` or
/// `delete_trash`, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileChangedOutcome {
    Done,
    /// As `why` says, for the user.
    Failed {
        why: String,
    },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `trash_file`, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileTrashedOutcome {
    /// It is in the Trash as `entry`, which `restore_trash` puts back.
    Done { entry: TrashEntry },
    /// As `why` says, for the user. Nothing moved.
    Failed { why: String },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `list_trash`, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrashListedOutcome {
    /// What is in the Trash, newest first, at most [`MAX_FILE_ENTRIES`].
    Listed { entries: Vec<TrashEntry> },
    /// As `why` says, for the user.
    Failed { why: String },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `restore_trash`, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrashRestoredOutcome {
    /// It is back at `path`, in the form `list_files` takes: where it was,
    /// or under a new name if its own was taken.
    Done { path: String },
    /// As `why` says, for the user. It stays in the Trash.
    Failed { why: String },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// A file or folder in the Trash.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TrashEntry {
    /// Its name in the Trash, which `restore_trash` and `delete_trash`
    /// take: its own, or that with a number if the Trash held one of that
    /// name.
    pub id: String,
    /// Its own name, which it had where it was.
    pub name: String,
    /// The folder it was in, in the form `list_files` takes.
    pub from: String,
    /// When it was moved to the Trash, in unix seconds.
    pub deleted: u64,
    pub folder: bool,
}

/// A device's signed `privacy` record that turns the account's lock on, as
/// the device seals it for the log: the signature, then the JSON it covers.
/// Serialized as base64.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Relock(#[serde(with = "base64_or_bytes")] Vec<u8>);

impl Relock {
    /// `signed`, if it turns the lock on.
    pub fn new(signed: &SignedRecord) -> Option<Self> {
        signed.as_relock().map(|_| Self(signed.to_bytes()))
    }

    /// The record's name, if the account key `account_pk` signed it for the
    /// log of `epoch`, and it turns the lock on. Only devices hold that key,
    /// so no server or home can make one. Whether its writer is a device, and
    /// not a home's id, is for the reader of the log to check.
    pub fn open(
        &self,
        account_pk: &ed25519::PublicKey,
        epoch: u32,
    ) -> Option<RecordRef> {
        let (sig, json) =
            self.0.split_first_chunk::<{ ed25519::Signature::LEN }>()?;
        let sig = ed25519::Signature::new(*sig);
        let signed = SignedRecord::parse(sig, json.to_vec()).ok()?;
        let (its_epoch, name) = signed.as_relock()?;
        (its_epoch == epoch && signed.is_signed_by(account_pk)).then_some(name)
    }
}

/// How far a device has read the log: through record `seq` of `epoch`,
/// whose chained hash ([`Mark::chain`]) is `hash`.
///
/// [`Mark::chain`]: crate::mark::Mark::chain
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SeenMark {
    pub epoch: u32,
    pub seq: u64,
    #[serde(with = "hexstr_or_bytes")]
    pub hash: [u8; 32],
}

/// A file that a client has a copy of, for the home to watch.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WatchedFile {
    /// As the home resolved it.
    pub path: String,
    /// Of the copy's bytes.
    pub hash: FileHash,
}

/// How a watched file differs from what its client has.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    /// It holds other bytes.
    Changed,
    /// Nothing is there, or no longer a plain file.
    Gone,
    /// A change this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `browser_frame`, tagged by its `kind`. Its `Debug` shows a
/// picture as the count of its bytes.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserFrameOutcome {
    /// A picture of the tab newer than `after`: a JPEG of at most
    /// [`Self::MAX_FRAME_LEN`] bytes and the ask's width, base64 in JSON.
    /// `width` and `height` are the page's viewport in CSS pixels, which a
    /// pointer's `x` and `y` are in, whatever the picture's own size.
    Frame {
        seq: u64,
        #[serde(with = "base64_or_bytes")]
        data: Vec<u8>,
        width: u32,
        height: u32,
        view: BrowserViewState,
    },
    /// No newer picture came within [`Self::WAIT_SECS`], or a newer ask
    /// replaced this one. The device asks again.
    Same { view: BrowserViewState },
    /// No view can be had, as `why` says, for the person: the chat has no
    /// page in the browser, or the computer is unavailable.
    Closed { why: String },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// The tab as a `browser_frame` answer shows it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BrowserViewState {
    /// The page's host, never its whole address, as a [`text::cut_label`]
    /// of at most [`Self::MAX_HOST_CHARS`]. `None` for a page without one.
    pub host: Option<String>,
    /// The page's title, as a [`text::cut_label`] of at most
    /// [`Self::MAX_TITLE_CHARS`]; empty for none.
    pub title: String,
    /// Who holds the tab's control, as the asking device sees it.
    pub control: BrowserControlState,
    /// Whether a browser call of the agent's waits for the person to give
    /// control back.
    pub waiting: bool,
}

/// Who holds a tab's control, as a device sees it.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserControlState {
    Mine,
    /// Another device of the account.
    Other,
    None,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What came of a `browser_control`, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserControlOutcome {
    Done,
    /// As `why` says, for the person.
    Refused {
        why: String,
    },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// A person's input to a tab, tagged by its `kind`. A point is in the
/// page's viewport, in CSS pixels, as a frame's `width` and `height` are.
/// Its `Debug` shows its kind alone, and a text's length.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserInput {
    /// The mouse moved to a point, or a button went down or up there.
    /// `clicks` counts a down's clicks in a row: 2 for a double click.
    Pointer {
        act: PointerAct,
        x: i32,
        y: i32,
        button: PointerButton,
        clicks: u8,
    },
    /// The wheel turned at a point, by `dx` and `dy` CSS pixels.
    Wheel { x: i32, y: i32, dx: i32, dy: i32 },
    /// A key went down or up. `key` and `code` as a browser's keyboard
    /// event names them, as `"a"` and `"KeyA"`, or `"Enter"` and `"Enter"`.
    Key {
        act: KeyAct,
        key: String,
        code: String,
        ctrl: bool,
        shift: bool,
        alt: bool,
        meta: bool,
    },
    /// Text to put where the caret is, as a paste, a phone's keyboard or
    /// an input method puts it, of at most [`Self::MAX_TEXT_CHARS`].
    Text { text: String },
    /// A kind this version doesn't know, which the home ignores.
    #[serde(other)]
    Unknown,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerAct {
    Move,
    Down,
    Up,
    /// An act this version doesn't know, which the home ignores.
    #[serde(other)]
    Unknown,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerButton {
    Left,
    Middle,
    Right,
    /// A button this version doesn't know, which the home ignores.
    #[serde(other)]
    Unknown,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyAct {
    Down,
    Up,
    /// An act this version doesn't know, which the home ignores.
    #[serde(other)]
    Unknown,
}

impl BrowserFrameOutcome {
    /// The most bytes of a frame's picture.
    pub const MAX_FRAME_LEN: usize = 256 * 1024;
    /// The narrowest and widest an ask's `max_width` is taken as.
    pub const MIN_WIDTH: u32 = 320;
    pub const MAX_WIDTH: u32 = 1600;
    /// How long an ask waits for a newer picture before it is answered
    /// `same`.
    pub const WAIT_SECS: u64 = 10;

    /// `max_width`, as an ask's is taken.
    pub fn clamp_width(max_width: u32) -> u32 {
        max_width.clamp(Self::MIN_WIDTH, Self::MAX_WIDTH)
    }
}

impl fmt::Debug for BrowserFrameOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame {
                seq,
                data,
                width,
                height,
                view,
            } => f
                .debug_struct("Frame")
                .field("seq", seq)
                .field("bytes", &data.len())
                .field("width", width)
                .field("height", height)
                .field("view", view)
                .finish_non_exhaustive(),
            Self::Same { view } =>
                f.debug_struct("Same").field("view", view).finish(),
            Self::Closed { why } =>
                f.debug_struct("Closed").field("why", why).finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

impl BrowserViewState {
    pub const MAX_HOST_CHARS: usize = 100;
    pub const MAX_TITLE_CHARS: usize = 100;

    /// The state of a tab whose page is at `host` with `title`, as a page
    /// gives them, cleaned.
    pub fn new(
        host: Option<&str>,
        title: &str,
        control: BrowserControlState,
        waiting: bool,
    ) -> Self {
        Self {
            host: host
                .and_then(|host| text::cut_label(host, Self::MAX_HOST_CHARS)),
            title: text::cut_label(title, Self::MAX_TITLE_CHARS)
                .unwrap_or_default(),
            control,
            waiting,
        }
    }
}

impl BrowserInput {
    /// The most events a `browser_input` takes; the home drops the rest.
    pub const MAX_EVENTS: usize = 64;
    /// The most characters of a `text` event; the home drops a longer one.
    pub const MAX_TEXT_CHARS: usize = 4096;
}

impl fmt::Debug for BrowserInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Pointer { .. } => "Pointer",
            Self::Wheel { .. } => "Wheel",
            Self::Key { .. } => "Key",
            Self::Text { text } => {
                let chars = text.chars().count();
                return f
                    .debug_struct("Text")
                    .field("chars", &chars)
                    .finish_non_exhaustive();
            }
            Self::Unknown => return f.write_str("Unknown"),
        };
        f.debug_struct(kind).finish_non_exhaustive()
    }
}

/// Which part of an item a delta extends.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeltaField {
    Text,
    Reasoning,
    /// A tool call's name, whole, sent once as the call begins, before any
    /// of its input.
    // compat: An older client reads it as `Unknown`, and ignores it.
    ToolName,
    ToolInput,
    ToolOutput,
    /// A part this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// Why a session ended.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum SessionError {
    /// Not this home's psk or prologue, or not a handshake message.
    #[error("Handshake failed")]
    Handshake,
    /// Tampered with, reordered, or not this session's.
    #[error("A message doesn't open")]
    Decrypt,
    #[error("Malformed message")]
    Malformed,
    #[error("Message longer than {MAX_MESSAGE_LEN} bytes")]
    TooLong,
    #[error("The account key didn't sign the session")]
    BadAccountSig,
    #[error("The device key didn't sign the session")]
    BadDeviceSig,
    #[error("A message before auth")]
    NotAuthenticated,
    #[error("An unpaired device's message other than pairing")]
    NotPaired,
    /// A message this end doesn't take now, or ever from the other end.
    #[error("Unexpected message")]
    Unexpected,
    #[error("The session has ended")]
    Closed,
}

// --- Client --- //

/// A client's end of a session.
pub struct ClientSession {
    home: HomeId,
    state: ClientState,
    outgoing: Vec<Vec<u8>>,
}

enum ClientState {
    /// Waits for the home's handshake message, to sign the session.
    Handshake {
        handshake: Box<HandshakeState>,
        account_key: Box<ed25519::KeyPair>,
        device_key: Box<ed25519::KeyPair>,
        client: Software,
        abilities: Abilities,
    },
    Open {
        channel: Channel,
        device_pk: ed25519::PublicKey,
        pairing: Option<ClientPairing>,
    },
    Closed,
}

enum ClientPairing {
    /// Waits for the home's reply.
    Started(Box<Spake2<Ed25519Group>>),
    /// Confirmed; waits for the home's verdict.
    Confirmed,
}

/// What a client's session gives its caller.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(clippy::large_enum_variant)] // Few, and short-lived
pub enum ClientEvent {
    /// The handshake is done and auth is sent.
    Open,
    Message(ToClient),
    /// The home wants the device paired: call [`ClientSession::pair`].
    PairRequired,
    Paired,
    /// The code was wrong, or the home refused it.
    PairFailed,
}

/// What a client does that an older one doesn't, as its auth says.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Abilities {
    /// It sends [`ToHome::Seen`].
    pub sends_seen: bool,
    /// It shows a connector's offer.
    pub shows_connectors: bool,
    /// It shows offers to add another account to a connector.
    pub shows_another_connector: bool,
    /// It reads incognito events.
    pub reads_incognito: bool,
}

impl ClientSession {
    /// Starts a session with `home`: queues the first handshake message.
    /// `device_key` is the install's own key pair, `client` what the client
    /// says it is, and `abilities` what its auth says it does.
    pub fn new<R: Crng>(
        rng: &mut R,
        psk: &SessionPsk,
        home: &HomeId,
        account_key: ed25519::KeyPair,
        device_key: ed25519::KeyPair,
        client: Software,
        abilities: Abilities,
    ) -> Self {
        let mut handshake = noise::handshake(rng, psk, home, Role::Client);
        let mut message = vec![0u8; noise::HANDSHAKE_LEN];
        handshake
            .write_message(&[], &mut message)
            .expect("The first handshake message writes");
        let state = ClientState::Handshake {
            handshake: Box::new(handshake),
            account_key: Box::new(account_key),
            device_key: Box::new(device_key),
            client,
            abilities,
        };
        Self {
            home: *home,
            state,
            outgoing: vec![message],
        }
    }

    /// Takes one WebSocket message from the home.
    pub fn recv(
        &mut self,
        message: &[u8],
    ) -> Result<Option<ClientEvent>, SessionError> {
        let state = mem::replace(&mut self.state, ClientState::Closed);
        let (state, event) = Self::step(state, message, &mut self.outgoing)?;
        self.state = state;
        Ok(event)
    }

    /// Queues `message`, of any kind but those the session sends itself.
    pub fn send(&mut self, message: &ToHome) -> Result<(), SessionError> {
        let ClientState::Open { channel, .. } = &mut self.state else {
            return Err(SessionError::Unexpected);
        };
        match message {
            ToHome::Watch { .. }
            | ToHome::Focus { .. }
            | ToHome::Typing { .. }
            | ToHome::Stop { .. }
            | ToHome::Connect { .. }
            | ToHome::ConnectConnector { .. }
            | ToHome::ConnectCancel { .. }
            | ToHome::ListFiles { .. }
            | ToHome::ReadFile { .. }
            | ToHome::ReadFileRange { .. }
            | ToHome::WatchFiles { .. }
            | ToHome::WriteFile { .. }
            | ToHome::WriteCancel { .. }
            | ToHome::MakeFolder { .. }
            | ToHome::RenameFile { .. }
            | ToHome::RemoveFile { .. }
            | ToHome::TrashFile { .. }
            | ToHome::ListTrash { .. }
            | ToHome::RestoreTrash { .. }
            | ToHome::DeleteTrash { .. }
            | ToHome::PutSecret { .. }
            | ToHome::SetSecretUses { .. }
            | ToHome::DeleteSecret { .. }
            | ToHome::StartOver
            | ToHome::Update
            | ToHome::BrowserFrame { .. }
            | ToHome::BrowserControl { .. }
            | ToHome::BrowserInput { .. }
            | ToHome::DesktopControl { .. }
            | ToHome::ShareReceiver
            | ToHome::ShareFile { .. }
            | ToHome::Incognito { .. }
            | ToHome::Relock { .. }
            | ToHome::Seen { .. } => channel.send(message, &mut self.outgoing),
            ToHome::Auth { .. }
            | ToHome::PairStart { .. }
            | ToHome::PairConfirm { .. }
            | ToHome::Unknown => Err(SessionError::Unexpected),
        }
    }

    /// Starts pairing with `code`, the code the home shows, as typed.
    pub fn pair<R: Crng>(
        &mut self,
        rng: &mut R,
        code: &str,
    ) -> Result<(), PairError> {
        let code = PairingCode::parse(code)?;
        let ClientState::Open {
            channel,
            device_pk,
            pairing,
        } = &mut self.state
        else {
            return Err(PairError::NotNow);
        };
        let (spake, msg) = Spake2::<Ed25519Group>::start_a_with_rng(
            &Password::new(code.expose_secret()),
            &Identity::new(device_pk.as_slice()),
            &Identity::new(self.home.as_slice()),
            rng,
        );
        channel.send(&ToHome::PairStart { msg }, &mut self.outgoing)?;
        *pairing = Some(ClientPairing::Started(Box::new(spake)));
        Ok(())
    }

    /// Takes the WebSocket messages to send, in order.
    pub fn outgoing(&mut self) -> Vec<Vec<u8>> {
        mem::take(&mut self.outgoing)
    }

    fn step(
        state: ClientState,
        message: &[u8],
        out: &mut Vec<Vec<u8>>,
    ) -> Result<(ClientState, Option<ClientEvent>), SessionError> {
        match state {
            ClientState::Handshake {
                mut handshake,
                account_key,
                device_key,
                client,
                abilities,
            } => {
                let mut payload = vec![0u8; message.len()];
                handshake
                    .read_message(message, &mut payload)
                    .map_err(|_| SessionError::Handshake)?;
                let mut channel = Channel::new(*handshake)?;
                let signed = channel.auth_message();
                let auth = ToHome::Auth {
                    device_pk: *device_key.public_key(),
                    account_sig: account_key.sign_raw(&signed),
                    device_sig: device_key.sign_raw(&signed),
                    client: Some(client),
                    sends_seen: abilities.sends_seen,
                    shows_connectors: abilities.shows_connectors,
                    shows_another_connector: abilities.shows_another_connector,
                    reads_incognito: abilities.reads_incognito,
                };
                channel.send(&auth, out)?;
                let state = ClientState::Open {
                    channel,
                    device_pk: *device_key.public_key(),
                    pairing: None,
                };
                Ok((state, Some(ClientEvent::Open)))
            }
            ClientState::Open {
                mut channel,
                device_pk,
                pairing,
            } => {
                let Some(message) = channel.recv::<ToClient>(message)? else {
                    let state = ClientState::Open {
                        channel,
                        device_pk,
                        pairing,
                    };
                    return Ok((state, None));
                };
                let (pairing, event) = match (message, pairing) {
                    (
                        ToClient::PairReply { msg, confirm },
                        Some(ClientPairing::Started(spake)),
                    ) => {
                        let confirmed =
                            spake.finish(&msg).ok().and_then(|key| {
                                let key = Secret::new(
                                    <[u8; 32]>::try_from(key).ok()?,
                                );
                                let confirmer = Confirmer::new(
                                    &key,
                                    &device_pk,
                                    &channel.hash,
                                );
                                confirmer
                                    .verify(Role::Home, &confirm)
                                    .then_some(confirmer)
                            });
                        match confirmed {
                            Some(confirmer) => {
                                let confirm = ToHome::PairConfirm {
                                    confirm: confirmer.confirm(Role::Client),
                                };
                                channel.send(&confirm, out)?;
                                (Some(ClientPairing::Confirmed), None)
                            }
                            None => (None, Some(ClientEvent::PairFailed)),
                        }
                    }
                    (ToClient::Paired, Some(ClientPairing::Confirmed)) =>
                        (None, Some(ClientEvent::Paired)),
                    (ToClient::PairFailed, _) =>
                        (None, Some(ClientEvent::PairFailed)),
                    (ToClient::PairRequired, pairing) =>
                        (pairing, Some(ClientEvent::PairRequired)),
                    (ToClient::PairReply { .. } | ToClient::Paired, _) =>
                        return Err(SessionError::Unexpected),
                    (message, pairing) =>
                        (pairing, Some(ClientEvent::Message(message))),
                };
                let state = ClientState::Open {
                    channel,
                    device_pk,
                    pairing,
                };
                Ok((state, event))
            }
            ClientState::Closed => Err(SessionError::Closed),
        }
    }
}

// --- Home --- //

/// What a home knows of its account and devices.
#[derive(Clone, Debug)]
pub struct HomeSessionConfig {
    pub home: HomeId,
    /// The account key's, which signs each session.
    pub account_pk: ed25519::PublicKey,
    /// The devices paired with a machine home; `None` for the cloud home,
    /// which pairs nothing and admits any device the account key signs
    /// for.
    pub paired: Option<Vec<ed25519::PublicKey>>,
}

/// A home's end of a session.
pub struct HomeSession {
    config: HomeSessionConfig,
    state: HomeState,
    outgoing: Vec<Vec<u8>>,
}

enum HomeState {
    Handshake(Box<HandshakeState>),
    /// Waits for the client's auth.
    Auth(Channel),
    /// An unpaired device on a machine home: only pairing.
    Unpaired {
        channel: Channel,
        device_pk: ed25519::PublicKey,
        pairing: HomePairing,
    },
    Admitted {
        channel: Channel,
        device_pk: ed25519::PublicKey,
    },
    Closed,
}

enum HomePairing {
    Idle,
    /// SPAKE2's message A, for [`HomeSession::pair`].
    Requested(Vec<u8>),
    /// Replied; waits for the device's confirmation.
    Replied(Box<Confirmer>),
}

/// What a home's session gives its caller.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HomeEvent {
    /// The account key signed the session. Unless `admitted`, the device
    /// must pair first. An admitted device wants a `status` first.
    Authenticated {
        device_pk: ed25519::PublicKey,
        admitted: bool,
        /// What the client says it is, if it does.
        client: Option<Software>,
        /// What the client's auth says it does.
        abilities: Abilities,
    },
    Message(ToHome),
    /// A private request and its length before JSON decoding.
    Incognito {
        request: IncognitoRequest,
        encoded_len: usize,
    },
    /// The device wants to pair: call [`HomeSession::pair`].
    PairRequested,
    /// The device is paired: keep its key with the home's paired keys, and
    /// retire the code.
    Paired {
        device_pk: ed25519::PublicKey,
    },
    /// The device's confirmation was wrong.
    PairFailed,
}

/// Why an end didn't pair. The session goes on, unless `Session`.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum PairError {
    /// A code as typed that isn't 8 digits.
    #[error("A pairing code is 8 digits")]
    InvalidCode,
    /// A client that isn't open, or a home with no request to answer.
    #[error("Not now")]
    NotNow,
    /// A home with no code, or one that expired or ran out of tries. The
    /// device is told.
    #[error("No pairing code is open")]
    NoCode,
    #[error(transparent)]
    Session(#[from] SessionError),
}

impl HomeSession {
    pub fn new<R: Crng>(
        rng: &mut R,
        psk: &SessionPsk,
        config: HomeSessionConfig,
    ) -> Self {
        let handshake = noise::handshake(rng, psk, &config.home, Role::Home);
        Self {
            config,
            state: HomeState::Handshake(Box::new(handshake)),
            outgoing: Vec::new(),
        }
    }

    /// Takes one WebSocket message from the client.
    pub fn recv(
        &mut self,
        message: &[u8],
    ) -> Result<Option<HomeEvent>, SessionError> {
        let state = mem::replace(&mut self.state, HomeState::Closed);
        let (state, event) =
            Self::step(&self.config, state, message, &mut self.outgoing)?;
        self.state = state;
        Ok(event)
    }

    /// Queues `message` for an admitted device. The session sends the
    /// pairing messages itself.
    pub fn send(&mut self, message: &ToClient) -> Result<(), SessionError> {
        let HomeState::Admitted { channel, .. } = &mut self.state else {
            return Err(SessionError::Unexpected);
        };
        match message {
            ToClient::PairRequired
            | ToClient::PairReply { .. }
            | ToClient::Paired
            | ToClient::PairFailed
            | ToClient::Unknown => Err(SessionError::Unexpected),
            _ => channel.send(message, &mut self.outgoing),
        }
    }

    /// Answers the device's pairing request with `code`, the one the home
    /// shows, if it is open at `now`, in unix seconds. Each answer takes one
    /// of its tries. Without an open code, the device is told it failed.
    pub fn pair<R: Crng>(
        &mut self,
        rng: &mut R,
        code: Option<&mut PairingCode>,
        now: u64,
    ) -> Result<(), PairError> {
        let HomeState::Unpaired {
            channel,
            device_pk,
            pairing,
        } = &mut self.state
        else {
            return Err(PairError::NotNow);
        };
        let HomePairing::Requested(msg) = pairing else {
            return Err(PairError::NotNow);
        };
        let msg = mem::take(msg);
        *pairing = HomePairing::Idle;
        let Some(code) = code.and_then(|code| code.take_try(now)) else {
            channel.send(&ToClient::PairFailed, &mut self.outgoing)?;
            return Err(PairError::NoCode);
        };

        let (spake, reply) = Spake2::<Ed25519Group>::start_b_with_rng(
            &Password::new(code.expose_secret()),
            &Identity::new(device_pk.as_slice()),
            &Identity::new(self.config.home.as_slice()),
            rng,
        );
        let confirmer = spake.finish(&msg).ok().and_then(|key| {
            let key = Secret::new(<[u8; 32]>::try_from(key).ok()?);
            Some(Confirmer::new(&key, device_pk, &channel.hash))
        });
        // A message A that isn't one fails as a wrong code would.
        let Some(confirmer) = confirmer else {
            channel.send(&ToClient::PairFailed, &mut self.outgoing)?;
            return Ok(());
        };
        let reply = ToClient::PairReply {
            msg: reply,
            confirm: confirmer.confirm(Role::Home),
        };
        channel.send(&reply, &mut self.outgoing)?;
        *pairing = HomePairing::Replied(Box::new(confirmer));
        Ok(())
    }

    /// The device's key, once its auth passed.
    pub fn device_pk(&self) -> Option<&ed25519::PublicKey> {
        match &self.state {
            HomeState::Unpaired { device_pk, .. }
            | HomeState::Admitted { device_pk, .. } => Some(device_pk),
            HomeState::Handshake(_)
            | HomeState::Auth(_)
            | HomeState::Closed => None,
        }
    }

    /// Takes the WebSocket messages to send, in order.
    pub fn outgoing(&mut self) -> Vec<Vec<u8>> {
        mem::take(&mut self.outgoing)
    }

    fn step(
        config: &HomeSessionConfig,
        state: HomeState,
        message: &[u8],
        out: &mut Vec<Vec<u8>>,
    ) -> Result<(HomeState, Option<HomeEvent>), SessionError> {
        match state {
            HomeState::Handshake(mut handshake) => {
                let mut payload = vec![0u8; message.len()];
                handshake
                    .read_message(message, &mut payload)
                    .map_err(|_| SessionError::Handshake)?;
                let mut reply = vec![0u8; noise::HANDSHAKE_LEN];
                handshake
                    .write_message(&[], &mut reply)
                    .map_err(|_| SessionError::Handshake)?;
                out.push(reply);
                Ok((HomeState::Auth(Channel::new(*handshake)?), None))
            }
            HomeState::Auth(mut channel) => {
                let Some(message) = channel.recv::<ToHome>(message)? else {
                    return Ok((HomeState::Auth(channel), None));
                };
                let ToHome::Auth {
                    device_pk,
                    account_sig,
                    device_sig,
                    client,
                    sends_seen,
                    shows_connectors,
                    shows_another_connector,
                    reads_incognito,
                } = message
                else {
                    return Err(SessionError::NotAuthenticated);
                };
                let signed = channel.auth_message();
                ed25519::verify::signed_bytes_by_signer(
                    &config.account_pk,
                    &signed,
                    &account_sig,
                )
                .map_err(|_| SessionError::BadAccountSig)?;
                ed25519::verify::signed_bytes_by_signer(
                    &device_pk,
                    &signed,
                    &device_sig,
                )
                .map_err(|_| SessionError::BadDeviceSig)?;

                let admitted = config
                    .paired
                    .as_ref()
                    .is_none_or(|paired| paired.contains(&device_pk));
                let event = HomeEvent::Authenticated {
                    device_pk,
                    admitted,
                    client,
                    abilities: Abilities {
                        sends_seen,
                        shows_connectors,
                        shows_another_connector,
                        reads_incognito,
                    },
                };
                if admitted {
                    let state = HomeState::Admitted { channel, device_pk };
                    return Ok((state, Some(event)));
                }
                channel.send(&ToClient::PairRequired, out)?;
                let state = HomeState::Unpaired {
                    channel,
                    device_pk,
                    pairing: HomePairing::Idle,
                };
                Ok((state, Some(event)))
            }
            HomeState::Unpaired {
                mut channel,
                device_pk,
                pairing,
            } => {
                let Some(message) = channel.recv::<ToHome>(message)? else {
                    let state = HomeState::Unpaired {
                        channel,
                        device_pk,
                        pairing,
                    };
                    return Ok((state, None));
                };
                let (pairing, event) = match (message, pairing) {
                    (ToHome::PairStart { msg }, _) =>
                        (HomePairing::Requested(msg), HomeEvent::PairRequested),
                    (
                        ToHome::PairConfirm { confirm },
                        HomePairing::Replied(confirmer),
                    ) => {
                        if confirmer.verify(Role::Client, &confirm) {
                            channel.send(&ToClient::Paired, out)?;
                            let state =
                                HomeState::Admitted { channel, device_pk };
                            return Ok((
                                state,
                                Some(HomeEvent::Paired { device_pk }),
                            ));
                        }
                        channel.send(&ToClient::PairFailed, out)?;
                        (HomePairing::Idle, HomeEvent::PairFailed)
                    }
                    (ToHome::PairConfirm { .. }, _) =>
                        return Err(SessionError::Unexpected),
                    _ => return Err(SessionError::NotPaired),
                };
                let state = HomeState::Unpaired {
                    channel,
                    device_pk,
                    pairing,
                };
                Ok((state, Some(event)))
            }
            HomeState::Admitted {
                mut channel,
                device_pk,
            } => {
                let message = channel.recv_counted::<ToHome>(message)?;
                let event = match message {
                    None => None,
                    Some((
                        ToHome::Auth { .. }
                        | ToHome::PairStart { .. }
                        | ToHome::PairConfirm { .. },
                        _,
                    )) => return Err(SessionError::Unexpected),
                    Some((ToHome::Incognito { request }, encoded_len)) =>
                        Some(HomeEvent::Incognito {
                            request,
                            encoded_len,
                        }),
                    Some((message, _)) => Some(HomeEvent::Message(message)),
                };
                Ok((HomeState::Admitted { channel, device_pk }, event))
            }
            HomeState::Closed => Err(SessionError::Closed),
        }
    }
}

// --- Connect link --- //

impl ConnectUrl {
    pub fn new(url: String) -> Self {
        Self(url)
    }

    /// The link to open in the device's browser.
    pub fn display(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ConnectUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConnectUrl(..)")
    }
}

impl SecretValue {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    /// The value, for the vault and for the tools that put it where it is
    /// used.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretValue(..)")
    }
}

// --- Disk --- //

impl DiskUse {
    /// The share used, in percent, from which a disk is almost full.
    const FULL_PERCENT: u128 = 90;
    /// The bytes free under which a disk is almost full, however large.
    const FULL_FREE_BYTES: u64 = 1 << 30;

    /// Whether it is almost full: 90 % used, or under 1 GiB free.
    pub fn almost_full(&self) -> bool {
        let free = self.total_bytes.saturating_sub(self.used_bytes);
        let used = u128::from(self.used_bytes) * 100;
        let full = u128::from(self.total_bytes) * Self::FULL_PERCENT;
        free < Self::FULL_FREE_BYTES || used >= full
    }
}

// --- Pairing code --- //

/// The code a machine home shows to pair a device: 8 random digits, shown
/// as `1234 5678`, good for [`Self::LIFETIME_SECS`] and [`Self::TRIES`]
/// tries.
pub struct PairingCode {
    digits: Secret<String>,
    /// Unix seconds.
    expires_at: u64,
    tries_left: u8,
}

impl PairingCode {
    pub const LIFETIME_SECS: u64 = 5 * 60;
    pub const TRIES: u8 = 3;

    /// A fresh code, from `now` (unix seconds).
    pub fn from_rng<R: Crng>(rng: &mut R, now: u64) -> Self {
        let number = rng.gen_range_u32(0..100_000_000);
        Self {
            digits: Secret::new(format!("{number:08}")),
            expires_at: now + Self::LIFETIME_SECS,
            tries_left: Self::TRIES,
        }
    }

    /// The code to show the user.
    pub fn display(&self) -> String {
        let digits = self.digits.expose_secret();
        format!("{} {}", &digits[..4], &digits[4..])
    }

    /// The digits of a code as typed: 8 digits, spaces ignored.
    fn parse(code: &str) -> Result<Secret<String>, PairError> {
        let digits = code.chars().filter(|c| *c != ' ').collect::<String>();
        let valid =
            digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit());
        valid
            .then(|| Secret::new(digits))
            .ok_or(PairError::InvalidCode)
    }

    /// The digits, if the code is open at `now`, taking one of its tries.
    fn take_try(&mut self, now: u64) -> Option<&Secret<String>> {
        if now >= self.expires_at || self.tries_left == 0 {
            return None;
        }
        self.tries_left -= 1;
        Some(&self.digits)
    }
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingCode")
            .field("expires_at", &self.expires_at)
            .field("tries_left", &self.tries_left)
            .finish_non_exhaustive()
    }
}

// --- Shared --- //

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Role {
    Home = 0,
    Client = 1,
}

/// The transport after the handshake: seals and opens session messages in
/// pieces.
struct Channel {
    transport: Box<TransportState>,
    /// The handshake hash, which both ends' signatures and confirmations
    /// bind.
    hash: [u8; 32],
    /// The pieces of a message so far.
    partial: Vec<u8>,
}

impl Channel {
    const AUTH_DOMAIN: &[u8] = b"lexe.bot/session-auth/v1";

    fn new(handshake: HandshakeState) -> Result<Self, SessionError> {
        let hash = <[u8; 32]>::try_from(handshake.get_handshake_hash())
            .map_err(|_| SessionError::Handshake)?;
        let transport = handshake
            .into_transport_mode()
            .map_err(|_| SessionError::Handshake)?;
        Ok(Self {
            transport: Box::new(transport),
            hash,
            partial: Vec::new(),
        })
    }

    /// Seals `message` as JSON, in pieces, onto `out`.
    fn send(
        &mut self,
        message: &impl Serialize,
        out: &mut Vec<Vec<u8>>,
    ) -> Result<(), SessionError> {
        let json = serde_json::to_vec(message).expect("Messages serialize");
        if json.len() > MAX_MESSAGE_LEN {
            return Err(SessionError::TooLong);
        }
        let pieces = json.chunks(PIECE_LEN);
        let last = pieces.len() - 1;
        for (i, piece) in pieces.enumerate() {
            let plaintext = [&[u8::from(i == last)][..], piece].concat();
            let mut sealed = vec![0u8; plaintext.len() + noise::TAG_LEN];
            self.transport
                .write_message(&plaintext, &mut sealed)
                .map_err(|_| SessionError::Closed)?;
            out.push(sealed);
        }
        Ok(())
    }

    /// Opens one piece: the whole message once its last piece is in, unless
    /// it is of a kind this version doesn't know, which it skips.
    fn recv<T: Message>(
        &mut self,
        sealed: &[u8],
    ) -> Result<Option<T>, SessionError> {
        Ok(self.recv_counted(sealed)?.map(|(message, _)| message))
    }

    fn recv_counted<T: Message>(
        &mut self,
        sealed: &[u8],
    ) -> Result<Option<(T, usize)>, SessionError> {
        if sealed.len() > noise::MAX_LEN {
            return Err(SessionError::Malformed);
        }
        let mut plaintext = vec![0u8; sealed.len()];
        let len = self
            .transport
            .read_message(sealed, &mut plaintext)
            .map_err(|_| SessionError::Decrypt)?;
        let (flag, piece) = plaintext[..len]
            .split_first()
            .ok_or(SessionError::Malformed)?;
        if piece.len() > PIECE_LEN {
            return Err(SessionError::Malformed);
        }
        if self.partial.len() + piece.len() > MAX_MESSAGE_LEN {
            return Err(SessionError::TooLong);
        }
        self.partial.extend_from_slice(piece);
        match flag {
            0 => Ok(None),
            1 => {
                let json = mem::take(&mut self.partial);
                let message = serde_json::from_slice::<T>(&json)
                    .map_err(|_| SessionError::Malformed)?;
                Ok((!message.is_unknown()).then_some((message, json.len())))
            }
            _ => Err(SessionError::Malformed),
        }
    }

    /// What both keys sign in `auth`: the domain, then the handshake hash.
    fn auth_message(&self) -> Vec<u8> {
        [Self::AUTH_DOMAIN, &self.hash].concat()
    }
}

/// A session message, of either direction.
trait Message: DeserializeOwned {
    /// Whether it is of a kind this version doesn't know.
    fn is_unknown(&self) -> bool;
}

impl Message for ToHome {
    fn is_unknown(&self) -> bool {
        matches!(
            self,
            Self::Unknown
                | Self::Incognito {
                    request: IncognitoRequest::Unknown
                }
        )
    }
}

impl Message for ToClient {
    fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown)
    }
}

/// A pairing's confirmations: HMAC-SHA256 under SPAKE2's shared key, over
/// a role byte (0 home, 1 client), the device's key and the handshake hash.
struct Confirmer {
    key: hmac::Key,
    device_pk: ed25519::PublicKey,
    hash: [u8; 32],
}

impl Confirmer {
    const DOMAIN: [u8; 32] = array::pad(*b"lexe.bot/pair-confirm/v1");

    fn new(
        key: &Secret<[u8; 32]>,
        device_pk: &ed25519::PublicKey,
        hash: &[u8; 32],
    ) -> Self {
        Self {
            key: hmac::Key::from_seed(key.expose_secret()),
            device_pk: *device_pk,
            hash: *hash,
        }
    }

    fn confirm(&self, role: Role) -> [u8; 32] {
        let tag = self.key.sign_and_append(
            &Self::DOMAIN,
            &self.aad(role),
            Some(0),
            &|_| (),
        );
        <[u8; 32]>::try_from(tag).expect("An HMAC-SHA256 tag")
    }

    /// Whether `confirm` is `role`'s confirmation. Constant-time.
    fn verify(&self, role: Role, confirm: &[u8; 32]) -> bool {
        self.key
            .verify(&Self::DOMAIN, &self.aad(role), confirm)
            .is_ok()
    }

    fn aad(&self, role: Role) -> [&[u8]; 3] {
        let role: &[u8] = match role {
            Role::Home => &[0],
            Role::Client => &[1],
        };
        [role, self.device_pk.as_slice(), &self.hash]
    }
}

/// The Noise handshake, with snow, which [`attach`](crate::attach) runs too.
pub(crate) mod noise {
    use super::*;

    const PARAMS: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
    const PROLOGUE: &[u8] = b"lexe.bot/session/v1";
    /// Noise's limit on a message, and the length of its AEAD tag.
    pub(crate) const MAX_LEN: usize = 65_535;
    pub(crate) const TAG_LEN: usize = 16;
    /// Each handshake message: an ephemeral key, and an empty payload's tag.
    pub(super) const HANDSHAKE_LEN: usize = 32 + TAG_LEN;

    /// A handshake with `home`, as `role`, the client initiating.
    pub(super) fn handshake<R: Crng>(
        rng: &mut R,
        psk: &SessionPsk,
        home: &HomeId,
        role: Role,
    ) -> HandshakeState {
        let prologue = [PROLOGUE, home.as_slice()].concat();
        let initiator = role == Role::Client;
        with_psk(rng, psk.expose_secret(), &prologue, initiator)
    }

    /// An `NNpsk0` handshake under `psk` and `prologue`, as its initiator or
    /// its responder.
    pub(crate) fn with_psk<R: Crng>(
        rng: &mut R,
        psk: &[u8; 32],
        prologue: &[u8],
        initiator: bool,
    ) -> HandshakeState {
        let params = PARAMS.parse::<NoiseParams>().expect("Valid params");
        let seed = Secret::new(rng.gen_bytes());
        let resolver = SeededResolver(Cell::new(Some(seed)));
        let builder = snow::Builder::with_resolver(params, Box::new(resolver))
            .prologue(prologue)
            .expect("Set once")
            .psk(0, psk)
            .expect("Set once");
        match initiator {
            true => builder.build_initiator(),
            false => builder.build_responder(),
        }
        .expect("The builder has what NNpsk0 needs")
    }

    /// snow's own primitives, with randomness from the caller's [`Crng`]:
    /// the 32 bytes of one ephemeral key, which snow may draw once.
    struct SeededResolver(Cell<Option<Secret<[u8; 32]>>>);

    /// The seed of one ephemeral key.
    struct Seed(Option<Secret<[u8; 32]>>);

    impl CryptoResolver for SeededResolver {
        fn resolve_rng(&self) -> Option<Box<dyn types::Random>> {
            Some(Box::new(Seed(self.0.take())))
        }

        fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn types::Dh>> {
            DefaultResolver.resolve_dh(choice)
        }

        fn resolve_hash(
            &self,
            choice: &HashChoice,
        ) -> Option<Box<dyn types::Hash>> {
            DefaultResolver.resolve_hash(choice)
        }

        fn resolve_cipher(
            &self,
            choice: &CipherChoice,
        ) -> Option<Box<dyn types::Cipher>> {
            DefaultResolver.resolve_cipher(choice)
        }
    }

    impl types::Random for Seed {
        fn try_fill_bytes(
            &mut self,
            dest: &mut [u8],
        ) -> Result<(), snow::Error> {
            match self.0.take() {
                Some(seed) if dest.len() == 32 => {
                    dest.copy_from_slice(seed.expose_secret());
                    Ok(())
                }
                _ => Err(snow::Error::Rng),
            }
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_crypto::rng::{FastRng, FixedRng};
    use lexe_hex::hex;
    use serde_json::json;

    use super::*;
    use crate::{
        enclave::EnclaveCheck,
        ids::WriterId,
        keys::{AgentSecret, BotSeed},
        log::{Body, Privacy, PrivacyChange, Record},
        release::Commit,
        secret::SecretField,
    };

    const NOW: u64 = 1_700_000_000;

    fn home_id() -> HomeId {
        HomeId::from_array([1; 16])
    }

    fn psk(agent_secret: u8, home: &HomeId) -> SessionPsk {
        AgentSecret::new(Secret::new([agent_secret; 32]))
            .derive_session_psk(home)
    }

    fn account_key(seed: u8) -> ed25519::KeyPair {
        BotSeed::new(Secret::new([seed; 32])).derive_account_key_pair()
    }

    fn device_key(seed: u8) -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[seed; 32])
    }

    /// A machine home with `paired` devices, or the cloud home for `None`.
    fn new_home(rng: &mut FastRng, paired: Option<Vec<u8>>) -> HomeSession {
        let config = HomeSessionConfig {
            home: home_id(),
            account_pk: *account_key(0).public_key(),
            paired: paired.map(|devices| {
                devices
                    .into_iter()
                    .map(|seed| *device_key(seed).public_key())
                    .collect()
            }),
        };
        HomeSession::new(rng, &psk(0, &home_id()), config)
    }

    fn new_client(rng: &mut FastRng, device: u8) -> ClientSession {
        ClientSession::new(
            rng,
            &psk(0, &home_id()),
            &home_id(),
            account_key(0),
            device_key(device),
            app(),
            Abilities::default(),
        )
    }

    /// A client that says how far it has read the log.
    fn seeing_client(rng: &mut FastRng, device: u8) -> ClientSession {
        ClientSession::new(
            rng,
            &psk(0, &home_id()),
            &home_id(),
            account_key(0),
            device_key(device),
            app(),
            Abilities {
                sends_seen: true,
                ..Abilities::default()
            },
        )
    }

    fn seen_mark() -> SeenMark {
        SeenMark {
            epoch: 1,
            seq: 200,
            hash: [4; 32],
        }
    }

    /// Delivers what each end queued to the other until neither has more.
    fn pump(
        client: &mut ClientSession,
        home: &mut HomeSession,
    ) -> Result<(Vec<ClientEvent>, Vec<HomeEvent>), SessionError> {
        let (mut client_events, mut home_events) = (Vec::new(), Vec::new());
        loop {
            let to_home = client.outgoing();
            let to_client = home.outgoing();
            if to_home.is_empty() && to_client.is_empty() {
                return Ok((client_events, home_events));
            }
            for message in to_home {
                home_events.extend(home.recv(&message)?);
            }
            for message in to_client {
                client_events.extend(client.recv(&message)?);
            }
        }
    }

    /// A client and a home that have opened a session.
    fn open(
        rng: &mut FastRng,
        paired: Option<Vec<u8>>,
        device: u8,
    ) -> (ClientSession, HomeSession) {
        let (mut client, mut home) =
            (new_client(rng, device), new_home(rng, paired));
        pump(&mut client, &mut home).unwrap();
        (client, home)
    }

    /// A client end that sends whatever a test likes: a handshake, then
    /// raw messages.
    struct RawClient {
        channel: Channel,
    }

    impl RawClient {
        fn connect(
            rng: &mut FastRng,
            psk: &SessionPsk,
            home: &mut HomeSession,
        ) -> Result<Self, SessionError> {
            let mut handshake =
                noise::handshake(rng, psk, &home_id(), Role::Client);
            let mut message = vec![0u8; noise::HANDSHAKE_LEN];
            handshake.write_message(&[], &mut message).unwrap();
            home.recv(&message)?;
            let reply = home.outgoing().pop().unwrap();
            handshake.read_message(&reply, &mut [0u8; 64]).unwrap();
            Ok(Self {
                channel: Channel::new(handshake)?,
            })
        }

        /// Sends `message`, returning the home's answer to its last piece.
        fn send(
            &mut self,
            message: &ToHome,
            home: &mut HomeSession,
        ) -> Result<Option<HomeEvent>, SessionError> {
            let mut out = Vec::new();
            self.channel.send(message, &mut out).unwrap();
            let mut event = None;
            for piece in out {
                event = home.recv(&piece)?;
            }
            Ok(event)
        }

        /// The messages the home queued.
        fn recv(&mut self, home: &mut HomeSession) -> Vec<ToClient> {
            home.outgoing()
                .iter()
                .filter_map(|piece| self.channel.recv(piece).unwrap())
                .collect()
        }

        fn auth(
            &mut self,
            account: &ed25519::KeyPair,
            device: &ed25519::KeyPair,
            home: &mut HomeSession,
        ) -> Result<Option<HomeEvent>, SessionError> {
            let signed = self.channel.auth_message();
            let auth = ToHome::Auth {
                device_pk: *device.public_key(),
                account_sig: account.sign_raw(&signed),
                device_sig: device.sign_raw(&signed),
                client: None,
                sends_seen: false,
                shows_connectors: false,
                shows_another_connector: false,
                reads_incognito: false,
            };
            self.send(&auth, home)
        }
    }

    fn status() -> ToClient {
        ToClient::Status {
            computer: ComputerState::Ready,
            runs: vec![Run {
                chat: ChatId::from_array([2; 16]),
                state: RunState::Thinking,
                error: None,
            }],
            sandbox: Some(SandboxState::Off {
                why: "bwrap can't run".to_owned(),
            }),
            lexebot: Some(lexebot()),
            update: None,
            halted: Some("The server's log differs".to_owned()),
            disk: Some(DiskUse {
                total_bytes: 40 << 30,
                used_bytes: 12 << 30,
            }),
            changes_files: true,
            checks_writes: true,
            watches_files: true,
            has_trash: true,
            sets_secret_uses: true,
            stops_through: true,
            sets_effort: true,
            selects_model: true,
            shares_files: true,
            no_computer: false,
            privacy_edit: None,
            reaches_outside_tee: false,
            enclaves: Some(Enclaves {
                models: EnclaveCheck::Checking,
                search: Some(EnclaveCheck::Failed),
            }),
            enforces_tee_only: true,
            incognito: false,
        }
    }

    /// A file in the Trash, which another of its name was in first.
    fn trash_entry() -> TrashEntry {
        TrashEntry {
            id: "old plan.2.md".to_owned(),
            name: "old plan.md".to_owned(),
            from: "notes".to_owned(),
            deleted: 1_795_000_000,
            folder: false,
        }
    }

    fn trash_entry_json() -> serde_json::Value {
        json!({
            "id": "old plan.2.md",
            "name": "old plan.md",
            "from": "notes",
            "deleted": 1_795_000_000,
            "folder": false,
        })
    }

    /// A person's input of each kind, as the JSON snapshot pins it.
    fn browser_inputs() -> Vec<BrowserInput> {
        vec![
            BrowserInput::Pointer {
                act: PointerAct::Down,
                x: 10,
                y: 20,
                button: PointerButton::Left,
                clicks: 1,
            },
            BrowserInput::Pointer {
                act: PointerAct::Move,
                x: -1,
                y: 5000,
                button: PointerButton::Right,
                clicks: 0,
            },
            BrowserInput::Wheel {
                x: 1,
                y: 2,
                dx: 0,
                dy: -120,
            },
            BrowserInput::Key {
                act: KeyAct::Down,
                key: "a".to_owned(),
                code: "KeyA".to_owned(),
                ctrl: true,
                shift: false,
                alt: false,
                meta: false,
            },
            BrowserInput::Key {
                act: KeyAct::Up,
                key: "Enter".to_owned(),
                code: "Enter".to_owned(),
                ctrl: false,
                shift: true,
                alt: true,
                meta: true,
            },
            BrowserInput::Text {
                text: "héllo".to_owned(),
            },
        ]
    }

    fn lexebot() -> Software {
        "lexebot/0.1.0 (linux)".parse().unwrap()
    }

    fn app() -> Software {
        Software::this_build(Software::APP, "ios")
    }

    #[test]
    fn a_session_opens_and_carries_messages() {
        let mut rng = FastRng::from_u64(1);
        let (mut client, mut home) =
            (new_client(&mut rng, 1), new_home(&mut rng, None));
        let (client_events, home_events) =
            pump(&mut client, &mut home).unwrap();
        assert_eq!(client_events, [ClientEvent::Open]);
        assert_eq!(
            home_events,
            [HomeEvent::Authenticated {
                device_pk: *device_key(1).public_key(),
                admitted: true,
                client: Some(app()),
                abilities: Abilities::default(),
            }]
        );
        assert_eq!(home.device_pk(), Some(device_key(1).public_key()));

        home.send(&status()).unwrap();
        let watch = ToHome::Watch {
            chat: Some(ChatId::from_array([2; 16])),
        };
        client.send(&watch).unwrap();
        let connect = ToHome::Connect {
            flow: ConnectFlowId::from_array([7; 16]),
            provider: ConnectionProvider::Google,
            grants: vec![Grant::Calendar],
        };
        client.send(&connect).unwrap();
        let (client_events, home_events) =
            pump(&mut client, &mut home).unwrap();
        assert_eq!(client_events, [ClientEvent::Message(status())]);
        assert_eq!(
            home_events,
            [HomeEvent::Message(watch), HomeEvent::Message(connect)],
        );

        // Each end sends its own auth and pairing messages, and nobody
        // else's.
        assert_eq!(
            client.send(&ToHome::PairStart { msg: vec![] }),
            Err(SessionError::Unexpected),
        );
        assert_eq!(home.send(&ToClient::Paired), Err(SessionError::Unexpected));
    }

    /// A message longer than a piece arrives in pieces, whole only at the
    /// last.
    #[test]
    fn a_message_splits_across_pieces() {
        let mut rng = FastRng::from_u64(1);
        let (mut client, mut home) = open(&mut rng, None, 1);
        let delta = ToClient::Delta {
            chat: ChatId::from_array([2; 16]),
            item: NodeId::from_array([3; 16]),
            field: DeltaField::ToolOutput,
            text: "x".repeat(2 * PIECE_LEN + 10),
        };
        home.send(&delta).unwrap();
        let pieces = home.outgoing();
        assert_eq!(pieces.len(), 3);
        assert!(
            pieces
                .iter()
                .all(|p| p.len() <= 1 + PIECE_LEN + noise::TAG_LEN)
        );
        assert_eq!(client.recv(&pieces[0]), Ok(None));
        assert_eq!(client.recv(&pieces[1]), Ok(None));
        assert_eq!(
            client.recv(&pieces[2]),
            Ok(Some(ClientEvent::Message(delta)))
        );

        let too_long = ToClient::Delta {
            chat: ChatId::from_array([2; 16]),
            item: NodeId::from_array([3; 16]),
            field: DeltaField::Text,
            text: "x".repeat(MAX_MESSAGE_LEN),
        };
        assert_eq!(home.send(&too_long), Err(SessionError::TooLong));
    }

    #[test]
    fn the_handshake_needs_the_homes_psk() {
        let mut rng = FastRng::from_u64(1);
        let other_home = HomeId::from_array([9; 16]);
        let wrong = [
            // Another account's agent secret.
            (psk(1, &home_id()), home_id()),
            // Another home's psk, or this home's psk with another's id in
            // the prologue.
            (psk(0, &other_home), home_id()),
            (psk(0, &home_id()), other_home),
        ];
        for (psk, home_in_prologue) in wrong {
            let mut client = ClientSession::new(
                &mut rng,
                &psk,
                &home_in_prologue,
                account_key(0),
                device_key(1),
                app(),
                Abilities::default(),
            );
            let mut home = new_home(&mut rng, None);
            let first = client.outgoing().pop().unwrap();
            assert_eq!(home.recv(&first), Err(SessionError::Handshake));
            assert_eq!(home.recv(&first), Err(SessionError::Closed));
        }
    }

    #[test]
    fn the_home_checks_auth() {
        let mut rng = FastRng::from_u64(1);

        // Another account's key.
        let mut client = ClientSession::new(
            &mut rng,
            &psk(0, &home_id()),
            &home_id(),
            account_key(1),
            device_key(1),
            app(),
            Abilities::default(),
        );
        let mut home = new_home(&mut rng, None);
        assert_eq!(
            pump(&mut client, &mut home),
            Err(SessionError::BadAccountSig),
        );

        // A device key that didn't sign.
        let mut home = new_home(&mut rng, None);
        let mut raw =
            RawClient::connect(&mut rng, &psk(0, &home_id()), &mut home)
                .unwrap();
        let signed = raw.channel.auth_message();
        let auth = ToHome::Auth {
            device_pk: *device_key(1).public_key(),
            account_sig: account_key(0).sign_raw(&signed),
            device_sig: device_key(2).sign_raw(&signed),
            client: None,
            sends_seen: false,
            shows_connectors: false,
            shows_another_connector: false,
            reads_incognito: false,
        };
        assert_eq!(raw.send(&auth, &mut home), Err(SessionError::BadDeviceSig));

        // Signatures from another session.
        let mut home = new_home(&mut rng, None);
        let mut raw =
            RawClient::connect(&mut rng, &psk(0, &home_id()), &mut home)
                .unwrap();
        let other_hash = [&[0u8][..], &raw.channel.hash[1..]].concat();
        let signed =
            [b"lexe.bot/session-auth/v1".as_slice(), &other_hash].concat();
        let auth = ToHome::Auth {
            device_pk: *device_key(1).public_key(),
            account_sig: account_key(0).sign_raw(&signed),
            device_sig: device_key(1).sign_raw(&signed),
            client: None,
            sends_seen: false,
            shows_connectors: false,
            shows_another_connector: false,
            reads_incognito: false,
        };
        assert_eq!(
            raw.send(&auth, &mut home),
            Err(SessionError::BadAccountSig)
        );

        // Anything before auth, and auth again after it.
        let mut home = new_home(&mut rng, None);
        let mut raw =
            RawClient::connect(&mut rng, &psk(0, &home_id()), &mut home)
                .unwrap();
        let stop = ToHome::Stop {
            chat: ChatId::from_array([2; 16]),
            turn: None,
        };
        assert_eq!(
            raw.send(&stop, &mut home),
            Err(SessionError::NotAuthenticated),
        );
        let mut home = new_home(&mut rng, None);
        let mut raw =
            RawClient::connect(&mut rng, &psk(0, &home_id()), &mut home)
                .unwrap();
        raw.auth(&account_key(0), &device_key(1), &mut home)
            .unwrap();
        assert_eq!(
            raw.auth(&account_key(0), &device_key(1), &mut home),
            Err(SessionError::Unexpected),
        );
    }

    #[test]
    fn a_tampered_frame_ends_the_session() {
        let mut rng = FastRng::from_u64(1);
        let (mut client, mut home) = open(&mut rng, None, 1);
        home.send(&status()).unwrap();
        home.send(&status()).unwrap();
        let mut pieces = home.outgoing();

        let mut tampered = pieces[0].clone();
        tampered[3] ^= 1;
        assert_eq!(client.recv(&tampered), Err(SessionError::Decrypt));
        assert_eq!(client.recv(&pieces[0]), Err(SessionError::Closed));

        // Out of order, or replayed.
        let (mut client, mut home) = open(&mut rng, None, 1);
        home.send(&status()).unwrap();
        home.send(&status()).unwrap();
        pieces = home.outgoing();
        assert_eq!(client.recv(&pieces[1]), Err(SessionError::Decrypt));
        let (mut client, mut home) = open(&mut rng, None, 1);
        home.send(&status()).unwrap();
        pieces = home.outgoing();
        client.recv(&pieces[0]).unwrap();
        assert_eq!(client.recv(&pieces[0]), Err(SessionError::Decrypt));
    }

    /// A `seen` sealed in one session doesn't open in another of the same
    /// home and device, which it ends: whoever relays a session can't carry
    /// a device's mark into a later one.
    #[test]
    fn a_seen_from_another_session_ends_the_session() {
        let mut rng = FastRng::from_u64(1);
        let (mut older, mut home) =
            (seeing_client(&mut rng, 1), new_home(&mut rng, None));
        pump(&mut older, &mut home).unwrap();
        older
            .send(&ToHome::Seen {
                read: Some(seen_mark()),
            })
            .unwrap();
        let seen = older.outgoing();

        let (mut client, mut home) =
            (seeing_client(&mut rng, 1), new_home(&mut rng, None));
        pump(&mut client, &mut home).unwrap();
        assert_eq!(home.recv(&seen[0]), Err(SessionError::Decrypt));
        assert_eq!(home.recv(&seen[0]), Err(SessionError::Closed));
    }

    /// A session recorded whole, the client's handshake, its auth and a
    /// `seen`, and played again to the home, doesn't authenticate: the
    /// home's half of the handshake draws a new key, so the recorded auth
    /// doesn't open.
    #[test]
    fn a_replayed_session_doesnt_authenticate() {
        let mut rng = FastRng::from_u64(1);
        let (mut client, mut home) =
            (seeing_client(&mut rng, 1), new_home(&mut rng, None));
        let mut recorded = Vec::new();
        loop {
            let to_home = client.outgoing();
            let to_client = home.outgoing();
            if to_home.is_empty() && to_client.is_empty() {
                break;
            }
            for message in to_home {
                home.recv(&message).unwrap();
                recorded.push(message);
            }
            for message in to_client {
                client.recv(&message).unwrap();
            }
        }
        client
            .send(&ToHome::Seen {
                read: Some(seen_mark()),
            })
            .unwrap();
        recorded.extend(client.outgoing());
        assert_eq!(recorded.len(), 3);

        let mut home = new_home(&mut rng, None);
        assert_eq!(home.recv(&recorded[0]), Ok(None));
        assert_eq!(home.recv(&recorded[1]), Err(SessionError::Decrypt));
    }

    /// A machine home admits its paired devices, and lets any other device
    /// signed for only pair.
    #[test]
    fn a_machine_home_admits_paired_devices() {
        let mut rng = FastRng::from_u64(1);
        let (mut client, mut home) =
            (new_client(&mut rng, 1), new_home(&mut rng, Some(vec![1])));
        let (_, home_events) = pump(&mut client, &mut home).unwrap();
        assert_eq!(
            home_events,
            [HomeEvent::Authenticated {
                device_pk: *device_key(1).public_key(),
                admitted: true,
                client: Some(app()),
                abilities: Abilities::default(),
            }]
        );

        let (mut client, mut home) =
            (new_client(&mut rng, 2), new_home(&mut rng, Some(vec![1])));
        let (client_events, home_events) =
            pump(&mut client, &mut home).unwrap();
        assert_eq!(
            client_events,
            [ClientEvent::Open, ClientEvent::PairRequired]
        );
        assert_eq!(
            home_events,
            [HomeEvent::Authenticated {
                device_pk: *device_key(2).public_key(),
                admitted: false,
                client: Some(app()),
                abilities: Abilities::default(),
            }]
        );
        assert_eq!(home.send(&status()), Err(SessionError::Unexpected));
        let watch = ToHome::Watch { chat: None };
        client.send(&watch).unwrap();
        assert_eq!(pump(&mut client, &mut home), Err(SessionError::NotPaired));
    }

    /// Opens an unpaired device's session with a machine home.
    fn unpaired(rng: &mut FastRng) -> (ClientSession, HomeSession) {
        let (mut client, mut home) =
            (new_client(rng, 2), new_home(rng, Some(vec![1])));
        pump(&mut client, &mut home).unwrap();
        (client, home)
    }

    #[test]
    fn pairing_with_the_right_code() {
        let mut rng = FastRng::from_u64(1);
        let (mut client, mut home) = unpaired(&mut rng);
        let mut code = PairingCode::from_rng(&mut rng, NOW);

        client.pair(&mut rng, &code.display()).unwrap();
        let (_, home_events) = pump(&mut client, &mut home).unwrap();
        assert_eq!(home_events, [HomeEvent::PairRequested]);
        home.pair(&mut rng, Some(&mut code), NOW).unwrap();
        let (client_events, home_events) =
            pump(&mut client, &mut home).unwrap();
        assert_eq!(client_events, [ClientEvent::Paired]);
        assert_eq!(
            home_events,
            [HomeEvent::Paired {
                device_pk: *device_key(2).public_key(),
            }]
        );

        // A full client now.
        home.send(&status()).unwrap();
        client.send(&ToHome::Focus { chat: None }).unwrap();
        let (client_events, home_events) =
            pump(&mut client, &mut home).unwrap();
        assert_eq!(client_events, [ClientEvent::Message(status())]);
        assert_eq!(
            home_events,
            [HomeEvent::Message(ToHome::Focus { chat: None })]
        );
        assert_eq!(
            home.pair(&mut rng, Some(&mut code), NOW),
            Err(PairError::NotNow),
        );
    }

    /// Answering twice takes no try, and leaves the reply standing.
    #[test]
    fn a_pairing_request_is_answered_once() {
        let mut rng = FastRng::from_u64(1);
        let (mut client, mut home) = unpaired(&mut rng);
        let mut code = PairingCode::from_rng(&mut rng, NOW);
        client.pair(&mut rng, &code.display()).unwrap();
        pump(&mut client, &mut home).unwrap();
        home.pair(&mut rng, Some(&mut code), NOW).unwrap();
        assert_eq!(
            home.pair(&mut rng, Some(&mut code), NOW),
            Err(PairError::NotNow),
        );
        assert_eq!(code.tries_left, PairingCode::TRIES - 1);
        let (client_events, _) = pump(&mut client, &mut home).unwrap();
        assert_eq!(client_events, [ClientEvent::Paired]);
    }

    /// A wrong code fails on the device, which sends no confirmation; the
    /// code allows three tries in all, and expires.
    #[test]
    fn pairing_with_a_wrong_used_or_expired_code() {
        let mut rng = FastRng::from_u64(1);
        let (mut client, mut home) = unpaired(&mut rng);
        let mut code = PairingCode::from_rng(&mut rng, NOW);
        let wrong = if code.display() == "0000 0000" {
            "00000001"
        } else {
            "00000000"
        };

        for _ in 0..PairingCode::TRIES {
            client.pair(&mut rng, wrong).unwrap();
            pump(&mut client, &mut home).unwrap();
            home.pair(&mut rng, Some(&mut code), NOW).unwrap();
            let (client_events, home_events) =
                pump(&mut client, &mut home).unwrap();
            assert_eq!(client_events, [ClientEvent::PairFailed]);
            assert_eq!(home_events, []);
        }
        // Used up: even the right code fails now.
        client.pair(&mut rng, &code.display()).unwrap();
        pump(&mut client, &mut home).unwrap();
        assert_eq!(
            home.pair(&mut rng, Some(&mut code), NOW),
            Err(PairError::NoCode),
        );
        let (client_events, _) = pump(&mut client, &mut home).unwrap();
        assert_eq!(client_events, [ClientEvent::PairFailed]);

        // Expired, or none open.
        let mut code = PairingCode::from_rng(&mut rng, NOW);
        let expired = NOW + PairingCode::LIFETIME_SECS;
        for code in [Some(&mut code), None] {
            client.pair(&mut rng, "1234 5678").unwrap();
            pump(&mut client, &mut home).unwrap();
            assert_eq!(
                home.pair(&mut rng, code, expired),
                Err(PairError::NoCode)
            );
            let (client_events, _) = pump(&mut client, &mut home).unwrap();
            assert_eq!(client_events, [ClientEvent::PairFailed]);
        }

        assert_eq!(
            client.pair(&mut rng, "1234567"),
            Err(PairError::InvalidCode)
        );
        assert_eq!(
            client.pair(&mut rng, "1234 567a"),
            Err(PairError::InvalidCode)
        );
    }

    /// Runs pairing for `device` over a raw client up to the home's reply,
    /// returning SPAKE2's key for this session.
    fn pair_raw(
        rng: &mut FastRng,
        home: &mut HomeSession,
        code: &mut PairingCode,
        device: u8,
    ) -> (RawClient, Secret<[u8; 32]>) {
        let mut raw =
            RawClient::connect(rng, &psk(0, &home_id()), home).unwrap();
        raw.auth(&account_key(0), &device_key(device), home)
            .unwrap();
        assert_eq!(raw.recv(home), [ToClient::PairRequired]);
        let device_pk = *device_key(device).public_key();
        let (spake, msg) = Spake2::<Ed25519Group>::start_a_with_rng(
            &Password::new(code.digits.expose_secret()),
            &Identity::new(device_pk.as_slice()),
            &Identity::new(home_id().as_slice()),
            &mut *rng,
        );
        raw.send(&ToHome::PairStart { msg }, home).unwrap();
        home.pair(rng, Some(code), NOW).unwrap();
        let replies = raw.recv(home);
        let [ToClient::PairReply { msg, .. }] = &replies[..] else {
            panic!("No reply");
        };
        let key = <[u8; 32]>::try_from(spake.finish(msg).unwrap()).unwrap();
        (raw, Secret::new(key))
    }

    /// A confirmation counts only in its own session and for its own device.
    #[test]
    fn a_confirmation_counts_once() {
        let mut rng = FastRng::from_u64(1);
        let mut code = PairingCode::from_rng(&mut rng, NOW);
        code.tries_left = u8::MAX;

        let device_pk = *device_key(2).public_key();
        let mut first_home = new_home(&mut rng, Some(vec![]));
        let (first, first_key) =
            pair_raw(&mut rng, &mut first_home, &mut code, 2);
        let first_hash = first.channel.hash;
        let replayed = Confirmer::new(&first_key, &device_pk, &first_hash)
            .confirm(Role::Client);

        // Replayed on another session.
        let mut home = new_home(&mut rng, Some(vec![]));
        let (mut raw, _) = pair_raw(&mut rng, &mut home, &mut code, 2);
        let confirm = ToHome::PairConfirm { confirm: replayed };
        assert_eq!(
            raw.send(&confirm, &mut home),
            Ok(Some(HomeEvent::PairFailed))
        );
        assert_eq!(raw.recv(&mut home), [ToClient::PairFailed]);

        // This session's key, but another session's hash or device, or the
        // home's role.
        let other_device = *device_key(3).public_key();
        for forge in 0..3 {
            let mut home = new_home(&mut rng, Some(vec![]));
            let (mut raw, key) = pair_raw(&mut rng, &mut home, &mut code, 2);
            let hash = raw.channel.hash;
            let confirm = match forge {
                0 => Confirmer::new(&key, &device_pk, &first_hash)
                    .confirm(Role::Client),
                1 => Confirmer::new(&key, &other_device, &hash)
                    .confirm(Role::Client),
                _ =>
                    Confirmer::new(&key, &device_pk, &hash).confirm(Role::Home),
            };
            let confirm = ToHome::PairConfirm { confirm };
            let event = raw.send(&confirm, &mut home);
            assert_eq!(event, Ok(Some(HomeEvent::PairFailed)), "{forge}");
        }

        // And the real one, in a session of its own.
        let mut home = new_home(&mut rng, Some(vec![]));
        let (mut raw, key) = pair_raw(&mut rng, &mut home, &mut code, 2);
        let hash = raw.channel.hash;
        let confirm = ToHome::PairConfirm {
            confirm: Confirmer::new(&key, &device_pk, &hash)
                .confirm(Role::Client),
        };
        assert_eq!(
            raw.send(&confirm, &mut home),
            Ok(Some(HomeEvent::Paired {
                device_pk: *device_key(2).public_key()
            })),
        );
        assert_eq!(raw.recv(&mut home), [ToClient::Paired]);
    }

    #[test]
    fn pairing_codes() {
        let mut rng = FastRng::from_u64(1);
        let mut code = PairingCode::from_rng(&mut rng, NOW);
        let shown = code.display();
        assert_eq!(shown.len(), 9);
        assert_eq!(shown.as_bytes()[4], b' ');
        let digits = PairingCode::parse(&shown).unwrap();
        assert_eq!(digits.expose_secret(), code.digits.expose_secret());
        assert!(!format!("{code:?}").contains(&shown[..4]));

        for _ in 0..PairingCode::TRIES {
            assert!(code.take_try(NOW).is_some());
        }
        assert!(code.take_try(NOW).is_none());
        let mut code = PairingCode::from_rng(&mut rng, NOW);
        assert!(
            code.take_try(NOW + PairingCode::LIFETIME_SECS - 1)
                .is_some()
        );
        assert!(code.take_try(NOW + PairingCode::LIFETIME_SECS).is_none());
    }

    /// A newer end's messages, and their nested kinds, are skipped or read
    /// as unknown, so that neither end drops the session over them.
    #[test]
    fn messages_from_the_future_are_skipped() {
        let mut rng = FastRng::from_u64(1);
        let future = json!({ "kind": "summon", "chat": "02".repeat(16) });

        // Before auth, and after it.
        let mut home = new_home(&mut rng, None);
        let mut raw =
            RawClient::connect(&mut rng, &psk(0, &home_id()), &mut home)
                .unwrap();
        let send_raw = |raw: &mut RawClient, home: &mut HomeSession| {
            let mut out = Vec::new();
            raw.channel.send(&future, &mut out).unwrap();
            home.recv(&out[0])
        };
        assert_eq!(send_raw(&mut raw, &mut home), Ok(None));
        raw.auth(&account_key(0), &device_key(1), &mut home)
            .unwrap();
        assert_eq!(send_raw(&mut raw, &mut home), Ok(None));
        let stop = ToHome::Stop {
            chat: ChatId::from_array([2; 16]),
            turn: None,
        };
        assert_eq!(
            raw.send(&stop, &mut home),
            Ok(Some(HomeEvent::Message(stop))),
        );

        // From the home.
        let (mut client, mut home) = open(&mut rng, None, 1);
        let HomeState::Admitted { channel, .. } = &mut home.state else {
            panic!("Not admitted");
        };
        channel.send(&future, &mut home.outgoing).unwrap();
        let later_status = json!({
            "kind": "status",
            "computer": "hibernating",
            "runs": [{
                "chat": "02".repeat(16),
                "state": "dreaming",
                "error": null,
            }],
            "sandbox": { "state": "melted" },
        });
        channel.send(&later_status, &mut home.outgoing).unwrap();
        let later_delta = json!({
            "kind": "delta",
            "chat": "02".repeat(16),
            "item": "03".repeat(16),
            "field": "audio",
            "text": "",
        });
        channel.send(&later_delta, &mut home.outgoing).unwrap();
        let later_connections = json!({
            "kind": "connections",
            "state": { "state": "paused", "until": 9 },
        });
        channel
            .send(&later_connections, &mut home.outgoing)
            .unwrap();
        let later_end = json!({
            "kind": "connect_ended",
            "flow": "07".repeat(16),
            "outcome": { "kind": "needs_admin", "tenant": "contoso" },
        });
        channel.send(&later_end, &mut home.outgoing).unwrap();
        let later_files = json!({
            "kind": "files",
            "request": 1,
            "outcome": {
                "kind": "listed",
                "path": "notes",
                "entries": [{ "name": "pipe", "kind": "fifo", "size": null }],
                "more": false,
            },
        });
        channel.send(&later_files, &mut home.outgoing).unwrap();
        let later_file = json!({
            "kind": "file",
            "request": 2,
            "outcome": { "kind": "locked", "by": "vim" },
        });
        channel.send(&later_file, &mut home.outgoing).unwrap();
        let later_change = json!({
            "kind": "file_differs",
            "path": "notes.md",
            "change": "locked",
        });
        channel.send(&later_change, &mut home.outgoing).unwrap();
        let (events, _) = pump(&mut client, &mut home).unwrap();
        assert_eq!(
            events,
            [
                ClientEvent::Message(ToClient::Status {
                    computer: ComputerState::Unknown,
                    runs: vec![Run {
                        chat: ChatId::from_array([2; 16]),
                        state: RunState::Unknown,
                        error: None,
                    }],
                    sandbox: Some(SandboxState::Unknown),
                    lexebot: None,
                    update: None,
                    halted: None,
                    disk: None,
                    changes_files: false,
                    checks_writes: false,
                    watches_files: false,
                    has_trash: false,
                    sets_secret_uses: false,
                    stops_through: false,
                    sets_effort: false,
                    selects_model: false,
                    shares_files: false,
                    no_computer: false,
                    privacy_edit: None,
                    reaches_outside_tee: false,
                    enclaves: None,
                    enforces_tee_only: false,
                    incognito: false,
                }),
                ClientEvent::Message(ToClient::Delta {
                    chat: ChatId::from_array([2; 16]),
                    item: NodeId::from_array([3; 16]),
                    field: DeltaField::Unknown,
                    text: String::new(),
                }),
                ClientEvent::Message(ToClient::Connections {
                    state: ConnectionsState::Unknown,
                }),
                ClientEvent::Message(ToClient::ConnectEnded {
                    flow: ConnectFlowId::from_array([7; 16]),
                    outcome: ConnectOutcome::Unknown,
                }),
                ClientEvent::Message(ToClient::Files {
                    request: 1,
                    outcome: FilesOutcome::Listed {
                        path: "notes".to_owned(),
                        entries: vec![FileEntry {
                            name: "pipe".to_owned(),
                            kind: FileKind::Unknown,
                            size: None,
                        }],
                        more: false,
                        share: None,
                        read_only: false,
                        after: None,
                    },
                }),
                ClientEvent::Message(ToClient::File {
                    request: 2,
                    outcome: FileOutcome::Unknown,
                }),
                ClientEvent::Message(ToClient::FileDiffers {
                    path: "notes.md".to_owned(),
                    change: FileChange::Unknown,
                }),
            ]
        );
        assert_eq!(
            home.send(&ToClient::Unknown),
            Err(SessionError::Unexpected)
        );
        assert_eq!(
            client.send(&ToHome::Unknown),
            Err(SessionError::Unexpected)
        );
    }

    /// An older home's status, without the sandbox, a halt, a disk, the
    /// files' changes and watch, or the change of a secret's uses, still
    /// parses.
    #[test]
    fn an_older_homes_status_parses() {
        let older =
            json!({ "kind": "status", "computer": "ready", "runs": [] });
        let status = ToClient::Status {
            computer: ComputerState::Ready,
            runs: Vec::new(),
            sandbox: None,
            lexebot: None,
            update: None,
            halted: None,
            disk: None,
            changes_files: false,
            checks_writes: false,
            watches_files: false,
            has_trash: false,
            sets_secret_uses: false,
            stops_through: false,
            sets_effort: false,
            selects_model: false,
            shares_files: false,
            enforces_tee_only: false,
            incognito: false,
            no_computer: false,
            privacy_edit: None,
            reaches_outside_tee: false,
            enclaves: None,
        };
        assert_eq!(serde_json::from_value::<ToClient>(older).unwrap(), status);
    }

    #[test]
    fn pre_incognito_peers_keep_their_session_messages() {
        #[serde_as]
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum OlderHome {
            Auth {
                device_pk: ed25519::PublicKey,
                #[serde_as(as = "DisplayFromStr")]
                account_sig: ed25519::Signature,
                #[serde_as(as = "DisplayFromStr")]
                device_sig: ed25519::Signature,
            },
            Watch {
                chat: Option<ChatId>,
            },
        }

        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum OlderDevice {
            Status {
                runs: Vec<Run>,
                computer: ComputerState,
            },
            Paired,
        }

        let pk = ed25519::PublicKey::new([1; 32]);
        let account_sig = ed25519::Signature::new([2; 64]);
        let device_sig = ed25519::Signature::new([3; 64]);
        let auth = ToHome::Auth {
            device_pk: pk,
            account_sig,
            device_sig,
            client: None,
            sends_seen: false,
            shows_connectors: false,
            shows_another_connector: false,
            reads_incognito: true,
        };
        let modern_auth = serde_json::to_value(auth).unwrap();
        assert_eq!(modern_auth["reads_incognito"], true);
        let older = serde_json::from_value::<OlderHome>(modern_auth).unwrap();
        assert_eq!(
            older,
            OlderHome::Auth {
                device_pk: pk,
                account_sig,
                device_sig
            }
        );
        assert_eq!(
            serde_json::from_value::<OlderHome>(
                json!({ "kind": "watch", "chat": null })
            )
            .unwrap(),
            OlderHome::Watch { chat: None },
        );

        let older_status =
            json!({ "kind": "status", "runs": [], "computer": "ready" });
        let status = serde_json::from_value::<ToClient>(older_status).unwrap();
        assert!(matches!(
            status,
            ToClient::Status {
                incognito: false,
                ..
            }
        ));
        let newer = serde_json::to_value(status).unwrap();
        assert!(newer.get("incognito").is_none());
        assert_eq!(
            serde_json::from_value::<OlderDevice>(newer).unwrap(),
            OlderDevice::Status {
                runs: Vec::new(),
                computer: ComputerState::Ready
            },
        );
        assert_eq!(
            serde_json::from_value::<OlderDevice>(json!({ "kind": "paired" }))
                .unwrap(),
            OlderDevice::Paired,
        );
    }

    fn incognito_session() -> (ClientSession, HomeSession) {
        let rng = &mut FastRng::from_u64(1);
        let mut client = ClientSession::new(
            rng,
            &psk(0, &home_id()),
            &home_id(),
            account_key(0),
            device_key(1),
            app(),
            Abilities {
                reads_incognito: true,
                ..Abilities::default()
            },
        );
        let mut home = new_home(rng, None);
        pump(&mut client, &mut home).unwrap();
        (client, home)
    }

    #[test]
    fn incognito_paths_keep_text_only_encoding_and_carry_inline_images() {
        let text = json!({ "nodes": [] });
        let path: IncognitoPath = serde_json::from_value(text.clone()).unwrap();
        assert!(path.images.is_empty());
        assert_eq!(serde_json::to_value(path).unwrap(), text);

        let node = NodeId::from_array([17; 16]);
        let with_image = json!({
            "nodes": [],
            "images": [{ "node": node, "media_type": "image/png", "data": "AQID" }]
        });
        let path: IncognitoPath =
            serde_json::from_value(with_image.clone()).unwrap();
        let image = &path.images[0];
        assert_eq!(image.node, node);
        assert_eq!(image.media_type, "image/png");
        assert_eq!(image.data, [1, 2, 3]);
        assert_eq!(serde_json::to_value(path).unwrap(), with_image);
    }

    #[test]
    fn a_home_skips_a_newer_incognito_request() {
        let (mut client, mut home) = incognito_session();
        let ClientState::Open { channel, .. } = &mut client.state else {
            panic!("Not open");
        };
        let future = json!({
            "kind": "incognito",
            "request": { "kind": "edit_turn", "text": "A later request" },
        });
        channel.send(&future, &mut client.outgoing).unwrap();
        let message = ToHome::Watch { chat: None };
        client.send(&message).unwrap();
        let (client_events, home_events) =
            pump(&mut client, &mut home).unwrap();
        assert!(client_events.is_empty());
        assert_eq!(home_events, [HomeEvent::Message(message)]);
    }

    #[test]
    fn a_device_reads_past_newer_incognito_replies() {
        let (mut client, mut home) = incognito_session();
        let HomeState::Admitted { channel, .. } = &mut home.state else {
            panic!("Not admitted");
        };
        let chat = ChatId::from_array([1; 16]);
        let turn = NodeId::from_array([2; 16]);
        let pairs = [
            (
                json!({ "kind": "metered", "tokens": 2 }),
                IncognitoEvent::Unknown,
            ),
            (
                json!({
                    "kind": "finished", "chat": chat, "turn": turn,
                    "outcome": { "kind": "paused", "until": 9 },
                }),
                IncognitoEvent::Finished {
                    chat,
                    turn,
                    outcome: IncognitoOutcome::Unknown,
                },
            ),
            (
                json!({
                    "kind": "refused", "chat": chat, "turn": turn,
                    "why": "needs_consent",
                }),
                IncognitoEvent::Refused {
                    chat,
                    turn,
                    why: IncognitoRefusal::Unknown,
                },
            ),
            (
                json!({
                    "kind": "title", "chat": chat, "turn": turn,
                    "title": "Quokkas", "by": "model",
                }),
                IncognitoEvent::Title {
                    chat,
                    turn,
                    title: "Quokkas".to_owned(),
                },
            ),
        ];
        let mut expected = Vec::new();
        for (future, event) in pairs {
            let wire = json!({ "kind": "incognito", "event": future });
            channel.send(&wire, &mut home.outgoing).unwrap();
            expected.push(ClientEvent::Message(ToClient::Incognito { event }));
        }
        let done = ToClient::Incognito {
            event: IncognitoEvent::Finished {
                chat,
                turn,
                outcome: IncognitoOutcome::Done,
            },
        };
        home.send(&done).unwrap();
        expected.push(ClientEvent::Message(done));
        let (events, _) = pump(&mut client, &mut home).unwrap();
        assert_eq!(events, expected);
    }

    /// An approval that isn't signed reads as it did before approvals could
    /// be, and a home skips the fields of one that it doesn't know.
    #[test]
    fn an_incognito_approval_may_be_signed() {
        let id = NodeId::from_array([3; 16]);
        let approve = |sig| IncognitoRequest::Approve {
            transfer: id,
            run: IncognitoRun {
                chat: ChatId::from_array([1; 16]),
                turn: id,
                model: ModelId("m".to_owned()),
                effort: None,
                privacy: IncognitoPrivacy {
                    level: PrivacyLevel::Tee,
                    revision: None,
                    confirmed: false,
                },
                tz: None,
                cache: IncognitoCache {
                    key: [4; 16],
                    namespace: [5; 32],
                },
            },
            call: id,
            receipt: id,
            allow: true,
            sig,
        };
        let unsigned = serde_json::to_value(approve(None)).unwrap();
        assert!(unsigned.get("sig").is_none());
        let mut newer = unsigned;
        newer["newer"] = json!("field");
        let read = serde_json::from_value::<IncognitoRequest>(newer);
        assert_eq!(read.unwrap(), approve(None));

        let sig = account_key(0).sign_raw(b"call");
        let signed = serde_json::to_value(approve(Some(sig))).unwrap();
        assert_eq!(signed["sig"], sig.to_string());
        let read = serde_json::from_value::<IncognitoRequest>(signed);
        assert_eq!(read.unwrap(), approve(Some(sig)));
    }

    #[test]
    fn an_incognito_picture_is_named_by_its_hash() {
        let picture = json!({
            "kind": "picture",
            "chat": ChatId::from_array([1; 16]),
            "turn": NodeId::from_array([2; 16]),
            "hash": "07".repeat(32),
            "data": "AQID",
        });
        let event: IncognitoEvent =
            serde_json::from_value(picture.clone()).unwrap();
        let IncognitoEvent::Picture { hash, data, .. } = &event else {
            panic!("Expected a picture");
        };
        assert_eq!(*hash, BlobHash::from_array([7; 32]));
        assert_eq!(data, &[1, 2, 3]);
        assert_eq!(serde_json::to_value(event).unwrap(), picture);
    }

    #[test]
    fn private_request_length_counts_unknown_fields_on_the_wire() {
        let (mut client, mut home) = open(&mut FastRng::from_u64(1), None, 1);
        let ClientState::Open { channel, .. } = &mut client.state else {
            panic!("Not open");
        };
        let request = IncognitoRequest::Stop {
            chat: ChatId::from_array([1; 16]),
            turn: NodeId::from_array([2; 16]),
        };
        let message = ToHome::Incognito {
            request: request.clone(),
        };
        let mut wire = serde_json::to_value(message).unwrap();
        wire["extra"] = json!("x".repeat(PIECE_LEN));
        let encoded_len = serde_json::to_vec(&wire).unwrap().len();
        let mut pieces = Vec::new();
        channel.send(&wire, &mut pieces).unwrap();
        let [first, last] = pieces.as_slice() else {
            panic!("Expected two pieces");
        };
        assert_eq!(home.recv(first), Ok(None));
        assert_eq!(
            home.recv(last),
            Ok(Some(HomeEvent::Incognito {
                request,
                encoded_len
            })),
        );
    }

    /// An older client's read of a range, which says nothing of a refresh,
    /// is a person's.
    #[test]
    fn an_older_clients_range_parses() {
        let older = json!({
            "kind": "read_file_range",
            "request": 1,
            "path": "recording.wav",
            "offset": 0,
            "len": 4,
        });
        let range = ToHome::ReadFileRange {
            request: 1,
            path: "recording.wav".to_owned(),
            offset: 0,
            len: 4,
            refresh: false,
        };
        assert_eq!(serde_json::from_value::<ToHome>(older).unwrap(), range);
    }

    /// A stop that names its turn reads, to a home older than the name, as
    /// a stop of the chat's run.
    #[test]
    fn an_older_home_reads_a_named_stop() {
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Stop { chat: ChatId },
        }
        let chat = ChatId::from_array([2; 16]);
        let turn = Some(named_turn());
        let json = serde_json::to_value(ToHome::Stop { chat, turn }).unwrap();
        let older = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(older, Older::Stop { chat });
    }

    /// The turn a stop names in these tests.
    fn named_turn() -> RecordRef {
        RecordRef {
            writer: WriterId::from_array([1; 16]),
            n: 5,
        }
    }

    /// A status whose `enclaves` isn't the checks still parses, without
    /// them.
    #[test]
    fn a_status_with_unreadable_enclaves_parses() {
        // Serde reads a list of at most two as the fields of the checks,
        // so the list here has three.
        let unreadable =
            [json!(7), json!("verified"), json!([1, 2, 3]), json!(null)];
        for enclaves in unreadable {
            let status = json!({
                "kind": "status",
                "computer": "ready",
                "runs": [],
                "enclaves": enclaves,
            });
            let status = serde_json::from_value::<ToClient>(status).unwrap();
            assert!(
                matches!(status, ToClient::Status { enclaves: None, .. }),
                "{enclaves}"
            );
        }
    }

    /// A status that names its `lexebot`, from a home that says more beside
    /// it than this version knows, parses; one from a home older than the
    /// field names none.
    #[test]
    fn a_status_names_its_lexebot_if_the_home_says() {
        let newer = json!({
            "kind": "status",
            "computer": "ready",
            "runs": [],
            "lexebot": "lexebot/9.0.0 (linux)",
            "later": { "x": 1 },
        });
        let ToClient::Status { lexebot, .. } =
            serde_json::from_value::<ToClient>(newer).unwrap()
        else {
            panic!("Not a status");
        };
        assert_eq!(lexebot.unwrap().to_string(), "lexebot/9.0.0 (linux)");
    }

    /// A disk is almost full from 90 % used, or with under 1 GiB free,
    /// whichever comes first.
    #[test]
    fn a_disk_is_almost_full_past_either_line() {
        const GIB: u64 = 1 << 30;
        let full = |total_bytes, used_bytes| {
            DiskUse {
                total_bytes,
                used_bytes,
            }
            .almost_full()
        };
        assert!(!full(40 * GIB, 36 * GIB - 1));
        assert!(full(40 * GIB, 36 * GIB));
        assert!(!full(5 * GIB, 4 * GIB));
        assert!(full(5 * GIB, 4 * GIB + 1));
        assert!(full(1024 * GIB, 1023 * GIB + 1));
        assert!(full(0, 0));
    }

    /// An auth that names its client, from a client that says more beside
    /// it than this version knows, parses; one from a client older than the
    /// field names none.
    #[test]
    fn an_auth_names_its_client_if_the_client_says() {
        let auth = |extra: serde_json::Value| {
            let mut json = json!({
                "kind": "auth",
                "device_pk": "01".repeat(32),
                "account_sig": "02".repeat(64),
                "device_sig": "03".repeat(64),
            });
            json.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let ToHome::Auth { client, .. } =
                serde_json::from_value::<ToHome>(json).unwrap()
            else {
                panic!("Not an auth");
            };
            client
        };
        assert_eq!(auth(json!({})), None);
        let newer = auth(json!({
            "client": "web/9.0.0 (web)",
            "later": [1, 2],
        }));
        assert_eq!(newer.unwrap().to_string(), "web/9.0.0 (web)");
    }

    /// An auth from a client older than `sends_seen` or `shows_connectors`
    /// says it sends no `seen` or shows no connectors. A home older than a
    /// field reads an auth that has it as it reads any field it doesn't
    /// know (`an_auth_names_its_client_if_the_client_says`).
    #[test]
    fn an_older_clients_auth_says_neither() {
        let older = json!({
            "kind": "auth",
            "device_pk": "01".repeat(32),
            "account_sig": "02".repeat(64),
            "device_sig": "03".repeat(64),
        });
        let auth = serde_json::from_value::<ToHome>(older).unwrap();
        assert!(matches!(
            auth,
            ToHome::Auth {
                sends_seen: false,
                shows_connectors: false,
                shows_another_connector: false,
                reads_incognito: false,
                ..
            }
        ));
    }

    /// Pins every message's JSON, which every client reads and writes.
    #[test]
    fn message_json_snapshots() {
        let chat = ChatId::from_array([2; 16]);
        let to_home = [
            (
                ToHome::Auth {
                    device_pk: ed25519::PublicKey::new([1; 32]),
                    account_sig: ed25519::Signature::new([2; 64]),
                    device_sig: ed25519::Signature::new([3; 64]),
                    client: Some("app/0.1.0 (ios)".parse().unwrap()),
                    sends_seen: false,
                    shows_connectors: false,
                    shows_another_connector: false,
                    reads_incognito: false,
                },
                json!({
                    "kind": "auth",
                    "device_pk": "01".repeat(32),
                    "account_sig": "02".repeat(64),
                    "device_sig": "03".repeat(64),
                    "client": "app/0.1.0 (ios)",
                }),
            ),
            (
                ToHome::Auth {
                    device_pk: ed25519::PublicKey::new([1; 32]),
                    account_sig: ed25519::Signature::new([2; 64]),
                    device_sig: ed25519::Signature::new([3; 64]),
                    client: None,
                    sends_seen: true,
                    shows_connectors: true,
                    shows_another_connector: true,
                    reads_incognito: false,
                },
                json!({
                    "kind": "auth",
                    "device_pk": "01".repeat(32),
                    "account_sig": "02".repeat(64),
                    "device_sig": "03".repeat(64),
                    "sends_seen": true,
                    "shows_connectors": true,
                    "shows_another_connector": true,
                }),
            ),
            (
                ToHome::Watch { chat: Some(chat) },
                json!({ "kind": "watch", "chat": "02".repeat(16) }),
            ),
            (
                ToHome::Focus { chat: None },
                json!({ "kind": "focus", "chat": null }),
            ),
            (
                ToHome::Typing { chat },
                json!({ "kind": "typing", "chat": "02".repeat(16) }),
            ),
            (
                ToHome::Stop { chat, turn: None },
                json!({ "kind": "stop", "chat": "02".repeat(16) }),
            ),
            (
                ToHome::Stop {
                    chat,
                    turn: Some(named_turn()),
                },
                json!({
                    "kind": "stop",
                    "chat": "02".repeat(16),
                    "turn": { "writer": "01".repeat(16), "n": 5 },
                }),
            ),
            (
                ToHome::PairStart { msg: vec![4, 5] },
                json!({ "kind": "pair_start", "msg": "0405" }),
            ),
            (
                ToHome::PairConfirm { confirm: [6; 32] },
                json!({ "kind": "pair_confirm", "confirm": "06".repeat(32) }),
            ),
            (
                ToHome::Connect {
                    flow: ConnectFlowId::from_array([7; 16]),
                    provider: ConnectionProvider::Microsoft,
                    grants: vec![Grant::Mail, Grant::Calendar],
                },
                json!({
                    "kind": "connect",
                    "flow": "07".repeat(16),
                    "provider": "microsoft",
                    "grants": ["mail", "calendar"],
                }),
            ),
            (
                ToHome::ConnectConnector {
                    flow: ConnectFlowId::from_array([7; 16]),
                    target: ConnectorTarget::Listed {
                        key: "hey".to_owned(),
                    },
                    token: None,
                },
                json!({
                    "kind": "connect_connector",
                    "flow": "07".repeat(16),
                    "target": { "kind": "listed", "key": "hey" },
                }),
            ),
            (
                ToHome::ConnectConnector {
                    flow: ConnectFlowId::from_array([7; 16]),
                    target: ConnectorTarget::Address {
                        url: "https://mcp.example.com/mcp".to_owned(),
                        name: Some("Example".to_owned()),
                    },
                    token: None,
                },
                json!({
                    "kind": "connect_connector",
                    "flow": "07".repeat(16),
                    "target": {
                        "kind": "address",
                        "url": "https://mcp.example.com/mcp",
                        "name": "Example",
                    },
                }),
            ),
            (
                ToHome::ConnectConnector {
                    flow: ConnectFlowId::from_array([7; 16]),
                    target: ConnectorTarget::Again {
                        connector: ConnectorId::from_array([8; 16]),
                    },
                    token: Some(SecretValue::new("api-token-0123".to_owned())),
                },
                json!({
                    "kind": "connect_connector",
                    "flow": "07".repeat(16),
                    "target": { "kind": "again", "connector": "08".repeat(16) },
                    "token": "api-token-0123",
                }),
            ),
            (
                ToHome::ConnectConnector {
                    flow: ConnectFlowId::from_array([7; 16]),
                    target: ConnectorTarget::Another {
                        connector: ConnectorId::from_array([8; 16]),
                        name: "HEY work".to_owned(),
                    },
                    token: None,
                },
                json!({
                    "kind": "connect_connector",
                    "flow": "07".repeat(16),
                    "target": {
                        "kind": "another",
                        "connector": "08".repeat(16),
                        "name": "HEY work",
                    },
                }),
            ),
            (
                ToHome::ConnectCancel {
                    flow: ConnectFlowId::from_array([7; 16]),
                },
                json!({ "kind": "connect_cancel", "flow": "07".repeat(16) }),
            ),
            (
                ToHome::ListFiles {
                    request: 9,
                    path: String::new(),
                    after: None,
                },
                json!({ "kind": "list_files", "request": 9, "path": "" }),
            ),
            (
                ToHome::ListFiles {
                    request: 18,
                    path: "companies".to_owned(),
                    after: Some(FileAfter {
                        name: "Acme".to_owned(),
                        dir: true,
                    }),
                },
                json!({
                    "kind": "list_files",
                    "request": 18,
                    "path": "companies",
                    "after": { "name": "Acme", "dir": true },
                }),
            ),
            (
                ToHome::ReadFile {
                    request: 10,
                    path: "companies/acme/brief.md".to_owned(),
                },
                json!({
                    "kind": "read_file",
                    "request": 10,
                    "path": "companies/acme/brief.md",
                }),
            ),
            (
                ToHome::ReadFileRange {
                    request: 11,
                    path: "recording.wav".to_owned(),
                    offset: 1 << 20,
                    len: 1 << 20,
                    refresh: false,
                },
                json!({
                    "kind": "read_file_range",
                    "request": 11,
                    "path": "recording.wav",
                    "offset": 1_048_576,
                    "len": 1_048_576,
                }),
            ),
            (
                ToHome::ReadFileRange {
                    request: 19,
                    path: "/home/agent/notes.md".to_owned(),
                    offset: 0,
                    len: 1 << 20,
                    refresh: true,
                },
                json!({
                    "kind": "read_file_range",
                    "request": 19,
                    "path": "/home/agent/notes.md",
                    "offset": 0,
                    "len": 1_048_576,
                    "refresh": true,
                }),
            ),
            (
                ToHome::WatchFiles {
                    files: vec![WatchedFile {
                        path: "/home/agent/notes.md".to_owned(),
                        hash: FileHash::from_array([0xab; 32]),
                    }],
                },
                json!({
                    "kind": "watch_files",
                    "files": [{
                        "path": "/home/agent/notes.md",
                        "hash": "ab".repeat(32),
                    }],
                }),
            ),
            (
                ToHome::WatchFiles { files: Vec::new() },
                json!({ "kind": "watch_files", "files": [] }),
            ),
            (
                ToHome::WriteFile {
                    request: 12,
                    path: "notes/report.pdf".to_owned(),
                    upload: UploadId::from_array([8; 16]),
                    offset: 0,
                    data: b"hi".to_vec(),
                    last: true,
                    replace: false,
                    base: None,
                },
                json!({
                    "kind": "write_file",
                    "request": 12,
                    "path": "notes/report.pdf",
                    "upload": "08".repeat(16),
                    "offset": 0,
                    "data": "aGk=",
                    "last": true,
                    "replace": false,
                }),
            ),
            (
                ToHome::WriteFile {
                    request: 12,
                    path: "notes/report.md".to_owned(),
                    upload: UploadId::from_array([8; 16]),
                    offset: 0,
                    data: b"hi".to_vec(),
                    last: true,
                    replace: true,
                    base: Some(FileHash::from_array([0xab; 32])),
                },
                json!({
                    "kind": "write_file",
                    "request": 12,
                    "path": "notes/report.md",
                    "upload": "08".repeat(16),
                    "offset": 0,
                    "data": "aGk=",
                    "last": true,
                    "replace": true,
                    "base": "ab".repeat(32),
                }),
            ),
            (
                ToHome::WriteCancel {
                    upload: UploadId::from_array([8; 16]),
                },
                json!({ "kind": "write_cancel", "upload": "08".repeat(16) }),
            ),
            (
                ToHome::MakeFolder {
                    request: 13,
                    path: "notes/2027".to_owned(),
                },
                json!({
                    "kind": "make_folder",
                    "request": 13,
                    "path": "notes/2027",
                }),
            ),
            (
                ToHome::RenameFile {
                    request: 14,
                    from: "data.csv".to_owned(),
                    to: "notes/data.csv".to_owned(),
                },
                json!({
                    "kind": "rename_file",
                    "request": 14,
                    "from": "data.csv",
                    "to": "notes/data.csv",
                }),
            ),
            (
                ToHome::RemoveFile {
                    request: 15,
                    path: "notes".to_owned(),
                    recursive: true,
                },
                json!({
                    "kind": "remove_file",
                    "request": 15,
                    "path": "notes",
                    "recursive": true,
                }),
            ),
            (
                ToHome::TrashFile {
                    request: 20,
                    path: "notes/old plan.md".to_owned(),
                },
                json!({
                    "kind": "trash_file",
                    "request": 20,
                    "path": "notes/old plan.md",
                }),
            ),
            (
                ToHome::ListTrash { request: 21 },
                json!({ "kind": "list_trash", "request": 21 }),
            ),
            (
                ToHome::RestoreTrash {
                    request: 22,
                    id: "old plan.2.md".to_owned(),
                },
                json!({
                    "kind": "restore_trash",
                    "request": 22,
                    "id": "old plan.2.md",
                }),
            ),
            (
                ToHome::DeleteTrash {
                    request: 23,
                    id: Some("old plan.2.md".to_owned()),
                },
                json!({
                    "kind": "delete_trash",
                    "request": 23,
                    "id": "old plan.2.md",
                }),
            ),
            (
                ToHome::DeleteTrash {
                    request: 24,
                    id: None,
                },
                json!({ "kind": "delete_trash", "request": 24 }),
            ),
            (ToHome::StartOver, json!({ "kind": "start_over" })),
            (ToHome::Update, json!({ "kind": "update" })),
            (
                ToHome::PutSecret {
                    request: 4,
                    name: "stripe-key".to_owned(),
                    value: SecretValue::new("sk_test_0123".to_owned()),
                    uses: vec![SecretUse::Request],
                    sites: vec!["api.stripe.com".to_owned()],
                },
                json!({
                    "kind": "put_secret",
                    "request": 4,
                    "name": "stripe-key",
                    "value": "sk_test_0123",
                    "uses": ["request"],
                    "sites": ["api.stripe.com"],
                }),
            ),
            (
                ToHome::SetSecretUses {
                    request: 6,
                    name: "stripe-key".to_owned(),
                    uses: vec![SecretUse::Request, SecretUse::Page],
                    sites: vec![
                        "api.stripe.com".to_owned(),
                        "dashboard.stripe.com".to_owned(),
                    ],
                },
                json!({
                    "kind": "set_secret_uses",
                    "request": 6,
                    "name": "stripe-key",
                    "uses": ["request", "page"],
                    "sites": ["api.stripe.com", "dashboard.stripe.com"],
                }),
            ),
            (
                ToHome::DeleteSecret {
                    request: 5,
                    name: "stripe-key".to_owned(),
                },
                json!({
                    "kind": "delete_secret",
                    "request": 5,
                    "name": "stripe-key",
                }),
            ),
            (
                ToHome::BrowserFrame {
                    request: 16,
                    chat,
                    after: Some(3),
                    max_width: 800,
                },
                json!({
                    "kind": "browser_frame",
                    "request": 16,
                    "chat": "02".repeat(16),
                    "after": 3,
                    "max_width": 800,
                }),
            ),
            (
                ToHome::BrowserFrame {
                    request: 17,
                    chat,
                    after: None,
                    max_width: 1600,
                },
                json!({
                    "kind": "browser_frame",
                    "request": 17,
                    "chat": "02".repeat(16),
                    "after": null,
                    "max_width": 1600,
                }),
            ),
            (
                ToHome::BrowserControl {
                    request: 18,
                    chat,
                    take: true,
                },
                json!({
                    "kind": "browser_control",
                    "request": 18,
                    "chat": "02".repeat(16),
                    "take": true,
                }),
            ),
            (
                ToHome::BrowserInput {
                    chat,
                    events: browser_inputs(),
                },
                json!({
                    "kind": "browser_input",
                    "chat": "02".repeat(16),
                    "events": [
                        {
                            "kind": "pointer",
                            "act": "down",
                            "x": 10,
                            "y": 20,
                            "button": "left",
                            "clicks": 1,
                        },
                        {
                            "kind": "pointer",
                            "act": "move",
                            "x": -1,
                            "y": 5000,
                            "button": "right",
                            "clicks": 0,
                        },
                        {
                            "kind": "wheel",
                            "x": 1,
                            "y": 2,
                            "dx": 0,
                            "dy": -120,
                        },
                        {
                            "kind": "key",
                            "act": "down",
                            "key": "a",
                            "code": "KeyA",
                            "ctrl": true,
                            "shift": false,
                            "alt": false,
                            "meta": false,
                        },
                        {
                            "kind": "key",
                            "act": "up",
                            "key": "Enter",
                            "code": "Enter",
                            "ctrl": false,
                            "shift": true,
                            "alt": true,
                            "meta": true,
                        },
                        { "kind": "text", "text": "héllo" },
                    ],
                }),
            ),
            (
                ToHome::DesktopControl { take: true },
                json!({ "kind": "desktop_control", "take": true }),
            ),
            (
                ToHome::DesktopControl { take: false },
                json!({ "kind": "desktop_control", "take": false }),
            ),
            (
                ToHome::Seen {
                    read: Some(seen_mark()),
                },
                json!({
                    "kind": "seen",
                    "read": { "epoch": 1, "seq": 200, "hash": "04".repeat(32) },
                }),
            ),
            (
                ToHome::Seen { read: None },
                json!({ "kind": "seen", "read": null }),
            ),
        ];
        for (message, json) in to_home {
            assert_eq!(serde_json::to_value(&message).unwrap(), json);
            assert_eq!(
                serde_json::from_value::<ToHome>(json).unwrap(),
                message
            );
        }

        let to_client = [
            (
                status(),
                json!({
                    "kind": "status",
                    "computer": "ready",
                    "runs": [{
                        "chat": "02".repeat(16),
                        "state": "thinking",
                        "error": null,
                    }],
                    "sandbox": { "state": "off", "why": "bwrap can't run" },
                    "lexebot": "lexebot/0.1.0 (linux)",
                    "halted": "The server's log differs",
                    "disk": {
                        "total_bytes": 40u64 << 30,
                        "used_bytes": 12u64 << 30,
                    },
                    "changes_files": true,
                    "checks_writes": true,
                    "watches_files": true,
                    "has_trash": true,
                    "sets_secret_uses": true,
                    "stops_through": true,
                    "sets_effort": true,
                    "selects_model": true,
                    "shares_files": true,
                    "enforces_tee_only": true,
                    "enclaves": {
                        "models": { "state": "checking" },
                        "search": { "state": "failed" },
                    },
                }),
            ),
            (
                ToClient::Status {
                    computer: ComputerState::Ready,
                    runs: Vec::new(),
                    sandbox: Some(SandboxState::InForce),
                    lexebot: None,
                    update: None,
                    halted: None,
                    disk: None,
                    changes_files: false,
                    checks_writes: false,
                    watches_files: false,
                    has_trash: false,
                    sets_secret_uses: false,
                    stops_through: false,
                    sets_effort: false,
                    selects_model: false,
                    shares_files: false,
                    enforces_tee_only: false,
                    incognito: false,
                    no_computer: false,
                    privacy_edit: None,
                    reaches_outside_tee: false,
                    enclaves: None,
                },
                json!({
                    "kind": "status",
                    "computer": "ready",
                    "runs": [],
                    "sandbox": { "state": "in_force" },
                }),
            ),
            (
                ToClient::Status {
                    computer: ComputerState::Ready,
                    runs: Vec::new(),
                    sandbox: Some(SandboxState::InForce),
                    lexebot: Some(lexebot()),
                    update: Some(Release {
                        version: "0.2.0".parse().unwrap(),
                        commit: Commit::from_array([0xab; 20]),
                        built: 1_795_000_000,
                    }),
                    halted: None,
                    disk: None,
                    changes_files: false,
                    checks_writes: false,
                    watches_files: false,
                    has_trash: false,
                    sets_secret_uses: false,
                    stops_through: false,
                    sets_effort: false,
                    selects_model: false,
                    shares_files: false,
                    enforces_tee_only: false,
                    incognito: false,
                    no_computer: false,
                    privacy_edit: None,
                    reaches_outside_tee: false,
                    enclaves: None,
                },
                json!({
                    "kind": "status",
                    "computer": "ready",
                    "runs": [],
                    "sandbox": { "state": "in_force" },
                    "lexebot": "lexebot/0.1.0 (linux)",
                    "update": {
                        "version": "0.2.0",
                        "commit": "ab".repeat(20),
                        "built": 1_795_000_000,
                    },
                }),
            ),
            (
                ToClient::Delta {
                    chat,
                    item: NodeId::from_array([3; 16]),
                    field: DeltaField::Reasoning,
                    text: "Hm".to_owned(),
                },
                json!({
                    "kind": "delta",
                    "chat": "02".repeat(16),
                    "item": "03".repeat(16),
                    "field": "reasoning",
                    "text": "Hm",
                }),
            ),
            (
                ToClient::Item {
                    chat,
                    node: NodeId::from_array([3; 16]),
                },
                json!({
                    "kind": "item",
                    "chat": "02".repeat(16),
                    "node": "03".repeat(16),
                }),
            ),
            (
                ToClient::Run(Run {
                    chat,
                    state: RunState::WaitingApproval,
                    error: Some("No".to_owned()),
                }),
                json!({
                    "kind": "run",
                    "chat": "02".repeat(16),
                    "state": "waiting_approval",
                    "error": "No",
                }),
            ),
            (ToClient::PairRequired, json!({ "kind": "pair_required" })),
            (
                ToClient::PairReply {
                    msg: vec![4],
                    confirm: [6; 32],
                },
                json!({
                    "kind": "pair_reply",
                    "msg": "04",
                    "confirm": "06".repeat(32),
                }),
            ),
            (ToClient::Paired, json!({ "kind": "paired" })),
            (ToClient::PairFailed, json!({ "kind": "pair_failed" })),
            (
                ToClient::Connections {
                    state: ConnectionsState::Ready {
                        providers: vec![ConnectionProvider::Google],
                        connectable: vec![Connectable {
                            provider: ConnectionProvider::Google,
                            grants: vec![Grant::Mail, Grant::Files],
                        }],
                        listed: None,
                        another_connector: false,
                    },
                },
                json!({
                    "kind": "connections",
                    "state": {
                        "state": "ready",
                        "providers": ["google"],
                        "connectable": [{
                            "provider": "google",
                            "grants": ["mail", "files"],
                        }],
                    },
                }),
            ),
            (
                ToClient::Connections {
                    state: ConnectionsState::ready(
                        Vec::new(),
                        vec![ListedConnector {
                            key: "hey".to_owned(),
                            name: "HEY".to_owned(),
                            host: "mcp.hey.com".to_owned(),
                            run_by: "37signals".to_owned(),
                            what: "mail, calendar and to-dos".to_owned(),
                            token_at: None,
                        }],
                    ),
                },
                json!({
                    "kind": "connections",
                    "state": {
                        "state": "ready",
                        "providers": [],
                        "connectable": [],
                        "another_connector": true,
                        "listed": [{
                            "key": "hey",
                            "name": "HEY",
                            "host": "mcp.hey.com",
                            "run_by": "37signals",
                            "what": "mail, calendar and to-dos",
                        }],
                    },
                }),
            ),
            (
                ToClient::Connections {
                    state: ConnectionsState::Starting,
                },
                json!({
                    "kind": "connections",
                    "state": { "state": "starting" },
                }),
            ),
            (
                ToClient::Connections {
                    state: ConnectionsState::Unavailable {
                        why: "Update lexebot".to_owned(),
                    },
                },
                json!({
                    "kind": "connections",
                    "state": { "state": "unavailable", "why": "Update lexebot" },
                }),
            ),
            (
                ToClient::ConnectBegun {
                    flow: ConnectFlowId::from_array([7; 16]),
                },
                json!({ "kind": "connect_begun", "flow": "07".repeat(16) }),
            ),
            (
                ToClient::ConnectOpen {
                    flow: ConnectFlowId::from_array([7; 16]),
                    url: ConnectUrl::new(
                        "https://accounts.google.com/o/oauth2/v2/auth?x=1"
                            .to_owned(),
                    ),
                    expires_at: 1_700_000_600,
                },
                json!({
                    "kind": "connect_open",
                    "flow": "07".repeat(16),
                    "url": "https://accounts.google.com/o/oauth2/v2/auth?x=1",
                    "expires_at": 1_700_000_600,
                }),
            ),
            (
                ToClient::ConnectEnded {
                    flow: ConnectFlowId::from_array([7; 16]),
                    outcome: ConnectOutcome::Connected {
                        connection: ConnectionId::from_array([8; 16]),
                    },
                },
                json!({
                    "kind": "connect_ended",
                    "flow": "07".repeat(16),
                    "outcome": {
                        "kind": "connected",
                        "connection": "08".repeat(16),
                    },
                }),
            ),
            (
                ToClient::ConnectEnded {
                    flow: ConnectFlowId::from_array([7; 16]),
                    outcome: ConnectOutcome::ConnectorConnected {
                        connector: ConnectorId::from_array([8; 16]),
                    },
                },
                json!({
                    "kind": "connect_ended",
                    "flow": "07".repeat(16),
                    "outcome": {
                        "kind": "connector_connected",
                        "connector": "08".repeat(16),
                    },
                }),
            ),
            (
                ToClient::ConnectEnded {
                    flow: ConnectFlowId::from_array([7; 16]),
                    outcome: ConnectOutcome::Failed {
                        why: "You said no at Google".to_owned(),
                    },
                },
                json!({
                    "kind": "connect_ended",
                    "flow": "07".repeat(16),
                    "outcome": { "kind": "failed", "why": "You said no at Google" },
                }),
            ),
            (
                ToClient::ConnectEnded {
                    flow: ConnectFlowId::from_array([7; 16]),
                    outcome: ConnectOutcome::Expired,
                },
                json!({
                    "kind": "connect_ended",
                    "flow": "07".repeat(16),
                    "outcome": { "kind": "expired" },
                }),
            ),
            (
                ToClient::Files {
                    request: 9,
                    outcome: FilesOutcome::Listed {
                        path: "companies".to_owned(),
                        entries: vec![
                            FileEntry {
                                name: "acme".to_owned(),
                                kind: FileKind::Dir,
                                size: None,
                            },
                            FileEntry {
                                name: "notes.txt".to_owned(),
                                kind: FileKind::File,
                                size: Some(12),
                            },
                            FileEntry {
                                name: "latest".to_owned(),
                                kind: FileKind::Other,
                                size: None,
                            },
                        ],
                        more: true,
                        share: None,
                        read_only: false,
                        after: None,
                    },
                },
                json!({
                    "kind": "files",
                    "request": 9,
                    "outcome": {
                        "kind": "listed",
                        "path": "companies",
                        "entries": [
                            { "name": "acme", "kind": "dir", "size": null },
                            { "name": "notes.txt", "kind": "file", "size": 12 },
                            { "name": "latest", "kind": "other", "size": null },
                        ],
                        "more": true,
                    },
                }),
            ),
            (
                ToClient::Files {
                    request: 18,
                    outcome: FilesOutcome::Listed {
                        path: "companies".to_owned(),
                        entries: vec![FileEntry {
                            name: "zeta.md".to_owned(),
                            kind: FileKind::File,
                            size: Some(3),
                        }],
                        more: false,
                        share: None,
                        read_only: false,
                        after: Some(FileAfter {
                            name: "Acme".to_owned(),
                            dir: true,
                        }),
                    },
                },
                json!({
                    "kind": "files",
                    "request": 18,
                    "outcome": {
                        "kind": "listed",
                        "path": "companies",
                        "entries": [
                            { "name": "zeta.md", "kind": "file", "size": 3 },
                        ],
                        "more": false,
                        "after": { "name": "Acme", "dir": true },
                    },
                }),
            ),
            (
                ToClient::Files {
                    request: 9,
                    outcome: FilesOutcome::Listed {
                        path: "~/docs/2026".to_owned(),
                        entries: Vec::new(),
                        more: false,
                        share: Some("~/docs".to_owned()),
                        read_only: true,
                        after: None,
                    },
                },
                json!({
                    "kind": "files",
                    "request": 9,
                    "outcome": {
                        "kind": "listed",
                        "path": "~/docs/2026",
                        "entries": [],
                        "more": false,
                        "share": "~/docs",
                        "read_only": true,
                    },
                }),
            ),
            (
                ToClient::Files {
                    request: 9,
                    outcome: FilesOutcome::Failed {
                        why: "No such folder.".to_owned(),
                    },
                },
                json!({
                    "kind": "files",
                    "request": 9,
                    "outcome": { "kind": "failed", "why": "No such folder." },
                }),
            ),
            (
                ToClient::File {
                    request: 10,
                    outcome: FileOutcome::Read {
                        path: "notes.txt".to_owned(),
                        size: 2,
                        data: b"hi".to_vec(),
                    },
                },
                json!({
                    "kind": "file",
                    "request": 10,
                    "outcome": {
                        "kind": "read",
                        "path": "notes.txt",
                        "size": 2,
                        "data": "aGk=",
                    },
                }),
            ),
            (
                ToClient::File {
                    request: 10,
                    outcome: FileOutcome::TooLarge {
                        size: 3_000_000,
                        limit: MAX_FILE_LEN,
                    },
                },
                json!({
                    "kind": "file",
                    "request": 10,
                    "outcome": {
                        "kind": "too_large",
                        "size": 3_000_000,
                        "limit": 2_097_152,
                    },
                }),
            ),
            (
                ToClient::File {
                    request: 10,
                    outcome: FileOutcome::Failed {
                        why: "No such file.".to_owned(),
                    },
                },
                json!({
                    "kind": "file",
                    "request": 10,
                    "outcome": { "kind": "failed", "why": "No such file." },
                }),
            ),
            (
                ToClient::FileRange {
                    request: 11,
                    outcome: FileRangeOutcome::Read {
                        offset: 3,
                        size: 5,
                        data: b"lo".to_vec(),
                    },
                },
                json!({
                    "kind": "file_range",
                    "request": 11,
                    "outcome": {
                        "kind": "read",
                        "offset": 3,
                        "size": 5,
                        "data": "bG8=",
                    },
                }),
            ),
            (
                ToClient::FileRange {
                    request: 11,
                    outcome: FileRangeOutcome::Failed {
                        why: "No such file.".to_owned(),
                    },
                },
                json!({
                    "kind": "file_range",
                    "request": 11,
                    "outcome": { "kind": "failed", "why": "No such file." },
                }),
            ),
            (
                ToClient::FileWritten {
                    request: 12,
                    outcome: FileWrittenOutcome::Written { taken: 2 },
                },
                json!({
                    "kind": "file_written",
                    "request": 12,
                    "outcome": { "kind": "written", "taken": 2 },
                }),
            ),
            (
                ToClient::FileWritten {
                    request: 12,
                    outcome: FileWrittenOutcome::Changed {
                        why: "This file changed since you opened it."
                            .to_owned(),
                    },
                },
                json!({
                    "kind": "file_written",
                    "request": 12,
                    "outcome": {
                        "kind": "changed",
                        "why": "This file changed since you opened it.",
                    },
                }),
            ),
            (
                ToClient::FileWritten {
                    request: 12,
                    outcome: FileWrittenOutcome::Failed {
                        why: "The disk is full.".to_owned(),
                    },
                },
                json!({
                    "kind": "file_written",
                    "request": 12,
                    "outcome": { "kind": "failed", "why": "The disk is full." },
                }),
            ),
            (
                ToClient::FileChanged {
                    request: 13,
                    outcome: FileChangedOutcome::Done,
                },
                json!({
                    "kind": "file_changed",
                    "request": 13,
                    "outcome": { "kind": "done" },
                }),
            ),
            (
                ToClient::FileChanged {
                    request: 14,
                    outcome: FileChangedOutcome::Failed {
                        why: "Something is already there.".to_owned(),
                    },
                },
                json!({
                    "kind": "file_changed",
                    "request": 14,
                    "outcome": {
                        "kind": "failed",
                        "why": "Something is already there.",
                    },
                }),
            ),
            (
                ToClient::FileTrashed {
                    request: 20,
                    outcome: FileTrashedOutcome::Done {
                        entry: trash_entry(),
                    },
                },
                json!({
                    "kind": "file_trashed",
                    "request": 20,
                    "outcome": { "kind": "done", "entry": trash_entry_json() },
                }),
            ),
            (
                ToClient::FileTrashed {
                    request: 20,
                    outcome: FileTrashedOutcome::Failed {
                        why: "No such file or folder.".to_owned(),
                    },
                },
                json!({
                    "kind": "file_trashed",
                    "request": 20,
                    "outcome": {
                        "kind": "failed",
                        "why": "No such file or folder.",
                    },
                }),
            ),
            (
                ToClient::TrashListed {
                    request: 21,
                    outcome: TrashListedOutcome::Listed {
                        entries: vec![trash_entry()],
                    },
                },
                json!({
                    "kind": "trash_listed",
                    "request": 21,
                    "outcome": {
                        "kind": "listed",
                        "entries": [trash_entry_json()],
                    },
                }),
            ),
            (
                ToClient::TrashListed {
                    request: 21,
                    outcome: TrashListedOutcome::Failed {
                        why: "The computer isn't running.".to_owned(),
                    },
                },
                json!({
                    "kind": "trash_listed",
                    "request": 21,
                    "outcome": {
                        "kind": "failed",
                        "why": "The computer isn't running.",
                    },
                }),
            ),
            (
                ToClient::TrashRestored {
                    request: 22,
                    outcome: TrashRestoredOutcome::Done {
                        path: "notes/old plan 2.md".to_owned(),
                    },
                },
                json!({
                    "kind": "trash_restored",
                    "request": 22,
                    "outcome": { "kind": "done", "path": "notes/old plan 2.md" },
                }),
            ),
            (
                ToClient::TrashRestored {
                    request: 22,
                    outcome: TrashRestoredOutcome::Failed {
                        why: "It's no longer in the Trash.".to_owned(),
                    },
                },
                json!({
                    "kind": "trash_restored",
                    "request": 22,
                    "outcome": {
                        "kind": "failed",
                        "why": "It's no longer in the Trash.",
                    },
                }),
            ),
            (
                ToClient::FileDiffers {
                    path: "/home/agent/notes.md".to_owned(),
                    change: FileChange::Changed,
                },
                json!({
                    "kind": "file_differs",
                    "path": "/home/agent/notes.md",
                    "change": "changed",
                }),
            ),
            (
                ToClient::FileDiffers {
                    path: "/home/agent/data.csv".to_owned(),
                    change: FileChange::Gone,
                },
                json!({
                    "kind": "file_differs",
                    "path": "/home/agent/data.csv",
                    "change": "gone",
                }),
            ),
            (
                ToClient::StartOverRefused {
                    why: "This home hasn't halted".to_owned(),
                },
                json!({
                    "kind": "start_over_refused",
                    "why": "This home hasn't halted",
                }),
            ),
            (
                ToClient::UpdateRefused {
                    why: "No update is ready".to_owned(),
                },
                json!({ "kind": "update_refused", "why": "No update is ready" }),
            ),
            (
                ToClient::SecretChanged {
                    request: 4,
                    outcome: SecretOutcome::Done,
                },
                json!({
                    "kind": "secret_changed",
                    "request": 4,
                    "outcome": { "kind": "done" },
                }),
            ),
            (
                ToClient::SecretChanged {
                    request: 5,
                    outcome: SecretOutcome::Refused(Refusal::of(
                        SecretField::Name,
                        "No secret is named stripe-key",
                    )),
                },
                json!({
                    "kind": "secret_changed",
                    "request": 5,
                    "outcome": {
                        "kind": "refused",
                        "field": "name",
                        "why": "No secret is named stripe-key",
                    },
                }),
            ),
            (
                ToClient::BrowserFrame {
                    request: 16,
                    outcome: BrowserFrameOutcome::Frame {
                        seq: 4,
                        data: b"hi".to_vec(),
                        width: 1280,
                        height: 720,
                        view: BrowserViewState {
                            host: Some("example.com".to_owned()),
                            title: "Sign in".to_owned(),
                            control: BrowserControlState::Mine,
                            waiting: true,
                        },
                    },
                },
                json!({
                    "kind": "browser_frame",
                    "request": 16,
                    "outcome": {
                        "kind": "frame",
                        "seq": 4,
                        "data": "aGk=",
                        "width": 1280,
                        "height": 720,
                        "view": {
                            "host": "example.com",
                            "title": "Sign in",
                            "control": "mine",
                            "waiting": true,
                        },
                    },
                }),
            ),
            (
                ToClient::BrowserFrame {
                    request: 17,
                    outcome: BrowserFrameOutcome::Same {
                        view: BrowserViewState {
                            host: None,
                            title: String::new(),
                            control: BrowserControlState::Other,
                            waiting: false,
                        },
                    },
                },
                json!({
                    "kind": "browser_frame",
                    "request": 17,
                    "outcome": {
                        "kind": "same",
                        "view": {
                            "host": null,
                            "title": "",
                            "control": "other",
                            "waiting": false,
                        },
                    },
                }),
            ),
            (
                ToClient::BrowserFrame {
                    request: 18,
                    outcome: BrowserFrameOutcome::Closed {
                        why: "The computer is unavailable.".to_owned(),
                    },
                },
                json!({
                    "kind": "browser_frame",
                    "request": 18,
                    "outcome": {
                        "kind": "closed",
                        "why": "The computer is unavailable.",
                    },
                }),
            ),
            (
                ToClient::BrowserControl {
                    request: 19,
                    outcome: BrowserControlOutcome::Done,
                },
                json!({
                    "kind": "browser_control",
                    "request": 19,
                    "outcome": { "kind": "done" },
                }),
            ),
            (
                ToClient::BrowserControl {
                    request: 20,
                    outcome: BrowserControlOutcome::Refused {
                        why: "This chat has no page in the browser yet."
                            .to_owned(),
                    },
                },
                json!({
                    "kind": "browser_control",
                    "request": 20,
                    "outcome": {
                        "kind": "refused",
                        "why": "This chat has no page in the browser yet.",
                    },
                }),
            ),
        ];
        for (message, json) in to_client {
            assert_eq!(serde_json::to_value(&message).unwrap(), json);
            assert_eq!(
                serde_json::from_value::<ToClient>(json).unwrap(),
                message
            );
        }
    }

    /// Each browser message, sent through a session, arrives whole.
    #[test]
    fn browser_messages_go_through_a_session() {
        let chat = ChatId::from_array([2; 16]);
        let (mut client, mut home) = open(&mut FastRng::from_u64(1), None, 1);
        let to_home = [
            ToHome::BrowserFrame {
                request: 1,
                chat,
                after: None,
                max_width: 320,
            },
            ToHome::BrowserControl {
                request: 2,
                chat,
                take: false,
            },
            ToHome::BrowserInput {
                chat,
                events: browser_inputs(),
            },
        ];
        for message in &to_home {
            client.send(message).unwrap();
        }
        let (_, events) = pump(&mut client, &mut home).unwrap();
        let expected = to_home.map(HomeEvent::Message);
        assert_eq!(events, expected);
    }

    /// A version that doesn't know a browser message, or a kind within one,
    /// reads it as `Unknown`, and ignores it. An older version reads each
    /// message as this one reads a kind it doesn't know.
    #[test]
    fn a_browser_message_unknown_to_a_reader_is_ignored() {
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Watch {
                chat: Option<ChatId>,
            },
            #[serde(other)]
            Unknown,
        }
        let chat = ChatId::from_array([2; 16]);
        let frame = ToClient::BrowserFrame {
            request: 1,
            outcome: BrowserFrameOutcome::Closed {
                why: "No".to_owned(),
            },
        };
        let control = ToClient::BrowserControl {
            request: 2,
            outcome: BrowserControlOutcome::Done,
        };
        let input = ToHome::BrowserInput {
            chat,
            events: browser_inputs(),
        };
        let messages = [
            serde_json::to_value(&frame).unwrap(),
            serde_json::to_value(&control).unwrap(),
            serde_json::to_value(&input).unwrap(),
        ];
        for json in messages {
            let older = serde_json::from_value::<Older>(json).unwrap();
            assert_eq!(older, Older::Unknown);
        }

        let later = |outcome: serde_json::Value| {
            json!({
                "kind": "browser_frame",
                "request": 1,
                "outcome": outcome,
            })
        };
        let frame = later(json!({ "kind": "picture", "data": "" }));
        let frame = serde_json::from_value::<ToClient>(frame).unwrap();
        let unknown = ToClient::BrowserFrame {
            request: 1,
            outcome: BrowserFrameOutcome::Unknown,
        };
        assert_eq!(frame, unknown);
        let view = json!({
            "host": "a.example",
            "title": "A",
            "control": "shared",
            "waiting": false,
            "later": 1,
        });
        let same = later(json!({ "kind": "same", "view": view }));
        let ToClient::BrowserFrame {
            outcome: BrowserFrameOutcome::Same { view },
            ..
        } = serde_json::from_value::<ToClient>(same).unwrap()
        else {
            panic!("Not a frame");
        };
        assert_eq!(view.control, BrowserControlState::Unknown);
        let control = json!({
            "kind": "browser_control",
            "request": 2,
            "outcome": { "kind": "queued" },
        });
        let control = serde_json::from_value::<ToClient>(control).unwrap();
        let unknown = ToClient::BrowserControl {
            request: 2,
            outcome: BrowserControlOutcome::Unknown,
        };
        assert_eq!(control, unknown);

        let input = json!({
            "kind": "browser_input",
            "chat": "02".repeat(16),
            "events": [
                { "kind": "touch", "x": 1 },
                {
                    "kind": "pointer",
                    "act": "cancel",
                    "x": 1,
                    "y": 2,
                    "button": "back",
                    "clicks": 0,
                },
                {
                    "kind": "key",
                    "act": "repeat",
                    "key": "a",
                    "code": "KeyA",
                    "ctrl": false,
                    "shift": false,
                    "alt": false,
                    "meta": false,
                },
            ],
        });
        let input = serde_json::from_value::<ToHome>(input).unwrap();
        let expected = ToHome::BrowserInput {
            chat,
            events: vec![
                BrowserInput::Unknown,
                BrowserInput::Pointer {
                    act: PointerAct::Unknown,
                    x: 1,
                    y: 2,
                    button: PointerButton::Unknown,
                    clicks: 0,
                },
                BrowserInput::Key {
                    act: KeyAct::Unknown,
                    key: "a".to_owned(),
                    code: "KeyA".to_owned(),
                    ctrl: false,
                    shift: false,
                    alt: false,
                    meta: false,
                },
            ],
        };
        assert_eq!(input, expected);
    }

    /// A take of the desktop goes through a session, and a home older than
    /// the message reads it as a kind it doesn't know, which its session
    /// skips (`messages_from_the_future_are_skipped`): to it, the take was
    /// never sent.
    #[test]
    fn an_older_home_skips_a_desktop_control() {
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Watch {
                chat: Option<ChatId>,
            },
            #[serde(other)]
            Unknown,
        }
        let (mut client, mut home) = open(&mut FastRng::from_u64(1), None, 1);
        for take in [true, false] {
            let control = ToHome::DesktopControl { take };
            client.send(&control).unwrap();
            let (_, events) = pump(&mut client, &mut home).unwrap();
            assert_eq!(events, [HomeEvent::Message(control.clone())]);

            let json = serde_json::to_value(&control).unwrap();
            let older = serde_json::from_value::<Older>(json).unwrap();
            assert_eq!(older, Older::Unknown);
        }
    }

    /// A client whose auth says it sends `seen` sends it through a session,
    /// and a home older than the message reads it as a kind it doesn't
    /// know, which its session skips: to it, the mark was never sent.
    #[test]
    fn an_older_home_skips_a_seen() {
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Watch {
                chat: Option<ChatId>,
            },
            #[serde(other)]
            Unknown,
        }
        let mut rng = FastRng::from_u64(1);
        let (mut client, mut home) =
            (seeing_client(&mut rng, 1), new_home(&mut rng, None));
        let (_, events) = pump(&mut client, &mut home).unwrap();
        assert_eq!(
            events,
            [HomeEvent::Authenticated {
                device_pk: *device_key(1).public_key(),
                admitted: true,
                client: Some(app()),
                abilities: Abilities {
                    sends_seen: true,
                    ..Abilities::default()
                },
            }]
        );
        for read in [Some(seen_mark()), None] {
            let seen = ToHome::Seen { read };
            client.send(&seen).unwrap();
            let (_, events) = pump(&mut client, &mut home).unwrap();
            assert_eq!(events, [HomeEvent::Message(seen.clone())]);

            let json = serde_json::to_value(&seen).unwrap();
            let older = serde_json::from_value::<Older>(json).unwrap();
            assert_eq!(older, Older::Unknown);
        }
    }

    /// A device's edit of the account's lock, in the log of epoch 3, signed
    /// by the account key that `seed` gives.
    fn lock_edit(seed: u8, tee_only: bool) -> SignedRecord {
        let change = PrivacyChange::TeeOnly(tee_only);
        let record = Record {
            v: Record::VERSION,
            epoch: 3,
            writer: WriterId::from_array([9; 16]),
            n: 7,
            at: NOW,
            body: Body::Privacy(Privacy::V1 {
                after: None,
                change,
            }),
            device: None,
        };
        SignedRecord::sign(&account_key(seed), record)
    }

    /// A relock reaches the home as the device signed it, and a home older
    /// than the message skips it. It opens to the record's name.
    #[test]
    fn a_relock_reaches_the_home() {
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Watch {
                chat: Option<ChatId>,
            },
            #[serde(other)]
            Unknown,
        }
        let (mut client, mut home) = open(&mut FastRng::from_u64(1), None, 1);
        let record = Relock::new(&lock_edit(0, true)).unwrap();
        let relock = ToHome::Relock { record };
        client.send(&relock).unwrap();
        let (_, events) = pump(&mut client, &mut home).unwrap();
        assert_eq!(events, [HomeEvent::Message(relock.clone())]);

        let json = serde_json::to_value(&relock).unwrap();
        let older = serde_json::from_value::<Older>(json.clone()).unwrap();
        assert_eq!(older, Older::Unknown);

        let read = serde_json::from_value::<ToHome>(json).unwrap();
        assert_eq!(read, relock);
        let ToHome::Relock { record } = read else {
            panic!("Not a relock");
        };
        let name = RecordRef {
            writer: WriterId::from_array([9; 16]),
            n: 7,
        };
        assert_eq!(record.open(account_key(0).public_key(), 3), Some(name));
    }

    /// Only the account key's record, of the log's epoch, that turns the lock
    /// on is a relock.
    #[test]
    fn a_relock_is_only_the_accounts_own_lock() {
        let pk = *account_key(0).public_key();
        let signed = lock_edit(0, true);
        let Relock(bytes) = Relock::new(&signed).unwrap();
        assert_eq!(Relock(bytes.clone()).open(&pk, 2), None);
        let forged = Relock::new(&lock_edit(1, true)).unwrap();
        assert_eq!(forged.open(&pk, 3), None);

        let unlock = lock_edit(0, false);
        assert_eq!(Relock::new(&unlock), None);
        assert_eq!(Relock(unlock.to_bytes()).open(&pk, 3), None);

        let mut changed = bytes.clone();
        *changed.last_mut().unwrap() ^= 1;
        let short = bytes[..10].to_vec();
        let sig_alone = bytes[..64].to_vec();
        for bytes in [changed, short, sig_alone, Vec::new()] {
            assert_eq!(Relock(bytes).open(&pk, 3), None);
        }
    }

    /// A status with the privacy edit it acts on and the outside route reads
    /// in a device from before both as it did without them.
    #[test]
    fn an_older_device_skips_the_outside_route() {
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Status {
                computer: ComputerState,
                runs: Vec<Run>,
            },
        }
        let mut status = status();
        let ToClient::Status {
            privacy_edit,
            reaches_outside_tee,
            ..
        } = &mut status
        else {
            panic!("Not a status");
        };
        *privacy_edit = Some(RecordRef {
            writer: WriterId::from_array([9; 16]),
            n: 7,
        });
        *reaches_outside_tee = true;

        let mut json = serde_json::to_value(&status).unwrap();
        assert_eq!(
            json["privacy_edit"],
            json!({ "writer": "09".repeat(16), "n": 7 })
        );
        assert_eq!(json["reaches_outside_tee"], true);
        let read = serde_json::from_value::<ToClient>(json.clone()).unwrap();
        assert_eq!(read, status);

        let newer = serde_json::from_value::<Older>(json.clone()).unwrap();
        let fields = json.as_object_mut().unwrap();
        fields.remove("privacy_edit");
        fields.remove("reaches_outside_tee");
        assert_eq!(serde_json::from_value::<Older>(json).unwrap(), newer);
    }

    /// The largest frame, with the longest host and title, and the largest
    /// input, each fit in a message; an ask's width is clamped; and a
    /// view's host and title are cleaned within their bounds.
    #[test]
    fn browser_messages_keep_their_bounds() {
        let (mut client, mut home) = open(&mut FastRng::from_u64(1), None, 1);
        let view = BrowserViewState::new(
            Some(&"h".repeat(1000)),
            &"語".repeat(1000),
            BrowserControlState::None,
            false,
        );
        assert_eq!(
            view.host.as_ref().unwrap().chars().count(),
            BrowserViewState::MAX_HOST_CHARS
        );
        assert_eq!(
            view.title.chars().count(),
            BrowserViewState::MAX_TITLE_CHARS
        );
        let frame = ToClient::BrowserFrame {
            request: u64::MAX,
            outcome: BrowserFrameOutcome::Frame {
                seq: u64::MAX,
                data: vec![0xff; BrowserFrameOutcome::MAX_FRAME_LEN],
                width: u32::MAX,
                height: u32::MAX,
                view,
            },
        };
        home.send(&frame).unwrap();
        let (events, _) = pump(&mut client, &mut home).unwrap();
        assert_eq!(events, [ClientEvent::Message(frame)]);

        let text = BrowserInput::Text {
            text: "語".repeat(BrowserInput::MAX_TEXT_CHARS),
        };
        let input = ToHome::BrowserInput {
            chat: ChatId::from_array([2; 16]),
            events: vec![text; BrowserInput::MAX_EVENTS],
        };
        client.send(&input).unwrap();
        let (_, events) = pump(&mut client, &mut home).unwrap();
        assert_eq!(events, [HomeEvent::Message(input)]);

        let clamp = BrowserFrameOutcome::clamp_width;
        assert_eq!(clamp(0), 320);
        assert_eq!(clamp(1000), 1000);
        assert_eq!(clamp(u32::MAX), 1600);
        let view = BrowserViewState::new(
            Some(" a\u{202E}.example "),
            "\n",
            BrowserControlState::Mine,
            true,
        );
        assert_eq!(view.host.as_deref(), Some("a.example"));
        assert_eq!(view.title, "");
    }

    /// A file of [`MAX_FILE_LEN`] bytes, at a long path, fits in a message.
    #[test]
    fn the_largest_file_fits_in_a_message() {
        let file = ToClient::File {
            request: u64::MAX,
            outcome: FileOutcome::Read {
                path: "a".repeat(4096),
                size: MAX_FILE_LEN,
                data: vec![0xff; MAX_FILE_LEN as usize],
            },
        };
        let (mut client, mut home) = open(&mut FastRng::from_u64(1), None, 1);
        home.send(&file).unwrap();
        let (events, _) = pump(&mut client, &mut home).unwrap();
        assert_eq!(events, [ClientEvent::Message(file)]);
    }

    /// A range and a piece of [`MAX_FILE_CHUNK_LEN`] bytes, at a long path,
    /// each fit in a message, in no more pieces than the relay queues.
    #[test]
    fn the_largest_piece_fits_in_a_message() {
        let data = vec![0xff; MAX_FILE_CHUNK_LEN as usize];
        let range = ToClient::FileRange {
            request: u64::MAX,
            outcome: FileRangeOutcome::Read {
                offset: u64::MAX,
                size: u64::MAX,
                data: data.clone(),
            },
        };
        let piece = ToHome::WriteFile {
            request: u64::MAX,
            path: "a".repeat(4096),
            upload: UploadId::from_array([0xff; 16]),
            offset: u64::MAX,
            data,
            last: false,
            replace: false,
            base: Some(FileHash::from_array([0xff; 32])),
        };
        let (mut client, mut home) = open(&mut FastRng::from_u64(1), None, 1);
        // The relay's queue for a home, and for a client.
        const RELAY_QUEUE: usize = 64;

        home.send(&range).unwrap();
        let pieces = home.outgoing();
        assert!(pieces.len() < RELAY_QUEUE, "{}", pieces.len());
        let events = pieces
            .iter()
            .filter_map(|piece| client.recv(piece).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(events, [ClientEvent::Message(range)]);

        client.send(&piece).unwrap();
        let pieces = client.outgoing();
        assert!(pieces.len() < RELAY_QUEUE, "{}", pieces.len());
        let events = pieces
            .iter()
            .filter_map(|piece| home.recv(piece).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(events, [HomeEvent::Message(piece)]);
    }

    /// An older home says its providers alone, which reads as no grants
    /// said; a newer client is then shown its mail and calendar alone.
    #[test]
    fn an_older_homes_connections_read() {
        let older = r#"{"state":"ready","providers":["google","microsoft"]}"#;
        let older = serde_json::from_str::<ConnectionsState>(older).unwrap();
        let providers =
            vec![ConnectionProvider::Google, ConnectionProvider::Microsoft];
        let expected = ConnectionsState::Ready {
            providers,
            connectable: Vec::new(),
            listed: None,
            another_connector: false,
        };
        assert_eq!(older, expected);

        // A target of a later kind reads as one this version doesn't know.
        let later = r#"{"kind":"pasted","token":"x"}"#;
        let later = serde_json::from_str::<ConnectorTarget>(later).unwrap();
        assert_eq!(later, ConnectorTarget::Unknown);
    }

    #[test]
    fn an_older_home_reads_another_connector_as_unknown() {
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Listed {
                key: String,
            },
            Address {
                url: String,
                name: Option<String>,
            },
            Again {
                connector: ConnectorId,
            },
            #[serde(other)]
            Unknown,
        }

        let target = ConnectorTarget::Another {
            connector: ConnectorId::from_array([8; 16]),
            name: "HEY work".to_owned(),
        };
        let json = serde_json::to_value(target).unwrap();
        assert_eq!(
            serde_json::from_value::<Older>(json).unwrap(),
            Older::Unknown
        );
    }

    /// A client older than `connect_begun` reads it as a kind it doesn't
    /// know, which it ignores: to it, the home says nothing of a flow
    /// before its link or its end, as before.
    #[test]
    fn an_older_client_ignores_a_connect_begun() {
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            ConnectEnded {
                flow: ConnectFlowId,
            },
            #[serde(other)]
            Unknown,
        }
        let flow = ConnectFlowId::from_array([7; 16]);
        let begun = ToClient::ConnectBegun { flow };
        let begun = serde_json::to_value(&begun).unwrap();
        let older = serde_json::from_value::<Older>(begun).unwrap();
        assert_eq!(older, Older::Unknown);
    }

    /// A `connect_open`'s `Debug` shows no part of its link.
    #[test]
    fn a_connect_link_is_not_in_debug() {
        let url = "https://accounts.google.com/o/oauth2/v2/auth?state=5ec2e7";
        let open = ToClient::ConnectOpen {
            flow: ConnectFlowId::from_array([7; 16]),
            url: ConnectUrl::new(url.to_owned()),
            expires_at: 1_700_000_600,
        };
        let debug = format!("{open:?}");
        assert!(!debug.contains("5ec2e7"), "{debug}");
        assert!(!debug.contains("accounts.google.com"), "{debug}");
    }

    /// A `put_secret`'s `Debug` shows no part of its value.
    #[test]
    fn a_secrets_value_is_not_in_debug() {
        let put = ToHome::PutSecret {
            request: 4,
            name: "stripe-key".to_owned(),
            value: SecretValue::new("sk_test_0123".to_owned()),
            uses: vec![SecretUse::Program],
            sites: Vec::new(),
        };
        let debug = format!("{put:?}");
        assert!(!debug.contains("sk_test"), "{debug}");
        assert!(debug.contains("stripe-key"), "{debug}");
    }

    /// A `browser_input`'s `Debug` shows the events' kinds and a text's
    /// length, none of the person's points, keys or text; a frame's shows
    /// the count of its bytes, not the bytes.
    #[test]
    fn browser_input_and_pictures_are_not_in_debug() {
        let events = vec![
            BrowserInput::Pointer {
                act: PointerAct::Down,
                x: 4321,
                y: 8765,
                button: PointerButton::Left,
                clicks: 1,
            },
            BrowserInput::Wheel {
                x: 4321,
                y: 8765,
                dx: 0,
                dy: 9753,
            },
            BrowserInput::Key {
                act: KeyAct::Down,
                key: "\u{416}".to_owned(),
                code: "KeyQ".to_owned(),
                ctrl: false,
                shift: false,
                alt: false,
                meta: false,
            },
            BrowserInput::Text {
                text: "hunter2".to_owned(),
            },
        ];
        let input = ToHome::BrowserInput {
            chat: ChatId::from_array([2; 16]),
            events,
        };
        let debug = format!("{input:?}");
        for told in ["4321", "8765", "9753", "\u{416}", "KeyQ", "hunter2"] {
            assert!(!debug.contains(told), "{debug}");
        }
        assert!(debug.contains("Text { chars: 7, .. }"), "{debug}");

        let view =
            BrowserViewState::new(None, "", BrowserControlState::None, false);
        let frame = ToClient::BrowserFrame {
            request: 1,
            outcome: BrowserFrameOutcome::Frame {
                seq: 2,
                data: vec![0xde, 0xad, 0xbe, 0xef],
                width: 800,
                height: 600,
                view,
            },
        };
        let debug = format!("{frame:?}");
        assert!(!debug.contains("222, 173, 190, 239"), "{debug}");
        assert!(debug.contains("bytes: 4"), "{debug}");
    }

    /// Pins the handshake: its two messages and its hash, for ephemeral keys
    /// of all 1s (client) and 2s (home). Recomputed independently with
    /// Python's `noiseprotocol`.
    #[test]
    fn handshake_snapshot() {
        let psk = psk(0, &home_id());
        let mut client = noise::handshake(
            &mut FixedRng(vec![1; 32]),
            &psk,
            &home_id(),
            Role::Client,
        );
        let mut home = noise::handshake(
            &mut FixedRng(vec![2; 32]),
            &psk,
            &home_id(),
            Role::Home,
        );
        let mut first = vec![0u8; noise::HANDSHAKE_LEN];
        client.write_message(&[], &mut first).unwrap();
        home.read_message(&first, &mut [0u8; 64]).unwrap();
        let mut second = vec![0u8; noise::HANDSHAKE_LEN];
        home.write_message(&[], &mut second).unwrap();
        client.read_message(&second, &mut [0u8; 64]).unwrap();
        assert_eq!(client.get_handshake_hash(), home.get_handshake_hash());

        assert_eq!(
            hex::encode(&first),
            "a4e09292b651c278b9772c569f5fa9bb13d906b46ab68c9df9dc2b4409f8a209\
             a4d352042940278442a0f36105b02e25",
        );
        assert_eq!(
            hex::encode(&second),
            "ce8d3ad1ccb633ec7b70c17814a5c76ecd029685050d344745ba05870e587d59\
             34b888a6439570359005b431691b0775",
        );
        assert_eq!(
            hex::encode(client.get_handshake_hash()),
            "af72a5c20590f263c2d78655a9d04628d9c63f2bf38ab3159aae3cc09accb06e",
        );
    }

    /// Pins a pairing's confirmations, which every client computes.
    /// Recomputed independently with Python's `hmac`.
    #[test]
    fn confirmation_snapshot() {
        let confirmer = Confirmer::new(
            &Secret::new([7; 32]),
            &ed25519::PublicKey::new([8; 32]),
            &[9; 32],
        );
        assert_eq!(
            hex::encode(&confirmer.confirm(Role::Home)),
            "22803e4942b7e1736b29b90d35f539ea4f45ee2e02a1ea511a01741322385a4b",
        );
        assert_eq!(
            hex::encode(&confirmer.confirm(Role::Client)),
            "704432258c32d0515408c0fde9e780e418a2eeb5a3557723ce0e8ccd64cca815",
        );
    }
}
