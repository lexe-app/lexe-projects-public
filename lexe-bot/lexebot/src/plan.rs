//! What a chat's lane does next, decided from the log alone, so that a home
//! that restarts anywhere picks up where it left off.
//!
//! A chat's requests are taken in the log's order. Its first unanswered
//! turn request opens a turn, which lasts until the harness ends it. Then
//! the home acks every request that joined the turn.
//!
//! - Before the turn runs, the home writes what the request asks for: the chat,
//!   the step back of an edit or a regeneration, the user node. A chat keeps
//!   the model it last used, so a chat that names none first records the model
//!   its turn runs on.
//! - A chat's record names the effort it was asked for, whatever its model
//!   takes, and each record after copies it. A turn runs at the effort if its
//!   own model takes it, else at the model's default ([`Rules::turn_effort`]).
//! - A chat's level is recorded by where its first turn goes
//!   ([`Rules::authorize`]): in the chat's first record, or, for a chat made
//!   without a turn or from before levels, in the record its next turn writes
//!   first. Each record after copies the level, which on a person's own
//!   computer is the one its own records name ([`HomeLog::level`]). A turn that
//!   would go less privately than the level is refused, as is a `set_model` to
//!   a model that would.
//! - A `send` that follows it, before any other request that waits for the
//!   turn's end, joins it as a steer, if the harness takes it before the turn
//!   ends. Other turn requests wait for their own turn. A turn goes in its
//!   opener's mode, attended or not as its opener is, so each routine's run or
//!   try waits for a turn of its own, which takes no `send`.
//! - A turn at a gated call waits for an `approve` of it, which continues it,
//!   or a `send` that joins it, which it takes after finishing the call as not
//!   approved, whichever comes first, and before any request that would move
//!   the head. Any other `approve` is refused.
//! - The home never writes a message under a call without a result. It hands
//!   the message to the harness as a steer, which closes the call first.
//! - `rename`, `set_model` and `set_effort` are answered at once, even while a
//!   turn runs, as is a request of a kind the home doesn't know, which it
//!   refuses. A turn's model and effort are settled together each time it is
//!   planned, at its start and again when it goes on after an approval, and a
//!   running turn keeps both in between.
//! - A request that moves the head, a `set_head`, an `edit` or a `regenerate`,
//!   stops the open turn before it, as the user's stop does, and goes once the
//!   turn ends. The first such request cuts the turn off: nothing written after
//!   it reaches the turn, neither a steer nor an approval.
//! - A `send` written while its device held the user's stop of the chat's turns
//!   names the request the stop named. While that request is open, the `send`
//!   is word of the stop, which a home that restarts reads again: it stops each
//!   turn at or before that request, running or begun, and cuts them off as a
//!   move of the head does. Once the request ends, the `send` is a plain one.
//! - A message of more files than one may carry is refused at once too, so that
//!   the home neither places its files nor names them to the model.
//! - A user node keeps a time zone: for a message a person sends, the one the
//!   user set about themselves, else its request's; for a routine's run or try,
//!   its request's, else the user's. So the harness and the tools that read the
//!   user's zone follow the user's setting without knowing of it.

use std::collections::{BTreeMap, BTreeSet};

use jiff::tz::TimeZone;
use lexe_bot_agent::harness::{Approval, RunOf, Steer, Turn};
use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::{ChatId, Effort, HomeId, ModelId, NodeId},
    log::{
        self, Body, Gate, MAX_ATTACHMENTS, MAX_ZONE_LEN, Node, Outcome,
        Payload, Prompt, RecordRef, Request, Routine, RoutineChat, SameChat,
        model::{Chat, Model, PendingRequest},
    },
    text,
};
use lexe_crypto::{ed25519, rng::Crng};

use crate::{
    about, agent_memory, bots, connectors, first_chat,
    folders::Folders,
    home::Home,
    log::{HeadMove, HomeLog},
    outside::Refused,
    replaced,
    start::Place,
    tap::Tap,
    time, title, user_secrets,
};

/// What a chat's lane may need besides the model.
pub struct Rules<'a> {
    pub home: HomeId,
    /// Whether the home is the cloud home, and not a person's own computer.
    pub cloud: bool,
    /// The account key, which signs signed approvals.
    pub account_pk: &'a ed25519::PublicKey,
    /// The provider's models, which a chat may choose, with the efforts each
    /// takes, and its default.
    pub tap: &'a Tap,
    /// What the home says to refuse a request of a kind it doesn't know.
    pub too_old: &'static str,
    /// A machine home's shared folders.
    pub folders: Option<&'a Folders>,
    /// The home's log, which gives the memory that a new chat starts with
    /// and each chat's level, as the home trusts them.
    pub log: &'a HomeLog,
    /// Whether the agent has a computer, which a cloud home on the free
    /// plan may lack.
    pub has_computer: bool,
}

impl<'a> Rules<'a> {
    pub fn of(home: &'a Home) -> Self {
        Self {
            home: home.id(),
            cloud: matches!(home.place, Place::Cloud { .. }),
            account_pk: &home.config.account_pk,
            tap: &home.tap,
            too_old: home.too_old(),
            folders: home.folders.as_deref(),
            log: &home.log,
            has_computer: home.place.has_computer(),
        }
    }

    /// The sections that end the system prompt of each request of a turn
    /// in `chat` from `path`, read once as the turn starts: on a cloud home
    /// `<connectors>` and `<secrets>`, on a machine home `<folders>`, in a
    /// bot `<bot>`, and `<replaced>` where the chat's nodes off `path` hold
    /// tool calls.
    pub fn sections(
        &self,
        model: &Model,
        chat: ChatId,
        path: &[Node],
    ) -> Vec<(String, String)> {
        let mut sections = connectors::sections(model, &self.home);
        sections.extend(user_secrets::sections(
            model,
            &self.home,
            self.has_computer,
        ));
        let folders = self.folders.map(|folders| folders.section());
        sections.extend(folders.map(|section| ("folders".to_owned(), section)));
        let bot = bots::section(model, chat);
        sections.extend(bot.map(|section| ("bot".to_owned(), section)));
        let replaced = replaced::section(model, chat, path);
        sections
            .extend(replaced.map(|section| ("replaced".to_owned(), section)));
        sections
    }

