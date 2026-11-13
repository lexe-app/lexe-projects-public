//! Routines: prompts a home runs on a schedule. A routine lives in the log
//! as its latest `routine` record, from a device's `routine` request or
//! from the agent's own tools.
//!
//! The home fires each routine while it is up, by writing the routine's
//! request as its own, which it then answers as any other. A one-off
//! routine is turned off as it fires. A cloud home leaves its next alarm
//! with the backend whenever it changes, and before it stops, so that the
//! backend wakes it then. A home woken by its alarm fires what came due
//! since. Unless the settings allow unattended work, nothing fires.

use std::{str::FromStr, sync::Arc, time::Duration};

use async_trait::async_trait;
use jiff::{Timestamp, tz::TimeZone};
use lexe_bot_core::{
    ids::{ChatId, HomeId, RoutineId},
    log::{
        Body, Gate, Mode, Request, Routine, Schedule,
        model::{Model, PendingRequest},
    },
};
use lexe_crypto::rng::SysRng;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    agent::Tool, cron::Cron, home::Home, log::HomeLog, plan::Answers,
    start::Place, time,
};

/// Answers a `routine` request: the routine as it asks, or a refusal.
pub fn answer(
    model: &Model,
    home: HomeId,
    pending: &PendingRequest,
) -> Answers {
    let Request::Routine(routine) = &pending.request else {
        return Answers::refused([pending.re], "Not a routine request");
    };
    match helpers::check(model, home, routine) {
        Ok(()) => {
            let body = Body::Routine {
                routine: routine.clone(),
                re: Some(pending.re),
            };
            Answers::done(pending.re, vec![body])
        }
        Err(why) => Answers::refused([pending.re], &why),
    }
}

/// When `routine` next fires after `after`, in unix milliseconds, if it is
/// on. A one-off routine is due from its time until it fires.
pub fn next_fire(routine: &Routine, after: u64) -> Option<u64> {
    if !routine.enabled || routine.deleted {
        return None;
    }
    match &routine.schedule {
        Schedule::At { at } => Some(*at),
        Schedule::Cron { expr, tz } => {
            let cron = Cron::from_str(expr).ok()?;
            let tz = TimeZone::get(tz).ok()?;
            let after = Timestamp::from_millisecond(after as i64).ok()?;
            let next = cron.next(after, &tz)?;
            u64::try_from(next.as_millisecond()).ok()
        }
        Schedule::Unknown => None,
    }
}

/// Fires each of the home's routines as it comes due, for as long as the
/// home runs. `alarm`, in unix seconds, is the alarm the backend held for
/// the home when it started.
pub async fn run(home: Arc<Home>, alarm: Option<u64>) {
    const MAX_WAIT: Duration = Duration::from_secs(60);
    let cloud = matches!(home.place, Place::Cloud { .. });
    let mut applied = home.log.subscribe();
    // Occurrences after the watermark fire, which on a cloud home woken by
    // its alarm include those due since the alarm.
    let now = time::now_ms();
    let mut watermark = match (cloud, alarm) {
        (true, Some(alarm)) => (alarm * 1000).saturating_sub(1).min(now),
        _ => now,
    };
    let mut alarm_left = None;
    while home.log.halted().is_none() {
        let routines =
            home.log.read(|model| helpers::routines(model, home.id()));
        let now = time::now_ms();
        let due = routines
            .iter()
            .filter(|routine| {
                next_fire(routine, watermark).is_some_and(|at| at <= now)
            })
            .collect::<Vec<_>>();
        let next = routines
            .iter()
            .filter(|routine| !due.contains(routine))
            .filter_map(|routine| next_fire(routine, now))
            .min();

        // A home that dies while firing would fire the same occurrences
        // again from its old alarm, so leave the alarm past them first.
        if cloud && alarm_left != Some(next) {
            helpers::leave_alarm(&home, next).await;
            alarm_left = Some(next);
        }
        for routine in &due {
            let id = routine.id;
            tracing::info!("Routine {id} fires");
            // A one-off routine is off even if its request was refused.
            if let Err(error) = helpers::fire(&home, routine).await {
                tracing::warn!("Routine {id} didn't fire: {error}");
            }
        }
        watermark = now;

        // The wall clock may jump, as when the machine sleeps, so wake at
        // least each minute.
        let wait = next.map_or(MAX_WAIT, |at| {
            Duration::from_millis(at.saturating_sub(now)).min(MAX_WAIT)
        });
        tokio::select! {
            () = tokio::time::sleep(wait) => (),
            _ = applied.changed() => (),
            () = home.log.halts() => (),
            () = home.stopped() => {
                if cloud {
                    helpers::leave_alarm(&home, next).await;
                }
                return;
            }
        }
    }
}

