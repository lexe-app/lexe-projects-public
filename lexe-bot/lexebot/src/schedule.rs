//! Routines: prompts a home runs on a schedule. A routine lives in the log
//! as its latest `routine` record, from a device's `routine` request or
//! from the agent's own tools. Only a device's request sets `auto`, which
//! lets the routine's runs go ahead without asking. The tools never set it,
//! so that an agent that must ask can't make itself a routine that needn't.
//!
//! The home runs an occurrence of a routine by writing the routine's
//! request as its own, with `run` naming the occurrence, and answers it as
//! any other. The log keeps each routine's last run, so a home that was
//! down runs once what came due meanwhile: the latest occurrence it missed.
//! A cloud home leaves its next alarm with the backend whenever it changes,
//! and before it stops, so that the backend wakes it then. A device may
//! also ask the home to run a routine at once. The home tries one that is
//! off instead, with `trial` in place of `run`: the try goes as a run does
//! and counts as none.
//!
//! A routine that repeats may post in one chat that it doesn't have yet, as
//! after its chat was deleted ([`Routine::posts_to`]). Its next run or try
//! makes that chat, and once the log has the chat, the home writes it in
//! the routine ([`keep_made_chat`]), so that later runs post there.

use std::{
    collections::BTreeMap, iter, str::FromStr, sync::Arc, time::Duration,
};

use async_trait::async_trait;
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use lexe_bot_agent::tools::{self, Tool, ToolContext, ToolError, args};
use lexe_bot_core::{
    ids::{ChatId, HomeId, RoutineId},
    log::{
        Body, Gate, Mode, Outcome, RecordRef, Request, Routine, RoutineChat,
        RoutineRun, SameChat, Schedule,
        model::{Model, PendingRequest, Rejection},
    },
    text,
};
use lexe_crypto::rng::SysRng;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::task::JoinSet;

use crate::{
    bots::{self, Rule},
    cron::Cron,
    home::Home,
    log::{AppendError, Changed, HomeLog},
    plan::{self, Answers, Rules},
    start::Place,
    time,
};

/// Answers a `routine` request: the routine as it asks, or a refusal. With
/// bots on, a change that names no chat, as from a client older than bots,
/// keeps the routine's chat, and a routine that repeats goes into a bot in
/// the same append ([`bots::rule`]).
pub fn answer(
    model: &Model,
    log: &HomeLog,
    home: HomeId,
    bots_on: bool,
    pending: &PendingRequest,
) -> Answers {
    let Request::Routine(routine) = &pending.request else {
        return Answers::refused([pending.re], "Not a routine request");
    };
    let mut routine = routine.clone();
    if bots_on && routine.chat.is_none() {
        routine.chat = model.routine(&routine.id).and_then(|kept| kept.chat);
    }
    if let Err(why) = helpers::check(model, home, &routine) {
        return Answers::refused([pending.re], &why);
    }
    if routine.chat.is_some() {
        // It has its chat, so no run is to make it one.
        routine.own_chat = None;
    }
    let re = Some(pending.re);
    let rule = bots_on.then(|| bots::rule(model, &routine)).flatten();
    let bodies = match rule {
        Some(rule @ (Rule::MakeBot(_) | Rule::OwnBot)) => {
            let mut rng = SysRng::new();
            bots::records(model, log, home, routine, rule, re, &mut rng)
        }
        // One to delete is deleted by the sweep, once the log holds it.
        _ => vec![Body::Routine { routine, re }],
    };
    Answers::done(pending.re, bodies)
}

/// Answers request `re`, a `run_routine` of routine `id`: runs it at once,
/// as an occurrence now, or, while it is off, tries it, which is no run.
/// Either answers every ask to run it that waits.
pub async fn run_now(
    home: &Home,
    re: RecordRef,
    id: RoutineId,
) -> Result<Answers, AppendError> {
    let found = home.log.read(|model| model.routine(&id).cloned());
    let Some(routine) = found.filter(|routine| routine.home == home.id())
    else {
        return Ok(Answers::refused([re], "That routine isn't on this home"));
    };
    // Only this lane turns a routine on or off, so it is still as read here
    // when the request is written: the log won't refuse a run as disabled.
    let mark = match routine.enabled {
        true => helpers::Mark::Run(time::now_ms()),
        false => helpers::Mark::Trial,
    };

    // The acks went with the run or try.
    let answered = helpers::fire(home, &routine, mark, Some(re)).await?;
    Ok(Answers {
        bodies: Vec::new(),
        answered,
    })
}

/// A chat that a run made for its routine, to be written in the routine's
/// record. The home holds it in memory alone: if it stops before the write,
/// the routine's next run makes another.
#[derive(Copy, Clone, Debug)]
pub struct MadeChat {
    chat: ChatId,
    /// The chat the routine named when it ran: a deleted one, or none.
    was: Option<ChatId>,
}

/// A routine whose run made it a chat that the log now has, so that any
/// device can show it, and that chat.
pub fn made_chat_due(
    home: &Home,
    model: &Model,
) -> Option<(RoutineId, MadeChat)> {
    let made = home.made_chats.lock().unwrap();
    made.iter()
        .find(|(_, made)| model.chat(&made.chat).is_some())
        .map(|(id, made)| (*id, *made))
}

/// Writes in a routine the chat that its run made, if one is due, and
/// returns whether one was. It changes the routine as the log then has it,
/// and nothing else of it. A routine that no longer waits for the chat, as
/// one a person has given another since, stays as it is. Only the lane that
/// answers requests to save routines may call this, so that it can't undo
/// one. An agent's `delete_routine` writes from outside that lane: one on
/// its way to the log as this writes is undone, as by [`bots::sweep`].
pub async fn keep_made_chat(home: &Home) -> Result<bool, AppendError> {
    let due = home.log.read(|model| made_chat_due(home, model));
    let Some((id, made)) = due else {
        return Ok(false);
    };
    let written = home.log.append_if(|model| {
        let routine = model.routine(&id).filter(|routine| {
            let posts = routine
                .posts_to(|chat| helpers::is_live_chat(model, home.id(), chat));
            routine.chat == made.was
                && matches!(posts, RoutineChat::Same(SameChat::New(_)))
        });
        let bodies = routine.map(|routine| Body::Routine {
            routine: Routine {
                chat: Some(made.chat),
                own_chat: None,
                ..routine.clone()
            },
            re: None,
        });
        bodies.into_iter().collect()
    });
    written.await?;
    home.made_chats.lock().unwrap().remove(&id);
    Ok(true)
}

