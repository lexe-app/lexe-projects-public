//! Writes the sample logs, from fixed seeds, ids and times:
//!
//! ```bash
//! $ cargo test -p lexe-bot-core --lib -- log::samples::generate --ignored
//! ```
//!
//! It writes each sample whose files aren't there, and leaves those that
//! are, unless `LEXE_BOT_REGENERATE_LOGS=1` has it write them again, which
//! the README beside them allows only before the first release.

use std::{collections::BTreeMap, env};

use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    ids::{DataDiskId, InstanceId},
    measure::Sha256Digest,
};
use lexe_crypto::rng::FastRng;
use serde_json::Map;

use super::*;
use crate::{
    ghost::{Ghost, GhostColor, GhostShape},
    ids::{BlobHash, ConnectionId, ConnectorId, Effort, RoutineId},
    keys::{AgentSecret, HomeKey},
    log::{
        About, AllowedTool, BlobRef, Connection, ConnectionProvider,
        ConnectionState, Connector, ConnectorState, ConnectorTool, Deposit,
        DeviceSig, EntryId, EntryOp, Gate, GateReason, Grant, HeldDeposit,
        Home, HomeKind, KeyHost, MAX_MEMORY_LEN, Memory, Mode, ModelChoice,
        ModelSelection, ModelTarget, Node, Outcome, OwnChat, Part, Payload,
        Privacy, PrivacyChange, PrivacyRevision, Prompt, Record, Request,
        Routine, Schedule, SecretUse, Settings, StopShare, ToolAllow, Usage,
        UserSecret, WalletBudget,
        erase::{self, Owed},
        model::NotApplied,
    },
    share::{ShareId, ShareKey, ShareRecord},
};

/// Writes the samples. See the module docs.
#[test]
#[ignore]
fn generate() {
    let regenerate = env::var("LEXE_BOT_REGENERATE_LOGS").as_deref() == Ok("1");
    for log in logs() {
        log.finish(regenerate);
    }
}

/// Every sample, as it is written.
pub(super) fn logs() -> Vec<Log> {
    vec![
        chats(),
        homes_and_routines(),
        rejections(),
        answers(),
        counts_and_unknowns(),
        signatures_and_epochs(),
        memory(),
        titles(),
        runs_by_hand(),
        secrets(),
        erasing(),
        about(),
        previews(),
        reads(),
        tries(),
        bots(),
        connectors(),
        usage(),
        device_signatures(),
        levels(),
        efforts(),
        privacy(),
        select_model(),
        memory_entries(),
        erased_entries(),
        shares(),
        own_chats(),
    ]
}

/// A sample log as it is written.
pub(super) struct Log {
    name: &'static str,
    /// What it holds, for its file's header.
    about: &'static str,
    seed: [u8; 32],
    account: ed25519::KeyPair,
    agent: AgentSecret,
    log_key: LogKey,
    rng: FastRng,
    /// The homes' keys: a cloud home's derives from the agent secret, and a
    /// machine home's, random in use, is fixed here.
    home_keys: BTreeMap<WriterId, HomeKey>,
    /// What the log says so far, which checks that each record does what
    /// the sample means it to.
    model: Model,
    /// The log file's lines after its header.
    lines: Vec<String>,
    entries: Vec<(u64, Vec<u8>)>,
}

/// What a record must do as the model reads it.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Expect {
    Applied,
    Rejected(Rejection),
    Dropped(DropCause),
}

impl Log {
    /// When the first record is written; each next one is a minute later.
    const START_AT: u64 = 1_800_000_000_000;

    fn new(name: &'static str, about: &'static str, seed_byte: u8) -> Self {
        let seed = [seed_byte; 32];
        let bot_seed = BotSeed::new(Secret::new(seed));
        let account = bot_seed.derive_account_key_pair();
        let agent = bot_seed.derive_agent_secret();
        Self {
            name,
            about,
            seed,
            model: Model::new(*account.public_key(), 0),
            account,
            log_key: agent.derive_log_key(),
            agent,
            rng: FastRng::from_u64(u64::from(seed_byte)),
            home_keys: BTreeMap::new(),
            lines: Vec::new(),
            entries: Vec::new(),
        }
    }

    pub(super) fn name(&self) -> &str {
        self.name
    }

    /// The log's epoch, which its model was made with.
    fn epoch(&self) -> u32 {
        self.model.epoch().expect("A sample's model has an epoch")
    }

    /// Writes the sample's files, unless they are there and not to be
    /// written again.
    fn finish(self, regenerate: bool) {
        let dir = Sample::dir();
        let log_path = dir.join(format!("{}.log", self.name));
        let summary_path = dir.join(format!("{}.json", self.name));
        if !regenerate && (log_path.exists() || summary_path.exists()) {
            println!("{}: kept", self.name);
            return;
        }

        let sample = Sample {
            name: self.name.to_owned(),
            seed: self.seed,
            epoch: self.epoch(),
            entries: self.entries,
            summary: Value::Null,
        };
        let summary = sample.summarize(&sample.read());
        let header = [
            format!("# {}: {}", self.name, self.about),
            "# Its keys are test keys. See README.md.".to_owned(),
            format!("seed {}", hex::encode(&self.seed)),
            format!("epoch {}", sample.epoch),
        ];
        let lines = header.into_iter().chain(self.lines);
        let log = lines.map(|line| line + "\n").collect::<String>();
        let summary = serde_json::to_string_pretty(&summary).unwrap() + "\n";
        fs::create_dir_all(&dir).unwrap();
        fs::write(log_path, log).unwrap();
        fs::write(summary_path, summary).unwrap();
        println!("{}: written", self.name);
    }

    /// Adds `home`, a cloud home, whose key derives from the agent secret;
    /// returns its key's public half.
    fn cloud(&mut self, home: HomeId) -> ed25519::PublicKey {
        self.add_home(home, self.agent.derive_home_key(&home))
    }

    /// Adds `home`, a machine home whose key's seed is all `key_byte`.
    fn machine(&mut self, home: HomeId, key_byte: u8) -> ed25519::PublicKey {
        self.add_home(home, HomeKey::new(Secret::new([key_byte; 32])))
    }

    fn add_home(&mut self, home: HomeId, key: HomeKey) -> ed25519::PublicKey {
        let pk = *key.public_key();
        self.home_keys.insert(home.into(), key);
        pk
    }

    /// The next record's sequence number.
    fn next_seq(&self) -> u64 {
        self.entries.len() as u64 + 1
    }

    /// When the next record is written.
    fn now(&self) -> u64 {
        Self::START_AT + 60_000 * self.next_seq()
    }

    /// Node `id` of `chat`, written now.
    fn node(
        &self,
        id: NodeId,
        chat: ChatId,
        parent: Option<NodeId>,
        payload: Payload,
    ) -> Body {
        Body::Node(Node {
            id,
            chat,
            parent,
            at: self.now(),
            re: None,
            payload,
            harness: None,
        })
    }

    /// An approval node of `chat`, under call `call`, which answers the
    /// `approve` request `re`.
    fn approval(
        &self,
        id: NodeId,
        chat: ChatId,
        call: NodeId,
        allow: bool,
        re: RecordRef,
    ) -> Body {
        Body::Node(Node {
            id,
            chat,
            parent: Some(call),
            at: self.now(),
            re: Some(re),
            payload: Payload::Approval {
                call,
                allow,
                sig: None,
            },
            harness: None,
        })
    }

    /// Writes `body` as `writer`, which the model applies; returns its name.
    fn write(
        &mut self,
        writer: impl Into<WriterId>,
        body: Body,
        note: &str,
    ) -> RecordRef {
        let writer = writer.into();
        self.append(writer, writer, body, |_| (), Expect::Applied, note)
    }

    /// Writes `body` as `writer`, which the model rejects as `rejection`.
    fn reject(
        &mut self,
        writer: impl Into<WriterId>,
        body: Body,
        rejection: Rejection,
        note: &str,
    ) -> RecordRef {
        let writer = writer.into();
        let expect = Expect::Rejected(rejection);
        self.append(writer, writer, body, |_| (), expect, note)
    }

    /// Writes `body` as `writer`, as `edit` changes its JSON, to write what
    /// this release wouldn't: a later version's, or a forger's.
    fn edited(
        &mut self,
        writer: impl Into<WriterId>,
        body: Body,
        edit: impl FnOnce(&mut Value),
        expect: Expect,
        note: &str,
    ) -> RecordRef {
        let writer = writer.into();
        self.append(writer, writer, body, edit, expect, note)
    }

    /// `writer`'s next record of `body`, as `edit` changes its JSON, signed
    /// by `signer`'s key and appended; returns its name.
    fn append(
        &mut self,
        writer: WriterId,
        signer: WriterId,
        body: Body,
        edit: impl FnOnce(&mut Value),
        expect: Expect,
        note: &str,
    ) -> RecordRef {
        let record = Record {
            v: Record::VERSION,
            epoch: self.epoch(),
            writer,
            n: self.model.next_n(&writer),
            at: self.now(),
            body,
            device: None,
        };
        let mut json = serde_json::to_value(&record).unwrap();
        edit(&mut json);
        let name = serde_json::from_value::<RecordRef>(json.clone()).unwrap();
        let json = serde_json::to_vec(&json).unwrap();
        let key = self
            .home_keys
            .get(&signer)
            .map_or(&self.account, HomeKey::key_pair);
        let sealed = self
            .log_key
            .seal_record_json(&mut self.rng, key, &json)
            .unwrap();
        self.append_sealed(sealed, expect, note);
        name
    }

    /// Erases what `owed` names: replaces each record with its husk, which
    /// names `list` as its `v`, signed with the account key, and appends a
    /// device's purge, which must leave the model as a reader of the log
    /// now reads it.
    fn erase(&mut self, owed: &Owed, list: u8, note: &str) {
        let account_pk = *self.account.public_key();
        for &seq in owed.seqs() {
            let at = seq as usize - 1;
            let sealed = &self.entries[at].1;
            let signed = self.log_key.open_record(sealed).unwrap();
            let hash =
                erase::entry_hash(&account_pk, seq, sealed, Some(&signed));
            let mut husk = erase::husk(&signed, seq, hash).expect("A husk");
            let Body::Purged { v, .. } = &mut husk.body else {
                panic!("Not a husk");
            };
            *v = list;
            let sealed = self
                .log_key
                .seal_record(&mut self.rng, &self.account, &husk)
                .unwrap();
            self.lines[2 * at].insert_str(2, "[Erased] ");
            self.lines[2 * at + 1] = format!("{seq} {}", hex::encode(&sealed));
            self.entries[at].1 = sealed;
        }
        self.write(d1(), owed.purge(), note);

        let mut read = Model::new(account_pk, self.epoch());
        for (seq, sealed) in &self.entries {
            let signed = self.log_key.open_record(sealed).unwrap();
            let _ = read.apply(*seq, signed);
        }
        assert_eq!(format!("{read:?}"), format!("{:?}", self.model));
        assert!(read.owed().is_empty());
    }

    /// Appends `sealed`, which the model must read as `expect`.
    fn append_sealed(&mut self, sealed: Vec<u8>, expect: Expect, note: &str) {
        let seq = self.next_seq();
        let read = match self.log_key.open_record(&sealed) {
            Ok(signed) => match self.model.apply(seq, signed) {
                Ok(_) => Expect::Applied,
                Err(NotApplied::Rejected { rejection, .. }) =>
                    Expect::Rejected(rejection),
                Err(NotApplied::Dropped) => {
                    let (_, cause) = self.model.dropped().last.back().unwrap();
                    Expect::Dropped(*cause)
                }
                Err(NotApplied::OutOfOrder) => panic!("Out of order"),
            },
            Err(_) => {
                self.model.apply_unreadable(seq).unwrap();
                Expect::Rejected(Rejection::Unreadable)
            }
        };
        assert_eq!(read, expect, "{}, record {seq}: {note}", self.name);
        self.lines.push(format!("# {note}"));
        self.lines.push(format!("{seq} {}", hex::encode(&sealed)));
        self.entries.push((seq, sealed));
    }
}

// --- The samples --- //

/// When a routine's occurrence is due, and a day.
const OCCURRENCE: u64 = 1_800_003_600_000;
const DAY: u64 = 86_400_000;

fn chats() -> Log {
    let mut log = Log::new(
        "chats",
        "A chat's life, with every kind of node, and every request about a \
         chat answered as its kind is.",
        0x01,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);
    let (a, b, c) = (chat_id(0x11), chat_id(0x12), chat_id(0x13));
    let [u1, a1, t1, p1, r1, e1, a2, u2, a3, u3, a4, s1, u4, u5, t2] =
        std::array::from_fn(|i| node_id(0x41 + i as u8));

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(machine_home(), HomeKind::Machine, "Laptop", mac, false);
    log.write(d1(), body, "And a machine home.");
    let body = settings(Some("glm-5.3"), Mode::Ask, false, Some(10_000));
    log.write(d1(), body, "The account's settings.");
    log.write(
        cloud_home(),
        prompt(),
        "What a new chat on the cloud home starts from.",
    );

    // A turn of a new chat, through an approval.
    let invoice = blob(0xb1, "invoice.pdf");
    let new_chat = Request::NewChat {
        chat: a,
        text: "Pay my invoice".to_owned(),
        attachments: vec![invoice.clone()],
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat),
        "A new chat on the cloud home, with a file: a turn.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Pay my invoice", Some("glm-5.3"), None),
        "The home creates the chat, on the account's model.",
    );
    let payload = user("Pay my invoice", vec![invoice], d1(), Some(asked));
    let body = log.node(u1, a, None, payload);
    log.write(cloud_home(), body, "The user's message, from the request.");
    let body = log.node(a1, a, Some(u1), assistant("I'll pay it."));
    log.write(cloud_home(), body, "The model's answer.");
    let call = tool_call("call_1", Some(Gate::Approval), None);
    let body = log.node(t1, a, Some(a1), call);
    log.write(
        cloud_home(),
        body,
        "A tool call that waits for an approval.",
    );
    let approve = Request::Approve {
        call: t1,
        allow: true,
        sig: None,
    };
    let approved = log.write(
        d1(),
        request(cloud_home(), Some(a), approve),
        "The user approves it.",
    );
    log.write(
        cloud_home(),
        log.approval(p1, a, t1, true, approved),
        "The approval node, under the call, answers the approval.",
    );
    let result = Payload::ToolResult {
        call: "call_1".to_owned(),
        output: vec![Part::Text {
            text: "Paid".to_owned(),
        }],
        is_error: false,
    };
    let body = log.node(r1, a, Some(p1), result);
    log.write(cloud_home(), body, "The call's result.");
    let effect = Payload::Effect {
        what: "payment".to_owned(),
        detail: json!({ "amount_sat": 1000 }),
    };
    let body = log.node(e1, a, Some(r1), effect);
    log.write(cloud_home(), body, "What can't be taken back.");
    let body = log.node(a2, a, Some(e1), assistant("Paid."));
    log.write(cloud_home(), body, "The model's last word.");
    let body = ack(asked, Outcome::Done);
    log.write(
        cloud_home(),
        body,
        "The turn ends, which answers the new chat.",
    );

    // A send, stopped; an edit, failed; a regeneration, out of credit.
    let sent = log.write(
        d2(),
        request(cloud_home(), Some(a), send("And the next one?")),
        "Another device sends a message: a turn.",
    );
    let body = log.node(
        u2,
        a,
        Some(a2),
        user("And the next one?", vec![], d2(), Some(sent)),
    );
    log.write(cloud_home(), body, "Its message, by that device.");
    let body = log.node(a3, a, Some(u2), assistant("Which one?"));
    log.write(cloud_home(), body, "The answer.");
    log.write(
        cloud_home(),
        ack(sent, Outcome::Stopped),
        "The user stopped it.",
    );
    let edit = Request::Edit {
        node: u2,
        text: "No more".to_owned(),
        attachments: vec![],
        tz: None,
    };
    let edited = log.write(
        d1(),
        request(cloud_home(), Some(a), edit),
        "The user edits that message: a turn.",
    );
    log.write(
        cloud_home(),
        head(a, Some(a2), None),
        "The home steps back to the message's parent.",
    );
    let body =
        log.node(u3, a, Some(a2), user("No more", vec![], d1(), Some(edited)));
    log.write(cloud_home(), body, "The edit, a sibling of the message.");
    let body = log.node(a4, a, Some(u3), assistant("Done, then."));
    log.write(cloud_home(), body, "Its answer.");
    let failed = failed("The model's provider failed");
    log.write(cloud_home(), ack(edited, failed), "The turn fails.");
    let regenerate = log.write(
        d1(),
        request(cloud_home(), Some(a), Request::Regenerate { node: u3 }),
        "The user asks again from the edit: a turn.",
    );
    log.write(
        cloud_home(),
        head(a, Some(u3), None),
        "The home steps back to the edit.",
    );
    log.write(
        cloud_home(),
        ack(regenerate, Outcome::NoCredit),
        "The turn ends for want of credit, with no answer.",
    );

    // A rewind, a rename and a model, each answered by its record.
    let rewind = log.write(
        d1(),
        request(cloud_home(), Some(a), Request::SetHead { head: Some(a2) }),
        "The user rewinds to the edit: its parent becomes the head.",
    );
    log.write(
        cloud_home(),
        head(a, Some(a2), Some(rewind)),
        "A head record answers it.",
    );
    let rename = Request::Rename {
        title: "Invoices".to_owned(),
    };
    let renamed = log.write(
        d1(),
        request(cloud_home(), Some(a), rename),
        "The user renames the chat.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Invoices", Some("glm-5.3"), Some(renamed)),
        "A chat record answers it.",
    );
    let set_model = Request::SetModel {
        model: ModelId::from("kimi-k3"),
    };
    let set = log.write(
        d1(),
        request(cloud_home(), Some(a), set_model),
        "The user moves the chat to another model.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Invoices", Some("kimi-k3"), Some(set)),
        "A chat record answers that too.",
    );

    // A fork onto the machine home, which shares the first chat's nodes.
    let fork = Request::Fork {
        chat: b,
        from_chat: a,
        head: Some(r1),
    };
    let forked = log.write(
        d1(),
        request(machine_home(), None, fork),
        "The user forks the chat at the call's result onto the machine home.",
    );
    log.write(
        machine_home(),
        chat(b, machine_home(), "Invoices (fork)", None, Some(forked)),
        "Its chat record creates the fork, and answers it.",
    );
    log.write(
        machine_home(),
        head(b, Some(r1), None),
        "The fork starts at the other chat's node.",
    );
    let summary = Payload::Summary {
        text: "The user paid an invoice.".to_owned(),
    };
    let body = log.node(s1, b, Some(r1), summary);
    log.write(
        machine_home(),
        body,
        "A summary stands for what precedes it.",
    );
    let body = log.node(
        u4,
        b,
        Some(s1),
        user("Remind me tomorrow", vec![], machine_home().into(), None),
    );
    log.write(
        machine_home(),
        body,
        "A message of no request's: the home is its author.",
    );

    // A turn still running, at a gate.
    let new_chat = Request::NewChat {
        chat: c,
        text: "Later".to_owned(),
        attachments: vec![],
        model: Some(ModelId::from("kimi-k3")),
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    let later = log.write(
        d2(),
        request(machine_home(), None, new_chat),
        "A new chat on the machine home, on a model of its own.",
    );
    log.write(
        machine_home(),
        chat(c, machine_home(), "Later", Some("kimi-k3"), None),
        "The home creates it.",
    );
    let body = log.node(u5, c, None, user("Later", vec![], d2(), Some(later)));
    log.write(machine_home(), body, "The message.");
    let call = tool_call(
        "call_2",
        Some(Gate::SignedApproval),
        Some(GateReason::Exposed),
    );
    let body = log.node(t2, c, Some(u5), call);
    log.write(
        machine_home(),
        body,
        "A payment that waits for a signed approval: the turn runs on.",
    );
    log
}