    /// Defaults apply only to a chat without a choice. A missing model
    /// must never send a chat to a different one.
    pub fn turn_model(
        &self,
        model: &Model,
        chosen: Option<&ModelId>,
    ) -> ModelId {
        chosen
            .or_else(|| model.settings()?.model.as_ref())
            .unwrap_or_else(|| self.tap.default_model())
            .clone()
    }

    /// The model that a new chat starts on, and its level. Only a chat whose
    /// request names an outside model and is `confirmed` starts on one.
    pub fn new_chat_model(
        &self,
        model: &Model,
        wanted: Option<&ModelId>,
        confirmed: bool,
    ) -> Result<(ModelId, PrivacyLevel), &'static str> {
        const UNCONFIRMED: &str = "Confirm that this chat may go outside a \
                                   TEE, then send it again.";

        let chosen = self.turn_model(model, wanted);
        if !self.tap.is_outside(&chosen) {
            let level = self.tap.authorize(&chosen)?;
            return Ok((chosen, level));
        }

        if wanted.is_none() {
            let default = self.tap.default_model();
            if self.tap.is_outside(default) {
                return Err(Refused::NOT_OFFERED);
            }
            return Ok((default.clone(), self.tap.authorize(default)?));
        }
        let level = self.tap.authorize(&chosen)?;
        // A locked account's refusal says so, and comes later.
        if !confirmed && self.tap.check_lock(model, level).is_ok() {
            return Err(UNCONFIRMED);
        }
        Ok((chosen, level))
    }

    /// The route must be allowed in its own right and for this history. A
    /// cloud home's chat without a level went only to enclaves.
    pub fn authorize(
        &self,
        chat: &Chat,
        model: &ModelId,
    ) -> Result<PrivacyLevel, &'static str> {
        let level = self.tap.authorize(model)?;
        let prior = self.log.level(chat);
        let prior = prior.or(self.cloud.then_some(PrivacyLevel::Tee));
        if prior.is_none_or(|prior| level <= prior) {
            return Ok(level);
        }
        Err(match self.cloud {
            true =>
                "This chat has stayed in TEEs. To go on outside a TEE, choose \
                 the model for this chat again, or start a new chat.",
            false =>
                "This chat stays in the enclaves, and this computer's model \
                 is no longer checked. Start a new chat to go on.",
        })
    }

    pub fn prompt(
        &self,
        model: &Model,
        chosen: &ModelId,
        path: &[Node],
        base: &Prompt,
    ) -> Prompt {
        let prompt = about::prompt(model, base);
        if self.tap.allows_memory(model, chosen) {
            agent_memory::prompt(
                model,
                &self.log.memory(model),
                opening_zone(path),
                &prompt,
            )
        } else {
            prompt
        }
    }

    /// The effort a turn on `turn_model` runs at: `chat_effort`, if the
    /// model takes it, else none, the model's default.
    pub fn turn_effort(
        &self,
        turn_model: &ModelId,
        chat_effort: Option<&Effort>,
    ) -> Option<Effort> {
        let takes = self.tap.efforts(turn_model);
        chat_effort.filter(|asked| takes.contains(asked)).cloned()
    }
}

/// A lane's next step.
#[derive(Debug, PartialEq)]
pub enum Plan {
    /// Nothing is pending.
    Done,
    /// Nothing to do until the log changes. `suspended` is the open turn's
    /// request, if it waits for an approval, which a stop ends.
    Wait { suspended: Option<RecordRef> },
    /// End as stopped the open turn of this request, which waits for an
    /// approval and is stopped from behind ([`stopped_behind`]).
    Stop(RecordRef),
    /// Records that answer requests.
    Answer(Answers),
    /// Check and answer a selection in the idle chat lane.
    SelectModel(RecordRef),
    /// Run the open turn, after its preparation.
    Turn(Box<TurnPlan>),
}

/// Records that answer requests, and how each request ended.
#[derive(Debug, Default, PartialEq)]
pub struct Answers {
    pub bodies: Vec<Body>,
    pub answered: Vec<(RecordRef, Outcome)>,
}

/// The open turn, ready to run.
#[derive(Debug, PartialEq)]
pub struct TurnPlan {
    /// The turn request that opened it.
    pub opener: PendingRequest,
    /// The model it runs on, which the level's guard checked.
    pub model: ModelId,
    /// The effort it runs at, which the model takes.
    pub effort: Option<Effort>,
    /// To write first: the chat or its model, a step back, the opener's
    /// user node.
    pub prepare: Vec<Body>,
    /// The `approve` that continues it at its gated call.
    pub approval: Option<(RecordRef, Approval)>,
    /// The `send`s it takes as it goes.
    pub steers: Vec<(RecordRef, Steer)>,
}

impl Plan {
    /// The requests the step answers or works on, which a refusal of its
    /// records answers instead.
    pub fn requests(&self) -> Vec<RecordRef> {
        match self {
            Self::Done => Vec::new(),
            Self::Wait { suspended } => suspended.iter().copied().collect(),
            Self::Stop(opener) => vec![*opener],
            Self::Answer(answers) => answers.requests().collect(),
            Self::SelectModel(re) => vec![*re],
            Self::Turn(turn) => vec![turn.opener.re],
        }
    }
}

