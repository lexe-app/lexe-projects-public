//! Bots: chats that a person keeps and comes back to by name, each drawn
//! as a ghost, where routines post. A bot's name is its chat's title.
//!
//! With the home's switch on ([`Home::bots`]), each routine that repeats
//! lives in a bot of its home. The home sweeps its routines there, one
//! append each, in the lane for requests about no chat, ahead of them, so
//! that it writes each routine from the log as it holds it then. A one-off
//! posts in the chat it was made in while that chat is live, and otherwise
//! in a new chat, unless that chat was a bot, and is deleted once its run's
//! turn ended. The rules, by the letters the design gives them:
//!
//! - A: a routine that repeats in a live chat that is no bot makes it a bot,
//!   named after the routine if it is the chat's only one.
//! - B: a routine whose bot was deleted is deleted, a one-off too.
//! - C: a routine that repeats in no chat, or in a deleted chat that was no
//!   bot, moves into a bot of its own: the chat of its latest run while that is
//!   live and no bot, or else a new one.
//! - D: a one-off that ran is deleted once its run's turn has ended.

use lexe_bot_core::{
    ghost::Ghost,
    ids::{ChatId, HomeId},
    log::{
        Body, Outcome, RecordRef, Routine, Schedule,
        model::{Chat, Model},
    },
    text,
};
use lexe_crypto::rng::{Crng, SysRng};

use crate::{
    home::Home,
    log::{AppendError, HomeLog},
    plan::{self, Answers},
    title,
};

/// What the home does with one of its routines so that it is where bots
/// keep it.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Rule {
    /// Delete it (rules B and D).
    Delete,
    /// Make its chat a bot (rule A).
    MakeBot(ChatId),
    /// Move it into a bot of its own (rule C).
    OwnBot,
}

/// What `routine` is called: its name, or its prompt's first line.
pub fn called(routine: &Routine) -> String {
    let first = || title::first(&routine.prompt, &[]);
    routine.name.clone().unwrap_or_else(first)
}

/// Whether `routine` repeats, and so lives in a bot.
pub fn repeats(routine: &Routine) -> bool {
    matches!(*routine.schedule, Schedule::Cron { .. })
}

/// Whether `routine` runs only in its bot: it repeats, or its chat is a bot
/// or was one when deleted.
pub fn runs_in_bot(model: &Model, routine: &Routine) -> bool {
    repeats(routine) || routine.chat.is_some_and(|chat| model.was_bot(&chat))
}

/// The rule that puts `routine` where bots keep it, if it isn't there. A
/// schedule of a kind the home doesn't know stays where it is.
pub fn rule(model: &Model, routine: &Routine) -> Option<Rule> {
    if routine.deleted {
        return None;
    }
    match *routine.schedule {
        Schedule::At { at } => {
            // A run's request sets `last_run` when routed, before its turn
            // starts and notes the run's routine. So a one-off stays while
            // any request of its home runs it, otherwise its run could be
            // noted as sent by a routine since deleted.
            let ran = model.last_run(&routine.id).is_some_and(|ran| ran >= at);
            let bot_deleted = routine.chat.is_some_and(|chat| {
                model.was_bot(&chat) && model.bot(&chat).is_none()
            });
            let running = model
                .pending(&routine.home)
                .any(|pending| pending.routine() == Some(routine.id));
            ((ran || bot_deleted) && !running).then_some(Rule::Delete)
        }
        Schedule::Cron { .. } => match routine.chat {
            Some(chat) if model.bot(&chat).is_some() => None,
            Some(chat) if model.chat(&chat).is_some() =>
                Some(Rule::MakeBot(chat)),
            Some(chat) if model.was_bot(&chat) => Some(Rule::Delete),
            _ => Some(Rule::OwnBot),
        },
        Schedule::Unknown => None,
    }
}

/// The records that make `chat`, of `home`, a bot: its `chat` record if
/// the chat is new or takes the name `title`, then its `bot` record, with a
/// ghost that the account's live bots don't have, as far as one is free. A
/// new chat starts at the account's effort, and takes its level at its first
/// turn ([`plan`]).
pub fn make(
    model: &Model,
    log: &HomeLog,
    home: HomeId,
    chat: ChatId,
    title: Option<String>,
    rng: &mut impl Crng,
) -> Vec<Body> {
    let found = model.chat(&chat);
    let title = title.filter(|title| found.is_none_or(|c| c.title != *title));
    let mut bodies = Vec::new();
    if let Some(title) = title {
        bodies.push(Body::Chat {
            chat,
            home,
            title,
            model: found.and_then(|found| found.model.clone()),
            effort: match found {
                Some(found) => found.effort.clone(),
                None => plan::first_effort(model, None, false),
            },
            level: found.and_then(|found| log.level(found)),
            re: None,
        });
    }
    let taken = model.bots().map(|bot| &bot.ghost);
    let ghost = Some(Ghost::pick(taken, rng));
    bodies.push(Body::Bot {
        chat,
        ghost,
        pin: false,
    });
    bodies
}

/// Whether one of `home`'s routines isn't where bots keep it.
pub fn sweep_due(model: &Model, home: HomeId) -> bool {
    model
        .routines()
        .any(|routine| routine.home == home && rule(model, routine).is_some())
}

