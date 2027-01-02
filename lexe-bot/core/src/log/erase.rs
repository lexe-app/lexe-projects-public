//! Erasing a record: what a device empties of it, the *husk* that stands
//! where it stood, and the hash a reader keeps of each entry.
//!
//! A device erases what the model finds owed ([`Model::owed`]): a deleted
//! chat's records, a home's memories from before it was cleared, and the
//! records of an entry that its home's memory holds no more. It replaces
//! each record in the server's log with a husk ([`husk`]), a
//! [`Body::Purged`] that keeps the record's writer, count and time and its
//! body with the content emptied ([`Body::blanked`]), signed with the
//! account key. It keeps no [`DeviceSig`] of the record, and has none: over
//! content that is gone, one would let a guess at it be tested. With the
//! husks it appends a [`Body::Purge`] that names them, which empties what
//! each reader holds of them. A reader takes a husk only if:
//!
//! - H1. The account key signed it.
//! - H2. It names the sequence number it stands at.
//! - H3. It stands for a `chat`, `node`, `request`, `ack`, `memory` or
//!   `memory_entry`.
//! - H4. Emptying what it stands for changes nothing. This release checks a
//!   husk of any list against the one it writes, list 13 ([`HUSK_VERSION`]). A
//!   husk of that list or an earlier one must also hold nothing it doesn't
//!   know, as a record it erases must, and no `device` field, which no release
//!   writes in a husk and the first releases of lists 1 to 4 don't know; one of
//!   a later list may, as a later release's.
//!
//! It drops any other, as it drops a record with a bad signature. A husk
//! that holds is read as the record it stands for: it counts for that
//! record's writer, and changes nothing of what the log says but content.
//! So a husk only ever says less than a record did.
//!
//! A reader that holds the record at a number a purge names checks the
//! husk it fetches for that number against it before keeping the husk in
//! its place ([`replaces`]). A release that adds a field or a variant to
//! any of the six kinds a husk stands for raises [`HUSK_VERSION`], so that
//! a husk of a list never holds what a reader of that list doesn't know;
//! such a reader checks a husk of a later list by its kind alone. A husk of
//! an earlier list is checked against this release's list: its writer
//! couldn't husk a record that holds what was added since, so on every
//! record it can stand for, the two lists empty the same. A husk that
//! stands for what a later list than its own began with, as one of list 10
//! for a `memory_entry`, doesn't hold: the readers of its list drop it.
//!
//! [`DeviceSig`]: crate::log::DeviceSig
//! [`Model::owed`]: crate::log::model::Model::owed

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
};

use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use lexe_sha256::sha256;
use serde_json::Value;

use crate::{
    api::PurgeRequest,
    ghost::Ghost,
    ids::BlobHash,
    log::{
        BlobRef, Body, EntryOp, Node, Outcome, Part, Payload, Record, Request,
        SignedRecord,
    },
};

/// The list of content fields that [`Body::blanked`] empties, which a husk
/// names as its `v`: list 13. List 2 empties what list 1 does and a tool
/// call's `preview`, and list 3 the same: it began with a request's `trial`,
/// which a husk keeps, as the reducer reads it. List 4 began with the
/// `set_bot` request, and empties its `name` too, but not its ghost, which
/// holds no words. List 5 began with a chat's `level`, which a husk keeps,
/// and empties what list 4 does and a new chat's `opening`. List 6 empties
/// what list 5 does: it began with a chat's `effort` and a new chat's, which
/// a husk keeps, and with the `set_effort` request, which holds no content.
/// List 7 empties the same: it began with an ack's `cut`, which a husk keeps.
/// List 8 adds `select_model`, which holds no content. List 9 empties the
/// same: it began with a send's `continues`, which a husk keeps. List 10
/// empties the same: it began with a new chat's `names_effort`, which a husk
/// keeps. List 11 began with the `memory_entry` record, the sixth kind a
/// husk stands for, and empties what list 10 does and an `add`'s and a
/// `change`'s `text`. List 12 adds `stop_share`, which holds no text. List 13
/// empties the same: it began with a new chat's `outside_confirmed`, which a
/// husk keeps.
pub const HUSK_VERSION: u8 = 13;

/// What a device owes to erase ([`Model::owed`]): records, by sequence
/// number, and the files that only they refer to.
///
/// [`Model::owed`]: crate::log::model::Model::owed
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Owed {
    pub(super) seqs: BTreeSet<u64>,
    /// Each file, with the last record that refers to it.
    pub(super) blobs: BTreeMap<BlobHash, u64>,
}

/// The husk of `signed`, the record at sequence number `seq` whose
/// ciphertext hashes to `hash`, for a device to sign with the account key
/// and seal: `None` if this release doesn't know all of the record, it
/// holds no content, or it is a husk or a purge itself.
pub fn husk(signed: &SignedRecord, seq: u64, hash: [u8; 32]) -> Option<Record> {
    let was = signed.blanked()?;
    let body = Body::Purged {
        v: HUSK_VERSION,
        seq,
        hash,
        was: Box::new(was.body),
    };
    Some(Record { body, ..was })
}

/// An entry's hash, which a reader keeps to check that the server's log
/// still holds what it read: for a husk that holds at `seq`, the hash of
/// the ciphertext it replaced, so that a log hashes the same once erased;
/// for any other entry, the SHA-256 of `sealed`, its ciphertext. `opened`
/// is the record `sealed` holds, if it opened.
pub fn entry_hash(
    account_pk: &ed25519::PublicKey,
    seq: u64,
    sealed: &[u8],
    opened: Option<&SignedRecord>,
) -> [u8; 32] {
    opened
        .and_then(|signed| signed.husk_hash(account_pk, seq))
        .unwrap_or_else(|| sha256::digest(sealed).to_array())
}

/// Whether `husk`, fetched at `seq`, may take the place of `held`, the
/// record a reader holds there, whose ciphertext hashes to `held_hash`: it
/// holds there (H1 to H4), names `held_hash`, keeps the record's `v`,
/// `epoch`, `writer`, `n` and `at`, and stands for its body emptied, as
/// this release's list empties it, or for a husk of a later list, which may
/// empty more, for a body of its kind. A reader that holds the husk already
/// needs no check.
pub fn replaces(
    account_pk: &ed25519::PublicKey,
    seq: u64,
    husk: &SignedRecord,
    held: &SignedRecord,
    held_hash: [u8; 32],
) -> bool {
    let (Some(hash), Body::Purged { v, was, .. }) =
        (husk.husk_hash(account_pk, seq), &husk.record.body)
    else {
        return false;
    };
    let (husk, held) = (&husk.record, &held.record);
    let stands_for = match *v > HUSK_VERSION {
        true => mem::discriminant(&**was) == mem::discriminant(&held.body),
        false => held.body.blanked().as_ref() == Some(&**was),
    };
    hash == held_hash
        && (husk.v, husk.epoch, husk.writer, husk.n, husk.at)
            == (held.v, held.epoch, held.writer, held.n, held.at)
        && stands_for
}