impl TurnPlan {
    /// The turn [`Home::turn`] reads once the log has applied `prepare` and
    /// holds `prompt` as the home's, worked out from `model` before either.
    /// A new chat starts from `prompt` with the home's memory now.
    pub fn turn(
        &self,
        model: &Model,
        rules: &Rules<'_>,
        chat: ChatId,
        prompt: &Prompt,
    ) -> Turn {
        let mut head = model.chat(&chat).and_then(|chat| chat.head);
        let mut written = BTreeMap::new();
        for body in &self.prepare {
            match body {
                Body::Head {
                    chat: of, head: to, ..
                } if *of == chat => head = *to,
                Body::Node(node) if node.chat == chat => {
                    head = Some(node.id);
                    written.insert(node.id, node);
                }
                _ => (),
            }
        }

        // Up from the head, through the nodes written and those logged.
        let mut path = Vec::new();
        while let Some(node) = head.and_then(|id| {
            let logged = || model.node(&id).map(|entry| &entry.node);
            written.get(&id).copied().or_else(logged)
        }) {
            path.push(node.clone());
            head = node.parent;
        }
        path.reverse();

        let runs = runs(model, &path);
        let sections = rules.sections(model, chat, &path);
        let prompt = rules.prompt(model, &self.model, &path, prompt);
        Turn {
            chat,
            path,
            runs,
            prompt: first_chat::prompt(
                model,
                Some(&self.opener),
                rules.has_computer,
                prompt,
            ),
            model: self.model.clone(),
            effort: self.effort.clone(),
            mode: Home::turn_mode(model, Some(&self.opener)),
            unattended: Home::unattended(Some(&self.opener)),
            sections,
        }
    }
}

/// The effort a new chat's record names, whether or not the chat's model
/// takes it. If its request `named` its effort outright, that is what it
/// `asked` for, where `None` is the model's default; otherwise it is what it
/// `asked` for, else the account's setting.
pub fn first_effort(
    model: &Model,
    asked: Option<&Effort>,
    named: bool,
) -> Option<Effort> {
    if named {
        return asked.cloned();
    }
    let setting = || model.settings()?.effort.as_ref();
    asked.or_else(setting).cloned()
}

/// The routine of each message of `path` that a routine's run or try sent:
/// [`Turn::runs`].
pub fn runs(model: &Model, path: &[Node]) -> BTreeMap<NodeId, RunOf> {
    path.iter()
        .filter_map(|node| {
            let Payload::User {
                from: Some(from), ..
            } = &node.payload
            else {
                return None;
            };
            let routine = model.run_of(from)?;
            let run_of = match model.routine(&routine) {
                Some(routine) => RunOf::Routine {
                    name: routine.name.clone(),
                },
                None => RunOf::Deleted,
            };
            Some((node.id, run_of))
        })
        .collect()
}

impl Answers {
    /// `bodies`, which answer request `re`.
    pub fn done(re: RecordRef, bodies: Vec<Body>) -> Self {
        Self {
            bodies,
            answered: vec![(re, Outcome::Done)],
        }
    }

    /// Refuses `requests` with acks that failed, saying why.
    pub fn refused(
        requests: impl IntoIterator<Item = RecordRef>,
        why: &str,
    ) -> Self {
        Self::refused_each(requests.into_iter().map(|re| (re, why)))
    }

    /// Refuses each of `requests`, given with why, as [`Self::refused`]
    /// does.
    pub fn refused_each<'a>(
        requests: impl IntoIterator<Item = (RecordRef, &'a str)>,
    ) -> Self {
        let (bodies, answered) = requests
            .into_iter()
            .map(|(re, why)| {
                let outcome = Outcome::Failed {
                    message: why.to_owned(),
                };
                let body = Body::Ack {
                    re,
                    outcome: outcome.clone(),
                    cut: false,
                };
                (body, (re, outcome))
            })
            .unzip();
        Self { bodies, answered }
    }

    /// The requests these answer.
    pub fn requests(&self) -> impl Iterator<Item = RecordRef> + '_ {
        self.answered.iter().map(|(re, _)| *re)
    }
}

/// Whether a request is taken now, or waits.
enum Step {
    Now(Plan),
    Wait,
}

/// `chat`'s lane's next step, given its latest head move. Draws node ids
/// from `rng`.
pub fn plan(
    model: &Model,
    rules: &Rules<'_>,
    chat: ChatId,
    moved: Option<HeadMove>,
    rng: &mut impl Crng,
) -> Plan {
    let pending = model
        .pending(&rules.home)
        .filter(|pending| pending.chat == Some(chat))
        .collect::<Vec<_>>();
    if pending.is_empty() {
        return Plan::Done;
    }
    let opener = pending.iter().copied().find(|p| p.request.is_turn());
    let existing = model.chat(&chat);
    let head = existing.and_then(|chat| chat.head);
    let suspended = opener.filter(|opener| {
        helpers::awaited(model, head).is_some()
            && helpers::started(model, opener, head, moved)
    });

    let all = &pending;
    for pending in all {
        let after_opener =
            opener.is_some_and(|opener| pending.seq > opener.seq);
        // A request about a chat that doesn't exist, and that no request
        // before it creates, is refused.
        let created_first = all.iter().any(|earlier| {
            earlier.seq < pending.seq
                && matches!(
                    earlier.request,
                    Request::NewChat { .. } | Request::Fork { .. }
                )
        });
        let no_chat = existing.is_none()
            && !created_first
            && !matches!(
                pending.request,
                Request::NewChat { .. } | Request::Fork { .. }
            );
        if no_chat {
            return helpers::refuse(pending, "That chat doesn't exist");
        }
        if let Some(refused) = helpers::too_many_files(pending) {
            return Plan::Answer(refused);
        }
        let step = match &pending.request {
            Request::SelectModel { .. } if rules.log.accepts_choices() =>
                Step::Now(Plan::SelectModel(pending.re)),
            Request::Rename { .. }
            | Request::SetModel { .. }
            | Request::SetBot { .. }
            | Request::SetEffort { .. }
            | Request::SelectModel { .. }
            | Request::StopShare { .. }
            | Request::Unknown =>
                match helpers::change(model, rules, pending) {
                    Some(answers) => Step::Now(Plan::Answer(answers)),
                    None => Step::Wait,
                },
            Request::SetHead { .. } if after_opener => Step::Wait,
            Request::SetHead { head: to, .. } => match (existing, to) {
                (None, _) => Step::Now(helpers::refuse(
                    pending,
                    "That chat doesn't exist",
                )),
                (_, Some(to)) if !helpers::on_tree(model, &chat, to) =>
                    Step::Now(helpers::refuse(
                        pending,
                        "That message isn't in this chat",
                    )),
                (Some(_), to) => {
                    let body = Body::Head {
                        chat,
                        head: *to,
                        re: Some(pending.re),
                    };
                    Step::Now(helpers::answer(pending.re, vec![body]))
                }
            },
            Request::Fork {
                from_chat,
                head: start,
                ..
            } => Step::Now(helpers::fork(
                model, rules, chat, pending, from_chat, start,
            )),
            // The open turn's step took any approval it waits for.
            Request::Approve { .. } => Step::Now(helpers::refuse(
                pending,
                "Nothing waits for this approval",
            )),
            // A `run_routine` is about no chat, but readers route a kind
            // added after v1 by the chat its record names.
            Request::RunRoutine { .. } => Step::Now(helpers::refuse(
                pending,
                "Not a request about a chat",
            )),
            request if request.is_turn() => match opener {
                Some(opener) if opener.re == pending.re =>
                    turn(model, rules, chat, opener, all, moved, rng),
                _ => Step::Wait,
            },
            _ => Step::Wait,
        };
        if let Step::Now(plan) = step {
            return plan;
        }
    }
    match suspended {
        Some(opener) if stopped_behind(model, opener) => Plan::Stop(opener.re),
        _ => Plan::Wait {
            suspended: suspended.map(|opener| opener.re),
        },
    }
}