/// The first occurrence of `routine` after `after`, in unix milliseconds,
/// if it is on.
pub fn next_fire(routine: &Routine, after: u64) -> Option<u64> {
    helpers::occurrence(routine, after, true)
}

/// After when `routine`'s occurrences count: its last run, and its latest
/// change of when it runs, so that a routine rescheduled or turned back on
/// starts afresh. A one-off counts from before its time until it runs.
fn counts_after(
    routine: &Routine,
    last_run: Option<u64>,
    changed: Option<u64>,
) -> u64 {
    match *routine.schedule {
        Schedule::At { .. } => last_run.unwrap_or(0),
        _ => last_run.max(changed).unwrap_or(0),
    }
}

/// What the schedule does at an instant, from the routines, after when
/// each one's occurrences count, and the clock alone.
#[derive(Debug, Eq, PartialEq)]
pub struct Due {
    /// The occurrences to run now.
    pub runs: Vec<RoutineRun>,
    /// When the home must next be up, in unix milliseconds: the earliest
    /// occurrence not yet run, which is now or past while one is due.
    pub alarm: Option<u64>,
}

/// What of `routines`, each with after when its occurrences count, is due
/// at `now`, and the next alarm. Of a routine's occurrences due, only the
/// latest runs, so a home that was down runs once what it missed.
pub fn due(routines: &[(Routine, u64)], now: u64) -> Due {
    let mut runs = Vec::new();
    let mut alarm = None::<u64>;
    for (routine, after) in routines {
        let Some(next) = next_fire(routine, *after) else {
            continue;
        };
        alarm = Some(alarm.map_or(next, |alarm| alarm.min(next)));
        if next <= now {
            let at = helpers::occurrence(routine, now, false).unwrap_or(next);
            runs.push(RoutineRun {
                routine: routine.id,
                at,
            });
        }
    }
    Due { runs, alarm }
}

/// Runs each of the home's routines as it comes due, from when the log is
/// checked for as long as the home runs, and on a cloud home leaves the
/// next alarm with the backend.
pub async fn run(home: Arc<Home>) {
    /// The wall clock may jump, as when the machine sleeps, so the schedule
    /// looks at it at least this often.
    const MAX_WAIT: Duration = Duration::from_secs(60);
    /// How soon an alarm the backend didn't take is left again.
    const RETRY: Duration = if cfg!(test) {
        Duration::from_millis(100)
    } else {
        Duration::from_secs(5)
    };
    if home.log.checked().await.is_err() {
        return;
    }
    let cloud = matches!(home.place, Place::Cloud { .. });
    let mut applied = home.log.subscribe();
    // The occurrence each routine last tried to run, which isn't tried again
    // even if it failed.
    let mut tried = BTreeMap::<RoutineId, u64>::new();
    let mut alarm = Alarm::default();
    // Each run waits for the log on its own, so that one the log never
    // shows holds up no other.
    let mut firing = JoinSet::new();
    while home.log.halted().is_none() {
        let routines = home.log.read_routines(|model, changed| {
            helpers::routines(model, changed, home.id(), home.bots, &tried)
        });
        let now = time::now_ms();
        let due = due(&routines, now);

        // The alarm counts what is due, so that a home that dies while
        // running it is woken to run it.
        let left = !cloud || alarm.leave(&home, due.alarm).await;
        for run in &due.runs {
            let id = run.routine;
            let Some((routine, _)) = routines.iter().find(|(r, _)| r.id == id)
            else {
                continue;
            };
            tracing::info!("Routine {id} runs");
            let (home, routine, at) = (home.clone(), routine.clone(), run.at);
            firing.spawn(async move {
                let mark = helpers::Mark::Run(at);
                let fired = helpers::fire(&home, &routine, mark, None).await;
                if let Err(error) = fired {
                    tracing::warn!("Routine {id} didn't run: {error}");
                }
            });
            tried.insert(id, run.at);
        }
        if !due.runs.is_empty() {
            continue;
        }

        let wait = due.alarm.map_or(MAX_WAIT, |at| {
            Duration::from_millis(at.saturating_sub(now)).min(MAX_WAIT)
        });
        let wait = if left { wait } else { wait.min(RETRY) };
        tokio::select! {
            () = tokio::time::sleep(wait) => (),
            _ = applied.changed() => (),
            // A run that ended may have panicked.
            Some(_) = firing.join_next() => home.end_if_poisoned(),
            () = home.log.halts() => (),
            () = home.stopped() => {
                if cloud {
                    let at = helpers::last_alarm(&home, &tried).await;
                    alarm.leave(&home, at).await;
                }
                return;
            }
        }
    }
}

/// The alarm the backend holds for the home, as far as the home knows.
#[derive(Default)]
struct Alarm {
    /// In unix seconds; `None` until the backend took one.
    left: Option<Option<u64>>,
}

impl Alarm {
    /// Leaves an alarm at `at`, unix milliseconds, or clears it, unless the
    /// backend holds it already. Returns whether it does now.
    async fn leave(&mut self, home: &Home, at: Option<u64>) -> bool {
        let at = at.map(|at| at / 1000);
        if self.left == Some(at) {
            return true;
        }
        match home.backend.set_alarm(home.id(), at).await {
            Ok(()) => {
                tracing::debug!("Alarm left at {at:?}");
                self.left = Some(at);
                true
            }
            Err(error) => {
                tracing::warn!("Failed to leave the alarm: {error}");
                false
            }
        }
    }
}