fn homes_and_routines() -> Log {
    let mut log = Log::new(
        "homes-and-routines",
        "Homes, routines and their runs, connections and deposits, of which \
         the latest record wins, but for what is final.",
        0x02,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);
    let old = log.machine(old_home(), 0x3c);
    let (x, y, z, w) =
        (chat_id(0x21), chat_id(0x22), chat_id(0x23), chat_id(0x24));
    let (r1, r2, unknown) =
        (routine_id(0x71), routine_id(0x72), routine_id(0x79));
    let (k1, k2) = (connection_id(0x81), connection_id(0x82));

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(machine_home(), HomeKind::Machine, "Laptop", mac, false);
    log.write(d1(), body, "And a machine home.");
    let body = settings(None, Mode::Auto, true, None);
    log.write(d1(), body, "Homes may work with nobody present.");

    // A routine's runs.
    let cron = Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "Europe/Berlin".to_owned(),
    };
    let daily =
        routine(r1, cloud_home(), cron, "Summarize my mail", None, true);
    let asked = log.write(
        d1(),
        request(cloud_home(), None, Request::Routine(daily.clone())),
        "A routine that runs without asking.",
    );
    let body = Body::Routine {
        routine: daily.clone(),
        re: Some(asked),
    };
    log.write(cloud_home(), body, "The home's routine record answers it.");
    let ran = log.write(
        cloud_home(),
        run(
            cloud_home(),
            None,
            new_chat(x, "Summarize my mail"),
            r1,
            OCCURRENCE,
        ),
        "An occurrence, in a new chat: auto, as its routine is.",
    );
    log.reject(
        cloud_home(),
        run(
            cloud_home(),
            None,
            new_chat(y, "Summarize my mail"),
            r1,
            OCCURRENCE,
        ),
        Rejection::RanAlready,
        "The same occurrence again.",
    );
    log.write(
        cloud_home(),
        chat(x, cloud_home(), "Mail", None, None),
        "The home creates the chat.",
    );
    let body = log.node(
        node_id(0x51),
        x,
        None,
        user("Summarize my mail", vec![], cloud_home().into(), Some(ran)),
    );
    log.write(
        cloud_home(),
        body,
        "The message: the home wrote its request, so it is its author.",
    );
    log.write(cloud_home(), ack(ran, Outcome::Done), "The run ends.");
    let paused = Routine {
        enabled: false,
        auto: false,
        ..daily
    };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, Request::Routine(paused.clone())),
        "The user pauses the routine.",
    );
    let body = Body::Routine {
        routine: paused,
        re: Some(asked),
    };
    log.write(cloud_home(), body, "The home pauses it.");
    let tomorrow = OCCURRENCE + DAY;
    log.reject(
        cloud_home(),
        run(
            cloud_home(),
            None,
            new_chat(y, "Summarize my mail"),
            r1,
            tomorrow,
        ),
        Rejection::RoutineDisabled,
        "A run of a paused routine.",
    );
    log.reject(
        cloud_home(),
        run(cloud_home(), None, new_chat(y, "Hello"), unknown, tomorrow),
        Rejection::UnknownRoutine,
        "A run of no routine.",
    );
    log.reject(
        d1(),
        run(cloud_home(), None, new_chat(y, "Hello"), r1, tomorrow),
        Rejection::NotHome,
        "A device's request runs no routine.",
    );
    log.reject(
        machine_home(),
        run(machine_home(), None, new_chat(y, "Hello"), r1, tomorrow),
        Rejection::NotItsHome,
        "A home runs only its own routines.",
    );
    let at = Schedule::At { at: tomorrow };
    let once = Routine {
        auto: false,
        ..routine(r2, cloud_home(), at, "Call mom", Some(x), true)
    };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, Request::Routine(once.clone())),
        "A routine that runs once, in the first chat, and asks.",
    );
    let body = Body::Routine {
        routine: once.clone(),
        re: Some(asked),
    };
    log.write(cloud_home(), body, "The home's record answers it.");
    log.write(
        cloud_home(),
        run(cloud_home(), Some(x), send("Call mom"), r2, tomorrow),
        "Its run, not auto: it stays pending.",
    );
    let deleted = Routine {
        enabled: false,
        deleted: true,
        ..once
    };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, Request::Routine(deleted.clone())),
        "The user deletes it.",
    );
    let body = Body::Routine {
        routine: deleted,
        re: Some(asked),
    };
    log.write(
        cloud_home(),
        body,
        "The home deletes it; its run stays pending.",
    );

    // Connections.
    let mail = Connection {
        id: k1,
        home: cloud_home(),
        provider: ConnectionProvider::Google,
        address: "max@example.com".to_owned(),
        grants: vec![Grant::Mail, Grant::Calendar],
        state: ConnectionState::Connected,
    };
    let body = connection(mail.clone(), None);
    log.write(
        cloud_home(),
        body,
        "The cloud home connects mail and calendar.",
    );
    let broken = ConnectionState::Broken {
        why: "The provider refused the token".to_owned(),
    };
    let body = connection(
        Connection {
            state: broken,
            ..mail.clone()
        },
        None,
    );
    log.write(cloud_home(), body, "Its token stops working.");
    let disconnect = Request::Disconnect { connection: k1 };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, disconnect),
        "The user disconnects it.",
    );
    let gone = ConnectionState::Disconnected { revoked: true };
    let body = connection(
        Connection {
            state: gone,
            ..mail.clone()
        },
        Some(asked),
    );
    log.write(cloud_home(), body, "Disconnected answers it, and is final.");
    let again = ConnectionState::Connected;
    let body = connection(
        Connection {
            state: again,
            ..mail
        },
        None,
    );
    log.reject(
        cloud_home(),
        body,
        Rejection::Disconnected,
        "So a later record for it is rejected.",
    );
    let calendar = Connection {
        id: k2,
        home: machine_home(),
        provider: ConnectionProvider::Microsoft,
        address: "max@example.org".to_owned(),
        grants: vec![Grant::Calendar],
        state: ConnectionState::Connected,
    };
    log.write(
        machine_home(),
        connection(calendar, None),
        "The machine home connects a calendar.",
    );

    // Deposits.
    let (first, second) = (key_host(0x01, true), key_host(0x02, false));
    let body = deposit(first.clone(), true);
    log.write(d1(), body, "A key host holds the cloud home's host secret.");
    let body = deposit(second, false);
    log.write(d1(), body, "Another holds none.");
    let body = deposit(first, false);
    log.write(
        d1(),
        body,
        "The first withdraws it: the latest of each key host wins, last.",
    );

    // A home retired, and a home's key.
    let body = home(old_home(), HomeKind::Machine, "Old laptop", old, false);
    log.write(d1(), body, "Another machine home.");
    let asked = log.write(
        d1(),
        request(old_home(), None, new_chat(z, "Hello")),
        "A request to it, pending.",
    );
    let body = home(old_home(), HomeKind::Machine, "Old laptop", old, true);
    log.write(d1(), body, "Retiring the home cancels it.");
    log.reject(
        old_home(),
        ack(asked, Outcome::Done),
        Rejection::HomeRetired,
        "What the retired home writes is rejected,",
    );
    log.reject(
        d1(),
        request(old_home(), None, new_chat(w, "Hello again")),
        Rejection::HomeRetired,
        "and a request to it,",
    );
    let body = home(old_home(), HomeKind::Machine, "Old laptop", old, false);
    log.reject(
        d1(),
        body,
        Rejection::HomeRetired,
        "and a home record that would bring it back,",
    );
    let body = home(old_home(), HomeKind::Machine, "Older laptop", old, true);
    log.reject(
        d1(),
        body,
        Rejection::HomeRetired,
        "and any later home record for it.",
    );
    let other = *HomeKey::new(Secret::new([0x4c; 32])).public_key();
    let body = home(machine_home(), HomeKind::Machine, "Laptop", other, false);
    log.reject(
        d1(),
        body,
        Rejection::KeyChanged,
        "A home's key never changes.",
    );
    let body = home(machine_home(), HomeKind::Machine, "MacBook", mac, false);
    log.write(d1(), body, "Its name may: the latest wins.");
    log
}

