//! Incognito chats on the homes of [`Scenario::Incognito`]. A home takes a
//! chat's path a piece at a time and runs its turn from that path alone, as
//! a real one does. It keeps nothing of a chat between turns but the receipt
//! of a call that waits for an approval.
//!
//! [`Scenario::Incognito`]: super::Scenario::Incognito

use lexe_bot_core::session::{
    IncognitoEvent, IncognitoOutcome, IncognitoPath, IncognitoRefusal,
    IncognitoRequest, IncognitoRun,
};
use lexe_crypto::rng::RngExt;

use super::*;

/// What a home holds of its sessions' incognito chats.
#[derive(Default)]
pub(super) struct Held {
    /// What arrived of each path whose turn hasn't begun.
    paths: BTreeMap<NodeId, Vec<u8>>,
    /// The turn and the call that each receipt is for.
    receipts: BTreeMap<NodeId, (NodeId, NodeId)>,
    /// The running turns that `stop` interrupts.
    stopping: BTreeSet<NodeId>,
}

/// How a turn ends before its reply does.
enum Ended {
    Stopped,
    /// Its session ended, and nobody hears of the turn again.
    Lost,
}

/// A running turn, which commits nodes after `head`.
struct Turn {
    ctx: Ctx,
    home: HomeId,
    run: IncognitoRun,
    head: Option<NodeId>,
}

impl World {
    /// Has both homes offer incognito chats, this device paired with each,
    /// with "Bay Pro" listed and the lock on models outside a TEE off.
    pub(super) fn offer_incognito(&mut self, now: u64) {
        let cloud = self.wake_cloud();
        let laptop = self.pair_laptop();
        laptop.enforces_tee_only = true;
        let after = laptop.model.privacy().revision;
        for home in self.homes.values_mut() {
            home.incognito = Some(Held::default());
        }
        self.home(cloud).selects_model = true;
        let change = PrivacyChange::TeeOnly(false);
        let privacy = Privacy::V1 { after, change };
        self.write(self.device.writer, now, Body::Privacy(privacy));
    }
}

impl Ctx {
    /// Answers the requests that wait for `home`'s session, a moment later.
    pub(super) async fn answer_incognito(&self, home: HomeId) {
        self.platform.sleep(Self::DELTA_INTERVAL).await;
        let requests = self.client.upgrade().and_then(|client| {
            let take =
                |account: &mut Account| account.state.take_incognito(home);
            client.update_account(take)
        });
        for request in requests.unwrap_or_default() {
            self.take_incognito(home, request);
        }
    }

    fn take_incognito(&self, home: HomeId, request: IncognitoRequest) {
        let mut world = self.lock();
        let Some(held) = &mut world.home(home).incognito else {
            return;
        };
        let (transfer, run, answer) = match request {
            IncognitoRequest::Path {
                transfer,
                offset,
                data,
                last,
            } => {
                let path = held.paths.entry(transfer).or_default();
                path.truncate(offset);
                path.extend(data);
                let taken = path.len();
                let event = match last.then(|| refused_path(path)).flatten() {
                    Some(why) => {
                        held.paths.remove(&transfer);
                        IncognitoEvent::PathRefused { transfer, why }
                    }
                    None => IncognitoEvent::PathTaken { transfer, taken },
                };
                return self.send_incognito(&mut world, home, event);
            }
            IncognitoRequest::Run { transfer, run } => (transfer, run, None),
            IncognitoRequest::Approve {
                transfer,
                run,
                call,
                receipt,
                allow,
                sig,
            } => {
                if held.receipts.remove(&receipt) != Some((run.turn, call)) {
                    held.paths.remove(&transfer);
                    let why = IncognitoRefusal::Approval;
                    return self.refuse_incognito(&mut world, home, &run, why);
                }
                let approval = Payload::Approval { call, allow, sig };
                (transfer, run, Some(approval))
            }
            IncognitoRequest::Stop { turn, .. } => {
                held.receipts.retain(|_, (of, _)| *of != turn);
                held.stopping.insert(turn);
                return;
            }
            IncognitoRequest::Unknown => return,
        };

        let path = held.paths.remove(&transfer).unwrap_or_default();
        held.stopping.remove(&run.turn);
        let on_computer = world.home(home).on_computer();
        let path = match read_path(&path) {
            None => Err(IncognitoRefusal::Path),
            Some(_) if world.pool_micro(on_computer) <= 0 =>
                Err(IncognitoRefusal::NoCredit),
            Some(path) if said(&path).contains("no credit") =>
                Err(IncognitoRefusal::NoCredit),
            Some(path) => Ok(path),
        };
        match path {
            Ok(path) => {
                let turn = Turn {
                    ctx: self.clone(),
                    home,
                    run,
                    head: path.nodes.last().map(|node| node.id),
                };
                let turn = async move { turn.play(path, answer).await };
                self.platform.spawn(Box::pin(turn));
            }
            Err(why) => self.refuse_incognito(&mut world, home, &run, why),
        }
    }

