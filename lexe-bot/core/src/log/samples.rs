//! The sample logs in `test_data/logs`, which hold the reducer's rules
//! still. Each is a log as the server gives it, sealed under a test
//! account's keys, beside the summary of what it says, which every reader
//! of every release must read it to. A release adds samples, which
//! `generate` writes, and changes none.
//!
//! A summary's names are its own, so that no refactor of the model's types
//! changes it, and a record's contents appear as the log's JSON.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use lexe_crypto::ed25519;
use lexe_hex::hex::{self, FromHex};
use secrecy::Secret;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    enclave::PrivacyLevel,
    ids::{ChatId, Effort, HomeId, ModelId, NodeId, RoutineId, WriterId},
    keys::BotSeed,
    log::{
        Body, RecordRef, RoutineRun,
        model::{
            Change, Chat, DropCause, Model, Rejection, StrayAnswer,
            memory::HomeMemory,
        },
    },
    seal::LogKey,
};

#[cfg(test)]
mod generate;

/// A sample log, as its files hold it.
pub struct Sample {
    pub name: String,
    /// The test account's seed, from which its keys derive.
    pub seed: [u8; 32],
    /// The log's epoch, which its readers' replicas hold.
    pub epoch: u32,
    /// Each record's sequence number and its sealed bytes, in order, as
    /// the server gives them.
    pub entries: Vec<(u64, Vec<u8>)>,
    /// What every reader reads it to.
    pub summary: Value,
}

/// What a reader must agree on of a log. See the module docs.
#[derive(Serialize)]
struct Summary {
    epoch: Option<u32>,
    /// The last sequence number read.
    seq: u64,
    /// Each home's latest `home` record.
    homes: Vec<Value>,
    settings: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    privacy: Option<Value>,
    /// The latest `deposit` record of each key host, the latest last.
    deposits: Vec<Value>,
    prompts: Vec<HomePrompt>,
    /// Each home's latest `memory` record, as the model cut it. Absent
    /// while there are none, as in the samples from before it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    memories: Vec<MemorySummary>,
    /// The memory of each home that is more than its latest `memory`
    /// record. Absent while there are none, as in the samples from before
    /// them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    memory_entries: Vec<HomeEntries>,
    /// The latest `about` record, and the record that last changed each of
    /// its fields. Absent while there is none, as in the samples from
    /// before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    about: Option<AboutSummary>,
    chats: Vec<ChatSummary>,
    /// Absent while there are none, as in the samples from before them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bots: Vec<BotSummary>,
    /// The deleted chats that were bots then. Absent while there are none,
    /// as in the samples from before them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    deleted_bots: Vec<ChatId>,
    /// The pinned bots in the person's order. Absent while there are none,
    /// as in the samples from before them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bot_order: Vec<ChatId>,
    /// The sequence number of the first `read` record, of any chat. Absent
    /// while the log has none, as in the samples from before them.
    #[serde(skip_serializing_if = "Option::is_none")]
    reads_from: Option<u64>,
    pending: Vec<PendingSummary>,
    routines: Vec<RoutineSummary>,
    /// Each connection's latest `connection` record.
    connections: Vec<Value>,
    /// Each connector's latest `connector` record. Absent while there are
    /// none, as in the samples from before them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    connectors: Vec<Value>,
    /// Each connector's latest `tool_allow` record. Absent while there are
    /// none, as in the samples from before them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tool_allows: Vec<Value>,
    /// Each home's secrets that are kept, by home and name, as their latest
    /// `secret` records say. Absent while there are none, as in the samples
    /// from before them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    secrets: Vec<Value>,
    writers: Vec<WriterSummary>,
    skips: Vec<SkipSummary>,
    rejected: Vec<Note>,
    dropped: DroppedSummary,
    /// In the order the reader found out.
    stray_answers: Vec<Note>,
    /// The records it counted but didn't read: of a kind it doesn't know,
    /// or of a `v` that isn't 1.
    unread: Vec<Note>,
}

#[derive(Serialize)]
struct HomePrompt {
    home: HomeId,
    prompt: Value,
}

#[derive(Serialize)]
struct MemorySummary {
    memory: Value,
    writer: WriterId,
    at: u64,
}

