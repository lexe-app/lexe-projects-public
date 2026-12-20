//! Bots: chats that a person keeps and comes back to by name, each drawn
//! as a ghost, where routines post. A bot's name is its chat's title.

use lexe_bot_core::{
    ghost::Ghost,
    ids::ChatId,
    log::{
        Body, Outcome, RecordRef, Routine,
        model::{Chat, Model},
    },
    text,
};

use crate::plan::Answers;

/// The answer to `set_bot` `re`, which makes `chat` a bot drawn as
/// `ghost`, or with `None` a chat again, and with `name` renames it: the
/// chat's new title, then, as a bot ends, each of its routines deleted,
/// then its `bot` record, each if it changes anything, and the ack last.
/// A name that cleans to nothing is refused.
pub fn set(
    model: &Model,
    chat: &Chat,
    re: RecordRef,
    name: Option<&str>,
    ghost: Option<&Ghost>,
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
                re: None,
            });
        }
    }
    let was = model.bot(&chat.id).map(|bot| &bot.ghost);
    // Its routines go before the bot, so that no reader sees a chat with
    // routines that is no bot, which the home would make a bot again.
    if was.is_some() && ghost.is_none() {
        bodies.extend(ended(model, chat));
    }
    if was != ghost {
        bodies.push(Body::Bot {
            chat: chat.id,
            ghost: ghost.cloned(),
        });
    }
    bodies.push(Body::Ack {
        re,
        outcome: Outcome::Done,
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

/// The routines that post in `chat`.
pub fn in_chat(
    model: &Model,
    chat: ChatId,
) -> impl Iterator<Item = &Routine> + '_ {
    model
        .routines()
        .filter(move |routine| routine.chat == Some(chat))
}