    fn refuse_incognito(
        &self,
        world: &mut World,
        home: HomeId,
        run: &IncognitoRun,
        why: IncognitoRefusal,
    ) {
        let (chat, turn) = (run.chat, run.turn);
        let event = IncognitoEvent::Refused { chat, turn, why };
        self.send_incognito(world, home, event);
    }

    fn send_incognito(
        &self,
        world: &mut World,
        home: HomeId,
        event: IncognitoEvent,
    ) {
        self.send(world, home, ToClient::Incognito { event });
    }
}

impl Turn {
    /// How long a turn that browses reads the page, unless it is stopped: long
    /// enough to open the live view and look.
    const BROWSES: Duration = Duration::from_secs(60);

    /// Runs the turn of `path`, or goes on with it after `answer`, and says
    /// how it ended.
    async fn play(mut self, path: IncognitoPath, answer: Option<Payload>) {
        let words = said(&path);
        let played = match answer {
            Some(answer) => self.go_on(&path, answer).await,
            None => self.reply(&words).await,
        };
        // The run's private browser closes with it.
        let mut world = self.ctx.lock();
        world.home(self.home).tabs.remove(&self.run.chat);
        drop(world);
        let outcome = match played {
            Ok(outcome) => outcome,
            Err(Ended::Stopped) => IncognitoOutcome::Stopped,
            Err(Ended::Lost) => return,
        };
        self.finish(outcome);

        // The chat's first turn to end done titles it.
        let replied = |node: &Node| {
            matches!(&node.payload, Payload::User { .. })
                && node.id != self.run.turn
        };
        if outcome == IncognitoOutcome::Done && !path.nodes.iter().any(replied)
        {
            self.event(IncognitoEvent::Title {
                chat: self.run.chat,
                turn: self.run.turn,
                title: title(&words).to_owned(),
            });
        }
    }

    /// The reply that `words` ask for, as [`Ctx::reply`] decides it.
    async fn reply(&mut self, words: &str) -> Result<IncognitoOutcome, Ended> {
        if words.contains("disconnect") {
            self.say(Some(script::REASONING), script::FIRST_REPLY)
                .await?;
            return Err(self.lose_session().await);
        }
        if words.contains("fail") {
            self.say(None, "Working on it…").await?;
            let why = IncognitoRefusal::Turn;
            return Ok(IncognitoOutcome::Failed { why });
        }
        if words.contains("quick") || script::shirt_size(words).is_some() {
            self.say(None, script::QUICK_REPLY).await?;
        } else if words.contains("long") {
            self.say(None, &script::long_reply()).await?;
        } else if words.contains("picture") {
            self.say(None, "Let me find a few.").await?;
            let input = script::pictures();
            let (_, call) = self.call(Pictures::TOOL, &input, None).await?;
            let colors = script::MUGS.iter().map(|(_, color)| *color);
            self.result(&call, script::SHOWN, colors, false).await?;
            self.say(None, script::PICTURES_REPLY).await?;
        } else if words.contains("places") {
            self.say(None, script::PLACES_REPLY).await?;
            let input = script::places(false);
            let (_, call) = self.call(Places::TOOL, &input, None).await?;
            let shown = (1..=script::PLACES.len()).collect::<Vec<_>>();
            let output = json!({ "shown": shown }).to_string();
            let colors = script::PLACES.iter().map(|place| place.color);
            self.result(&call, &output, colors, false).await?;
        } else if words.contains("choose") {
            self.say(None, script::ASK_REPLY).await?;
            let input = script::question();
            let (_, call) = self.call(Question::TOOL, &input, None).await?;
            self.result(&call, script::ASKED, [], false).await?;
        } else if words.contains("browse") {
            self.browse().await?;
        } else {
            return self.look_at_notes().await;
        }
        Ok(IncognitoOutcome::Done)
    }

    /// Opens a shop's page in a tab of the run's own, which the live view shows
    /// until the run ends, and reads it for a while.
    async fn browse(&mut self) -> Result<(), Ended> {
        self.say(None, script::BROWSE_REPLY).await?;
        let (home, chat) = (self.home, self.run.chat);
        let tab = browser::Tab::new();
        self.ctx.lock().home(home).tabs.insert(chat, tab);
        let input = script::shop();
        let (_, call) = self.call("browser_open", &input, None).await?;
        self.result(&call, script::SHOP_OPENED, [], false).await?;

        let (_, call) = self.call("browser_read", "{}", None).await?;
        let mut left = Self::BROWSES;
        while !left.is_zero() {
            if self.stopped() {
                return Err(Ended::Stopped);
            }
            self.ctx.platform.sleep(Ctx::DELTA_INTERVAL).await;
            left = left.saturating_sub(Ctx::DELTA_INTERVAL);
        }
        self.result(&call, script::SHOP_READ, [], false).await?;
        self.say(None, script::BROWSED_REPLY).await
    }