#[derive(Serialize)]
struct HomeEntries {
    home: HomeId,
    /// The record that last changed what the memory says.
    changed: Option<ChangeSummary>,
    /// The lines that wait and the entries, in the order the memory lists
    /// them.
    entries: Vec<EntrySummary>,
}

#[derive(Serialize)]
struct EntrySummary {
    id: Value,
    text: String,
    /// The sequence number of the `add` that made it.
    #[serde(skip_serializing_if = "Option::is_none")]
    seq: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recorded: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_came_up: Option<u64>,
    /// Whether it is a line of the `memory` record that no `add` entered.
    waits: bool,
}

#[derive(Serialize)]
struct AboutSummary {
    about: Value,
    name_changed: Option<ChangeSummary>,
    tz_changed: Option<ChangeSummary>,
}

#[derive(Serialize)]
struct ChangeSummary {
    writer: WriterId,
    at: u64,
}

/// A chat that isn't deleted.
#[derive(Serialize)]
struct ChatSummary {
    chat: ChatId,
    home: HomeId,
    title: String,
    model: Option<ModelId>,
    /// Absent while its latest record names none, as in the samples from
    /// before efforts.
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<Effort>,
    /// Absent while none of its records names one, as in the samples from
    /// before levels.
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<PrivacyLevel>,
    head: Option<NodeId>,
    /// The nodes written for it, depth first from each root, the earliest
    /// written first. A root's parent, if any, is another chat's.
    nodes: Vec<Value>,
    /// The largest `seen` of its `read` records. Absent while it has none,
    /// as in the samples from before them.
    #[serde(skip_serializing_if = "Option::is_none")]
    seen: Option<u64>,
    /// What its `usage` records name each node for, by model, in the order
    /// of `nodes`. Absent while it has none, as in the samples from before
    /// them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    usage: Vec<UsageSummary>,
}

/// The sum of the `usage` records that name a node for a model.
#[derive(Serialize)]
struct UsageSummary {
    node: NodeId,
    model: ModelId,
    usage: Value,
}

/// A bot that isn't deleted.
#[derive(Serialize)]
struct BotSummary {
    chat: ChatId,
    /// Its latest `bot` record's.
    ghost: Value,
    since: u64,
    /// Absent while it isn't pinned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pin: Option<u64>,
}

#[derive(Serialize)]
struct PendingSummary {
    seq: u64,
    re: RecordRef,
    home: HomeId,
    /// The chat its answer must be about.
    chat: Option<ChatId>,
    request: Value,
    run: Option<RoutineRun>,
    /// The routine a try by hand is of. Absent for any other request, as in
    /// the samples from before tries.
    #[serde(skip_serializing_if = "Option::is_none")]
    trial: Option<RoutineId>,
    auto: bool,
    user_node: Option<NodeId>,
}

/// A routine that isn't deleted.
#[derive(Serialize)]
struct RoutineSummary {
    /// Its latest `routine` record's.
    routine: Value,
    last_run: Option<u64>,
}

#[derive(Serialize)]
struct WriterSummary {
    writer: WriterId,
    next_n: u64,
}

#[derive(Serialize)]
struct SkipSummary {
    seq: u64,
    writer: WriterId,
    /// The `n` the writer's next record should have had.
    expected: u64,
    /// The `n` it had.
    n: u64,
}

#[derive(Serialize)]
struct DroppedSummary {
    count: u64,
    last: Vec<Note>,
}

/// A record, by its sequence number, and why it is noted.
#[derive(Serialize)]
struct Note {
    seq: u64,
    why: &'static str,
}