fn rejections() -> Log {
    let mut log = Log::new(
        "rejections",
        "Records that break a rule, one rule at a time, each of which \
         changes nothing but its writer's count.",
        0x03,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);
    let (a, b) = (chat_id(0x31), chat_id(0x32));
    let (unknown, requested) = (chat_id(0x35), chat_id(0x36));
    let [u1, t1, n3, n4, n5] = std::array::from_fn(|i| node_id(0x61 + i as u8));
    let (r1, r2, r3) = (routine_id(0x71), routine_id(0x72), routine_id(0x73));
    let (k1, k2) = (connection_id(0x81), connection_id(0x82));
    let cron = || Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "UTC".to_owned(),
    };

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(machine_home(), HomeKind::Machine, "Laptop", mac, false);
    log.write(d1(), body, "And a machine home.");
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(a, "Hi")),
        "A new chat on the cloud home.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Hi", None, None),
        "Created.",
    );
    let body = log.node(u1, a, None, user("Hi", vec![], d1(), Some(asked)));
    log.write(cloud_home(), body, "The message.");
    let body = log.node(t1, a, Some(u1), tool_call("call_1", None, None));
    log.write(cloud_home(), body, "A tool call that waits for nothing.");
    log.write(cloud_home(), ack(asked, Outcome::Done), "The turn ends.");
    log.write(
        machine_home(),
        chat(b, machine_home(), "Notes", None, None),
        "The machine home makes a chat of its own.",
    );

    // Each kind's writer.
    let body = settings(None, Mode::Auto, false, None);
    log.reject(
        cloud_home(),
        body,
        Rejection::NotDevice,
        "Only devices write settings,",
    );
    let body = Body::Delete { chat: a };
    log.reject(cloud_home(), body, Rejection::NotDevice, "a delete,");
    let body = deposit(key_host(0x01, true), true);
    log.reject(cloud_home(), body, Rejection::NotDevice, "a deposit,");
    let body = home(cloud_home(), HomeKind::Cloud, "Mine", cloud, false);
    log.reject(
        cloud_home(),
        body,
        Rejection::NotDevice,
        "or a home record.",
    );
    let body = ack(asked, Outcome::Done);
    log.reject(d1(), body, Rejection::NotHome, "Only homes write an ack,");
    log.reject(d1(), prompt(), Rejection::NotHome, "a prompt,");
    let body = Body::Routine {
        routine: routine(r1, cloud_home(), cron(), "Hi", None, true),
        re: None,
    };
    log.reject(d1(), body, Rejection::NotHome, "a routine,");
    let body = connection(google(k1, cloud_home()), None);
    log.reject(d1(), body, Rejection::NotHome, "or a connection.");

    // Another home's.
    let body = chat(a, cloud_home(), "Taken", None, None);
    log.reject(
        machine_home(),
        body,
        Rejection::NotItsHome,
        "A home writes only its own chats' records,",
    );
    let body = log.node(n3, a, Some(t1), assistant("Mine"));
    log.reject(machine_home(), body, Rejection::NotItsHome, "nodes,");
    let body = head(a, None, None);
    log.reject(machine_home(), body, Rejection::NotItsHome, "and heads;");
    let body = request(cloud_home(), Some(a), send("Hi"));
    log.reject(
        machine_home(),
        body,
        Rejection::NotItsHome,
        "requests only of itself;",
    );
    let body = Body::Routine {
        routine: routine(r1, cloud_home(), cron(), "Hi", None, true),
        re: None,
    };
    log.reject(
        machine_home(),
        body,
        Rejection::NotItsHome,
        "its own routines,",
    );
    let body = connection(google(k1, cloud_home()), None);
    log.reject(
        machine_home(),
        body,
        Rejection::NotItsHome,
        "and connections.",
    );

    // What a record names must exist.
    let body = request(nobodys_home(), None, new_chat(chat_id(0x33), "Hi"));
    log.reject(d1(), body, Rejection::UnknownHome, "A request to no home.");
    let body = chat(chat_id(0x34), nobodys_home(), "Hi", None, None);
    log.reject(
        nobodys_home(),
        body,
        Rejection::UnknownHome,
        "A chat record of a home no home record names, signed by the account \
         key as a device's.",
    );
    let body = request(cloud_home(), Some(unknown), send("Hi"));
    log.reject(
        d1(),
        body,
        Rejection::UnknownChat,
        "A request about no chat.",
    );
    let body = log.node(n3, unknown, None, assistant("Hi"));
    log.reject(
        cloud_home(),
        body,
        Rejection::UnknownChat,
        "A node of no chat.",
    );
    let body = head(unknown, None, None);
    log.reject(
        cloud_home(),
        body,
        Rejection::UnknownChat,
        "A head of no chat.",
    );
    let body = head(a, Some(node_id(0x6f)), None);
    log.reject(
        cloud_home(),
        body,
        Rejection::UnknownNode,
        "A head at no node.",
    );

    // What a record creates must be new.
    let body = request(cloud_home(), None, new_chat(a, "Hi"));
    log.reject(d1(), body, Rejection::ChatExists, "A new chat that exists.");
    let fork = Request::Fork {
        chat: a,
        from_chat: a,
        head: None,
    };
    let body = request(cloud_home(), None, fork);
    log.reject(
        d1(),
        body,
        Rejection::ChatExists,
        "A fork into a chat that exists.",
    );
    let wanted = log.write(
        d1(),
        request(cloud_home(), None, new_chat(requested, "Hi")),
        "A new chat, pending: the chat is requested.",
    );
    let body = request(machine_home(), None, new_chat(requested, "Hi"));
    log.reject(
        d1(),
        body,
        Rejection::ChatExists,
        "So it can't be asked for again.",
    );
    let body = log.node(u1, a, Some(t1), assistant("Again"));
    log.reject(
        cloud_home(),
        body,
        Rejection::NodeExists,
        "A node whose id is taken.",
    );

    // A chat, a routine or a connection stays on its home.
    let body = chat(a, machine_home(), "Moved", None, None);
    log.reject(
        machine_home(),
        body,
        Rejection::HomeChanged,
        "A chat record that would move a chat to its writer.",
    );
    let body = Body::Routine {
        routine: routine(r2, machine_home(), cron(), "Hi", None, true),
        re: None,
    };
    log.write(machine_home(), body, "The machine home's routine.");
    let body = Body::Routine {
        routine: routine(r2, cloud_home(), cron(), "Hi", None, true),
        re: None,
    };
    log.reject(
        cloud_home(),
        body,
        Rejection::HomeChanged,
        "Another home can't take it.",
    );
    let body = connection(google(k2, machine_home()), None);
    log.write(machine_home(), body, "The machine home's connection.");
    let body = connection(google(k2, cloud_home()), None);
    log.reject(cloud_home(), body, Rejection::HomeChanged, "Nor that.");

    // A chat grows only at its head.
    let body = log.node(n3, a, Some(u1), assistant("Behind"));
    log.reject(
        cloud_home(),
        body,
        Rejection::NotAtHead,
        "A node not at the head.",
    );
    let approval = Payload::Approval {
        call: t1,
        allow: true,
        sig: None,
    };
    let body = log.node(n4, a, Some(t1), approval);
    log.reject(
        cloud_home(),
        body,
        Rejection::BadApproval,
        "An approval of a call that waits for none.",
    );
    let body =
        log.node(n5, a, Some(t1), user("Hi", vec![], d2(), Some(wanted)));
    log.reject(
        cloud_home(),
        body,
        Rejection::WrongAuthor,
        "A message by another than its request's writer.",
    );

    // A request's home and chat.
    let body = request(machine_home(), Some(a), send("Hi"));
    log.reject(
        d1(),
        body,
        Rejection::OtherHome,
        "A request about another home's chat.",
    );
    let routine = routine(r3, machine_home(), cron(), "Hi", None, true);
    let body = request(cloud_home(), None, Request::Routine(routine));
    log.reject(
        d1(),
        body,
        Rejection::OtherHome,
        "A routine for another home.",
    );
    let body = request(cloud_home(), None, send("Hi"));
    log.reject(
        d1(),
        body,
        Rejection::WrongChat,
        "A send that names no chat.",
    );
    let body = request(cloud_home(), Some(a), new_chat(chat_id(0x37), "Hi"));
    log.reject(
        d1(),
        body,
        Rejection::WrongChat,
        "A new chat that names one.",
    );
    let body = request(
        cloud_home(),
        Some(a),
        Request::Disconnect { connection: k1 },
    );
    log.reject(
        d1(),
        body,
        Rejection::WrongChat,
        "A disconnect that names one.",
    );

    // A deleted chat.
    let pending = log.write(
        d2(),
        request(cloud_home(), Some(a), send("Still there?")),
        "A send, pending.",
    );
    log.write(
        d1(),
        Body::Delete { chat: a },
        "The user deletes the chat, which cancels it.",
    );
    log.write(
        cloud_home(),
        ack(pending, Outcome::Done),
        "An answer to the cancelled send answers nothing, and is no stray.",
    );
    let body = log.node(n3, a, Some(t1), assistant("Hi"));
    log.reject(
        cloud_home(),
        body,
        Rejection::ChatDeleted,
        "A node of the deleted chat,",
    );
    let rename = Request::Rename {
        title: "Back".to_owned(),
    };
    let body = request(cloud_home(), Some(a), rename);
    log.reject(d1(), body, Rejection::ChatDeleted, "a request about it,");
    let body = request(cloud_home(), None, new_chat(a, "Hi"));
    log.reject(
        d1(),
        body,
        Rejection::ChatDeleted,
        "a new chat with its id,",
    );
    let body = chat(a, cloud_home(), "Back", None, None);
    log.reject(
        cloud_home(),
        body,
        Rejection::ChatDeleted,
        "and its chat record.",
    );
    log.write(
        d1(),
        Body::Delete { chat: requested },
        "Deleting a chat that is only requested cancels its request,",
    );
    let body = chat(requested, cloud_home(), "Hi", None, None);
    log.reject(
        cloud_home(),
        body,
        Rejection::ChatDeleted,
        "so it is never made.",
    );
    log
}

fn answers() -> Log {
    let mut log = Log::new(
        "answers",
        "Which record answers which request, with stray answers of every \
         kind, answers before their requests, cancelled requests, and a \
         request of a kind no release knows.",
        0x04,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);
    let (a, b, c, d) =
        (chat_id(0x51), chat_id(0x52), chat_id(0x53), chat_id(0x54));
    let [u1, t1, p1] = std::array::from_fn(|i| node_id(0x71 + i as u8));
    let k1 = connection_id(0x81);

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(machine_home(), HomeKind::Machine, "Laptop", mac, false);
    log.write(d1(), body, "And a machine home.");
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(a, "Hi")),
        "A new chat.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Hi", None, None),
        "Created.",
    );
    let body = log.node(u1, a, None, user("Hi", vec![], d1(), Some(asked)));
    log.write(cloud_home(), body, "The message.");
    log.write(
        cloud_home(),
        ack(asked, Outcome::Done),
        "The ack answers it.",
    );
    log.write(
        cloud_home(),
        ack(asked, Outcome::Done),
        "A second answer is a stray.",
    );

    // Strays.
    let rename = Request::Rename {
        title: "Renamed".to_owned(),
    };
    let renamed = log.write(
        d1(),
        request(cloud_home(), Some(a), rename),
        "A rename, pending.",
    );
    log.write(
        machine_home(),
        ack(renamed, Outcome::Done),
        "Another home's answer is a stray.",
    );
    log.write(
        cloud_home(),
        head(a, Some(u1), Some(renamed)),
        "A head record doesn't answer a rename: a stray, but it applies.",
    );
    log.write(
        cloud_home(),
        chat(b, cloud_home(), "Other", None, None),
        "The home makes another chat.",
    );
    log.write(
        cloud_home(),
        chat(b, cloud_home(), "Other, renamed", None, Some(renamed)),
        "Its chat record names the rename of the first: a stray.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Renamed", None, Some(renamed)),
        "The first's answers it.",
    );
    let body = log.node(
        t1,
        a,
        Some(u1),
        tool_call("call_1", Some(Gate::Approval), None),
    );
    log.write(cloud_home(), body, "A call that waits for an approval.");
    let deny = Request::Approve {
        call: t1,
        allow: false,
        sig: None,
    };
    let denied = log.write(
        d1(),
        request(cloud_home(), Some(a), deny),
        "The user denies it.",
    );
    log.write(
        cloud_home(),
        log.approval(p1, a, t1, true, denied),
        "An approval that allows it doesn't answer a denial: a stray.",
    );
    let refused = failed("Not what the user said");
    log.write(cloud_home(), ack(denied, refused), "An ack answers it.");
    let disconnect = Request::Disconnect { connection: k1 };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, disconnect),
        "A disconnect, pending.",
    );
    let broken = ConnectionState::Broken {
        why: "Revoked".to_owned(),
    };
    let body = connection(
        Connection {
            state: broken,
            ..google(k1, cloud_home())
        },
        Some(asked),
    );
    log.write(
        cloud_home(),
        body,
        "A connection record that isn't disconnected doesn't answer it.",
    );
    let gone = ConnectionState::Disconnected { revoked: false };
    let body = connection(
        Connection {
            state: gone,
            ..google(k1, cloud_home())
        },
        Some(asked),
    );
    log.write(cloud_home(), body, "One that is does.");

    // Answers before their requests.
    let first = RecordRef { writer: d2(), n: 0 };
    log.write(
        cloud_home(),
        ack(first, Outcome::Done),
        "An ack of a request the log doesn't have yet.",
    );
    log.write(
        d2(),
        request(cloud_home(), Some(a), send("Early")),
        "The request, which it answered.",
    );
    let second = RecordRef { writer: d2(), n: 1 };
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Renamed", None, Some(second)),
        "A chat record naming the next request, not there yet,",
    );
    log.write(
        d2(),
        request(cloud_home(), Some(a), send("Late")),
        "which, once there, it doesn't answer: a stray.",
    );
    log.write(cloud_home(), ack(second, Outcome::Done), "An ack does.");

    // Cancelled requests, and a chat refused.
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(c, "Hi")),
        "A new chat, pending.",
    );
    log.write(
        d1(),
        request(cloud_home(), Some(c), send("More")),
        "A send to the requested chat, pending.",
    );
    log.write(
        d1(),
        Body::Delete { chat: c },
        "Deleting the chat cancels both.",
    );
    log.write(
        cloud_home(),
        ack(asked, Outcome::Done),
        "A late answer answers nothing, and is no stray.",
    );
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(d, "Hi")),
        "Another new chat.",
    );
    let refused = failed("No room");
    log.write(cloud_home(), ack(asked, refused), "The home refuses it.");
    log.reject(
        d1(),
        request(cloud_home(), Some(d), send("Hi")),
        Rejection::UnknownChat,
        "The chat was never made, so a request about it is about no chat.",
    );
    let nowhere = log.reject(
        d1(),
        request(nobodys_home(), None, new_chat(chat_id(0x55), "Hi")),
        Rejection::UnknownHome,
        "A request to no home.",
    );
    log.write(
        cloud_home(),
        ack(nowhere, Outcome::Done),
        "An answer to the rejected request is kept for a request that never \
         comes: nothing notes it.",
    );
    let never = RecordRef {
        writer: device(0xd9),
        n: 0,
    };
    log.write(
        cloud_home(),
        ack(never, Outcome::Done),
        "Nor an answer to no record.",
    );

    // A request of a kind no release knows: routed by its home and chat.
    let unknown = |json: &mut Value| {
        json["body"]["request"] =
            json!({ "kind": "unknown_kind", "text": "Pin it" });
    };
    let later = log.edited(
        d1(),
        request(cloud_home(), Some(a), send("Pin it")),
        unknown,
        Expect::Applied,
        "A request of a kind no release knows, pending.",
    );
    log.write(
        cloud_home(),
        head(a, Some(p1), Some(later)),
        "Only an ack answers it: a head record is a stray.",
    );
    let too_old = failed(
        "Your cloud computer's lexebot is too old for that. It updates by \
         itself: try again later",
    );
    log.write(
        cloud_home(),
        ack(later, too_old),
        "The home, which doesn't know the kind either, refuses it.",
    );
    log.edited(
        d1(),
        request(machine_home(), None, send("Pin it")),
        unknown,
        Expect::Applied,
        "One to the machine home, about no chat: pending.",
    );
    log.edited(
        d1(),
        request(machine_home(), Some(a), send("Pin it")),
        unknown,
        Expect::Rejected(Rejection::OtherHome),
        "One to the machine home about the cloud home's chat.",
    );
    log
}

fn counts_and_unknowns() -> Log {
    let mut log = Log::new(
        "counts-and-unknowns",
        "Writers' counts, records that don't open, a `v` that isn't 1, and \
         kinds, values and fields no release knows, which readers keep.",
        0x05,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);
    let a = chat_id(0x61);
    let [n1, n2] = std::array::from_fn(|i| node_id(0x81 + i as u8));
    let tombstone = || Body::Delete {
        chat: chat_id(0x6f),
    };

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");

    // What a copy keeps as it came.
    let body = settings(None, Mode::Auto, false, Some(500));
    log.edited(
        d1(),
        body,
        |json| {
            let body = &mut json["body"];
            body["mode"] = json!("unknown_mode");
            body["wallet_budget"]["unknown_field"] = json!(1);
            body["unknown_field"] = json!("kept");
        },
        Expect::Applied,
        "Settings with a mode, and fields, that no release knows.",
    );
    let body = home(machine_home(), HomeKind::Machine, "Phone", mac, false);
    log.edited(
        d1(),
        body,
        |json| {
            json["body"]["home_kind"] = json!("unknown_home_kind");
            json["body"]["unknown_field"] = json!([1, 2]);
        },
        Expect::Applied,
        "A home of a kind, with a field, that no release knows.",
    );
    let schedule = Schedule::At { at: OCCURRENCE };
    let body = Body::Routine {
        routine: routine(
            routine_id(0x71),
            cloud_home(),
            schedule,
            "Hi",
            None,
            true,
        ),
        re: None,
    };
    log.edited(
        cloud_home(),
        body,
        |json| {
            let routine = &mut json["body"]["routine"];
            routine["schedule"] =
                json!({ "kind": "unknown_schedule", "every": "day" });
            routine["unknown_field"] = json!(true);
        },
        Expect::Applied,
        "A routine on a schedule, with a field, that no release knows.",
    );

    // Kinds no release knows, inside known records.
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Hi", None, None),
        "A chat.",
    );
    let summary = Payload::Summary {
        text: "Hi".to_owned(),
    };
    let body = log.node(n1, a, None, summary);
    log.edited(
        cloud_home(),
        body,
        |json| {
            json["body"]["payload"] =
                json!({ "kind": "unknown_payload", "data": 1 });
            json["body"]["harness"] = json!("{\"role\":\"later\"}");
        },
        Expect::Applied,
        "A node of a kind no release knows.",
    );
    let output = vec![Part::Blob {
        blob: blob(0xb2, "screenshot.png"),
    }];
    let result = Payload::ToolResult {
        call: "call_1".to_owned(),
        output,
        is_error: false,
    };
    let body = log.node(n2, a, Some(n1), result);
    log.edited(
        cloud_home(),
        body,
        |json| {
            let output = &mut json["body"]["payload"]["output"];
            output[0]["blob"]["unknown_field"] = json!("kept");
            let unknown = json!({ "kind": "unknown_part", "data": 1 });
            output.as_array_mut().unwrap().push(unknown);
        },
        Expect::Applied,
        "A result with a part of a kind, and a file with a field, that no \
         release knows.",
    );
    let sent = log.write(
        d1(),
        request(cloud_home(), Some(a), send("Next")),
        "A send, pending.",
    );
    log.edited(
        cloud_home(),
        ack(sent, Outcome::Done),
        |json| json["body"]["outcome"] = json!({ "kind": "unknown_outcome" }),
        Expect::Applied,
        "An ack of an outcome no release knows answers it.",
    );
    log.edited(
        cloud_home(),
        prompt(),
        |json| {
            json["body"] = json!({ "kind": "unknown_kind", "data": "later" })
        },
        Expect::Applied,
        "A record of a kind no release knows: counted, kept and unread.",
    );
    let body = settings(Some("kimi-k3"), Mode::Ask, true, None);
    log.edited(
        d1(),
        body,
        |json| json["v"] = json!(2),
        Expect::Rejected(Rejection::Version),
        "A record of a `v` that isn't 1: counted, kept and unread.",
    );

    // Counts.
    log.edited(
        d1(),
        tombstone(),
        |json| json["n"] = json!(4),
        Expect::Rejected(Rejection::Replayed),
        "A writer's count again,",
    );
    let first = log.entries[0].1.clone();
    log.append_sealed(
        first,
        Expect::Rejected(Rejection::Replayed),
        "and the first record again, as the server replays it.",
    );
    log.edited(
        d1(),
        tombstone(),
        |json| json["n"] = json!(7),
        Expect::Applied,
        "A count that skips two: the server withheld records.",
    );
    log.edited(
        d2(),
        tombstone(),
        |json| json["n"] = json!(u64::MAX - 1),
        Expect::Applied,
        "Another writer's first record skips to the largest count but one.",
    );
    log.edited(
        d2(),
        tombstone(),
        |json| json["n"] = json!(u64::MAX),
        Expect::Rejected(Rejection::Overflow),
        "The largest count has no successor.",
    );

    // What doesn't open, or isn't a record.
    let stranger = AgentSecret::new(Secret::new([0xee; 32])).derive_log_key();
    let json = serde_json::to_vec(&log_record(d1(), 8, tombstone())).unwrap();
    let sealed = stranger
        .seal_record_json(&mut log.rng, &log.account, &json)
        .unwrap();
    log.append_sealed(
        sealed,
        Expect::Rejected(Rejection::Unreadable),
        "A record sealed under another log key doesn't open.",
    );
    let sealed = log
        .log_key
        .seal_record_json(&mut log.rng, &log.account, br#"{"v":1}"#)
        .unwrap();
    log.append_sealed(
        sealed,
        Expect::Rejected(Rejection::Unreadable),
        "Signed and sealed, but not a record.",
    );
    log.append(
        d1(),
        cloud_home().into(),
        tombstone(),
        |json| json["epoch"] = json!(1),
        Expect::Dropped(DropCause::Signature),
        "Forged, and of another epoch, which is checked after the signature.",
    );
    log.write(
        d1(),
        tombstone(),
        "The device's next count, which that didn't take.",
    );
    log
}