// --- Tools --- //

/// The routine tools: create, list and delete the home's routines.
pub fn tools(log: Arc<HomeLog>, home: HomeId) -> Vec<Arc<dyn Tool>> {
    let routines = Arc::new(Routines { log, home });
    vec![
        Arc::new(CreateRoutine(routines.clone())),
        Arc::new(ListRoutines(routines.clone())),
        Arc::new(DeleteRoutine(routines)),
    ]
}

/// What the routine tools share.
struct Routines {
    log: Arc<HomeLog>,
    home: HomeId,
}

struct CreateRoutine(Arc<Routines>);
struct ListRoutines(Arc<Routines>);
struct DeleteRoutine(Arc<Routines>);

#[derive(Deserialize)]
struct CreateInput {
    prompt: String,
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
        let body = Body::Routine { routine, re: None };
        self.log
            .append(vec![body])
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
}

#[async_trait]
impl Tool for CreateRoutine {
    fn name(&self) -> &'static str {
        "create_routine"
    }

    fn description(&self) -> &'static str {
        "Schedule a prompt to run later, once or repeatedly, even when nobody \
         is here. Give either `cron` (with `tz`) or `at`. Each run posts the \
         prompt to `chat`, or to a new chat if none is given."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "prompt": {
                    "type": "string",
                    "description": "What to do each time it runs.",
                },
                "cron": {
                    "type": "string",
                    "description": "Repeats: minute hour day-of-month month \
                                    day-of-week, e.g. \"0 9 * * 1-5\".",
                },
                "tz": {
                    "type": "string",
                    "description": "The IANA time zone of `cron`, e.g. \
                                    \"Europe/Berlin\". UTC if omitted.",
                },
                "at": {
                    "type": "string",
                    "description": "Runs once, at this RFC 3339 time, e.g. \
                                    \"2026-11-14T09:00:00+01:00\".",
                },
                "chat": {
                    "type": "string",
                    "description": "The chat id to post in.",
                },
            },
            "required": ["prompt"],
        })
    }

    fn gate(&self, mode: Mode) -> Option<Gate> {
        helpers::gate_in_ask(mode)
    }

    async fn run(&self, input: &str) -> Result<String, String> {
        let input = serde_json::from_str::<CreateInput>(input)
            .map_err(|e| format!("Invalid input: {e}"))?;
        let schedule = match (input.cron, input.at) {
            (Some(expr), None) => Schedule::Cron {
                expr,
                tz: input.tz.unwrap_or_else(|| "UTC".to_owned()),
            },
            (None, Some(at)) => {
                let at = at
                    .parse::<Timestamp>()
                    .map_err(|e| format!("Invalid `at`: {e}"))?;
                Schedule::At {
                    at: u64::try_from(at.as_millisecond())
                        .map_err(|_| "`at` is before 1970")?,
                }
            }
            _ => return Err("Give either `cron` or `at`".to_owned()),
        };
        let routine = Routine {
            id: RoutineId::from_rng(&mut SysRng::new()),
            home: self.0.home,
            schedule,
            prompt: input.prompt,
            chat: input.chat,
            enabled: true,
            deleted: false,
        };
        self.0
            .log
            .read(|model| helpers::check(model, self.0.home, &routine))?;
        let next = next_fire(&routine, time::now_ms());
        let id = routine.id;
        self.0.write(routine).await?;
        let next = next
            .and_then(|at| Timestamp::from_millisecond(at as i64).ok())
            .map_or("never".to_owned(), |at| at.to_string());
        Ok(format!("Created routine {id}; it next runs at {next}"))
    }
}