impl Owed {
    pub fn is_empty(&self) -> bool {
        self.seqs.is_empty() && self.blobs.is_empty()
    }

    /// The records' sequence numbers, ascending.
    pub fn seqs(&self) -> &BTreeSet<u64> {
        &self.seqs
    }

    pub fn blobs(&self) -> impl Iterator<Item = &BlobHash> {
        self.blobs.keys()
    }

    /// What to erase first, in one purge: as many records and files as one
    /// takes ([`PurgeRequest`]). It names each file no later than the last
    /// record that refers to it, as a reader forgets a file once no record
    /// it knows refers to it.
    pub fn batch(&self) -> Self {
        let mut blobs = self
            .blobs
            .iter()
            .map(|(blob, last)| (*last, *blob))
            .collect::<Vec<_>>();
        blobs.sort_unstable();
        // Stop before the last record of the first file left for later.
        let until = blobs
            .get(PurgeRequest::MAX_BLOBS)
            .map_or(u64::MAX, |(last, _)| *last);
        blobs.truncate(PurgeRequest::MAX_BLOBS);
        let seqs = self
            .seqs
            .iter()
            .copied()
            .take_while(|seq| *seq < until)
            .take(PurgeRequest::MAX_HUSKS);
        Self {
            seqs: seqs.collect(),
            blobs: blobs.into_iter().map(|(last, blob)| (blob, last)).collect(),
        }
    }

    /// The body of the `purge` record that names it.
    pub fn purge(&self) -> Body {
        let mut runs = Vec::<(u64, u64)>::new();
        for &seq in &self.seqs {
            match runs.last_mut() {
                Some((first, count)) if *first + *count == seq => *count += 1,
                _ => runs.push((seq, 1)),
            }
        }
        Body::Purge {
            seqs: runs,
            blobs: self.blobs.keys().copied().collect(),
        }
    }
}

impl Body {
    /// The body with its content emptied, as this release's list
    /// ([`HUSK_VERSION`]) has it, or `None` if that changes nothing: a body
    /// of a kind without content, a husk, a purge, or one emptied already.
    /// What stays are the ids, kinds, times and every field the reducer
    /// reads, so that a husk applies as the record did.
    pub fn blanked(&self) -> Option<Self> {
        let mut body = self.clone();
        body.blank().then_some(body)
    }

    /// Empties the content as [`Self::blanked`] does, returning whether
    /// that changed anything.
    fn blank(&mut self) -> bool {
        match self {
            Self::Node(node) => node.blank(),
            Self::Chat { title, .. } => empty(title),
            Self::Request { request, .. } => request.blank(),
            Self::Ack {
                outcome: Outcome::Failed { message },
                ..
            } => empty(message),
            Self::Memory(memory) => empty(&mut memory.text),
            Self::MemoryEntry { op, .. } => op.blank(),
            Self::Home(_)
            | Self::Settings(_)
            | Self::Privacy(_)
            | Self::About(_)
            | Self::Delete { .. }
            | Self::Read { .. }
            | Self::Head { .. }
            | Self::Usage { .. }
            | Self::Share(_)
            | Self::ShareStopped { .. }
            | Self::Bot { .. }
            | Self::BotOrder { .. }
            | Self::Ack { .. }
            | Self::Routine { .. }
            | Self::Prompt(_)
            | Self::Connection { .. }
            | Self::Connector { .. }
            | Self::ToolAllow(_)
            | Self::Deposit(_)
            | Self::Secret(_)
            | Self::Purged { .. }
            | Self::Purge { .. }
            | Self::Unknown => false,
        }
    }

    /// The files it refers to: a message's attachments, and a tool
    /// result's.
    pub(super) fn blobs(&self) -> impl Iterator<Item = BlobHash> + '_ {
        let (attachments, output): (&[BlobRef], &[Part]) = match self {
            Self::Request {
                request:
                    Request::NewChat { attachments, .. }
                    | Request::Send { attachments, .. }
                    | Request::Edit { attachments, .. },
                ..
            } => (attachments, &[]),
            Self::Node(Node { payload, .. }) => match payload {
                Payload::User { attachments, .. } => (attachments, &[]),
                Payload::ToolResult { output, .. } => (&[], output),
                _ => (&[], &[]),
            },
            _ => (&[], &[]),
        };
        let parts = output.iter().filter_map(|part| match part {
            Part::Blob { blob } => Some(blob),
            _ => None,
        });
        attachments.iter().chain(parts).map(|blob| blob.hash)
    }

    /// Whether it holds a kind this release reads as unknown, or fields it
    /// keeps unread, which may come back the same through the types all the
    /// same. Only the kinds a husk may stand for, and husks, are looked into.
    fn holds_unknown(&self) -> bool {
        let unread = |blob: &BlobRef| !blob.rest.is_empty();
        match self {
            Self::Node(node) => match &node.payload {
                Payload::User { attachments, .. } =>
                    attachments.iter().any(unread),
                Payload::ToolResult { output, .. } =>
                    output.iter().any(|part| match part {
                        Part::Text { .. } => false,
                        Part::Blob { blob } => unread(blob),
                        Part::Unknown => true,
                    }),
                Payload::Unknown => true,
                _ => false,
            },
            Self::Request { request, .. } => match request {
                Request::NewChat { attachments, .. }
                | Request::Send { attachments, .. }
                | Request::Edit { attachments, .. } =>
                    attachments.iter().any(unread),
                Request::SetBot { ghost, .. } =>
                    ghost.as_ref().is_some_and(Ghost::holds_unknown),
                Request::SelectModel { intent: None }
                | Request::StopShare { intent: None }
                | Request::Unknown => true,
                _ => false,
            },
            Self::Ack { outcome, .. } => *outcome == Outcome::Unknown,
            Self::Memory(memory) => !memory.rest.is_empty(),
            Self::MemoryEntry { op, .. } => *op == EntryOp::Unknown,
            Self::Purged { was, .. } => was.holds_unknown(),
            Self::Unknown => true,
            _ => false,
        }
    }
}

impl Node {
    /// Empties the content as [`Body::blanked`] does, returning whether
    /// that changed anything.
    pub(super) fn blank(&mut self) -> bool {
        let harness = empty(&mut self.harness);
        let payload = match &mut self.payload {
            Payload::User {
                text,
                attachments,
                tz,
                ..
            } => empty(text) | empty(attachments) | empty(tz),
            Payload::Assistant {
                text,
                reasoning,
                usage,
                ..
            } => empty(text) | empty(reasoning) | empty(usage),
            Payload::ToolCall {
                call,
                name,
                input,
                reason,
                preview,
                ..
            } =>
                empty(call)
                    | empty(name)
                    | empty(input)
                    | empty(reason)
                    | empty(preview),
            Payload::Approval { sig, .. } => empty(sig),
            Payload::ToolResult { call, output, .. } =>
                empty(call) | empty(output),
            Payload::Summary { text } => empty(text),
            Payload::Effect { what, detail } => empty(what) | empty(detail),
            Payload::Unknown => false,
        };
        harness | payload
    }
}

