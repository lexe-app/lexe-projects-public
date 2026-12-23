//! Play a finished tape through Cloud's log and session. The chat, the
//! desktop connections and the browser all follow one clock.

use std::collections::VecDeque;

use futures_channel::{mpsc, oneshot};
use futures_util::{
    StreamExt,
    future::{self, Either},
    stream,
};
use lexe_bot_core::session::{
    BrowserControlState, BrowserFrameOutcome, BrowserViewState,
};

use super::*;
use crate::{
    desktop_view::DesktopStream,
    platform::{HTTP_TIMEOUT, HttpRequest, Method},
    tape::{
        ChatIndex, DesktopIndex, Entry, Index, Picture, PicturesIndex,
        Record as Event, read::Reader,
    },
};

mod chat;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DemoAction {
    Pause,
    Resume,
    Skip,
    Next,
}

/// A finished chat file, under its story's directory.
#[derive(Clone, Debug, Deserialize)]
pub struct Story {
    pub slug: String,
    pub title: String,
    pub chat: String,
}

pub fn stories() -> Vec<Story> {
    serde_json::from_str(include_str!("demo/stories.json"))
        .expect("The built-in story list")
}

pub enum Source {
    /// The page's own tapes directory.
    Web(String),
    #[cfg(test)]
    Delayed {
        files: BTreeMap<String, Vec<u8>>,
        path: String,
        delay: Duration,
    },
    /// Files keyed by slug and file name, separated by a slash.
    Memory(BTreeMap<String, Vec<u8>>),
}

impl Source {
    fn fetch(
        &self,
        ctx: &Ctx,
        slug: &str,
        file: &str,
    ) -> BoxFuture<'static, Option<Vec<u8>>> {
        let path = format!("{slug}/{file}");
        match self {
            #[cfg(test)]
            Self::Delayed {
                files,
                path: slow,
                delay,
            } => {
                let bytes = files.get(&path).cloned();
                let wait = (path == *slow).then(|| ctx.platform.sleep(*delay));
                Box::pin(async move {
                    if let Some(wait) = wait {
                        wait.await;
                    }
                    bytes
                })
            }
            Self::Memory(files) =>
                Box::pin(future::ready(files.get(&path).cloned())),
            Self::Web(base) => {
                let response = ctx.platform.fetch(HttpRequest {
                    url: format!("{}/{path}", base.trim_end_matches('/')),
                    method: Method::Get,
                    headers: vec![],
                    body: None,
                    timeout: HTTP_TIMEOUT,
                    max_response_len: 64 << 20,
                });
                Box::pin(async move {
                    let response = response.await.ok()?;
                    (response.status == 200).then_some(response.body)
                })
            }
        }
    }
}

impl Client {
    /// A demo account, with one chat per story and no real backend.
    pub fn demo_from(
        platform: Arc<dyn Platform>,
        source: Source,
        stories: Vec<Story>,
    ) -> Self {
        let now = platform.now_ms();
        let mut world = World::seed_homes(now).world;
        let home = world.wake_cloud();
        world.pays = Pays::Here;
        world.shows_connectors = true;
        world.write(
            home.into(),
            now,
            Body::Memory(Memory {
                home,
                text: script::CLOUD_MEMORY.to_owned(),
                rest: Map::new(),
            }),
        );
        let mut queue = Vec::new();
        for story in stories {
            let chat = world.next_id();
            world.home(home).stories.insert(chat);
            world.write(
                home.into(),
                now,
                title(home, chat, story.title.clone()),
            );
            queue.push((chat, story));
        }
        let (tx, commands) = mpsc::unbounded();
        let player = Player {
            home,
            queue,
            source,
            commands,
        };
        let backend = FakeBackend {
            demo: Some(Arc::new(Demo {
                tx,
                pictures: Mutex::default(),
                player: Mutex::new(Some(player)),
            })),
            world: Arc::new(Mutex::new(world)),
            scenario: Scenario::Demo,
            lease: Arc::default(),
            kept: Arc::default(),
        };
        Self::with_backend(platform, Session::Starting, Box::new(backend))
    }
}

fn title(home: HomeId, chat: ChatId, title: String) -> Body {
    Body::Chat {
        chat,
        home,
        title,
        model: None,
        effort: None,
        level: None,
        re: None,
    }
}

pub(super) struct Demo {
    tx: mpsc::UnboundedSender<Command>,
    pictures: Mutex<Option<PictureQueue>>,
    player: Mutex<Option<Player>>,
}