// --- Tools --- //

/// The routine tools: create, list and delete the home's routines, which
/// run only while the user has lexe.bot open if `attended`, as on a home
/// without a computer. With `bots` on, routines post in bots, and a tool
/// ends the turn's chat's bot.
pub fn tools(
    log: Arc<HomeLog>,
    home: HomeId,
    attended: bool,
    bots: bool,
) -> Vec<Arc<dyn Tool>> {
    let routines = Arc::new(Routines {
        log,
        home,
        attended,
        bots,
    });
    let end_bot = bots.then(|| Arc::new(EndBot(routines.clone())) as _);
    [
        Arc::new(CreateRoutine::new(routines.clone())) as Arc<dyn Tool>,
        Arc::new(ListRoutines(routines.clone())),
        Arc::new(DeleteRoutine(routines)),
    ]
    .into_iter()
    .chain(end_bot)
    .collect()
}

/// What the routine tools share.
struct Routines {
    log: Arc<HomeLog>,
    home: HomeId,
    /// Routines run only while the user has lexe.bot open.
    attended: bool,
    /// Routines post in bots ([`Home::bots`]).
    bots: bool,
}

struct CreateRoutine {
    routines: Arc<Routines>,
    /// Its description, which says when routines run and where they post.
    description: String,
}
struct ListRoutines(Arc<Routines>);
struct DeleteRoutine(Arc<Routines>);
struct EndBot(Arc<Routines>);

impl CreateRoutine {
    fn new(routines: Arc<Routines>) -> Self {
        let runs = match routines.attended {
            true =>
                "Schedule a prompt to run later, once or repeatedly, while \
                     the user has lexe.bot open; a run that comes due while it \
                     is closed runs when they next open it.",
            false =>
                "Schedule a prompt to run later, once or repeatedly, even \
                      when nobody is here.",
        };
        let posts = match routines.bots {
            true =>
                "A routine that repeats posts each run in this chat as a \
                     bot, which the person keeps and comes back to by name: \
                     the chat becomes a bot named `bot_name` if it isn't one. \
                     One that runs once posts in this chat, which stays as it \
                     is.",
            false =>
                "Each run posts the prompt to `chat`, or to a new chat if \
                      none is given.",
        };
        let description = format!(
            "{runs} Give either `cron` or `at`, in `tz`, which is the user's \
             time zone if left out. {posts}"
        );
        Self {
            routines,
            description,
        }
    }
}

#[derive(Deserialize)]
struct CreateInput {
    prompt: String,
    name: Option<String>,
    cron: Option<String>,
    tz: Option<String>,
    at: Option<String>,
    chat: Option<ChatId>,
}

#[derive(Deserialize)]
struct DeleteInput {
    id: RoutineId,
}

impl Routines {
    /// Writes `routine` as the home's.
    async fn write(&self, routine: Routine) -> Result<(), String> {
        self.append(vec![Body::Routine { routine, re: None }]).await
    }