fn signatures_and_epochs() -> Log {
    let mut log = Log::new(
        "signatures-and-epochs",
        "Records dropped as not of this log, which don't count for their \
         writer, such as a home's before its home record, a host's as \
         another home, and one of another epoch.",
        0x06,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    log.append(
        machine_home().into(),
        machine_home().into(),
        prompt(),
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "A home's record before a home record names it is checked against \
         the account key.",
    );
    let body = home(machine_home(), HomeKind::Machine, "Laptop", mac, false);
    log.write(d1(), body, "The home record.");
    log.append(
        machine_home().into(),
        cloud_home().into(),
        prompt(),
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "The cloud home's key, which a host holds, signs as the machine home.",
    );
    log.write(
        machine_home(),
        prompt(),
        "The machine home's, whose count that didn't take.",
    );
    let body = settings(None, Mode::Ask, false, None);
    log.edited(
        d1(),
        body.clone(),
        |json| json["epoch"] = json!(1),
        Expect::Dropped(DropCause::Epoch),
        "A record of another epoch.",
    );
    log.write(d1(), body, "The device's, whose count that didn't take.");
    log
}

fn memory() -> Log {
    let mut log = Log::new(
        "memory",
        "Each home's memory, a device's or the home's own, the latest \
         winning, cut to its cap; and the settings' switch for it.",
        0x07,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);
    let old = log.machine(old_home(), 0x3c);

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(machine_home(), HomeKind::Machine, "Laptop", mac, false);
    log.write(d1(), body, "And a machine home.");
    let body = home(old_home(), HomeKind::Machine, "Old laptop", old, true);
    log.write(d1(), body, "And a retired one.");
    log.write(
        d1(),
        memory_body(cloud_home(), "Likes tea"),
        "A device writes the cloud home's memory.",
    );
    log.write(
        cloud_home(),
        memory_body(cloud_home(), "Likes tea\nWorks on a novel"),
        "The home writes its own, which wins.",
    );
    log.reject(
        machine_home(),
        memory_body(cloud_home(), "Likes coffee"),
        Rejection::NotItsHome,
        "Another home's is rejected.",
    );
    log.reject(
        d1(),
        memory_body(nobodys_home(), "Likes coffee"),
        Rejection::UnknownHome,
        "As is one for a home no home record names,",
    );
    log.reject(
        d1(),
        memory_body(old_home(), "Likes coffee"),
        Rejection::HomeRetired,
        "or for a retired home.",
    );
    let long = "a".repeat(MAX_MEMORY_LEN - 1) + "é, and more";
    log.write(
        d2(),
        memory_body(machine_home(), &long),
        "One over the cap, which readers cut at the last character that \
         fits whole.",
    );
    log.edited(
        machine_home(),
        memory_body(machine_home(), "Likes tea"),
        |json| json["body"]["unknown_field"] = json!("kept"),
        Expect::Applied,
        "The machine home's own, with a field no release knows.",
    );
    let Body::Settings(on) = settings(None, Mode::Auto, true, None) else {
        unreachable!("Settings");
    };
    let off = Settings {
        memory: false,
        ..on
    };
    log.write(
        d1(),
        Body::Settings(off),
        "Memory is turned off, which leaves the memories as they are.",
    );
    log
}

fn titles() -> Log {
    let mut log = Log::new(
        "titles",
        "A chat the home titles after its first turn, with a chat record \
         that answers nothing, while a message waits.",
        0x08,
    );
    let cloud = log.cloud(cloud_home());
    let a = chat_id(0x11);
    let [u1, a1, u2, a2] = std::array::from_fn(|i| node_id(0x41 + i as u8));
    let text = "When do I plant tomatoes?\nI live in Ohio.";

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(a, text)),
        "A new chat on the cloud home: a turn.",
    );
    let first = "When do I plant tomatoes?";
    log.write(
        cloud_home(),
        chat(a, cloud_home(), first, Some("glm-5.3"), None),
        "The home creates the chat, titled by its message's first line.",
    );
    let body = log.node(u1, a, None, user(text, vec![], d1(), Some(asked)));
    log.write(cloud_home(), body, "The user's message, from the request.");
    let body = log.node(a1, a, Some(u1), assistant("In May."));
    log.write(cloud_home(), body, "The model's answer.");
    log.write(cloud_home(), ack(asked, Outcome::Done), "The turn ends.");
    let set_model = Request::SetModel {
        model: ModelId::from("kimi-k3"),
    };
    let set = log.write(
        d1(),
        request(cloud_home(), Some(a), set_model),
        "The user moves the chat to another model.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), first, Some("kimi-k3"), Some(set)),
        "Done.",
    );
    let sent = log.write(
        d1(),
        request(cloud_home(), Some(a), send("And peppers?")),
        "A second message: a turn.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Planting tomatoes", Some("kimi-k3"), None),
        "The title the model wrote, with the chat's model: a chat record \
         that answers nothing, so the message still waits.",
    );
    let body = log.node(
        u2,
        a,
        Some(a1),
        user("And peppers?", vec![], d1(), Some(sent)),
    );
    log.write(cloud_home(), body, "The second message, from the request.");
    let body = log.node(a2, a, Some(u2), assistant("In June."));
    log.write(cloud_home(), body, "The model's answer.");
    log.write(cloud_home(), ack(sent, Outcome::Done), "The turn ends.");
    log
}

/// Routines that post in a chat of their own.
fn own_chats() -> Log {
    let mut log = Log::new(
        "own-chats",
        "Routines that post in one chat of their own, which a run makes and \
         the home then writes in the routine.",
        0x1b,
    );
    let cloud = log.cloud(cloud_home());
    let (a, b) = (chat_id(0xb1), chat_id(0xb2));
    let (r, other) = (routine_id(0xb1), routine_id(0xb2));
    let cron = || Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "Europe/Berlin".to_owned(),
    };

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let asks = Routine {
        own_chat: Some(Box::new(OwnChat {
            name: Some("Plants".to_owned()),
            rest: Map::new(),
        })),
        ..routine(r, cloud_home(), cron(), "Water the plants", None, true)
    };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, Request::Routine(asks.clone())),
        "A routine with no chat, which is to have its own, by name.",
    );
    let body = Body::Routine {
        routine: asks.clone(),
        re: Some(asked),
    };
    log.write(cloud_home(), body, "The home's record answers it.");
    let new = new_chat(a, "Water the plants");
    let ran = log.write(
        cloud_home(),
        run(cloud_home(), None, new, r, OCCURRENCE),
        "Its first run makes the chat.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Plants", None, None),
        "The home creates it, called as the routine says.",
    );
    let kept = Routine {
        chat: Some(a),
        own_chat: None,
        ..asks
    };
    let body = Body::Routine {
        routine: kept,
        re: None,
    };
    log.write(
        cloud_home(),
        body,
        "The home writes the chat in the routine, which answers nothing.",
    );
    log.write(cloud_home(), ack(ran, Outcome::Done), "The run ends.");
    log.write(
        cloud_home(),
        run(
            cloud_home(),
            Some(a),
            send("Water the plants"),
            r,
            OCCURRENCE + DAY,
        ),
        "The next run posts there.",
    );
    log.write(
        d1(),
        Body::Delete { chat: a },
        "The chat is deleted: the routine goes on naming it.",
    );

    let later = json!({ "name": "News", "unknown_field": 1 });
    let asks = Routine {
        chat: Some(b),
        own_chat: Some(serde_json::from_value(later).unwrap()),
        ..routine(other, cloud_home(), cron(), "Read the news", None, true)
    };
    let body = Body::Routine {
        routine: asks,
        re: None,
    };
    log.write(
        cloud_home(),
        body,
        "A routine that names a chat and asks for its own too, with a field \
         no release knows.",
    );
    log
}

fn runs_by_hand() -> Log {
    let mut log = Log::new(
        "runs-by-hand",
        "A routine run by hand: a request naming the routine, which its home \
         answers with a run of its own, as the routine's schedule would.",
        0x09,
    );
    let cloud = log.cloud(cloud_home());
    let a = chat_id(0x91);
    let (r, unknown) = (routine_id(0x91), routine_id(0x99));
    let cron = Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "Europe/Berlin".to_owned(),
    };
    let daily = routine(r, cloud_home(), cron, "Summarize my mail", None, true);

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let asked = log.write(
        d1(),
        request(cloud_home(), None, Request::Routine(daily.clone())),
        "A routine.",
    );
    let body = Body::Routine {
        routine: daily,
        re: Some(asked),
    };
    log.write(cloud_home(), body, "The home's routine record answers it.");

    let run_now = Request::RunRoutine { routine: r };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, run_now.clone()),
        "The user runs the routine now.",
    );
    let at = log.now();
    log.write(
        cloud_home(),
        run(cloud_home(), None, new_chat(a, "Summarize my mail"), r, at),
        "The home runs it at once, as an occurrence now: the routine's last \
         run.",
    );
    log.write(
        cloud_home(),
        ack(asked, Outcome::Done),
        "With it, the request's ack; the routine's record stays as it was.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Mail", None, None),
        "The home creates the run's chat.",
    );
    let asked = log.write(
        d1(),
        request(cloud_home(), Some(a), run_now),
        "One that names a chat: a kind added after v1, which readers route \
         by its chat as they would a kind they don't know.",
    );
    log.write(
        cloud_home(),
        ack(asked, failed("Not a request about a chat")),
        "Its home refuses it.",
    );
    let asked = log.write(
        d1(),
        request(cloud_home(), None, Request::RunRoutine { routine: unknown }),
        "A run of a routine the home doesn't have.",
    );
    log.write(
        cloud_home(),
        ack(asked, failed("No such routine on this home")),
        "The home refuses it.",
    );
    log
}

// --- Ids --- //

fn secrets() -> Log {
    let mut log = Log::new(
        "secrets",
        "Each home's secrets, by name, the latest winning: kept, replaced, \
         deleted and kept again, each only its home's; and one with a use no \
         release knows.",
        0x0a,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(machine_home(), HomeKind::Machine, "Laptop", mac, false);
    log.write(d1(), body, "And a machine home.");
    let request = [SecretUse::Request];
    let both = [SecretUse::Request, SecretUse::Program];
    let stripe = &["api.stripe.com"][..];
    log.write(
        cloud_home(),
        secret(cloud_home(), "stripe-key", &request, stripe),
        "The cloud home keeps a secret for requests to a site.",
    );
    log.write(
        cloud_home(),
        secret(cloud_home(), "stripe-key", &both, stripe),
        "Its value is replaced, for programs too.",
    );
    log.write(
        cloud_home(),
        secret(cloud_home(), "npm-token", &[SecretUse::Program], &[]),
        "Another, for programs alone.",
    );
    log.write(
        cloud_home(),
        secret(cloud_home(), "npm-token", &[], &[]),
        "It is deleted.",
    );
    log.write(
        cloud_home(),
        secret(cloud_home(), "old-key", &[], &[]),
        "One never kept is deleted all the same.",
    );
    log.reject(
        machine_home(),
        secret(cloud_home(), "github-token", &[SecretUse::Program], &[]),
        Rejection::NotItsHome,
        "Another home's is rejected,",
    );
    log.reject(
        d1(),
        secret(cloud_home(), "github-token", &[SecretUse::Program], &[]),
        Rejection::NotHome,
        "as is a device's.",
    );
    log.edited(
        cloud_home(),
        secret(cloud_home(), "site-login", &request, &["example.com"]),
        |json| json["body"]["uses"] = json!(["request", "type_in_page"]),
        Expect::Applied,
        "A secret with a use no release knows, which is kept.",
    );
    log
}

fn erasing() -> Log {
    let mut log = Log::new(
        "erasing",
        "A deleted chat erased, but for the messages a fork of it still \
         shows, and a home's memories from before a clear: husks stand \
         where the records stood, and a purge names them and the file only \
         they referred to. Then husks that don't hold, a husk of a later \
         list, and purges that break the rules.",
        0x0b,
    );
    let cloud = log.cloud(cloud_home());
    let (a, b) = (chat_id(0xe1), chat_id(0xe2));
    let [u1, c1, r1, a1, u2, a2, a3] =
        std::array::from_fn(|i| node_id(0xe1 + i as u8));
    let itinerary = blob(0x61, "itinerary.pdf");
    let (fares, room) = (blob(0x62, "fares.png"), blob(0x63, "room.jpg"));
    let text = "Plan a week in Lisbon.";

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let new_chat = Request::NewChat {
        chat: a,
        text: text.to_owned(),
        attachments: vec![itinerary.clone()],
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat),
        "A new chat, with a file.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "A week in Lisbon", None, None),
        "The home creates it.",
    );
    let payload = user(text, vec![itinerary], d1(), Some(asked));
    let body = log.node(u1, a, None, payload);
    log.write(cloud_home(), body, "The user's message.");
    let body = log.node(c1, a, Some(u1), tool_call("call_1", None, None));
    log.write(cloud_home(), body, "A tool call,");
    let result = Payload::ToolResult {
        call: "call_1".to_owned(),
        output: vec![
            Part::Text {
                text: "Fares from 120 EUR".to_owned(),
            },
            Part::Blob { blob: fares },
        ],
        is_error: false,
    };
    let body = log.node(r1, a, Some(c1), result);
    log.write(cloud_home(), body, "its result, with a screenshot,");
    let body = log.node(a1, a, Some(r1), assistant("Fly on the 3rd."));
    log.write(cloud_home(), body, "and the answer.");
    log.write(cloud_home(), ack(asked, Outcome::Done), "The turn ends.");

    let fork = Request::Fork {
        chat: b,
        from_chat: a,
        head: Some(a1),
    };
    let forked = log.write(
        d1(),
        request(cloud_home(), None, fork),
        "The user forks the chat from the answer.",
    );
    log.write(
        cloud_home(),
        chat(
            b,
            cloud_home(),
            "A week in Lisbon, again",
            None,
            Some(forked),
        ),
        "The home creates the fork,",
    );
    log.write(cloud_home(), head(b, Some(a1), None), "at the answer.");

    let send = Request::Send {
        text: "And a hotel?".to_owned(),
        attachments: vec![room.clone()],
        tz: None,
        after_stop: None,
        continues: false,
    };
    let sent = log.write(
        d1(),
        request(cloud_home(), Some(a), send),
        "Another message in the first chat, with a file.",
    );
    let body = log.node(
        u2,
        a,
        Some(a1),
        user("And a hotel?", vec![room], d1(), Some(sent)),
    );
    log.write(cloud_home(), body, "The message,");
    let body = log.node(a2, a, Some(u2), assistant("Try Alfama."));
    log.write(cloud_home(), body, "and the answer.");
    log.write(
        cloud_home(),
        ack(sent, failed("The turn stopped early.")),
        "The turn ends, failed.",
    );
    let rename = Request::Rename {
        title: "Lisbon in May".to_owned(),
    };
    let renamed = log.write(
        d1(),
        request(cloud_home(), Some(a), rename),
        "The user renames the chat;",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Lisbon in May", None, Some(renamed)),
        "the home does.",
    );
    log.write(d1(), Body::Delete { chat: a }, "The user deletes the chat.");
    let body = log.node(a3, a, Some(a2), assistant("Or Baixa."));
    log.reject(
        cloud_home(),
        body,
        Rejection::ChatDeleted,
        "An answer the home wrote before it read the delete.",
    );

    log.write(
        d1(),
        memory_body(cloud_home(), "Flies to Lisbon on the 3rd"),
        "A device writes the home's memory,",
    );
    log.write(
        cloud_home(),
        memory_body(cloud_home(), "Flies to Lisbon on the 3rd\nLikes Alfama"),
        "the home too,",
    );
    log.write(
        d1(),
        memory_body(cloud_home(), ""),
        "and a device clears it.",
    );
    log.write(
        cloud_home(),
        memory_body(cloud_home(), "Likes tea"),
        "The home writes it again.",
    );

    let owed = log.model.owed();
    let room_hash = BlobHash::from_array([0x63; 32]);
    assert_eq!(owed.blobs().collect::<Vec<_>>(), [&room_hash]);
    // The release that wrote this sample knew list 1 alone. List 1 and
    // list 2 empty these records the same.
    log.erase(
        &owed,
        1,
        "A device erases what the deletion and the clear left: the chat's \
         records but the fork's messages, the memories before the clear, \
         and the file only erased records referred to.",
    );

    // Husks that don't hold, and one of a later list that does.
    let blank = chat(a, cloud_home(), "", None, None);
    let husk = |seq, was: Body| Body::Purged {
        v: 1,
        seq,
        hash: [0x5a; 32],
        was: Box::new(was),
    };
    let body = husk(log.next_seq(), blank.clone());
    log.append(
        cloud_home().into(),
        cloud_home().into(),
        body,
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "A husk signed by a home's key is dropped,",
    );
    let body = husk(log.next_seq() - 1, blank.clone());
    log.append(
        cloud_home().into(),
        d1(),
        body,
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "as is one that names another number,",
    );
    let body = husk(
        log.next_seq(),
        home(cloud_home(), HomeKind::Cloud, "", cloud, true),
    );
    log.append(
        cloud_home().into(),
        d1(),
        body,
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "one that stands for a kind no husk may,",
    );
    let body =
        husk(log.next_seq(), chat(a, cloud_home(), "Lisbon", None, None));
    log.append(
        cloud_home().into(),
        d1(),
        body,
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "and one that holds content.",
    );
    // List 2 was a later list to the release that wrote this sample.
    let body = husk(log.next_seq(), blank);
    log.append(
        cloud_home().into(),
        d1(),
        body,
        |json| json["body"]["v"] = json!(2),
        Expect::Rejected(Rejection::ChatDeleted),
        "A husk of a later list, which this release checks against its \
         own: it reads as the record it stands for, a title for the deleted \
         chat, rejected as that is.",
    );

    // Purges that break the rules.
    let purge = |seqs| Body::Purge {
        seqs,
        blobs: vec![],
    };
    log.reject(
        cloud_home(),
        purge(vec![(2, 1)]),
        Rejection::NotDevice,
        "A home's purge is rejected,",
    );
    log.reject(
        d1(),
        purge(vec![(3, 1), (2, 1)]),
        Rejection::BadPurge,
        "as is one whose numbers fall,",
    );
    let own = log.next_seq();
    log.reject(
        d1(),
        purge(vec![(own, 1)]),
        Rejection::BadPurge,
        "or that names its own.",
    );
    log
}