struct PictureQueue {
    chat: ChatId,
    tx: mpsc::UnboundedSender<Command>,
    loading: bool,
}

impl Ctx {
    pub(super) fn demo_picture(
        self,
        home: HomeId,
        chat: ChatId,
        request: u64,
        after: Option<u64>,
    ) -> BoxFuture<'static, ()> {
        let (answer, answered) = oneshot::channel();
        let loading = self.demo.upgrade().is_some_and(|demo| {
            let pictures = demo.pictures.lock().unwrap();
            let Some(queue) = pictures.as_ref().filter(|q| q.chat == chat)
            else {
                return false;
            };
            let _ = queue.tx.unbounded_send(Command::Picture { answer, after });
            queue.loading
        });
        Box::pin(async move {
            // During a slow chat fetch the tape can't time out its own
            // asks yet. Let the view ask again without closing it.
            let result = if loading {
                let duration = Duration::from_millis(picture_wait());
                let wait = self.platform.sleep(duration);
                match future::select(answered, wait).await {
                    Either::Left((result, _)) => result,
                    Either::Right(_) => Ok(same(None)),
                }
            } else {
                answered.await
            };
            // Dropping a tape or failing to load it cancels its asks.
            let outcome =
                result.unwrap_or_else(|_| BrowserFrameOutcome::Closed {
                    why: "This story has ended".into(),
                });
            self.send(
                &mut self.lock(),
                home,
                ToClient::BrowserFrame { request, outcome },
            );
        })
    }
}

impl Demo {
    pub(super) fn send(&self, command: Command) {
        if let Err(err) = self.tx.unbounded_send(command)
            && let Command::Desktop(answer) = err.into_inner()
        {
            helpers::no_desktop(answer);
        }
    }

    fn picture_asks(&self, chat: ChatId) -> mpsc::UnboundedReceiver<Command> {
        let (tx, rx) = mpsc::unbounded();
        *self.pictures.lock().unwrap() = Some(PictureQueue {
            chat,
            tx,
            loading: true,
        });
        rx
    }

    pub(super) fn take(&self) -> Option<Player> {
        self.player.lock().unwrap().take()
    }
}

pub(super) enum Command {
    Control(DemoAction),
    Desktop(DesktopAnswer<DesktopStream>),
    Picture {
        answer: oneshot::Sender<BrowserFrameOutcome>,
        after: Option<u64>,
    },
}

pub(super) struct Player {
    home: HomeId,
    queue: Vec<(ChatId, Story)>,
    source: Source,
    commands: mpsc::UnboundedReceiver<Command>,
}

impl Player {
    pub(super) async fn play(mut self, ctx: Ctx) {
        for (chat, story) in self.queue {
            // The seeded chat can be opened before its tape arrives.
            let Some(pictures) =
                ctx.demo.upgrade().map(|demo| demo.picture_asks(chat))
            else {
                return;
            };
            let Some(mut tape) =
                Tape::load(&ctx, self.home, chat, &story, &self.source).await
            else {
                unavailable(&ctx, self.home, chat, &story);
                continue;
            };
            if let Some(client) = ctx.client.upgrade() {
                let now = ctx.platform.now_ms();
                let effects = client
                    .update_account(|a| a.state.open_chat(Some(chat), now));
                client.run(effects.unwrap_or_default());
            }
            match tape
                .play(&ctx, &self.source, &mut self.commands, pictures)
                .await
            {
                Err(End::Closed) => return,
                Ok(()) => (),
                Err(End::Failed) => unavailable(&ctx, self.home, chat, &story),
            }
        }
    }
}

fn unavailable(ctx: &Ctx, home: HomeId, chat: ChatId, story: &Story) {
    ctx.write(
        home,
        title(home, chat, format!("{} (can't play)", story.title)),
    );
}

enum End {
    Closed,
    Failed,
}

struct Tape {
    index: ChatIndex,
    starts: Vec<u32>,
    entries: VecDeque<Entry>,
    chat: chat::Chat,
    // Step and connection numbers are zero-based here, one-based on disk.
    step: usize,
    // Before the first viewer joins, and after Skip, fetch for the
    // expected connection. Once open, only actual viewers need parts.
    initial: Option<usize>,
    parts: BTreeMap<String, Option<Vec<Entry>>>,
    requested: BTreeSet<String>,
    viewers: Vec<Viewer>,
    waiting: Vec<DesktopAnswer<DesktopStream>>,
    asks: Vec<Ask>,
}

