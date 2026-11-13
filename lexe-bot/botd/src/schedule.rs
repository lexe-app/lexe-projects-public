//! Routines: prompts a home runs on a schedule. A routine lives in the log
//! as its latest `routine` record, from a device's `routine` request or
//! from the agent's own tools.
//!
//! The home fires each routine while it is up, by writing the routine's
//! request as its own, which it then answers as any other. A one-off
//! routine is turned off as it fires. A cloud home leaves its next alarm
//! with the backend whenever it changes, and before it stops, so that the
//! backend wakes it then. Unless the settings allow unattended work,
//! nothing fires.

use std::{collections::BTreeMap, str::FromStr, sync::Arc, time::Duration};

use async_trait::async_trait;
use jiff::{Timestamp, tz::TimeZone};
use lexe_bot_agent::tools::{Tool, ToolContext, ToolError};
use lexe_bot_core::{
    ids::{ChatId, HomeId, RoutineId},
    log::{
        Body, Gate, Mode, Request, Routine, Schedule,
        model::{Model, PendingRequest},
    },
};
use lexe_crypto::rng::SysRng;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    cron::Cron,
    home::Home,
    log::{AppendError, HomeLog},
    plan::Answers,
    start::Place,
    time,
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

/// What the schedule does at an instant, from the routines, their last
/// runs and the clock alone.
#[derive(Debug, Eq, PartialEq)]
pub struct Due {
    /// The routines to fire now.
    pub fire: Vec<RoutineId>,
    /// When the home must next be up, in unix milliseconds: the earliest
    /// occurrence not yet run, which is now or past while one is due.
    pub alarm: Option<u64>,
}

/// What of `routines` is due at `now`, and the next alarm. A routine's
/// occurrences after its last run, or after `since` if it has none, are due
/// once their time comes.
pub fn due(
    routines: &[Routine],
    last_runs: &BTreeMap<RoutineId, u64>,
    since: u64,
    now: u64,
) -> Due {
    let next = |routine: &Routine| {
        let after = last_runs.get(&routine.id).copied().unwrap_or(since);
        next_fire(routine, after)
    };
    let fire = routines
        .iter()
        .filter(|routine| next(routine).is_some_and(|at| at <= now))
        .map(|routine| routine.id)
        .collect();
    let alarm = routines.iter().filter_map(next).min();
    Due { fire, alarm }
}