fn about() -> Log {
    let mut log = Log::new(
        "about",
        "What the user set about themselves, from a device or any home, the \
         latest winning, with the record that last changed each field's \
         value.",
        0x0c,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);
    let old = log.machine(old_home(), 0x3c);

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(machine_home(), HomeKind::Machine, "Laptop", mac, false);
    log.write(d1(), body, "And a machine home.");
    let body = home(old_home(), HomeKind::Machine, "Old laptop", old, true);
    log.write(d1(), body, "And a retired one.");
    let tz = Some("America/New_York");
    log.write(
        d1(),
        about_body(None, None),
        "One of neither changes neither.",
    );
    log.write(
        d1(),
        about_body(Some("Robert"), None),
        "A device sets the name.",
    );
    log.write(
        cloud_home(),
        about_body(Some("Robert"), tz),
        "A home copies it and sets the time zone.",
    );
    log.write(
        machine_home(),
        about_body(None, tz),
        "Another home clears the name and keeps the time zone.",
    );
    log.reject(
        old_home(),
        about_body(Some("Ana"), None),
        Rejection::HomeRetired,
        "A retired home's is rejected.",
    );
    log.edited(
        d2(),
        about_body(Some("Robert"), tz),
        |json| json["body"]["unknown_field"] = json!("kept"),
        Expect::Applied,
        "Another device sets the name again, with a field no release knows.",
    );
    log.edited(
        d1(),
        about_body(Some("Robert"), tz),
        |json| json["body"]["unknown_field"] = json!("kept"),
        Expect::Applied,
        "A copy that repeats both changes neither.",
    );
    log
}

fn previews() -> Log {
    let mut log = Log::new(
        "previews",
        "A gated call whose node says what it will do, approved and run, \
         then its chat deleted and erased: husks of list 2, which empty the \
         call's preview too. Then husks that keep a preview, dropped, and \
         husks that hold: one of list 1, as an older device writes it, and \
         one of a later list, which holds what this release doesn't know.",
        0x0d,
    );
    let cloud = log.cloud(cloud_home());
    let a = chat_id(0xf1);
    let [u1, a1, t1, p1, r1, a2] =
        std::array::from_fn(|i| node_id(0xf1 + i as u8));
    let text = "Cancel my dentist appointment.";
    let preview = "“Dentist”, Mon, Jan 18, 2027, 9:00 AM\n\
                   Deletes it\n\
                   It has no guests";

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(a, text)),
        "A new chat: a turn.",
    );
    log.write(
        cloud_home(),
        chat(a, cloud_home(), "Dentist", None, None),
        "The home creates it.",
    );
    let body = log.node(u1, a, None, user(text, vec![], d1(), Some(asked)));
    log.write(cloud_home(), body, "The user's message.");
    let body = log.node(a1, a, Some(u1), assistant("I'll delete it."));
    log.write(cloud_home(), body, "The model's answer.");
    let call = Payload::ToolCall {
        call: "call_1".to_owned(),
        name: "delete_event".to_owned(),
        input: r#"{"id":"e1","notify":false}"#.to_owned(),
        gate: Some(Gate::Approval),
        reason: None,
        preview: Some(preview.to_owned()),
    };
    let called = log.node(t1, a, Some(a1), call);
    log.write(
        cloud_home(),
        called.clone(),
        "A call that waits for an approval, whose node says what it will \
         do.",
    );
    let approve = Request::Approve {
        call: t1,
        allow: true,
        sig: None,
    };
    let approved = log.write(
        d1(),
        request(cloud_home(), Some(a), approve),
        "The user approves it.",
    );
    log.write(
        cloud_home(),
        log.approval(p1, a, t1, true, approved),
        "The approval node, under the call.",
    );
    let result = Payload::ToolResult {
        call: "call_1".to_owned(),
        output: vec![Part::Text {
            text: "Deleted".to_owned(),
        }],
        is_error: false,
    };
    let body = log.node(r1, a, Some(p1), result);
    log.write(cloud_home(), body, "The call's result.");
    let body = log.node(a2, a, Some(r1), assistant("Deleted."));
    log.write(cloud_home(), body, "The model's last word.");
    log.write(cloud_home(), ack(asked, Outcome::Done), "The turn ends.");
    log.write(d1(), Body::Delete { chat: a }, "The user deletes the chat.");

    let owed = log.model.owed();
    log.erase(
        &owed,
        2,
        "A device erases the chat's records with husks of list 2, which \
         empty the call's preview too.",
    );

    // Husks of the call that keep its preview, which don't hold.
    let blank = called.blanked().expect("The call holds content");
    let mut kept = blank.clone();
    let Body::Node(Node {
        payload:
            Payload::ToolCall {
                preview: kept_preview,
                ..
            },
        ..
    }) = &mut kept
    else {
        panic!("Not a call's node");
    };
    *kept_preview = Some(preview.to_owned());
    let husk = |v, seq, was: Body| Body::Purged {
        v,
        seq,
        hash: [0x5a; 32],
        was: Box::new(was),
    };
    let body = husk(2, log.next_seq(), kept.clone());
    log.append(
        cloud_home().into(),
        d1(),
        body,
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "A husk of list 2 of the call that keeps its preview is dropped,",
    );
    let body = husk(1, log.next_seq(), kept);
    log.append(
        cloud_home().into(),
        d1(),
        body,
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "as is one of list 1, which this release checks against its own.",
    );

    // Husks that hold: one of list 1, and one of a later list.
    let body = husk(1, log.next_seq(), blank.clone());
    log.append(
        cloud_home().into(),
        d1(),
        body,
        |_| (),
        Expect::Rejected(Rejection::ChatDeleted),
        "A husk of list 1 of a call without a preview, as an older device \
         writes one, holds: it reads as the record it stands for, a node \
         of the deleted chat, rejected as that is.",
    );
    // Of the last list there can be, so that it stays a later one to every
    // release: a reader that knows a husk's list takes no field it doesn't
    // know in it.
    let body = husk(u8::MAX, log.next_seq(), blank);
    log.append(
        cloud_home().into(),
        d1(),
        body,
        |json| json["body"]["was"]["payload"]["unknown_field"] = json!("kept"),
        Expect::Rejected(Rejection::ChatDeleted),
        "A husk of a later list that holds a field no release knows, which \
         this release checks by its kind alone: it reads as a node of the \
         deleted chat too.",
    );
    log
}

fn reads() -> Log {
    let mut log = Log::new(
        "reads",
        "How far the user saw each chat, from their devices: the largest \
         number a chat's reads name, whatever order they come in, until the \
         chat's delete.",
        0x0e,
    );
    let cloud = log.cloud(cloud_home());
    let (a, b, never) = (chat_id(0xe1), chat_id(0xe2), chat_id(0xe3));
    let read = |chat, seen| Body::Read { chat, seen };

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    // A chat's first turn, from its request to its end: the ack's number.
    let turn = |log: &mut Log, c: ChatId, text: &str, byte: u8| {
        let (u, r) = (node_id(byte), node_id(byte + 1));
        let asked = log.write(
            d1(),
            request(cloud_home(), None, new_chat(c, text)),
            "A new chat on the cloud home: a turn.",
        );
        log.write(
            cloud_home(),
            chat(c, cloud_home(), text, None, None),
            "The home creates the chat.",
        );
        let message = user(text, vec![], d1(), Some(asked));
        let body = log.node(u, c, None, message);
        log.write(cloud_home(), body, "The user's message.");
        let body = log.node(r, c, Some(u), assistant("Hi there."));
        log.write(cloud_home(), body, "The model's answer.");
        let seq = log.next_seq();
        log.write(cloud_home(), ack(asked, Outcome::Done), "The turn ends.");
        seq
    };
    let ended_a = turn(&mut log, a, "Hi", 0xe1);
    let ended_b = turn(&mut log, b, "Hello", 0xe3);

    log.write(
        d1(),
        read(a, ended_a),
        "A device's user saw the first chat up to its turn's end.",
    );
    log.write(
        d2(),
        read(a, ended_a - 1),
        "Another device's read of less, written late, changes nothing.",
    );
    log.write(d2(), read(b, ended_b), "It saw the second chat.");
    let seq = log.next_seq();
    log.reject(
        d1(),
        read(a, seq),
        Rejection::BadRead,
        "A read of a number not below its own is rejected.",
    );
    log.reject(
        cloud_home(),
        read(a, ended_b),
        Rejection::NotDevice,
        "So is a home's.",
    );
    log.write(
        d1(),
        read(never, ended_b),
        "A read of a chat not created keeps nothing.",
    );
    log.write(d1(), Body::Delete { chat: b }, "A device deletes a chat.");
    log.write(
        d2(),
        read(b, ended_b),
        "Another device's read of it, written late, keeps nothing.",
    );
    log
}

fn tries() -> Log {
    let mut log = Log::new(
        "tries",
        "Routines that are off, tried by hand: a home's request that names \
         the routine it tries, which goes as the routine's run would, unasked \
         as the routine's auto says, and counts as no run. A device's request \
         that names one is an ordinary request. A try's chat deleted and \
         erased with husks of list 3, which keep the routine the try names.",
        0x0f,
    );
    let cloud = log.cloud(cloud_home());
    let [a, b, c, d] = std::array::from_fn(|i| chat_id(0xa1 + i as u8));
    let [u1, a1] = std::array::from_fn(|i| node_id(0xa1 + i as u8));
    let (mail, bills) = (routine_id(0xa1), routine_id(0xa2));
    let cron = Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "Europe/Berlin".to_owned(),
    };
    let (mail_prompt, bills_prompt) = ("Summarize my mail", "Pay my bills");
    let unasked =
        routine(mail, cloud_home(), cron.clone(), mail_prompt, None, false);
    let asked = Routine {
        auto: false,
        ..routine(bills, cloud_home(), cron, bills_prompt, None, false)
    };

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    for (routine, note) in [
        (
            unasked,
            "A routine that is off, whose runs go ahead unasked.",
        ),
        (asked, "One that is off, whose runs ask."),
    ] {
        let re = log.write(
            d1(),
            request(cloud_home(), None, Request::Routine(routine.clone())),
            note,
        );
        let body = Body::Routine {
            routine,
            re: Some(re),
        };
        log.write(cloud_home(), body, "The home's routine record answers it.");
    }

    // The user runs a routine that is off now: its home tries it, and acks
    // the request with the try.
    let try_now =
        |log: &mut Log, routine, body: Body, note: &str, note_try: &str| {
            let run_now = Request::RunRoutine { routine };
            let asked =
                log.write(d1(), request(cloud_home(), None, run_now), note);
            let tried = log.write(cloud_home(), body, note_try);
            log.write(
                cloud_home(),
                ack(asked, Outcome::Done),
                "With it, the request's ack; the routine's record stays as it \
                 was, and its last run none.",
            );
            tried
        };
    try_now(
        &mut log,
        mail,
        trial(cloud_home(), None, new_chat(a, mail_prompt), mail),
        "The user runs the first routine now, though it is off.",
        "The home tries it: a request that names the routine, pending as its \
         run would be, unasked as the routine has auto set, and no run.",
    );
    try_now(
        &mut log,
        bills,
        trial(cloud_home(), None, new_chat(b, bills_prompt), bills),
        "The user runs the second routine now, though it is off.",
        "The home tries it: a try that asks, as the routine's runs do.",
    );
    log.write(
        d1(),
        trial(cloud_home(), None, new_chat(c, "Hi"), mail),
        "A device's request that names a routine to try is an ordinary \
         request: pending as any other, asking as the account's mode says.",
    );

    // A try's turn, then its chat deleted and erased.
    let tried = try_now(
        &mut log,
        bills,
        trial(cloud_home(), None, new_chat(d, bills_prompt), bills),
        "The user runs the second routine now again.",
        "The home tries it again, in another new chat.",
    );
    log.write(
        cloud_home(),
        chat(d, cloud_home(), "Bills", None, None),
        "The home creates the try's chat.",
    );
    let message = user(bills_prompt, vec![], cloud_home().into(), Some(tried));
    let body = log.node(u1, d, None, message);
    log.write(cloud_home(), body, "The try's message, the home's.");
    let body = log.node(a1, d, Some(u1), assistant("No bills are due."));
    log.write(cloud_home(), body, "The model's answer.");
    log.write(cloud_home(), ack(tried, Outcome::Done), "The turn ends.");
    log.write(d1(), Body::Delete { chat: d }, "The user deletes the chat.");
    let owed = log.model.owed();
    log.erase(
        &owed,
        3,
        "A device erases the chat's records with husks of list 3: the try's \
         keeps the routine it names, which isn't content.",
    );
    log
}