/// Whether the log holds behind `opener`, the request of the chat's open
/// turn, what stops the turn: a move of the chat's head
/// ([`head_move_behind`]), or a `send` that is word of the user's stop
/// ([`Model::stopped_by_send`]).
pub fn stopped_behind(model: &Model, opener: &PendingRequest) -> bool {
    head_move_behind(model, opener) || model.stopped_by_send(opener)
}

/// Whether a request that moves the chat's head waits behind `opener`, the
/// request of the chat's open turn. The turn stops for it, as at the user's
/// stop, and the move goes once the turn ends.
pub fn head_move_behind(model: &Model, opener: &PendingRequest) -> bool {
    model.pending(&opener.home).any(|pending| {
        pending.request.moves_head()
            && pending.chat == opener.chat
            && pending.seq > opener.seq
    })
}

/// `tz`, a request's or the user's setting's time zone, if the home takes
/// it: an IANA name `jiff` knows, of at most [`MAX_ZONE_LEN`] bytes. It is
/// a device's or an agent's text, so it is never part of a path, a command
/// or a log line.
pub fn zone(tz: Option<&str>) -> Option<String> {
    let tz = tz.filter(|tz| tz.len() <= MAX_ZONE_LEN)?;
    TimeZone::get(tz).is_ok().then(|| tz.to_owned())
}

/// The time zone of the first message of the chat whose path is `path`, as
/// its node holds it: the one its home took ([`zone`]) as it wrote the
/// node. A fork's is that of the chat it forked.
pub fn opening_zone(path: &[Node]) -> Option<&str> {
    path.iter().find_map(|node| match &node.payload {
        Payload::User { tz, .. } => Some(tz.as_deref()),
        _ => None,
    })?
}

/// The answer to `chat`'s first request that a running turn doesn't hold
/// up: a `rename`, a `set_model`, a `set_effort`, a `set_bot` or one of a
/// kind the home doesn't know; or a message of more files than one may
/// carry, which it refuses.
pub fn change(
    model: &Model,
    rules: &Rules<'_>,
    chat: ChatId,
) -> Option<Answers> {
    model
        .pending(&rules.home)
        .filter(|pending| pending.chat == Some(chat))
        .find_map(|pending| {
            helpers::too_many_files(pending)
                .or_else(|| helpers::change(model, rules, pending))
        })
}

/// Whether `chat`'s open turn can go on without the user: it waits at no
/// gate, or what its gate waits for has come, an `approve` or a message
/// that moves it on, or the log stops it from behind ([`stopped_behind`]).
pub fn goes_on(model: &Model, chat: &ChatId) -> bool {
    let Some(opener) = model.open_turn(chat).next() else {
        return false;
    };
    let head = model.chat(chat).and_then(|chat| chat.head);
    if helpers::awaited(model, head).is_none() || stopped_behind(model, opener)
    {
        return true;
    }
    let approve = model.pending(&opener.home).any(|pending| {
        matches!(pending.request, Request::Approve { .. })
            && pending.chat == Some(*chat)
    });
    approve || joining(model, *chat, opener).any(|p| p.user_node.is_none())
}

/// The steers of `opener`'s turn: the `send`s that may join it
/// ([`joining`]) whose user nodes aren't written, which aren't `taken`
/// already, and which [`change`] doesn't refuse for their files.
pub fn steers(
    model: &Model,
    chat: ChatId,
    opener: &PendingRequest,
    taken: &BTreeSet<RecordRef>,
    rng: &mut impl Crng,
) -> Vec<(RecordRef, Steer)> {
    let mut steers = Vec::new();
    for pending in joining(model, chat, opener) {
        let Request::Send {
            text,
            attachments,
            tz,
            ..
        } = &pending.request
        else {
            continue;
        };
        if pending.user_node.is_some()
            || taken.contains(&pending.re)
            || attachments.len() > MAX_ATTACHMENTS
        {
            continue;
        }
        let steer = Steer {
            node: NodeId::from_rng(rng),
            text: text.clone(),
            attachments: attachments.clone(),
            author: pending.re.writer,
            from: Some(pending.re),
            tz: helpers::message_zone(model, pending, tz.as_deref()),
        };
        steers.push((pending.re, steer));
    }
    steers
}