impl Request {
    /// Empties the content as [`Body::blanked`] does, returning whether
    /// that changed anything.
    fn blank(&mut self) -> bool {
        match self {
            Self::NewChat {
                text,
                attachments,
                tz,
                opening,
                ..
            } => empty(text) | empty(attachments) | empty(tz) | empty(opening),
            Self::Send {
                text,
                attachments,
                tz,
                ..
            }
            | Self::Edit {
                text,
                attachments,
                tz,
                ..
            } => empty(text) | empty(attachments) | empty(tz),
            Self::Rename { title } => empty(title),
            Self::SetBot { name, .. } => empty(name),
            Self::Approve { sig, .. } => empty(sig),
            Self::SetHead { .. }
            | Self::Regenerate { .. }
            | Self::Fork { .. }
            | Self::SetModel { .. }
            | Self::SetEffort { .. }
            | Self::Routine(_)
            | Self::RunRoutine { .. }
            | Self::Disconnect { .. }
            | Self::RemoveConnector { .. }
            | Self::SelectModel { .. }
            | Self::StopShare { .. }
            | Self::Unknown => false,
        }
    }
}

impl EntryOp {
    /// Empties the content as [`Body::blanked`] does, returning whether
    /// that changed anything.
    fn blank(&mut self) -> bool {
        match self {
            Self::Add { text, .. } | Self::Change { text, .. } => empty(text),
            Self::Bump { .. } | Self::Remove { .. } | Self::Unknown => false,
        }
    }
}

impl SignedRecord {
    /// If it is a husk that holds at `seq` (H1 to H4): the hash of the
    /// ciphertext it replaced. A reader with a replica tells by it which of
    /// the entries it holds are husks.
    pub fn husk_hash(
        &self,
        account_pk: &ed25519::PublicKey,
        seq: u64,
    ) -> Option<[u8; 32]> {
        let Body::Purged {
            v,
            seq: at,
            hash,
            was,
        } = &self.record.body
        else {
            return None;
        };
        let content_kind = matches!(
            **was,
            Body::Chat { .. }
                | Body::Node(_)
                | Body::Request { .. }
                | Body::Ack { .. }
                | Body::Memory(_)
                | Body::MemoryEntry { .. }
        );
        // The list that began with what it stands for: a reader of an
        // earlier list drops a husk of its own list that carries it, as
        // unknown. Keep that verdict on replay.
        let since = match **was {
            Body::Request {
                request: Request::SelectModel { .. },
                ..
            } => 8,
            Body::MemoryEntry { .. } => 11,
            Body::Request {
                request: Request::StopShare { .. },
                ..
            } => 12,
            _ => 1,
        };
        if *v < since {
            return None;
        }
        // The first releases of lists 1 to 4 don't know `device`, and every
        // reader must take the same husks of these lists. No release writes
        // `device` in a husk, so one of list 5 or later holds none either.
        let known = self.record.device.is_none() && self.is_known();
        let holds = *at == seq
            && content_kind
            && was.blanked().is_none()
            && (*v > HUSK_VERSION || known)
            && self.is_signed_by(account_pk);
        holds.then_some(*hash)
    }

    /// The record emptied, and without its device's signature, if a device
    /// may erase it: this release knows all of it, and emptying it changes
    /// something.
    pub(super) fn blanked(&self) -> Option<Record> {
        let body = self.record.body.blanked()?;
        self.is_known().then(|| Record {
            v: self.record.v,
            epoch: self.record.epoch,
            writer: self.record.writer,
            n: self.record.n,
            at: self.record.at,
            body,
            device: None,
        })
    }

    /// Whether this release knows all of the record: of the version it
    /// writes, holding nothing it reads as unknown, and its JSON comes back
    /// the same through the types.
    fn is_known(&self) -> bool {
        let record = &self.record;
        if record.v != Record::VERSION || record.body.holds_unknown() {
            return false;
        }
        let written = serde_json::to_vec(record).expect("Records serialize");
        written == self.json
            || serde_json::from_slice::<Value>(&self.json).ok()
                == serde_json::to_value(record).ok()
    }

    /// The record, a husk as the record it stands for.
    pub(super) fn into_record(self) -> Record {
        match self.record.body {
            Body::Purged { was, .. } => Record {
                body: *was,
                ..self.record
            },
            _ => self.record,
        }
    }
}

/// Empties `value`, returning whether it held anything.
fn empty<T: Default + PartialEq>(value: &mut T) -> bool {
    mem::take(value) != T::default()
}

#[cfg(test)]
mod test {
    use serde_json::{Map, json};

    use super::*;
    use crate::{
        enclave::PrivacyLevel,
        ghost::{GhostColor, GhostShape},
        ids::{ChatId, Effort, HomeId, ModelId, NodeId, RoutineId, WriterId},
        log::{
            EntryId, Gate, GateReason, Memory, ModelSelection, ModelTarget,
            RecordRef, Usage,
        },
    };

    fn file() -> BlobRef {
        BlobRef {
            hash: BlobHash::from_array([6; 32]),
            name: Some("cat.png".to_owned()),
            media_type: "image/png".to_owned(),
            size: 1,
            rest: Map::new(),
        }
    }

    /// A node of `payload`, with an entry of the harness's if `harness`.
    fn node(payload: Payload, harness: bool) -> Body {
        Body::Node(Node {
            id: NodeId::from_array([4; 16]),
            chat: ChatId::from_array([2; 16]),
            parent: None,
            at: 5,
            re: None,
            payload,
            harness: harness.then(|| "{\"pi\": 1}".to_owned()),
        })
    }

    /// A device's signature, as JSON, which holds over nothing.
    fn device_sig() -> Value {
        json!({ "pk": "01".repeat(32), "sig": "02".repeat(64) })
    }

    fn request(request: Request) -> Body {
        Body::Request {
            home: HomeId::from_array([3; 16]),
            chat: None,
            request,
            run: None,
            trial: None,
        }
    }