fn bots() -> Log {
    let mut log = Log::new(
        "bots",
        "Chats their home made bots: a chat's latest bot record winning, a bot \
         one since the record that made it one, a ghost of a color and a \
         shape no release knows kept as written, and a bot made a chat again. \
         A deleted chat's bot, remembered; and bot records from another \
         writer, or of a chat not created or deleted, rejected. A bot \
         pinned since the record that pinned it. Pinned bots in the order \
         of the latest of the devices' orders, which keeps the bots pinned \
         as of it, and a home's order rejected.",
        0x10,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);
    let [a, b, c, d] = std::array::from_fn(|i| chat_id(0xb1 + i as u8));
    let bot = |chat, ghost| Body::Bot {
        chat,
        ghost,
        pin: false,
    };
    let ghost = |color, shape| Some(Ghost::new(color, shape));

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(machine_home(), HomeKind::Machine, "Mac", mac, false);
    log.write(d1(), body, "And a machine home.");
    for (id, title) in
        [(a, "Shopper"), (b, "Plants"), (c, "Trips"), (d, "Notes")]
    {
        let asked = log.write(
            d1(),
            request(cloud_home(), None, new_chat(id, title)),
            "A new chat on the cloud home.",
        );
        let body = chat(id, cloud_home(), title, None, None);
        log.write(cloud_home(), body, "The home creates it.");
        log.write(cloud_home(), ack(asked, Outcome::Done), "Its turn ends.");
    }

    log.write(
        cloud_home(),
        bot(a, ghost(GhostColor::Sky, GhostShape::Tall)),
        "The home makes the first chat a bot, one since now.",
    );
    log.write(
        cloud_home(),
        bot(a, ghost(GhostColor::Pink, GhostShape::Tall)),
        "A later record of it wins, and changes the ghost alone: the bot is \
         one since the first.",
    );
    log.edited(
        cloud_home(),
        bot(b, ghost(GhostColor::Lime, GhostShape::Round)),
        |json| {
            json["body"]["ghost"] =
                json!({ "color": "unknown_teal", "shape": "unknown_moon" });
        },
        Expect::Applied,
        "A bot of a color and a shape no release knows, which readers keep \
         as written.",
    );
    log.write(
        cloud_home(),
        bot(c, ghost(GhostColor::Aqua, GhostShape::Waves)),
        "The home makes another chat a bot,",
    );
    log.write(cloud_home(), bot(c, None), "then a chat again.");
    log.write(
        cloud_home(),
        bot(d, ghost(GhostColor::Orchid, GhostShape::Square)),
        "It makes the last chat a bot,",
    );
    log.write(
        d1(),
        Body::Delete { chat: d },
        "which a device deletes: its readers remember it was a bot.",
    );
    log.reject(
        cloud_home(),
        bot(d, None),
        Rejection::ChatDeleted,
        "A bot record of a deleted chat is rejected,",
    );
    log.reject(
        d1(),
        bot(a, None),
        Rejection::NotItsHome,
        "as is a device's,",
    );
    log.reject(
        machine_home(),
        bot(a, None),
        Rejection::NotItsHome,
        "another home's,",
    );
    log.reject(
        cloud_home(),
        bot(chat_id(0xbf), ghost(GhostColor::Ink, GhostShape::Wide)),
        Rejection::UnknownChat,
        "and one of a chat not created.",
    );

    let set_bot = |name: &str, ghost| Request::SetBot {
        name: Some(name.to_owned()),
        ghost,
        pin: None,
    };
    let blue = || ghost(GhostColor::Blue, GhostShape::Points);
    let asked = log.write(
        d1(),
        request(cloud_home(), Some(c), set_bot("Travel", blue())),
        "A device asks the home to make the chat that is a chat again a bot \
         and rename it: a set_bot, a kind added after v1, routed by its \
         record's chat.",
    );
    let body = chat(c, cloud_home(), "Travel", None, None);
    log.write(cloud_home(), body, "The home renames the chat,");
    log.write(cloud_home(), bot(c, blue()), "makes it a bot,");
    log.write(
        cloud_home(),
        ack(asked, Outcome::Done),
        "and acks the request, which only an ack answers.",
    );
    let e = chat_id(0xb5);
    log.write(
        d1(),
        request(cloud_home(), None, new_chat(e, "Garden")),
        "A new chat on the cloud home,",
    );
    log.edited(
        d1(),
        request(cloud_home(), Some(e), set_bot("Garden", blue())),
        |json| {
            json["body"]["request"]["ghost"]["shape"] = json!("unknown_moon")
        },
        Expect::Applied,
        "and a set_bot naming it before its home creates it, of a shape no \
         release knows: pending, as the new chat is.",
    );
    let pink = || ghost(GhostColor::Pink, GhostShape::Tall);
    let pin = Request::SetBot {
        name: None,
        ghost: pink(),
        pin: Some(true),
    };
    let asked = log.write(
        d1(),
        request(cloud_home(), Some(a), pin),
        "A device asks the home to pin the first bot,",
    );
    let pinned = |ghost| Body::Bot {
        chat: a,
        ghost,
        pin: true,
    };
    log.write(cloud_home(), pinned(pink()), "which pins it, since now,");
    log.write(cloud_home(), ack(asked, Outcome::Done), "and acks it.");
    log.write(
        cloud_home(),
        pinned(ghost(GhostColor::Plum, GhostShape::Tall)),
        "A later record of it that keeps the pin changes the ghost alone: \
         the bot is pinned since the first.",
    );

    let pinned_blue = Body::Bot {
        chat: c,
        ghost: blue(),
        pin: true,
    };
    log.write(
        cloud_home(),
        pinned_blue,
        "The home pins the bot it renamed too: pinned bots come in the \
         order they were pinned.",
    );
    let order = |bots: &[ChatId]| Body::BotOrder {
        bots: bots.to_vec(),
    };
    log.write(
        d2(),
        order(&[c, b, chat_id(0xbf), a, c]),
        "A second device orders the pinned bots, the renamed one first. \
         Readers keep the bots it names that are pinned now, each once: not \
         a bot that isn't pinned, a chat not created, or a repeat.",
    );
    let plum = || ghost(GhostColor::Plum, GhostShape::Tall);
    let unpinned = Body::Bot {
        chat: a,
        ghost: plum(),
        pin: false,
    };
    log.write(
        cloud_home(),
        unpinned,
        "The home unpins the first bot, which leaves the order.",
    );
    log.write(
        d1(),
        order(&[a, c]),
        "A device puts it first before the home pins it again: readers keep \
         only the bot pinned now,",
    );
    log.write(
        cloud_home(),
        pinned(plum()),
        "so the bot the home pins again comes after the one the order names.",
    );
    log.write(
        d2(),
        order(&[a, c]),
        "Once it is pinned, an order puts it first: the latest wins.",
    );
    log.reject(
        cloud_home(),
        order(&[c, a]),
        Rejection::NotDevice,
        "A home's order is rejected.",
    );
    log
}

fn connectors() -> Log {
    let mut log = Log::new(
        "connectors",
        "Each home's connectors, the latest record for one winning: a listed \
         service and an address the person added, one asked to sign in \
         again, and one removed by a device's request, which the record that \
         removes it answers, after which it is final. The tools a device \
         allows, the latest for a connector winning. Connectors of another \
         writer, or moved to another home, rejected; and a home's allowance, \
         or one for a connector not known, another home's or removed, \
         rejected. A connector with a state and a field no release knows.",
        0x11,
    );
    let cloud = log.cloud(cloud_home());
    let mac = log.machine(machine_home(), 0x2c);
    let (listed, added) = (connector_id(0xc1), connector_id(0xc2));

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(machine_home(), HomeKind::Machine, "Mac", mac, false);
    log.write(d1(), body, "And a machine home.");
    log.write(
        cloud_home(),
        connector(hey(listed, cloud_home()), None),
        "The cloud home connects HEY, a listed service, with two tools.",
    );
    let example = Connector {
        id: added,
        home: machine_home(),
        server: "https://mcp.example.com/".to_owned(),
        name: "Example".to_owned(),
        listed: None,
        tools: vec![tool("search", None, false, 0x33)],
        state: ConnectorState::Connected,
        rest: Map::new(),
    };
    log.write(
        machine_home(),
        connector(example.clone(), None),
        "The machine home connects an address the person added.",
    );
    log.write(
        d1(),
        allow(cloud_home(), listed, &[("create_todo", 0x32)]),
        "A device lets one of HEY's tools run without asking,",
    );
    log.write(
        d1(),
        allow(cloud_home(), listed, &[("create_todo", 0x32), ("x", 0x34)]),
        "then that and another, the latest winning.",
    );
    let sign_in = ConnectorState::SignIn {
        why: "HEY refused its sign-in".to_owned(),
    };
    let body = connector(
        Connector {
            state: sign_in,
            ..hey(listed, cloud_home())
        },
        None,
    );
    log.write(cloud_home(), body, "HEY refuses the sign-in,");
    log.write(
        cloud_home(),
        connector(hey(listed, cloud_home()), None),
        "and the person signs in again.",
    );

    log.reject(
        d1(),
        connector(hey(listed, cloud_home()), None),
        Rejection::NotHome,
        "A device's connector is rejected,",
    );
    log.reject(
        machine_home(),
        connector(hey(listed, cloud_home()), None),
        Rejection::NotItsHome,
        "as is one for another home,",
    );
    log.reject(
        machine_home(),
        connector(hey(listed, machine_home()), None),
        Rejection::HomeChanged,
        "and one that moves another home's connector to its own.",
    );
    log.reject(
        cloud_home(),
        allow(cloud_home(), listed, &[]),
        Rejection::NotDevice,
        "A home's allowance is rejected,",
    );
    log.reject(
        d1(),
        allow(cloud_home(), connector_id(0xc9), &[]),
        Rejection::UnknownConnector,
        "as is one for a connector not known,",
    );
    log.reject(
        d1(),
        allow(cloud_home(), added, &[]),
        Rejection::OtherHome,
        "and one that names another home's connector.",
    );

    let remove = Request::RemoveConnector { connector: added };
    let asked = log.write(
        d1(),
        request(machine_home(), None, remove),
        "A device asks to remove the address's connector.",
    );
    let removed = Connector {
        tools: vec![],
        state: ConnectorState::Removed { revoked: true },
        ..example.clone()
    };
    log.write(
        machine_home(),
        connector(removed, Some(asked)),
        "Its home revokes the sign-in, and the record answers the request.",
    );
    log.reject(
        machine_home(),
        connector(example, None),
        Rejection::Removed,
        "A removed connector is final,",
    );
    log.reject(
        d1(),
        allow(machine_home(), added, &[("search", 0x33)]),
        Rejection::Removed,
        "and takes no allowance.",
    );

    log.edited(
        cloud_home(),
        connector(hey(connector_id(0xc3), cloud_home()), None),
        |json| {
            let connector = &mut json["body"]["connector"];
            connector["state"] = json!({ "kind": "unknown_paused" });
            connector["unknown_field"] = json!(true);
        },
        Expect::Applied,
        "A connector with a state no release knows, read as unknown, and a \
         field no release knows, kept.",
    );
    log
}

fn usage() -> Log {
    let mut log = Log::new(
        "usage",
        "What a chat's model calls used that no node keeps, as the chat's \
         home records it: a prefill's and a title's, naming the message, and \
         a summary's, naming the summary, summed by node and model, \
         saturating. A device's record, one naming another chat's node, and \
         one naming a node not known, rejected.",
        0x12,
    );
    let cloud = log.cloud(cloud_home());
    let (trip, other) = (chat_id(0xf1), chat_id(0xf2));
    let (message, summary, reply) =
        (node_id(0xf1), node_id(0xf2), node_id(0xf3));
    let theirs = node_id(0xf4);
    let used = |chat, node, model: &str, input_tokens| Body::Usage {
        chat,
        node,
        model: ModelId::from(model),
        usage: Usage {
            input_tokens,
            output_tokens: 10,
            cached_tokens: 0,
        },
    };

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(trip, "Plan a trip")),
        "A new chat on the cloud home: a turn.",
    );
    log.write(
        cloud_home(),
        chat(trip, cloud_home(), "Plan a trip", None, None),
        "The home creates the chat.",
    );
    let body = log.node(
        message,
        trip,
        None,
        user("Plan a trip", vec![], d1(), Some(asked)),
    );
    log.write(cloud_home(), body, "The user's message.");
    log.write(
        cloud_home(),
        used(trip, message, "glm-5.3", 2_000),
        "What the prefills before it used, written with it.",
    );
    let text = "So far: a trip.".to_owned();
    let body =
        log.node(summary, trip, Some(message), Payload::Summary { text });
    log.write(cloud_home(), body, "The path compacted.");
    log.write(
        cloud_home(),
        used(trip, summary, "glm-5.3", 8_000),
        "What the summary used.",
    );
    let body = log.node(reply, trip, Some(summary), assistant("Where to?"));
    log.write(cloud_home(), body, "The model's answer.");
    log.write(cloud_home(), ack(asked, Outcome::Done), "The turn ends.");
    log.write(
        cloud_home(),
        used(trip, message, "gpt-oss-120b", 300),
        "What the title used, of another model, after the turn's end.",
    );
    log.write(
        cloud_home(),
        used(trip, message, "glm-5.3", u64::MAX),
        "Another prefill's, of the same model as the first, sums with it, \
         saturating.",
    );

    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(other, "Hello")),
        "Another new chat.",
    );
    log.write(
        cloud_home(),
        chat(other, cloud_home(), "Hello", None, None),
        "The home creates it.",
    );
    let body = log.node(
        theirs,
        other,
        None,
        user("Hello", vec![], d1(), Some(asked)),
    );
    log.write(cloud_home(), body, "Its message.");
    log.reject(
        d1(),
        used(trip, message, "glm-5.3", 1),
        Rejection::NotItsHome,
        "A device's record is rejected.",
    );
    log.reject(
        cloud_home(),
        used(trip, theirs, "glm-5.3", 1),
        Rejection::WrongChat,
        "So is one naming another chat's node,",
    );
    log.reject(
        cloud_home(),
        used(trip, node_id(0xf9), "glm-5.3", 1),
        Rejection::UnknownNode,
        "and one naming a node not known.",
    );
    log
}

fn device_signatures() -> Log {
    let mut log = Log::new(
        "device-signatures",
        "Devices' records with their own signatures, which hold or don't, \
         and which no reader drops or rejects a record for: each says what \
         it would without. An erased record's goes with it.",
        0x13,
    );
    let mac = log.machine(machine_home(), 0x2c);
    let (a, b) = (chat_id(0xf1), chat_id(0xf2));
    let [u1, a1, u2] = std::array::from_fn(|i| node_id(0xf1 + i as u8));
    let (phone, tablet) = (device_key(0xf1), device_key(0xf2));
    let asks = |text: &str| request(machine_home(), Some(a), send(text));
    let sign = |key: &ed25519::KeyPair, json: &mut Value| {
        let sig = DeviceSig::sign(key, &serde_json::to_vec(json).unwrap());
        json["device"] = helpers::json(&sig);
    };

    // Signatures that hold.
    let body = home(machine_home(), HomeKind::Machine, "Laptop", mac, false);
    log.edited(
        d1(),
        body,
        |json| sign(&phone, json),
        Expect::Applied,
        "A device adds a machine home, and signs its record.",
    );
    let asked = log.edited(
        d1(),
        request(machine_home(), None, new_chat(a, "Name my boat")),
        |json| sign(&phone, json),
        Expect::Applied,
        "A new chat, which it signs: a turn.",
    );
    log.write(
        machine_home(),
        chat(a, machine_home(), "Name my boat", None, None),
        "The home creates the chat.",
    );
    let body =
        log.node(u1, a, None, user("Name my boat", vec![], d1(), Some(asked)));
    log.write(machine_home(), body, "The user's message.");
    let body = log.node(a1, a, Some(u1), assistant("Call it Petrel."));
    log.write(machine_home(), body, "The model's answer.");
    log.write(machine_home(), ack(asked, Outcome::Done), "The turn ends.");
    let asked = log.edited(
        d2(),
        asks("Another name"),
        |json| {
            json["unknown_field"] = json!({ "device": 1 });
            sign(&tablet, json);
        },
        Expect::Applied,
        "Another device's message, its signature over a field no release \
         knows too.",
    );
    let body = log.node(
        u2,
        a,
        Some(a1),
        user("Another name", vec![], d2(), Some(asked)),
    );
    log.write(machine_home(), body, "The home takes it up: a turn.");

    // None that holds. Each message still waits, after that turn.
    log.write(
        d2(),
        asks("A shorter name"),
        "A message its device didn't sign, as a release from before.",
    );
    let quoted = format!(
        r#"","device":{}}}"#,
        helpers::json(&DeviceSig::sign(&phone, b""))
    );
    log.write(
        d2(),
        asks(&quoted),
        "Another, whose text quotes a signature.",
    );
    let copied = log.log_key.open_record(&log.entries[1].1).unwrap();
    let copied = helpers::json(&copied.record.device);
    log.edited(
        d1(),
        asks("A name from the Odyssey"),
        |json| json["device"] = copied,
        Expect::Applied,
        "A message with the signature of the device's new chat, copied.",
    );
    log.edited(
        d1(),
        asks("Or from the Iliad"),
        |json| {
            sign(&phone, json);
            json["unknown_field"] = json!(1);
        },
        Expect::Applied,
        "One with a field after its signature.",
    );
    log.edited(
        d1(),
        asks("Or from Moby Dick"),
        |json| json["device"] = json!("unknown_device"),
        Expect::Applied,
        "One whose signature is none.",
    );

    // Twice, which a JSON value can't hold.
    let n = log.model.next_n(&d1());
    let record = log_record(d1(), n, asks("Or from anywhere"));
    let mut json = helpers::json(&record);
    sign(&phone, &mut json);
    let once = json.to_string();
    let twice = format!(
        r#"{},"device":{}}}"#,
        once.strip_suffix('}').unwrap(),
        helpers::json(&DeviceSig::sign(&phone, once.as_bytes())),
    );
    let sealed = log
        .log_key
        .seal_record_json(&mut log.rng, &log.account, twice.as_bytes())
        .unwrap();
    log.append_sealed(
        sealed,
        Expect::Applied,
        "One signed twice, the second signature over the first.",
    );

    // Erasing.
    let asked = log.edited(
        d1(),
        request(machine_home(), None, new_chat(b, "Where is it moored?")),
        |json| sign(&phone, json),
        Expect::Applied,
        "Another new chat, signed.",
    );
    log.write(
        machine_home(),
        chat(b, machine_home(), "Where is it moored?", None, None),
        "The home creates it,",
    );
    log.write(
        machine_home(),
        ack(asked, failed("The computer stopped.")),
        "and ends its turn.",
    );
    log.edited(
        d1(),
        Body::Delete { chat: b },
        |json| sign(&phone, json),
        Expect::Applied,
        "The user deletes it.",
    );
    let owed = log.model.owed();
    log.erase(
        &owed,
        4,
        "A device erases it: the husk of its request has no signature but \
         the account key's.",
    );
    let husk = |v, seq| Body::Purged {
        v,
        seq,
        hash: [0x5a; 32],
        was: Box::new(asks("")),
    };
    let body = husk(4, log.next_seq());
    log.edited(
        d1(),
        body,
        |json| sign(&phone, json),
        Expect::Dropped(DropCause::Signature),
        "A husk that its device signed is dropped, as it holds what the \
         first releases of its list don't know.",
    );
    // Of the last list there can be, so that it stays a later one to every
    // release.
    let body = husk(u8::MAX, log.next_seq());
    log.edited(
        d1(),
        body,
        |json| sign(&phone, json),
        Expect::Applied,
        "One of a later list may: it reads as the message it stands for.",
    );
    log
}