    /// Appends `bodies` as the home's records.
    async fn append(&self, bodies: Vec<Body>) -> Result<(), String> {
        self.log
            .append(bodies)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The home's routine `id`.
    fn get(&self, id: &RoutineId) -> Option<Routine> {
        self.log.read(|model| {
            model.routine(id).filter(|r| r.home == self.home).cloned()
        })
    }

    /// The records that write `routine`, new from the agent, and what the
    /// tool says of where it posts. With bots on, a routine that repeats
    /// in a chat that is no bot makes the chat one, titled `bot_name` if
    /// given, else after the routine.
    fn posting(
        &self,
        model: &Model,
        routine: Routine,
        bot_name: Option<String>,
    ) -> (Vec<Body>, String) {
        let chat = routine.chat.and_then(|chat| model.chat(&chat));
        let (mut bodies, posts) = match chat.filter(|_| self.bots) {
            None => (Vec::new(), String::new()),
            Some(_) if !bots::repeats(&routine) =>
                (Vec::new(), ". It will post in this chat.".to_owned()),
            Some(chat) if model.bot(&chat.id).is_some() => {
                let bot = &chat.title;
                (Vec::new(), format!(". It posts in this bot, \"{bot}\"."))
            }
            Some(chat) => {
                let named = bot_name.or_else(|| routine.name.clone());
                let bot = named.clone().unwrap_or_else(|| chat.title.clone());
                let mut rng = SysRng::new();
                let made = bots::make(
                    model, &self.log, self.home, chat.id, named, &mut rng,
                );
                let told = format!(
                    ". This chat is now the bot \"{bot}\", where each run \
                     posts. Tell the person in one line, such as \"I'm {bot} \
                     now, and I'll take it from here.\""
                );
                (made, told)
            }
        };
        bodies.push(Body::Routine { routine, re: None });
        (bodies, posts)
    }

    /// Where `routine` posts, as `list_routines` gives it: with bots on,
    /// the name of its bot, or the title of its chat, else its chat's id.
    fn posts_in(&self, model: &Model, routine: &Routine) -> (&str, Value) {
        if !self.bots {
            return ("chat", json!(routine.chat));
        }
        match routine.chat.and_then(|chat| model.chat(&chat)) {
            Some(chat) if model.bot(&chat.id).is_some() =>
                ("bot", json!(chat.title)),
            chat => ("chat", json!(chat.map(|chat| &chat.title))),
        }
    }
}

impl CreateRoutine {
    /// Creates the routine `input` asks for, in the user's time zone unless
    /// `input` names one. With bots on, it posts in the call's chat, and
    /// one that repeats makes that chat a bot unless it is one, named as
    /// `input`'s `bot_name` says, or else after the routine.
    async fn create(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, String> {
        let routines = &self.routines;
        let bot_name = input
            .get("bot_name")
            .and_then(Value::as_str)
            .and_then(|name| text::label(name, Routine::MAX_NAME_CHARS));
        let input = args::read::<CreateInput>(self, &input)?;
        let (mut routine, tz) =
            Self::routine(routines.home, input, cx.time_zone())?;
        if routines.bots {
            routine.chat = cx.chat_id();
        }
        let next = next_fire(&routine, time::now_ms());
        let id = routine.id;
        let (bodies, posts) = routines.log.read(|model| {
            helpers::check(model, routines.home, &routine)?;
            Ok::<_, String>(routines.posting(model, routine, bot_name))
        })?;
        routines.append(bodies).await?;
        let next =
            next.map_or("never".to_owned(), |at| tools::when(at, Some(&tz)));
        Ok(format!(
            "Created routine {id} in time zone {tz}; it next runs {next}{posts}"
        ))
    }

    /// The routine on `home` that `input` asks for, and the time zone its
    /// times are in: the one `input` names, else the user's, `user_tz`,
    /// else UTC. Its runs ask as the settings say, whatever `input`
    /// carries.
    fn routine(
        home: HomeId,
        input: CreateInput,
        user_tz: Option<&str>,
    ) -> Result<(Routine, String), String> {
        let tz = input.tz.or_else(|| user_tz.map(str::to_owned));
        let tz = tz.unwrap_or_else(|| "UTC".to_owned());
        let zone = TimeZone::get(&tz)
            .map_err(|_| format!("No such time zone: {tz}"))?;
        let schedule = match (input.cron, input.at) {
            (Some(expr), None) => Schedule::Cron {
                expr,
                tz: tz.clone(),
            },
            (None, Some(at)) => Schedule::At {
                at: helpers::once_at(&at, zone)?,
            },
            _ => return Err("Give either `cron` or `at`".to_owned()),
        };
        let routine = Routine {
            id: RoutineId::from_rng(&mut SysRng::new()),
            home,
            schedule: schedule.into(),
            prompt: input.prompt,
            name: input
                .name
                .and_then(|name| text::label(&name, Routine::MAX_NAME_CHARS)),
            chat: input.chat,
            own_chat: None,
            enabled: true,
            auto: false,
            deleted: false,
            rest: Map::new(),
        };
        Ok((routine, tz))
    }
}

#[async_trait]
impl Tool for CreateRoutine {
    fn name(&self) -> &str {
        "create_routine"
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn schema(&self) -> Value {
        let posts = match self.routines.bots {
            true => json!({
                "type": "string",
                "description": "The name this chat takes as a bot if it \
                                isn't one, as the person would say it, e.g. \
                                \"Shopper\". If omitted, the routine's \
                                name. A routine that runs once ignores it.",
            }),
            false => json!({
                "type": "string",
                "description": "The chat id to post in.",
            }),
        };
        let mut schema = json!({
            "type": "object",
            "properties": {
                "prompt": {
                    "type": "string",
                    "description": "What to do each time it runs.",
                },
                "name": {
                    "type": "string",
                    "description": "A short name for the routine, as the \
                                    person would say it, e.g. \"Water the \
                                    plants\".",
                },
                "cron": {
                    "type": "string",
                    "description": "Repeats: minute hour day-of-month month \
                                    day-of-week, in numbers only, e.g. \
                                    \"0 9 * * 1-5\". Names such as MON and \
                                    forms such as @daily aren't read.",
                },
                "tz": {
                    "type": "string",
                    "description": "The IANA time zone of `cron` or `at`, \
                                    e.g. \"Europe/Berlin\". If omitted, the \
                                    user's: that of their latest message \
                                    here that gives one, else UTC.",
                },
                "at": {
                    "type": "string",
                    "description": "Runs once, at this date and time in \
                                    `tz`, e.g. \"2026-11-14T09:00\". An \
                                    offset, as in \
                                    \"2026-11-14T09:00+01:00\", wins over \
                                    `tz`.",
                },
            },
            // Required so that the model names routines, but a call
            // without a name still works.
            "required": ["prompt", "name"],
        });
        let key = match self.routines.bots {
            true => "bot_name",
            false => "chat",
        };
        schema["properties"][key] = posts;
        schema
    }

    fn snippet(&self) -> Option<&str> {
        Some("Schedule a prompt to run later, once or repeatedly")
    }

    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        helpers::gate_in_ask(mode)
    }

    /// A stop waits for it, as its append can't be dropped halfway.
    fn cancellable(&self) -> bool {
        false
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.create(input, cx).await.map_err(ToolError::Failed)
    }
}

impl ListRoutines {
    /// Lists the home's routines, with when each last ran and runs next.
    /// Each time is in its routine's zone, and a routine that runs once,
    /// which keeps none, in the user's, `user_tz`.
    fn list(&self, user_tz: Option<&str>) -> String {
        let routines = self.0.log.read_routines(|model, changed| {
            model
                .routines()
                .filter(|routine| routine.home == self.0.home)
                .map(|routine| {
                    let after = helpers::after(model, changed, routine);
                    let (schedule, tz) = match &*routine.schedule {
                        Schedule::At { at } => {
                            let at = tools::when(*at, user_tz);
                            (json!({ "kind": "at", "at": at }), user_tz)
                        }
                        Schedule::Cron { tz, .. } =>
                            (json!(routine.schedule), Some(tz.as_str())),
                        Schedule::Unknown => (json!(routine.schedule), None),
                    };
                    let shown = |at| tools::when(at, tz);
                    let mut listed = json!({
                        "id": routine.id,
                        "name": routine.name,
                        "schedule": schedule,
                        "prompt": routine.prompt,
                        "enabled": routine.enabled,
                        "auto": routine.auto,
                        "last_run": model.last_run(&routine.id).map(shown),
                        "next": next_fire(routine, after).map(shown),
                    });
                    let (key, posts_in) = self.0.posts_in(model, routine);
                    listed[key] = posts_in;
                    listed
                })
                .collect::<Vec<_>>()
        });
        Value::Array(routines).to_string()
    }
}

#[async_trait]
impl Tool for ListRoutines {
    fn name(&self) -> &str {
        "list_routines"
    }