struct Viewer {
    connection: usize,
    step: usize,
    sent: usize,
    tx: mpsc::UnboundedSender<Vec<u8>>,
    skip: oneshot::Sender<()>,
}

struct Ask {
    answer: oneshot::Sender<BrowserFrameOutcome>,
    after: Option<u64>,
    due: u64,
}

/// Time spent paused does not count. On native platforms use the clock
/// that drives the platform's sleeps, including in paused-time tests.
struct Clock {
    #[cfg(not(target_arch = "wasm32"))]
    start: tokio::time::Instant,
    at: u32,
    since: Option<u64>,
}

impl Clock {
    fn now(&self, _ctx: &Ctx) -> u64 {
        #[cfg(target_arch = "wasm32")]
        {
            _ctx.platform.now_ms()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.start.elapsed().as_millis() as u64
        }
    }

    fn advance(&mut self, now: u64, end: u32) {
        if let Some(since) = &mut self.since {
            let elapsed = now.saturating_sub(*since);
            self.at = (u64::from(self.at) + elapsed).min(u64::from(end)) as u32;
            *since = now;
        }
    }
}

fn safe(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name.bytes().all(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.')
        })
}

fn read(bytes: &[u8]) -> Option<(Index, Vec<Entry>)> {
    let (index, reader) = Reader::open(bytes).ok()?;
    Some((index, reader.collect::<Result<_, _>>().ok()?))
}

/// Repeat a thinking run before the client counts 20 seconds of silence.
const PULSE_MS: u64 = 15_000;

type Loaded = (String, Option<Vec<Entry>>);

impl Tape {
    async fn load(
        ctx: &Ctx,
        home: HomeId,
        chat: ChatId,
        story: &Story,
        source: &Source,
    ) -> Option<Self> {
        if !safe(&story.slug) || !safe(&story.chat) {
            return None;
        }
        let bytes = source.fetch(ctx, &story.slug, &story.chat).await?;
        let (Index::Chat(index), entries) = read(&bytes)? else {
            return None;
        };
        let mut names = BTreeSet::from([&story.chat]);
        let mut starts = Vec::new();
        for entry in &entries {
            if entry.at_ms > index.played_ms {
                return None;
            }
            if let Event::Step(step) = entry.record {
                if usize::from(step.index) != starts.len() + 1
                    || starts.last().is_some_and(|ms| *ms >= entry.at_ms)
                {
                    return None;
                }
                starts.push(entry.at_ms);
            }
        }
        if index.slug != story.slug
            || index.title != story.title
            || starts.is_empty()
            || starts.len() != index.steps.len()
            || !index.steps.iter().enumerate().all(|(i, step)| {
                step.desktop.len() == i + 1
                    && step
                        .desktop
                        .iter()
                        .chain(&step.pictures)
                        .all(|name| safe(name) && names.insert(name))
            })
            || !chat::valid(&entries)
        {
            return None;
        }
        Some(Self {
            index,
            starts,
            entries: entries.into(),
            chat: chat::Chat::new(home, chat),
            step: 0,
            initial: Some(0),
            parts: BTreeMap::new(),
            requested: BTreeSet::new(),
            viewers: Vec::new(),
            waiting: Vec::new(),
            asks: Vec::new(),
        })
    }

    fn step_at(&self, at: u32) -> usize {
        self.starts
            .partition_point(|&start| start <= at)
            .saturating_sub(1)
    }