    /// Each kind of body that holds content, as this release's list empties
    /// it; and those it leaves as they are.
    #[test]
    fn blanking_empties_the_content() {
        let author = WriterId::from_array([1; 16]);
        let call = NodeId::from_array([9; 16]);
        let sig = Some(ed25519::Signature::new([7; 64]));
        let model = ModelId::from("glm-5.3");
        let chat = ChatId::from_array([2; 16]);
        let home = HomeId::from_array([3; 16]);
        let re = RecordRef {
            writer: author,
            n: 5,
        };
        let tz = || Some("Europe/Paris".to_owned());
        let line = EntryId::of_line(re, 1);
        let entry = |op| Body::MemoryEntry { home, op };
        let cases = [
            (
                node(
                    Payload::User {
                        text: "Hi".to_owned(),
                        attachments: vec![file()],
                        author,
                        from: Some(re),
                        tz: tz(),
                    },
                    true,
                ),
                node(
                    Payload::User {
                        text: String::new(),
                        attachments: vec![],
                        author,
                        from: Some(re),
                        tz: None,
                    },
                    false,
                ),
            ),
            (
                node(
                    Payload::Assistant {
                        text: "Hello".to_owned(),
                        reasoning: Some("Greet".to_owned()),
                        model: model.clone(),
                        usage: Some(Usage {
                            input_tokens: 1,
                            output_tokens: 2,
                            cached_tokens: 0,
                        }),
                    },
                    false,
                ),
                node(
                    Payload::Assistant {
                        text: String::new(),
                        reasoning: None,
                        model,
                        usage: None,
                    },
                    false,
                ),
            ),
            (
                node(
                    Payload::ToolCall {
                        call: "c1".to_owned(),
                        name: "browse".to_owned(),
                        input: "{}".to_owned(),
                        gate: Some(Gate::Approval),
                        reason: Some(GateReason::Share),
                        preview: Some("Deletes it".to_owned()),
                    },
                    false,
                ),
                node(
                    Payload::ToolCall {
                        call: String::new(),
                        name: String::new(),
                        input: String::new(),
                        gate: Some(Gate::Approval),
                        reason: None,
                        preview: None,
                    },
                    false,
                ),
            ),
            (
                node(
                    Payload::Approval {
                        call,
                        allow: true,
                        sig,
                    },
                    false,
                ),
                node(
                    Payload::Approval {
                        call,
                        allow: true,
                        sig: None,
                    },
                    false,
                ),
            ),
            (
                node(
                    Payload::ToolResult {
                        call: "c1".to_owned(),
                        output: vec![
                            Part::Text {
                                text: "Done".to_owned(),
                            },
                            Part::Blob { blob: file() },
                        ],
                        is_error: true,
                    },
                    false,
                ),
                node(
                    Payload::ToolResult {
                        call: String::new(),
                        output: vec![],
                        is_error: true,
                    },
                    false,
                ),
            ),
            (
                node(
                    Payload::Summary {
                        text: "So far".to_owned(),
                    },
                    false,
                ),
                node(
                    Payload::Summary {
                        text: String::new(),
                    },
                    false,
                ),
            ),
            (
                node(
                    Payload::Effect {
                        what: "Paid".to_owned(),
                        detail: json!({ "sat": 1 }),
                    },
                    false,
                ),
                node(
                    Payload::Effect {
                        what: String::new(),
                        detail: Value::Null,
                    },
                    false,
                ),
            ),
            (
                Body::Chat {
                    chat,
                    home,
                    title: "Trip".to_owned(),
                    model: None,
                    effort: None,
                    level: None,
                    re: Some(re),
                },
                Body::Chat {
                    chat,
                    home,
                    title: String::new(),
                    model: None,
                    effort: None,
                    level: None,
                    re: Some(re),
                },
            ),
            (
                request(Request::NewChat {
                    chat,
                    text: "Hi".to_owned(),
                    attachments: vec![file()],
                    model: None,
                    effort: None,
                    names_effort: false,
                    tz: tz(),
                    opening: Some("Hi, I'm your agent.".to_owned()),
                    outside_confirmed: false,
                }),
                request(Request::NewChat {
                    chat,
                    text: String::new(),
                    attachments: vec![],
                    model: None,
                    effort: None,
                    names_effort: false,
                    tz: None,
                    opening: None,
                    outside_confirmed: false,
                }),
            ),
            (
                request(Request::Send {
                    text: "Hi".to_owned(),
                    attachments: vec![],
                    tz: None,
                    after_stop: None,
                    continues: false,
                }),
                request(Request::Send {
                    text: String::new(),
                    attachments: vec![],
                    tz: None,
                    after_stop: None,
                    continues: false,
                }),
            ),
            (
                request(Request::Edit {
                    node: call,
                    text: String::new(),
                    attachments: vec![file()],
                    tz: None,
                }),
                request(Request::Edit {
                    node: call,
                    text: String::new(),
                    attachments: vec![],
                    tz: None,
                }),
            ),
            (
                request(Request::Rename {
                    title: "Trip".to_owned(),
                }),
                request(Request::Rename {
                    title: String::new(),
                }),
            ),
            (
                request(Request::SetBot {
                    name: Some("Shopper".to_owned()),
                    ghost: Some(Ghost::new(GhostColor::Sky, GhostShape::Tall)),
                    pin: Some(true),
                }),
                request(Request::SetBot {
                    name: None,
                    ghost: Some(Ghost::new(GhostColor::Sky, GhostShape::Tall)),
                    pin: Some(true),
                }),
            ),
            (
                request(Request::Approve {
                    call,
                    allow: false,
                    sig,
                }),
                request(Request::Approve {
                    call,
                    allow: false,
                    sig: None,
                }),
            ),
            (
                Body::Ack {
                    re,
                    outcome: Outcome::Failed {
                        message: "No credit".to_owned(),
                    },
                    cut: false,
                },
                Body::Ack {
                    re,
                    outcome: Outcome::Failed {
                        message: String::new(),
                    },
                    cut: false,
                },
            ),
            (
                Body::Memory(Memory {
                    home,
                    text: "Likes tea".to_owned(),
                    rest: Map::new(),
                }),
                Body::Memory(Memory {
                    home,
                    text: String::new(),
                    rest: Map::new(),
                }),
            ),
            (
                entry(EntryOp::Add {
                    text: "Likes tea".to_owned(),
                    of: Some(line),
                }),
                entry(EntryOp::Add {
                    text: String::new(),
                    of: Some(line),
                }),
            ),
            (
                entry(EntryOp::Change {
                    entry: line,
                    text: "Likes green tea".to_owned(),
                }),
                entry(EntryOp::Change {
                    entry: line,
                    text: String::new(),
                }),
            ),
        ];
        for (body, blank) in cases {
            assert_eq!(body.blanked().as_ref(), Some(&blank), "{body:?}");
            assert_eq!(blank.blanked(), None, "{blank:?}");
        }

        let husk = Body::Purged {
            v: HUSK_VERSION,
            seq: 7,
            hash: [0xab; 32],
            was: Box::new(request(Request::Rename {
                title: "Trip".to_owned(),
            })),
        };
        let without = [
            Body::Ack {
                re,
                outcome: Outcome::Done,
                cut: false,
            },
            Body::Delete { chat },
            request(Request::SetEffort {
                effort: Some(Effort::from("high")),
            }),
            entry(EntryOp::Bump { entry: line }),
            entry(EntryOp::Remove { entry: line }),
            entry(EntryOp::Unknown),
            Body::Usage {
                chat,
                node: call,
                model: ModelId::from("glm-5.3"),
                usage: Usage::default(),
            },
            husk,
            Body::Purge {
                seqs: vec![(1, 1)],
                blobs: vec![file().hash],
            },
            Body::Unknown,
        ];
        for body in without {
            assert_eq!(body.blanked(), None, "{body:?}");
        }
    }

