//! The log: one append-only log per account, which the server keeps as
//! ciphertext and numbers from 1 with no gaps. Devices and homes append
//! [`Record`]s to it, each sealed under the log key, and each keeps a
//! replica.
//!
//! Devices write *requests* (send this, rewind to there, fork here), the
//! account's homes and settings, and how far their users saw each chat. A
//! chat's home alone writes the chat: its nodes, its head, its title, model
//! and effort, whether it is a bot, and what its model calls used that no
//! node keeps. A home takes the requests addressed to it in the log's order
//! and answers each exactly once, with a record whose `re` names the request.
//! A request with no answer after it is pending, and is how a home that just
//! woke finds its work:
//!
//! - A turn's requests (`new_chat`, `send`, `edit`, `regenerate`) are answered
//!   by an `ack` when the turn ends. Until then the chat is running.
//! - `set_head` is answered by a `head` record, `fork`, `rename` and
//!   `set_model` by a `chat` record, `routine` by a `routine` record,
//!   `disconnect` by a `connection` record that says it is disconnected, and
//!   `approve` by an approval node.
//! - Any request may be answered by an `ack` that refuses it, as its home
//!   refuses one of a kind it doesn't know.
//!
//! The latest record wins, except for immutable nodes and edits that
//! depend on earlier records, such as [privacy preferences](Privacy).
//! A chat grows only at its head. Each node is a child of the head and
//! becomes the head. A `head` record moves the head elsewhere.
//! [`model`] reads the log into what it says.
//!
//! Each record is signed by its writer ([`SignedRecord`]): a device with the
//! account key, and a home with its [`HomeKey`](crate::keys::HomeKey). So
//! whoever holds the agent secret but not the account key, as a host does,
//! can write as the cloud home and as nobody else. A device signs its
//! records with its own key as well ([`DeviceSig`]), so that a machine home
//! knows which device asks: it takes requests only from devices paired with
//! it. No reader drops or rejects a record for that signature.
//!
//! The log has an *epoch*: 0 at sign-up, and one more each time the
//! account's data is reset. A record names the epoch it was written in,
//! under its writer's signature, and a reader of another epoch drops it. A
//! replica keeps its epoch, which an empty one takes from its first read.
//!
//! A device erases a deleted chat's content by replacing each of its
//! records in the server's log with a *husk*, the record emptied, and
//! appending a `purge` record that names them ([`erase`]).

use std::{collections::BTreeMap, fmt, ops::Deref, str};

use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    ids::{DataDiskId, InstanceId},
    measure::Sha256Digest,
};
use lexe_crypto::ed25519;
use lexe_serde::hexstr_or_bytes;
use lexe_sha256::sha256;
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, IgnoredAny},
};
use serde_json::{Map, Value};
use serde_with::{DisplayFromStr, serde_as};

use crate::{
    api::HomeConfig,
    enclave::PrivacyLevel,
    ghost::Ghost,
    ids::{
        BlobHash, ChatId, ConnectionId, ConnectorId, Effort, HomeId, ModelId,
        NodeId, RoutineId, WriterId,
    },
    share::{ShareId, ShareRecord},
    text,
};

pub mod erase;
pub mod model;
#[cfg(any(test, feature = "test-utils"))]
pub mod samples;

/// What a reader of this build can read of the log, and how it lays out its
/// replica, which is a cache of the server's log stamped with this. A reader
/// that finds another stamp reads the log again from the start. A release
/// raises it when either changes.
///
/// compat: A rebuild starts only from the old replica read whole, so a build
/// that can't read a newer build's layout fails every unlock until it is
/// updated, and a release that changes the layout can't be rolled back. Ship
/// such a change alone, a release ahead of any that might be rolled back, or
/// first teach the older build's reader the new layout.
pub const REPLICA_VERSION: u32 = 1;

/// The most bytes of a home's memory: of its entries' texts and of the
/// lines that wait, together. A writer that checks writes nothing that
/// would pass it. A reader checks no sum, as its rules read no text, and
/// cuts each text, a [`Memory`]'s or an entry's, to this, at a character's
/// edge.
pub const MAX_MEMORY_LEN: usize = 8_000;

/// The most bytes of a time zone that a home takes, from a request or the
/// [`About`] record. IANA's longest name has 32.
pub const MAX_ZONE_LEN: usize = 64;

/// The most bytes of a first chat's opening that a home quotes to its agent:
/// a longer one is cut to this, at a character's edge.
pub const MAX_OPENING_LEN: usize = 2_000;

/// A record's plaintext, as JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// [`Record::VERSION`].
    pub v: u8,
    /// The log's epoch, which its writer's replica holds.
    pub epoch: u32,
    pub writer: WriterId,
    /// The writer's count of its records, from 0 with no gaps, so a reader
    /// who sees it skip knows records are missing.
    pub n: u64,
    /// Unix milliseconds, by the writer's clock.
    pub at: u64,
    pub body: Body,
    /// The device's own signature, in a record that a device wrote.
    ///
    /// Last, whatever the order of the others: it covers all before it, and
    /// is found at the JSON's end. So it is read from there, by
    /// `SignedRecord::parse`, and never by `Deserialize`, which would fail
    /// the whole record for a malformed or repeated field that releases from
    /// before it ignore.
    // compat: Absent from what devices wrote before they signed.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceSig>,
}

/// A device's own signature in a record it wrote. The account key, which
/// signs the whole record, is every signed-in device's, and a `writer` is an
/// id that any of them may use, so only this tells which device wrote it.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DeviceSig {
    /// The key the device signs with, which a home it pairs with keeps.
    pub pk: ed25519::PublicKey,
    /// Over the record's JSON without this field. Hex.
    #[serde_as(as = "DisplayFromStr")]
    pub sig: ed25519::Signature,
}

/// A record as its writer signed it: the signature, the JSON it covers,
/// byte for byte, and the record parsed from that JSON. Opening a sealed
/// record yields one whose signature is not yet checked, since which key
/// must have signed it depends on the log before it. So it shows nothing of
/// the record: [`model::Model::apply`] checks it and hands the record back.
#[derive(Clone, PartialEq)]
pub struct SignedRecord {
    sig: ed25519::Signature,
    json: Vec<u8>,
    record: Record,
}

impl fmt::Debug for SignedRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignedRecord")
            .field("record", &self.record)
            .finish_non_exhaustive()
    }
}

/// Names a record: its writer, and the writer's count at it. A record's
/// `re` names the request it answers.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct RecordRef {
    pub writer: WriterId,
    pub n: u64,
}

/// What a record says, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Body {
    /// From a device: a home of the account, or its retirement. The latest
    /// for a home id wins, but for its key, which never changes.
    Home(Home),
    /// From a device: the account's preferences. The latest wins.
    Settings(Settings),
    /// From a device; or from a home, of itself only, for its local CLI or
    /// to run or try one of its routines: something for `home` to do.
    /// Readers route, cancel and answer it by `home` and `chat` alone, so
    /// they handle a kind they don't know as any other.
    Request {
        /// The home that must answer it.
        home: HomeId,
        /// The chat it is about, which is `home`'s: `None` for a request
        /// about no chat, or one that creates its chat.
        chat: Option<ChatId>,
        request: Request,
        /// Set by a home that runs one of its routines: which occurrence.
        run: Option<RoutineRun>,
        /// Set by a home that tries one of its routines by hand: the
        /// routine. A try goes as a run of the routine does and is none:
        /// the routine needn't be enabled, and its last run stays. Read only
        /// in a home's request without `run`.
        // compat: Requests from before tries lack it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trial: Option<RoutineId>,
    },
    /// From a device: a chat's tombstone. It hides the chat and cancels its
    /// pending requests.
    Delete { chat: ChatId },
    /// From a device: its user saw `chat` as of `seen`, the sequence number
    /// of the newest of the chat's records the device held then, below the
    /// `read`'s own. Readers keep the largest `seen` of each chat, so a
    /// `read` written late changes nothing. It holds no content, so it is
    /// never erased: a husk of it, a kind that older readers don't know,
    /// would be dropped by them ([`erase`]).
    Read { chat: ChatId, seen: u64 },
    /// From the chat's home: creates the chat or changes its title, model
    /// or effort. The latest wins, but a chat's home never changes, and its
    /// level is the least private that any of its records names.
    Chat {
        chat: ChatId,
        home: HomeId,
        title: String,
        /// The model the chat runs on, which its home records at its first
        /// turn and only `set_model` changes. Until then `None`, and the chat
        /// follows the account's default.
        model: Option<ModelId>,
        /// The effort the chat's turns ask the model for; `None` for the
        /// model's own default. Each record replaces it.
        // compat: Chats recorded before efforts have none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<Effort>,
        /// Who can read the chat. Its home records the level by where the
        /// chat's first turn goes: in the chat's first record, or, for a
        /// chat made without a turn, in the record its first turn writes.
        /// Each record after copies the level.
        // compat: Chats recorded before levels have none, and a record
        // without one changes nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        level: Option<PrivacyLevel>,
        re: Option<RecordRef>,
    },
    /// From the chat's home: a node of the chat's tree, a child of the
    /// chat's head, which it becomes. Immutable.
    Node(Node),
    /// From the chat's home: moves the head, as for a rewind, a fork's
    /// start, or the step back before an edit's or a regeneration's
    /// sibling.
    Head {
        chat: ChatId,
        /// `None` for an empty chat.
        head: Option<NodeId>,
        re: Option<RecordRef>,
    },
    /// From the chat's home: what a model call for the chat used that no
    /// node keeps, such as a summary's, a title's or a prefill of the
    /// provider's cache. It counts in the request whose nodes hold `node`, a
    /// node of `chat`, and `model` is the id the call asked for. The record
    /// holds no content, so erasing the chat keeps it.
    Usage {
        chat: ChatId,
        node: NodeId,
        model: ModelId,
        usage: Usage,
    },
    /// From the chat's home: that `chat` is a bot, drawn as `ghost`, or with
    /// `None` a chat again. The latest for a chat wins. The record holds no
    /// content, so erasing the chat keeps it.
    Bot {
        chat: ChatId,
        ghost: Option<Ghost>,
        /// Whether the person pinned the bot, to show it first. Ignored with
        /// no ghost.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pin: bool,
    },
    /// From a device: the account's pinned bots in the person's order, first
    /// to last. The latest wins. Readers keep the bots it names that are
    /// pinned as of the record, each once. A bot pinned later in the log is
    /// not in the order, even one the record names whose pin was still on
    /// its way to its home, and comes after the bots the order names. It
    /// holds no content, so it is never erased.
    BotOrder { bots: Vec<ChatId> },
    /// From a home: ends a turn whose request it names, or answers or
    /// refuses any other request.
    Ack {
        re: RecordRef,
        outcome: Outcome,
        /// Whether the turn it ends stopped at the model's limit on output
        /// tokens, so that what the turn shows is cut off.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cut: bool,
    },
    /// From the routine's home: a routine as it is now. The latest for an
    /// id wins.
    Routine {
        routine: Routine,
        re: Option<RecordRef>,
    },
    /// From a home: the opening prompt and tool declarations a new chat on
    /// it starts from, written whenever they change. The latest wins.
    Prompt(Prompt),
    /// From a device, or from the memory's home: what the agent keeps on
    /// that home about the user, which a new chat there starts with, as one
    /// text. The latest for a home wins, and replaces the home's entries
    /// ([`Self::MemoryEntry`]): each until then is gone. Each line of the
    /// text that isn't blank is a *line* of the memory, which *waits* until
    /// an `add` enters it.
    Memory(Memory),
    /// From a device or any home: what the user set about themselves,
    /// which every home's agent goes by. The latest wins.
    About(About),
    /// From the connection's home: a connection as it is now. The latest
    /// for an id wins, and a disconnected one is final.
    Connection {
        connection: Connection,
        re: Option<RecordRef>,
    },
    /// From the connector's home: a connector as it is now. The latest for
    /// an id wins, and a removed one is final.
    Connector {
        connector: Connector,
        re: Option<RecordRef>,
    },
    /// From a device: the tools of a home's connector that run without
    /// asking. The latest for a home and connector wins.
    ToolAllow(ToolAllow),
    /// From a device: what a key host of lexe.cloud's key service signed it
    /// holds of the cloud home's host secret, which lets lexe.cloud wake the
    /// cloud home with nobody present. The latest for a key host wins.
    Deposit(Deposit),
    /// From the secret's home: a secret of the user's that it keeps, as it
    /// is now, written once its vault holds the value. The latest for a home
    /// and a name wins.
    Secret(UserSecret),
    /// From a device, in place of a record it erased, as a *husk*: the
    /// record's `v`, `epoch`, `writer`, `n` and `at`, and its body emptied,
    /// signed with the account key whoever the writer is. A reader reads it
    /// as the record it stands for, if it holds ([`erase`]).
    Purged {
        /// The list of fields `was` has emptied, which this release writes
        /// as [`HUSK_VERSION`](erase::HUSK_VERSION).
        v: u8,
        /// The sequence number it stands at.
        seq: u64,
        /// The SHA-256 of the ciphertext it replaced. Hex.
        #[serde(with = "hexstr_or_bytes")]
        hash: [u8; 32],
        /// The record's body, emptied.
        was: Box<Body>,
    },
    /// From a device, appended with the husks it names: what it erased. It
    /// empties what a reader holds of them.
    Purge {
        /// The husks' sequence numbers, below its own, as runs of
        /// `(first, count)`, ascending and apart.
        seqs: Vec<(u64, u64)>,
        /// The files erased with them.
        blobs: Vec<BlobHash>,
    },
    /// A device's change to one account privacy preference.
    // compat: Append before Unknown. A buffered Purged.was may refer
    // to an older kind by its index.
    #[serde(deserialize_with = "Privacy::read")]
    Privacy(Privacy),
    /// From a device, or from the memory's home: one change of an entry of
    /// that home's memory ([`EntryOp`]). An entry is a text with an id,
    /// when it was recorded and when it last came up, and the two times
    /// are its records' `at`: no record holds a date.
    MemoryEntry { home: HomeId, op: EntryOp },
    /// A published copy, written by its creator home.
    Share(ShareRecord),
    /// A copy the creator home revoked.
    ShareStopped {
        home: HomeId,
        id: ShareId,
        revision: u64,
    },
    /// A kind this version doesn't know, such as a later version's.
    /// `checkpoint`, for a home's digest of the log so far, is reserved.
    /// Readers count it and otherwise skip it.
    #[serde(other)]
    Unknown,
}

/// A copy of the cloud home's host secret with lexe.cloud's key service,
/// as the key host that holds it signed it: never the secret.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Deposit {
    pub key_host: KeyHost,
    /// What it holds; `None` once withdrawn, or dropped as its hostd
    /// restarted.
    pub held: Option<HeldDeposit>,
}

/// A key host of lexe.cloud's key service, as a device pins it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct KeyHost {
    /// Its attested certificate's key, an uncompressed P-256 point, new at
    /// every start of its hostd, so that it names the process that holds
    /// the deposit.
    #[serde(with = "hexstr_or_bytes")]
    pub cert_key: Vec<u8>,
    /// Its VM, by the SHA-256 of its AK certificate, if its evidence names
    /// one.
    pub vm: Option<Sha256Digest>,
}

/// A deposit as its key host holds it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HeldDeposit {
    /// The desktop it may be released for.
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    /// The SHA-256 of the `lexe-bot` service's config as it was deposited,
    /// the JSON that a release starts `lexebot` with, so that a device can
    /// tell a deposit of another config than it provisions with. Not
    /// secret.
    pub config_digest: Sha256Digest,
    /// That config's [`config_version`](HomeConfig::config_version): a
    /// device leaves a deposit of a higher version than its build's alone.
    // compat: Records from before versions lack it, and are 0, which
    // serializes as before it existed.
    #[serde(default, skip_serializing_if = "HomeConfig::unversioned")]
    pub config_version: u32,
    /// When the key host took it, in unix seconds as lexe.cloud gives it.
    /// The log's other times are in milliseconds.
    #[serde(rename = "deposited_at")]
    pub deposited_at_secs: u64,
    /// When the key host drops it, unreleased, in unix seconds.
    #[serde(rename = "expires_at")]
    pub expires_at_secs: u64,
}

/// A home: one `lexebot`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub home: HomeId,
    /// `home_kind` because the body's own tag is `kind`.
    pub home_kind: Lossless<HomeKind>,
    /// Shown to the user, e.g. "Cloud" or "Max's MacBook".
    pub name: String,
    /// The home's key ([`HomeKey`](crate::keys::HomeKey)), which signs its
    /// records.
    pub pk: ed25519::PublicKey,
    /// Retiring a home is final. It cancels the home's pending requests,
    /// and its later records, and requests to it, are rejected.
    pub retired: bool,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// Where a home runs.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HomeKind {
    /// The account's lexe.cloud desktop.
    Cloud,
    /// The user's own machine.
    Machine,
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// Account-wide preferences.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// The model a chat starts on unless its request names another; `None`
    /// for the provider's default.
    pub model: Option<ModelId>,
    /// Whether `model` stays as it is when the user picks another model for
    /// a new chat. While `false`, a client writes that pick as `model`, so
    /// that a new chat starts on the model last picked for one.
    // compat: An older device's settings lack it, and are `false`, which
    // serializes as before it existed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub model_fixed: bool,
    /// The effort a chat starts with unless its request names one; `None`
    /// for the model's default.
    // compat: An older device's settings lack it, and are `None`, which
    // serializes as before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    /// Whether `effort` stays as it is when the user picks another effort
    /// for a new chat. While `false`, a client writes that pick as `effort`,
    /// so that a new chat starts with the effort last picked for one. A home
    /// doesn't read it.
    // compat: An older device's settings lack it, and are `false`, which
    // serializes as before it existed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub effort_fixed: bool,
    pub mode: Lossless<Mode>,
    // compat: An older device's settings lack it, and are `ask`, which
    // serializes as before it existed.
    #[serde(default, skip_serializing_if = "Lossless::is_default")]
    pub send: Lossless<SendMode>,
    /// An older home or app requires it, and runs no routine while it is
    /// `false`, so it is always written `true`, and read by nothing.
    pub unattended: bool,
    /// Without one, the agent may not pay.
    pub wallet_budget: Option<Lossless<WalletBudget>>,
    /// Whether a home's memory goes into its new chats, and its agent may
    /// change it.
    // compat: An older device's settings lack it, and are on, which
    // serializes as before it existed.
    #[serde(
        default = "Settings::memory_default",
        skip_serializing_if = "Settings::is_memory_default"
    )]
    pub memory: bool,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// A device's privacy edit, independent of [`Settings`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "version", rename_all = "snake_case", deny_unknown_fields)]
pub enum Privacy {
    V1 {
        /// The last effective edit the device read in the log. Only the
        /// first edit starts at an explicit null. A missing field is invalid.
        #[serde(deserialize_with = "Deserialize::deserialize")]
        after: Option<PrivacyRevision>,
        change: PrivacyChange,
    },
    /// An unsupported or malformed edit restores the safe defaults.
    Unknown,
}