    fn description(&self) -> &str {
        "List the routines scheduled here, with when each next runs, in its \
         time zone, where it posts, and whether the user lets it run without \
         asking (`auto`). A routine that runs once keeps no zone, so its \
         times are in the user's."
    }

    fn schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn snippet(&self) -> Option<&str> {
        Some("List the scheduled routines")
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        _: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Ok(self.list(cx.time_zone()))
    }
}

impl DeleteRoutine {
    /// Deletes the routine `input` names.
    async fn delete(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, String> {
        let input = args::read::<DeleteInput>(self, &input)?;
        let routine = self.0.get(&input.id).ok_or("No such routine")?;
        let chat = routine.chat;
        let deleted = Routine {
            deleted: true,
            ..routine
        };
        self.0.write(deleted).await?;
        let deleted = format!("Deleted routine {}", input.id);

        // The person may want this chat, a bot whose last routine that was,
        // a chat again: the model asks them, once.
        let asks = self.0.bots && !cx.unattended() && chat == cx.chat_id();
        let last = |model: &Model| {
            let chat = model.chat(&chat?)?;
            model.bot(&chat.id)?;
            let last = bots::in_chat(model, chat.id).next().is_none();
            last.then(|| chat.title.clone())
        };
        let Some(bot) = asks.then(|| self.0.log.read(last)).flatten() else {
            return Ok(deleted);
        };
        Ok(format!(
            "{deleted}. That was {bot}'s last routine. Ask the person once \
             whether to make this chat a chat again (`end_bot`), and do \
             nothing unless they agree."
        ))
    }
}

#[async_trait]
impl Tool for DeleteRoutine {
    fn name(&self) -> &str {
        "delete_routine"
    }

    fn description(&self) -> &str {
        "Delete a routine by its id, so that it never runs again."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": "The routine's id." },
            },
            "required": ["id"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Delete a routine")
    }

    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        helpers::gate_in_ask(mode)
    }

    /// A stop waits for it, as its append can't be dropped halfway.
    fn cancellable(&self) -> bool {
        false
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.delete(input, cx).await.map_err(ToolError::Failed)
    }
}

impl EndBot {
    /// Makes the call's chat, a bot, a chat again, and deletes its
    /// routines, as `set_bot` with no ghost does. Only the person may.
    async fn end(&self, cx: &mut ToolContext<'_>) -> Result<String, String> {
        if cx.unattended() {
            let why = "Only the person can make a bot a chat again";
            return Err(why.to_owned());
        }
        let chat = cx.chat_id().ok_or("This isn't a chat")?;
        let ended = self.0.log.read(|model| {
            let found =
                model.chat(&chat).filter(|_| model.bot(&chat).is_some());
            let found = found.ok_or("This chat isn't a bot")?;
            Ok::<_, &str>(bots::ended(model, found).collect::<Vec<_>>())
        })?;
        let deleted = match ended.len() {
            1 => "1 routine was".to_owned(),
            n => format!("{n} routines were"),
        };
        let bot = Body::Bot {
            chat,
            ghost: None,
            pin: false,
        };
        self.0
            .append(ended.into_iter().chain([bot]).collect())
            .await?;
        Ok(format!("This chat is a chat again; {deleted} deleted."))
    }
}

#[async_trait]
impl Tool for EndBot {
    fn name(&self) -> &str {
        "end_bot"
    }

    fn description(&self) -> &str {
        "Make this chat, a bot, a chat again: it stops being a bot, and its \
         routines are deleted. Only when the person asks for it."
    }

    fn schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Make this chat, a bot, a chat again")
    }

    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        helpers::gate_in_ask(mode)
    }

    /// A stop waits for it, as its append can't be dropped halfway.
    fn cancellable(&self) -> bool {
        false
    }

    async fn run(
        &self,
        _: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.end(cx).await.map_err(ToolError::Failed)
    }
}

mod helpers {
    use super::*;

    /// Why `routine` can't run on `home`, if it can't.
    pub(super) fn check(
        model: &Model,
        home: HomeId,
        routine: &Routine,
    ) -> Result<(), String> {
        let theirs = model.routine(&routine.id).is_some_and(|r| r.home != home);
        if theirs {
            return Err("Another home has a routine with this id".to_owned());
        }
        if routine.deleted {
            return Ok(());
        }
        match &*routine.schedule {
            Schedule::At { .. } => (),
            Schedule::Cron { expr, tz } => {
                Cron::from_str(expr).map_err(|e| e.to_string())?;
                TimeZone::get(tz)
                    .map_err(|_| format!("There is no time zone named {tz}"))?;
            }
            Schedule::Unknown => {
                let why = "This kind of schedule needs a newer lexebot";
                return Err(why.to_owned());
            }
        }
        if let Some(chat) = routine.chat
            && !is_live_chat(model, home, &chat)
        {
            return Err("The routine's chat isn't on this home".to_owned());
        }
        Ok(())
    }

    /// Whether `chat` is one of `home`'s chats, and not deleted.
    pub(super) fn is_live_chat(
        model: &Model,
        home: HomeId,
        chat: &ChatId,
    ) -> bool {
        model.chat(chat).is_some_and(|chat| chat.home == home)
    }

    /// The home's routines, each with after when its occurrences count.
    /// `changed` says when each routine last changed when it runs, and
    /// `tried` which occurrence of each the schedule last tried to run.
    /// With `bots_on`, a routine that the sweep is to move waits for it.
    pub(super) fn routines(
        model: &Model,
        changed: &BTreeMap<RoutineId, Changed>,
        home: HomeId,
        bots_on: bool,
        tried: &BTreeMap<RoutineId, u64>,
    ) -> Vec<(Routine, u64)> {
        model
            .routines()
            .filter(|routine| routine.home == home)
            .filter(|routine| !bots_on || bots::rule(model, routine).is_none())
            .map(|routine| {
                let after = after(model, changed, routine);
                let tried = tried.get(&routine.id).copied().unwrap_or(0);
                (routine.clone(), after.max(tried))
            })
            .collect()
    }