    /// Lists the notes, then asks to write a summary of them.
    async fn look_at_notes(&mut self) -> Result<IncognitoOutcome, Ended> {
        self.say(Some(script::REASONING), script::FIRST_REPLY)
            .await?;
        let input = script::shell("ls -la ~/notes");
        let (_, call) = self.call("shell", &input, None).await?;
        self.result(&call, script::LISTING, [], false).await?;
        self.say(None, script::SECOND_REPLY).await?;
        let (input, gate) = (script::summary_call(), Some(Gate::Approval));
        let (call, _) = self.call("write_file", &input, gate).await?;

        let receipt = NodeId::from_rng(&mut SysRng::new());
        let mut world = self.ctx.lock();
        if let Some(held) = &mut world.home(self.home).incognito {
            held.receipts.insert(receipt, (self.run.turn, call));
        }
        Ok(IncognitoOutcome::Approval { call, receipt })
    }

    /// Commits the person's `answer` to the call that `path` ends with, then
    /// writes the file or doesn't, and replies.
    async fn go_on(
        &mut self,
        path: &IncognitoPath,
        answer: Payload,
    ) -> Result<IncognitoOutcome, Ended> {
        let allow = matches!(answer, Payload::Approval { allow: true, .. });
        let call = path.nodes.last().and_then(|node| match &node.payload {
            Payload::ToolCall { call, .. } => Some(call.clone()),
            _ => None,
        });
        let Some(call) = call else {
            let why = IncognitoRefusal::Approval;
            return Ok(IncognitoOutcome::Failed { why });
        };
        self.commit(NodeId::from_rng(&mut SysRng::new()), answer);
        let (output, reply) = match allow {
            true => (script::WROTE, script::SAVED_REPLY),
            false => ("The user denied this call.", script::DENIED_REPLY),
        };
        self.result(&call, output, [], !allow).await?;
        self.say(None, reply).await?;
        Ok(IncognitoOutcome::Done)
    }

    /// Ends the home's session, and opens another a while later.
    async fn lose_session(&self) -> Ended {
        let Self { ctx, home, .. } = self;
        {
            let mut world = ctx.lock();
            let fake = world.home(*home);
            fake.session = false;
            fake.incognito = Some(Held::default());
        }
        let now = ctx.platform.now_ms();
        if let Some(client) = ctx.client.upgrade() {
            client.update_account(|account| {
                account.state.session_ended(*home, now);
                account.state.set_home_state(*home, HomeState::Connecting);
            });
        }
        ctx.platform.sleep(Ctx::LATENCY).await;
        ctx.open_session(*home);
        Ended::Lost
    }

    /// Streams and commits a reply, as far as it got.
    async fn say(
        &mut self,
        reasoning: Option<&str>,
        text: &str,
    ) -> Result<(), Ended> {
        let id = NodeId::from_rng(&mut SysRng::new());
        let mut ended = Ok(());
        let mut thought = None;
        if let Some(reasoning) = reasoning {
            let (streamed, end) =
                self.stream(id, DeltaField::Reasoning, reasoning).await;
            (thought, ended) = (Some(streamed), end);
        }
        let mut said = String::new();
        if ended.is_ok() {
            (said, ended) = self.stream(id, DeltaField::Text, text).await;
        }
        let payload = Payload::Assistant {
            text: said,
            reasoning: thought,
            model: self.run.model.clone(),
            usage: None,
        };
        self.commit(id, payload);
        ended
    }

    /// Streams and commits a tool call: its node, and the provider's id.
    async fn call(
        &mut self,
        name: &str,
        input: &str,
        gate: Option<Gate>,
    ) -> Result<(NodeId, String), Ended> {
        let id = NodeId::from_rng(&mut SysRng::new());
        let (input, ended) =
            self.stream(id, DeltaField::ToolInput, input).await;
        ended?;
        let call = format!("call_{}", &id.to_string()[..8]);
        let payload = Payload::ToolCall {
            call: call.clone(),
            name: name.to_owned(),
            input,
            gate,
            reason: None,
            preview: None,
        };
        self.commit(id, payload);
        Ok((id, call))
    }