impl Sample {
    /// Where the samples are.
    pub fn dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("test_data/logs")
    }

    /// Every sample, by name.
    pub fn all() -> Vec<Self> {
        let mut names = fs::read_dir(Self::dir())
            .expect("The samples' directory")
            .map(|entry| entry.expect("A sample's file").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "log"))
            .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        names.sort();
        names
            .into_iter()
            .map(|name| Self::read_files(&name))
            .collect()
    }

    /// The sample `name`, from its files.
    fn read_files(name: &str) -> Self {
        let dir = Self::dir();
        let log = fs::read_to_string(dir.join(format!("{name}.log")))
            .expect("A sample's log");
        let summary = fs::read_to_string(dir.join(format!("{name}.json")))
            .expect("A sample's summary");
        let summary = serde_json::from_str(&summary).expect("A summary");

        let (mut seed, mut epoch, mut entries) = (None, None, Vec::new());
        let lines = log
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'));
        for line in lines {
            let (key, value) = line.split_once(' ').expect("A key, a value");
            match key {
                "seed" =>
                    seed = Some(FromHex::from_hex(value).expect("A seed")),
                "epoch" => epoch = Some(value.parse().expect("An epoch")),
                seq => {
                    let seq = seq.parse::<u64>().expect("A sequence number");
                    assert_eq!(seq, entries.len() as u64 + 1, "{name}: {seq}");
                    entries.push((seq, hex::decode(value).expect("Hex")));
                }
            }
        }
        Self {
            name: name.to_owned(),
            seed: seed.expect("A seed line"),
            epoch: epoch.expect("An epoch line"),
            entries,
            summary,
        }
    }

    pub fn bot_seed(&self) -> BotSeed {
        BotSeed::new(Secret::new(self.seed))
    }

    /// The account key's public key, which checks devices' records.
    pub fn account_pk(&self) -> ed25519::PublicKey {
        *self.bot_seed().derive_account_key_pair().public_key()
    }

    pub fn log_key(&self) -> LogKey {
        self.bot_seed().derive_agent_secret().derive_log_key()
    }

    /// The log, read by the reducer alone.
    pub fn read(&self) -> Model {
        let log_key = self.log_key();
        let mut model = Model::new(self.account_pk(), self.epoch);
        for (seq, sealed) in &self.entries {
            let _ = match log_key.open_record(sealed) {
                Ok(signed) => model.apply(*seq, signed).map(drop),
                Err(_) => model.apply_unreadable(*seq),
            };
        }
        model
    }

    /// The summary of `model`, a reader's of this sample.
    pub fn summarize(&self, model: &Model) -> Value {
        let mut homes = model.homes().collect::<Vec<_>>();
        homes.sort_by_key(|home| home.home);
        let prompts = homes.iter().filter_map(|home| {
            let prompt = model.prompt(&home.home)?;
            Some(HomePrompt {
                home: home.home,
                prompt: helpers::json(prompt),
            })
        });
        let mut pending = homes
            .iter()
            .flat_map(|home| model.pending(&home.home))
            .map(|pending| PendingSummary {
                seq: pending.seq,
                re: pending.re,
                home: pending.home,
                chat: pending.chat,
                request: helpers::json(&pending.request),
                run: pending.run,
                trial: pending.trial,
                auto: pending.auto,
                user_node: pending.user_node,
            })
            .collect::<Vec<_>>();
        pending.sort_by_key(|pending| pending.seq);
        let mut chats = model.chats().collect::<Vec<_>>();
        chats.sort_by_key(|chat| chat.id);
        let mut routines = model.routines().collect::<Vec<_>>();
        routines.sort_by_key(|routine| routine.id);
        let mut connections = model.connections().collect::<Vec<_>>();
        connections.sort_by_key(|connection| connection.id);
        let mut writers = model.writers().collect::<Vec<_>>();
        writers.sort_by_key(|(writer, _)| **writer);
        let dropped = model.dropped();

        let summary = Summary {
            epoch: model.epoch(),
            seq: model.seq(),
            homes: homes.iter().map(helpers::json).collect(),
            settings: model.settings().map(helpers::json),
            privacy: model.privacy().revision.map(|revision| {
                let prefs = model.privacy();
                json!({
                    "revision": revision,
                    "tee_only": prefs.tee_only,
                    "non_tee_memory": prefs.non_tee_memory,
                    "warn_on_switch": prefs.warn_on_switch,
                    "unlocked_model": prefs.unlocked_model,
                })
            }),
            deposits: model.deposits().iter().map(helpers::json).collect(),
            prompts: prompts.collect(),
            memories: model
                .memories()
                .filter_map(|(_, memory)| memory.text())
                .map(|text| MemorySummary {
                    memory: helpers::json(&text.memory),
                    writer: text.name.writer,
                    at: text.at,
                })
                .collect(),
            memory_entries: model
                .memories()
                .filter(|(_, memory)| !memory.is_text_alone())
                .map(|(home, memory)| helpers::entries(home, memory))
                .collect(),
            about: model.about().map(|entry| AboutSummary {
                about: helpers::json(&entry.about),
                name_changed: entry.name_changed.map(ChangeSummary::of),
                tz_changed: entry.tz_changed.map(ChangeSummary::of),
            }),
            chats: chats.into_iter().map(|c| helpers::chat(model, c)).collect(),
            bots: model
                .bots()
                .map(|bot| BotSummary {
                    chat: bot.chat,
                    ghost: helpers::json(&bot.ghost),
                    since: bot.since,
                    pin: bot.pin,
                })
                .collect(),
            deleted_bots: model
                .deleted_chats()
                .map(|chat| chat.id)
                .filter(|chat| model.was_bot(chat))
                .collect(),
            bot_order: model.bot_order().to_vec(),
            reads_from: model.reads_from(),
            pending,
            routines: routines
                .into_iter()
                .map(|routine| RoutineSummary {
                    routine: helpers::json(routine),
                    last_run: model.last_run(&routine.id),
                })
                .collect(),
            connections: connections.iter().map(helpers::json).collect(),
            connectors: model.connectors().map(helpers::json).collect(),
            tool_allows: model.tool_allows().map(helpers::json).collect(),
            secrets: homes
                .iter()
                .flat_map(|home| model.secrets(&home.home))
                .map(helpers::json)
                .collect(),
            writers: writers
                .into_iter()
                .map(|(writer, next_n)| WriterSummary {
                    writer: *writer,
                    next_n,
                })
                .collect(),
            skips: model
                .skips()
                .iter()
                .map(|skip| SkipSummary {
                    seq: skip.seq,
                    writer: skip.writer,
                    expected: skip.missing.start,
                    n: skip.missing.end,
                })
                .collect(),
            rejected: model
                .rejected()
                .iter()
                .map(|(seq, rejection)| Note {
                    seq: *seq,
                    why: names::rejection(*rejection),
                })
                .collect(),
            dropped: DroppedSummary {
                count: dropped.count,
                last: dropped
                    .last
                    .iter()
                    .map(|(seq, cause)| Note {
                        seq: *seq,
                        why: names::drop_cause(*cause),
                    })
                    .collect(),
            },
            stray_answers: model
                .stray_answers()
                .iter()
                .map(|(seq, stray)| Note {
                    seq: *seq,
                    why: names::stray_answer(*stray),
                })
                .collect(),
            unread: self.unread(model),
        };
        serde_json::to_value(summary).expect("Summaries serialize")
    }

    /// The summary as a reader reads the sample again from its replica,
    /// which kept only the hash of each record it dropped, and, if
    /// `uncounted`, of each it rejected without counting it: as a replay,
    /// or past the largest `n`. It reads each such record as unreadable.
    pub fn reread_summary(&self, uncounted: bool) -> Value {
        let mut summary = self.summary.clone();
        let dropped = summary["dropped"]["last"].take();
        let dropped = dropped.as_array().expect("Dropped records");
        assert_eq!(summary["dropped"]["count"], dropped.len());
        summary["dropped"] = json!({ "count": 0, "last": [] });

        let rejected = summary["rejected"].as_array_mut().expect("Rejected");
        let hashed = ["replayed", "overflow"];
        for note in rejected.iter_mut() {
            if uncounted && hashed.iter().any(|why| note["why"] == *why) {
                note["why"] = json!(names::rejection(Rejection::Unreadable));
            }
        }
        let unreadable =
            |note: &Value| json!({ "seq": note["seq"], "why": "unreadable" });
        rejected.extend(dropped.iter().map(unreadable));
        rejected.sort_by_key(|note| note["seq"].as_u64());
        summary
    }

    /// The records `model` counted but didn't read, by sequence number.
    fn unread(&self, model: &Model) -> Vec<Note> {
        let rejected = model.rejected();
        let versions = rejected
            .iter()
            .filter(|(_, rejection)| *rejection == Rejection::Version)
            .map(|(seq, _)| *seq);
        let not_applied = rejected
            .iter()
            .map(|(seq, _)| *seq)
            .chain(model.dropped().last.iter().map(|(seq, _)| *seq))
            .collect::<BTreeSet<_>>();
        let log_key = self.log_key();
        let unknown = self.entries.iter().filter_map(|(seq, sealed)| {
            let signed = log_key.open_record(sealed).ok()?;
            let unknown = matches!(signed.record.body, Body::Unknown);
            (unknown && !not_applied.contains(seq)).then_some(*seq)
        });
        let mut unread = versions
            .map(|seq| Note {
                seq,
                why: "version",
            })
            .chain(unknown.map(|seq| Note { seq, why: "kind" }))
            .collect::<Vec<_>>();
        unread.sort_by_key(|note| note.seq);
        unread
    }
}