fn levels() -> Log {
    let mut log = Log::new(
        "levels",
        "Chats' levels, each the least private that any of the chat's \
         records names: a chat from before levels, which has none; a TEE \
         chat, which a record without a level or with a more private one \
         leaves TEE, and a less private one makes ZDR; a level no release \
         knows, which reads as unchecked; and a chat from before levels \
         that its next turn, on a ZDR model, makes ZDR, which it stays back \
         on a TEE model.",
        0x14,
    );
    let cloud = log.cloud(cloud_home());
    let [a, b, c, d] = std::array::from_fn(|i| chat_id(0xc1 + i as u8));
    let on = |model: &str, chat, title: &str, level| Body::Chat {
        chat,
        home: cloud_home(),
        title: title.to_owned(),
        model: Some(ModelId::from(model)),
        effort: None,
        level,
        re: None,
    };
    let leveled = |chat, title: &str, level| on("glm-5.3", chat, title, level);

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    for (id, title) in [(a, "Before"), (b, "Tomatoes"), (c, "Later")] {
        let asked = log.write(
            d1(),
            request(cloud_home(), None, new_chat(id, title)),
            "A new chat on the cloud home.",
        );
        let level = (id != a).then_some(PrivacyLevel::Tee);
        log.write(
            cloud_home(),
            leveled(id, title, level),
            "The home creates it: the first from before levels, with none; \
             the others TEE.",
        );
        log.write(cloud_home(), ack(asked, Outcome::Done), "Its turn ends.");
    }

    log.write(
        cloud_home(),
        leveled(b, "Planting tomatoes", None),
        "A title from a home before levels, without one: the chat stays TEE.",
    );
    log.write(
        cloud_home(),
        leveled(b, "Planting tomatoes", Some(PrivacyLevel::Zdr)),
        "A less private level wins: the chat is ZDR.",
    );
    log.write(
        cloud_home(),
        leveled(b, "Tomatoes and peppers", Some(PrivacyLevel::Tee)),
        "A more private one changes nothing: the chat stays ZDR.",
    );
    log.edited(
        cloud_home(),
        leveled(c, "Later", Some(PrivacyLevel::Tee)),
        |json| json["body"]["level"] = json!("unknown_level"),
        Expect::Applied,
        "A level no release knows reads as unchecked, the least private.",
    );

    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(d, "Weekend")),
        "Another new chat.",
    );
    log.write(
        cloud_home(),
        leveled(d, "Weekend", None),
        "A home before levels creates it, with none.",
    );
    log.write(cloud_home(), ack(asked, Outcome::Done), "Its turn ends.");
    log.write(
        cloud_home(),
        on("kimi-k3", d, "Weekend", None),
        "Moved to a ZDR model before its next turn, it has none yet.",
    );
    let zdr = Some(PrivacyLevel::Zdr);
    log.write(
        cloud_home(),
        on("kimi-k3", d, "Weekend", zdr),
        "Its next turn's record, on the ZDR model, makes it ZDR.",
    );
    log.write(
        cloud_home(),
        leveled(d, "Weekend", zdr),
        "Moved back to a TEE model, its record copies its level: it stays \
         ZDR.",
    );
    log
}