impl Privacy {
    /// [`Body`] already buffered the tagged object. Keep a bad policy in
    /// the fold so it closes access even after a valid unlock.
    fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(read_privacy_field::<Self, 3>(d).unwrap_or(Self::Unknown))
    }
}

/// Require the exact shape, including explicit nulls. Buffered tags
/// also accept ordinals, structs accept arrays and RecordRef ignores
/// extras. Check duplicate keys before building a JSON value.
fn read_privacy_field<
    'de,
    T: de::DeserializeOwned + Serialize,
    const WIDTH: usize,
>(
    d: impl Deserializer<'de>,
) -> Option<T> {
    let value = d.deserialize_any(PrivacyField::<WIDTH>(3)).ok()?;
    let parsed = T::deserialize(&value).ok()?;
    (serde_json::to_value(&parsed).ok()? == value).then_some(parsed)
}

/// Remaining object depth, down to a revision's record reference.
struct PrivacyField<const WIDTH: usize>(u8);

impl<'de, const WIDTH: usize> de::DeserializeSeed<'de> for PrivacyField<WIDTH> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(
        self,
        d: D,
    ) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de, const WIDTH: usize> de::Visitor<'de> for PrivacyField<WIDTH> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a privacy field")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_map<M: de::MapAccess<'de>>(
        self,
        mut map: M,
    ) -> Result<Value, M::Error> {
        let Some(depth) = self.0.checked_sub(1) else {
            return Err(de::Error::custom("privacy object too deep"));
        };
        let mut fields = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if fields.len() == WIDTH || fields.contains_key(&key) {
                return Err(de::Error::custom(
                    "extra or repeated privacy field",
                ));
            }
            fields.insert(key, map.next_value_seed(Self(depth))?);
        }
        Ok(Value::Object(fields))
    }
}

/// A confirmed edit. A queued record has a name but no position yet.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrivacyRevision {
    pub seq: u64,
    pub record: RecordRef,
}

/// One preference at a time, so changing a default never renews consent.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyChange {
    TeeOnly(bool),
    NonTeeMemory(bool),
    WarnOnSwitch(bool),
    UnlockedModel(ModelChoice),
}

/// A remembered new-chat choice, independent of plan eligibility.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelChoice {
    #[default]
    Unset,
    LastUsed(ModelId),
    Fixed(ModelId),
}

/// Which tool calls wait for the user's approval.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Calls that change something wait.
    Ask,
    /// Calls run without asking, but for those that reach other people
    /// while [`SendMode`] is `ask`, and those that run a program on a
    /// machine whose sandbox is off. The default: an account's mode until
    /// its first `settings` record.
    #[default]
    Auto,
    /// A mode this version doesn't know, which it reads as `ask`.
    #[serde(other)]
    Unknown,
}

/// Whether the agent's calls that reach other people wait for the user's
/// signed approval: a mail it sends, and an event's change that its other
/// attendees or its organizer hear of.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendMode {
    /// They wait, in every mode. The default.
    #[default]
    Ask,
    /// They go ahead without asking in a turn that asks nothing else: in
    /// `auto` mode, or in the run of a routine with `auto`.
    Auto,
    /// A value this version doesn't know, which it reads as `ask`.
    #[serde(other)]
    Unknown,
}

/// What the agent may spend from the wallet without asking.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct WalletBudget {
    pub per_day_sat: u64,
}

/// A node of a chat's tree: a message, a tool call or its result, or
/// something that stands for what precedes it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    /// The chat it was written for. A fork's nodes descend from another
    /// chat's, which are shared and not copied.
    pub chat: ChatId,
    /// The chat's head when it was written; `None` for a root.
    pub parent: Option<NodeId>,
    /// Unix milliseconds.
    pub at: u64,
    /// The `approve` request an approval node answers. No other node
    /// answers a request.
    pub re: Option<RecordRef>,
    pub payload: Payload,
    /// The harness's own entry for this node, as JSON text kept byte for
    /// byte, for exact replay.
    pub harness: Option<String>,
}

/// What a node holds, tagged by its `kind`.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Payload {
    User {
        text: String,
        attachments: Vec<BlobRef>,
        /// The writer of the request in `from`; without one, the home.
        author: WriterId,
        /// The request that made it, which a device ties its own copy of
        /// the message to. Not an answer.
        from: Option<RecordRef>,
        /// The sender's IANA time zone as they sent it, if the home took
        /// the one their request gave.
        // compat: Messages from before zones lack it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tz: Option<String>,
    },
    Assistant {
        text: String,
        reasoning: Option<String>,
        model: ModelId,
        usage: Option<Usage>,
    },
    ToolCall {
        /// The provider's id for the call, which its result names.
        call: String,
        name: String,
        /// The call's arguments, as JSON text kept byte for byte, which an
        /// approval's signature covers.
        input: String,
        /// Set if the call waits for an approval node.
        gate: Option<Gate>,
        /// Why it waits, besides the mode, if the tool says.
        // compat: Calls from before reasons lack it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<GateReason>,
        /// What the call will do, in plain words for the user who is
        /// asked, as its tool wrote it when the call was planned.
        // compat: Calls from before previews lack it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview: Option<String>,
    },
    /// The user's answer to the gated tool call `call`, its parent.
    Approval {
        call: NodeId,
        allow: bool,
        /// The `approve` request's, for a signed approval. Hex.
        #[serde_as(as = "Option<DisplayFromStr>")]
        sig: Option<ed25519::Signature>,
    },
    ToolResult {
        call: String,
        output: Vec<Part>,
        is_error: bool,
    },
    /// Compaction: stands for everything before it on the path.
    Summary { text: String },
    /// Something that can't be taken back, such as a message sent or a
    /// payment made. Rewinding or forking past it says so.
    Effect { what: String, detail: Value },
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What a tool call waits for before it runs.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gate {
    /// An `approve` request.
    Approval,
    /// An `approve` request signed by the account key, as for a payment
    /// ([`Request::approval_message`]).
    SignedApproval,
    /// A gate this version doesn't know, which no approval opens.
    #[serde(other)]
    Unknown,
}

/// Why a tool call waits for an approval, besides the mode.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateReason {
    /// The chat had read text a stranger wrote, such as mail, and the call
    /// ran a program or scheduled a run. Read in older nodes, and no longer
    /// written.
    Exposed,
    /// The call runs a program on a machine whose sandbox is off.
    Unsandboxed,
    /// The call asks the user to share a folder of their machine, which
    /// only they can, on the machine itself.
    Share,
    /// As [`Self::Share`], for a folder that holds keys or logins.
    ShareGuarded,
    /// The call pays: a press that charges the user or commits them to
    /// pay, such as the one that places an order, which asks in every mode
    /// for a signed approval.
    Pays,
    /// A reason this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// The most files a message carries. A device attaches no more, and a home
/// refuses a message of more.
pub const MAX_ATTACHMENTS: usize = 10;

/// Why a message of more than [`MAX_ATTACHMENTS`] files is refused, in the
/// user's words.
pub fn too_many_files() -> String {
    format!("A message can carry {MAX_ATTACHMENTS} files at most.")
}

/// A sealed blob a node or request refers to.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct BlobRef {
    pub hash: BlobHash,
    /// The file's name, if it had one.
    pub name: Option<String>,
    /// e.g. `image/png`.
    pub media_type: String,
    /// The plaintext's length in bytes.
    pub size: u64,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// A model's token counts for one response.
#[derive(
    Copy,
    Clone,
    Debug,
    Default,
    Eq,
    PartialEq,
    Hash,
    Serialize,
    Deserialize
)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Of the input, those read from the provider's cache.
    pub cached_tokens: u64,
}

impl Usage {
    /// Each count summed, saturating.
    pub fn saturating_add(self, other: Self) -> Self {
        Self {
            input_tokens: self.input_tokens.saturating_add(other.input_tokens),
            output_tokens: self
                .output_tokens
                .saturating_add(other.output_tokens),
            cached_tokens: self
                .cached_tokens
                .saturating_add(other.cached_tokens),
        }
    }
}

/// A piece of a tool's output, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Part {
    Text {
        text: String,
    },
    /// A file, such as a screenshot.
    Blob {
        blob: BlobRef,
    },
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// How a request ended, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    Done,
    /// A turn that `stop` interrupted.
    Stopped,
    /// A turn that failed, or a request refused, with why, for the user.
    Failed {
        message: String,
    },
    /// A turn the model provider refused, as the account has no credit left.
    NoCredit,
    /// A turn stopped before its next model call, as the model had responded
    /// `steps` times since the user's last message, the most a turn takes.
    /// What it did stays on the path, and the next message goes on from it.
    Steps {
        steps: u32,
    },
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// Something for a home to do, tagged by its `kind`. Its record names the
/// home and the chat it is about.
#[serde_as]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Request {
    /// Starts chat `chat` with a first message, and a turn. The device
    /// draws `chat`.
    NewChat {
        chat: ChatId,
        text: String,
        attachments: Vec<BlobRef>,
        /// `None` for the account's default.
        model: Option<ModelId>,
        /// The effort the chat's turns ask the model for. `None` is the
        /// model's default if `names_effort` is set, and the account's
        /// setting otherwise.
        // compat: Requests from before efforts lack it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<Effort>,
        /// Whether `effort` is the chat's effort as given, so that `None`
        /// asks for the model's default whatever the account's setting is.
        // compat: Requests from before the mark lack it. An older home
        // reads a marked `None` as the account's setting.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        names_effort: bool,
        /// The device's IANA time zone as the message was sent, if it
        /// knew it.
        // compat: Requests from before zones lack it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tz: Option<String>,
        /// The opening that the device drew above an account's first chat,
        /// which the home quotes to its agent; `None` for any other chat.
        // compat: Requests from before first chats lack it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opening: Option<String>,
        /// The chat's words may go to a model outside a TEE
        /// ([`outside`](crate::outside)): the person confirmed it, or has
        /// turned the warning off. A cloud home refuses a new chat that would
        /// go there without it. Only a device sets it, so a chat that a
        /// routine makes never starts outside.
        // compat: Requests from before the outside route lack it. A home
        // from before it ignores the field, and has no outside route.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        outside_confirmed: bool,
    },
    /// A message, and a turn. One sent while a turn runs steers it or
    /// follows it, as the harness allows.
    Send {
        text: String,
        attachments: Vec<BlobRef>,
        /// The device's IANA time zone as the message was sent, if it
        /// knew it.
        // compat: Requests from before zones lack it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tz: Option<String>,
        /// The request that the user's stop of the chat's turns named, if
        /// the device held the stop as the message was sent. While that
        /// request is open, the message stops the chat's turns through it,
        /// as the stop does, and joins none of them.
        // compat: Absent where no stop was held, and from a release before
        // it. An older home reads the message as one with no stop.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_stop: Option<RecordRef>,
        /// Whether a client sent it for the user from a turn's end, as its
        /// Continue does, with a text the user didn't write, so that no
        /// client shows it as a message of theirs. A home treats it as any
        /// send.
        // compat: Requests from before the mark lack it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        continues: bool,
    },
    /// Rewinds: "rewind to this message" sets the head to the message's
    /// parent, and puts its text back in the composer.
    SetHead {
        head: Option<NodeId>,
    },
    /// A sibling of user node `node` with this text, and a turn from it.
    Edit {
        node: NodeId,
        text: String,
        attachments: Vec<BlobRef>,
        /// The device's IANA time zone as the message was sent, if it
        /// knew it.
        // compat: Requests from before zones lack it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tz: Option<String>,
    },
    /// A turn again from user node `node`.
    Regenerate {
        node: NodeId,
    },
    /// A new chat `chat` whose head is `head`, a node of `from_chat`, so the
    /// two share history rather than copy it. The device draws `chat`.
    Fork {
        chat: ChatId,
        from_chat: ChatId,
        head: Option<NodeId>,
    },
    Rename {
        title: String,
    },
    SetModel {
        model: ModelId,
    },
    /// Answers gated tool call `call`. A signed approval needs `sig`
    /// ([`Request::approval_message`]).
    Approve {
        call: NodeId,
        allow: bool,
        /// Hex.
        #[serde_as(as = "Option<DisplayFromStr>")]
        sig: Option<ed25519::Signature>,
    },
    /// Creates, changes or deletes a routine: the routine as it should be,
    /// whose `home` is its record's.
    Routine(Routine),
    /// Runs routine `routine` now, as its schedule would: its home writes
    /// the run as its own request and acks this. A kind added after v1,
    /// which names no chat.
    RunRoutine {
        routine: RoutineId,
    },
    /// Makes the chat a bot drawn as `ghost`, or with `None` a chat again.
    /// A bot's name is its chat's title, so `name` renames the chat. `pin`
    /// pins or unpins the bot, and with `None` leaves it as it is. The home
    /// answers with an `ack` only, after the `chat` and `bot` records it
    /// writes. A kind added after v1, which names its chat.
    SetBot {
        name: Option<String>,
        ghost: Option<Ghost>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pin: Option<bool>,
    },
    /// Sets the effort the chat's turns ask the model for, or with `None`
    /// puts the chat back on the model's default. The home answers with an
    /// `ack` only, after the `chat` record it writes. A kind added after v1,
    /// which names its chat.
    SetEffort {
        effort: Option<Effort>,
    },
    /// Disconnects `connection`: its home revokes and forgets its token.
    Disconnect {
        connection: ConnectionId,
    },
    /// Removes `connector`: its home revokes its sign-in where the service
    /// takes that, and forgets it. A kind added after v1, which names no
    /// chat.
    RemoveConnector {
        connector: ConnectorId,
    },
    /// A device's explicit model choice. The home answers with an ack.
    // compat: Preserve older request indices in buffered records.
    #[serde(deserialize_with = "ModelSelection::read")]
    SelectModel {
        /// Malformed and unsupported selections still need an answer.
        #[serde(flatten)]
        intent: Option<ModelSelection>,
    },
    /// Stop sharing the copy at the revision the device saw.
    #[serde(deserialize_with = "StopShare::read")]
    StopShare {
        #[serde(flatten)]
        intent: Option<StopShare>,
    },
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// The choice and the confirmed records the device saw when it chose.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSelection {
    pub target: ModelTarget,
    /// The latest chat record, even after a title or effort change.
    pub selection: RecordRef,
    /// Its latest node or head record, if any.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub history: Option<RecordRef>,
    /// The account's latest effective privacy edit, if any.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub privacy: Option<PrivacyRevision>,
}

impl ModelSelection {
    fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Self>, D::Error> {
        Ok(read_privacy_field::<Self, 4>(d))
    }
}

/// The copy and revision a device asks its creator to stop sharing.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopShare {
    pub id: ShareId,
    pub revision: u64,
}

impl StopShare {
    fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Self>, D::Error> {
        Ok(read_privacy_field::<Self, 2>(d))
    }
}

/// The model, its route and how the device handled the switch warning.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelTarget {
    Tee(ModelId),
    ZdrConfirmed(ModelId),
    ZdrWarningOff(ModelId),
}

impl ModelTarget {
    /// Returns the exact model ID named by this target.
    pub fn model(&self) -> &ModelId {
        match self {
            Self::Tee(id)
            | Self::ZdrConfirmed(id)
            | Self::ZdrWarningOff(id) => id,
        }
    }
}

/// A prompt a home runs on a schedule.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Routine {
    pub id: RoutineId,
    pub home: HomeId,
    pub schedule: Lossless<Schedule>,
    pub prompt: String,
    /// What the person calls it, such as "Water the plants": one line of
    /// at most [`Self::MAX_NAME_CHARS`], as [`crate::text::label`] makes it.
    // compat: Routines from before names lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The chat it posts to, which may have been deleted since.
    /// [`Self::posts_to`] says what it and `own_chat` come to.
    pub chat: Option<ChatId>,
    /// It posts to one chat of its own, which its next run makes while
    /// `chat` names no live one. Boxed, as few routines have it.
    // compat: Routines from before this lack it, and a home from before it
    // posts to a new chat each time while `chat` is `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_chat: Option<Box<OwnChat>>,
    pub enabled: bool,
    /// Its runs go ahead without asking, as in `auto` mode, whatever the
    /// account's mode. Only a device's request sets it, never the agent.
    /// An older writer's routine lacks it, and is `false`.
    #[serde(default)]
    pub auto: bool,
    pub deleted: bool,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Routine {
    /// The most characters of a routine's name.
    pub const MAX_NAME_CHARS: usize = 60;

    /// Where its runs post, as far as the reader knows which chats are
    /// `live`. A chat named that isn't live was deleted, so the next run
    /// makes another in its place.
    pub fn posts_to(&self, live: impl FnOnce(&ChatId) -> bool) -> RoutineChat {
        let name = || self.own_chat.as_ref().and_then(|own| own.name.clone());
        match (self.chat, &self.own_chat) {
            (Some(chat), _) if live(&chat) =>
                RoutineChat::Same(SameChat::Existing(chat)),
            (None, None) => RoutineChat::Fresh,
            _ => RoutineChat::Same(SameChat::New(name())),
        }
    }
}

/// The chat that a routine is to have of its own.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct OwnChat {
    /// The title it gets when a run makes it; the home's choice if `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// Where a routine's runs post.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RoutineChat {
    /// Each in a new chat.
    Fresh,
    /// All in one chat.
    Same(SameChat),
}

/// The one chat that a routine's runs post in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SameChat {
    Existing(ChatId),
    /// There is none yet: the next run makes it, with this title if given.
    New(Option<String>),
}

/// An occurrence of a routine, which a home's request runs. A run whose
/// `at` isn't after the routine's last is rejected, so each occurrence runs
/// once.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct RoutineRun {
    pub routine: RoutineId,
    /// When the schedule has it run, in unix milliseconds.
    pub at: u64,
}

/// When a routine runs, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Schedule {
    /// Once, at unix milliseconds `at`.
    At { at: u64 },
    /// At every time the cron expression `expr` matches in time zone `tz`,
    /// an IANA name such as `Europe/Berlin`.
    Cron { expr: String, tz: String },
    /// A schedule this version doesn't know, which never runs here.
    #[serde(other)]
    Unknown,
}

/// A home's connection to the user's mail or calendar at a provider, which
/// its home alone holds the token of. Nothing in it is secret.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Connection {
    pub id: ConnectionId,
    pub home: HomeId,
    pub provider: ConnectionProvider,
    /// The account's address, as the provider names it.
    pub address: String,
    pub grants: Vec<Grant>,
    pub state: ConnectionState,
}