impl ChangeSummary {
    fn of(change: Change) -> Self {
        let Change { writer, at } = change;
        Self { writer, at }
    }
}

/// The names a summary gives what the model notes, which outlast the
/// variants' names.
mod names {
    use super::*;

    /// Every [`Rejection`]. A variant added to it breaks the match in
    /// [`rejection`], beside this list, which must then take it too.
    #[cfg(test)]
    pub(super) const REJECTIONS: [Rejection; 32] = [
        Rejection::Unreadable,
        Rejection::Replayed,
        Rejection::Overflow,
        Rejection::Version,
        Rejection::NotDevice,
        Rejection::NotHome,
        Rejection::NotItsHome,
        Rejection::UnknownHome,
        Rejection::HomeRetired,
        Rejection::KeyChanged,
        Rejection::UnknownChat,
        Rejection::ChatDeleted,
        Rejection::ChatExists,
        Rejection::HomeChanged,
        Rejection::NodeExists,
        Rejection::NotAtHead,
        Rejection::UnknownNode,
        Rejection::BadApproval,
        Rejection::WrongAuthor,
        Rejection::OtherHome,
        Rejection::WrongChat,
        Rejection::UnknownRoutine,
        Rejection::RoutineDisabled,
        Rejection::RanAlready,
        Rejection::Disconnected,
        Rejection::UnknownConnector,
        Rejection::Removed,
        Rejection::BadPurge,
        Rejection::BadRead,
        Rejection::NoEntry,
        Rejection::NoLine,
        Rejection::ShareChanged,
    ];