    /// When a cloud home that stops must next be up, from the log as it
    /// stands: at once if a turn the stop left open is to go on, unless it
    /// waits for the user at a gate; otherwise at the next occurrence the
    /// schedule hasn't tried.
    pub(super) async fn last_alarm(
        home: &Home,
        tried: &BTreeMap<RoutineId, u64>,
    ) -> Option<u64> {
        // The home applies its own records only as it reads them back, which
        // the stop can outrun. Reading the log here counts a routine it wrote
        // just before.
        if let Err(error) = home.log.catch_up().await {
            tracing::warn!("Failed to read the log as the home stops: {error}");
        }
        let id = home.id();
        let now = time::now_ms();
        home.log.read_routines(|model, changed| {
            let mut chats = model.chats();
            let open = chats
                .any(|chat| chat.home == id && plan::goes_on(model, &chat.id));
            if open {
                return Some(now);
            }
            let routines = routines(model, changed, id, home.bots, tried);
            due(&routines, now).alarm
        })
    }

    /// After when `routine`'s occurrences count, from the model and when
    /// each routine last changed when it runs.
    pub(super) fn after(
        model: &Model,
        changed: &BTreeMap<RoutineId, Changed>,
        routine: &Routine,
    ) -> u64 {
        let last_run = model.last_run(&routine.id);
        let changed = changed.get(&routine.id).map(|changed| changed.at);
        counts_after(routine, last_run, changed)
    }

    /// The nearest occurrence of `routine` after `from` if `later`, else at
    /// or before it, in unix milliseconds, if the routine is on.
    pub(super) fn occurrence(
        routine: &Routine,
        from: u64,
        later: bool,
    ) -> Option<u64> {
        if !routine.enabled || routine.deleted {
            return None;
        }
        match &*routine.schedule {
            Schedule::At { at } => {
                let fits = if later { *at > from } else { *at <= from };
                fits.then_some(*at)
            }
            Schedule::Cron { expr, tz } => {
                let cron = Cron::from_str(expr).ok()?;
                let tz = TimeZone::get(tz).ok()?;
                let from = i64::try_from(from).ok()?;
                let from = Timestamp::from_millisecond(from).ok()?;
                let at = match later {
                    true => cron.next(from, &tz),
                    false => cron.last(from, &tz),
                }?;
                u64::try_from(at.as_millisecond()).ok()
            }
            Schedule::Unknown => None,
        }
    }

    /// What a request that sends a routine's prompt is in the log.
    #[derive(Clone, Copy, Debug)]
    pub(super) enum Mark {
        /// The run of the occurrence at this time, in unix milliseconds.
        Run(u64),
        /// A try by hand, which is no run: of a routine that is off.
        Trial,
    }

    /// Writes the request that sends `routine`'s prompt, as the home's own,
    /// marked as `mark` says: in the routine's chat while that is live, and
    /// otherwise in a new chat, which a routine that repeats and posts in
    /// one chat then keeps ([`keep_made_chat`]). With bots on, a routine that
    /// repeats, or was made in a bot, runs only in its bot: one whose bot
    /// is gone runs nowhere, and waits for the sweep. Returns the asks to
    /// run it that the request answered.
    ///
    /// A run or try by hand, of ask `asked`, acks in the same append every
    /// ask of the routine that waits, so that asks read together make one
    /// request and no restart answers them again; once `asked` is answered,
    /// it writes nothing. The scheduler and the routine lane write at once, and
    /// neither sees the other's run until the log has it, so a scheduled
    /// run leaves the routine to the run by hand that an ask waits for.
    pub(super) async fn fire(
        home: &Home,
        routine: &Routine,
        mark: Mark,
        asked: Option<RecordRef>,
    ) -> Result<Vec<(RecordRef, Outcome)>, AppendError> {
        let home_id = home.id();
        let (run, trial) = match mark {
            Mark::Run(at) => {
                let run = RoutineRun {
                    routine: routine.id,
                    at,
                };
                (Some(run), None)
            }
            Mark::Trial => (None, Some(routine.id)),
        };
        let request = |chat: Option<ChatId>| Body::Request {
            home: home_id,
            chat,
            request: run_request(routine, chat),
            run,
            trial,
        };
        let mut answered = Vec::new();
        let mut in_bot = false;
        let written = home
            .log
            .append_if(|model| {
                let asks = asks(model, home_id, routine.id);
                let runs =
                    asked.map_or(asks.is_empty(), |re| asks.contains(&re));
                if !runs {
                    return Vec::new();
                }
                in_bot = home.bots && bots::runs_in_bot(model, routine);
                let live = |chat: &ChatId| is_live_chat(model, home_id, chat);
                let chat = match routine.posts_to(live) {
                    RoutineChat::Same(SameChat::Existing(chat)) => Some(chat),
                    RoutineChat::Same(SameChat::New(_)) =>
                        made_chat(home, model, routine),
                    RoutineChat::Fresh => None,
                };
                if in_bot && chat.is_none() {
                    return Vec::new();
                }
                // Scheduled runs keep their normal occurrence and let
                // the chat lane show a failed turn. Answer a manual run
                // directly when the account already bars its route.
                if asked.is_some() && home.tap.enforces_tee_only() {
                    let rules = Rules::of(home);
                    let found = chat.and_then(|id| model.chat(&id));
                    let authorized = match found {
                        Some(chat) => {
                            let chosen =
                                rules.turn_model(model, chat.model.as_ref());
                            rules.authorize(chat, &chosen)
                        }
                        None => rules
                            .new_chat_model(model, None, false)
                            .map(|(_, level)| level),
                    };
                    if let Ok(level) = authorized
                        && let Err(why) = home.tap.check_lock(model, level)
                    {
                        let refused = Answers::refused(asks, why);
                        answered = refused.answered;
                        return refused.bodies;
                    }
                }
                answered =
                    asks.into_iter().map(|re| (re, Outcome::Done)).collect();
                let acks = answered.iter().map(|(re, outcome)| Body::Ack {
                    re: *re,
                    outcome: outcome.clone(),
                    cut: false,
                });
                let request = request(chat);
                note_made_chat(home, routine, &request);
                iter::once(request).chain(acks).collect()
            })
            .await;
        // Each record applies on its own, so the acks stand whatever the
        // log says of the request.
        match written {
            Ok(_) => (),
            // The log refuses a request in a chat whose deletion the home
            // hadn't read yet, so it is written once more, marked the same,
            // in a new chat, unless the routine runs only in its bot.
            Err(AppendError::Rejected(Rejection::ChatDeleted)) if !in_bot => {
                let request = request(None);
                note_made_chat(home, routine, &request);
                home.log.append(vec![request]).await?;
            }
            Err(AppendError::Rejected(rejection)) => {
                let id = routine.id;
                tracing::warn!("Routine {id} didn't run: {rejection}");
            }
            Err(error) => return Err(error),
        }
        Ok(answered)
    }