    /// Streams and commits the result of `call`, after the pictures it names,
    /// one of each of `colors`.
    async fn result(
        &mut self,
        call: &str,
        output: &str,
        colors: impl IntoIterator<Item = [u8; 3]>,
        is_error: bool,
    ) -> Result<(), Ended> {
        let id = NodeId::from_rng(&mut SysRng::new());
        let (text, ended) =
            self.stream(id, DeltaField::ToolOutput, output).await;
        ended?;
        let mut output = vec![Part::Text { text }];
        for (color, n) in colors.into_iter().zip(1..) {
            let data = script::png(color, script::CARD_PICTURE);
            let hash = BlobHash::from_array(SysRng::new().gen_bytes());
            let blob = BlobRef {
                hash,
                name: Some(format!("picture-{n}.png")),
                media_type: "image/png".to_owned(),
                size: data.len() as u64,
                rest: Map::new(),
            };
            output.push(Part::Blob { blob });
            self.event(IncognitoEvent::Picture {
                chat: self.run.chat,
                turn: self.run.turn,
                hash,
                data,
            });
        }
        let payload = Payload::ToolResult {
            call: call.to_owned(),
            output,
            is_error,
        };
        self.commit(id, payload);
        Ok(())
    }

    /// Streams `text` as `field` of `item`, a piece at a time: what it
    /// streamed, and whether `stop` stopped it.
    async fn stream(
        &self,
        item: NodeId,
        field: DeltaField,
        text: &str,
    ) -> (String, Result<(), Ended>) {
        let len = match text.len() {
            ..=2_000 => 6,
            _ => 24,
        };
        let mut streamed = String::new();
        for piece in helpers::pieces(text, len) {
            if self.stopped() {
                return (streamed, Err(Ended::Stopped));
            }
            self.event(IncognitoEvent::Delta {
                chat: self.run.chat,
                turn: self.run.turn,
                item,
                field,
                text: piece.to_owned(),
            });
            streamed.push_str(piece);
            self.ctx.platform.sleep(Ctx::DELTA_INTERVAL).await;
        }
        (streamed, Ok(()))
    }

    fn stopped(&self) -> bool {
        let mut world = self.ctx.lock();
        let held = world.home(self.home).incognito.as_ref();
        held.is_some_and(|held| held.stopping.contains(&self.run.turn))
    }

    /// Commits `payload` as node `id`, after the one before it.
    fn commit(&mut self, id: NodeId, payload: Payload) {
        let node = Node {
            id,
            chat: self.run.chat,
            parent: self.head.replace(id),
            at: self.ctx.platform.now_ms(),
            re: None,
            payload,
            harness: None,
        };
        self.event(IncognitoEvent::Node {
            chat: self.run.chat,
            turn: self.run.turn,
            node,
        });
    }

    /// Ends the turn with `outcome`, and charges what it used.
    fn finish(&self, outcome: IncognitoOutcome) {
        let Self { ctx, home, run, .. } = self;
        let mut world = ctx.lock();
        if let Some(held) = &mut world.home(*home).incognito {
            held.stopping.remove(&run.turn);
        }
        let on_computer = world.home(*home).on_computer();
        world.charge(World::TURN_MICRO, on_computer);
        let credits = world.credits(ctx.platform.now_ms() / 1000);
        drop(world);
        self.event(IncognitoEvent::Finished {
            chat: run.chat,
            turn: run.turn,
            outcome,
        });
        if let Some(client) = ctx.client.upgrade() {
            client.update_account(|account| {
                ctx.read_credit(&mut account.state, credits);
            });
        }
    }

    fn event(&self, event: IncognitoEvent) {
        let mut world = self.ctx.lock();
        self.ctx.send_incognito(&mut world, self.home, event);
    }
}

/// Why a home refuses the whole `path`, if its message asks it to.
fn refused_path(path: &[u8]) -> Option<IncognitoRefusal> {
    let Some(path) = read_path(path) else {
        return Some(IncognitoRefusal::Path);
    };
    let words = said(&path);
    if words.contains("too large") {
        Some(IncognitoRefusal::TooLarge)
    } else if words.contains("unsupported") {
        Some(IncognitoRefusal::Unsupported)
    } else {
        None
    }
}

fn read_path(path: &[u8]) -> Option<IncognitoPath> {
    serde_json::from_slice(path).ok()
}

/// The words of the last message on `path`, in lowercase.
fn said(path: &IncognitoPath) -> String {
    let mut nodes = path.nodes.iter().rev();
    let text = nodes.find_map(|node| match &node.payload {
        Payload::User { text, .. } => Some(text.to_lowercase()),
        _ => None,
    });
    text.unwrap_or_default()
}

fn title(words: &str) -> &'static str {
    if words.contains("picture") {
        "Three enamel mugs"
    } else if words.contains("places") {
        "Tennis courts nearby"
    } else if words.contains("browse") {
        "The shop's front page"
    } else {
        "Going through the notes"
    }
}