/// The `send`s after `opener` in `chat` that may join its turn: those
/// before any request that waits for the turn to end. A `rename`, a
/// `set_model`, a `set_effort`, a `set_bot` and a request of a kind the home
/// doesn't know wait for no turn. An `approve` waits, so that it opens its
/// gate before the sends after it reach the turn, as the log orders them. A
/// turn goes in its opener's mode, attended or not as its opener is, so a
/// routine's run or try waits for a turn of its own, which takes no `send`.
/// A `send` that is word of a stop of the turn waits too.
fn joining<'a>(
    model: &'a Model,
    chat: ChatId,
    opener: &'a PendingRequest,
) -> impl Iterator<Item = &'a PendingRequest> {
    let persons_turn = opener.routine().is_none();
    model
        .pending(&opener.home)
        .filter(move |pending| {
            pending.chat == Some(chat) && pending.seq > opener.seq
        })
        .filter(|pending| {
            !matches!(
                pending.request,
                Request::Rename { .. }
                    | Request::SetModel { .. }
                    | Request::SetBot { .. }
                    | Request::SetEffort { .. }
                    | Request::SelectModel { .. }
                    | Request::StopShare { .. }
                    | Request::Unknown
            )
        })
        .take_while(move |pending| {
            let send = matches!(pending.request, Request::Send { .. });
            let stops = model.stops_turn(pending, opener);
            persons_turn && send && pending.routine().is_none() && !stops
        })
}

/// The requests a turn of `chat` that ends now with `outcome` answers: the
/// one that opened it, and those whose user nodes it wrote. A turn done
/// without its opener's message, which it was handed to take, leaves the
/// opener for a turn of its own.
pub fn joined(
    model: &Model,
    chat: &ChatId,
    outcome: &Outcome,
) -> Vec<RecordRef> {
    // A regeneration has no message, so only the turn it opens takes it.
    let opener_taken = |opener: &PendingRequest| {
        matches!(opener.request, Request::Regenerate { .. })
            || *outcome != Outcome::Done
    };
    model
        .open_turn(chat)
        .enumerate()
        .filter(|(i, pending)| {
            pending.user_node.is_some() || (*i == 0 && opener_taken(pending))
        })
        .map(|(_, pending)| pending.re)
        .collect()
}

/// The open turn's step: its preparation, or its run, or a wait for an
/// approval.
fn turn(
    model: &Model,
    rules: &Rules<'_>,
    chat: ChatId,
    opener: &PendingRequest,
    pending: &[&PendingRequest],
    moved: Option<HeadMove>,
    rng: &mut impl Crng,
) -> Step {
    let head = model.chat(&chat).and_then(|chat| chat.head);
    let (mut prepare, message) =
        match prepare(model, chat, opener, head, moved, rng) {
            Ok(prepared) => prepared,
            Err(why) => return Step::Now(helpers::refuse(opener, why)),
        };
    // A resumed turn takes the chat's current choice, even when the
    // opener was a new chat. Record the exact model we checked.
    let (turn_model, effort, mut record, level) = if let Some(found) =
        model.chat(&chat)
    {
        let chosen = rules.turn_model(model, found.model.as_ref());
        let level = match rules.authorize(found, &chosen) {
            Ok(level) => level,
            Err(why) => return Step::Now(helpers::refuse(opener, why)),
        };
        let record = helpers::keep_model(rules, found, &chosen, level);
        (chosen, found.effort.clone(), record, level)
    } else {
        let Request::NewChat {
            text,
            attachments,
            model: wanted,
            effort,
            names_effort,
            outside_confirmed,
            ..
        } = &opener.request
        else {
            return Step::Now(helpers::refuse(
                opener,
                "That chat doesn't exist",
            ));
        };
        let chosen =
            rules.new_chat_model(model, wanted.as_ref(), *outside_confirmed);
        let (chosen, level) = match chosen {
            Ok(chosen) => chosen,
            Err(why) => return Step::Now(helpers::refuse(opener, why)),
        };
        let effort = first_effort(model, effort.as_ref(), *names_effort);
        let record = Body::Chat {
            chat,
            home: rules.home,
            title: helpers::own_chat_name(model, opener)
                .unwrap_or_else(|| title::first(text, attachments)),
            level: Some(level),
            model: Some(chosen.clone()),
            effort: effort.clone(),
            re: None,
        };
        (chosen, effort, Some(record), level)
    };
    let effort = rules.turn_effort(&turn_model, effort.as_ref());
    let mut steers = steers(model, chat, opener, &BTreeSet::new(), rng);
    steers.splice(0..0, message.map(|message| (opener.re, message)));

    // A turn at a gated call goes on at whichever comes first: an approval
    // of the call, or a `send` that joins the turn, which the harness takes
    // after finishing the call as not approved. A move of the head behind the
    // turn, or word of a stop, cuts it off: `steers` stops there, and no
    // approval read with it counts, even one written before it, as the turn
    // would run only to be stopped, its call begun or not as the stop found
    // it. The plan refuses the approval.
    let mut approval = None;
    let resumed_by = if prepare.is_empty()
        && let Some(call) = helpers::awaited(model, head)
    {
        let first_send = steers.first().and_then(|(send, _)| {
            pending.iter().find(|p| p.re == *send).copied()
        });
        // An approval counts only if written before the first `send`, and
        // while nothing behind the turn stops it.
        let stopped = stopped_behind(model, opener);
        let approve =
            pending.iter().find_map(|pending| match pending.request {
                Request::Approve {
                    call: asked,
                    allow,
                    sig,
                    ..
                } if !stopped
                    && pending.seq > opener.seq
                    && first_send.is_none_or(|send| pending.seq < send.seq)
                    && asked == call.id =>
                    Some((pending, allow, sig)),
                _ => None,
            });
        match approve {
            Some((approve, allow, sig)) => {
                let account_pk = rules.account_pk;
                if let Err(why) = check_approval(call, allow, sig, account_pk) {
                    return Step::Now(helpers::refuse(approve, why));
                }
                let answer = Approval {
                    node: NodeId::from_rng(rng),
                    call: call.id,
                    allow,
                    sig,
                };
                approval = Some((approve.re, answer));
                Some(approve.re)
            }
            None if first_send.is_none() => return Step::Wait,
            None => first_send.map(|send| send.re),
        }
    } else {
        None
    };

    if let Err(why) = rules.tap.check_lock(model, level) {
        if let Some(re) = resumed_by {
            // Keep the turn at its gate so it can go on after unlocking.
            return Step::Now(Plan::Answer(Answers::refused([re], why)));
        }
        let mut refused = Answers::refused([opener.re], why);
        if opener.run.is_some() || opener.trial.is_some() {
            // Keep a local turn for a scheduled failure, even if the
            // routine had no chat. No route was used or level established.
            if model.chat(&chat).is_none()
                && let Some(Body::Chat { level, model, .. }) = &mut record
            {
                *level = None;
                *model = None;
                prepare.splice(0..0, record);
            }
            prepare.append(&mut refused.bodies);
            refused.bodies = prepare;
        }
        return Step::Now(Plan::Answer(refused));
    }

    // A chat that names no model or no level records its turn's. That record
    // isn't the opener's, so it joins only after the gate's check above.
    prepare.splice(0..0, record);

    Step::Now(Plan::Turn(Box::new(TurnPlan {
        opener: opener.clone(),
        model: turn_model,
        effort,
        prepare,
        approval,
        steers,
    })))
}