/// Puts the first of the home's routines that isn't where bots keep it
/// there, in one append. Returns whether there was one.
pub async fn sweep(home: &Home) -> Result<bool, AppendError> {
    let id = home.id();
    let mut rng = SysRng::new();
    let written = home.log.append_if(|model| {
        let mut routines = model.routines().filter(|r| r.home == id);
        let Some((routine, rule)) =
            routines.find_map(|routine| Some((routine, rule(model, routine)?)))
        else {
            return Vec::new();
        };
        let routine = routine.clone();
        // A move's records (`chat`, `bot`, `routine`) go in this one append,
        // which lands whole or not at all, so no reader sees a bot the move
        // made without its routine. Split across appends, a move cut short
        // would need the next sweep to finish it.
        records(model, &home.log, id, routine, rule, None, &mut rng)
    });
    Ok(!written.await?.is_empty())
}

/// The records that put `routine`, of `home`, where `rule` says, in one
/// append: the routine deleted, or first its chat's `chat` record if the
/// chat is new or takes the routine's name, then its `bot` record, then the
/// routine in that chat. The routine's record answers `re`.
pub fn records(
    model: &Model,
    log: &HomeLog,
    home: HomeId,
    routine: Routine,
    rule: Rule,
    re: Option<RecordRef>,
    rng: &mut impl Crng,
) -> Vec<Body> {
    let (chat, named) = match rule {
        Rule::Delete => {
            let routine = Routine {
                deleted: true,
                ..routine
            };
            return vec![Body::Routine { routine, re }];
        }
        Rule::MakeBot(chat) => (chat, None),
        Rule::OwnBot => {
            let last = model.last_run_chat(&routine.id);
            let reused = last.filter(|chat| {
                model.chat(chat).is_some() && model.bot(chat).is_none()
            });
            match reused {
                Some(chat) => (chat, None),
                None => (ChatId::from_rng(rng), Some(called(&routine))),
            }
        }
    };

    // A chat that has other routines keeps its title.
    let only = in_chat(model, chat).all(|other| other.id == routine.id);
    let named = named.or_else(|| routine.name.clone().filter(|_| only));
    let mut bodies = make(model, log, home, chat, named, rng);
    if re.is_some() || routine.chat != Some(chat) {
        let routine = Routine {
            chat: Some(chat),
            ..routine
        };
        bodies.push(Body::Routine { routine, re });
    }
    bodies
}

/// The answer to `set_bot` `re`, which makes `chat` a bot drawn as
/// `ghost`, or with `None` a chat again, with `name` renames it, and with
/// `pin` pins or unpins it: the chat's new title, then, as a bot ends,
/// each of its routines deleted, then its `bot` record, each if it
/// changes anything, and the ack last. A name that cleans to nothing is
/// refused.
pub fn set(
    model: &Model,
    log: &HomeLog,
    chat: &Chat,
    re: RecordRef,
    name: Option<&str>,
    ghost: Option<&Ghost>,
    pin: Option<bool>,
) -> Answers {
    let mut bodies = Vec::new();
    if let Some(name) = name {
        let Some(title) = text::label(name, Routine::MAX_NAME_CHARS) else {
            return Answers::refused([re], "A bot's name can't be empty");
        };
        if title != chat.title {
            bodies.push(Body::Chat {
                chat: chat.id,
                home: chat.home,
                title,
                model: chat.model.clone(),
                effort: chat.effort.clone(),
                level: log.level(chat),
                re: None,
            });
        }
    }
    let was = model.bot(&chat.id);
    // Its routines go before the bot, so that no reader sees a chat with
    // routines that is no bot, which the home would make a bot again.
    if was.is_some() && ghost.is_none() {
        bodies.extend(ended(model, chat));
    }
    // A bot keeps its pin unless `pin` changes it.
    let pinned = was.is_some_and(|bot| bot.pin.is_some());
    let pin = ghost.is_some() && pin.unwrap_or(pinned);
    let was = was.map(|bot| (&bot.ghost, pinned));
    if was != ghost.map(|ghost| (ghost, pin)) {
        bodies.push(Body::Bot {
            chat: chat.id,
            ghost: ghost.cloned(),
            pin,
        });
    }
    bodies.push(Body::Ack {
        re,
        outcome: Outcome::Done,
        cut: false,
    });
    Answers::done(re, bodies)
}

/// The records that delete each of `chat`'s routines, as its bot ends.
pub fn ended<'a>(
    model: &'a Model,
    chat: &'a Chat,
) -> impl Iterator<Item = Body> + 'a {
    in_chat(model, chat.id)
        .filter(|routine| routine.home == chat.home)
        .map(|routine| Body::Routine {
            routine: Routine {
                deleted: true,
                ..routine.clone()
            },
            re: None,
        })
}

/// The `<bot>` section of a turn in `chat`, if it is a live bot: its name,
/// and the routines that post in it, each with its schedule.
pub fn section(model: &Model, chat: ChatId) -> Option<String> {
    model.bot(&chat)?;
    let name = &model.chat(&chat)?.title;
    let routines = in_chat(model, chat)
        .map(|routine| {
            let label = called(routine);
            match &*routine.schedule {
                Schedule::Cron { expr, tz } =>
                    format!("\"{label}\" ({expr}, {tz})"),
                Schedule::At { .. } => format!("\"{label}\" (once)"),
                Schedule::Unknown => format!("\"{label}\""),
            }
        })
        .collect::<Vec<_>>();
    let posts = if routines.is_empty() {
        "It has no routines now.".to_owned()
    } else {
        format!("Its routines post here: {}.", routines.join(", "))
    };
    Some(format!(
        "This chat is the bot \"{name}\", which the person keeps and comes \
         back to by name. {posts}"
    ))
}

/// The routines that post in `chat`.
pub fn in_chat(
    model: &Model,
    chat: ChatId,
) -> impl Iterator<Item = &Routine> + '_ {
    model
        .routines()
        .filter(move |routine| routine.chat == Some(chat))
}