/// Where a connection is.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionProvider {
    Google,
    Microsoft,
    Dropbox,
    /// A provider this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What a connection gives the agent.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grant {
    Mail,
    Calendar,
    /// The files in the account's drive.
    Files,
    /// A grant this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// Whether a connection works, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectionState {
    Connected,
    /// The provider refused its token, as `why` says, until the user
    /// connects it again.
    Broken {
        why: String,
    },
    /// Final. `revoked` if the provider revoked its token; otherwise its
    /// home only forgot it.
    Disconnected {
        revoked: bool,
    },
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// A home's connector to a service's MCP server, whose sign-in its home
/// alone holds. Nothing in it is secret. A tool's description and schema
/// stay out of it, as they are long; its home reads them from the server.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Connector {
    pub id: ConnectorId,
    pub home: HomeId,
    /// The server's MCP address, `https`, as added.
    pub server: String,
    /// What the person calls it, such as "HEY": the list's name for a
    /// listed service, else the name the person gave its address, else the
    /// address's host.
    pub name: String,
    /// The listed service's key, such as `hey`; `None` for an address the
    /// person added.
    pub listed: Option<String>,
    /// The server's tools as its home last listed them, at most
    /// [`Self::MAX_TOOLS`].
    pub tools: Vec<ConnectorTool>,
    pub state: ConnectorState,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Connector {
    /// The most tools a connector keeps.
    pub const MAX_TOOLS: usize = 128;
}

/// A tool of a connector's server.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ConnectorTool {
    pub name: String,
    /// Its title, as the server gives it: one line of at most 60
    /// characters.
    pub title: Option<String>,
    /// The server says it changes nothing, which its home believes of a
    /// listed service's tool alone, or of one at its server's host, unless
    /// the list has it always ask.
    pub read_only: bool,
    /// The SHA-256 of its definition, to which an allowance is tied. Hex.
    #[serde(with = "hexstr_or_bytes")]
    pub hash: [u8; 32],
    /// Whether its home asks before each call whatever the user allows, as
    /// the home's rules for its service say; `None` from a home before it
    /// said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_asks: Option<bool>,
    /// Whether the home's rules hold this tool to reach other people.
    /// Absent when the rules can't say or the home didn't record it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sends: Option<bool>,
}

/// Whether a connector works, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectorState {
    Connected,
    /// The server refused its sign-in, as `why` says, until the person
    /// signs in again.
    SignIn {
        why: String,
    },
    /// Final. `revoked` if the service revoked its sign-in; otherwise its
    /// home only forgot it.
    Removed {
        revoked: bool,
    },
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

impl ConnectorState {
    /// Whether it is `removed`, which is final.
    pub fn is_removed(&self) -> bool {
        matches!(self, Self::Removed { .. })
    }
}

/// The tools of a home's connector that run without asking, which only the
/// person allows, from a device.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ToolAllow {
    pub home: HomeId,
    pub connector: ConnectorId,
    /// Each tool as it was allowed: a tool whose definition changed since
    /// asks again.
    pub tools: Vec<AllowedTool>,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// A tool allowed as it was, by its [`ConnectorTool::hash`].
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct AllowedTool {
    pub name: String,
    #[serde(with = "hexstr_or_bytes")]
    pub hash: [u8; 32],
}

/// Why [`Connection::named`] names no connection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Unnamed {
    /// None is at the account.
    Nothing,
    /// Several are at the address, by these names.
    Several { names: Vec<String> },
}

/// A secret of the user's that a home keeps in its vault, such as an API key,
/// which the agent uses by its name. Never its value, which only the vault
/// holds.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct UserSecret {
    pub home: HomeId,
    /// What the user and the agent call it ([`secret::check_name`]).
    ///
    /// [`secret::check_name`]: crate::secret::check_name
    pub name: String,
    /// What the agent may use it for; none once deleted.
    pub uses: Vec<SecretUse>,
    /// The sites that a `request` with it may reach, and whose pages it may
    /// be typed into: domain names.
    pub sites: Vec<String>,
}

/// What the agent may use a secret for.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretUse {
    /// A request that `lexebot` makes itself, to one of the secret's sites.
    Request,
    /// A command's environment, on the computer.
    Program,
    /// A field of a page in the browser, on one of the secret's sites,
    /// which `lexebot` types it into.
    Page,
    /// A use this version doesn't know.
    #[serde(other)]
    Unknown,
}

impl SecretUse {
    /// Whether the use is only on the secret's sites.
    pub fn has_sites(self) -> bool {
        matches!(self, Self::Request | Self::Page)
    }
}

/// What a new chat on a home starts from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prompt {
    /// The opening (system) prompt.
    pub system: String,
    /// The tools' declarations, as the provider takes them.
    pub tools: Vec<Value>,
}

/// What the agent keeps about the user on a home, from one chat for the
/// next: who they are, what they work on, how they like things done.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    pub home: HomeId,
    /// The whole text, empty once cleared.
    pub text: String,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// One change of an entry of a home's memory, tagged by its `kind`. What
/// a reader makes of it never depends on a text, so that a husk, whose text
/// is emptied, is read as its record was.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EntryOp {
    /// Makes an entry of `text`. Without `of`, the entry's id is this
    /// record's name, and this record's `at` is when it was recorded and
    /// when it last came up. With `of`, it *enters* a line of the home's
    /// latest [`Memory`] text: the entry's id is `of`, and it has neither
    /// time. Rejected unless `of` names a line of that record that no
    /// `add` named before.
    Add {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<EntryId>,
    },
    /// Replaces the entry's text. Rejected unless `entry` is an entry of
    /// the home then, as a `bump` and a `remove` are.
    Change { entry: EntryId, text: String },
    /// Says that the entry came up in a chat.
    Bump { entry: EntryId },
    /// Removes the entry, for good.
    Remove { entry: EntryId },
    /// A change this version doesn't know, which changes nothing.
    #[serde(other)]
    Unknown,
}

/// Names an entry of a home's memory, by the record that first held it:
/// the `add` that made it, or the [`Memory`] record whose line `line` it
/// was.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct EntryId {
    pub writer: WriterId,
    pub n: u64,
    /// The line's number among the text's lines that aren't blank, from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

impl EntryId {
    /// The id of the entry that the `add` record `name` makes.
    pub fn of_add(name: RecordRef) -> Self {
        Self {
            writer: name.writer,
            n: name.n,
            line: None,
        }
    }

    /// The id of line `line` of the `memory` record `name`.
    pub fn of_line(name: RecordRef, line: u32) -> Self {
        Self {
            writer: name.writer,
            n: name.n,
            line: Some(line),
        }
    }
}

/// What the user set about themselves in Settings, or had their agent set:
/// the account's, which every home's agent goes by, and code may read. Its
/// writer copies the latest it has and changes its own field. A reader
/// doesn't trust either field, as one home's agent writes what every
/// other's reads ([`Self::shown_name`], [`Self::zone`]).
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct About {
    /// What the agent calls the user; `None` for nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The IANA time zone the agent goes by; `None` for that of the device
    /// the user writes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tz: Option<String>,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// A value that a copy writes back as it was read. It holds `T` as this
/// version reads it, and the JSON it was read from if `T` would write back
/// something else, as for a kind or a field this version doesn't know.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Lossless<T> {
    value: T,
    /// What it was read from, unless `T` writes that back itself.
    read: Option<Value>,
}

impl Record {
    pub const VERSION: u8 = 1;

    /// This record's name, for an answer's `re`.
    pub fn as_ref(&self) -> RecordRef {
        RecordRef {
            writer: self.writer,
            n: self.n,
        }
    }
}

impl Settings {
    /// `memory` as an older device's settings leave it: on.
    fn memory_default() -> bool {
        true
    }

    fn is_memory_default(memory: &bool) -> bool {
        *memory
    }
}

impl About {
    /// The most characters of a name.
    pub const MAX_NAME_CHARS: usize = 60;

    /// The name as a reader takes it: one line of at most
    /// [`Self::MAX_NAME_CHARS`], as [`text::label`] makes it. `None` if
    /// nothing is left.
    pub fn shown_name(&self) -> Option<String> {
        text::label(self.name.as_deref()?, Self::MAX_NAME_CHARS)
    }

    /// The time zone, if it may be an IANA name: at most [`MAX_ZONE_LEN`]
    /// bytes of ASCII letters, digits and `/_+-`. A home also checks that
    /// its database knows it.
    pub fn zone(&self) -> Option<&str> {
        let tz = self.tz.as_deref()?;
        let allowed = |c: char| c.is_ascii_alphanumeric() || "/_+-".contains(c);
        let fits = !tz.is_empty() && tz.len() <= MAX_ZONE_LEN;
        (fits && tz.chars().all(allowed)).then_some(tz)
    }
}

impl DeviceSig {
    /// What a device's signature covers: this, then the record's JSON
    /// without the `device` field.
    const DOMAIN_SEPARATOR: &[u8] = b"lexe.bot/device-record/v1";
    /// What comes before it in a record's JSON.
    const KEY: &str = r#","device":"#;

    /// `key`'s signature over `json`, a record's without the field.
    pub fn sign(key: &ed25519::KeyPair, json: &[u8]) -> Self {
        Self {
            pk: *key.public_key(),
            sig: key.sign_raw(&[Self::DOMAIN_SEPARATOR, json].concat()),
        }
    }

    /// Takes the field off a record's `json`: the JSON without it, byte for
    /// byte as the signature covers it, and the field. `None` unless the
    /// record ends with it and holds it once.
    ///
    /// In JSON a quote in a string is escaped, so the text of the key is
    /// never a user's words. It may be the key of an object in the record,
    /// but then more follows than the one value and the record's last `}`.
    fn take(json: &[u8]) -> Option<(String, Self)> {
        let json = str::from_utf8(json).ok()?;
        let (rest, device) = json.strip_suffix('}')?.rsplit_once(Self::KEY)?;
        let device = serde_json::from_str::<Self>(device).ok()?;
        let rest = format!("{rest}}}");
        let fields =
            serde_json::from_str::<BTreeMap<String, IgnoredAny>>(&rest);
        let once = !fields.ok()?.contains_key("device");
        once.then_some((rest, device))
    }

    /// Whether it holds over `json`, a record's without the field.
    fn holds(&self, json: &str) -> bool {
        let message = [Self::DOMAIN_SEPARATOR, json.as_bytes()].concat();
        ed25519::verify::signed_bytes_by_signer(&self.pk, &message, &self.sig)
            .is_ok()
    }
}

impl SignedRecord {
    /// What a record's signature covers: this, then the JSON's bytes.
    const DOMAIN_SEPARATOR: &[u8] = b"lexe.bot/record/v1";

    /// `record`, signed by `key`: the account key for a device's, or the
    /// home's key for a home's.
    pub fn sign(key: &ed25519::KeyPair, record: Record) -> Self {
        let json = serde_json::to_vec(&record).expect("Records serialize");
        let sig = Self::sign_json(key, &json);
        Self { sig, json, record }
    }

    /// `record`, signed by the device that writes it: with `device_key`, its
    /// own, and then the whole with `account_key`.
    pub fn sign_from_device(
        account_key: &ed25519::KeyPair,
        device_key: &ed25519::KeyPair,
        mut record: Record,
    ) -> Self {
        record.device = None;
        let json = serde_json::to_vec(&record).expect("Records serialize");
        record.device = Some(DeviceSig::sign(device_key, &json));
        Self::sign(account_key, record)
    }

    /// `json` as it was signed with `sig`, if it is a record.
    pub(crate) fn parse(
        sig: ed25519::Signature,
        json: Vec<u8>,
    ) -> Result<Self, serde_json::Error> {
        let mut record = serde_json::from_slice::<Record>(&json)?;
        record.device = DeviceSig::take(&json).map(|(_, device)| device);
        Ok(Self { sig, json, record })
    }

    /// The key of the device that wrote the record, if its own signature
    /// holds. It is checked over the JSON as it was signed, since a later
    /// release's record may hold fields that this one doesn't know.
    pub fn device(&self) -> Option<ed25519::PublicKey> {
        let (json, device) = DeviceSig::take(&self.json)?;
        device.holds(&json).then_some(device.pk)
    }

    /// Its epoch and name, if it turns the account's lock on, as the record
    /// that a [`Relock`](crate::session::Relock) carries does.
    pub(crate) fn as_relock(&self) -> Option<(u32, RecordRef)> {
        let Record { v, epoch, body, .. } = &self.record;
        let locks = matches!(
            body,
            Body::Privacy(Privacy::V1 {
                change: PrivacyChange::TeeOnly(true),
                ..
            })
        );
        (*v == Record::VERSION && locks).then(|| (*epoch, self.record.as_ref()))
    }

    /// The signature, then the JSON, as a record is sealed.
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        [self.sig.as_slice(), &self.json].concat()
    }

    /// `key`'s signature over a record's JSON.
    pub(crate) fn sign_json(
        key: &ed25519::KeyPair,
        json: &[u8],
    ) -> ed25519::Signature {
        key.sign_raw(&[Self::DOMAIN_SEPARATOR, json].concat())
    }

    /// Whether `pk` signed the JSON.
    pub(crate) fn is_signed_by(&self, pk: &ed25519::PublicKey) -> bool {
        let message = [Self::DOMAIN_SEPARATOR, &self.json].concat();
        ed25519::verify::signed_bytes_by_signer(pk, &message, &self.sig).is_ok()
    }
}

impl Request {
    /// Whether its record names a chat: `true` for a kind about one that
    /// exists, `false` for a kind about none or that creates its chat, and
    /// `None` for a kind added after v1 or one this reader doesn't know,
    /// which every version's readers route by the chat its record names.
    pub fn names_chat(&self) -> Option<bool> {
        match self {
            Self::Send { .. }
            | Self::SetHead { .. }
            | Self::Edit { .. }
            | Self::Regenerate { .. }
            | Self::Rename { .. }
            | Self::SetModel { .. }
            | Self::Approve { .. } => Some(true),
            Self::NewChat { .. }
            | Self::Fork { .. }
            | Self::Routine(_)
            | Self::Disconnect { .. } => Some(false),
            Self::RunRoutine { .. }
            | Self::SetBot { .. }
            | Self::SetEffort { .. }
            | Self::RemoveConnector { .. }
            | Self::SelectModel { .. }
            | Self::StopShare { .. }
            | Self::Unknown => None,
        }
    }

    /// The chat a `new_chat` or `fork` creates.
    pub fn creates(&self) -> Option<ChatId> {
        match self {
            Self::NewChat { chat, .. } | Self::Fork { chat, .. } => Some(*chat),
            _ => None,
        }
    }

    /// Whether it moves its chat's head: a `set_head`, an `edit` or a
    /// `regenerate`.
    pub fn moves_head(&self) -> bool {
        matches!(
            self,
            Self::SetHead { .. } | Self::Edit { .. } | Self::Regenerate { .. }
        )
    }

    /// Whether it starts or joins a turn, which answers it when it ends.
    pub fn is_turn(&self) -> bool {
        matches!(
            self,
            Self::NewChat { .. }
                | Self::Send { .. }
                | Self::Edit { .. }
                | Self::Regenerate { .. }
        )
    }

    /// What the account key signs to approve or deny tool call `call`, a
    /// node that calls tool `name` with `input`: the domain, the call's node
    /// id, one byte (1 to allow, 0 to deny), and the SHA-256 of the name's
    /// length (4 bytes, big-endian), the name and the input. So the
    /// signature binds what the call does, and not only which node it is.
    pub fn approval_message(
        call: &NodeId,
        allow: bool,
        name: &str,
        input: &str,
    ) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.bot/approve/v1";
        let name_len =
            u32::try_from(name.len()).expect("Records are at most 1 MiB");
        let what = sha256::digest_many(&[
            &name_len.to_be_bytes(),
            name.as_bytes(),
            input.as_bytes(),
        ]);
        [
            DOMAIN_SEPARATOR,
            call.as_slice(),
            &[u8::from(allow)],
            what.as_slice(),
        ]
        .concat()
    }
}

impl Connection {
    /// The name a model knows it by among `connections`, its home's not
    /// disconnected: its address, or where another of them has the same
    /// address, the address and the provider, as `max@example.com
    /// (Microsoft)`.
    pub fn name(&self, connections: &[Connection]) -> String {
        let address = self.address.trim();
        let shared = connections
            .iter()
            .any(|other| other.id != self.id && other.is_at(address));
        match shared {
            true => format!("{address} ({})", self.provider.name()),
            false => address.to_owned(),
        }
    }

    /// The one of `connections`, a home's not disconnected, that `account`
    /// names: by its name as [`Connection::name`] gives it, or by its
    /// address alone where that is one connection's, or where only one of
    /// those at it grants `grant`.
    pub fn named<'a>(
        connections: &'a [Connection],
        account: &str,
        grant: Option<Grant>,
    ) -> Result<&'a Connection, Unnamed> {
        let (address, provider) = Self::parse_name(account);
        let at = connections.iter().filter(|connection| {
            connection.is_at(address)
                && provider.is_none_or(|p| p == connection.provider)
        });
        let at = at.collect::<Vec<_>>();
        let granting = at.iter().copied().filter(|connection| {
            grant.is_some_and(|grant| connection.grants.contains(&grant))
        });
        match (&at[..], &granting.collect::<Vec<_>>()[..]) {
            ([], _) => Err(Unnamed::Nothing),
            ([only], _) | (_, [only]) => Ok(*only),
            (at, _) => {
                let names = at.iter().map(|c| c.name(connections));
                let names = names.collect();
                Err(Unnamed::Several { names })
            }
        }
    }

    /// Whether it is at `address`, compared trimmed and without regard to
    /// ASCII case.
    fn is_at(&self, address: &str) -> bool {
        self.address.trim().eq_ignore_ascii_case(address.trim())
    }

    /// The address and the provider that `account` gives: `address
    /// (Provider)` both, anything else an address alone.
    pub fn parse_name(account: &str) -> (&str, Option<ConnectionProvider>) {
        let account = account.trim();
        let named = account
            .strip_suffix(')')
            .and_then(|rest| rest.rsplit_once(" ("))
            .and_then(|(address, name)| {
                Some((address.trim(), ConnectionProvider::named(name)?))
            });
        match named {
            Some((address, provider)) => (address, Some(provider)),
            None => (account, None),
        }
    }
}

impl ConnectionProvider {
    /// The providers this version knows.
    const KNOWN: [Self; 3] = [Self::Google, Self::Microsoft, Self::Dropbox];

    /// Its name, as the user knows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
            Self::Dropbox => "Dropbox",
            Self::Unknown => "Unknown",
        }
    }

    /// The name of its cloud files, as the user knows it, if it can grant
    /// them.
    pub fn drive(self) -> Option<&'static str> {
        match self {
            Self::Google => Some("Google Drive"),
            Self::Microsoft => Some("OneDrive"),
            Self::Dropbox => Some("Dropbox"),
            Self::Unknown => None,
        }
    }

    /// What a connection at the provider can grant.
    pub fn grants(self) -> &'static [Grant] {
        match self {
            Self::Google => &[Grant::Mail, Grant::Calendar, Grant::Files],
            Self::Microsoft => &[Grant::Mail, Grant::Calendar, Grant::Files],
            Self::Dropbox => &[Grant::Files],
            Self::Unknown => &[],
        }
    }

    /// The known provider of `name`, as [`ConnectionProvider::name`] gives
    /// it, in any ASCII case.
    fn named(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::KNOWN
            .into_iter()
            .find(|provider| provider.name().eq_ignore_ascii_case(name))
    }
}