fn efforts() -> Log {
    let mut log = Log::new(
        "efforts",
        "Chats' efforts, each the one that the chat's latest record names: \
         one that its new chat's request named, then changed by a device's \
         set_effort and put back to the model's default by another, each \
         answered by an ack after the home's chat record; and the \
         settings', which a chat that names none starts with.",
        0x15,
    );
    let cloud = log.cloud(cloud_home());
    let [a, b] = std::array::from_fn(|i| chat_id(0xd1 + i as u8));
    let effort = |name: &str| Some(Effort::from(name));
    let chat = |chat, title: &str, effort| Body::Chat {
        chat,
        home: cloud_home(),
        title: title.to_owned(),
        model: Some(ModelId::from("glm-5.3")),
        effort,
        level: Some(PrivacyLevel::Tee),
        re: None,
    };

    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let asks = Request::NewChat {
        chat: a,
        text: "Plan my garden".to_owned(),
        attachments: vec![],
        model: None,
        effort: effort("low"),
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    let asked = log.write(
        d1(),
        request(cloud_home(), None, asks),
        "A new chat on the cloud home, at an effort.",
    );
    log.write(
        cloud_home(),
        chat(a, "Garden", effort("low")),
        "The home creates it with that effort.",
    );
    log.write(cloud_home(), ack(asked, Outcome::Done), "Its turn ends.");

    let set_effort =
        |effort| request(cloud_home(), Some(a), Request::SetEffort { effort });
    let asked = log.write(
        d1(),
        set_effort(effort("max")),
        "A device asks for another effort: a set_effort, a kind added after \
         v1, routed by its record's chat.",
    );
    log.write(
        cloud_home(),
        chat(a, "Garden", effort("max")),
        "The home records it,",
    );
    log.write(
        cloud_home(),
        ack(asked, Outcome::Done),
        "and acks the request, which only an ack answers.",
    );
    let asked = log.write(
        d1(),
        set_effort(None),
        "A device asks for the model's default again.",
    );
    log.write(
        cloud_home(),
        chat(a, "Garden", None),
        "The home's record without an effort takes the chat's away,",
    );
    log.write(cloud_home(), ack(asked, Outcome::Done), "and it acks.");

    let mut body = settings(Some("glm-5.3"), Mode::Ask, false, None);
    let Body::Settings(set) = &mut body else {
        panic!("Not settings");
    };
    set.effort = effort("high");
    log.write(d1(), body, "The account's settings, with an effort.");
    let asked = log.write(
        d1(),
        request(cloud_home(), None, new_chat(b, "Name my cat")),
        "A new chat that names no effort.",
    );
    log.write(
        cloud_home(),
        chat(b, "Cat", effort("high")),
        "The home creates it with the settings' effort.",
    );
    log.write(cloud_home(), ack(asked, Outcome::Done), "Its turn ends.");
    log
}

fn privacy() -> Log {
    let mut log = Log::new(
        "privacy",
        "Account privacy preferences across devices. An offline edit can \
         restrict access but cannot undo a relock.",
        0x16,
    );
    let edit = |after, change| Body::Privacy(Privacy::V1 { after, change });
    let cloud = log.cloud(cloud_home());
    let body = home(cloud_home(), HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let unlock = edit(None, PrivacyChange::TeeOnly(false));
    log.reject(
        cloud_home(),
        unlock.clone(),
        Rejection::NotDevice,
        "A home cannot unlock.",
    );
    log.write(d1(), unlock, "A device unlocks.");
    let model = ModelChoice::Fixed(ModelId::from("a"));
    let body = edit(
        log.model.privacy().revision,
        PrivacyChange::UnlockedModel(model),
    );
    log.write(d1(), body, "The unlocked default.");
    let memory = PrivacyChange::NonTeeMemory;
    let body = edit(log.model.privacy().revision, memory(true));
    log.write(d1(), body, "Allow non-TEE memory.");
    let old = log.model.privacy().revision;
    let predicted = log.next_seq();
    log.write(d1(), edit(old, PrivacyChange::TeeOnly(true)), "Relock.");
    let record = log.write(
        d2(),
        edit(old, memory(false)),
        "An offline restriction still applies.",
    );
    let queued = PrivacyRevision {
        seq: predicted,
        record,
    };
    let body = edit(Some(queued), PrivacyChange::TeeOnly(false));
    log.write(d2(), body, "An unlock prepared offline missed the relock.");
    let body = settings(Some("kimi-k3"), Mode::Auto, true, None);
    log.write(d2(), body, "An older device changes the locked model.");
    log
}

fn select_model() -> Log {
    let mut log = Log::new(
        "select-model",
        "Model selections refused by ack, with and without a chat.",
        0x17,
    );
    let h = cloud_home();
    let cloud = log.cloud(h);
    let body = home(h, HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let c = chat_id(1);
    let body = chat(c, h, "Garden", Some("glm-5.3"), None);
    let selection = log.write(h, body, "The chat's first model.");
    let select = |chat, target, history, privacy| {
        let intent = Some(ModelSelection {
            target,
            selection,
            history,
            privacy,
        });
        request(h, chat, Request::SelectModel { intent })
    };
    let tee = ModelTarget::Tee(ModelId::from("a"));
    let body = select(Some(c), tee, None, None);
    let re = log.write(d1(), body, "A selection before any history or edits.");
    log.write(h, ack(re, failed("Update lexebot")), "Refused.");

    let body =
        log.node(node_id(1), c, None, user("Hi", vec![], h.into(), None));
    let history = Some(log.write(h, body, "The first message."));
    let change = PrivacyChange::TeeOnly(false);
    let edit = Body::Privacy(Privacy::V1 {
        after: None,
        change,
    });
    log.write(d1(), edit, "A device unlocks.");
    let privacy = log.model.privacy().revision;
    let target = ModelTarget::ZdrConfirmed(ModelId::from("b"));
    let body = select(Some(c), target, history, privacy);
    let re = log.write(d2(), body, "Another device confirms the switch.");
    log.write(h, ack(re, failed("Update lexebot")), "Still refused.");

    let target = ModelTarget::ZdrWarningOff(ModelId::from("b"));
    let body = select(None, target, history, privacy);
    let re = log.write(d1(), body, "No outer chat. The home still answers.");
    log.write(h, ack(re, failed("Update lexebot")), "Refused too.");
    log
}

fn shares() -> Log {
    let mut log = Log::new("shares", "A shared copy and its revocation.", 0x1a);
    let creator = cloud_home();
    let pk = log.cloud(creator);
    let body = home(creator, HomeKind::Cloud, "Cloud", pk, false);
    log.write(d1(), body, "A device adds the creator home.");
    let id = "be".repeat(16).parse::<ShareId>().unwrap();
    let revision = 1;
    let publish = Body::Share(ShareRecord {
        home: creator,
        id: id.clone(),
        key: ShareKey::from_rng(&mut log.rng),
        file_name: "Notes.md".to_owned(),
        published_at: Log::START_AT,
        revision,
        source: None,
    });
    log.write(
        creator,
        publish.clone(),
        "The home shares the encrypted copy.",
    );
    let intent = Some(StopShare {
        id: id.clone(),
        revision,
    });
    let stop = request(creator, None, Request::StopShare { intent });
    let re = log.write(d1(), stop, "A device asks to stop sharing it.");
    let stopped = Body::ShareStopped {
        home: creator,
        id,
        revision,
    };
    log.write(creator, stopped, "The home records the revocation.");
    log.write(
        creator,
        ack(re, Outcome::Done),
        "The home answers the device.",
    );
    log.reject(
        creator,
        publish,
        Rejection::ShareChanged,
        "A stopped ID stays stopped.",
    );
    log
}

fn memory_entries() -> Log {
    let mut log = Log::new(
        "memory-entries",
        "A home's memory as entries: a text's lines entered, each once, and \
         entries added, changed, bumped and removed, by a device and by \
         the home; a text that replaces them; and a change no release \
         knows.",
        0x18,
    );
    let (h, m) = (cloud_home(), machine_home());
    let cloud = log.cloud(h);
    let mac = log.machine(m, 0x2c);
    let old = log.machine(old_home(), 0x3c);
    let entry = |home, op| Body::MemoryEntry { home, op };
    let add = |home, text: &str, of| {
        let text = text.to_owned();
        entry(home, EntryOp::Add { text, of })
    };
    let change = |id, text: &str| {
        let text = text.to_owned();
        entry(h, EntryOp::Change { entry: id, text })
    };
    let bump = |id| entry(h, EntryOp::Bump { entry: id });
    let remove = |id| entry(h, EntryOp::Remove { entry: id });

    let body = home(h, HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    let body = home(m, HomeKind::Machine, "Laptop", mac, false);
    log.write(d1(), body, "And a machine home.");
    let body = home(old_home(), HomeKind::Machine, "Old laptop", old, true);
    log.write(d1(), body, "And a retired one.");

    // A text's lines, entered.
    let text = "Likes tea\n\n  Works on a novel\nAllergic to nuts";
    let text = log.write(
        d1(),
        memory_body(h, text),
        "A device writes the cloud home's memory: three lines, which wait.",
    );
    let line = |line| EntryId::of_line(text, line);
    log.write(
        h,
        add(h, "Works on a novel", Some(line(1))),
        "The home enters the second line: an entry with neither time.",
    );
    log.write(
        d1(),
        add(h, "Likes green tea", Some(line(0))),
        "A device enters the first, with the text its record carries.",
    );
    log.reject(
        h,
        add(h, "Likes tea", Some(line(0))),
        Rejection::NoLine,
        "A line is entered once.",
    );
    let nobodys = RecordRef {
        writer: d2(),
        n: 40,
    };
    log.reject(
        d1(),
        add(h, "Likes tea", Some(EntryId::of_line(nobodys, 0))),
        Rejection::NoLine,
        "And only a line of the home's latest memory record.",
    );
    log.reject(
        h,
        bump(line(2)),
        Rejection::NoEntry,
        "The third line waits still, and is no entry yet.",
    );

    // Entries with their times.
    let cat = log.write(
        h,
        add(h, "Has a cat", None),
        "The home adds an entry, recorded now.",
    );
    let cat = EntryId::of_add(cat);
    let lisbon = log.write(
        d2(),
        add(h, "Trip to Lisbon in May", None),
        "And a device another.",
    );
    let lisbon = EntryId::of_add(lisbon);
    log.write(
        h,
        change(cat, "Has two cats"),
        "The home changes its entry's text: it last came up now, and was \
         recorded when it was.",
    );
    log.write(
        h,
        bump(line(1)),
        "An entered line comes up, which dates that alone.",
    );
    log.edited(
        d1(),
        bump(lisbon),
        |json| json["at"] = json!(Log::START_AT),
        Expect::Applied,
        "A bump written before the entry, as a device with a wrong clock \
         writes it, moves nothing back.",
    );
    log.edited(
        d1(),
        bump(cat),
        |json| {
            let entry = json["body"]["op"]["entry"].take();
            json["body"]["op"] = json!({
                "kind": "unknown_pin",
                "entry": entry,
                "unknown_field": true,
            });
        },
        Expect::Applied,
        "A change of a kind no release knows, which changes nothing.",
    );

    // A removal, which is final.
    log.write(d1(), remove(line(0)), "A device removes an entry.");
    log.reject(
        h,
        change(line(0), "Likes black tea"),
        Rejection::NoEntry,
        "A change of it is rejected,",
    );
    log.reject(
        d1(),
        add(h, "Likes tea", Some(line(0))),
        Rejection::NoLine,
        "and its line can't be entered again.",
    );

    // Whose record it is.
    log.reject(
        m,
        add(h, "Likes coffee", None),
        Rejection::NotItsHome,
        "Another home's is rejected,",
    );
    log.reject(
        d1(),
        add(nobodys_home(), "Likes coffee", None),
        Rejection::UnknownHome,
        "as is one for a home no home record names,",
    );
    log.reject(
        d1(),
        add(old_home(), "Likes coffee", None),
        Rejection::HomeRetired,
        "or for a retired home.",
    );

    // A text replaces the entries.
    let long = "a".repeat(MAX_MEMORY_LEN - 1) + "é, and more";
    let long = log.write(
        d2(),
        add(m, &long, None),
        "An entry of the machine home, which has no text, over the cap: \
         readers cut it at the last character that fits whole.",
    );
    let second = log.write(
        m,
        memory_body(m, "Likes coffee\nHas a dog"),
        "The machine home writes its memory as a text, which replaces its \
         entry.",
    );
    let gone = EntryOp::Bump {
        entry: EntryId::of_add(long),
    };
    log.reject(
        d2(),
        entry(m, gone),
        Rejection::NoEntry,
        "A bump of the entry it replaced is rejected.",
    );
    log.write(
        m,
        add(m, "Has a dog", Some(EntryId::of_line(second, 1))),
        "The home enters a line of the new text.",
    );
    log
}

fn erased_entries() -> Log {
    let mut log = Log::new(
        "erased-entries",
        "A home's memory erased with husks of list 11: a text whose lines \
         were all entered, with the text before it, and the records of \
         entries removed or never made. Husks of a memory's entries that \
         don't hold, and one of a later list.",
        0x19,
    );
    let h = cloud_home();
    let cloud = log.cloud(h);
    let entry = |op| Body::MemoryEntry { home: h, op };
    let add = |text: &str, of| {
        let text = text.to_owned();
        entry(EntryOp::Add { text, of })
    };
    let change = |id, text: &str| {
        let text = text.to_owned();
        entry(EntryOp::Change { entry: id, text })
    };
    let remove = |id| entry(EntryOp::Remove { entry: id });

    let body = home(h, HomeKind::Cloud, "Cloud", cloud, false);
    log.write(d1(), body, "A device adds the cloud home.");
    log.write(
        d1(),
        memory_body(h, "Likes coffee"),
        "A device writes the home's memory,",
    );
    let text = log.write(
        h,
        memory_body(h, "Likes tea\nHas a cat"),
        "and the home writes it again: two lines, which wait.",
    );
    let line = |line| EntryId::of_line(text, line);
    log.write(
        h,
        add("Likes tea", Some(line(0))),
        "The home enters the first line,",
    );
    log.write(
        h,
        add("Has a cat", Some(line(1))),
        "and the second: entries hold all that the text said.",
    );
    log.reject(
        d1(),
        add("Likes black tea", Some(line(0))),
        Rejection::NoLine,
        "A device's `add` of a line entered already is rejected.",
    );
    let trip = log.write(
        d2(),
        add("Trip to Lisbon in May", None),
        "A device adds an entry,",
    );
    let trip = EntryId::of_add(trip);
    log.write(
        h,
        change(trip, "Trip to Lisbon in June"),
        "the home changes it,",
    );
    log.write(d2(), remove(trip), "and the device removes it.");
    log.write(
        d1(),
        remove(line(1)),
        "A device removes the second line's entry.",
    );
    let nobodys = RecordRef {
        writer: d2(),
        n: 40,
    };
    let nobodys = EntryId::of_add(nobodys);
    log.reject(
        d1(),
        change(nobodys, "Likes green tea"),
        Rejection::NoEntry,
        "A change of no entry is rejected.",
    );

    let owed = log.model.owed();
    assert_eq!(owed.seqs().len(), 6);
    log.erase(
        &owed,
        11,
        "A device erases what these left: both texts, as entries hold all \
         that the later said; the second line's `add`, and the `add` and \
         the change of the entry removed; and the change of no entry. The \
         first line's entry stays, and with it the rejected `add` that \
         named its line.",
    );

    // Husks that don't hold, and one of a later list that does.
    let husk = |v, seq, was: Body| Body::Purged {
        v,
        seq,
        hash: [0x5a; 32],
        was: Box::new(was),
    };
    let body = husk(10, log.next_seq(), add("", None));
    log.append(
        d1(),
        d1(),
        body,
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "A husk of list 10 that stands for a memory's entry is dropped, as \
         the readers of that list drop it,",
    );
    let body = husk(11, log.next_seq(), add("Likes tea", None));
    log.append(
        d1(),
        d1(),
        body,
        |_| (),
        Expect::Dropped(DropCause::Signature),
        "as is one of list 11 that holds a text,",
    );
    let unknown = |json: &mut Value| {
        json["body"]["was"]["op"] = json!({ "kind": "unknown_pin" });
    };
    let body = husk(11, log.next_seq(), remove(line(0)));
    log.edited(
        d1(),
        body,
        unknown,
        Expect::Dropped(DropCause::Signature),
        "and one of list 11 of a change no release knows.",
    );
    // Of the last list there can be, so that it stays a later one to every
    // release.
    let body = husk(u8::MAX, log.next_seq(), remove(line(0)));
    log.edited(
        d1(),
        body,
        unknown,
        Expect::Applied,
        "One of a later list may: it reads as the change it stands for, \
         which changes nothing.",
    );

    // The memory goes on from its husks.
    log.write(
        h,
        change(line(0), "Likes green tea"),
        "The home changes the entry left, a line of the erased text.",
    );
    log.reject(
        d1(),
        add("Likes tea", Some(line(0))),
        Rejection::NoLine,
        "The text's husk keeps its lines' numbers: one entered is not \
         entered again.",
    );
    log
}

fn d1() -> WriterId {
    device(0xd1)
}

fn d2() -> WriterId {
    device(0xd2)
}

fn cloud_home() -> HomeId {
    HomeId::from_array([0xc1; 16])
}

fn machine_home() -> HomeId {
    HomeId::from_array([0xc2; 16])
}

fn old_home() -> HomeId {
    HomeId::from_array([0xc3; 16])
}

/// A home that no home record names.
fn nobodys_home() -> HomeId {
    HomeId::from_array([0xc9; 16])
}

fn device(byte: u8) -> WriterId {
    WriterId::from_array([byte; 16])
}

/// A device's own key, whose seed is all `byte`.
fn device_key(byte: u8) -> ed25519::KeyPair {
    ed25519::KeyPair::from_seed(&[byte; 32])
}

fn chat_id(byte: u8) -> ChatId {
    ChatId::from_array([byte; 16])
}

fn node_id(byte: u8) -> NodeId {
    NodeId::from_array([byte; 16])
}

fn routine_id(byte: u8) -> RoutineId {
    RoutineId::from_array([byte; 16])
}

fn connection_id(byte: u8) -> ConnectionId {
    ConnectionId::from_array([byte; 16])
}

fn connector_id(byte: u8) -> ConnectorId {
    ConnectorId::from_array([byte; 16])
}

// --- Bodies --- //

/// A v1 record of epoch 0, as a test writes one by hand.
fn log_record(writer: WriterId, n: u64, body: Body) -> Record {
    Record {
        v: Record::VERSION,
        epoch: 0,
        writer,
        n,
        at: Log::START_AT,
        body,
        device: None,
    }
}

fn home(
    home: HomeId,
    kind: HomeKind,
    name: &str,
    pk: ed25519::PublicKey,
    retired: bool,
) -> Body {
    Body::Home(Home {
        home,
        home_kind: kind.into(),
        name: name.to_owned(),
        pk,
        retired,
        rest: Map::new(),
    })
}

fn settings(
    model: Option<&str>,
    mode: Mode,
    unattended: bool,
    per_day_sat: Option<u64>,
) -> Body {
    Body::Settings(Settings {
        model: model.map(ModelId::from),
        model_fixed: false,
        effort: None,
        effort_fixed: false,
        mode: mode.into(),
        send: Default::default(),
        unattended,
        wallet_budget: per_day_sat
            .map(|per_day_sat| WalletBudget { per_day_sat }.into()),
        memory: true,
        rest: Map::new(),
    })
}

fn memory_body(home: HomeId, text: &str) -> Body {
    Body::Memory(Memory {
        home,
        text: text.to_owned(),
        rest: Map::new(),
    })
}

fn about_body(name: Option<&str>, tz: Option<&str>) -> Body {
    Body::About(About {
        name: name.map(str::to_owned),
        tz: tz.map(str::to_owned),
        rest: Map::new(),
    })
}

fn prompt() -> Body {
    Body::Prompt(Prompt {
        system: "You are the user's agent.".to_owned(),
        tools: vec![json!({ "name": "pay", "description": "Pays an invoice" })],
    })
}

fn request(home: HomeId, chat: Option<ChatId>, request: Request) -> Body {
    Body::Request {
        home,
        chat,
        request,
        run: None,
        trial: None,
    }
}

/// A home's request, to run `routine`'s occurrence `at`.
fn run(
    home: HomeId,
    chat: Option<ChatId>,
    request: Request,
    routine: RoutineId,
    at: u64,
) -> Body {
    Body::Request {
        home,
        chat,
        request,
        run: Some(RoutineRun { routine, at }),
        trial: None,
    }
}

/// A home's request, to try `routine` by hand.
fn trial(
    home: HomeId,
    chat: Option<ChatId>,
    request: Request,
    routine: RoutineId,
) -> Body {
    Body::Request {
        home,
        chat,
        request,
        run: None,
        trial: Some(routine),
    }
}

fn new_chat(chat: ChatId, text: &str) -> Request {
    Request::NewChat {
        chat,
        text: text.to_owned(),
        attachments: vec![],
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    }
}

fn send(text: &str) -> Request {
    Request::Send {
        text: text.to_owned(),
        attachments: vec![],
        tz: None,
        after_stop: None,
        continues: false,
    }
}

fn chat(
    chat: ChatId,
    home: HomeId,
    title: &str,
    model: Option<&str>,
    re: Option<RecordRef>,
) -> Body {
    Body::Chat {
        chat,
        home,
        title: title.to_owned(),
        model: model.map(ModelId::from),
        effort: None,
        level: None,
        re,
    }
}

fn head(chat: ChatId, head: Option<NodeId>, re: Option<RecordRef>) -> Body {
    Body::Head { chat, head, re }
}

fn ack(re: RecordRef, outcome: Outcome) -> Body {
    Body::Ack {
        re,
        outcome,
        cut: false,
    }
}

fn failed(message: &str) -> Outcome {
    Outcome::Failed {
        message: message.to_owned(),
    }
}

fn routine(
    id: RoutineId,
    home: HomeId,
    schedule: Schedule,
    prompt: &str,
    chat: Option<ChatId>,
    enabled: bool,
) -> Routine {
    Routine {
        id,
        home,
        schedule: schedule.into(),
        prompt: prompt.to_owned(),
        name: None,
        chat,
        own_chat: None,
        enabled,
        auto: true,
        deleted: false,
        rest: Map::new(),
    }
}

fn secret(
    home: HomeId,
    name: &str,
    uses: &[SecretUse],
    sites: &[&str],
) -> Body {
    Body::Secret(UserSecret {
        home,
        name: name.to_owned(),
        uses: uses.to_vec(),
        sites: sites.iter().map(|site| site.to_string()).collect(),
    })
}

fn connection(connection: Connection, re: Option<RecordRef>) -> Body {
    Body::Connection { connection, re }
}

/// A connection of `home`'s to the user's mail at Google.
fn google(id: ConnectionId, home: HomeId) -> Connection {
    Connection {
        id,
        home,
        provider: ConnectionProvider::Google,
        address: "max@example.com".to_owned(),
        grants: vec![Grant::Mail],
        state: ConnectionState::Connected,
    }
}

fn connector(connector: Connector, re: Option<RecordRef>) -> Body {
    Body::Connector { connector, re }
}

/// A connector of `home`'s to HEY, a listed service, with two tools.
fn hey(id: ConnectorId, home: HomeId) -> Connector {
    Connector {
        id,
        home,
        server: "https://mcp.hey.com/mcp".to_owned(),
        name: "HEY".to_owned(),
        listed: Some("hey".to_owned()),
        tools: vec![
            tool("list_todos", Some("List to-dos"), true, 0x31),
            tool("create_todo", Some("Create a to-do"), false, 0x32),
        ],
        state: ConnectorState::Connected,
        rest: Map::new(),
    }
}

/// A connector's tool whose hash is all `byte`.
fn tool(
    name: &str,
    title: Option<&str>,
    read_only: bool,
    byte: u8,
) -> ConnectorTool {
    ConnectorTool {
        name: name.to_owned(),
        title: title.map(str::to_owned),
        read_only,
        hash: [byte; 32],
        always_asks: None,
        sends: None,
    }
}

/// A device's allowance of `connector`'s `tools`, each by its name and the
/// byte its hash is all of.
fn allow(home: HomeId, connector: ConnectorId, tools: &[(&str, u8)]) -> Body {
    let tools = tools.iter().map(|(name, byte)| AllowedTool {
        name: (*name).to_owned(),
        hash: [*byte; 32],
    });
    Body::ToolAllow(ToolAllow {
        home,
        connector,
        tools: tools.collect(),
        rest: Map::new(),
    })
}

/// A key host whose certificate's key is all `byte`, in a VM if `in_vm`.
fn key_host(byte: u8, in_vm: bool) -> KeyHost {
    let mut cert_key = vec![byte; 65];
    cert_key[0] = 0x04;
    KeyHost {
        cert_key,
        vm: in_vm.then(|| Sha256Digest::new([byte; 32])),
    }
}

/// What `key_host` holds: a deposit if `held`, else nothing.
fn deposit(key_host: KeyHost, held: bool) -> Body {
    let held = held.then(|| HeldDeposit {
        instance_id: InstanceId::from_array([0xe1; 16]),
        data_disk_id: DataDiskId::from_array([0xe2; 16]),
        config_digest: Sha256Digest::new([0xe3; 32]),
        config_version: 2,
        deposited_at_secs: Log::START_AT / 1000,
        expires_at_secs: Log::START_AT / 1000 + 86_400,
    });
    Body::Deposit(Deposit { key_host, held })
}

fn blob(byte: u8, name: &str) -> BlobRef {
    BlobRef {
        hash: BlobHash::from_array([byte; 32]),
        name: Some(name.to_owned()),
        media_type: "application/octet-stream".to_owned(),
        size: 1234,
        rest: Map::new(),
    }
}

// --- Payloads --- //

fn user(
    text: &str,
    attachments: Vec<BlobRef>,
    author: WriterId,
    from: Option<RecordRef>,
) -> Payload {
    Payload::User {
        text: text.to_owned(),
        attachments,
        author,
        from,
        tz: None,
    }
}

fn assistant(text: &str) -> Payload {
    Payload::Assistant {
        text: text.to_owned(),
        reasoning: Some("The user asked.".to_owned()),
        model: ModelId::from("glm-5.3"),
        usage: Some(Usage {
            input_tokens: 1000,
            output_tokens: 100,
            cached_tokens: 500,
        }),
    }
}

fn tool_call(
    call: &str,
    gate: Option<Gate>,
    reason: Option<GateReason>,
) -> Payload {
    Payload::ToolCall {
        call: call.to_owned(),
        name: "pay".to_owned(),
        input: r#"{"invoice":"lnbc1"}"#.to_owned(),
        gate,
        reason,
        preview: None,
    }
}