/// What the opener asks for before its turn runs that isn't written yet,
/// or why it is refused. A message for a head that is a call without a
/// result goes to the harness instead, as the turn's steering message, so
/// that the harness closes the call first.
fn prepare(
    model: &Model,
    chat: ChatId,
    opener: &PendingRequest,
    head: Option<NodeId>,
    moved: Option<HeadMove>,
    rng: &mut impl Crng,
) -> Result<(Vec<Body>, Option<Steer>), &'static str> {
    let open_call = helpers::open_call(model, head);
    let mut message = None;
    let user =
        |parent, text: &String, attachments: &Vec<_>, tz, rng: &mut _| {
            let payload = Payload::User {
                text: text.clone(),
                attachments: attachments.clone(),
                author: opener.re.writer,
                from: Some(opener.re),
                tz,
            };
            Body::Node(Node {
                id: NodeId::from_rng(rng),
                chat,
                parent,
                at: time::now_ms(),
                re: None,
                payload,
                harness: None,
            })
        };
    let steer = |text: &String, attachments: &Vec<_>, tz, rng: &mut _| Steer {
        node: NodeId::from_rng(rng),
        text: text.clone(),
        attachments: attachments.clone(),
        author: opener.re.writer,
        from: Some(opener.re),
        tz,
    };
    let written = opener.user_node.is_some();
    let prepare = match &opener.request {
        Request::NewChat {
            text,
            attachments,
            tz,
            ..
        }
        | Request::Send {
            text,
            attachments,
            tz,
            ..
        } if !written => {
            let tz = helpers::message_zone(model, opener, tz.as_deref());
            if open_call {
                message = Some(steer(text, attachments, tz, rng));
                Vec::new()
            } else {
                vec![user(head, text, attachments, tz, rng)]
            }
        }
        Request::Edit {
            node,
            text,
            attachments,
            tz,
        } if !written => {
            let parent = helpers::user_node(model, &chat, node)?.parent;
            let mut bodies = Vec::new();
            if head != parent {
                bodies.push(Body::Head {
                    chat,
                    head: parent,
                    re: None,
                });
            }
            let tz = helpers::message_zone(model, opener, tz.as_deref());
            bodies.push(user(parent, text, attachments, tz, rng));
            bodies
        }
        Request::Regenerate { node, .. } => {
            helpers::user_node(model, &chat, node)?;
            match helpers::stepped_back(model, head, *node, opener.seq, moved) {
                true => Vec::new(),
                false => vec![Body::Head {
                    chat,
                    head: Some(*node),
                    re: None,
                }],
            }
        }
        _ => Vec::new(),
    };
    Ok((prepare, message))
}

/// Why answering gated call `call` with `allow` and `sig` doesn't open
/// it, if it doesn't. A signed approval needs the account key's
/// signature.
pub(crate) fn check_approval(
    call: &Node,
    allow: bool,
    sig: Option<ed25519::Signature>,
    account_pk: &ed25519::PublicKey,
) -> Result<(), &'static str> {
    let Payload::ToolCall {
        name,
        input,
        gate: Some(gate),
        ..
    } = &call.payload
    else {
        return Err("This tool call doesn't wait for an approval");
    };
    match gate {
        Gate::Approval => Ok(()),
        Gate::SignedApproval => {
            let sig = sig.ok_or("This call needs a signed approval")?;
            let message =
                Request::approval_message(&call.id, allow, name, input);
            ed25519::verify::signed_bytes_by_signer(account_pk, &message, &sig)
                .map_err(|_| "The approval isn't signed by this account")
        }
        Gate::Unknown => Err("This kind of approval needs a newer lexebot"),
    }
}

mod helpers {
    use super::*;

    /// The time zone of the user node that `pending`, with `tz`, writes,
    /// which the home takes ([`zone`]): for a message a person sends, the
    /// user's setting's, else the request's; for a routine's run or try, the
    /// request's, which is its routine's, else the setting's.
    pub(super) fn message_zone(
        model: &Model,
        pending: &PendingRequest,
        tz: Option<&str>,
    ) -> Option<String> {
        let sent = zone(tz);
        let set = || about::zone(model);
        match pending.routine() {
            Some(_) => sent.or_else(set),
            None => set().or(sent),
        }
    }