/// Fires each of the home's routines as it comes due, for as long as the
/// home runs, and on a cloud home leaves the next alarm with the backend.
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
    let cloud = matches!(home.place, Place::Cloud { .. });
    let mut applied = home.log.subscribe();
    // TODO(ai): Each routine's last run from the model, once a routine's
    // requests say which run they are, so that a home that wakes fires what
    // came due while it slept.
    let since = time::now_ms();
    let mut last_runs = BTreeMap::new();
    let mut alarm = Alarm::default();
    while home.log.halted().is_none() {
        let routines =
            home.log.read(|model| helpers::routines(model, home.id()));
        let now = time::now_ms();
        let due = due(&routines, &last_runs, since, now);

        // The alarm counts what is due, so that a home that dies while
        // firing is woken to fire it.
        let left = !cloud || alarm.leave(&home, due.alarm).await;
        for routine in routines.iter().filter(|r| due.fire.contains(&r.id)) {
            let id = routine.id;
            tracing::info!("Routine {id} fires");
            // A one-off routine is off even if its request was refused.
            if let Err(error) = helpers::fire(&home, routine).await {
                tracing::warn!("Routine {id} didn't fire: {error}");
            }
            last_runs.insert(id, now);
        }
        if !due.fire.is_empty() {
            continue;
        }

        let wait = due.alarm.map_or(MAX_WAIT, |at| {
            Duration::from_millis(at.saturating_sub(now)).min(MAX_WAIT)
        });
        let wait = if left { wait } else { wait.min(RETRY) };
        tokio::select! {
            () = tokio::time::sleep(wait) => (),
            _ = applied.changed() => (),
            () = home.log.halts() => (),
            () = home.stopped() => {
                if cloud {
                    alarm.leave(&home, due.alarm).await;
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

impl CreateRoutine {
    /// Creates the routine `input` asks for.
    async fn create(&self, input: Value) -> Result<String, String> {
        let input = helpers::input::<CreateInput>(input)?;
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
impl Tool for CreateRoutine {
    fn name(&self) -> &str {
        "create_routine"
    }

    fn description(&self) -> &str {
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
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.create(input).await.map_err(ToolError::Failed)
    }
}

impl ListRoutines {
    /// Lists the home's routines.
    fn list(&self) -> String {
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
        Value::Array(routines).to_string()
    }
}

#[async_trait]
impl Tool for ListRoutines {
    fn name(&self) -> &str {
        "list_routines"
    }

    fn description(&self) -> &str {
        "List the routines scheduled here, with when each next runs."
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
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Ok(self.list())
    }
}

impl DeleteRoutine {
    /// Deletes the routine `input` names.
    async fn delete(&self, input: Value) -> Result<String, String> {
        let input = helpers::input::<DeleteInput>(input)?;
        let routine = self.0.get(&input.id).ok_or("No such routine")?;
        let deleted = Routine {
            deleted: true,
            ..routine
        };
        self.0.write(deleted).await?;
        Ok(format!("Deleted routine {}", input.id))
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
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.delete(input).await.map_err(ToolError::Failed)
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

    /// Writes `routine`'s request as the home's own, turning a one-off routine
    /// off in the same append.
    pub(super) async fn fire(
        home: &Home,
        routine: &Routine,
    ) -> Result<(), AppendError> {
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

    /// A call's input, as `T`.
    pub(super) fn input<T: DeserializeOwned>(
        input: Value,
    ) -> Result<T, String> {
        serde_json::from_value(input).map_err(|e| format!("Invalid input: {e}"))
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

    use super::*;

    fn routine(byte: u8, schedule: Schedule) -> Routine {
        Routine {
            id: RoutineId::from_array([byte; 16]),
            home: HomeId::from_array([0; 16]),
            schedule,
            prompt: String::new(),
            chat: None,
            enabled: true,
            deleted: false,
        }
    }

    fn ms(time: &str) -> u64 {
        time.parse::<Timestamp>().unwrap().as_millisecond() as u64
    }

    /// What's due comes from the routines, their last runs and the clock,
    /// and the alarm counts what's due.
    #[test]
    fn due_routines_and_the_alarm() {
        let daily = Schedule::Cron {
            expr: "0 9 * * *".to_owned(),
            tz: "UTC".to_owned(),
        };
        let at = Schedule::At {
            at: ms("2026-11-13T12:00:00Z"),
        };
        let routines = [routine(1, daily), routine(2, at)];
        let since = ms("2026-11-13T08:00:00Z");
        let none = BTreeMap::new();

        // Before either: nothing due, and the alarm at the first.
        let early = ms("2026-11-13T08:30:00Z");
        let first = due(&routines, &none, since, early);
        assert_eq!(first.fire, []);
        assert_eq!(first.alarm, Some(ms("2026-11-13T09:00:00Z")));

        // Past both: both due, and the alarm at the earlier, past.
        let late = ms("2026-11-13T13:00:00Z");
        let both = due(&routines, &none, since, late);
        assert_eq!(both.fire, [routines[0].id, routines[1].id]);
        assert_eq!(both.alarm, Some(ms("2026-11-13T09:00:00Z")));

        // The daily one ran at 9: due again tomorrow.
        let ran =
            BTreeMap::from([(routines[0].id, ms("2026-11-13T09:00:01Z"))]);
        let again = due(&routines[..1], &ran, since, late);
        assert_eq!(again.fire, []);
        assert_eq!(again.alarm, Some(ms("2026-11-14T09:00:00Z")));

        // Without a last run, what came before `since` isn't due.
        let later = ms("2026-11-13T10:00:00Z");
        let before = due(&routines[..1], &none, later, late);
        assert_eq!(before.fire, []);

        // Off or deleted: never due.
        let off = Routine {
            enabled: false,
            ..routines[1].clone()
        };
        let gone = Routine {
            deleted: true,
            ..routines[1].clone()
        };
        let never = due(&[off, gone], &none, since, late);
        assert_eq!(
            never,
            Due {
                fire: Vec::new(),
                alarm: None,
            }
        );
    }
}