    /// The chat that an earlier run made for `routine`, which the routine
    /// doesn't name yet, if the log has it or a request for it.
    fn made_chat(
        home: &Home,
        model: &Model,
        routine: &Routine,
    ) -> Option<ChatId> {
        let made = home.made_chats.lock().unwrap().get(&routine.id).copied();
        let made = made.filter(|made| made.was == routine.chat)?;
        let asked_for = || {
            let mut pending = model.pending(&routine.home);
            pending.any(|p| p.request.creates() == Some(made.chat))
        };
        let exists = model.chat(&made.chat).is_some() || asked_for();
        exists.then_some(made.chat)
    }

    /// Notes the chat that `request`, which runs `routine`, makes, if it
    /// makes one, for a routine that repeats and posts in one chat. If the
    /// log refuses the request, the note stands for a chat that never
    /// comes, and the next run's replaces it.
    fn note_made_chat(home: &Home, routine: &Routine, request: &Body) {
        let Body::Request { request, .. } = request else {
            return;
        };
        // A run that makes a chat found none live.
        let fresh = routine.posts_to(|_| false) == RoutineChat::Fresh;
        if let Some(chat) = request.creates()
            && bots::repeats(routine)
            && !fresh
        {
            let was = routine.chat;
            let made = MadeChat { chat, was };
            home.made_chats.lock().unwrap().insert(routine.id, made);
        }
    }

    /// The asks to run routine `id` that `home` hasn't answered. One that
    /// names a chat is refused, not run.
    fn asks(model: &Model, home: HomeId, id: RoutineId) -> Vec<RecordRef> {
        model
            .pending(&home)
            .filter(|pending| pending.chat.is_none())
            .filter(|pending| match &pending.request {
                Request::RunRoutine { routine } => *routine == id,
                _ => false,
            })
            .map(|pending| pending.re)
            .collect()
    }

    /// The request that runs `routine` in `chat`, or else in a new chat:
    /// its prompt, as a message in its time zone, which only a repeating
    /// routine has.
    pub(super) fn run_request(
        routine: &Routine,
        chat: Option<ChatId>,
    ) -> Request {
        let text = routine.prompt.clone();
        let attachments = Vec::new();
        let tz = match &*routine.schedule {
            Schedule::Cron { tz, .. } => Some(tz.clone()),
            Schedule::At { .. } | Schedule::Unknown => None,
        };
        match chat {
            Some(_) => Request::Send {
                text,
                attachments,
                tz,
                after_stop: None,
                continues: false,
            },
            None => Request::NewChat {
                chat: ChatId::from_rng(&mut SysRng::new()),
                text,
                attachments,
                model: None,
                effort: None,
                names_effort: false,
                tz,
                opening: None,
                outside_confirmed: false,
            },
        }
    }

    /// `at`, a time to run once, in unix milliseconds: as its offset says,
    /// or else in `zone`.
    pub(super) fn once_at(at: &str, zone: TimeZone) -> Result<u64, String> {
        let invalid = |e: jiff::Error| format!("Invalid `at`: {e}");
        let at = match at.parse::<Timestamp>() {
            Ok(at) => at,
            Err(_) => {
                let at = at.parse::<DateTime>().map_err(invalid)?;
                at.to_zoned(zone).map_err(invalid)?.timestamp()
            }
        };
        u64::try_from(at.as_millisecond())
            .map_err(|_| "`at` is before 1970".to_owned())
    }