    /// What the routine that `opener` runs or tries calls the one chat it
    /// posts in, which `opener` makes, if it calls it anything. A routine
    /// that runs once has no use for a chat of its own.
    pub(super) fn own_chat_name(
        model: &Model,
        opener: &PendingRequest,
    ) -> Option<String> {
        let routine = model.routine(&opener.routine()?)?;
        if !bots::repeats(routine) {
            return None;
        }
        match routine.posts_to(|chat| model.chat(chat).is_some()) {
            RoutineChat::Same(SameChat::New(name)) =>
                text::label(&name?, Routine::MAX_NAME_CHARS),
            _ => None,
        }
    }

    /// Whether the head is a tool call without a result: a call, or its
    /// approval.
    pub(super) fn open_call(model: &Model, head: Option<NodeId>) -> bool {
        let payload = head.and_then(|head| model.node(&head));
        payload.is_some_and(|entry| {
            matches!(
                entry.node.payload,
                Payload::ToolCall { .. } | Payload::Approval { .. }
            )
        })
    }

    /// The gated tool call at the head, if any, which a turn waits on.
    pub(super) fn awaited(
        model: &Model,
        head: Option<NodeId>,
    ) -> Option<&Node> {
        let entry = model.node(&head?)?;
        matches!(entry.node.payload, Payload::ToolCall { gate: Some(_), .. })
            .then_some(&entry.node)
    }

    /// Whether `opener`'s turn has begun: what it asks for is written.
    pub(super) fn started(
        model: &Model,
        opener: &PendingRequest,
        head: Option<NodeId>,
        moved: Option<HeadMove>,
    ) -> bool {
        match &opener.request {
            Request::Regenerate { node, .. } =>
                stepped_back(model, head, *node, opener.seq, moved),
            _ => opener.user_node.is_some(),
        }
    }

    /// Whether a regeneration of `node`, requested at `seq`, has stepped
    /// back: the chat's latest head move came after the request and moved
    /// the head to `node`, and the chat has grown only from there since.
    pub(super) fn stepped_back(
        model: &Model,
        head: Option<NodeId>,
        node: NodeId,
        seq: u64,
        moved: Option<HeadMove>,
    ) -> bool {
        let Some(moved) =
            moved.filter(|moved| moved.seq > seq && moved.head == Some(node))
        else {
            return false;
        };
        let mut at = head;
        while let Some(id) = at {
            if id == node {
                return true;
            }
            match model.node(&id) {
                Some(entry) if entry.seq > moved.seq => at = entry.node.parent,
                _ => return false,
            }
        }
        false
    }

    /// The answer to `pending`, if it is a `rename`, `set_model`,
    /// `set_effort` or `set_bot` of a chat that exists, or a refusal if it
    /// is of a kind the home doesn't know.
    pub(super) fn change(
        model: &Model,
        rules: &Rules<'_>,
        pending: &PendingRequest,
    ) -> Option<Answers> {
        if matches!(
            pending.request,
            Request::SelectModel { .. }
                | Request::StopShare { .. }
                | Request::Unknown
        ) {
            return Some(Answers::refused([pending.re], rules.too_old));
        }
        let chat = model.chat(&pending.chat?)?;
        let (title, wanted) = match &pending.request {
            Request::Rename { title, .. } =>
                (title.clone(), chat.model.clone()),
            Request::SetModel { model: wanted, .. } => {
                if let Err(why) = rules.authorize(chat, wanted) {
                    return Some(Answers::refused([pending.re], why));
                }
                (chat.title.clone(), Some(wanted.clone()))
            }
            Request::SetEffort { effort } => {
                let next = rules.turn_model(model, chat.model.as_ref());
                // A model that the chat may not use is refused as a send is.
                if effort.is_some()
                    && let Err(why) = rules.authorize(chat, &next)
                {
                    return Some(Answers::refused([pending.re], why));
                }
                if rules.turn_effort(&next, effort.as_ref()) != *effort {
                    return Some(Answers::refused(
                        [pending.re],
                        "This model doesn't take that effort.",
                    ));
                }
                let body = Body::Chat {
                    chat: chat.id,
                    home: chat.home,
                    title: chat.title.clone(),
                    model: chat.model.clone(),
                    effort: effort.clone(),
                    level: rules.log.level(chat),
                    re: None,
                };
                // Only an ack answers a kind added after v1.
                let ack = Body::Ack {
                    re: pending.re,
                    outcome: Outcome::Done,
                    cut: false,
                };
                return Some(Answers::done(pending.re, vec![body, ack]));
            }
            Request::SetBot { name, ghost, pin } => {
                let (name, ghost) = (name.as_deref(), ghost.as_ref());
                let re = pending.re;
                return Some(bots::set(
                    model, rules.log, chat, re, name, ghost, *pin,
                ));
            }
            _ => return None,
        };
        let body = Body::Chat {
            chat: chat.id,
            home: chat.home,
            title,
            model: wanted,
            effort: chat.effort.clone(),
            level: rules.log.level(chat),
            re: Some(pending.re),
        };
        Some(Answers::done(pending.re, vec![body]))
    }

    /// The refusal of `pending` if it is a message of more files than one
    /// may carry.
    pub(super) fn too_many_files(pending: &PendingRequest) -> Option<Answers> {
        let attachments = match &pending.request {
            Request::NewChat { attachments, .. }
            | Request::Send { attachments, .. }
            | Request::Edit { attachments, .. } => attachments,
            _ => return None,
        };
        (attachments.len() > MAX_ATTACHMENTS)
            .then(|| Answers::refused([pending.re], &log::too_many_files()))
    }