#[async_trait]
impl Tool for ListRoutines {
    fn name(&self) -> &'static str {
        "list_routines"
    }

    fn description(&self) -> &'static str {
        "List the routines scheduled here, with when each next runs."
    }

    fn schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    fn gate(&self, _: Mode) -> Option<Gate> {
        None
    }

    async fn run(&self, _: &str) -> Result<String, String> {
        let now = time::now_ms();
        let routines = self.0.log.read(|model| {
            model
                .routines()
                .filter(|routine| routine.home == self.0.home)
                .map(|routine| {
                    let next = next_fire(routine, now)
                        .and_then(|at| {
                            Timestamp::from_millisecond(at as i64).ok()
                        })
                        .map(|at| at.to_string());
                    json!({
                        "id": routine.id,
                        "schedule": routine.schedule,
                        "prompt": routine.prompt,
                        "chat": routine.chat,
                        "enabled": routine.enabled,
                        "next": next,
                    })
                })
                .collect::<Vec<_>>()
        });
        Ok(Value::Array(routines).to_string())
    }
}

#[async_trait]
impl Tool for DeleteRoutine {
    fn name(&self) -> &'static str {
        "delete_routine"
    }

    fn description(&self) -> &'static str {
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

    fn gate(&self, mode: Mode) -> Option<Gate> {
        helpers::gate_in_ask(mode)
    }

    async fn run(&self, input: &str) -> Result<String, String> {
        let input = serde_json::from_str::<DeleteInput>(input)
            .map_err(|e| format!("Invalid input: {e}"))?;
        let routine = self.0.get(&input.id).ok_or("No such routine")?;
        let deleted = Routine {
            deleted: true,
            ..routine
        };
        self.0.write(deleted).await?;
        Ok(format!("Deleted routine {}", input.id))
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
        match &routine.schedule {
            Schedule::At { .. } => (),
            Schedule::Cron { expr, tz } => {
                Cron::from_str(expr).map_err(|e| e.to_string())?;
                TimeZone::get(tz)
                    .map_err(|_| format!("No such time zone: {tz}"))?;
            }
            Schedule::Unknown =>
                return Err("A schedule this home doesn't know".to_owned()),
        }
        if let Some(chat) = routine.chat
            && model.chat(&chat).is_none_or(|chat| chat.home != home)
        {
            return Err("No such chat on this home".to_owned());
        }
        Ok(())
    }

    /// The home's routines, unless the settings forbid unattended work.
    pub(super) fn routines(model: &Model, home: HomeId) -> Vec<Routine> {
        let unattended = model.settings().is_none_or(|s| s.unattended);
        if !unattended {
            return Vec::new();
        }
        model
            .routines()
            .filter(|routine| routine.home == home)
            .cloned()
            .collect()
    }

    /// Leaves an alarm with the backend at `at`, unix milliseconds, or clears
    /// it.
    pub(super) async fn leave_alarm(home: &Home, at: Option<u64>) {
        let at = at.map(|at| at / 1000);
        match home.backend.set_alarm(home.id(), at).await {
            Ok(()) => tracing::debug!("Alarm left at {at:?}"),
            Err(error) => tracing::warn!("Failed to leave the alarm: {error}"),
        }
    }

    /// Writes `routine`'s request as the home's own, turning a one-off routine
    /// off in the same append.
    pub(super) async fn fire(
        home: &Home,
        routine: &Routine,
    ) -> Result<(), crate::log::AppendError> {
        let text = routine.prompt.clone();
        let request = match routine.chat {
            Some(chat) => Request::Send {
                chat,
                text,
                attachments: Vec::new(),
            },
            None => Request::NewChat {
                chat: ChatId::from_rng(&mut SysRng::new()),
                home: home.id(),
                text,
                attachments: Vec::new(),
                model: None,
            },
        };
        let mut bodies = Vec::new();
        if let Schedule::At { .. } = routine.schedule {
            let off = Routine {
                enabled: false,
                ..routine.clone()
            };
            bodies.push(Body::Routine {
                routine: off,
                re: None,
            });
        }
        bodies.push(Body::Request { request, run: None });
        home.log.append(bodies).await?;
        Ok(())
    }

    /// Changes something, so it waits for approval when the mode asks.
    pub(super) fn gate_in_ask(mode: Mode) -> Option<Gate> {
        match mode {
            Mode::Auto => None,
            Mode::Ask | Mode::Unknown => Some(Gate::Approval),
        }
    }
}