    /// Every [`StrayAnswer`], as [`REJECTIONS`] is every rejection.
    #[cfg(test)]
    pub(super) const STRAY_ANSWERS: [StrayAnswer; 4] = [
        StrayAnswer::Second,
        StrayAnswer::OtherHome,
        StrayAnswer::OtherChat,
        StrayAnswer::WrongKind,
    ];

    /// Every [`DropCause`], as [`REJECTIONS`] is every rejection.
    #[cfg(test)]
    pub(super) const DROP_CAUSES: [DropCause; 2] =
        [DropCause::Signature, DropCause::Epoch];

    pub(super) fn rejection(rejection: Rejection) -> &'static str {
        match rejection {
            Rejection::Unreadable => "unreadable",
            Rejection::Replayed => "replayed",
            Rejection::Overflow => "overflow",
            Rejection::Version => "version",
            Rejection::NotDevice => "not_device",
            Rejection::NotHome => "not_home",
            Rejection::NotItsHome => "not_its_home",
            Rejection::UnknownHome => "unknown_home",
            Rejection::HomeRetired => "home_retired",
            Rejection::KeyChanged => "key_changed",
            Rejection::UnknownChat => "unknown_chat",
            Rejection::ChatDeleted => "chat_deleted",
            Rejection::ChatExists => "chat_exists",
            Rejection::HomeChanged => "home_changed",
            Rejection::NodeExists => "node_exists",
            Rejection::NotAtHead => "not_at_head",
            Rejection::UnknownNode => "unknown_node",
            Rejection::BadApproval => "bad_approval",
            Rejection::WrongAuthor => "wrong_author",
            Rejection::OtherHome => "other_home",
            Rejection::WrongChat => "wrong_chat",
            Rejection::UnknownRoutine => "unknown_routine",
            Rejection::RoutineDisabled => "routine_disabled",
            Rejection::RanAlready => "ran_already",
            Rejection::Disconnected => "disconnected",
            Rejection::UnknownConnector => "unknown_connector",
            Rejection::Removed => "removed",
            Rejection::BadPurge => "bad_purge",
            Rejection::BadRead => "bad_read",
            Rejection::NoEntry => "no_entry",
            Rejection::NoLine => "no_line",
            Rejection::ShareChanged => "share_changed",
        }
    }

    pub(super) fn stray_answer(stray: StrayAnswer) -> &'static str {
        match stray {
            StrayAnswer::Second => "second",
            StrayAnswer::OtherHome => "other_home",
            StrayAnswer::OtherChat => "other_chat",
            StrayAnswer::WrongKind => "wrong_kind",
        }
    }

    pub(super) fn drop_cause(cause: DropCause) -> &'static str {
        match cause {
            DropCause::Signature => "signature",
            DropCause::Epoch => "epoch",
        }
    }
}