    /// Fill in a missing model or level on the first authorized turn.
    pub(super) fn keep_model(
        rules: &Rules<'_>,
        chat: &Chat,
        turn_model: &ModelId,
        level: PrivacyLevel,
    ) -> Option<Body> {
        if chat.model.is_some() && rules.log.level(chat).is_some() {
            return None;
        }
        let level = level_so_far(rules, chat).unwrap_or(level);
        Some(Body::Chat {
            chat: chat.id,
            home: chat.home,
            title: chat.title.clone(),
            model: Some(turn_model.clone()),
            effort: chat.effort.clone(),
            level: Some(level),
            re: None,
        })
    }

    /// The level of where `chat`'s words have gone: the level its records
    /// name, or for a chat from before levels whose nodes a person's own
    /// computer sent, unchecked, as it may have sent them before it checked
    /// anything. `None` if nothing says, as for a cloud home's chat from
    /// before levels, which went only to enclaves.
    fn level_so_far(rules: &Rules<'_>, chat: &Chat) -> Option<PrivacyLevel> {
        let sent = !chat.nodes.is_empty() && !rules.cloud;
        rules
            .log
            .level(chat)
            .or(sent.then_some(PrivacyLevel::Unchecked))
    }

    /// `node`, if it is a user message on `chat`'s path.
    pub(super) fn user_node<'m>(
        model: &'m Model,
        chat: &ChatId,
        node: &NodeId,
    ) -> Result<&'m Node, &'static str> {
        model
            .path(chat)
            .into_iter()
            .find(|on| on.id == *node)
            .filter(|node| matches!(node.payload, Payload::User { .. }))
            .ok_or("That message isn't in this chat")
    }

    /// A fork's records: the chat, answering it, then its head.
    pub(super) fn fork(
        model: &Model,
        rules: &Rules<'_>,
        chat: ChatId,
        pending: &PendingRequest,
        from_chat: &ChatId,
        start: &Option<NodeId>,
    ) -> Plan {
        let Some(from) = model.chat(from_chat) else {
            return refuse(pending, "That chat doesn't exist");
        };
        if start.is_some_and(|start| !on_tree(model, from_chat, &start)) {
            return refuse(pending, "That message isn't in this chat");
        }
        // The copy holds what the source's turns sent, so it is no more
        // private than the source.
        let turn_model = rules.turn_model(model, from.model.as_ref());
        // A blocked choice hasn't exposed the copy to that model.
        let level = level_so_far(rules, from)
            .max(rules.authorize(from, &turn_model).ok());
        let bodies = vec![
            Body::Chat {
                chat,
                home: rules.home,
                title: [&from.title, " (copy)"].concat(),
                model: from.model.clone(),
                effort: from.effort.clone(),
                level,
                re: Some(pending.re),
            },
            Body::Head {
                chat,
                head: *start,
                re: None,
            },
        ];
        answer(pending.re, bodies)
    }

    /// Whether `node` is on `chat`'s tree: one of its nodes, or an ancestor
    /// of one or of its head, as a fork's start is; and of no deleted chat.
    pub(super) fn on_tree(model: &Model, chat: &ChatId, node: &NodeId) -> bool {
        let Some(chat) = model.chat(chat) else {
            return false;
        };
        let Some(entry) = model.node(node) else {
            return false;
        };
        if model.chat(&entry.node.chat).is_none() {
            return false;
        }
        if entry.node.chat == chat.id {
            return true;
        }
        // Up from where the chat's own nodes, or its head, leave its own.
        let own = chat.nodes.iter().collect::<BTreeSet<_>>();
        let parents = chat
            .nodes
            .iter()
            .filter_map(|id| model.node(id)?.node.parent);
        let mut starts =
            parents.chain(chat.head).filter(|id| !own.contains(id));
        starts.any(|start| {
            let mut next = Some(start);
            while let Some(id) = next {
                if id == *node {
                    return true;
                }
                next = model.node(&id).and_then(|entry| entry.node.parent);
            }
            false
        })
    }

    pub(super) fn answer(re: RecordRef, bodies: Vec<Body>) -> Plan {
        Plan::Answer(Answers::done(re, bodies))
    }

    pub(super) fn refuse(pending: &PendingRequest, why: &str) -> Plan {
        Plan::Answer(Answers::refused([pending.re], why))
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;

    use super::*;

    fn call(gate: Option<Gate>) -> Node {
        Node {
            id: NodeId::from_array([1; 16]),
            chat: ChatId::from_array([2; 16]),
            parent: None,
            at: 0,
            re: None,
            payload: Payload::ToolCall {
                call: "call_1".to_owned(),
                name: "pay".to_owned(),
                input: "{\"sats\": 1000}".to_owned(),
                gate,
                reason: None,
                preview: None,
            },
            harness: None,
        }
    }

    /// A signed approval opens its call only with the account key's
    /// signature over what it allows; a plain one needs none.
    #[test]
    fn approvals_open_only_their_gates() {
        let account = ed25519::KeyPair::from_seed(&[3; 32]);
        let other = ed25519::KeyPair::from_seed(&[4; 32]);
        let pk = account.public_key();
        let signed = call(Some(Gate::SignedApproval));
        let sign = |key: &ed25519::KeyPair, allow| {
            let message = Request::approval_message(
                &signed.id,
                allow,
                "pay",
                "{\"sats\": 1000}",
            );
            Some(key.sign_raw(&message))
        };

        let check = check_approval;
        assert_eq!(check(&signed, true, sign(&account, true), pk), Ok(()));
        assert_eq!(check(&signed, false, sign(&account, false), pk), Ok(()));
        check(&signed, true, sign(&account, false), pk).unwrap_err();
        check(&signed, true, sign(&other, true), pk).unwrap_err();
        check(&signed, true, None, pk).unwrap_err();

        assert_eq!(check(&call(Some(Gate::Approval)), true, None, pk), Ok(()));
        check(&call(Some(Gate::Unknown)), true, None, pk).unwrap_err();
        check(&call(None), true, None, pk).unwrap_err();
    }
}