    async fn play(
        &mut self,
        ctx: &Ctx,
        source: &Source,
        commands: &mut mpsc::UnboundedReceiver<Command>,
        pictures: mpsc::UnboundedReceiver<Command>,
    ) -> Result<(), End> {
        if let Some(demo) = ctx.demo.upgrade()
            && let Some(queue) = demo.pictures.lock().unwrap().as_mut()
        {
            queue.loading = false;
        } else {
            return Err(End::Closed);
        }
        let mut commands = stream::select(commands, pictures);
        let mut clock = Clock {
            #[cfg(not(target_arch = "wasm32"))]
            start: tokio::time::Instant::now(),
            at: 0,
            since: None,
        };
        clock.since = Some(clock.now(ctx));
        let mut pulse = None;
        let (tx, mut loaded) = mpsc::unbounded();
        let end = self.index.played_ms;
        loop {
            let now = clock.now(ctx);
            clock.advance(now, end);
            let at = clock.at;
            self.chat.advance(ctx, &mut self.entries, at, false)?;
            if pulse.is_some_and(|due| now >= due) {
                self.chat.pulse(ctx);
                pulse = Some(now + PULSE_MS);
            }
            self.step = self.step_at(at);
            if self.prefetch(ctx, source, &tx, at).is_err() {
                self.chat.advance(ctx, &mut self.entries, end, true)?;
                return Err(End::Failed);
            }
            let mut next = self.entries.front().map_or(end, |e| e.at_ms);
            self.desktop(ctx, at, &mut next);
            self.pictures(at, now, &mut next);
            let due = self
                .asks
                .iter()
                .map(|a| a.due)
                .chain(pulse)
                .chain(
                    clock
                        .since
                        .filter(|_| next > at)
                        .map(|_| now + u64::from(next - at)),
                )
                .min();
            let timer: BoxFuture<'static, ()> = match due {
                Some(due) => ctx.platform.sleep(Duration::from_millis(
                    due.saturating_sub(clock.now(ctx)),
                )),
                None => Box::pin(future::pending()),
            };
            let event = future::select(commands.next(), loaded.next());
            let command = match future::select(event, timer).await {
                Either::Right(_) => continue,
                Either::Left((Either::Left((Some(command), _)), _)) => command,
                Either::Left((
                    Either::Right((Some((name, entries)), _)),
                    _,
                )) => {
                    self.parts.insert(name, entries);
                    continue;
                }
                _ => return Err(End::Closed),
            };
            let now = clock.now(ctx);
            clock.advance(now, end);
            match command {
                Command::Control(DemoAction::Pause) => {
                    clock.since = None;
                    self.chat.advance(
                        ctx,
                        &mut self.entries,
                        clock.at,
                        false,
                    )?;
                    self.chat.pulse(ctx);
                    pulse = Some(now + PULSE_MS);
                }
                Command::Control(DemoAction::Resume) => {
                    self.chat.pulse(ctx);
                    clock.since = Some(now);
                    pulse = None;
                }
                Command::Control(DemoAction::Skip) => {
                    // The command may have beaten a delayed timer.
                    let next = self.step_at(clock.at) + 1;
                    if let Some(&start) = self.starts.get(next) {
                        clock.at = start;
                        self.initial = Some(next);
                        for viewer in self.viewers.drain(..) {
                            let _ = viewer.skip.send(());
                        }
                        self.chat.advance(
                            ctx,
                            &mut self.entries,
                            start,
                            true,
                        )?;
                    }
                }
                Command::Control(DemoAction::Next) => {
                    self.chat.advance(ctx, &mut self.entries, end, true)?;
                    return Ok(());
                }
                Command::Desktop(answer) => {
                    self.waiting.push(answer);
                }
                Command::Picture { answer, after } if !answer.is_canceled() => {
                    self.asks.push(Ask {
                        answer,
                        after,
                        due: now + picture_wait(),
                    });
                }
                Command::Picture { .. } => (),
            }
        }
    }

    fn prefetch(
        &mut self,
        ctx: &Ctx,
        source: &Source,
        tx: &mpsc::UnboundedSender<Loaded>,
        at: u32,
    ) -> Result<(), End> {
        let ahead = usize::from(at >= self.starts[self.step]);
        // A late wake can cross more steps than we had prefetched. Only
        // continuing streams need the intervening parts. Each starts at
        // its first unsent step, which may differ between viewers.
        self.viewers
            .retain(|v| !v.tx.is_closed() && !v.skip.is_canceled());
        self.waiting.retain(|answer| !answer.is_canceled());
        let opening = if self.waiting.is_empty() {
            self.initial
        } else {
            Some(self.step)
        };
        let first = self
            .viewers
            .iter()
            .map(|v| v.step)
            .fold(self.step, usize::min);
        let last = (self.step + ahead).min(self.starts.len() - 1);
        for j in first..=last {
            let current_or_next = j >= self.step;
            let step = &self.index.steps[j];
            let number = (j + 1) as u8;
            let desktop = self
                .viewers
                .iter()
                .filter(|v| v.step <= j)
                .map(|v| v.connection)
                .chain(opening.filter(|_| current_or_next))
                .map(|k| {
                    (
                        &step.desktop[k],
                        Index::Desktop(DesktopIndex {
                            connection: (k + 1) as u8,
                            step: number,
                        }),
                    )
                });
            let pictures = step
                .pictures
                .iter()
                .filter(|_| current_or_next)
                .map(|name| {
                    (name, Index::Pictures(PicturesIndex { step: number }))
                });
            for (name, expected) in desktop.chain(pictures) {
                // Keep a failed prefetch until the part is due. A skip
                // may have left its connection behind before it finished.
                if j <= self.step && matches!(self.parts.get(name), Some(None))
                {
                    return Err(End::Failed);
                }
                if self.requested.contains(name) {
                    continue;
                }
                self.requested.insert(name.clone());
                let fetch = source.fetch(ctx, &self.index.slug, name);
                let name = name.clone();
                let tx = tx.clone();
                let end = self
                    .starts
                    .get(j + 1)
                    .copied()
                    .map_or(self.index.played_ms, |ms| ms.saturating_sub(1));
                // A picture part can repeat the last picture before its step.
                let start = match expected {
                    Index::Pictures(_) => 0,
                    _ => self.starts[j],
                };
                ctx.platform.spawn(Box::pin(async move {
                    let entries = fetch.await.and_then(|bytes| {
                        let (index, entries) = read(&bytes)?;
                        let in_step = entries
                            .iter()
                            .all(|e| (start..=end).contains(&e.at_ms));
                        (index == expected && in_step).then_some(entries)
                    });
                    let _ = tx.unbounded_send((name, entries));
                }));
            }
        }
        Ok(())
    }

    fn desktop(&mut self, ctx: &Ctx, at: u32, next: &mut u32) {
        if self
            .parts
            .contains_key(&self.index.steps[self.step].desktop[self.step])
        {
            for answer in self.waiting.drain(..) {
                self.initial = None;
                let (tx, rx) = mpsc::unbounded();
                let skip = ctx.play_desktop(answer, rx);
                self.viewers.push(Viewer {
                    connection: self.step,
                    step: self.step,
                    sent: 0,
                    tx,
                    skip,
                });
            }
        }
        self.viewers.retain_mut(|viewer| {
            let tx = &viewer.tx;
            while viewer.step <= self.step {
                let name =
                    &self.index.steps[viewer.step].desktop[viewer.connection];
                let Some(Some(entries)) = self.parts.get(name) else {
                    break;
                };
                for entry in &entries[viewer.sent..] {
                    if entry.at_ms > at {
                        *next = (*next).min(entry.at_ms);
                        return true;
                    }
                    if let Event::Rfb(chunk) = &entry.record
                        && tx.unbounded_send(chunk.clone()).is_err()
                    {
                        return false;
                    }
                    viewer.sent += 1;
                }
                viewer.step += 1;
                viewer.sent = 0;
            }
            true
        });
    }

    fn pictures(&mut self, at: u32, now: u64, next: &mut u32) {
        let entries = self.index.steps[self.step]
            .pictures
            .as_ref()
            .and_then(|name| self.parts.get(name)?.as_ref());
        let picture = entries.and_then(|entries| {
            let n = entries.partition_point(|e| e.at_ms <= at);
            if let Some(entry) = entries.get(n) {
                *next = (*next).min(entry.at_ms);
            }
            match &entries.get(n.checked_sub(1)?)?.record {
                Event::Picture(picture) => Some(picture),
                _ => None,
            }
        });
        let fresh = |ask: &Ask| {
            picture.filter(|p| ask.after.is_none_or(|after| p.head.seq > after))
        };
        let ready = self
            .asks
            .extract_if(.., |ask| now >= ask.due || fresh(ask).is_some());
        for ask in ready {
            let outcome = match fresh(&ask) {
                Some(Picture { head, jpeg }) => BrowserFrameOutcome::Frame {
                    seq: head.seq,
                    width: head.width,
                    height: head.height,
                    view: head.view.clone(),
                    data: jpeg.clone(),
                },
                _ => same(picture),
            };
            let _ = ask.answer.send(outcome);
        }
    }
}

fn same(picture: Option<&Picture>) -> BrowserFrameOutcome {
    let view = picture.map(|p| p.head.view.clone()).unwrap_or_else(|| {
        BrowserViewState::new(None, "", BrowserControlState::None, false)
    });
    BrowserFrameOutcome::Same { view }
}

fn picture_wait() -> u64 {
    if cfg!(test) {
        300
    } else {
        BrowserFrameOutcome::WAIT_SECS * 1_000
    }
}