    /// Changes something, so it waits for approval when the mode asks.
    pub(super) fn gate_in_ask(mode: Mode) -> Option<Gate> {
        match mode {
            Mode::Auto => None,
            Mode::Ask | Mode::Unknown => Some(Gate::Approval),
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use proptest::prelude::*;

    use super::*;

    fn routine(byte: u8, schedule: Schedule) -> Routine {
        Routine {
            id: RoutineId::from_array([byte; 16]),
            home: HomeId::from_array([0; 16]),
            schedule: schedule.into(),
            prompt: String::new(),
            name: None,
            chat: None,
            own_chat: None,
            enabled: true,
            auto: false,
            deleted: false,
            rest: Map::new(),
        }
    }

    fn ms(time: &str) -> u64 {
        time.parse::<Timestamp>().unwrap().as_millisecond() as u64
    }

    /// A run's message carries a repeating routine's time zone, and none
    /// for one that runs once, which keeps none.
    #[test]
    fn a_runs_message_carries_its_routines_zone() {
        let daily = Schedule::Cron {
            expr: "0 9 * * *".to_owned(),
            tz: "Europe/Berlin".to_owned(),
        };
        let once = Schedule::At { at: 1 };
        let zone = |schedule| match helpers::run_request(
            &routine(1, schedule),
            None,
        ) {
            Request::NewChat { tz, .. } => tz,
            request => panic!("Not a new chat: {request:?}"),
        };
        assert_eq!(zone(daily).as_deref(), Some("Europe/Berlin"));
        assert_eq!(zone(once), None);
    }

    /// What's due comes from the routines, after when their occurrences
    /// count, and the clock alone. Of a routine's occurrences due, only the
    /// latest runs, and the alarm counts what's due.
    #[test]
    fn due_routines_and_the_alarm() {
        let daily = Schedule::Cron {
            expr: "0 9 * * *".to_owned(),
            tz: "UTC".to_owned(),
        };
        let at = Schedule::At {
            at: ms("2026-11-13T12:00:00Z"),
        };
        let (daily, once) = (routine(1, daily), routine(2, at));
        let run = |routine: &Routine, at: &str| RoutineRun {
            routine: routine.id,
            at: ms(at),
        };
        // Both, with after when each one's occurrences count.
        let counted = |last_runs: [Option<&str>; 2], changed: &str| {
            let changed = Some(ms(changed));
            [&daily, &once]
                .into_iter()
                .zip(last_runs)
                .map(|(r, last)| {
                    (r.clone(), counts_after(r, last.map(ms), changed))
                })
                .collect::<Vec<_>>()
        };
        let fresh = counted([None, None], "2026-11-13T08:00:00Z");

        // Before either: nothing due, and the alarm at the first.
        let first = due(&fresh, ms("2026-11-13T08:30:00Z"));
        assert_eq!(first.runs, []);
        assert_eq!(first.alarm, Some(ms("2026-11-13T09:00:00Z")));

        // Past both: both due, and the alarm at the earlier, past.
        let late = ms("2026-11-13T13:00:00Z");
        let both = due(&fresh, late);
        let runs = [
            run(&daily, "2026-11-13T09:00:00Z"),
            run(&once, "2026-11-13T12:00:00Z"),
        ];
        assert_eq!(both.runs, runs);
        assert_eq!(both.alarm, Some(ms("2026-11-13T09:00:00Z")));

        // Each ran: the daily one is due again tomorrow, the one-off never.
        let last_runs =
            [Some("2026-11-13T09:00:00Z"), Some("2026-11-13T12:00:00Z")];
        let ran = counted(last_runs, "2026-11-13T08:00:00Z");
        let again = due(&ran, late);
        assert_eq!(again.runs, []);
        assert_eq!(again.alarm, Some(ms("2026-11-14T09:00:00Z")));

        // Down for three days: the latest occurrence missed runs, once.
        let woken = due(&ran, ms("2026-11-16T10:00:00Z"));
        assert_eq!(woken.runs, [run(&daily, "2026-11-16T09:00:00Z")]);

        // What came before a routine's last change isn't due, but a
        // one-off is due from its time until it runs.
        let changed = counted([None, None], "2026-11-13T12:30:00Z");
        assert_eq!(due(&changed, late).runs, [runs[1]]);

        // Off or deleted: never due.
        let off = Routine {
            enabled: false,
            ..once.clone()
        };
        let gone = Routine {
            deleted: true,
            ..once.clone()
        };
        let never = due(&[(off, 0), (gone, 0)], late);
        assert_eq!(
            never,
            Due {
                runs: Vec::new(),
                alarm: None,
            }
        );
    }

    /// The tool's `name` is made one line, without the characters that
    /// mislead, and cut at [`Routine::MAX_NAME_CHARS`]. One left out, or
    /// left empty, is none.
    #[test]
    fn a_routine_is_named_as_the_tool_says() {
        let home = HomeId::from_array([0; 16]);
        let named = |name: Option<&str>| {
            let mut input = json!({ "prompt": "Water", "cron": "0 9 * * *" });
            if let Some(name) = name {
                input["name"] = json!(name);
            }
            let input = serde_json::from_value(input).unwrap();
            let (routine, _) = CreateRoutine::routine(home, input, None)
                .expect("A valid routine");
            routine.name
        };
        let plants = Some("Water the plants".to_owned());
        assert_eq!(named(Some("Water the plants")), plants);
        assert_eq!(named(Some(" Water\n the\u{202E} plants ")), plants);
        let long = "a".repeat(Routine::MAX_NAME_CHARS + 1);
        let cut = "a".repeat(Routine::MAX_NAME_CHARS);
        assert_eq!(named(Some(&long)), Some(cut));
        assert_eq!(named(Some(" \n ")), None);
        assert_eq!(named(None), None);
    }

    /// A field name for a tool's input: one that names something about
    /// approvals or routines, or any.
    fn field() -> impl Strategy<Value = String> {
        let named = vec![
            "auto", "mode", "enabled", "deleted", "id", "home", "routine",
            "settings", "run",
        ];
        prop_oneof![
            prop::sample::select(named).prop_map(str::to_owned),
            "[a-z_]{1,8}",
        ]
    }

    /// Any JSON value, nested a few levels.
    fn any_json() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            any::<i64>().prop_map(Value::from),
            prop_oneof![Just("auto".to_owned()), "[a-z]{0,6}"]
                .prop_map(Value::from),
        ];
        leaf.prop_recursive(3, 16, 4, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..4)
                    .prop_map(Value::from),
                prop::collection::btree_map(field(), inner, 0..4)
                    .prop_map(|map| Value::Object(map.into_iter().collect())),
            ]
        })
    }

    proptest! {
        /// No input to `create_routine`, whatever fields it carries besides
        /// its own, makes a routine whose runs go ahead without asking.
        #[test]
        fn no_tool_input_makes_a_routine_auto(
            cron in any::<bool>(),
            extra in prop::collection::btree_map(field(), any_json(), 0..6),
        ) {
            let mut input = json!({ "prompt": "Pay the rent" });
            match cron {
                true => input["cron"] = json!("0 9 * * *"),
                false => input["at"] = json!("2026-11-14T09:00:00Z"),
            }
            let own = ["prompt", "name", "cron", "tz", "at", "chat"];
            for (field, value) in extra {
                if !own.contains(&field.as_str()) {
                    input[field] = value;
                }
            }
            let home = HomeId::from_array([0; 16]);
            let input = serde_json::from_value(input).unwrap();
            let (routine, _) = CreateRoutine::routine(home, input, None).unwrap();
            prop_assert!(!routine.auto);
        }
    }
}