    #[test]
    fn model_selections_start_at_list_eight_but_need_no_husk() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = account.public_key();
        let writer = WriterId::from_array([1; 16]);
        let sign = |body| {
            SignedRecord::sign(
                &account,
                Record {
                    v: Record::VERSION,
                    epoch: 0,
                    writer,
                    n: 0,
                    at: 0,
                    body,
                    device: None,
                },
            )
        };
        let select = request(Request::SelectModel {
            intent: Some(ModelSelection {
                target: ModelTarget::Tee(ModelId::from("a")),
                selection: RecordRef { writer, n: 0 },
                history: None,
                privacy: None,
            }),
        });
        let hash = [0xab; 32];
        let held = sign(select.clone());
        assert_eq!(husk(&held, 1, hash), None);
        assert_eq!(select.blobs().count(), 0);
        let purged = |v, was| {
            sign(Body::Purged {
                v,
                seq: 1,
                hash,
                was: Box::new(was),
            })
        };
        let bad = request(Request::SelectModel { intent: None });
        let unknown = request(Request::Unknown);
        for (list, was, holds) in [
            (7, select.clone(), false),
            (8, select, true),
            (8, bad, false),
            (8, unknown.clone(), false),
            (HUSK_VERSION + 1, unknown, true),
        ] {
            let signed = purged(list, was);
            let signed = SignedRecord::parse(signed.sig, signed.json).unwrap();
            assert_eq!(signed.husk_hash(pk, 1), holds.then_some(hash));
            let bytes = signed.to_bytes();
            let got = entry_hash(pk, 1, &bytes, Some(&signed));
            assert_eq!(got == hash, holds);
            assert_eq!(
                replaces(pk, 1, &signed, &held, hash),
                list > HUSK_VERSION
            );
        }
    }

    /// A husk of an `add` or of a `change` empties its text and keeps the
    /// ids it names, and is of list 11, which began with the `memory_entry`
    /// record. One of an earlier list that stands for a `memory_entry`
    /// doesn't hold, as the readers of that list drop it, nor does one of
    /// list 11 whose change this release doesn't know. One of a later list
    /// is checked by its kind alone.
    #[test]
    fn memory_entries_start_at_list_eleven() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = account.public_key();
        let writer = WriterId::from_array([1; 16]);
        let sign = |body| {
            SignedRecord::sign(
                &account,
                Record {
                    v: Record::VERSION,
                    epoch: 0,
                    writer,
                    n: 4,
                    at: 5,
                    body,
                    device: None,
                },
            )
        };
        let home = HomeId::from_array([3; 16]);
        let line = EntryId::of_line(RecordRef { writer, n: 2 }, 1);
        let entry = |op| Body::MemoryEntry { home, op };
        let add = |text: &str| {
            let text = text.to_owned();
            entry(EntryOp::Add {
                text,
                of: Some(line),
            })
        };
        let change = |text: &str| {
            let text = text.to_owned();
            entry(EntryOp::Change { entry: line, text })
        };
        let hash = [0xab; 32];
        let purged = |v, was| {
            let husk = sign(Body::Purged {
                v,
                seq: 7,
                hash,
                was: Box::new(was),
            });
            SignedRecord::parse(husk.sig, husk.json).unwrap()
        };

        let cases = [
            (add("Likes tea"), add("")),
            (change("Likes green tea"), change("")),
        ];
        for (body, emptied) in cases {
            let held = sign(body);
            let husk = husk(&held, 7, hash).unwrap();
            let Body::Purged { v, was, .. } = &husk.body else {
                panic!("Not a husk");
            };
            assert_eq!((*v, &**was), (HUSK_VERSION, &emptied));
            for list in 1..=HUSK_VERSION + 1 {
                let husk = purged(list, emptied.clone());
                let holds = list >= 11;
                assert_eq!(husk.husk_hash(pk, 7), holds.then_some(hash));
                assert_eq!(replaces(pk, 7, &husk, &held, hash), holds);
            }
            // One that keeps the text.
            let kept = purged(HUSK_VERSION, held.record.body.clone());
            assert_eq!(kept.husk_hash(pk, 7), None);
        }

        // A change with nothing to empty has no husk, and a husk may stand
        // for one all the same, as for any record of the six kinds.
        let bump = entry(EntryOp::Bump { entry: line });
        assert_eq!(husk(&sign(bump.clone()), 7, hash), None);
        let stands = purged(HUSK_VERSION, bump);
        assert_eq!(stands.husk_hash(pk, 7), Some(hash));

        // A change of a kind this release doesn't know.
        let unknown = entry(EntryOp::Unknown);
        let known_list = purged(HUSK_VERSION, unknown.clone());
        assert_eq!(known_list.husk_hash(pk, 7), None);
        let later = purged(HUSK_VERSION + 1, unknown);
        assert_eq!(later.husk_hash(pk, 7), Some(hash));
    }

    /// A husk keeps all of the record but its content; and only a record
    /// that holds content, all of which this release knows, has one.
    #[test]
    fn a_husk_is_its_record_emptied() {
        let husk_of = |record: &Value| {
            let json = serde_json::to_vec(record).unwrap();
            let sig = ed25519::Signature::new([0; 64]);
            let signed = SignedRecord::parse(sig, json).unwrap();
            let husk = husk(&signed, 7, [0xab; 32])?;
            Some(serde_json::to_value(husk).unwrap())
        };
        let memory = |text: &str| {
            json!({
                "v": 1,
                "epoch": 2,
                "writer": "03".repeat(16),
                "n": 4,
                "at": 5,
                "body": {
                    "kind": "memory",
                    "home": "03".repeat(16),
                    "text": text,
                },
            })
        };
        // A husk of this release's list.
        let record = memory("Likes tea");
        let mut emptied = memory("");
        let was = emptied["body"].take();
        emptied["body"] = json!({
            "kind": "purged",
            "v": HUSK_VERSION,
            "seq": 7,
            "hash": "ab".repeat(32),
            "was": was,
        });
        assert_eq!(husk_of(&record), Some(emptied.clone()));

        // Nor does it keep the device's signature.
        let mut from_device = record.clone();
        from_device["device"] = device_sig();
        assert_eq!(husk_of(&from_device), Some(emptied.clone()));

        // A later version's, one holding fields or kinds this release
        // doesn't know, one without content, and a husk.
        let mut later = record.clone();
        later["v"] = json!(2);
        let mut unknown_field = record.clone();
        unknown_field["signed_at"] = json!(5);
        let mut unknown_device = record.clone();
        unknown_device["device"] = json!("unknown");
        let mut unknown_body_field = record.clone();
        unknown_body_field["body"]["pinned"] = json!(["Likes tea"]);
        let mut unknown_part = record.clone();
        unknown_part["body"] = serde_json::to_value(node(
            Payload::ToolResult {
                call: "c1".to_owned(),
                output: vec![Part::Unknown],
                is_error: false,
            },
            true,
        ))
        .unwrap();
        let mut unknown_file_field = record.clone();
        let mut file = file();
        file.rest.insert("crop".to_owned(), json!(1));
        unknown_file_field["body"] =
            serde_json::to_value(request(Request::Send {
                text: "Hi".to_owned(),
                attachments: vec![file],
                tz: None,
                after_stop: None,
                continues: false,
            }))
            .unwrap();
        let none = [
            later,
            unknown_field,
            unknown_device,
            unknown_body_field,
            unknown_part,
            unknown_file_field,
            memory(""),
            emptied,
        ];
        for record in none {
            assert_eq!(husk_of(&record), None, "{record}");
        }
    }

    /// A husk fetched for a number takes the place of the record held there
    /// only if it is that record's: emptied as this release's list empties
    /// it, as an older device's of an earlier list is too, or, of a later
    /// list, of its kind.
    #[test]
    fn a_husk_replaces_only_its_record() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let chat = |byte, title: &str, model: Option<&str>| Body::Chat {
            chat: ChatId::from_array([byte; 16]),
            home: HomeId::from_array([3; 16]),
            title: title.to_owned(),
            model: model.map(ModelId::from),
            effort: None,
            level: None,
            re: None,
        };
        let held = sign(Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([3; 16]),
            n: 4,
            at: 5,
            body: chat(2, "Trip", Some("glm-5.3")),
            device: None,
        });
        let held_hash = [0xab; 32];
        let good = husk(&held, 7, held_hash).unwrap();
        assert!(replaces(&pk, 7, &sign(good.clone()), &held, held_hash));
        let of_list = |v, was| Record {
            body: Body::Purged {
                v,
                seq: 7,
                hash: held_hash,
                was: Box::new(was),
            },
            ..good.clone()
        };
        let later = HUSK_VERSION + 1;

        // One of an earlier list, as an older device wrote it.
        for v in 1..HUSK_VERSION {
            let older = sign(of_list(v, chat(2, "", Some("glm-5.3"))));
            assert!(replaces(&pk, 7, &older, &held, held_hash), "{v}");
        }

        let other_key = ed25519::KeyPair::from_seed(&[2; 32]);
        let cases = [
            (
                "H1",
                SignedRecord::sign(&other_key, good.clone()),
                7,
                held_hash,
            ),
            ("H2", sign(good.clone()), 8, held_hash),
            ("the hash", sign(good.clone()), 7, [0xcd; 32]),
            (
                "the version",
                sign(Record {
                    v: 2,
                    ..of_list(later, chat(2, "", None))
                }),
                7,
                held_hash,
            ),
            (
                "the epoch",
                sign(Record {
                    epoch: 1,
                    ..good.clone()
                }),
                7,
                held_hash,
            ),
            (
                "the writer",
                sign(Record {
                    writer: WriterId::from_array([4; 16]),
                    ..good.clone()
                }),
                7,
                held_hash,
            ),
            (
                "the count",
                sign(Record {
                    n: 5,
                    ..good.clone()
                }),
                7,
                held_hash,
            ),
            (
                "the time",
                sign(Record {
                    at: 6,
                    ..good.clone()
                }),
                7,
                held_hash,
            ),
            (
                "list 1 emptying more",
                sign(of_list(1, chat(2, "", None))),
                7,
                held_hash,
            ),
            (
                "this release's list emptying more",
                sign(of_list(HUSK_VERSION, chat(2, "", None))),
                7,
                held_hash,
            ),
            (
                "a later list's of another kind",
                sign(of_list(
                    later,
                    Body::Memory(Memory {
                        home: HomeId::from_array([3; 16]),
                        text: String::new(),
                        rest: Map::new(),
                    }),
                )),
                7,
                held_hash,
            ),
        ];
        for (why, husk, seq, hash) in cases {
            assert!(!replaces(&pk, seq, &husk, &held, hash), "{why}");
        }

        // A later list's that empties more.
        let more = sign(of_list(later, chat(2, "", None)));
        assert!(replaces(&pk, 7, &more, &held, held_hash));

        // A husk of another record of the same kind and writer, at its
        // count and time.
        let other = sign(Record {
            body: chat(9, "Plans", None),
            ..held.record.clone()
        });
        let other = sign(husk(&other, 7, held_hash).unwrap());
        assert!(!replaces(&pk, 7, &other, &held, held_hash));
    }

    /// A husk of a leveled chat keeps its `level`, which a reader of list 4,
    /// from before levels, doesn't know. So it names list 5, which that
    /// reader checks by its kind alone, as any later list's.
    #[test]
    fn a_leveled_chats_husk_is_of_list_5() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let held = sign(Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([3; 16]),
            n: 4,
            at: 5,
            body: Body::Chat {
                chat: ChatId::from_array([2; 16]),
                home: HomeId::from_array([3; 16]),
                title: "Trip".to_owned(),
                model: None,
                effort: None,
                level: Some(PrivacyLevel::Tee),
                re: None,
            },
            device: None,
        });
        let held_hash = [0xab; 32];
        let husk = husk(&held, 7, held_hash).unwrap();
        let Body::Purged { v, was, .. } = &husk.body else {
            panic!("Not a husk");
        };
        assert_eq!(serde_json::to_value(was).unwrap()["level"], json!("tee"));
        let kind = |body: &Body| mem::discriminant(body);
        assert!(*v > 4);
        assert_eq!(kind(was), kind(&held.record.body));
        assert!(replaces(&pk, 7, &sign(husk.clone()), &held, held_hash));
    }

    /// The husks of a chat with an effort and of a new chat's request with
    /// one keep it, which a reader of list 5, from before efforts, doesn't
    /// know. So they name list 6, which that reader checks by its kind
    /// alone, as any later list's. A `set_effort` holds no content, so it
    /// has no husk.
    #[test]
    fn a_husk_with_an_effort_is_of_list_6() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let record = |body| {
            sign(Record {
                v: Record::VERSION,
                epoch: 0,
                writer: WriterId::from_array([3; 16]),
                n: 4,
                at: 5,
                body,
                device: None,
            })
        };
        let effort = Some(Effort::from("high"));
        let chat = |title: &str| Body::Chat {
            chat: ChatId::from_array([2; 16]),
            home: HomeId::from_array([3; 16]),
            title: title.to_owned(),
            model: None,
            effort: effort.clone(),
            level: None,
            re: None,
        };
        let new_chat = |text: &str| {
            request(Request::NewChat {
                chat: ChatId::from_array([2; 16]),
                text: text.to_owned(),
                attachments: vec![],
                model: None,
                effort: effort.clone(),
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed: false,
            })
        };
        let held_hash = [0xab; 32];
        let cases = [(chat("Trip"), chat("")), (new_chat("Hi"), new_chat(""))];
        for (body, emptied) in cases {
            let held = record(body);
            let husk = husk(&held, 7, held_hash).unwrap();
            let Body::Purged { v, was, .. } = &husk.body else {
                panic!("Not a husk");
            };
            assert!(*v > 5);
            assert_eq!(**was, emptied);
            assert!(replaces(&pk, 7, &sign(husk.clone()), &held, held_hash));
        }

        let set_effort = record(request(Request::SetEffort { effort }));
        assert_eq!(husk(&set_effort, 7, held_hash), None);
    }

    /// The husk of a failed ack whose turn was cut off keeps its `cut`,
    /// which a reader of list 6, from before it, doesn't know. So it names
    /// a later list, which that reader checks by its kind alone. A husk
    /// that drops the `cut` doesn't take the ack's place.
    #[test]
    fn a_husk_keeps_an_acks_cut() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let ack = |message: &str, cut| Body::Ack {
            re: RecordRef {
                writer: WriterId::from_array([1; 16]),
                n: 5,
            },
            outcome: Outcome::Failed {
                message: message.to_owned(),
            },
            cut,
        };
        let held = sign(Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([3; 16]),
            n: 4,
            at: 5,
            body: ack("No answer", true),
            device: None,
        });
        let held_hash = [0xab; 32];
        let good = husk(&held, 7, held_hash).unwrap();
        let Body::Purged { v, was, .. } = &good.body else {
            panic!("Not a husk");
        };
        assert!(*v > 6);
        assert_eq!(**was, ack("", true));
        assert!(replaces(&pk, 7, &sign(good.clone()), &held, held_hash));

        let dropped = sign(Record {
            body: Body::Purged {
                v: *v,
                seq: 7,
                hash: held_hash,
                was: Box::new(ack("", false)),
            },
            ..good.clone()
        });
        assert!(!replaces(&pk, 7, &dropped, &held, held_hash));
    }

    /// The husk of a send that a client marked as going on from a turn's end
    /// keeps its `continues`, which a reader of list 8, from before it,
    /// doesn't know. So it names a later list, which that reader checks by
    /// its kind alone. A husk that drops the mark doesn't take the send's
    /// place.
    #[test]
    fn a_husk_keeps_a_sends_continues() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let send = |text: &str, continues| {
            request(Request::Send {
                text: text.to_owned(),
                attachments: vec![],
                tz: None,
                after_stop: None,
                continues,
            })
        };
        let held = sign(Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([1; 16]),
            n: 4,
            at: 5,
            body: send("Continue", true),
            device: None,
        });
        let held_hash = [0xab; 32];
        let good = husk(&held, 7, held_hash).unwrap();
        let Body::Purged { v, was, .. } = &good.body else {
            panic!("Not a husk");
        };
        assert!(*v > 8);
        assert_eq!(**was, send("", true));
        assert!(replaces(&pk, 7, &sign(good.clone()), &held, held_hash));

        let dropped = sign(Record {
            body: Body::Purged {
                v: *v,
                seq: 7,
                hash: held_hash,
                was: Box::new(send("", false)),
            },
            ..good.clone()
        });
        assert!(!replaces(&pk, 7, &dropped, &held, held_hash));
    }

    /// The husk of a new chat's request that names its effort outright keeps
    /// its `names_effort`, which a reader of list 9, from before it, doesn't
    /// know. So it names a later list, which that reader checks by its kind
    /// alone. A husk that drops the mark doesn't take the request's place.
    #[test]
    fn a_husk_keeps_a_new_chats_names_effort() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let new_chat = |text: &str, names_effort| {
            request(Request::NewChat {
                chat: ChatId::from_array([2; 16]),
                text: text.to_owned(),
                attachments: vec![],
                model: None,
                effort: None,
                names_effort,
                tz: None,
                opening: None,
                outside_confirmed: false,
            })
        };
        let held = sign(Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([1; 16]),
            n: 4,
            at: 5,
            body: new_chat("Hi", true),
            device: None,
        });
        let held_hash = [0xab; 32];
        let good = husk(&held, 7, held_hash).unwrap();
        let Body::Purged { v, was, .. } = &good.body else {
            panic!("Not a husk");
        };
        assert!(*v > 9);
        assert_eq!(**was, new_chat("", true));
        assert!(replaces(&pk, 7, &sign(good.clone()), &held, held_hash));

        let dropped = sign(Record {
            body: Body::Purged {
                v: *v,
                seq: 7,
                hash: held_hash,
                was: Box::new(new_chat("", false)),
            },
            ..good.clone()
        });
        assert!(!replaces(&pk, 7, &dropped, &held, held_hash));
    }

    /// The husk of a new chat's request keeps its `outside_confirmed`, which
    /// a reader of list 12, from before it, doesn't know. So it names a later
    /// list, which that reader checks by its kind alone. A husk that drops the
    /// mark doesn't take the request's place.
    #[test]
    fn a_husk_keeps_a_new_chats_outside_confirmed() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let new_chat = |text: &str, outside_confirmed| {
            request(Request::NewChat {
                chat: ChatId::from_array([2; 16]),
                text: text.to_owned(),
                attachments: vec![],
                model: None,
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed,
            })
        };
        let held = sign(Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([1; 16]),
            n: 4,
            at: 5,
            body: new_chat("Hi", true),
            device: None,
        });
        let held_hash = [0xab; 32];
        let good = husk(&held, 7, held_hash).unwrap();
        let Body::Purged { v, was, .. } = &good.body else {
            panic!("Not a husk");
        };
        assert!(*v > 12);
        assert_eq!(**was, new_chat("", true));
        assert!(replaces(&pk, 7, &sign(good.clone()), &held, held_hash));

        let dropped = sign(Record {
            body: Body::Purged {
                v: *v,
                seq: 7,
                hash: held_hash,
                was: Box::new(new_chat("", false)),
            },
            ..good.clone()
        });
        assert!(!replaces(&pk, 7, &dropped, &held, held_hash));
    }

    /// A husk of a call's node empties its preview, which list 1 doesn't
    /// name: one of an earlier list, or of this release's, that keeps it
    /// doesn't hold, nor take the node's place.
    #[test]
    fn a_husk_of_a_call_empties_its_preview() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let call = |input: &str, preview: Option<&str>| {
            let payload = Payload::ToolCall {
                call: String::new(),
                name: String::new(),
                input: input.to_owned(),
                gate: Some(Gate::Approval),
                reason: None,
                preview: preview.map(str::to_owned),
            };
            node(payload, false)
        };
        let held = sign(Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([3; 16]),
            n: 4,
            at: 5,
            body: call("{}", Some("Deletes it")),
            device: None,
        });
        let held_hash = [0xab; 32];
        let good = husk(&held, 7, held_hash).unwrap();
        let Body::Purged { was, .. } = &good.body else {
            panic!("Not a husk");
        };
        assert_eq!(**was, call("", None));
        assert!(replaces(&pk, 7, &sign(good.clone()), &held, held_hash));

        for v in 1..=HUSK_VERSION {
            let kept = sign(Record {
                body: Body::Purged {
                    v,
                    seq: 7,
                    hash: held_hash,
                    was: Box::new(call("", Some("Deletes it"))),
                },
                ..good.clone()
            });
            assert_eq!(kept.husk_hash(&pk, 7), None, "{v}");
            assert!(!replaces(&pk, 7, &kept, &held, held_hash), "{v}");
        }
    }

    /// A husk of a try's request keeps the routine the try names, which
    /// the reducer reads and isn't content: the husk, of this release's list,
    /// holds, and takes the request's place.
    #[test]
    fn a_husk_of_a_try_keeps_its_routine() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let tried = |text: &str| Body::Request {
            home: HomeId::from_array([3; 16]),
            chat: None,
            request: Request::NewChat {
                chat: ChatId::from_array([2; 16]),
                text: text.to_owned(),
                attachments: vec![],
                model: None,
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed: false,
            },
            run: None,
            trial: Some(RoutineId::from_array([8; 16])),
        };
        let held = sign(Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([3; 16]),
            n: 4,
            at: 5,
            body: tried("Summarize my mail"),
            device: None,
        });
        let held_hash = [0xab; 32];
        let good = husk(&held, 7, held_hash).unwrap();
        let Body::Purged { v, was, .. } = &good.body else {
            panic!("Not a husk");
        };
        assert_eq!((*v, &**was), (HUSK_VERSION, &tried("")));
        let good = sign(good);
        assert_eq!(good.husk_hash(&pk, 7), Some(held_hash));
        assert!(replaces(&pk, 7, &good, &held, held_hash));
    }

    /// A device's record is erased with its signature: the husk that takes
    /// its place has none, and one that has doesn't hold, as the first
    /// releases of its list read none that does. A husk of a later list may.
    #[test]
    fn a_devices_signature_is_erased_with_its_record() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let device = ed25519::KeyPair::from_seed(&[2; 32]);
        let pk = *account.public_key();
        let title = "Trip".to_owned();
        let held = Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([1; 16]),
            n: 4,
            at: 5,
            body: request(Request::Rename { title }),
            device: None,
        };
        let held = SignedRecord::sign_from_device(&account, &device, held);
        let held_hash = [0xab; 32];
        let replaces =
            |husk: SignedRecord| replaces(&pk, 7, &husk, &held, held_hash);

        let mut husk = husk(&held, 7, held_hash).expect("It is known");
        assert_eq!(husk.device, None);
        assert!(replaces(SignedRecord::sign(&account, husk.clone())));
        let signed =
            SignedRecord::sign_from_device(&account, &device, husk.clone());
        assert_eq!(signed.husk_hash(&pk, 7), None);
        assert!(!replaces(signed));

        let Body::Purged { v, .. } = &mut husk.body else {
            panic!("Not a husk");
        };
        *v = HUSK_VERSION + 1;
        let later = SignedRecord::sign_from_device(&account, &device, husk);
        assert!(replaces(later));
    }

    /// A husk of a first chat's request empties its opening, which list 4
    /// doesn't name: one of an earlier list, or of this release's, that
    /// keeps it doesn't hold, nor take the request's place.
    #[test]
    fn a_husk_of_a_first_chat_empties_its_opening() {
        let account = ed25519::KeyPair::from_seed(&[1; 32]);
        let pk = *account.public_key();
        let sign = |record: Record| SignedRecord::sign(&account, record);
        let first = |text: &str, opening: Option<&str>| {
            request(Request::NewChat {
                chat: ChatId::from_array([2; 16]),
                text: text.to_owned(),
                attachments: vec![],
                model: None,
                effort: None,
                names_effort: false,
                tz: None,
                opening: opening.map(str::to_owned),
                outside_confirmed: false,
            })
        };
        let opening = "Hi Sam, I'm your agent. Nice to meet you.";
        let held = sign(Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([3; 16]),
            n: 4,
            at: 5,
            body: first("Plan my week", Some(opening)),
            device: None,
        });
        let held_hash = [0xab; 32];
        let good = husk(&held, 7, held_hash).unwrap();
        let Body::Purged { was, .. } = &good.body else {
            panic!("Not a husk");
        };
        assert_eq!(**was, first("", None));
        assert!(replaces(&pk, 7, &sign(good.clone()), &held, held_hash));

        for v in 1..=HUSK_VERSION {
            let kept = sign(Record {
                body: Body::Purged {
                    v,
                    seq: 7,
                    hash: held_hash,
                    was: Box::new(first("", Some(opening))),
                },
                ..good.clone()
            });
            assert_eq!(kept.husk_hash(&pk, 7), None, "{v}");
            assert!(!replaces(&pk, 7, &kept, &held, held_hash), "{v}");
        }
    }

    #[test]
    fn a_purge_names_runs() {
        let owed = Owed {
            seqs: BTreeSet::from([1, 2, 3, 7, 9, 10]),
            blobs: BTreeMap::from([(file().hash, 3)]),
        };
        let purge = Body::Purge {
            seqs: vec![(1, 3), (7, 1), (9, 2)],
            blobs: vec![file().hash],
        };
        assert_eq!(owed.purge(), purge);
    }

    /// Batch by batch, what is owed goes in purges no larger than one
    /// takes, and each file no later than its last record: a file left for
    /// later still has its last record left too.
    #[test]
    fn batches_name_each_file_by_its_last_record() {
        let file = |i: u64| {
            let mut hash = [0; 32];
            hash[..8].copy_from_slice(&i.to_be_bytes());
            BlobHash::from_array(hash)
        };
        let mut owed = Owed {
            seqs: (1..=2_500).collect(),
            blobs: (0..600).map(|i| (file(i), 2_500 - 3 * i)).collect(),
        };
        let mut purges = 0;
        while !owed.is_empty() {
            let batch = owed.batch();
            assert!(!batch.is_empty());
            assert!(batch.seqs.len() <= PurgeRequest::MAX_HUSKS);
            assert!(batch.blobs.len() <= PurgeRequest::MAX_BLOBS);
            owed.seqs.retain(|seq| !batch.seqs.contains(seq));
            owed.blobs.retain(|blob, _| !batch.blobs.contains_key(blob));
            for last in owed.blobs.values() {
                assert!(owed.seqs.contains(last), "{last}");
            }
            purges += 1;
        }
        assert_eq!(purges, 3);
    }
}