impl ConnectionState {
    /// Whether it is `disconnected`, which is final.
    pub fn is_disconnected(&self) -> bool {
        matches!(self, Self::Disconnected { .. })
    }
}

impl UserSecret {
    /// Whether it is deleted: it has no use. A later record of its name
    /// keeps it again.
    pub fn is_deleted(&self) -> bool {
        self.uses.is_empty()
    }
}

impl<T> From<T> for Lossless<T> {
    fn from(value: T) -> Self {
        Self { value, read: None }
    }
}

impl<T: Default> Default for Lossless<T> {
    fn default() -> Self {
        T::default().into()
    }
}

impl<T: Default + PartialEq> Lossless<T> {
    /// Whether it writes back as `T`'s default, so a field may leave it out.
    fn is_default(&self) -> bool {
        self.read.is_none() && self.value == T::default()
    }
}

impl<T> Deref for Lossless<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T: Serialize> Serialize for Lossless<T> {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match &self.read {
            Some(read) => read.serialize(serializer),
            None => self.value.serialize(serializer),
        }
    }
}

impl<'de, T: Serialize + de::DeserializeOwned> Deserialize<'de>
    for Lossless<T>
{
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let read = Value::deserialize(deserializer)?;
        let value = T::deserialize(&read).map_err(de::Error::custom)?;
        let same = serde_json::to_value(&value).is_ok_and(|v| v == read);
        let read = (!same).then_some(read);
        Ok(Self { value, read })
    }
}

#[cfg(test)]
mod test {
    use serde_json::json;

    use super::*;
    use crate::{
        api::{AuthRequest, InvalidRequest, SignedPayload, SignedRequest},
        ghost::{GhostColor, GhostShape},
    };

    fn writer() -> WriterId {
        WriterId::from_array([1; 16])
    }

    fn chat() -> ChatId {
        ChatId::from_array([2; 16])
    }

    fn home() -> HomeId {
        HomeId::from_array([3; 16])
    }

    fn node_id() -> NodeId {
        NodeId::from_array([4; 16])
    }

    fn re() -> RecordRef {
        RecordRef {
            writer: writer(),
            n: 5,
        }
    }

    fn blob() -> BlobRef {
        BlobRef {
            hash: BlobHash::from_array([6; 32]),
            name: Some("cat.png".to_owned()),
            media_type: "image/png".to_owned(),
            size: 7,
            rest: Map::new(),
        }
    }

    fn blob_json() -> Value {
        json!({
            "hash": "06".repeat(32),
            "name": "cat.png",
            "media_type": "image/png",
            "size": 7,
        })
    }

    fn routine() -> Routine {
        Routine {
            id: RoutineId::from_array([8; 16]),
            home: home(),
            schedule: Schedule::Cron {
                expr: "0 9 * * *".to_owned(),
                tz: "Europe/Berlin".to_owned(),
            }
            .into(),
            prompt: "Summarize my inbox".to_owned(),
            name: None,
            chat: None,
            own_chat: None,
            enabled: true,
            auto: true,
            deleted: false,
            rest: Map::new(),
        }
    }

    fn routine_json() -> serde_json::Map<String, Value> {
        let json = json!({
            "id": "08".repeat(16),
            "home": "03".repeat(16),
            "schedule": {
                "kind": "cron",
                "expr": "0 9 * * *",
                "tz": "Europe/Berlin",
            },
            "prompt": "Summarize my inbox",
            "chat": null,
            "enabled": true,
            "auto": true,
            "deleted": false,
        });
        json.as_object().unwrap().clone()
    }

    fn connection_id() -> ConnectionId {
        ConnectionId::from_array([13; 16])
    }

    fn connector_id() -> ConnectorId {
        ConnectorId::from_array([14; 16])
    }

    fn connector() -> Connector {
        Connector {
            id: connector_id(),
            home: home(),
            server: "https://mcp.hey.com/mcp".to_owned(),
            name: "HEY".to_owned(),
            listed: Some("hey".to_owned()),
            tools: vec![ConnectorTool {
                name: "list_todos".to_owned(),
                title: Some("List to-dos".to_owned()),
                read_only: true,
                hash: [15; 32],
                always_asks: None,
                sends: None,
            }],
            state: ConnectorState::SignIn {
                why: "HEY refused its sign-in".to_owned(),
            },
            rest: Map::new(),
        }
    }

    fn connection() -> Connection {
        Connection {
            id: connection_id(),
            home: home(),
            provider: ConnectionProvider::Google,
            address: "alice@gmail.com".to_owned(),
            grants: vec![Grant::Mail, Grant::Calendar],
            state: ConnectionState::Broken {
                why: "Google refused its token".to_owned(),
            },
        }
    }