mod helpers {
    use super::*;

    /// `value` as the log's JSON.
    pub(super) fn json(value: &impl Serialize) -> Value {
        serde_json::to_value(value).expect("Records serialize")
    }

    pub(super) fn entries(home: HomeId, memory: &HomeMemory) -> HomeEntries {
        let entries = memory.listed().into_iter().map(|entry| EntrySummary {
            id: json(&entry.id),
            text: entry.text.to_owned(),
            seq: entry.seq,
            recorded: entry.recorded,
            last_came_up: entry.last_came_up,
            waits: entry.waits,
        });
        HomeEntries {
            home,
            changed: memory.changed().map(ChangeSummary::of),
            entries: entries.collect(),
        }
    }

    pub(super) fn chat(model: &Model, chat: &Chat) -> ChatSummary {
        let ours = chat.nodes.iter().collect::<BTreeSet<_>>();
        let entry = |id: &NodeId| model.node(id).expect("A chat's node");
        let roots = chat.nodes.iter().filter(|id| {
            entry(id)
                .node
                .parent
                .is_none_or(|parent| !ours.contains(&parent))
        });

        // Depth first, so each node's children follow it.
        let mut nodes = Vec::with_capacity(chat.nodes.len());
        let mut usage = Vec::new();
        let mut next = roots.rev().collect::<Vec<_>>();
        while let Some(id) = next.pop() {
            let found = entry(id);
            nodes.push(json(&found.node));
            let sums = model.usage(id).map(|(called, used)| UsageSummary {
                node: *id,
                model: called.clone(),
                usage: json(used),
            });
            usage.extend(sums);
            let children = found.children.iter().filter(|c| ours.contains(c));
            next.extend(children.rev());
        }
        ChatSummary {
            chat: chat.id,
            home: chat.home,
            title: chat.title.clone(),
            model: chat.model.clone(),
            effort: chat.effort.clone(),
            level: chat.level,
            head: chat.head,
            nodes,
            seen: model.seen(&chat.id),
            usage,
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::log::{Payload, Record, Request};

    /// Each record of `sample` that opens, by sequence number.
    fn records(sample: &Sample) -> Vec<(u64, Record)> {
        let log_key = sample.log_key();
        let opened = sample.entries.iter().filter_map(|(seq, sealed)| {
            let signed = log_key.open_record(sealed).ok()?;
            Some((*seq, signed.record))
        });
        opened.collect()
    }

    /// The `kind` that tags `value` in the log's JSON.
    fn kind(value: &impl Serialize) -> Value {
        helpers::json(value)["kind"].take()
    }

    /// Every sample reads to its summary.
    #[test]
    fn every_sample_reads_to_its_summary() {
        let samples = Sample::all();
        assert_eq!(samples.len(), generate::logs().len());
        for sample in samples {
            let summary = sample.summarize(&sample.read());
            let read = serde_json::to_string_pretty(&summary).unwrap();
            assert_eq!(summary, sample.summary, "{}:\n{read}", sample.name);
        }
    }

    /// Every record of the samples comes back the same through the types,
    /// as a device checks before it erases one, but for those written as a
    /// later release would: these, by sample and sequence number.
    #[test]
    fn records_come_back_the_same() {
        let later = [
            ("answers", 36),
            ("answers", 39),
            ("answers", 40),
            ("counts-and-unknowns", 6),
            ("counts-and-unknowns", 7),
            ("counts-and-unknowns", 9),
            ("counts-and-unknowns", 10),
            ("previews", 17),
            ("device-signatures", 7),
            ("device-signatures", 12),
            ("device-signatures", 13),
            ("device-signatures", 14),
            ("secrets", 10),
            ("connectors", 19),
            ("levels", 14),
            ("memory-entries", 15),
            ("erased-entries", 15),
            ("erased-entries", 16),
        ];
        let later =
            BTreeSet::from(later.map(|(name, seq)| (name.to_owned(), seq)));
        let mut changed = BTreeSet::new();
        for sample in Sample::all() {
            let log_key = sample.log_key();
            for (seq, sealed) in &sample.entries {
                let Ok(signed) = log_key.open_record(sealed) else {
                    continue;
                };
                let json = serde_json::from_slice::<Value>(&signed.json);
                if json.unwrap() != helpers::json(&signed.record) {
                    changed.insert((sample.name.clone(), *seq));
                }
            }
        }
        assert_eq!(changed, later);
    }

    /// A device's signature is checked as it was when the sample was
    /// written: each that held then, and no other, still gives its key.
    #[test]
    fn device_signatures_give_the_same_keys() {
        let sample = Sample::read_files("device-signatures");
        let log_key = sample.log_key();
        let keys = sample.entries.iter().filter_map(|(seq, sealed)| {
            Some((*seq, log_key.open_record(sealed).unwrap().device()?))
        });
        let [phone, tablet] = [[0xf1; 32], [0xf2; 32]]
            .map(|seed| *ed25519::KeyPair::from_seed(&seed).public_key());
        let expected = [
            (1, phone),
            (2, phone),
            (7, tablet),
            (18, phone),
            (20, phone),
            (21, phone),
        ];
        assert_eq!(keys.collect::<Vec<_>>(), expected);
    }

    /// Every sample that the generator makes is kept.
    #[test]
    fn every_generated_sample_is_kept() {
        for log in generate::logs() {
            let name = log.name();
            for ext in ["log", "json"] {
                let path = Sample::dir().join(format!("{name}.{ext}"));
                assert!(path.exists(), "{name}.{ext} isn't generated");
            }
        }
    }

    /// Between them, the samples hold every kind of record, request and
    /// node, one of a kind no release knows of each, and every rejection,
    /// stray answer and cause of a drop. So a release that adds one adds a
    /// sample with it.
    #[test]
    fn the_samples_cover_every_kind_and_rule() {
        let (mut seen, mut notes) = (BTreeSet::new(), BTreeSet::new());
        for sample in Sample::all() {
            for (_, record) in records(&sample) {
                seen.insert(("record", kinds::record(&record.body)));
                assert_eq!(kinds::record(&record.body), kind(&record.body));
                match &record.body {
                    Body::Request { request, .. } => {
                        seen.insert(("request", kinds::request(request)));
                        assert_eq!(kinds::request(request), kind(request));
                    }
                    Body::Node(node) => {
                        let payload = &node.payload;
                        seen.insert(("node", kinds::payload(payload)));
                        assert_eq!(kinds::payload(payload), kind(payload));
                    }
                    _ => (),
                }
            }
            let summary = &sample.summary;
            let named = |list: &str, of: &Value| -> Vec<(String, String)> {
                let notes = of.as_array().expect("Notes");
                let why =
                    |note: &Value| note["why"].as_str().unwrap().to_owned();
                notes
                    .iter()
                    .map(|note| (list.to_owned(), why(note)))
                    .collect()
            };
            notes.extend(named("rejected", &summary["rejected"]));
            notes.extend(named("dropped", &summary["dropped"]["last"]));
            notes.extend(named("stray", &summary["stray_answers"]));
            notes.extend(named("unread", &summary["unread"]));
        }

        let all_kinds = kinds::RECORDS
            .iter()
            .map(|kind| ("record", *kind))
            .chain(kinds::REQUESTS.iter().map(|kind| ("request", *kind)))
            .chain(kinds::PAYLOADS.iter().map(|kind| ("node", *kind)))
            .chain(["record", "request", "node"].map(|of| (of, "unknown")));
        for (of, kind) in all_kinds {
            assert!(seen.contains(&(of, kind)), "No {of} of kind {kind}");
        }
        let all_notes = names::REJECTIONS
            .map(|rejection| ("rejected", names::rejection(rejection)))
            .into_iter()
            .chain(
                names::DROP_CAUSES.map(|c| ("dropped", names::drop_cause(c))),
            )
            .chain(
                names::STRAY_ANSWERS.map(|s| ("stray", names::stray_answer(s))),
            )
            .chain([("unread", "kind"), ("unread", "version")]);
        for (list, why) in all_notes {
            let note = (list.to_owned(), why.to_owned());
            assert!(notes.contains(&note), "No {list} note of {why}");
        }
    }

    /// The kinds of records, requests and nodes, as the log names them. A
    /// variant added to one of their enums breaks its match, beside its
    /// list, which must then take it too.
    mod kinds {
        use super::*;

        pub(super) const RECORDS: [&str; 26] = [
            "home",
            "settings",
            "privacy",
            "request",
            "delete",
            "read",
            "chat",
            "node",
            "head",
            "bot",
            "bot_order",
            "ack",
            "routine",
            "prompt",
            "memory",
            "memory_entry",
            "about",
            "connection",
            "connector",
            "tool_allow",
            "deposit",
            "secret",
            "purged",
            "purge",
            "share",
            "share_stopped",
        ];
        pub(super) const REQUESTS: [&str; 17] = [
            "new_chat",
            "send",
            "set_head",
            "edit",
            "regenerate",
            "fork",
            "rename",
            "set_model",
            "approve",
            "routine",
            "run_routine",
            "disconnect",
            "set_bot",
            "set_effort",
            "remove_connector",
            "select_model",
            "stop_share",
        ];
        pub(super) const PAYLOADS: [&str; 7] = [
            "user",
            "assistant",
            "tool_call",
            "approval",
            "tool_result",
            "summary",
            "effect",
        ];

        pub(super) fn record(body: &Body) -> &'static str {
            match body {
                Body::Home(_) => "home",
                Body::Settings(_) => "settings",
                Body::Privacy(_) => "privacy",
                Body::Request { .. } => "request",
                Body::Delete { .. } => "delete",
                Body::Read { .. } => "read",
                Body::Chat { .. } => "chat",
                Body::Node(_) => "node",
                Body::Head { .. } => "head",
                Body::Usage { .. } => "usage",
                Body::Share(_) => "share",
                Body::ShareStopped { .. } => "share_stopped",
                Body::Bot { .. } => "bot",
                Body::BotOrder { .. } => "bot_order",
                Body::Ack { .. } => "ack",
                Body::Routine { .. } => "routine",
                Body::Prompt(_) => "prompt",
                Body::Memory(_) => "memory",
                Body::MemoryEntry { .. } => "memory_entry",
                Body::About(_) => "about",
                Body::Connection { .. } => "connection",
                Body::Connector { .. } => "connector",
                Body::ToolAllow(_) => "tool_allow",
                Body::Deposit(_) => "deposit",
                Body::Secret(_) => "secret",
                Body::Purged { .. } => "purged",
                Body::Purge { .. } => "purge",
                Body::Unknown => "unknown",
            }
        }

        pub(super) fn request(request: &Request) -> &'static str {
            match request {
                Request::NewChat { .. } => "new_chat",
                Request::Send { .. } => "send",
                Request::SetHead { .. } => "set_head",
                Request::Edit { .. } => "edit",
                Request::Regenerate { .. } => "regenerate",
                Request::Fork { .. } => "fork",
                Request::Rename { .. } => "rename",
                Request::SetModel { .. } => "set_model",
                Request::Approve { .. } => "approve",
                Request::Routine(_) => "routine",
                Request::RunRoutine { .. } => "run_routine",
                Request::Disconnect { .. } => "disconnect",
                Request::SetBot { .. } => "set_bot",
                Request::SetEffort { .. } => "set_effort",
                Request::RemoveConnector { .. } => "remove_connector",
                Request::SelectModel { .. } => "select_model",
                Request::StopShare { .. } => "stop_share",
                Request::Unknown => "unknown",
            }
        }

        pub(super) fn payload(payload: &Payload) -> &'static str {
            match payload {
                Payload::User { .. } => "user",
                Payload::Assistant { .. } => "assistant",
                Payload::ToolCall { .. } => "tool_call",
                Payload::Approval { .. } => "approval",
                Payload::ToolResult { .. } => "tool_result",
                Payload::Summary { .. } => "summary",
                Payload::Effect { .. } => "effect",
                Payload::Unknown => "unknown",
            }
        }
    }
}