    /// `json` with `kind` added first.
    fn tagged(kind: &str, json: Value) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("kind".to_owned(), json!(kind));
        map.extend(json.as_object().unwrap().clone());
        Value::Object(map)
    }

    fn assert_round_trips<T>(value: &T, json: Value)
    where
        T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug,
    {
        assert_eq!(serde_json::to_value(value).unwrap(), json);
        assert_eq!(&serde_json::from_value::<T>(json).unwrap(), value);
    }

    /// Pins a whole record, which every reader of every version parses.
    #[test]
    fn record_json_snapshot() {
        let record = Record {
            v: Record::VERSION,
            epoch: 0,
            writer: writer(),
            n: 5,
            at: 1_700_000_000_000,
            body: Body::Delete { chat: chat() },
            device: None,
        };
        let json = json!({
            "v": 1,
            "epoch": 0,
            "writer": "01".repeat(16),
            "n": 5,
            "at": 1_700_000_000_000_u64,
            "body": { "kind": "delete", "chat": "02".repeat(16) },
        });
        assert_round_trips(&record, json);
        assert_eq!(record.as_ref(), re());
        assert_eq!(
            serde_json::to_value(re()).unwrap(),
            json!({ "writer": "01".repeat(16), "n": 5 }),
        );
    }

    fn account_key() -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[1; 32])
    }

    fn device_key() -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[2; 32])
    }

    /// The device's record `n` of `body`, which no device has signed.
    fn unsigned(n: u64, body: Body) -> Record {
        Record {
            v: Record::VERSION,
            epoch: 0,
            writer: writer(),
            n,
            at: 1_700_000_000_000,
            body,
            device: None,
        }
    }

    fn send(text: &str) -> Body {
        Body::Request {
            home: home(),
            chat: Some(chat()),
            request: Request::Send {
                text: text.to_owned(),
                attachments: vec![],
                tz: None,
                after_stop: None,
                continues: false,
            },
            run: None,
            trial: None,
        }
    }

    fn to_json(value: &impl Serialize) -> String {
        serde_json::to_string(value).unwrap()
    }

    /// `json`, a record's or an object's, with `field` added last.
    fn with_field(json: &str, name: &str, value: &str) -> String {
        let rest = json.strip_suffix('}').unwrap();
        format!("{rest},\"{name}\":{value}}}")
    }

    /// `json`, a record's, signed by the device as a later release might.
    fn signed_json(json: &str) -> String {
        let sig = DeviceSig::sign(&device_key(), json.as_bytes());
        with_field(json, "device", &to_json(&sig))
    }

    /// The record of `json`, signed with the account key.
    fn read(json: impl Into<Vec<u8>>) -> Option<SignedRecord> {
        let json = json.into();
        let sig = SignedRecord::sign_json(&account_key(), &json);
        SignedRecord::parse(sig, json).ok()
    }

    /// Pins a device's signature: the field, what it covers and where it
    /// stands. The signature was computed apart, with the reference code of
    /// RFC 8032.
    #[test]
    fn device_signature_snapshot() {
        let record = unsigned(5, Body::Delete { chat: chat() });
        let signed = SignedRecord::sign_from_device(
            &account_key(),
            &device_key(),
            record.clone(),
        );
        let pk = "8139770ea87d175f56a35466c34c7ecc\
                  cb8d8a91b4ee37a25df60f5b8fc9b394";
        let sig = "79ac83668871543e375a3238e1f95429\
                   eb123bdf2de930565e1dab0b5f4173a2\
                   f8c9db1158a7d841f7346627867245e3\
                   52086d631723c82fc610ac440c874707";
        let device = format!(r#"{{"pk":"{pk}","sig":"{sig}"}}"#);
        let json = with_field(&to_json(&record), "device", &device);
        assert_eq!(str::from_utf8(&signed.json).unwrap(), json);
        assert!(signed.is_signed_by(account_key().public_key()));
        assert_eq!(signed.device(), Some(*device_key().public_key()));
        assert_eq!(read(json), Some(signed));
    }

    /// A device's signature gives its key while every byte of the record is
    /// as the device wrote it, and no key otherwise.
    #[test]
    fn a_devices_signature_covers_its_record() {
        let signed = SignedRecord::sign_from_device(
            &account_key(),
            &device_key(),
            unsigned(5, send("Hi")),
        );
        assert_eq!(signed.device(), Some(*device_key().public_key()));
        for i in 0..signed.json.len() {
            let mut json = signed.json.clone();
            json[i] ^= 1;
            let changed = read(json).and_then(|signed| signed.device());
            assert_eq!(changed, None, "byte {i}");
        }
    }

    /// The field is taken only whole, once and last in its own record. A
    /// record where it isn't reads as one without it.
    #[test]
    fn a_devices_signature_stands_last_and_once() {
        let json = to_json(&unsigned(5, send("Hi")));
        let good = signed_json(&json);
        let device = to_json(&DeviceSig::sign(&device_key(), json.as_bytes()));
        let other = to_json(&DeviceSig::sign(
            &device_key(),
            to_json(&unsigned(6, send("Hi"))).as_bytes(),
        ));
        let pk = *device_key().public_key();
        let without_sig = format!(r#"{{"pk":"{pk}"}}"#);
        let nested = with_field(r#"{"a":1}"#, "device", &device);
        let cases = [
            ("none", json.clone()),
            ("another record's", with_field(&json, "device", &other)),
            ("no object", with_field(&json, "device", "null")),
            ("not whole", with_field(&json, "device", &without_sig)),
            ("text after the record", format!("{good} ")),
            ("a field after it", with_field(&good, "unknown_field", "1")),
            ("twice the same", with_field(&good, "device", &device)),
            ("twice, the second over the first", signed_json(&good)),
            ("after one that is null", {
                signed_json(&with_field(&json, "device", "null"))
            }),
            (
                "another object's, the last in the record",
                with_field(&json, "unknown_field", &nested),
            ),
        ];
        for (why, json) in cases {
            let signed = read(json).expect(why);
            assert_eq!(signed.device(), None, "{why}");
            let record = Record {
                device: None,
                ..signed.record
            };
            assert_eq!(record, unsigned(5, send("Hi")), "{why}");
        }
        let after = read(format!("{good}{{}}"));
        assert_eq!(after, None, "an object after the record");
    }

    /// The signature covers what a later release adds to a record before
    /// it, which this one doesn't know.
    #[test]
    fn a_devices_signature_covers_unknown_fields() {
        let json = to_json(&unsigned(5, send("Hi")));
        let later = with_field(&json, "unknown_field", r#"{"device": 1}"#);
        let signed = read(signed_json(&later)).unwrap();
        assert_eq!(signed.device(), Some(*device_key().public_key()));

        let changed = signed_json(&later).replace("unknown", "unkempt");
        assert_eq!(read(changed).unwrap().device(), None);
    }

    /// A message that quotes the field is only a message.
    #[test]
    fn a_message_is_never_a_devices_signature() {
        let other = ed25519::KeyPair::from_seed(&[3; 32]);
        let json = to_json(&unsigned(5, send("Hi")));
        let device = to_json(&DeviceSig::sign(&other, json.as_bytes()));
        for text in [
            format!(r#","device":{device}"#),
            format!(r#"","device":{device}}}"#),
            format!(r#"\","device":{device}"#),
        ] {
            let record = unsigned(5, send(&text));
            let signed = SignedRecord::sign(&account_key(), record.clone());
            let signed = read(signed.json).unwrap();
            assert_eq!(signed.device(), None, "{text}");
            assert_eq!(signed.record, record);

            let signed = read(signed_json(&to_json(&record))).unwrap();
            assert_eq!(signed.device(), Some(*device_key().public_key()));
            assert_eq!(signed.record.body, record.body);
        }
    }

    /// Pins every body.
    #[test]
    fn body_json_snapshots() {
        let node = Node {
            id: node_id(),
            chat: chat(),
            parent: Some(NodeId::from_array([9; 16])),
            at: 1_700_000_000_000,
            re: Some(re()),
            payload: Payload::Summary {
                text: "So far".to_owned(),
            },
            harness: Some(
                "{\"pi\": 1, \"big\": 18446744073709551616}".to_owned(),
            ),
        };
        let cases = [
            (
                Body::Home(Home {
                    home: home(),
                    home_kind: HomeKind::Machine.into(),
                    name: "Max's MacBook".to_owned(),
                    pk: ed25519::PublicKey::new([12; 32]),
                    retired: false,
                    rest: Map::new(),
                }),
                json!({
                    "kind": "home",
                    "home": "03".repeat(16),
                    "home_kind": "machine",
                    "name": "Max's MacBook",
                    "pk": "0c".repeat(32),
                    "retired": false,
                }),
            ),
            (
                Body::Settings(Settings {
                    model: Some(ModelId::from("glm-5.3")),
                    model_fixed: true,
                    effort: None,
                    effort_fixed: false,
                    mode: Mode::Ask.into(),
                    send: SendMode::Auto.into(),
                    unattended: true,
                    wallet_budget: Some(
                        WalletBudget {
                            per_day_sat: 10_000,
                        }
                        .into(),
                    ),
                    memory: false,
                    rest: Map::new(),
                }),
                json!({
                    "kind": "settings",
                    "model": "glm-5.3",
                    "model_fixed": true,
                    "mode": "ask",
                    "send": "auto",
                    "unattended": true,
                    "wallet_budget": { "per_day_sat": 10_000 },
                    "memory": false,
                }),
            ),
            (
                Body::Privacy(Privacy::V1 {
                    after: Some(PrivacyRevision {
                        seq: 8,
                        record: re(),
                    }),
                    change: PrivacyChange::TeeOnly(true),
                }),
                json!({
                    "kind": "privacy",
                    "version": "v1",
                    "after": {
                        "seq": 8,
                        "record": { "writer": "01".repeat(16), "n": 5 },
                    },
                    "change": { "tee_only": true },
                }),
            ),
            (
                Body::Request {
                    home: home(),
                    chat: Some(chat()),
                    request: Request::Rename {
                        title: "Cats".to_owned(),
                    },
                    run: None,
                    trial: None,
                },
                json!({
                    "kind": "request",
                    "home": "03".repeat(16),
                    "chat": "02".repeat(16),
                    "request": { "kind": "rename", "title": "Cats" },
                    "run": null,
                }),
            ),
            (
                Body::Request {
                    home: home(),
                    chat: Some(chat()),
                    request: Request::Send {
                        text: "Summarize my inbox".to_owned(),
                        attachments: vec![],
                        tz: None,
                        after_stop: None,
                        continues: false,
                    },
                    run: Some(RoutineRun {
                        routine: RoutineId::from_array([8; 16]),
                        at: 1_700_000_000_000,
                    }),
                    trial: None,
                },
                json!({
                    "kind": "request",
                    "home": "03".repeat(16),
                    "chat": "02".repeat(16),
                    "request": {
                        "kind": "send",
                        "text": "Summarize my inbox",
                        "attachments": [],
                    },
                    "run": {
                        "routine": "08".repeat(16),
                        "at": 1_700_000_000_000_u64,
                    },
                }),
            ),
            (
                Body::Request {
                    home: home(),
                    chat: Some(chat()),
                    request: Request::Send {
                        text: "Summarize my inbox".to_owned(),
                        attachments: vec![],
                        tz: None,
                        after_stop: None,
                        continues: false,
                    },
                    run: None,
                    trial: Some(RoutineId::from_array([8; 16])),
                },
                json!({
                    "kind": "request",
                    "home": "03".repeat(16),
                    "chat": "02".repeat(16),
                    "request": {
                        "kind": "send",
                        "text": "Summarize my inbox",
                        "attachments": [],
                    },
                    "run": null,
                    "trial": "08".repeat(16),
                }),
            ),
            (
                Body::Request {
                    home: home(),
                    chat: Some(chat()),
                    request: Request::Send {
                        text: "And this".to_owned(),
                        attachments: vec![],
                        tz: None,
                        after_stop: Some(re()),
                        continues: false,
                    },
                    run: None,
                    trial: None,
                },
                json!({
                    "kind": "request",
                    "home": "03".repeat(16),
                    "chat": "02".repeat(16),
                    "request": {
                        "kind": "send",
                        "text": "And this",
                        "attachments": [],
                        "after_stop": { "writer": "01".repeat(16), "n": 5 },
                    },
                    "run": null,
                }),
            ),
            (
                Body::Delete { chat: chat() },
                json!({ "kind": "delete", "chat": "02".repeat(16) }),
            ),
            (
                Body::Read {
                    chat: chat(),
                    seen: 1_234,
                },
                json!({
                    "kind": "read",
                    "chat": "02".repeat(16),
                    "seen": 1_234,
                }),
            ),
            (
                Body::Chat {
                    chat: chat(),
                    home: home(),
                    title: "Cats".to_owned(),
                    model: None,
                    effort: None,
                    level: None,
                    re: Some(re()),
                },
                json!({
                    "kind": "chat",
                    "chat": "02".repeat(16),
                    "home": "03".repeat(16),
                    "title": "Cats",
                    "model": null,
                    "re": { "writer": "01".repeat(16), "n": 5 },
                }),
            ),
            (
                Body::Node(node),
                json!({
                    "kind": "node",
                    "id": "04".repeat(16),
                    "chat": "02".repeat(16),
                    "parent": "09".repeat(16),
                    "at": 1_700_000_000_000_u64,
                    "re": { "writer": "01".repeat(16), "n": 5 },
                    "payload": { "kind": "summary", "text": "So far" },
                    "harness": "{\"pi\": 1, \"big\": 18446744073709551616}",
                }),
            ),
            (
                Body::Head {
                    chat: chat(),
                    head: None,
                    re: None,
                },
                json!({
                    "kind": "head",
                    "chat": "02".repeat(16),
                    "head": null,
                    "re": null,
                }),
            ),
            (
                Body::Usage {
                    chat: chat(),
                    node: node_id(),
                    model: ModelId::from("glm-5.3"),
                    usage: Usage {
                        input_tokens: 10,
                        output_tokens: 2,
                        cached_tokens: 8,
                    },
                },
                json!({
                    "kind": "usage",
                    "chat": "02".repeat(16),
                    "node": "04".repeat(16),
                    "model": "glm-5.3",
                    "usage": {
                        "input_tokens": 10,
                        "output_tokens": 2,
                        "cached_tokens": 8,
                    },
                }),
            ),
            (
                Body::Bot {
                    chat: chat(),
                    ghost: Some(Ghost::new(GhostColor::Sky, GhostShape::Tall)),
                    pin: false,
                },
                json!({
                    "kind": "bot",
                    "chat": "02".repeat(16),
                    "ghost": { "color": "sky", "shape": "tall" },
                }),
            ),
            (
                Body::Bot {
                    chat: chat(),
                    ghost: Some(Ghost::new(GhostColor::Sky, GhostShape::Tall)),
                    pin: true,
                },
                json!({
                    "kind": "bot",
                    "chat": "02".repeat(16),
                    "ghost": { "color": "sky", "shape": "tall" },
                    "pin": true,
                }),
            ),
            (
                Body::Bot {
                    chat: chat(),
                    ghost: None,
                    pin: false,
                },
                json!({ "kind": "bot", "chat": "02".repeat(16), "ghost": null }),
            ),
            (
                Body::BotOrder { bots: vec![chat()] },
                json!({ "kind": "bot_order", "bots": ["02".repeat(16)] }),
            ),
            (
                Body::Ack {
                    re: re(),
                    outcome: Outcome::Failed {
                        message: "No such model".to_owned(),
                    },
                    cut: false,
                },
                json!({
                    "kind": "ack",
                    "re": { "writer": "01".repeat(16), "n": 5 },
                    "outcome": { "kind": "failed", "message": "No such model" },
                }),
            ),
            (
                Body::Ack {
                    re: re(),
                    outcome: Outcome::Done,
                    cut: true,
                },
                json!({
                    "kind": "ack",
                    "re": { "writer": "01".repeat(16), "n": 5 },
                    "outcome": { "kind": "done" },
                    "cut": true,
                }),
            ),
            (
                Body::Routine {
                    routine: routine(),
                    re: Some(re()),
                },
                json!({
                    "kind": "routine",
                    "routine": Value::Object(routine_json()),
                    "re": { "writer": "01".repeat(16), "n": 5 },
                }),
            ),
            (
                Body::Prompt(Prompt {
                    system: "You are helpful.".to_owned(),
                    tools: vec![json!({ "type": "function" })],
                }),
                json!({
                    "kind": "prompt",
                    "system": "You are helpful.",
                    "tools": [{ "type": "function" }],
                }),
            ),
            (
                Body::Memory(Memory {
                    home: home(),
                    text: "Likes tea".to_owned(),
                    rest: Map::new(),
                }),
                json!({
                    "kind": "memory",
                    "home": "03".repeat(16),
                    "text": "Likes tea",
                }),
            ),
            (
                Body::About(About {
                    name: Some("Robert".to_owned()),
                    tz: Some("America/New_York".to_owned()),
                    rest: Map::new(),
                }),
                json!({
                    "kind": "about",
                    "name": "Robert",
                    "tz": "America/New_York",
                }),
            ),
            // With neither set, both fields are absent.
            (Body::About(About::default()), json!({ "kind": "about" })),
            (
                Body::Connection {
                    connection: connection(),
                    re: Some(re()),
                },
                json!({
                    "kind": "connection",
                    "connection": {
                        "id": "0d".repeat(16),
                        "home": "03".repeat(16),
                        "provider": "google",
                        "address": "alice@gmail.com",
                        "grants": ["mail", "calendar"],
                        "state": {
                            "kind": "broken",
                            "why": "Google refused its token",
                        },
                    },
                    "re": { "writer": "01".repeat(16), "n": 5 },
                }),
            ),
            (
                Body::Connection {
                    connection: Connection {
                        provider: ConnectionProvider::Dropbox,
                        address: "alice@example.com".to_owned(),
                        grants: vec![Grant::Files],
                        state: ConnectionState::Connected,
                        ..connection()
                    },
                    re: Some(re()),
                },
                json!({
                    "kind": "connection",
                    "connection": {
                        "id": "0d".repeat(16),
                        "home": "03".repeat(16),
                        "provider": "dropbox",
                        "address": "alice@example.com",
                        "grants": ["files"],
                        "state": { "kind": "connected" },
                    },
                    "re": { "writer": "01".repeat(16), "n": 5 },
                }),
            ),
            (
                Body::Connector {
                    connector: connector(),
                    re: None,
                },
                json!({
                    "kind": "connector",
                    "connector": {
                        "id": "0e".repeat(16),
                        "home": "03".repeat(16),
                        "server": "https://mcp.hey.com/mcp",
                        "name": "HEY",
                        "listed": "hey",
                        "tools": [{
                            "name": "list_todos",
                            "title": "List to-dos",
                            "read_only": true,
                            "hash": "0f".repeat(32),
                        }],
                        "state": {
                            "kind": "sign_in",
                            "why": "HEY refused its sign-in",
                        },
                    },
                    "re": null,
                }),
            ),
            (
                Body::Connector {
                    connector: Connector {
                        server: "https://mcp.example.com/".to_owned(),
                        name: "mcp.example.com".to_owned(),
                        listed: None,
                        tools: vec![],
                        state: ConnectorState::Removed { revoked: true },
                        ..connector()
                    },
                    re: Some(re()),
                },
                json!({
                    "kind": "connector",
                    "connector": {
                        "id": "0e".repeat(16),
                        "home": "03".repeat(16),
                        "server": "https://mcp.example.com/",
                        "name": "mcp.example.com",
                        "listed": null,
                        "tools": [],
                        "state": { "kind": "removed", "revoked": true },
                    },
                    "re": { "writer": "01".repeat(16), "n": 5 },
                }),
            ),
            (
                Body::ToolAllow(ToolAllow {
                    home: home(),
                    connector: connector_id(),
                    tools: vec![AllowedTool {
                        name: "list_todos".to_owned(),
                        hash: [15; 32],
                    }],
                    rest: Map::new(),
                }),
                json!({
                    "kind": "tool_allow",
                    "home": "03".repeat(16),
                    "connector": "0e".repeat(16),
                    "tools": [{ "name": "list_todos", "hash": "0f".repeat(32) }],
                }),
            ),
            (
                Body::Deposit(Deposit {
                    key_host: KeyHost {
                        cert_key: vec![4; 65],
                        vm: Some(Sha256Digest::new([5; 32])),
                    },
                    held: Some(HeldDeposit {
                        instance_id: InstanceId::from_array([6; 16]),
                        data_disk_id: DataDiskId::from_array([7; 16]),
                        config_digest: Sha256Digest::new([8; 32]),
                        config_version: 1,
                        deposited_at_secs: 1_000,
                        expires_at_secs: 2_000,
                    }),
                }),
                json!({
                    "kind": "deposit",
                    "key_host": {
                        "cert_key": "04".repeat(65),
                        "vm": "05".repeat(32),
                    },
                    "held": {
                        "instance_id": "06".repeat(16),
                        "data_disk_id": "07".repeat(16),
                        "config_digest": "08".repeat(32),
                        "config_version": 1,
                        "deposited_at": 1_000,
                        "expires_at": 2_000,
                    },
                }),
            ),
            (
                Body::Secret(UserSecret {
                    home: home(),
                    name: "stripe-key".to_owned(),
                    uses: vec![SecretUse::Request, SecretUse::Program],
                    sites: vec!["api.stripe.com".to_owned()],
                }),
                json!({
                    "kind": "secret",
                    "home": "03".repeat(16),
                    "name": "stripe-key",
                    "uses": ["request", "program"],
                    "sites": ["api.stripe.com"],
                }),
            ),
            (
                Body::Secret(UserSecret {
                    home: home(),
                    name: "shop-password".to_owned(),
                    uses: vec![SecretUse::Page],
                    sites: vec!["accounts.example.com".to_owned()],
                }),
                json!({
                    "kind": "secret",
                    "home": "03".repeat(16),
                    "name": "shop-password",
                    "uses": ["page"],
                    "sites": ["accounts.example.com"],
                }),
            ),
            (
                Body::Purged {
                    v: 1,
                    seq: 7,
                    hash: [0xab; 32],
                    was: Box::new(Body::Chat {
                        chat: chat(),
                        home: home(),
                        title: String::new(),
                        model: None,
                        effort: None,
                        level: None,
                        re: None,
                    }),
                },
                json!({
                    "kind": "purged",
                    "v": 1,
                    "seq": 7,
                    "hash": "ab".repeat(32),
                    "was": {
                        "kind": "chat",
                        "chat": "02".repeat(16),
                        "home": "03".repeat(16),
                        "title": "",
                        "model": null,
                        "re": null,
                    },
                }),
            ),
            (
                Body::Purge {
                    seqs: vec![(3, 2), (7, 1)],
                    blobs: vec![BlobHash::from_array([6; 32])],
                },
                json!({
                    "kind": "purge",
                    "seqs": [[3, 2], [7, 1]],
                    "blobs": ["06".repeat(32)],
                }),
            ),
        ];
        for (body, json) in cases {
            assert_round_trips(&body, json);
        }

        // A `memory_entry` of each kind. An `add` that enters no line has
        // no `of`, and an id that names no line has no `line`.
        let entry = EntryId::of_add(re());
        let line = EntryId::of_line(re(), 2);
        let entry_json = json!({ "writer": "01".repeat(16), "n": 5 });
        let line_json = json!({ "writer": "01".repeat(16), "n": 5, "line": 2 });
        let text = "Likes tea".to_owned();
        let ops = [
            (
                EntryOp::Add {
                    text: text.clone(),
                    of: None,
                },
                json!({ "kind": "add", "text": "Likes tea" }),
            ),
            (
                EntryOp::Add {
                    text: text.clone(),
                    of: Some(line),
                },
                json!({ "kind": "add", "text": "Likes tea", "of": line_json }),
            ),
            (
                EntryOp::Change { entry, text },
                json!({
                    "kind": "change",
                    "entry": entry_json,
                    "text": "Likes tea",
                }),
            ),
            (
                EntryOp::Bump { entry: line },
                json!({ "kind": "bump", "entry": line_json }),
            ),
            (
                EntryOp::Remove { entry },
                json!({ "kind": "remove", "entry": entry_json }),
            ),
        ];
        for (op, op_json) in ops {
            let body = Body::MemoryEntry { home: home(), op };
            let json = json!({
                "kind": "memory_entry",
                "home": "03".repeat(16),
                "op": op_json,
            });
            assert_round_trips(&body, json);
        }

        // A request from before runs were in the log is no run.
        let json = json!({
            "kind": "request",
            "home": "03".repeat(16),
            "chat": "02".repeat(16),
            "request": { "kind": "rename", "title": "" },
        });
        let body = serde_json::from_value::<Body>(json).unwrap();
        assert!(matches!(body, Body::Request { run: None, .. }));

        // A later kind, or a reserved one, parses as unknown.
        for kind in ["checkpoint", "from_the_future"] {
            let json = json!({ "kind": kind, "digest": "00" });
            let body = serde_json::from_value::<Body>(json).unwrap();
            assert_eq!(body, Body::Unknown);
        }
        // A husk or a purge that doesn't parse is no record.
        for kind in ["purged", "purge"] {
            let json = json!({ "kind": kind, "digest": "00" });
            serde_json::from_value::<Body>(json).unwrap_err();
        }
    }

    /// A `deposit` record an older release wrote reads the same, of config
    /// version 0, and writes back byte for byte, its times still
    /// lexe.cloud's unix seconds under `deposited_at` and `expires_at`.
    #[test]
    fn a_deposit_an_older_release_wrote_reads_the_same() {
        let instance_id = "06".repeat(16);
        let data_disk_id = "07".repeat(16);
        let config_digest = "08".repeat(32);
        let json = format!(
            "{{\"instance_id\":\"{instance_id}\",\
             \"data_disk_id\":\"{data_disk_id}\",\
             \"config_digest\":\"{config_digest}\",\
             \"deposited_at\":1700000000,\"expires_at\":1702592000}}"
        );
        let held = serde_json::from_str::<HeldDeposit>(&json).unwrap();
        assert_eq!(held.config_version, 0);
        assert_eq!(held.deposited_at_secs, 1_700_000_000);
        assert_eq!(held.expires_at_secs, 1_702_592_000);
        assert_eq!(serde_json::to_string(&held).unwrap(), json);
    }

    /// Pins every payload.
    #[test]
    fn payload_json_snapshots() {
        let cases = [
            (
                Payload::User {
                    text: "Hi".to_owned(),
                    attachments: vec![blob()],
                    author: writer(),
                    from: Some(re()),
                    tz: None,
                },
                json!({
                    "kind": "user",
                    "text": "Hi",
                    "attachments": [blob_json()],
                    "author": "01".repeat(16),
                    "from": { "writer": "01".repeat(16), "n": 5 },
                }),
            ),
            (
                Payload::User {
                    text: "Hi".to_owned(),
                    attachments: vec![],
                    author: writer(),
                    from: None,
                    tz: Some("Europe/Berlin".to_owned()),
                },
                json!({
                    "kind": "user",
                    "text": "Hi",
                    "attachments": [],
                    "author": "01".repeat(16),
                    "from": null,
                    "tz": "Europe/Berlin",
                }),
            ),
            (
                Payload::Assistant {
                    text: "Hello".to_owned(),
                    reasoning: Some("Greet back".to_owned()),
                    model: ModelId::from("glm-5.3"),
                    usage: Some(Usage {
                        input_tokens: 10,
                        output_tokens: 2,
                        cached_tokens: 8,
                    }),
                },
                json!({
                    "kind": "assistant",
                    "text": "Hello",
                    "reasoning": "Greet back",
                    "model": "glm-5.3",
                    "usage": {
                        "input_tokens": 10,
                        "output_tokens": 2,
                        "cached_tokens": 8,
                    },
                }),
            ),
            (
                Payload::ToolCall {
                    call: "call_1".to_owned(),
                    name: "pay".to_owned(),
                    input: "{\"sats\": 1000}".to_owned(),
                    gate: Some(Gate::SignedApproval),
                    reason: None,
                    preview: None,
                },
                json!({
                    "kind": "tool_call",
                    "call": "call_1",
                    "name": "pay",
                    "input": "{\"sats\": 1000}",
                    "gate": "signed_approval",
                }),
            ),
            (
                Payload::ToolCall {
                    call: "call_2".to_owned(),
                    name: "shell".to_owned(),
                    input: "{\"command\": \"ls\"}".to_owned(),
                    gate: Some(Gate::Approval),
                    reason: Some(GateReason::Exposed),
                    preview: None,
                },
                json!({
                    "kind": "tool_call",
                    "call": "call_2",
                    "name": "shell",
                    "input": "{\"command\": \"ls\"}",
                    "gate": "approval",
                    "reason": "exposed",
                }),
            ),
            (
                Payload::ToolCall {
                    call: "call_3".to_owned(),
                    name: "shell".to_owned(),
                    input: "{\"command\": \"ls\"}".to_owned(),
                    gate: Some(Gate::Approval),
                    reason: Some(GateReason::Unsandboxed),
                    preview: None,
                },
                json!({
                    "kind": "tool_call",
                    "call": "call_3",
                    "name": "shell",
                    "input": "{\"command\": \"ls\"}",
                    "gate": "approval",
                    "reason": "unsandboxed",
                }),
            ),
            (
                Payload::ToolCall {
                    call: "call_4".to_owned(),
                    name: "request_folder".to_owned(),
                    input: "{\"path\": \"~/.ssh\"}".to_owned(),
                    gate: Some(Gate::Approval),
                    reason: Some(GateReason::ShareGuarded),
                    preview: None,
                },
                json!({
                    "kind": "tool_call",
                    "call": "call_4",
                    "name": "request_folder",
                    "input": "{\"path\": \"~/.ssh\"}",
                    "gate": "approval",
                    "reason": "share_guarded",
                }),
            ),
            (
                Payload::ToolCall {
                    call: "call_5".to_owned(),
                    name: "delete_event".to_owned(),
                    input: "{\"id\": \"e1\", \"notify\": true}".to_owned(),
                    gate: Some(Gate::SignedApproval),
                    reason: None,
                    preview: Some(
                        "“Sync”, Fri, Dec 18, 2026, 3:00 PM\nDeletes it"
                            .to_owned(),
                    ),
                },
                json!({
                    "kind": "tool_call",
                    "call": "call_5",
                    "name": "delete_event",
                    "input": "{\"id\": \"e1\", \"notify\": true}",
                    "gate": "signed_approval",
                    "preview": "“Sync”, Fri, Dec 18, 2026, 3:00 PM\nDeletes it",
                }),
            ),
            (
                Payload::ToolCall {
                    call: "call_6".to_owned(),
                    name: "browser_click".to_owned(),
                    input: "{\"pays\": true}".to_owned(),
                    gate: Some(Gate::SignedApproval),
                    reason: Some(GateReason::Pays),
                    preview: None,
                },
                json!({
                    "kind": "tool_call",
                    "call": "call_6",
                    "name": "browser_click",
                    "input": "{\"pays\": true}",
                    "gate": "signed_approval",
                    "reason": "pays",
                }),
            ),
            (
                Payload::Approval {
                    call: node_id(),
                    allow: true,
                    sig: Some(ed25519::Signature::new([10; 64])),
                },
                json!({
                    "kind": "approval",
                    "call": "04".repeat(16),
                    "allow": true,
                    "sig": "0a".repeat(64),
                }),
            ),
            (
                Payload::ToolResult {
                    call: "call_1".to_owned(),
                    output: vec![
                        Part::Text {
                            text: "a.txt".to_owned(),
                        },
                        Part::Blob { blob: blob() },
                    ],
                    is_error: false,
                },
                json!({
                    "kind": "tool_result",
                    "call": "call_1",
                    "output": [
                        { "kind": "text", "text": "a.txt" },
                        { "kind": "blob", "blob": blob_json() },
                    ],
                    "is_error": false,
                }),
            ),
            (
                Payload::Summary {
                    text: "So far".to_owned(),
                },
                json!({ "kind": "summary", "text": "So far" }),
            ),
            (
                Payload::Effect {
                    what: "Paid an invoice".to_owned(),
                    detail: json!({ "sats": 1000 }),
                },
                json!({
                    "kind": "effect",
                    "what": "Paid an invoice",
                    "detail": { "sats": 1000 },
                }),
            ),
        ];
        for (payload, json) in cases {
            assert_round_trips(&payload, json);
        }
        let later = json!({ "kind": "image", "blob": blob_json() });
        let payload = serde_json::from_value::<Payload>(later).unwrap();
        assert_eq!(payload, Payload::Unknown);
        assert_eq!(
            serde_json::to_value(Gate::Approval).unwrap(),
            json!("approval")
        );

        let outcomes = [
            (Outcome::Done, json!({ "kind": "done" })),
            (Outcome::Stopped, json!({ "kind": "stopped" })),
            (Outcome::NoCredit, json!({ "kind": "no_credit" })),
            (
                Outcome::Steps { steps: 200 },
                json!({ "kind": "steps", "steps": 200 }),
            ),
        ];
        for (outcome, json) in outcomes {
            assert_round_trips(&outcome, json);
        }
    }

    /// An older device's settings, which have no `send`, read as `ask`, with
    /// memory on and the model not fixed, and a copy leaves all three out,
    /// as does one of settings set to `ask`, or with the model not fixed.
    #[test]
    fn settings_without_send_ask() {
        let older = json!({
            "model": null,
            "mode": "auto",
            "unattended": false,
            "wallet_budget": null,
        });
        let settings = serde_json::from_value::<Settings>(older.clone());
        let settings = settings.unwrap();
        assert_eq!(*settings.send, SendMode::Ask);
        assert!(settings.memory);
        assert!(!settings.model_fixed);
        assert_eq!(serde_json::to_value(&settings).unwrap(), older);

        let mut asked = older.clone();
        asked["send"] = json!("ask");
        let settings = serde_json::from_value::<Settings>(asked).unwrap();
        assert_eq!(*settings.send, SendMode::Ask);
        assert_eq!(serde_json::to_value(&settings).unwrap(), older);

        let mut unfixed = older.clone();
        unfixed["model_fixed"] = json!(false);
        let settings = serde_json::from_value::<Settings>(unfixed).unwrap();
        assert!(!settings.model_fixed);
        assert_eq!(serde_json::to_value(&settings).unwrap(), older);
    }

    /// Settings without an effort are written byte for byte as before
    /// efforts, and those with one keep it through an older device's copy.
    #[test]
    fn an_older_device_keeps_the_settings_effort() {
        /// [`Settings`] before efforts, in part.
        #[derive(Serialize, Deserialize)]
        struct Older {
            model: Option<ModelId>,
            #[serde(flatten)]
            rest: Map<String, Value>,
        }
        let older = r#"{"model":"glm-5.3","model_fixed":true,"mode":"ask","send":"auto","unattended":true,"wallet_budget":null}"#;
        let settings = serde_json::from_str::<Settings>(older).unwrap();
        assert_eq!(settings.effort, None);
        assert_eq!(serde_json::to_string(&settings).unwrap(), older);

        let with_effort = Settings {
            effort: Some(Effort::from("high")),
            ..settings
        };
        let json = serde_json::to_value(&with_effort).unwrap();
        assert_eq!(json["effort"], "high");
        let mut copy = serde_json::from_value::<Older>(json).unwrap();
        copy.model = None;
        let copy = serde_json::to_value(&copy).unwrap();
        let expected = Settings {
            model: None,
            ..with_effort
        };
        assert_eq!(serde_json::from_value::<Settings>(copy).unwrap(), expected);
    }

    /// Settings whose effort isn't fixed are written byte for byte as before
    /// `effort_fixed`, and those whose effort is keep that through an older
    /// device's copy.
    #[test]
    fn an_older_device_keeps_the_settings_effort_fixed() {
        /// [`Settings`] before `effort_fixed`, in part.
        #[derive(Serialize, Deserialize)]
        struct Older {
            effort: Option<Effort>,
            #[serde(flatten)]
            rest: Map<String, Value>,
        }
        let older = r#"{"model":"glm-5.3","model_fixed":true,"effort":"high","mode":"ask","send":"auto","unattended":true,"wallet_budget":null}"#;
        let settings = serde_json::from_str::<Settings>(older).unwrap();
        assert!(!settings.effort_fixed);
        assert_eq!(serde_json::to_string(&settings).unwrap(), older);

        let fixed = Settings {
            effort_fixed: true,
            ..settings
        };
        let json = serde_json::to_value(&fixed).unwrap();
        assert_eq!(json["effort_fixed"], true);
        let mut copy = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(copy.rest["effort_fixed"], true);
        copy.effort = Some(Effort::from("max"));
        let copy = serde_json::to_value(&copy).unwrap();
        let expected = Settings {
            effort: Some(Effort::from("max")),
            ..fixed
        };
        assert_eq!(serde_json::from_value::<Settings>(copy).unwrap(), expected);
    }

    /// A copy of a record that a later writer extended, with fields and
    /// kinds this version doesn't know, writes back what it read, while
    /// this version reads those kinds as unknown.
    #[test]
    fn copies_keep_what_a_later_writer_added() {
        fn copy<T: Serialize + de::DeserializeOwned>(later: &Value) -> T {
            let read = serde_json::from_value::<T>(later.clone()).unwrap();
            assert_eq!(serde_json::to_value(&read).unwrap(), *later);
            read
        }

        let mut later = json!({
            "home": "03".repeat(16),
            "home_kind": "satellite",
            "name": "Orbit",
            "pk": "0c".repeat(32),
            "retired": false,
            "color": "teal",
        });
        assert_eq!(*copy::<Home>(&later).home_kind, HomeKind::Unknown);
        // In a record's body, beside the body's own tag.
        later["kind"] = json!("home");
        copy::<Body>(&later);

        let later = json!({
            "model": null,
            "mode": "yolo",
            "send": "drafts_only",
            "unattended": true,
            "wallet_budget": { "per_day_sat": 10, "per_week_sat": 50 },
            "theme": "dark",
        });
        let settings = copy::<Settings>(&later);
        assert_eq!(*settings.mode, Mode::Unknown);
        assert_eq!(*settings.send, SendMode::Unknown);
        let budget = settings.wallet_budget.as_deref();
        assert_eq!(budget, Some(&WalletBudget { per_day_sat: 10 }));

        let mut later = blob_json();
        later["thumbnail"] = json!({ "hash": "07".repeat(32) });
        copy::<BlobRef>(&later);

        let later = json!({
            "kind": "memory",
            "home": "03".repeat(16),
            "text": "Likes tea",
            "pinned": ["Likes tea"],
        });
        copy::<Body>(&later);

        let later = json!({
            "kind": "about",
            "name": "Robert",
            "color": "teal",
        });
        copy::<Body>(&later);

        let mut later = Value::Object(routine_json());
        later["schedule"] = json!({ "kind": "sunrise", "lat": 52 });
        later["color"] = json!("teal");
        assert_eq!(*copy::<Routine>(&later).schedule, Schedule::Unknown);
        // A kind this version knows, with a field it doesn't.
        later["schedule"] = json!({
            "kind": "cron",
            "expr": "0 9 * * *",
            "tz": "UTC",
            "jitter": 5,
        });
        copy::<Routine>(&later);
    }

    /// A newer writer's kinds, nested anywhere, parse as unknown, so that
    /// an older reader takes the record and doesn't freeze the chat.
    #[test]
    fn nested_kinds_from_the_future_parse_as_unknown() {
        fn future<T: for<'de> Deserialize<'de>>(value: Value) -> T {
            serde_json::from_value(value).unwrap()
        }
        assert_eq!(future::<HomeKind>(json!("satellite")), HomeKind::Unknown);
        assert_eq!(future::<Mode>(json!("yolo")), Mode::Unknown);
        assert_eq!(future::<SendMode>(json!("later")), SendMode::Unknown);
        assert_eq!(future::<Gate>(json!("biometric")), Gate::Unknown);
        assert_eq!(
            future::<GateReason>(json!("forwarded")),
            GateReason::Unknown
        );
        assert_eq!(
            future::<Schedule>(json!({ "kind": "sunrise", "lat": 52 })),
            Schedule::Unknown,
        );
        assert_eq!(
            future::<Outcome>(json!({ "kind": "paused", "until": 9 })),
            Outcome::Unknown,
        );
        assert_eq!(
            future::<ConnectionProvider>(json!("fastmail")),
            ConnectionProvider::Unknown,
        );
        assert_eq!(future::<Grant>(json!("contacts")), Grant::Unknown);
        assert_eq!(
            future::<ConnectionState>(json!({ "kind": "paused", "until": 9 })),
            ConnectionState::Unknown,
        );
        assert_eq!(
            future::<EntryOp>(json!({ "kind": "pin", "entry": "k3f" })),
            EntryOp::Unknown,
        );
        let later = json!({
            "id": "0d".repeat(16),
            "home": "03".repeat(16),
            "provider": "fastmail",
            "address": "alice@fastmail.com",
            "grants": ["mail", "contacts"],
            "state": { "kind": "paused", "until": 9 },
            "label": "Personal",
        });
        assert_eq!(
            future::<Connection>(later),
            Connection {
                provider: ConnectionProvider::Unknown,
                address: "alice@fastmail.com".to_owned(),
                grants: vec![Grant::Mail, Grant::Unknown],
                state: ConnectionState::Unknown,
                ..connection()
            },
        );

        // A whole record whose nested kinds are a later version's.
        let json = json!({
            "v": 1,
            "epoch": 0,
            "writer": "01".repeat(16),
            "n": 0,
            "at": 0,
            "body": {
                "kind": "node",
                "id": "04".repeat(16),
                "chat": "02".repeat(16),
                "parent": null,
                "at": 0,
                "re": null,
                "payload": {
                    "kind": "tool_result",
                    "call": "call_1",
                    "output": [{ "kind": "video", "frames": 3 }],
                    "is_error": false,
                },
                "harness": null,
                "signature": "from the future",
            },
        });
        let record = serde_json::from_value::<Record>(json).unwrap();
        let Body::Node(node) = record.body else {
            panic!("Not a node");
        };
        let Payload::ToolResult { output, .. } = node.payload else {
            panic!("Not a result");
        };
        assert_eq!(output, [Part::Unknown]);
    }

    /// A device behind its homes' release, older than `steps`, takes a turn
    /// stopped at its bound as an outcome it doesn't know.
    #[test]
    fn an_older_reader_takes_steps_as_unknown() {
        /// [`Outcome`] before `steps`.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Done,
            Stopped,
            Failed {
                message: String,
            },
            NoCredit,
            #[serde(other)]
            Unknown,
        }
        let steps = Outcome::Steps { steps: 100 };
        let json = serde_json::to_value(steps).unwrap();
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read, Older::Unknown);
    }

    /// A home from before `after_stop` reads a `send` that names a stop as
    /// a message with none.
    #[test]
    fn an_older_home_reads_a_send_after_a_stop() {
        /// [`Request`] before `after_stop`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Send {
                text: String,
                attachments: Vec<BlobRef>,
                #[serde(default)]
                tz: Option<String>,
            },
        }
        let send = Request::Send {
            text: "And this".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: Some(re()),
            continues: false,
        };
        let json = serde_json::to_value(send).unwrap();
        let read = serde_json::from_value::<Older>(json).unwrap();
        let plain = Older::Send {
            text: "And this".to_owned(),
            attachments: Vec::new(),
            tz: None,
        };
        assert_eq!(read, plain);
    }

    /// A send without the mark is, byte for byte, the one a device from
    /// before `continues` writes, and a marked one's is that with a field
    /// more, which a reader from before it skips.
    #[test]
    fn an_older_reader_skips_a_sends_continues() {
        /// [`Request`] before `continues`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Send {
                text: String,
                attachments: Vec<BlobRef>,
                #[serde(default)]
                tz: Option<String>,
                #[serde(default)]
                after_stop: Option<RecordRef>,
            },
        }
        let older = r#"{"kind":"send","text":"Continue","attachments":[]}"#;
        let marked = concat!(
            r#"{"kind":"send","text":"Continue","attachments":[],"#,
            r#""continues":true}"#,
        );
        for (continues, expected) in [(false, older), (true, marked)] {
            let send = Request::Send {
                text: "Continue".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues,
            };
            let json = serde_json::to_string(&send).unwrap();
            assert_eq!(json, expected);
            let read = serde_json::from_str::<Older>(&json).unwrap();
            let plain = Older::Send {
                text: "Continue".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
            };
            assert_eq!(read, plain);
        }
    }

    /// A send from before `continues`, which says nothing of it, reads as
    /// the user's own message.
    #[test]
    fn a_send_from_before_the_mark_does_not_continue() {
        let older = json!({
            "kind": "send",
            "text": "Continue",
            "attachments": [],
        });
        let read = serde_json::from_value::<Request>(older).unwrap();
        let expected = Request::Send {
            text: "Continue".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        assert_eq!(read, expected);
    }

    /// A reader from before `about` counts the record as a kind it doesn't
    /// know, and skips it.
    #[test]
    fn an_older_reader_skips_about() {
        /// [`Body`] before `about`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Memory(Memory),
            #[serde(other)]
            Unknown,
        }
        let about = Body::About(About {
            name: Some("Robert".to_owned()),
            tz: None,
            rest: Map::new(),
        });
        let json = serde_json::to_value(about).unwrap();
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read, Older::Unknown);
    }

    /// A reader from before `read` takes the record as a kind it doesn't
    /// know, which it counts and skips.
    #[test]
    fn an_older_reader_skips_read() {
        /// [`Body`] before `read`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Delete {
                chat: ChatId,
            },
            #[serde(other)]
            Unknown,
        }
        let read = Body::Read {
            chat: chat(),
            seen: 7,
        };
        let json = serde_json::to_value(read).unwrap();
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read, Older::Unknown);
    }

    /// A reader from before `pays` takes a call's reason as one it
    /// doesn't know, which it gives no words, and still has the call's
    /// gate, so that it shows the approval.
    #[test]
    fn an_older_reader_reads_pays_as_unknown() {
        /// [`GateReason`] before `pays`.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum OlderReason {
            Exposed,
            Unsandboxed,
            Share,
            ShareGuarded,
            #[serde(other)]
            Unknown,
        }
        /// [`Payload::ToolCall`] before it, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        struct Older {
            gate: Option<Gate>,
            reason: Option<OlderReason>,
        }
        let call = Payload::ToolCall {
            call: "call_1".to_owned(),
            name: "browser_click".to_owned(),
            input: "{}".to_owned(),
            gate: Some(Gate::SignedApproval),
            reason: Some(GateReason::Pays),
            preview: None,
        };
        let json = serde_json::to_value(call).unwrap();
        let read = serde_json::from_value::<Older>(json).unwrap();
        let unknown = Older {
            gate: Some(Gate::SignedApproval),
            reason: Some(OlderReason::Unknown),
        };
        assert_eq!(read, unknown);
    }

    /// A reader from before `bot` takes the record as a kind it doesn't
    /// know, which it counts and skips, so that it shows a bot as a chat.
    #[test]
    fn an_older_reader_skips_bot() {
        /// [`Body`] before `bot`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Delete {
                chat: ChatId,
            },
            #[serde(other)]
            Unknown,
        }
        let ghost = Ghost::new(GhostColor::Lime, GhostShape::Round);
        for ghost in [Some(ghost), None] {
            let bot = Body::Bot {
                chat: chat(),
                ghost,
                pin: false,
            };
            let json = serde_json::to_value(bot).unwrap();
            let read = serde_json::from_value::<Older>(json).unwrap();
            assert_eq!(read, Older::Unknown);
        }
    }

    /// A reader from before pins reads a pinned bot as a bot.
    #[test]
    fn an_older_reader_ignores_a_pin() {
        /// [`Body`] before pins, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Bot {
                chat: ChatId,
                ghost: Option<Ghost>,
            },
            #[serde(other)]
            Unknown,
        }
        let ghost = Some(Ghost::new(GhostColor::Lime, GhostShape::Round));
        let bot = Body::Bot {
            chat: chat(),
            ghost: ghost.clone(),
            pin: true,
        };
        let json = serde_json::to_value(bot).unwrap();
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(
            read,
            Older::Bot {
                chat: chat(),
                ghost
            }
        );
    }

    /// A reader from before levels reads a chat's record without its level,
    /// and a reader now reads one from before as naming none.
    #[test]
    fn an_older_reader_skips_a_level() {
        /// [`Body`] before levels, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Chat {
                chat: ChatId,
                title: String,
                model: Option<ModelId>,
            },
            #[serde(other)]
            Unknown,
        }
        let leveled = Body::Chat {
            chat: chat(),
            home: home(),
            title: "Cats".to_owned(),
            model: None,
            effort: None,
            level: Some(PrivacyLevel::Tee),
            re: None,
        };
        let json = serde_json::to_value(leveled).unwrap();
        assert_eq!(json["level"], json!("tee"));
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(
            read,
            Older::Chat {
                chat: chat(),
                title: "Cats".to_owned(),
                model: None,
            }
        );

        let older = json!({
            "kind": "chat",
            "chat": "02".repeat(16),
            "home": "03".repeat(16),
            "title": "Cats",
            "model": null,
            "re": null,
        });
        let read = serde_json::from_value::<Body>(older).unwrap();
        assert!(matches!(read, Body::Chat { level: None, .. }));
    }

    /// A reader from before efforts reads a chat's record without its
    /// effort, and a reader now reads one from before as naming none.
    #[test]
    fn an_older_reader_skips_an_effort() {
        /// [`Body`] before efforts, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Chat {
                chat: ChatId,
                title: String,
                model: Option<ModelId>,
                level: Option<PrivacyLevel>,
            },
            #[serde(other)]
            Unknown,
        }
        let with_effort = Body::Chat {
            chat: chat(),
            home: home(),
            title: "Cats".to_owned(),
            model: None,
            effort: Some(Effort::from("high")),
            level: Some(PrivacyLevel::Tee),
            re: None,
        };
        let json = serde_json::to_value(with_effort).unwrap();
        assert_eq!(json["effort"], json!("high"));
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(
            read,
            Older::Chat {
                chat: chat(),
                title: "Cats".to_owned(),
                model: None,
                level: Some(PrivacyLevel::Tee),
            }
        );

        let older = json!({
            "kind": "chat",
            "chat": "02".repeat(16),
            "home": "03".repeat(16),
            "title": "Cats",
            "model": null,
            "level": "tee",
            "re": null,
        });
        let read = serde_json::from_value::<Body>(older.clone()).unwrap();
        assert!(matches!(read, Body::Chat { effort: None, .. }));
        assert_eq!(serde_json::to_value(read).unwrap(), older);
    }

    /// The ack of a turn that isn't cut off is, byte for byte, the one a
    /// home from before `cut` writes, and a cut one's is that with a field
    /// more, which a reader from before it skips.
    #[test]
    fn an_older_reader_skips_an_acks_cut() {
        /// [`Body`] before `cut`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Ack {
                re: RecordRef,
                outcome: Outcome,
            },
            #[serde(other)]
            Unknown,
        }
        const RE: &str =
            r#"{"writer":"01010101010101010101010101010101","n":5}"#;
        let failed = Outcome::Failed {
            message: "No answer".to_owned(),
        };
        let cases = [
            (Outcome::Done, r#"{"kind":"done"}"#),
            (failed, r#"{"kind":"failed","message":"No answer"}"#),
        ];
        for (outcome, ended) in cases {
            let older =
                format!(r#"{{"kind":"ack","re":{RE},"outcome":{ended}}}"#);
            let with_cut = format!(
                r#"{{"kind":"ack","re":{RE},"outcome":{ended},"cut":true}}"#
            );
            for (cut, expected) in [(false, older), (true, with_cut)] {
                let ack = Body::Ack {
                    re: re(),
                    outcome: outcome.clone(),
                    cut,
                };
                let json = serde_json::to_string(&ack).unwrap();
                assert_eq!(json, expected);
                let read = serde_json::from_str::<Older>(&json).unwrap();
                let outcome = outcome.clone();
                assert_eq!(read, Older::Ack { re: re(), outcome });
            }
        }
    }

    /// An ack from a home from before `cut`, which says nothing of it, reads
    /// as one of a turn that isn't cut off.
    #[test]
    fn an_older_homes_ack_reads_as_not_cut() {
        let older = json!({
            "kind": "ack",
            "re": { "writer": "01".repeat(16), "n": 5 },
            "outcome": { "kind": "done" },
        });
        let read = serde_json::from_value::<Body>(older).unwrap();
        let expected = Body::Ack {
            re: re(),
            outcome: Outcome::Done,
            cut: false,
        };
        assert_eq!(read, expected);
    }

    /// A reader from before `bot_order` takes the record as a kind it
    /// doesn't know, which it counts and skips, so that it shows pinned bots
    /// in the order they were pinned.
    #[test]
    fn an_older_reader_skips_bot_order() {
        /// [`Body`] before `bot_order`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Bot {
                chat: ChatId,
                ghost: Option<Ghost>,
            },
            #[serde(other)]
            Unknown,
        }
        let order = Body::BotOrder { bots: vec![chat()] };
        let json = serde_json::to_value(order).unwrap();
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read, Older::Unknown);
    }

    /// A reader from before connectors takes their records as kinds it
    /// doesn't know, which it counts and skips.
    #[test]
    fn an_older_reader_skips_connectors() {
        /// [`Body`] before connectors, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Delete {
                chat: ChatId,
            },
            #[serde(other)]
            Unknown,
        }
        let allow = ToolAllow {
            home: home(),
            connector: connector_id(),
            tools: vec![],
            rest: Map::new(),
        };
        let bodies = [
            Body::Connector {
                connector: connector(),
                re: None,
            },
            Body::ToolAllow(allow),
        ];
        for body in bodies {
            let json = serde_json::to_value(body).unwrap();
            let read = serde_json::from_value::<Older>(json).unwrap();
            assert_eq!(read, Older::Unknown);
        }
    }

    /// A reader from before privacy edits skips them, leaving the
    /// settings it reads unchanged.
    #[test]
    fn an_older_reader_skips_privacy() {
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Settings {
                model: Option<ModelId>,
            },
            #[serde(other)]
            Unknown,
        }
        let body = Body::Privacy(Privacy::V1 {
            after: None,
            change: PrivacyChange::TeeOnly(false),
        });
        let json = serde_json::to_value(body).unwrap();
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read, Older::Unknown);
    }

    /// A reader from before `memory_entry` counts the record as a kind it
    /// doesn't know, and skips it: it goes on showing the home's latest
    /// `memory` record as the whole memory.
    #[test]
    fn an_older_reader_skips_memory_entries() {
        /// [`Body`] before `memory_entry`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Memory(Memory),
            #[serde(other)]
            Unknown,
        }
        let ops = [
            EntryOp::Add {
                text: "Likes tea".to_owned(),
                of: Some(EntryId::of_line(re(), 0)),
            },
            EntryOp::Remove {
                entry: EntryId::of_add(re()),
            },
        ];
        for op in ops {
            let body = Body::MemoryEntry { home: home(), op };
            let json = serde_json::to_value(body).unwrap();
            let read = serde_json::from_value::<Older>(json).unwrap();
            assert_eq!(read, Older::Unknown);
        }
    }

    /// A reader from before `usage` takes the record as a kind it doesn't
    /// know, which it counts and skips, so that its figures leave the call
    /// out.
    #[test]
    fn an_older_reader_skips_usage() {
        /// [`Body`] before `usage`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Delete {
                chat: ChatId,
            },
            #[serde(other)]
            Unknown,
        }
        let usage = Body::Usage {
            chat: chat(),
            node: node_id(),
            model: ModelId::from("glm-5.3"),
            usage: Usage::default(),
        };
        let json = serde_json::to_value(usage).unwrap();
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read, Older::Unknown);
    }

    /// A connector from a later release keeps the fields this one doesn't
    /// know, and reads a state it doesn't know as unknown.
    #[test]
    fn a_later_connector_reads_as_far_as_it_can() {
        let mut json = serde_json::to_value(connector()).unwrap();
        json["state"] = json!({ "kind": "unknown_paused" });
        json["unknown_field"] = json!(1);
        let read = serde_json::from_value::<Connector>(json).unwrap();
        assert_eq!(read.state, ConnectorState::Unknown);
        assert_eq!(
            read.rest,
            Map::from_iter([("unknown_field".into(), json!(1))])
        );
    }

    /// A tool's `always_asks` reads as unknown from a home before it, and a
    /// reader before it reads the tool without it.
    #[test]
    fn a_tools_always_asks_is_unknown_from_an_older_home() {
        /// [`ConnectorTool`] before `always_asks`.
        #[derive(Debug, PartialEq, Deserialize)]
        struct Older {
            name: String,
            read_only: bool,
        }
        let older = serde_json::to_value(&connector().tools[0]).unwrap();
        assert_eq!(older.get("always_asks"), None);
        let read = serde_json::from_value::<ConnectorTool>(older).unwrap();
        assert_eq!(read.always_asks, None);

        let tool = ConnectorTool {
            always_asks: Some(true),
            ..read
        };
        let json = serde_json::to_value(&tool).unwrap();
        assert_eq!(json["always_asks"], json!(true));
        let read = serde_json::from_value::<ConnectorTool>(json.clone());
        assert_eq!(read.unwrap(), tool);
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(
            read,
            Older {
                name: "list_todos".to_owned(),
                read_only: true,
            }
        );
    }

    /// Both known values round-trip, and an older record omits the field.
    #[test]
    fn a_tools_sends_round_trips_when_known() {
        let older = serde_json::to_value(&connector().tools[0]).unwrap();
        assert_eq!(older.get("sends"), None);
        let mut tool = serde_json::from_value::<ConnectorTool>(older).unwrap();
        assert_eq!(tool.sends, None);

        for sends in [false, true] {
            tool.sends = Some(sends);
            let json = serde_json::to_value(&tool).unwrap();
            assert_eq!(json["sends"], sends);
            assert_eq!(
                serde_json::from_value::<ConnectorTool>(json).unwrap(),
                tool
            );
        }
    }

    /// A reader takes a name as a label, and a time zone only if it may be
    /// an IANA name.
    #[test]
    fn about_readers_clean_what_they_read() {
        let about = |name: &str, tz: &str| About {
            name: Some(name.to_owned()),
            tz: Some(tz.to_owned()),
            rest: Map::new(),
        };
        let read = about(" Ro\u{202E}bert\n ", "America/Port-au-Prince");
        assert_eq!(read.shown_name().as_deref(), Some("Robert"));
        assert_eq!(read.zone(), Some("America/Port-au-Prince"));
        assert_eq!(about("x", "Etc/GMT+5").zone(), Some("Etc/GMT+5"));

        let long = "a".repeat(About::MAX_NAME_CHARS + 5);
        let cut = "a".repeat(About::MAX_NAME_CHARS);
        assert_eq!(about(&long, "UTC").shown_name(), Some(cut));
        assert_eq!(about(" \u{200B} ", "UTC").shown_name(), None);
        let long_zone = format!("Europe/{}", "a".repeat(MAX_ZONE_LEN));
        for tz in ["", "Europe/Berlin\u{202E}", "Europe Berlin", &long_zone] {
            assert_eq!(about("x", tz).zone(), None, "{tz:?}");
        }
        assert_eq!(About::default().shown_name(), None);
        assert_eq!(About::default().zone(), None);
    }

    /// An older writer's records, which lack a field added since, parse
    /// with its default.
    #[test]
    fn an_older_writers_fields_parse_as_defaults() {
        let mut old = routine_json();
        old.remove("auto");
        let body = json!({ "kind": "routine", "routine": old, "re": null });
        let body = serde_json::from_value::<Body>(body).unwrap();
        let routine = Routine {
            auto: false,
            ..routine()
        };
        assert_eq!(body, Body::Routine { routine, re: None });

        let old = json!({
            "kind": "tool_call",
            "call": "call_1",
            "name": "shell",
            "input": "{}",
            "gate": "approval",
        });
        let payload = serde_json::from_value::<Payload>(old).unwrap();
        assert!(matches!(payload, Payload::ToolCall { reason: None, .. }));
    }

    /// A reader ignores the fields of a payload that it doesn't know, so one
    /// from before a tool call's `reason` takes a call that has one.
    #[test]
    fn a_newer_writers_fields_are_ignored() {
        let call = Payload::ToolCall {
            call: "call_1".to_owned(),
            name: "shell".to_owned(),
            input: "{}".to_owned(),
            gate: Some(Gate::Approval),
            reason: Some(GateReason::Exposed),
            preview: None,
        };
        let mut later = serde_json::to_value(&call).unwrap();
        later["origin"] = json!({ "kind": "mail", "from": "a@example.com" });
        assert_eq!(serde_json::from_value::<Payload>(later).unwrap(), call);
    }

    /// A routine's name passes both ways between readers from before it and
    /// after: a reader from before keeps it with the fields it doesn't know,
    /// and writes it back as it came, and one after reads its absence as
    /// none.
    #[test]
    fn a_routines_name_passes_between_older_and_newer_readers() {
        /// A routine as it was before names.
        #[derive(Debug, Serialize, Deserialize)]
        struct Older {
            id: RoutineId,
            home: HomeId,
            schedule: Lossless<Schedule>,
            prompt: String,
            chat: Option<ChatId>,
            enabled: bool,
            #[serde(default)]
            auto: bool,
            deleted: bool,
            #[serde(flatten)]
            rest: Map<String, Value>,
        }
        let named = Routine {
            name: Some("Inbox".to_owned()),
            ..routine()
        };

        // An older device turns it off, and writes it back.
        let json = serde_json::to_value(&named).unwrap();
        assert_eq!(json["name"], "Inbox");
        let mut read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read.rest["name"], "Inbox");
        read.enabled = false;
        let back = serde_json::to_value(&read).unwrap();
        let back = serde_json::from_value::<Routine>(back).unwrap();
        let off = Routine {
            enabled: false,
            ..named
        };
        assert_eq!(back, off);

        // One without a name is as before, to both.
        let json = serde_json::to_value(routine()).unwrap();
        assert!(json.get("name").is_none());
        let older = serde_json::from_value::<Older>(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&older).unwrap(), json);
        assert_eq!(serde_json::from_value::<Routine>(json).unwrap(), routine());
    }

    /// A routine's own chat passes both ways between readers from before it
    /// and after: a reader from before keeps it with the fields it doesn't
    /// know, and one after reads its absence as none, and keeps the fields
    /// in it that a later version adds.
    #[test]
    fn a_routines_own_chat_passes_between_older_and_newer_readers() {
        /// A routine as it was before own chats.
        #[derive(Debug, Serialize, Deserialize)]
        struct Older {
            id: RoutineId,
            home: HomeId,
            schedule: Lossless<Schedule>,
            prompt: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            name: Option<String>,
            chat: Option<ChatId>,
            enabled: bool,
            #[serde(default)]
            auto: bool,
            deleted: bool,
            #[serde(flatten)]
            rest: Map<String, Value>,
        }
        let later = json!({ "name": "Plants", "pinned": true });
        let own = serde_json::from_value::<OwnChat>(later.clone()).unwrap();
        assert_eq!(own.name.as_deref(), Some("Plants"));
        let owning = Routine {
            own_chat: Some(own.into()),
            ..routine()
        };

        // An older device turns it off, and writes it back.
        let json = serde_json::to_value(&owning).unwrap();
        assert_eq!(json["own_chat"], later);
        let mut read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read.rest["own_chat"], later);
        read.enabled = false;
        let back = serde_json::to_value(&read).unwrap();
        let back = serde_json::from_value::<Routine>(back).unwrap();
        let off = Routine {
            enabled: false,
            ..owning
        };
        assert_eq!(back, off);

        // One with no name for it is an empty object, and one with no chat
        // of its own is as before.
        let unnamed = Routine {
            own_chat: Some(Box::default()),
            ..routine()
        };
        let json = serde_json::to_value(&unnamed).unwrap();
        assert_eq!(json["own_chat"], json!({}));
        assert_eq!(serde_json::from_value::<Routine>(json).unwrap(), unnamed);
        let json = serde_json::to_value(routine()).unwrap();
        assert!(json.get("own_chat").is_none());
        assert_eq!(serde_json::from_value::<Routine>(json).unwrap(), routine());
    }

    /// A live chat is where a routine posts, whatever else it says. A
    /// deleted one, or none, leaves the next run to make the routine's own
    /// chat, unless the routine has neither a chat nor asks for its own.
    #[test]
    fn where_a_routine_posts() {
        let own = |name: Option<&str>| {
            Box::new(OwnChat {
                name: name.map(str::to_owned),
                rest: Map::new(),
            })
        };
        let same = RoutineChat::Same;
        let new =
            |name: Option<&str>| same(SameChat::New(name.map(str::to_owned)));
        let plants = Some("Plants");
        let existing = same(SameChat::Existing(chat()));
        let table = [
            (Some(chat()), true, None, existing.clone()),
            (Some(chat()), true, Some(own(plants)), existing),
            (Some(chat()), false, None, new(None)),
            (Some(chat()), false, Some(own(plants)), new(plants)),
            (None, false, Some(own(plants)), new(plants)),
            (None, false, Some(own(None)), new(None)),
            (None, false, None, RoutineChat::Fresh),
        ];
        for (chat, live, own_chat, reads) in table {
            let routine = Routine {
                chat,
                own_chat,
                ..routine()
            };
            assert_eq!(routine.posts_to(|_| live), reads, "{routine:?}");
        }
    }

    /// A message's time zone, which its request and its node gained, passes
    /// both ways between readers from before it and after: a reader from
    /// before ignores it, one after reads its absence as none, and a
    /// message without one reads the same to both.
    #[test]
    fn zones_pass_between_older_and_newer_readers() {
        /// The kinds that gained `tz`, as they were before it.
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            NewChat {
                chat: ChatId,
                text: String,
                attachments: Vec<BlobRef>,
                model: Option<ModelId>,
            },
            Send {
                text: String,
                attachments: Vec<BlobRef>,
            },
            Edit {
                node: NodeId,
                text: String,
                attachments: Vec<BlobRef>,
            },
            User {
                text: String,
                attachments: Vec<BlobRef>,
                author: WriterId,
                from: Option<RecordRef>,
            },
        }
        /// `newer`, with a zone, as a reader from before reads it, and as it
        /// writes it back; then `newer` without its zone, which both write
        /// alike.
        fn passes<T>(newer: T, without: T, older: Older)
        where
            T: Serialize + de::DeserializeOwned + PartialEq + std::fmt::Debug,
        {
            let json = serde_json::to_value(&newer).unwrap();
            assert!(json.get("tz").is_some());
            let read = serde_json::from_value::<Older>(json).unwrap();
            assert_eq!(read, older);
            let back = serde_json::to_value(&read).unwrap();
            assert_eq!(serde_json::from_value::<T>(back).unwrap(), without);

            let json = serde_json::to_value(&without).unwrap();
            assert_eq!(json, serde_json::to_value(&older).unwrap());
        }

        let (text, zone) = ("Hi".to_owned(), Some("Asia/Tokyo".to_owned()));
        let new_chat = |tz| Request::NewChat {
            chat: chat(),
            text: text.clone(),
            attachments: vec![blob()],
            model: None,
            effort: None,
            names_effort: false,
            tz,
            opening: None,
            outside_confirmed: false,
        };
        let older = Older::NewChat {
            chat: chat(),
            text: text.clone(),
            attachments: vec![blob()],
            model: None,
        };
        passes(new_chat(zone.clone()), new_chat(None), older);

        let send = |tz| Request::Send {
            text: text.clone(),
            attachments: vec![],
            tz,
            after_stop: None,
            continues: false,
        };
        let older = Older::Send {
            text: text.clone(),
            attachments: vec![],
        };
        passes(send(zone.clone()), send(None), older);

        let edit = |tz| Request::Edit {
            node: node_id(),
            text: text.clone(),
            attachments: vec![],
            tz,
        };
        let older = Older::Edit {
            node: node_id(),
            text: text.clone(),
            attachments: vec![],
        };
        passes(edit(zone.clone()), edit(None), older);

        let user = |tz| Payload::User {
            text: text.clone(),
            attachments: vec![],
            author: writer(),
            from: Some(re()),
            tz,
        };
        let older = Older::User {
            text: text.clone(),
            attachments: vec![],
            author: writer(),
            from: Some(re()),
        };
        passes(user(zone.clone()), user(None), older);
    }

    /// A first chat's opening, which its request gained, passes both ways
    /// between readers from before it and after: a reader from before
    /// ignores it, one after reads its absence as none, and a request
    /// without one reads the same to both.
    #[test]
    fn openings_pass_between_older_and_newer_readers() {
        /// A new chat's request as it was before `opening`.
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            NewChat {
                chat: ChatId,
                text: String,
                attachments: Vec<BlobRef>,
                model: Option<ModelId>,
                tz: Option<String>,
            },
        }
        let tz = Some("Asia/Tokyo".to_owned());
        let new_chat = |opening: Option<&str>| Request::NewChat {
            chat: chat(),
            text: "Hi".to_owned(),
            attachments: vec![blob()],
            model: None,
            effort: None,
            names_effort: false,
            tz: tz.clone(),
            opening: opening.map(str::to_owned),
            outside_confirmed: false,
        };
        let older = Older::NewChat {
            chat: chat(),
            text: "Hi".to_owned(),
            attachments: vec![blob()],
            model: None,
            tz: tz.clone(),
        };

        let opening = "Hi, I'm your agent. Nice to meet you.";
        let json = serde_json::to_value(new_chat(Some(opening))).unwrap();
        assert_eq!(json["opening"], opening);
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read, older);
        let back = serde_json::to_value(&read).unwrap();
        let back = serde_json::from_value::<Request>(back).unwrap();
        assert_eq!(back, new_chat(None));

        let json = serde_json::to_value(new_chat(None)).unwrap();
        assert!(json.get("opening").is_none());
        assert_eq!(json, serde_json::to_value(&older).unwrap());
    }

    /// A new chat's effort, which its request gained, passes both ways
    /// between readers from before it and after: a reader from before
    /// ignores it, one after reads its absence as none, and a request
    /// without one reads the same to both.
    #[test]
    fn efforts_pass_between_older_and_newer_readers() {
        /// A new chat's request as it was before `effort`.
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            NewChat {
                chat: ChatId,
                text: String,
                attachments: Vec<BlobRef>,
                model: Option<ModelId>,
            },
        }
        let new_chat = |effort: Option<&str>| Request::NewChat {
            chat: chat(),
            text: "Hi".to_owned(),
            attachments: vec![],
            model: None,
            effort: effort.map(Effort::from),
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let older = Older::NewChat {
            chat: chat(),
            text: "Hi".to_owned(),
            attachments: vec![],
            model: None,
        };

        let json = serde_json::to_value(new_chat(Some("high"))).unwrap();
        assert_eq!(json["effort"], "high");
        let read = serde_json::from_value::<Older>(json).unwrap();
        assert_eq!(read, older);
        let back = serde_json::to_value(&read).unwrap();
        let back = serde_json::from_value::<Request>(back).unwrap();
        assert_eq!(back, new_chat(None));

        let json = serde_json::to_value(new_chat(None)).unwrap();
        assert!(json.get("effort").is_none());
        assert_eq!(json, serde_json::to_value(&older).unwrap());
    }

    /// A new chat's request without the mark is, byte for byte, the one a
    /// device from before `names_effort` writes, and a marked one's is that
    /// with a field more, which a reader from before it skips.
    #[test]
    fn an_older_reader_skips_a_new_chats_names_effort() {
        /// [`Request`] before `names_effort`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            NewChat {
                chat: ChatId,
                text: String,
                attachments: Vec<BlobRef>,
                model: Option<ModelId>,
                #[serde(default)]
                effort: Option<Effort>,
            },
        }
        let id = "02".repeat(16);
        let start = format!(
            r#"{{"kind":"new_chat","chat":"{id}","text":"Hi","attachments":[],"model":null"#
        );
        let high = r#","effort":"high""#;
        let mark = r#","names_effort":true"#;
        for (effort, names_effort, expected) in [
            (None, false, format!("{start}}}")),
            (None, true, format!("{start}{mark}}}")),
            (Some("high"), false, format!("{start}{high}}}")),
            (Some("high"), true, format!("{start}{high}{mark}}}")),
        ] {
            let effort = effort.map(Effort::from);
            let new_chat = Request::NewChat {
                chat: chat(),
                text: "Hi".to_owned(),
                attachments: vec![],
                model: None,
                effort: effort.clone(),
                names_effort,
                tz: None,
                opening: None,
                outside_confirmed: false,
            };
            let json = serde_json::to_string(&new_chat).unwrap();
            assert_eq!(json, expected);
            let read = serde_json::from_str::<Older>(&json).unwrap();
            let plain = Older::NewChat {
                chat: chat(),
                text: "Hi".to_owned(),
                attachments: vec![],
                model: None,
                effort,
            };
            assert_eq!(read, plain);
        }
    }

    /// A new chat's request from before `names_effort`, which says nothing
    /// of it, reads as unmarked, so that no effort is the account's setting.
    #[test]
    fn a_new_chat_from_before_the_mark_does_not_name_its_effort() {
        let older = json!({
            "kind": "new_chat",
            "chat": "02".repeat(16),
            "text": "Hi",
            "attachments": [],
            "model": null,
        });
        let read = serde_json::from_value::<Request>(older).unwrap();
        let expected = Request::NewChat {
            chat: chat(),
            text: "Hi".to_owned(),
            attachments: vec![],
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        assert_eq!(read, expected);
    }

    /// A new chat's request without the person's confirmation is, byte for
    /// byte, the one a device from before the outside route writes, and a
    /// confirmed one's is that with a field more, which a reader from before
    /// it skips.
    #[test]
    fn an_older_reader_skips_a_new_chats_outside_confirmed() {
        /// [`Request`] before `outside_confirmed`, in part.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            NewChat {
                chat: ChatId,
                text: String,
                attachments: Vec<BlobRef>,
                model: Option<ModelId>,
            },
        }
        let id = "02".repeat(16);
        let start = format!(
            r#"{{"kind":"new_chat","chat":"{id}","text":"Hi","attachments":[],"model":"openai/gpt-5.2""#
        );
        let mark = r#","outside_confirmed":true"#;
        for (outside_confirmed, expected) in [
            (false, format!("{start}}}")),
            (true, format!("{start}{mark}}}")),
        ] {
            let model = Some(ModelId::from("openai/gpt-5.2"));
            let new_chat = Request::NewChat {
                chat: chat(),
                text: "Hi".to_owned(),
                attachments: vec![],
                model: model.clone(),
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed,
            };
            let json = serde_json::to_string(&new_chat).unwrap();
            assert_eq!(json, expected);
            let read = serde_json::from_str::<Request>(&json).unwrap();
            assert_eq!(read, new_chat);
            let read = serde_json::from_str::<Older>(&json).unwrap();
            let plain = Older::NewChat {
                chat: chat(),
                text: "Hi".to_owned(),
                attachments: vec![],
                model,
            };
            assert_eq!(read, plain);
        }
    }

    /// A try's routine passes both ways between readers from before it and
    /// after: a reader from before reads a try as an ordinary request, and
    /// one after reads a request without it as no try, which both write
    /// alike.
    #[test]
    fn tries_pass_between_older_and_newer_readers() {
        /// A request's body as it was before tries.
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Older {
            Request {
                home: HomeId,
                chat: Option<ChatId>,
                request: Request,
                run: Option<RoutineRun>,
            },
        }
        let send = Request::Send {
            text: "Summarize my inbox".to_owned(),
            attachments: vec![],
            tz: None,
            after_stop: None,
            continues: false,
        };
        let newer = |trial| Body::Request {
            home: home(),
            chat: Some(chat()),
            request: send.clone(),
            run: None,
            trial,
        };
        let older = Older::Request {
            home: home(),
            chat: Some(chat()),
            request: send.clone(),
            run: None,
        };

        let tried = newer(Some(RoutineId::from_array([8; 16])));
        let json = serde_json::to_value(&tried).unwrap();
        assert_eq!(serde_json::from_value::<Older>(json).unwrap(), older);

        let json = serde_json::to_value(&older).unwrap();
        assert_eq!(json, serde_json::to_value(newer(None)).unwrap());
        assert_eq!(serde_json::from_value::<Body>(json).unwrap(), newer(None));
    }

    /// Pins every request.
    #[test]
    fn request_json_snapshots() {
        let sig = ed25519::Signature::new([10; 64]);
        let cases = [
            (
                Request::NewChat {
                    chat: chat(),
                    text: "Hi".to_owned(),
                    attachments: vec![],
                    model: Some(ModelId::from("glm-5.3")),
                    effort: None,
                    names_effort: false,
                    tz: None,
                    opening: None,
                    outside_confirmed: false,
                },
                json!({
                    "kind": "new_chat",
                    "chat": "02".repeat(16),
                    "text": "Hi",
                    "attachments": [],
                    "model": "glm-5.3",
                }),
            ),
            (
                Request::Send {
                    text: "Hi".to_owned(),
                    attachments: vec![blob()],
                    tz: None,
                    after_stop: None,
                    continues: false,
                },
                json!({
                    "kind": "send",
                    "text": "Hi",
                    "attachments": [blob_json()],
                }),
            ),
            (
                Request::Send {
                    text: "Hi".to_owned(),
                    attachments: vec![],
                    tz: Some("Europe/Berlin".to_owned()),
                    after_stop: None,
                    continues: false,
                },
                json!({
                    "kind": "send",
                    "text": "Hi",
                    "attachments": [],
                    "tz": "Europe/Berlin",
                }),
            ),
            (
                Request::SetHead {
                    head: Some(node_id()),
                },
                json!({ "kind": "set_head", "head": "04".repeat(16) }),
            ),
            (
                Request::Edit {
                    node: node_id(),
                    text: "Hi again".to_owned(),
                    attachments: vec![],
                    tz: None,
                },
                json!({
                    "kind": "edit",
                    "node": "04".repeat(16),
                    "text": "Hi again",
                    "attachments": [],
                }),
            ),
            (
                Request::Regenerate { node: node_id() },
                json!({ "kind": "regenerate", "node": "04".repeat(16) }),
            ),
            (
                Request::Fork {
                    chat: chat(),
                    from_chat: ChatId::from_array([11; 16]),
                    head: None,
                },
                json!({
                    "kind": "fork",
                    "chat": "02".repeat(16),
                    "from_chat": "0b".repeat(16),
                    "head": null,
                }),
            ),
            (
                Request::Rename {
                    title: "Cats".to_owned(),
                },
                json!({ "kind": "rename", "title": "Cats" }),
            ),
            (
                Request::SetModel {
                    model: ModelId::from("glm-5.3"),
                },
                json!({ "kind": "set_model", "model": "glm-5.3" }),
            ),
            (
                Request::SetEffort {
                    effort: Some(Effort::from("high")),
                },
                json!({ "kind": "set_effort", "effort": "high" }),
            ),
            (
                Request::SetEffort { effort: None },
                json!({ "kind": "set_effort", "effort": null }),
            ),
            (
                Request::Approve {
                    call: node_id(),
                    allow: true,
                    sig: Some(sig),
                },
                json!({
                    "kind": "approve",
                    "call": "04".repeat(16),
                    "allow": true,
                    "sig": "0a".repeat(64),
                }),
            ),
            (
                Request::Routine(routine()),
                tagged("routine", Value::Object(routine_json())),
            ),
            (
                Request::RunRoutine {
                    routine: routine().id,
                },
                json!({ "kind": "run_routine", "routine": "08".repeat(16) }),
            ),
            (
                Request::Disconnect {
                    connection: connection_id(),
                },
                json!({ "kind": "disconnect", "connection": "0d".repeat(16) }),
            ),
            (
                Request::RemoveConnector {
                    connector: connector_id(),
                },
                json!({ "kind": "remove_connector", "connector": "0e".repeat(16) }),
            ),
            (
                Request::SetBot {
                    name: Some("Shopper".to_owned()),
                    ghost: Some(Ghost::new(GhostColor::Sky, GhostShape::Tall)),
                    pin: Some(true),
                },
                json!({
                    "kind": "set_bot",
                    "name": "Shopper",
                    "ghost": { "color": "sky", "shape": "tall" },
                    "pin": true,
                }),
            ),
            (
                Request::SetBot {
                    name: None,
                    ghost: None,
                    pin: None,
                },
                json!({ "kind": "set_bot", "name": null, "ghost": null }),
            ),
        ];
        for (request, json) in cases {
            assert_round_trips(&request, json);
        }

        let once = Schedule::At { at: 1 };
        assert_round_trips(&once, json!({ "kind": "at", "at": 1 }));
        let later = json!({ "kind": "pin_chat", "chat": "02".repeat(16) });
        let request = serde_json::from_value::<Request>(later).unwrap();
        assert_eq!(request, Request::Unknown);
    }

    #[test]
    fn each_kind_names_its_chat_or_creates_it() {
        let chat_of =
            |request: &Request| (request.names_chat(), request.creates());
        let fork = Request::Fork {
            chat: chat(),
            from_chat: ChatId::from_array([11; 16]),
            head: None,
        };
        assert_eq!(chat_of(&fork), (Some(false), Some(chat())));
        let send = Request::Send {
            text: String::new(),
            attachments: vec![],
            tz: None,
            after_stop: None,
            continues: false,
        };
        assert_eq!(chat_of(&send), (Some(true), None));
        let routine = Request::Routine(Routine {
            chat: Some(chat()),
            ..routine()
        });
        assert_eq!(chat_of(&routine), (Some(false), None));
        let run = Request::RunRoutine {
            routine: RoutineId::from_array([8; 16]),
        };
        assert_eq!(chat_of(&run), (None, None));
        let set_bot = Request::SetBot {
            name: None,
            ghost: None,
            pin: None,
        };
        assert_eq!(chat_of(&set_bot), (None, None));
        let set_effort = Request::SetEffort { effort: None };
        assert_eq!(chat_of(&set_effort), (None, None));
        let remove = Request::RemoveConnector {
            connector: connector_id(),
        };
        assert_eq!(chat_of(&remove), (None, None));
        assert_eq!(chat_of(&Request::Unknown), (None, None));
    }

    /// A reader given a request of a kind a later release added still
    /// knows whose it is: the record keeps its home and chat.
    #[test]
    fn a_later_kind_keeps_its_home_and_chat() {
        let json = json!({
            "kind": "request",
            "home": "03".repeat(16),
            "chat": "02".repeat(16),
            "request": { "kind": "pin_chat", "pinned": true },
            "run": null,
        });
        let body = serde_json::from_value::<Body>(json).unwrap();
        let expected = Body::Request {
            home: home(),
            chat: Some(chat()),
            request: Request::Unknown,
            run: None,
            trial: None,
        };
        assert_eq!(body, expected);
    }

    /// Pins what the account key signs to approve a call. Recomputed
    /// independently with Python's `hashlib` and `cryptography`.
    #[test]
    fn approval_signature_snapshot() {
        let (name, input) = ("pay", "{\"sats\": 1000}");
        let message = Request::approval_message(&node_id(), true, name, input);
        let what = "cef386137be06fabfdc1fe6c1646557e\
                    2b9627b5763c1084f805ce5e224d74bf";
        let expected = [
            b"lexe.bot/approve/v1".as_slice(),
            &[4; 16],
            &[1],
            &lexe_hex::hex::decode(what).unwrap(),
        ]
        .concat();
        assert_eq!(message, expected);

        let key_pair = ed25519::KeyPair::from_seed(&[0; 32]);
        assert_eq!(
            key_pair.sign_raw(&message).to_string(),
            "6e0a9160d97ee640f92e21d01edd027f495da869150669249add5dddc62002d9\
             e64ee6736644205d3c33043812a8837da1582effd2f1e22f216c9e3f68351309",
        );

        // Denying, another tool, or other input are other messages.
        let denied = Request::approval_message(&node_id(), false, name, input);
        assert_eq!(denied[..35], message[..35]);
        assert_eq!(denied[35], 0);
        let others = [("pay", "{\"sats\": 1001}"), ("pa", "y{\"sats\": 1000}")];
        for (name, input) in others {
            let other =
                Request::approval_message(&node_id(), true, name, input);
            assert_ne!(other, message);
        }
    }

    #[test]
    fn turn_requests() {
        let send = Request::Send {
            text: String::new(),
            attachments: vec![],
            tz: None,
            after_stop: None,
            continues: false,
        };
        assert!(send.is_turn());
        let rename = Request::Rename {
            title: String::new(),
        };
        assert!(!rename.is_turn());
    }

    /// A connection of `home()` at `address` and `provider`, granting
    /// `grants`.
    fn account(
        n: u8,
        provider: ConnectionProvider,
        address: &str,
        grants: &[Grant],
    ) -> Connection {
        Connection {
            id: ConnectionId::from_array([n; 16]),
            home: home(),
            provider,
            address: address.to_owned(),
            grants: grants.to_vec(),
            state: ConnectionState::Connected,
        }
    }

    /// A connection's name is its address, unless another has the same
    /// address, in any case: then both add their provider.
    #[test]
    fn a_shared_address_names_its_provider() {
        let google = ConnectionProvider::Google;
        let microsoft = ConnectionProvider::Microsoft;
        let ada = account(1, google, "ada@example.com", &[Grant::Mail]);
        let bob = account(2, microsoft, "bob@example.com", &[Grant::Mail]);
        let both = [ada.clone(), bob.clone()];
        assert_eq!(ada.name(&both), "ada@example.com");

        let at = account(3, microsoft, " Ada@Example.com ", &[]);
        let all = [ada.clone(), bob.clone(), at.clone()];
        assert_eq!(ada.name(&all), "ada@example.com (Google)");
        assert_eq!(at.name(&all), "Ada@Example.com (Microsoft)");
        assert_eq!(bob.name(&all), "bob@example.com");
    }

    /// A name finds its connection; an address shared by several finds
    /// none, unless only one of them grants what is asked.
    #[test]
    fn a_name_finds_one_connection() {
        let google = ConnectionProvider::Google;
        let microsoft = ConnectionProvider::Microsoft;
        let mail = account(1, google, "ada@example.com", &[Grant::Mail]);
        let calendar =
            account(2, microsoft, "ada@example.com", &[Grant::Calendar]);
        let all = [mail.clone(), calendar.clone()];
        let named =
            |name, grant| Connection::named(&all, name, grant).map(|c| c.id);

        assert_eq!(named("ADA@example.com (google)", None), Ok(mail.id));
        assert_eq!(
            named(" ada@example.com (Microsoft) ", None),
            Ok(calendar.id)
        );
        assert_eq!(named("ada@example.com", Some(Grant::Mail)), Ok(mail.id));
        let calendars = named("ada@example.com", Some(Grant::Calendar));
        assert_eq!(calendars, Ok(calendar.id));
        let names = vec![
            "ada@example.com (Google)".to_owned(),
            "ada@example.com (Microsoft)".to_owned(),
        ];
        let several = Err(Unnamed::Several { names });
        assert_eq!(named("ada@example.com", None), several);
        assert_eq!(named("bob@example.com", None), Err(Unnamed::Nothing));
        let unknown = named("ada@example.com (Yahoo)", None);
        assert_eq!(unknown, Err(Unnamed::Nothing));

        // Granted by both, it names neither.
        let both = [
            mail.clone(),
            Connection {
                grants: vec![Grant::Mail],
                ..calendar.clone()
            },
        ];
        let named =
            Connection::named(&both, "ada@example.com", Some(Grant::Mail));
        assert!(matches!(named, Err(Unnamed::Several { .. })));
    }

    /// A home's key signs both records and requests to the backend, but
    /// their signatures cover different domains, so neither verifies as the
    /// other.
    #[test]
    fn a_requests_signature_is_never_a_records() {
        let key = ed25519::KeyPair::from_seed(&[7; 32]);
        let pk = *key.public_key();
        let now = 1_795_000_000;
        let auth = SignedPayload::Auth(AuthRequest {
            pk,
            issued_at: now,
            lifetime_secs: 600,
        });
        let request = SignedRequest::sign(&key, &auth);
        request.verify(now).unwrap();
        let json = request.payload.as_bytes().to_vec();
        // `is_signed_by` reads only the JSON and the signature.
        let as_record = |sig| SignedRecord {
            sig,
            json: json.clone(),
            record: Record {
                v: Record::VERSION,
                epoch: 0,
                writer: writer(),
                n: 5,
                at: 1_700_000_000_000,
                body: Body::Delete { chat: chat() },
                device: None,
            },
        };

        // The request's signature, over its JSON, as a record's.
        assert!(!as_record(request.sig).is_signed_by(&pk));

        // A record's signature over the same JSON, as the request's.
        let record_sig = SignedRecord::sign_json(&key, &json);
        assert!(as_record(record_sig).is_signed_by(&pk));
        let as_request = SignedRequest {
            sig: record_sig,
            ..request
        };
        let refused = as_request.verify(now).unwrap_err();
        assert_eq!(refused, InvalidRequest::BadSignature);
    }
}
