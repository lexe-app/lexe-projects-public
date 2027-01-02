//! A chat's blocks: its path from the log, then what its home streams and
//! the messages sent and not yet in it, each message before the items that
//! began once the log had it.
//!
//! Keys: a node's block is keyed by the node's id, which a streamed item
//! already has, so a block keeps its key as it moves from the stream to the
//! log. A reasoning block adds `-reasoning` to its node's id, and an
//! approval `-approval` to its call's. An item that streams both text and a
//! call, which a home sends as two items, keeps its id for its text and adds
//! `-call` to it for its call's block. A request's blocks are keyed by its
//! writer and count: `send-<writer>-<n>` for a pending send, and
//! `end-<writer>-<n>` for how its turn ended.

use std::collections::{HashMap, HashSet};

use lexe_bot_core::{
    browser::{self, HandOver},
    ids::{ChatId, NodeId},
    log::{self, Gate, GateReason, Node, Part, Payload, RecordRef, Request},
    offer,
    order::Order,
    pictures::Pictures,
    places::Places,
    products::Products,
    question::Question,
    session::DeltaField,
    text,
};

use crate::{
    account::{AccountState, LiveItem, MarkdownField, TurnEnd},
    connections, connectors,
    folders::{self, Asked},
    incognito::{Image, IncognitoChat},
    live_view::LiveView,
    markdown::{self, MdBlock},
    preview,
    view::{
        ApprovalState, AttachmentView, Block, BlockContent, Branches,
        EffectView, FolderRequestState, OfferState, OrderView, OutputPart,
        PictureView, PlaceCardView, ProductView, QuestionState, RunView,
        ToolStatus, ToolTitle, TurnOutcome,
    },
};

impl AccountState {
    /// `chat`'s blocks, in order, at `now` by this device's clock.
    pub fn blocks(&mut self, chat: ChatId, now: u64) -> Vec<Block> {
        for live in self.live.iter_mut().filter(|live| live.chat == chat) {
            live.settle();
        }
        let mut parsed = std::mem::take(&mut self.markdown);
        let mut markdown = HashMap::new();
        let mut titles = std::mem::take(&mut self.titles);
        let cloud = self.shown_home(&chat).is_some_and(|h| self.is_cloud(&h));
        let mut blocks = Renderer {
            state: self,
            parsed: &mut parsed,
            markdown: &mut markdown,
            titles: &mut titles,
            chat,
            files_at: self.files_at(&chat),
            cloud,
            open: self.turn_open(&chat),
            blocks: Vec::new(),
            turns: Vec::new(),
            call_effects: HashSet::new(),
        }
        .render();
        self.markdown = markdown;
        self.titles = titles;
        self.time_calls(chat, &mut blocks, now);
        blocks
    }

    /// Gives each call in `blocks`, `chat`'s, that is written or runs the
    /// time this device first showed it working, `now` if it hadn't yet,
    /// and forgets each other call's time. A call works only while its
    /// chat's turn runs.
    fn time_calls(&mut self, chat: ChatId, blocks: &mut [Block], now: u64) {
        if matches!(self.run(&chat), RunView::Idle | RunView::Halted) {
            self.working_since.remove(&chat);
            return;
        }
        let times = self.working_since.entry(chat).or_default();
        for block in blocks {
            let BlockContent::ToolCall {
                node,
                status,
                working_since,
                ..
            } = &mut block.content
            else {
                continue;
            };
            if matches!(status, ToolStatus::Writing | ToolStatus::Running) {
                let since = times.entry(node.clone()).or_insert(now);
                *working_since = Some(*since);
            } else {
                times.remove(node.as_str());
            }
        }
    }

    /// Notes that a render of the open chat whole at `now` showed its live
    /// items as they are.
    pub fn shown_live(&mut self, now: u64) {
        let open = self.open;
        let live = self.live.iter_mut();
        for live in live.filter(|live| Some(live.chat) == open) {
            live.shown_whole(now);
        }
    }

    /// Whether a live item of the open chat has pieces that the views don't
    /// show.
    #[cfg(test)]
    pub fn behind(&self) -> bool {
        let live = self.live.iter();
        live.filter(|live| Some(live.chat) == self.open)
            .any(LiveItem::behind)
    }

    /// Brings `blocks`, `chat`'s as last rendered, up to date with a delta
    /// to `field` of its live item `item` that alone changed the state at
    /// `now`, returning the blocks it changed, or none if `chat`'s blocks
    /// need rendering whole. A piece that [`LiveItem::renders`] says doesn't
    /// render changes none.
    pub fn delta_blocks(
        &mut self,
        chat: ChatId,
        item: NodeId,
        field: DeltaField,
        now: u64,
        blocks: &mut [Block],
    ) -> Option<Vec<Block>> {
        let files_at = self.files_at(&chat);
        let live = self
            .live
            .iter_mut()
            .find(|l| l.id == item && l.chat == chat)?;
        if !live.renders(field, now) {
            return Some(Vec::new());
        }
        live.render(field, now);
        let live = &*live;
        if field == DeltaField::ToolOutput {
            let Some(call) = blocks.iter_mut().rev().find(|b| running(b))
            else {
                return Some(Vec::new());
            };
            let changed = self.show_live_output(chat, call);
            return Some(changed.then(|| call.clone()).into_iter().collect());
        }
        let Some(mut block) = live_block(live, field, files_at) else {
            return Some(Vec::new());
        };
        // A block not there yet adds a key. A call's first text takes the
        // item's key from the call's block, which moves to a key of its own.
        let shown = blocks.iter_mut().rev().find(|b| b.key == block.key)?;
        let kind = std::mem::discriminant::<BlockContent>;
        if kind(&shown.content) != kind(&block.content) {
            return None;
        }
        // The versions its turn gave it, and a call's clock, stay as it
        // streams.
        if let Some(versions) = branches_mut(&mut block.content) {
            *versions =
                branches_mut(&mut shown.content).and_then(|v| v.clone());
        }
        if let (
            BlockContent::ToolCall { working_since, .. },
            BlockContent::ToolCall {
                working_since: since,
                ..
            },
        ) = (&mut block.content, &shown.content)
        {
            *working_since = *since;
        }
        if *shown == block {
            return Some(Vec::new());
        }
        *shown = block.clone();
        Some(vec![block])
    }

    /// Shows `chat`'s live output in `call`, a running call's block: each
    /// item's, in the order the items began. A browser call whose output
    /// ends with [`browser::WAITING`] says so as its title. Returns whether
    /// that changed it.
    fn show_live_output(&self, chat: ChatId, call: &mut Block) -> bool {
        let BlockContent::ToolCall {
            name,
            title,
            input,
            status,
            output,
            ..
        } = &mut call.content
        else {
            return false;
        };
        let shown = self
            .live
            .iter()
            .filter(|live| live.chat == chat && !live.tool_output.is_empty())
            .map(|live| OutputPart::Text {
                text: live.tool_output.text(),
            })
            .collect::<Vec<_>>();
        let browsing = name.as_deref().filter(|n| LiveView::shows_tool(n));
        let titled = browsing.map(|name| {
            let waiting = shown.last().is_some_and(|part| match part {
                OutputPart::Text { text } =>
                    text.trim_end().ends_with(browser::WAITING),
                OutputPart::File { .. } => false,
            });
            match waiting {
                true => ToolTitle {
                    action: browser::WAITING.to_owned(),
                    detail: None,
                },
                false => ToolTitle::of(Some(name), input, *status, None),
            }
        });
        let titled = titled.filter(|titled| titled != title);
        if *output == shown && titled.is_none() {
            return false;
        }
        *output = shown;
        if let Some(titled) = titled {
            *title = titled;
        }
        true
    }

    /// The latest turn of `chat` to end early, cut off or with no answer,
    /// when the chat's head was `head`: it shows after node `head`, or before
    /// the path's first node for `None`.
    pub(crate) fn turn_end(
        &self,
        chat: ChatId,
        head: Option<NodeId>,
    ) -> Option<&TurnEnd> {
        let ends = self.turn_ends.get(&chat)?;
        ends.iter().rfind(|end| end.head == head)
    }
}

struct Renderer<'a> {
    state: &'a AccountState,
    /// [`AccountState::markdown`] as the last render left it.
    parsed: &'a mut HashMap<(NodeId, MarkdownField), Vec<MdBlock>>,
    /// The markdown this render shows, which [`AccountState::markdown`]
    /// keeps.
    markdown: &'a mut HashMap<(NodeId, MarkdownField), Vec<MdBlock>>,
    /// [`AccountState::titles`].
    titles: &'a mut HashMap<(NodeId, bool), ToolTitle>,
    chat: ChatId,
    /// [`AccountState::files_at`] of the chat.
    files_at: Option<log::ConnectionProvider>,
    /// Whether the chat's home is a cloud home, whose browser calls a live
    /// view shows.
    cloud: bool,
    /// Whether the chat's turn is open, as [`AccountState::turn_open`] says.
    open: bool,
    blocks: Vec<Block>,
    /// Each turn's versions, by the index of its message's block.
    turns: Vec<(usize, Branches)>,
    /// The effects that show on their call's block, not on their own.
    call_effects: HashSet<NodeId>,
}

/// A turn's request whose user node isn't written yet, as its block.
struct PendingSend {
    key: String,
    at: Option<u64>,
    /// Its sequence number, once the log has it.
    seq: Option<u64>,
    content: BlockContent,
}

impl Renderer<'_> {
    fn render(mut self) -> Vec<Block> {
        let path = self.state.shown_path(&self.chat);
        self.turn_end(None, &path);
        for (i, node) in path.iter().enumerate() {
            let rest = &path[i + 1..];
            // By the index the message's block takes next.
            if let Payload::User { .. } = node.payload
                && let Some(versions) = self.versions(node, rest.first())
            {
                self.turns.push((self.blocks.len(), versions));
            }
            self.node(node, rest);
            self.turn_end(Some(node.id), rest);
        }

        // A send the log had when an item began goes before it, as the
        // item's turn may take it.
        let (state, chat) = (self.state, self.chat);
        let mut sends = self.pending_sends().into_iter().peekable();
        for live in state.live.iter().filter(|live| live.chat == chat) {
            let before = |send: &PendingSend| {
                send.seq.is_some_and(|seq| seq <= live.after)
            };
            while let Some(send) = sends.next_if(before) {
                self.push(send.key, send.at, send.content);
            }
            let fields = [
                DeltaField::Reasoning,
                DeltaField::Text,
                DeltaField::ToolInput,
            ];
            let blocks = fields
                .into_iter()
                .filter_map(|f| live_block(live, f, self.files_at));
            self.blocks.extend(blocks);
        }
        for send in sends {
            self.push(send.key, send.at, send.content);
        }

        // A result being made goes with the last call that has none, which
        // is never a streamed block.
        if let Some(call) = self.blocks.iter_mut().rev().find(|b| running(b)) {
            state.show_live_output(chat, call);
        }
        self.carry_versions();

        // A file that an incognito chat's tool gave is in no blob store.
        if self.incognito().is_some() {
            let blocks = self.blocks.iter_mut();
            for file in blocks.flat_map(|block| given(&mut block.content)) {
                file.hash = Image::name(&file.hash);
            }
        }
        self.blocks
    }

    /// Whether the live view has the tab of `node`, a call of `name`.
    fn watches(&self, node: &Node, name: &str) -> bool {
        let open = match self.incognito() {
            Some(chat) => chat.browser_calls().any(|call| call == node.id),
            None => LiveView::shows_tool(name),
        };
        self.cloud && open
    }

    /// The chat, if it is an incognito one.
    fn incognito(&self) -> Option<&IncognitoChat> {
        self.state.incognito.chat(&self.chat)
    }

    /// Gives each turn's versions to the one block of the turn that shows
    /// them: its last reply, else its end's notice, else its last call,
    /// else, once the turn is over, its last thought. The clients fold a
    /// turn's calls into its steps, so a turn done with calls alone, with no
    /// notice, shows them once its steps are opened.
    fn carry_versions(&mut self) {
        let carriers: [fn(&BlockContent) -> bool; 4] = [
            |c| matches!(c, BlockContent::Assistant { .. }),
            |c| matches!(c, BlockContent::TurnEnd { .. }),
            |c| matches!(c, BlockContent::ToolCall { .. }),
            |c| matches!(c, BlockContent::Reasoning { .. }),
        ];
        for (message, versions) in std::mem::take(&mut self.turns) {
            // The turn runs to the next message, sent or pending.
            let rest = &mut self.blocks[message + 1..];
            let end = rest
                .iter()
                .position(|b| {
                    matches!(
                        b.content,
                        BlockContent::User { .. }
                            | BlockContent::PendingSend { .. }
                    )
                })
                .unwrap_or(rest.len());
            let followed = end < rest.len();
            let turn = &mut rest[..end];
            // Until the turn is over, a reply, a call or an end may yet
            // follow its thought and take the versions from it. It is over
            // once the chat's turn isn't open, or once a message follows its
            // blocks, all written: a turn still streaming can add a block
            // before a send not yet logged.
            let written = turn.iter().all(|b| b.at.is_some());
            let over = !self.open || (followed && written);
            let carriers = if over { &carriers[..] } else { &carriers[..3] };
            let carrier = carriers.iter().find_map(|carries| {
                turn.iter().rposition(|b| carries(&b.content))
            });
            if let Some(i) = carrier
                && let Some(slot) = branches_mut(&mut turn[i].content)
            {
                *slot = Some(versions);
                // They show on the call's own line.
                if let BlockContent::ToolCall { repeats, .. } =
                    &mut turn[i].content
                {
                    *repeats = None;
                }
            }
        }
    }

    /// The blocks of `node`, whose path goes on with `rest`.
    fn node(&mut self, node: &Node, rest: &[&Node]) {
        let at = Some(node.at);
        let content = match &node.payload {
            Payload::User {
                text, attachments, ..
            } => BlockContent::User {
                node: node.id.to_string(),
                text: text.clone(),
                shown: self.parsed(node.id, MarkdownField::Message, text),
                attachments: match self.incognito() {
                    Some(chat) => chat.attachments(&node.id),
                    None =>
                        attachments.iter().map(AttachmentView::of).collect(),
                },
                mine: self.incognito().is_some() || self.state.is_mine(node),
                routine: self.state.run_of(node),
                branches: self.branches(node),
                cost: match self.incognito() {
                    Some(_) => None,
                    None => self
                        .state
                        .request_cost(self.chat, node.id, rest)
                        .and_then(|cost| cost.view()),
                },
                continues: self.state.continues(node),
            },
            Payload::Assistant {
                text,
                reasoning,
                model,
                ..
            } => {
                if let Some(reasoning) =
                    reasoning.as_ref().filter(|r| !r.is_empty())
                {
                    let markdown = self.parsed(
                        node.id,
                        MarkdownField::Reasoning,
                        reasoning,
                    );
                    self.push(
                        reasoning_key(node.id),
                        at,
                        BlockContent::Reasoning {
                            node: node.id.to_string(),
                            markdown,
                            streaming: false,
                            branches: None,
                        },
                    );
                }
                if text.is_empty() {
                    return;
                }
                BlockContent::Assistant {
                    node: node.id.to_string(),
                    markdown: self.parsed(node.id, MarkdownField::Text, text),
                    streaming: false,
                    model: model.0.clone(),
                    branches: self.own_branches(node),
                }
            }
            Payload::ToolCall {
                call,
                name,
                input,
                gate,
                reason,
                preview,
            } => {
                let gate = gate.map(|gate| (gate, *reason));
                let preview = preview.as_deref();
                return self
                    .tool_call(node, rest, call, name, input, gate, preview);
            }
            Payload::Summary { text } => BlockContent::Summary {
                node: node.id.to_string(),
                markdown: self.parsed(node.id, MarkdownField::Text, text),
            },
            Payload::Effect { .. } if self.call_effects.contains(&node.id) =>
                return,
            Payload::Effect { what, detail } => {
                let EffectView { what, detail } = EffectView::of(what, detail);
                BlockContent::Effect {
                    node: node.id.to_string(),
                    what,
                    detail,
                }
            }
            // Shown with their call.
            Payload::Approval { .. } | Payload::ToolResult { .. } => return,
            Payload::Unknown => return,
        };
        self.push(node.id.to_string(), at, content);
    }

    /// A tool call's block, with its result from `rest`, and its approval's
    /// if it is gated, with why it asks and what the call will do, as its
    /// `preview` says.
    fn tool_call(
        &mut self,
        node: &Node,
        rest: &[&Node],
        call: &str,
        name: &str,
        input: &str,
        gate: Option<(Gate, Option<GateReason>)>,
        preview: Option<&str>,
    ) {
        // The log takes an approval only of a gated call.
        let approval = gate.and_then(|_| approval(node, rest));
        let allowed = approval.map(|(allow, _)| allow);
        // A stopped turn leaves a gated call waiting, which the next message
        // ends as not approved, so it shows that way already.
        let result = result(call, rest).or_else(|| {
            let waited = gate.is_some() && approval.is_none();
            (waited && self.stopped(node, rest)).then_some((&[][..], true))
        });

        if name == connections::helpers::OFFER_CONNECTION
            && let Some(offer) = self.offer(
                node,
                input,
                allowed,
                result,
                gate.map(|(gate, _)| gate),
            )
        {
            return self.push(node.id.to_string(), Some(node.at), offer);
        }
        // A client that shows no connectors shows the offer as any other
        // gated call.
        if name == connectors::helpers::OFFER_CONNECTOR
            && self.state.shows_connectors
            && let Some(offer) = self.connector_offer(
                node,
                input,
                allowed,
                result,
                gate.map(|(gate, _)| gate),
            )
        {
            return self.push(node.id.to_string(), Some(node.at), offer);
        }
        if name == folders::REQUEST_FOLDER
            && let Some((_, reason)) = gate
            && let Some(request) =
                self.folder_request(node, input, allowed, result, reason)
        {
            return self.push(node.id.to_string(), Some(node.at), request);
        }
        if name == Question::TOOL
            && let Some((_, false)) = result
            && let Some(question) = self.question(node, input, rest)
        {
            return self.push(node.id.to_string(), Some(node.at), question);
        }
        // An incognito chat's browser is never handed over.
        if name == HandOver::TOOL
            && self.incognito().is_none()
            && let Some((_, false)) = result
            && let Some(hand_over) = self.hand_over(node, input, rest)
        {
            return self.push(node.id.to_string(), Some(node.at), hand_over);
        }
        if name == Pictures::TOOL
            && let Some((output, false)) = result
            && let Some(pictures) = pictures(node, input, output)
        {
            return self.push(node.id.to_string(), Some(node.at), pictures);
        }
        if name == Products::TOOL
            && let Some((output, false)) = result
            && let Some(products) = products(node, input, output)
        {
            return self.push(node.id.to_string(), Some(node.at), products);
        }
        if name == Places::TOOL
            && let Some((output, false)) = result
            && let Some(places) = places(node, input, output)
        {
            return self.push(node.id.to_string(), Some(node.at), places);
        }
        if name == Order::TOOL
            && let Some((_, false)) = result
            && let Ok(order) = Order::parse(input)
        {
            let order = BlockContent::Order {
                call: node.id.to_string(),
                order: OrderView::from(order),
            };
            return self.push(node.id.to_string(), Some(node.at), order);
        }

        let status = match (allowed, result, gate) {
            (Some(false), ..) => ToolStatus::Denied,
            (_, Some((_, true)), _) => ToolStatus::Failed,
            (_, Some((_, false)), _) => ToolStatus::Done,
            (None, None, Some(_)) => ToolStatus::Waiting,
            (_, None, _) => ToolStatus::Running,
        };
        let shell_status = match (status, result) {
            (ToolStatus::Failed, Some((output, _))) =>
                shell_status(name, output),
            _ => None,
        };
        let exit_code = shell_status.and_then(exit_code);
        // A command that ran, however it ended, says so in its title.
        let titled = match shell_status.is_some_and(ran) {
            true => ToolStatus::Done,
            false => status,
        };
        let output = result
            .map(|(output, _)| {
                output.iter().filter_map(output_part).collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let title = self.title(node.id, name, input, titled);
        let branches = self.own_branches(node);
        let (effect_nodes, effects) = effects(node, call, rest)
            .into_iter()
            .unzip::<_, _, Vec<_>, Vec<_>>();
        self.call_effects.extend(effect_nodes);
        // A call with versions, an answer or effects shows them on its own
        // line.
        let quiet = matches!(status, ToolStatus::Done | ToolStatus::Failed)
            && approval.is_none()
            && branches.is_none()
            && effects.is_empty()
            && output.iter().all(|p| matches!(p, OutputPart::Text { .. }));
        let failed = status == ToolStatus::Failed;
        let repeats = quiet.then(|| repeats(name, input, &title, failed));
        self.push(
            node.id.to_string(),
            Some(node.at),
            BlockContent::ToolCall {
                node: node.id.to_string(),
                name: Some(name.to_owned()),
                title,
                repeats,
                input: input.to_owned(),
                status,
                exit_code,
                working_since: None,
                output,
                effects,
                watch: self.watches(node, name),
                branches,
            },
        );

        let Some((gate, reason)) = gate else { return };
        let (state, at) = match approval {
            Some((allow, answer)) => {
                // The `approve` the model says it answers is the answering
                // device's.
                let mine = self.state.my_approvals.contains(&answer.id);
                let by = self.state.device_name.clone().filter(|_| mine);
                (ApprovalState::Answered { allow, by }, Some(answer.at))
            }
            // A call that ended unanswered, as when a message moved past
            // it, asks nothing any more.
            None if result.is_some() => return,
            None => match self.state.answering(&self.chat, node.id) {
                Some(allow) => (ApprovalState::Answering { allow }, None),
                None => {
                    let signed = gate == Gate::SignedApproval;
                    (ApprovalState::Asked { signed }, None)
                }
            },
        };
        // A connector's call's lines after its first are its arguments, plain
        // text whatever their keys say.
        let lines = preview.map(text::preview);
        let calls_connector = name == connectors::helpers::CALL_CONNECTOR_TOOL;
        let shows_input = calls_connector
            && lines.as_deref().is_some_and(|lines| {
                connectors::helpers::shows_input(input, lines)
            });
        let preview = match calls_connector {
            true => lines.and_then(preview::read_plain),
            // A press that pays previews the model's words, which no form of
            // a preview may read.
            false if reason == Some(GateReason::Pays) =>
                lines.and_then(preview::read_as_written),
            false => lines.and_then(|lines| preview::read(name, lines)),
        };
        let title = calls_connector
            .then(|| connectors::helpers::call_title(input, preview.as_ref()))
            .flatten()
            .unwrap_or_else(|| self.title(node.id, name, input, titled));
        let always_asks = connectors::helpers::always_asks(node);
        let always = matches!(state, ApprovalState::Asked { .. })
            && self.incognito().is_none()
            && !always_asks
            && connectors::helpers::bound_tool(node).is_some();
        self.push(
            approval_key(node.id),
            at,
            BlockContent::Approval {
                call: node.id.to_string(),
                name: name.to_owned(),
                title,
                input: input.to_owned(),
                preview,
                calls_connector,
                shows_input,
                state,
                why: asks_why(reason),
                always,
                always_asks,
            },
        );
    }

    /// An `offer_connection` call's card, from its `input`, whether its
    /// approval `allowed` it, and its result if it has one: none if its
    /// input names no grant this version knows, or if it went ahead though
    /// no connection of its home gives what it offers.
    fn offer(
        &self,
        node: &Node,
        input: &str,
        allowed: Option<bool>,
        result: Option<(&[Part], bool)>,
        gate: Option<Gate>,
    ) -> Option<BlockContent> {
        let offer = connections::helpers::offered(input)?;
        let home = self.state.chat_home(&self.chat)?;
        let shown = self.state.model.node(&node.id).map(|entry| entry.seq);
        // The account its result names, else the one its home answers
        // with: once allowed, the latest connected after the call.
        let connected = |allowed: bool| {
            let address = result.and_then(connected_to).or_else(|| {
                self.state.offered_by(home, &offer, shown, allowed)
            })?;
            Some(OfferState::Connected { address })
        };
        // An offer goes ahead without waiting while a connection gives
        // what it offers already. One that waits has a result without an
        // approval only once a message moves past it or its turn is stopped.
        let state = match (allowed, result.is_some(), gate) {
            (Some(false), ..) => OfferState::Declined,
            (Some(true), ..) => connected(true)?,
            (None, _, None) => connected(false)?,
            (None, true, Some(_)) => OfferState::MovedOn,
            (None, false, Some(_)) =>
                match self.state.answering(&self.chat, node.id) {
                    Some(false) => OfferState::Declined,
                    _ => OfferState::Waiting,
                },
        };
        let provider = self.state.offered_provider(home, &offer, shown);
        Some(BlockContent::Offer {
            call: node.id.to_string(),
            home: home.to_string(),
            grant: connections::helpers::grant_view(offer.grant)?,
            provider: provider.map(connections::helpers::provider_view),
            why: offer::why(offer.why.as_deref()).ok(),
            adds: self.state.offer_adds(home, &offer, shown),
            state,
        })
    }

    /// An `offer_connector` call's card. An allowed or ungated call shows
    /// as a plain step until a successful result names the connector.
    fn connector_offer(
        &self,
        node: &Node,
        input: &str,
        allowed: Option<bool>,
        result: Option<(&[Part], bool)>,
        gate: Option<Gate>,
    ) -> Option<BlockContent> {
        let offer = connectors::helpers::offered(input)?;
        let home = self.state.chat_home(&self.chat)?;
        let state = match (allowed, result.is_some(), gate) {
            (Some(false), ..) => OfferState::Declined,
            (Some(true), ..) | (None, _, None) => {
                let address = result
                    .and_then(connected_to)
                    .filter(|name| !name.trim().is_empty())?;
                OfferState::Connected { address }
            }
            (None, true, Some(_)) => OfferState::MovedOn,
            (None, false, Some(_)) =>
                match self.state.answering(&self.chat, node.id) {
                    Some(false) => OfferState::Declined,
                    Some(true) => return None,
                    None => OfferState::Waiting,
                },
        };
        let offered = self.state.connector_offered(home, node, &offer)?;
        let service = offered.service;
        Some(BlockContent::ConnectorOffer {
            call: node.id.to_string(),
            home: home.to_string(),
            name: offered.name,
            host: offered.host,
            run_by: service.as_ref().map(|s| s.run_by.clone()),
            what: service.map(|s| s.what),
            why: offer::why(offer.why.as_deref()).ok(),
            target: offered.target,
            state,
        })
    }

    /// A gated `request_folder` call's card, from its `input`, whether its
    /// approval `allowed` it, its result if it has one, and why it asks:
    /// none if its input isn't one its home asks with.
    fn folder_request(
        &self,
        node: &Node,
        input: &str,
        allowed: Option<bool>,
        result: Option<(&[Part], bool)>,
        reason: Option<GateReason>,
    ) -> Option<BlockContent> {
        let asked = Asked::parse(input)?;
        let home = self.state.chat_home(&self.chat)?;
        let computer = self.state.model.home(&home)?.name.clone();
        // The call reads the list once allowed, and fails if it doesn't
        // share the folder. One that waits has a result without an
        // approval only once a message moves past it or its turn is stopped.
        let state = match (allowed, result) {
            (Some(false), _) | (None, Some(_)) => FolderRequestState::NotNow,
            (Some(true), Some((_, false))) => FolderRequestState::Shared,
            (Some(true), Some((_, true))) => FolderRequestState::NotShared,
            (Some(true), None) => FolderRequestState::Answering { allow: true },
            (None, None) => match self.state.answering(&self.chat, node.id) {
                Some(allow) => FolderRequestState::Answering { allow },
                None => FolderRequestState::Asked,
            },
        };
        let guarded = reason == Some(GateReason::ShareGuarded);
        Some(BlockContent::FolderRequest {
            call: node.id.to_string(),
            command: asked.command(),
            path: asked.path,
            change: asked.change,
            why: asked.why,
            computer,
            warning: guarded.then(|| asks_why(reason)).flatten(),
            state,
        })
    }

    /// An `ask_user` call's card, if the tool takes its `input`. The first
    /// message after it in `rest` answers it, or else one sent and not yet
    /// written.
    fn question(
        &self,
        node: &Node,
        input: &str,
        rest: &[&Node],
    ) -> Option<BlockContent> {
        let Question { question, options } = Question::parse(input).ok()?;
        let state = self.answered(rest, &options);
        Some(BlockContent::Question {
            call: node.id.to_string(),
            question,
            options,
            state,
        })
    }

    /// A `browser_hand_over` call's card, from its `input`, answered as a
    /// question is.
    fn hand_over(
        &self,
        node: &Node,
        input: &str,
        rest: &[&Node],
    ) -> Option<BlockContent> {
        let HandOver { task } = HandOver::parse(input).ok()?;
        let answers = [HandOver::DONE, HandOver::COULD_NOT].map(str::to_owned);
        let state = self.answered(rest, &answers);
        Some(BlockContent::HandOver {
            call: node.id.to_string(),
            task,
            answers: answers.into(),
            state,
        })
    }

    /// Whether a card of `options`, whose call's path goes on with `rest`,
    /// is answered: by the first message that follows it, sent or in the
    /// chat.
    fn answered(&self, rest: &[&Node], options: &[String]) -> QuestionState {
        let answer = rest
            .iter()
            .find_map(|later| match &later.payload {
                Payload::User { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .or_else(|| self.pending_text());
        match answer {
            None => QuestionState::Waiting,
            Some(text) => {
                let picked = options.iter().position(|option| option == text);
                let picked = picked.and_then(|at| u32::try_from(at).ok());
                QuestionState::Answered { picked }
            }
        }
    }

    /// The text of the first message sent to the chat whose user node isn't
    /// written yet.
    fn pending_text(&self) -> Option<&str> {
        self.state
            .unanswered()
            .find_map(|asked| match asked.request {
                Request::Send { text, .. }
                    if asked.chat == Some(self.chat)
                        && asked.user_node.is_none() =>
                    Some(text.as_str()),
                _ => None,
            })
    }

    /// The chat's turn requests whose user node isn't written yet.
    fn pending_sends(&self) -> Vec<PendingSend> {
        self.state
            .unanswered()
            .filter(|asked| asked.user_node.is_none())
            .filter_map(|asked| match asked.request {
                Request::NewChat {
                    text, attachments, ..
                }
                | Request::Send {
                    text, attachments, ..
                }
                | Request::Edit {
                    text, attachments, ..
                } if asked.chat == Some(self.chat) => Some(PendingSend {
                    key: request_key("send", asked.re),
                    at: Some(asked.at),
                    seq: asked.seq,
                    content: BlockContent::PendingSend {
                        text: text.clone(),
                        shown: markdown::parse_message(text),
                        attachments: attachments
                            .iter()
                            .map(AttachmentView::of)
                            .collect(),
                        continues: matches!(
                            asked.request,
                            Request::Send {
                                continues: true,
                                ..
                            }
                        ),
                    },
                }),
                _ => None,
            })
            .collect()
    }

    /// The latest turn to end early, cut off or with no answer, when the
    /// chat's head was `head`, which the path goes on from with `rest`. A
    /// notice of a failure or of want of credit offers a way on, so it shows
    /// only while nothing follows its head. A stop's and a cut-off turn's
    /// stay, as a record of why the reply is short or why a "Continue"
    /// follows. A notice of no answer stays too, under any thought of its
    /// turn, while nothing else of the turn shows and no other version of the
    /// turn follows its message.
    fn turn_end(&mut self, head: Option<NodeId>, rest: &[&Node]) {
        let Some(end) = self.state.turn_end(self.chat, head) else {
            return;
        };
        // A turn that wrote no node ends at its message, so another version
        // of the turn may follow it on the path.
        let other_version = rest
            .first()
            .is_some_and(|next| !matches!(next.payload, Payload::User { .. }));
        // The turn showed a block other than a thought if its message's
        // isn't the last such.
        let showed = || {
            self.blocks
                .iter()
                .rfind(|b| !matches!(b.content, BlockContent::Reasoning { .. }))
                .is_some_and(|b| {
                    !matches!(b.content, BlockContent::User { .. })
                })
        };
        let outcome = match &end.outcome {
            TurnOutcome::NoAnswer if other_version || showed() => return,
            TurnOutcome::Stopped
            | TurnOutcome::Steps { .. }
            | TurnOutcome::NoAnswer
            | TurnOutcome::Cut => end.outcome.clone(),
            _ if !rest.is_empty() => return,
            TurnOutcome::Failed { .. } => end.outcome.clone(),
            TurnOutcome::NoCredit { .. } => {
                let home = self.state.shown_home(&self.chat);
                match self.state.turn_no_credit(home) {
                    Some(message) => TurnOutcome::NoCredit { message },
                    None => end.outcome.clone(),
                }
            }
        };
        let key = request_key("end", end.re);
        let branches = None;
        self.push(key, None, BlockContent::TurnEnd { outcome, branches });
    }

    /// Whether the turn of `node`, which the path goes on from with `rest`,
    /// was stopped.
    fn stopped(&self, node: &Node, rest: &[&Node]) -> bool {
        let turn = rest
            .iter()
            .take_while(|next| !matches!(next.payload, Payload::User { .. }));
        let last = turn.last().map_or(node.id, |last| last.id);
        let end = self.state.turn_end(self.chat, Some(last));
        end.is_some_and(|end| matches!(end.outcome, TurnOutcome::Stopped))
    }

    /// Where `node` sits among the siblings of its chat.
    fn branches(&self, node: &Node) -> Option<Branches> {
        let siblings = self.children(node.parent, node.chat)?;
        let index = siblings.iter().position(|id| *id == node.id)?;
        version(&siblings, index)
    }

    /// [`Self::branches`] of `node`, a reply or a call, if its parent isn't
    /// a message. A message's replies are its turn's versions, which
    /// [`Self::carry_versions`] gives to one block of the turn.
    fn own_branches(&self, node: &Node) -> Option<Branches> {
        let parent = node.parent.and_then(|p| self.state.model.node(&p));
        match parent {
            Some(p) if matches!(p.node.payload, Payload::User { .. }) => None,
            _ => self.branches(node),
        }
    }

    /// The versions of the turn that answers message `user`, which `next`
    /// follows on the path: the message's replies. While the path ends at
    /// the message, the turn shown is a new one that the log doesn't have
    /// yet, after them.
    fn versions(&self, user: &Node, next: Option<&&Node>) -> Option<Branches> {
        match next {
            Some(next) if matches!(next.payload, Payload::User { .. }) => None,
            Some(next) => self.branches(next),
            None => {
                let replies = self.children(Some(user.id), self.chat)?;
                version(&replies, replies.len())
            }
        }
    }

    /// The nodes of `chat` whose parent is `parent`, in order.
    fn children(
        &self,
        parent: Option<NodeId>,
        chat: ChatId,
    ) -> Option<Vec<NodeId>> {
        let model = &self.state.model;
        let of_chat = |id: &&NodeId| {
            model.node(id).is_some_and(|entry| entry.node.chat == chat)
        };
        let children = match parent {
            Some(parent) => model
                .node(&parent)?
                .children
                .iter()
                .filter(of_chat)
                .copied()
                .collect(),
            None => model
                .chat(&chat)?
                .nodes
                .iter()
                .filter(|id| {
                    model.node(id).is_some_and(|e| e.node.parent.is_none())
                })
                .copied()
                .collect(),
        };
        Some(children)
    }

    /// `text`, a finished node's, parsed once while the chat shows it.
    fn parsed(
        &mut self,
        node: NodeId,
        field: MarkdownField,
        text: &str,
    ) -> Vec<MdBlock> {
        let parse = match field {
            MarkdownField::Message => markdown::parse_message,
            MarkdownField::Text | MarkdownField::Reasoning => markdown::parse,
        };
        let key = (node, field);
        self.markdown
            .entry(key)
            .or_insert_with(|| {
                let parsed = self.parsed.remove(&key);
                parsed.unwrap_or_else(|| parse(text))
            })
            .clone()
    }

    /// The title of tool call `node`, a log's, read once while it is done
    /// and once while it isn't.
    fn title(
        &mut self,
        node: NodeId,
        name: &str,
        input: &str,
        status: ToolStatus,
    ) -> ToolTitle {
        let key = (node, status == ToolStatus::Done);
        let full = self.titles.len() >= AccountState::MAX_TITLES;
        if full && !self.titles.contains_key(&key) {
            self.titles.clear();
        }
        self.titles
            .entry(key)
            .or_insert_with(|| {
                ToolTitle::of(Some(name), input, status, self.files_at)
            })
            .clone()
    }

    fn push(&mut self, key: String, at: Option<u64>, content: BlockContent) {
        self.blocks.push(Block { key, at, content });
    }
}

/// The block of `field` of live item `live`, if it has any. A call's block is
/// its input's, shown from its name on, and its output shows in that block,
/// so the output has none of its own. Its reasoning streams until its text
/// or a call begins.
fn live_block(
    live: &LiveItem,
    field: DeltaField,
    files_at: Option<log::ConnectionProvider>,
) -> Option<Block> {
    let node = live.id.to_string();
    let (key, content) = match field {
        DeltaField::Reasoning if !live.reasoning.text().is_empty() => (
            reasoning_key(live.id),
            BlockContent::Reasoning {
                node,
                markdown: live.reasoning.blocks(),
                streaming: live.text.text().is_empty() && !live.is_call(),
                branches: None,
            },
        ),
        DeltaField::Text if !live.text.text().is_empty() => (
            node.clone(),
            BlockContent::Assistant {
                node,
                markdown: live.text.blocks(),
                streaming: true,
                model: String::new(),
                branches: None,
            },
        ),
        DeltaField::ToolInput if live.is_call() => {
            let name =
                (!live.tool_name.is_empty()).then(|| live.tool_name.clone());
            let status = ToolStatus::Writing;
            let input = &live.tool_input;
            let title = ToolTitle::of(name.as_deref(), input, status, files_at);
            let content = BlockContent::ToolCall {
                node: node.clone(),
                name,
                title,
                repeats: None,
                input: live.tool_input.clone(),
                status,
                exit_code: None,
                working_since: None,
                output: Vec::new(),
                effects: Vec::new(),
                watch: false,
                branches: None,
            };
            let key = match live.text.text().is_empty() {
                true => node,
                false => call_key(live.id),
            };
            (key, content)
        }
        _ => return None,
    };
    Some(Block {
        key,
        at: None,
        content,
    })
}

/// Version `index` of `siblings`, or a new one after them if `index` is
/// their count; none if it has no others.
fn version(siblings: &[NodeId], index: usize) -> Option<Branches> {
    let count = siblings.len().max(index + 1);
    if count < 2 {
        return None;
    }
    Some(Branches {
        index: u32::try_from(index).ok()?,
        count: u32::try_from(count).ok()?,
        previous: index.checked_sub(1).map(|i| siblings[i].to_string()),
        next: siblings.get(index + 1).map(NodeId::to_string),
    })
}

/// The versions `content` shows, if it is of a kind that can.
fn branches_mut(content: &mut BlockContent) -> Option<&mut Option<Branches>> {
    match content {
        BlockContent::User { branches, .. }
        | BlockContent::Assistant { branches, .. }
        | BlockContent::Reasoning { branches, .. }
        | BlockContent::ToolCall { branches, .. }
        | BlockContent::TurnEnd { branches, .. } => Some(branches),
        _ => None,
    }
}

/// Whether `block` is a running call's, one with no result yet.
fn running(block: &Block) -> bool {
    matches!(
        block.content,
        BlockContent::ToolCall {
            status: ToolStatus::Running,
            ..
        }
    )
}

/// What a finished call of tool `name` with arguments `input`, titled
/// `title`, shares with the next if they did the same thing: the title's
/// action, and for a command the whole command, not the title's cut one. One
/// that `failed` starts with a newline, so that it shares with failed calls
/// alone: no action starts with one, as an action is on one line.
fn repeats(name: &str, input: &str, title: &ToolTitle, failed: bool) -> String {
    let mark = if failed { "\n" } else { "" };
    let action = &title.action;
    if name != "shell" {
        return format!("{mark}{action}");
    }
    let args = serde_json::from_str::<serde_json::Value>(input).ok();
    let command = args.as_ref().and_then(|args| args.get("command")?.as_str());
    // An action is on one line, so no other tool's is the same.
    format!("{mark}{action}\n{}", command.unwrap_or_default())
}

/// The effects of tool call `node`, the provider's `call`, by their nodes:
/// those in `rest`, the path after it, before anything but its approval and
/// its result.
fn effects(
    node: &Node,
    call: &str,
    rest: &[&Node],
) -> Vec<(NodeId, EffectView)> {
    rest.iter()
        .take_while(|later| match &later.payload {
            Payload::Approval { call: of, .. } => *of == node.id,
            Payload::ToolResult { call: of, .. } => of == call,
            Payload::Effect { .. } => true,
            _ => false,
        })
        .filter_map(|later| match &later.payload {
            Payload::Effect { what, detail } =>
                Some((later.id, EffectView::of(what, detail))),
            _ => None,
        })
        .collect()
}

/// The approval of tool call `node` in `rest`, the path after it: whether it
/// allowed the call, and its node.
pub(crate) fn approval<'a>(
    node: &Node,
    rest: &[&'a Node],
) -> Option<(bool, &'a Node)> {
    rest.iter().find_map(|later| match &later.payload {
        Payload::Approval { call, allow, .. } if *call == node.id =>
            Some((*allow, *later)),
        _ => None,
    })
}

/// A `show_pictures` call's card, if the tool takes its `input`, and its
/// `output` pairs a blob with each picture it says it showed, each one a
/// device draws.
fn pictures(node: &Node, input: &str, output: &[Part]) -> Option<BlockContent> {
    let pictures = Pictures::parse(input).ok()?;
    let pictures = pictures
        .pair(output)?
        .into_iter()
        .map(|(picture, blob)| PictureView::of(picture, blob))
        .collect::<Option<Vec<_>>>()?;
    Some(BlockContent::Pictures {
        call: node.id.to_string(),
        pictures,
    })
}

/// A `show_products` call's card, if the tool takes its `input`, and its
/// `output` pairs a blob with each picture it says it showed, each one a
/// device draws.
fn products(node: &Node, input: &str, output: &[Part]) -> Option<BlockContent> {
    let products = Products::parse(input).ok()?;
    let products = products
        .pair(output)?
        .into_iter()
        .map(|(product, blob)| ProductView::of(product, blob))
        .collect::<Option<Vec<_>>>()?;
    Some(BlockContent::Products {
        call: node.id.to_string(),
        products,
    })
}

/// A `show_places` call's card, if the tool takes its `input`, and its
/// `output` pairs a blob with each picture it says it showed, each one a
/// device draws.
fn places(node: &Node, input: &str, output: &[Part]) -> Option<BlockContent> {
    let places = Places::parse(input).ok()?;
    let places = places
        .pair(output)?
        .into_iter()
        .map(|(place, blob)| PlaceCardView::of(place, blob))
        .collect::<Option<Vec<_>>>()?;
    Some(BlockContent::Places {
        call: node.id.to_string(),
        places,
    })
}

/// The address an `offer_connection` call's `result` names connected, or
/// the connector an `offer_connector` call's does, if it ran and did.
fn connected_to((output, is_error): (&[Part], bool)) -> Option<String> {
    let text = output.iter().find_map(|part| match part {
        Part::Text { text } if !is_error => Some(text),
        _ => None,
    })?;
    let answer = serde_json::from_str::<serde_json::Value>(text).ok()?;
    Some(answer.get("connected")?.as_str()?.to_owned())
}

/// The result of the provider's call `call` in `rest`, the path after its
/// node, before any later call that reuses the id: its output, and whether
/// it failed.
pub(crate) fn result<'a>(
    call: &str,
    rest: &[&'a Node],
) -> Option<(&'a [Part], bool)> {
    let (_, output, is_error) = result_node(call, rest)?;
    Some((output, is_error))
}

/// [`result`], with the node that holds it.
pub(crate) fn result_node<'a>(
    call: &str,
    rest: &[&'a Node],
) -> Option<(&'a Node, &'a [Part], bool)> {
    rest.iter()
        .take_while(|later| match &later.payload {
            Payload::ToolCall { call: later, .. } => later != call,
            _ => true,
        })
        .find_map(|later| match &later.payload {
            Payload::ToolResult {
                call: c,
                output,
                is_error,
            } if c == call => Some((*later, output.as_slice(), *is_error)),
            _ => None,
        })
}

fn reasoning_key(node: NodeId) -> String {
    format!("{node}-reasoning")
}

fn approval_key(call: NodeId) -> String {
    format!("{call}-approval")
}

fn call_key(item: NodeId) -> String {
    format!("{item}-call")
}

fn request_key(prefix: &str, re: RecordRef) -> String {
    format!("{prefix}-{}-{}", re.writer, re.n)
}

/// The last paragraph of a failed `shell` call's result `output`, where the
/// shell tool says how its command ended, or why it didn't run. None for
/// another tool.
fn shell_status<'a>(name: &str, output: &'a [Part]) -> Option<&'a str> {
    let ("shell", [Part::Text { text }]) = (name, output) else {
        return None;
    };
    let last = text
        .rsplit_once("\n\n")
        .map_or(text.as_str(), |(_, last)| last);
    Some(last)
}

/// The exit status in a shell call's `status`, if its command exited
/// non-zero.
fn exit_code(status: &str) -> Option<i32> {
    status
        .strip_prefix("Command exited with code ")?
        .parse()
        .ok()
}

/// Whether a shell call's `status` says its command ran: it exited, timed
/// out, was killed, or lost its runner. A call refused before it ran, or
/// whose status was cut to fit the log, says none of these.
fn ran(status: &str) -> bool {
    const RAN: [&str; 4] = [
        "Command exited with code ",
        "Command timed out after ",
        "Command was killed",
        "The command's runner failed",
    ];
    RAN.iter().any(|said| status.starts_with(said))
}

fn output_part(part: &Part) -> Option<OutputPart> {
    match part {
        Part::Text { text } => Some(OutputPart::Text { text: text.clone() }),
        Part::Blob { blob } => Some(OutputPart::File {
            file: AttachmentView::of(blob),
        }),
        Part::Unknown => None,
    }
}

/// The files that the tool call shown as `content` gave.
fn given(content: &mut BlockContent) -> Vec<&mut AttachmentView> {
    match content {
        BlockContent::ToolCall { output, .. } => output
            .iter_mut()
            .filter_map(|part| match part {
                OutputPart::File { file } => Some(file),
                OutputPart::Text { .. } => None,
            })
            .collect(),
        BlockContent::Pictures { pictures, .. } =>
            pictures.iter_mut().map(|p| &mut p.file).collect(),
        BlockContent::Products { products, .. } =>
            products.iter_mut().flat_map(|p| &mut p.picture).collect(),
        BlockContent::Places { places, .. } =>
            places.iter_mut().flat_map(|p| &mut p.picture).collect(),
        _ => Vec::new(),
    }
}

/// Why a gated call asks, in words for the user, for the `reason` its node
/// gives: none for a reason this version doesn't know.
pub(crate) fn asks_why(reason: Option<GateReason>) -> Option<String> {
    let why = match reason? {
        GateReason::Exposed =>
            "This chat has read your mail or calendar, so the agent asks \
             first.",
        GateReason::Unsandboxed =>
            "This computer runs commands outside a sandbox, so the agent \
             asks first.",
        GateReason::Share =>
            "Only you can share this computer's folders, so the agent asks \
             first.",
        GateReason::ShareGuarded =>
            "This folder holds keys or logins, so anyone who reads the \
             folder can act as you.",
        GateReason::Pays => "This commits your money. It can't be taken back.",
        GateReason::Unknown => return None,
    };
    Some(why.to_owned())
}

#[cfg(test)]
pub(crate) mod test {
    use std::time::Duration;

    use lexe_bot_core::{
        api::{
            CreditEntry, CreditKind as CreditEntryKind, CreditsResponse, Offer,
            PayMethods,
        },
        ids::{
            BlobHash, ConnectionId, Effort, HomeId, ModelId, RoutineId,
            WriterId,
        },
        log::{
            BlobRef, Body, Connection, ConnectionProvider, ConnectionState,
            Grant, Home, HomeKind, Outcome, Record, Routine, RoutineRun,
            Schedule, SignedRecord, model::Model,
        },
        session::{ComputerState, DeltaField, Run, RunState, ToClient},
    };
    use lexe_byte_array::ByteArray;
    use lexe_crypto::{ed25519, rng::SysRng};
    use lexe_sha256::sha256;
    use serde_json::Map;

    use super::*;
    use crate::{
        account::Mark,
        client::Effect,
        keys::{Device, Keys},
        markdown::Inline,
        update::Update,
        view::{
            self, ErrorKind, ErrorView, HomeState, OrderStage, PreviewNote,
            PreviewRow, PreviewSubject, PreviewView, RatingView, RoutineRef,
            RunView, SyncState, TurnOutcome, WakeStep,
        },
    };

    pub(crate) fn device() -> WriterId {
        WriterId::from_array([0xd0; 16])
    }

    pub(crate) fn other_device() -> WriterId {
        WriterId::from_array([0xd1; 16])
    }

    pub(crate) fn home() -> HomeId {
        HomeId::from_array([0xa1; 16])
    }

    /// A request of the home, about `chat`.
    pub(crate) fn asks(chat: Option<ChatId>, request: Request) -> Body {
        Body::Request {
            home: home(),
            chat,
            request,
            run: None,
            trial: None,
        }
    }

    pub(crate) fn keys() -> Keys {
        Keys::from_seed_bytes([0xac; 32])
    }

    fn account_key() -> ed25519::KeyPair {
        keys().account
    }

    fn home_key() -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[0xa1; 32])
    }

    fn other_home() -> HomeId {
        HomeId::from_array([0xa2; 16])
    }

    fn other_home_key() -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[0xa2; 32])
    }

    pub(crate) fn chat() -> ChatId {
        ChatId::from_array([0xc1; 16])
    }

    pub(crate) fn id(byte: u8) -> NodeId {
        NodeId::from_array([byte; 16])
    }

    /// A log as a server keeps it, read by this device's state.
    pub(crate) struct Log {
        pub(crate) state: AccountState,
        seq: u64,
        counts: HashMap<WriterId, u64>,
        /// Each record appended, which a reload applies again.
        records: Vec<SignedRecord>,
    }

    impl Log {
        /// A log with a home, and a chat on it that this device asked for.
        pub(crate) fn new() -> Self {
            Self::with_home(HomeKind::Cloud)
        }

        /// As [`Self::new`], its home of `kind`.
        pub(crate) fn with_home(kind: HomeKind) -> Self {
            let mut log = Self {
                state: Self::empty(),
                seq: 0,
                counts: HashMap::new(),
                records: Vec::new(),
            };
            log.write(
                other_device(),
                Body::Home(Home {
                    home: home(),
                    home_kind: kind.into(),
                    name: "Cloud".to_owned(),
                    pk: *home_key().public_key(),
                    retired: false,
                    rest: Map::new(),
                }),
            );
            log
        }

        /// This device's state with nothing applied, the chat open, as of a
        /// session caught up with the log.
        fn empty() -> AccountState {
            let model = Model::new(*account_key().public_key(), 0);
            let mut state =
                AccountState::new(Device::with_writer(device()), model);
            state.open = Some(chat());
            state.caught_up = true;
            state.next_wakes.insert(home(), None);
            state
        }

        /// The state that a reload builds from the records appended.
        pub(crate) fn reload(&self) -> AccountState {
            let mut state = Self::empty();
            for (seq, record) in (1..).zip(&self.records) {
                state.apply(seq, Some(record.clone()), None, false).unwrap();
            }
            state
        }

        pub(crate) fn write(
            &mut self,
            writer: WriterId,
            body: Body,
        ) -> RecordRef {
            let record = self.next_record(writer, body);
            self.append(record)
        }

        fn next_record(&mut self, writer: WriterId, body: Body) -> Record {
            let n = self.counts.entry(writer).or_default();
            let record = Record {
                v: Record::VERSION,
                epoch: 0,
                writer,
                n: *n,
                at: 1_000 * self.seq,
                body,
                device: None,
            };
            *n += 1;
            record
        }

        /// Appends `record`, signed by its writer's key. This device's own
        /// are taken as written earlier, or as next in the outbox.
        pub(crate) fn append(&mut self, record: Record) -> RecordRef {
            let re = record.as_ref();
            let key = match HomeId::from_array(record.writer.to_array()) {
                h if h == home() => home_key(),
                h if h == other_home() => other_home_key(),
                _ => account_key(),
            };
            self.append_signed(SignedRecord::sign(&key, record));
            re
        }

        fn append_signed(&mut self, signed: SignedRecord) {
            self.seq += 1;
            self.records.push(signed.clone());
            self.state
                .apply(self.seq, Some(signed), None, false)
                .unwrap();
        }

        fn future_request(&mut self, writer: WriterId) -> RecordRef {
            let body = asks(Some(chat()), Request::Unknown);
            let record = self.next_record(writer, body);
            let re = record.as_ref();
            let mut json = serde_json::to_value(record).unwrap();
            json["body"]["request"] = serde_json::json!({
                "kind": "future_request", "extra": true,
            });
            let json = serde_json::to_vec(&json).unwrap();
            let keys = keys();
            let sealed = keys
                .log
                .seal_record_json(&mut SysRng::new(), &keys.account, &json)
                .unwrap();
            self.append_signed(keys.log.open_record(&sealed).unwrap());
            re
        }

        /// Sends a message from this device: shown at once, logged later.
        pub(crate) fn send(&mut self, text: &str) -> Record {
            let request = Request::Send {
                text: text.to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            };
            let body = asks(Some(chat()), request);
            let record = self.state.write(0, body, &keys()).unwrap();
            self.counts.insert(device(), record.n + 1);
            record
        }

        fn node(
            &mut self,
            id: NodeId,
            payload: Payload,
            re: Option<RecordRef>,
        ) {
            self.node_at(id, 0, payload, re);
        }

        /// Writes node `id` on the chat's head, at `at`, as its home.
        pub(crate) fn node_at(
            &mut self,
            id: NodeId,
            at: u64,
            payload: Payload,
            re: Option<RecordRef>,
        ) {
            let parent = self.state.model.chat(&chat()).and_then(|c| c.head);
            let node = Node {
                id,
                chat: chat(),
                parent,
                at,
                re,
                payload,
                harness: None,
            };
            self.write(home().into(), Body::Node(node));
        }

        /// The person's message, sent from Lisbon.
        fn user(&mut self, id: NodeId, text: &str, from: RecordRef) {
            self.node(
                id,
                Payload::User {
                    text: text.to_owned(),
                    attachments: Vec::new(),
                    author: from.writer,
                    from: Some(from),
                    tz: Some("Europe/Lisbon".to_owned()),
                },
                None,
            );
        }

        fn assistant(&mut self, id: NodeId, text: &str, reasoning: &str) {
            self.node(
                id,
                Payload::Assistant {
                    text: text.to_owned(),
                    reasoning: Some(reasoning.to_owned()),
                    model: ModelId::from("glm-5.3"),
                    usage: None,
                },
                None,
            );
        }

        pub(crate) fn delta(
            &mut self,
            item: NodeId,
            field: DeltaField,
            text: &str,
        ) {
            self.state.on_message(
                home(),
                ToClient::Delta {
                    chat: chat(),
                    item,
                    field,
                    text: text.to_owned(),
                },
                0,
            );
        }

        fn blocks(&mut self) -> Vec<Block> {
            self.state.blocks(chat(), 0)
        }

        fn keys(&mut self) -> Vec<String> {
            self.blocks().into_iter().map(|block| block.key).collect()
        }
    }

    /// A chat created on its home, with a first exchange.
    pub(crate) fn started() -> Log {
        started_on(Log::new())
    }

    /// A chat created on `log`'s home, with a first exchange.
    pub(crate) fn started_on(mut log: Log) -> Log {
        let request = Request::NewChat {
            chat: chat(),
            text: "Hi".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let re = log.write(device(), asks(None, request));
        log.write(
            home().into(),
            Body::Chat {
                chat: chat(),
                home: home(),
                title: "Hi".to_owned(),
                model: None,
                effort: None,
                level: None,
                re: None,
            },
        );
        log.user(id(1), "Hi", re);
        log.assistant(id(2), "Hello", "");
        log.write(
            home().into(),
            Body::Ack {
                re,
                outcome: Outcome::Done,
                cut: false,
            },
        );
        log
    }

    #[test]
    fn only_live_turns_wake_the_credit_poll() {
        let replay = started_on(Log::new());
        assert!(!replay.state.turn_ended);

        let mut live = Log::new();
        live.state.sync = SyncState::Live;
        assert!(started_on(live).state.turn_ended);
    }

    #[test]
    fn selection_refusals_leave_the_live_reply_alone() {
        let mut log = started();
        let send = log.send("Go on");
        log.append(send);
        log.delta(id(3), DeltaField::Text, "Working");
        log.state.on_message(home(), run(RunState::Idle), 1);
        for target in [
            serde_json::json!({"tee":"a"}),
            serde_json::json!({"later":"a"}),
            serde_json::Value::Null,
        ] {
            let request = serde_json::json!({
                "kind": "select_model", "target": target,
                "selection": RecordRef { writer: home().into(), n: 0 },
                "history": null, "privacy": null,
            });
            let request = serde_json::from_value(request).unwrap();
            let re = log.write(other_device(), asks(Some(chat()), request));
            ack(&mut log, re, failed("Update"));
            assert!(!log.state.live[0].answered);
        }
    }

    fn thinking() -> (Log, RecordRef) {
        thinking_on(started())
    }

    fn thinking_on(mut log: Log) -> (Log, RecordRef) {
        let turn = ask_turn(&mut log, message("Go on"));
        log.user(id(3), "Go on", turn);
        log.state.on_message(home(), run(RunState::Thinking), 0);
        (log, turn)
    }

    fn ack_and_idle(
        log: &mut Log,
        re: RecordRef,
        outcome: Outcome,
        idle_first: bool,
    ) {
        if idle_first {
            log.state.on_message(home(), run(RunState::Idle), 1);
        }
        ack(log, re, outcome);
        if !idle_first {
            log.state.on_message(home(), run(RunState::Idle), 1);
        }
    }

    fn reply_survives(
        log: &mut Log,
        turn: RecordRef,
        re: RecordRef,
        outcome: Outcome,
        idle_first: bool,
    ) {
        let streamed = log.block(id(4)).unwrap();
        assert!(matches!(
            streamed,
            BlockContent::Assistant {
                streaming: true,
                ..
            }
        ));

        let pending = log.state.unanswered().map(|p| p.re);
        assert_eq!(pending.collect::<Vec<_>>(), [turn, re]);
        ack_and_idle(log, re, outcome, idle_first);
        let pending = log.state.unanswered().map(|p| p.re);
        assert_eq!(pending.collect::<Vec<_>>(), [turn]);
        assert!(log.state.once.is_empty());
        assert_eq!(log.state.run(&chat()), RunView::Idle);
        let reply = log.block(id(4));
        assert_eq!(reply, Some(streamed), "idle_first={idle_first}");
        assert!(!log.state.live[0].answered);
    }

    fn reply_after_unknown_ack(idle_first: bool, outcome: Outcome) -> Log {
        let (mut log, turn) = thinking();
        log.delta(id(4), DeltaField::Text, "Working");
        let re = log.future_request(other_device());
        assert!(log.state.unanswered().any(|p| {
            p.re == re
                && p.chat == Some(chat())
                && p.request == &Request::Unknown
        }));
        reply_survives(&mut log, turn, re, outcome, idle_first);
        log
    }

    #[test]
    fn effort_changes_leave_the_live_reply_alone() {
        let change = |log: &mut Log, name: &str| {
            let effort = Some(Effort::from(name));
            let request = Request::SetEffort { effort };
            log.write(other_device(), asks(Some(chat()), request))
        };
        for idle_first in [true, false] {
            let (mut log, turn) = thinking();
            log.delta(id(4), DeltaField::Text, "Working");
            let re = change(&mut log, "xhigh");
            let refusal = failed("This model doesn't take that effort.");
            reply_survives(&mut log, turn, re, refusal, idle_first);

            let (mut log, turn) = thinking();
            log.delta(id(4), DeltaField::Text, "Working");
            let re = change(&mut log, "high");
            log.write(
                home().into(),
                Body::Chat {
                    chat: chat(),
                    home: home(),
                    title: "Hi".to_owned(),
                    model: None,
                    effort: Some(Effort::from("high")),
                    level: None,
                    re: None,
                },
            );
            reply_survives(&mut log, turn, re, Outcome::Done, idle_first);
        }
    }

    fn oversized_send() -> Request {
        let file = picture_blob(7, "image/jpeg", 1);
        Request::Send {
            text: "More".to_owned(),
            attachments: vec![file; log::MAX_ATTACHMENTS + 1],
            tz: None,
            after_stop: None,
            continues: false,
        }
    }

    #[test]
    fn refusing_a_follow_up_keeps_the_live_reply() {
        for idle_first in [true, false] {
            // The home can also refuse a withheld send within the limit.
            for (request, refusal) in [
                (oversized_send(), failed(&log::too_many_files())),
                (message("More"), failed("Refused")),
            ] {
                let machine = started_on(Log::with_home(HomeKind::Machine));
                let (mut log, turn) = thinking_on(machine);
                let body = asks(Some(chat()), request);
                let re = log.write(other_device(), body);
                log.delta(id(4), DeltaField::Text, "Working");
                reply_survives(&mut log, turn, re, refusal, idle_first);
                assert!(log.keys().contains(&request_key("end", re)));
            }
        }
    }

    #[test]
    fn a_queued_send_does_not_delay_the_openers_cleanup() {
        for idle_first in [true, false] {
            let (mut log, turn) = thinking();
            log.delta(id(4), DeltaField::Text, "Cut");
            let next = ask_turn(&mut log, message("More"));
            assert!(log.block(id(4)).is_some());
            ack_and_idle(&mut log, turn, failed("Down"), idle_first);
            let pending = log.state.unanswered().map(|p| p.re);
            assert_eq!(pending.collect::<Vec<_>>(), [next]);
            assert!(log.block(id(4)).is_none());
        }
    }

    #[test]
    fn an_oversized_send_refusal_leaves_time_for_the_reply_node() {
        for idle_first in [true, false] {
            let mut log = started();
            let bad =
                log.write(other_device(), asks(Some(chat()), oversized_send()));
            log.state.on_message(home(), run(RunState::Thinking), 0);
            log.delta(id(4), DeltaField::Text, "Working");
            let streamed = log.block(id(4)).unwrap();
            let refusal = failed(&log::too_many_files());
            ack_and_idle(&mut log, bad, refusal, idle_first);
            assert!(log.state.unanswered().next().is_none());
            let expiry = 1 + AccountState::LIVE_GRACE_MS;
            log.state.prune_live(expiry - 1);
            assert_eq!(log.block(id(4)), Some(streamed));

            let turn = ask_turn(&mut log, message("Go on"));
            log.user(id(3), "Go on", turn);
            log.assistant(id(4), "Working", "");
            assert!(log.state.live.is_empty());
            assert_eq!(log.keys()[2..], [id(3).to_string(), id(4).to_string()]);
        }
    }

    #[test]
    fn a_machine_refusal_keeps_the_reply_to_a_later_linked_send() {
        for idle_first in [true, false] {
            let mut log = started_on(Log::with_home(HomeKind::Machine));
            // The machine can withhold the first send outside the lane.
            let bad =
                log.write(other_device(), asks(Some(chat()), message("More")));
            let turn = ask_turn(&mut log, message("Go on"));
            log.user(id(3), "Go on", turn);
            log.state.on_message(home(), run(RunState::Thinking), 0);
            log.delta(id(4), DeltaField::Text, "Working");
            let streamed = log.block(id(4)).unwrap();
            ack_and_idle(&mut log, bad, failed("Down"), idle_first);
            let pending = log.state.unanswered().map(|p| p.re);
            assert_eq!(pending.collect::<Vec<_>>(), [turn]);
            assert_eq!(log.block(id(4)), Some(streamed));
            log.assistant(id(4), "Working", "");
            assert!(log.state.live.is_empty());
        }
    }

    fn writing_call(log: &mut Log) {
        log.state.on_message(home(), run(RunState::Thinking), 0);
        log.delta(id(4), DeltaField::ToolName, "write_file");
        assert!(matches!(
            log.block(id(4)),
            Some(BlockContent::ToolCall {
                status: ToolStatus::Writing,
                ..
            })
        ));
    }

    #[test]
    fn a_withheld_send_does_not_delay_a_failed_turns_cleanup() {
        for idle_first in [true, false] {
            for linked in [true, false] {
                let mut log = started_on(Log::with_home(HomeKind::Machine));
                let body = asks(Some(chat()), message("More"));
                let withheld = log.write(other_device(), body);
                let first = ask_turn(&mut log, message("Write"));
                // Preparation can fail before the user node is written.
                if linked {
                    log.user(id(3), "Write", first);
                }
                writing_call(&mut log);
                ack_and_idle(&mut log, first, failed("Down"), idle_first);
                let pending = log.state.unanswered().map(|p| p.re);
                assert_eq!(pending.collect::<Vec<_>>(), [withheld]);
                assert!(log.block(id(4)).is_none());

                // The machine refuses the earlier send only after the
                // next turn has started, still within the idle grace.
                let next = ask_turn(&mut log, message("Again"));
                log.state.on_message(home(), run(RunState::Thinking), 2);
                log.user(id(5), "Again", next);
                assert!(log.block(id(4)).is_none());
                log.delta(id(6), DeltaField::Text, "Working");
                let streamed = log.block(id(6)).unwrap();
                ack(&mut log, withheld, failed("Down"));
                let pending = log.state.unanswered().map(|p| p.re);
                assert_eq!(pending.collect::<Vec<_>>(), [next]);
                assert!(log.block(id(4)).is_none());
                log.state.on_message(home(), run(RunState::Idle), 3);
                assert_eq!(log.block(id(6)), Some(streamed));
                log.assistant(id(6), "Working", "");
                assert!(log.state.live.is_empty());
                ack(&mut log, next, Outcome::Done);
            }
        }
    }

    // The next turn finishes before the idle grace expires. Inspect it
    // before its own ack could clear a stale call.
    fn next_turn_without_call(log: &mut Log, nodes: &[u8]) {
        let next = ask_turn(log, message("Again"));
        log.state.on_message(home(), run(RunState::Thinking), 2);
        log.user(id(5), "Again", next);
        assert!(log.block(id(4)).is_none());
        log.assistant(id(6), "Done", "");
        let path = nodes.iter().map(|&n| id(n).to_string()).collect::<Vec<_>>();
        assert_eq!(log.keys()[2..], path[..]);
        ack(log, next, Outcome::Done);
        log.state.on_message(home(), run(RunState::Idle), 3);
        assert_eq!(log.keys()[2..], path[..]);
    }

    #[test]
    fn a_failed_machine_preparation_clears_the_unfinished_call() {
        for idle_first in [true, false] {
            let mut log = started_on(Log::with_home(HomeKind::Machine));
            let first = ask_turn(&mut log, message("Write"));
            writing_call(&mut log);
            // The preparation failed before the user node was written.
            ack_and_idle(&mut log, first, failed("Down"), idle_first);
            assert!(log.state.unanswered().next().is_none());
            assert_eq!(log.keys()[2..], [request_key("end", first)]);
            next_turn_without_call(&mut log, &[5, 6]);
        }
    }

    #[test]
    fn a_linked_opener_clears_a_call_streamed_before_its_request() {
        for idle_first in [true, false] {
            for kind in [HomeKind::Cloud, HomeKind::Machine] {
                let mut log = started_on(Log::with_home(kind));
                writing_call(&mut log);
                let first = ask_turn(&mut log, message("Write"));
                log.user(id(3), "Write", first);
                ack_and_idle(&mut log, first, failed("Down"), idle_first);
                assert!(log.state.unanswered().next().is_none());
                assert_eq!(
                    log.keys()[2..],
                    [id(3).to_string(), request_key("end", first)]
                );
                next_turn_without_call(&mut log, &[3, 5, 6]);
            }
        }
    }

    #[test]
    fn an_unknown_ack_leaves_the_reply_until_its_node() {
        for idle_first in [true, false] {
            let refusal = failed("Update");
            let mut log = reply_after_unknown_ack(idle_first, refusal);
            log.assistant(id(4), "Working", "");
            assert!(log.state.live.is_empty());
            assert!(matches!(
                log.block(id(4)),
                Some(BlockContent::Assistant {
                    streaming: false,
                    ..
                })
            ));
        }
    }

    #[test]
    fn an_unknown_ack_keeps_the_idle_grace_period() {
        let mut log = reply_after_unknown_ack(true, Outcome::Done);
        let expiry = 1 + AccountState::LIVE_GRACE_MS;
        log.state.prune_live(expiry - 1);
        assert!(log.block(id(4)).is_some());
        log.state.prune_live(expiry);
        assert!(log.block(id(4)).is_none());
    }

    #[test]
    fn this_devices_unknown_request_still_shows_its_refusal() {
        let mut log = started();
        let re = log.future_request(device());
        ack(&mut log, re, failed("Update"));
        assert!(matches!(
            log.state.once.as_slice(),
            [Update::Error { error }] if error.message.contains("Update")
        ));
    }

    /// A message's block holds what the person wrote alone, which is what a
    /// copy of it takes: the zone they sent it in, which only the model is
    /// told of, stays out.
    #[test]
    fn a_messages_block_holds_no_zone() {
        let mut log = started();
        let blocks = log.blocks();
        let texts = blocks.iter().filter_map(|block| match &block.content {
            BlockContent::User { text, .. } => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(texts.collect::<Vec<_>>(), ["Hi"]);
        assert!(!format!("{blocks:?}").contains("Lisbon"));
    }

    /// A message that a routine's run, or its home's try of it, sent names
    /// the routine, by the name it has now, if any, as it does once a reload
    /// reads the log again. The person's own message names none, even if a
    /// device's request that carries a `trial` sent it.
    #[test]
    fn a_runs_message_names_its_routine() {
        let plants = RoutineId::from_array([7; 16]);
        let routine = |name: Option<&str>| Body::Routine {
            routine: Routine {
                id: plants,
                home: home(),
                schedule: Schedule::At { at: 5 }.into(),
                prompt: "Water the plants".to_owned(),
                name: name.map(str::to_owned),
                chat: None,
                own_chat: None,
                enabled: true,
                auto: false,
                deleted: false,
                rest: Map::new(),
            },
            re: None,
        };
        // The chat that `writer`'s request with `run` and `trial` creates,
        // with the message it sends.
        let sent = |writer: WriterId, run, trial| {
            let mut log = Log::new();
            log.write(home().into(), routine(Some("Plants")));
            let request = Request::NewChat {
                chat: chat(),
                text: "Water the plants".to_owned(),
                attachments: Vec::new(),
                model: None,
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed: false,
            };
            let body = Body::Request {
                home: home(),
                chat: None,
                request,
                run,
                trial,
            };
            let re = log.write(writer, body);
            log.write(
                home().into(),
                Body::Chat {
                    chat: chat(),
                    home: home(),
                    title: "Plants".to_owned(),
                    model: None,
                    effort: None,
                    level: None,
                    re: None,
                },
            );
            log.user(id(1), "Water the plants", re);
            log
        };

        let shown = |blocks: Vec<Block>| {
            blocks.into_iter().find_map(|block| match block.content {
                BlockContent::User { routine, .. } => Some(routine),
                _ => None,
            })
        };
        let by = |name: Option<&str>| {
            Some(Some(RoutineRef {
                id: plants.to_string(),
                name: name.map(str::to_owned),
            }))
        };
        let run = Some(RoutineRun {
            routine: plants,
            at: 5,
        });
        let mut log = sent(home().into(), run, None);
        assert_eq!(shown(log.blocks()), by(Some("Plants")));
        assert_eq!(shown(log.reload().blocks(chat(), 0)), by(Some("Plants")));
        log.write(home().into(), routine(None));
        assert_eq!(shown(log.blocks()), by(None));

        let tried = sent(home().into(), None, Some(plants)).blocks();
        assert_eq!(shown(tried), by(Some("Plants")));
        let asked = sent(other_device(), None, Some(plants)).blocks();
        assert_eq!(shown(asked), Some(None));
        assert_eq!(shown(started().blocks()), Some(None));
    }

    /// `home`'s connection `n` to `address` at `provider`, granting `grants`.
    pub(crate) fn connection(
        home: HomeId,
        n: u8,
        provider: ConnectionProvider,
        address: &str,
        grants: Vec<Grant>,
    ) -> Connection {
        Connection {
            id: ConnectionId::from_array([n; 16]),
            home,
            provider,
            address: address.to_owned(),
            grants,
            state: ConnectionState::Connected,
        }
    }

    impl Log {
        /// Writes `connection`, as its home.
        pub(crate) fn connect(&mut self, connection: Connection) {
            let home = connection.home;
            let body = Body::Connection {
                connection,
                re: None,
            };
            self.write(home.into(), body);
        }

        /// Writes an `offer_connection` call, `node`, offering `kind`.
        fn offer(&mut self, node: NodeId, kind: &str, gate: Option<Gate>) {
            self.offer_of(node, &format!(r#"{{"kind":"{kind}"}}"#), gate);
        }

        /// Writes an `offer_connection` call, `node`, with `input`.
        fn offer_of(&mut self, node: NodeId, input: &str, gate: Option<Gate>) {
            let payload = Payload::ToolCall {
                call: format!("call_{node}"),
                name: "offer_connection".to_owned(),
                input: input.to_owned(),
                gate,
                reason: None,
                preview: None,
            };
            self.node(node, payload, None);
        }

        /// Writes the home's approval of offer `call`, as node `node`.
        fn settle(&mut self, call: NodeId, node: NodeId) {
            self.approve(call, true, node);
        }

        /// Writes the home's answer to `call`, as node `node`.
        fn approve(&mut self, call: NodeId, allow: bool, node: NodeId) {
            let approve = Request::Approve {
                call,
                allow,
                sig: None,
            };
            let re = self.write(home().into(), asks(Some(chat()), approve));
            let approval = Payload::Approval {
                call,
                allow,
                sig: None,
            };
            self.node(node, approval, Some(re));
        }

        /// The provider whose button alone offer `node`'s card shows.
        fn offered_provider(
            &mut self,
            node: NodeId,
        ) -> Option<view::ConnectionProvider> {
            let key = node.to_string();
            let block = self.blocks().into_iter().find(|b| b.key == key);
            match block.map(|block| block.content) {
                Some(BlockContent::Offer { provider, .. }) => provider,
                _ => panic!("A card"),
            }
        }

        /// What offer `node`'s card says under its title: its `why`, and
        /// what it adds to a connection.
        fn offer_lines(
            &mut self,
            node: NodeId,
        ) -> (Option<String>, Option<String>) {
            let key = node.to_string();
            let block = self.blocks().into_iter().find(|b| b.key == key);
            match block.map(|block| block.content) {
                Some(BlockContent::Offer { why, adds, .. }) => (why, adds),
                _ => panic!("A card"),
            }
        }

        /// The block of the call `node`, as an offer's state if it is one.
        fn offer_state(&mut self, node: NodeId) -> Option<OfferState> {
            let key = node.to_string();
            let block = self.blocks().into_iter().find(|b| b.key == key);
            match block.map(|block| block.content) {
                Some(BlockContent::Offer { home: h, state, .. })
                    if h == home().to_string() =>
                    Some(state),
                _ => None,
            }
        }
    }

    /// An `offer_connection` call shows as a card, not as an approval: it
    /// waits until its home approves it, as a connection now grants its
    /// kind; "Not now" declines it, at once while the answer is on its way;
    /// a message moves past it. One that went ahead unasked shows what
    /// grants its kind, or else is a plain call, as is one whose kind this
    /// version doesn't know.
    #[test]
    fn an_offer_shows_as_a_card() {
        let mut log = started();
        let address = "user@example.com";
        log.offer(id(3), "mail", Some(Gate::Approval));
        assert_eq!(log.offer_state(id(3)), Some(OfferState::Waiting));
        assert!(!log.keys().contains(&approval_key(id(3))));
        let blocks = log.blocks();
        let card = blocks.iter().find(|b| b.key == id(3).to_string());
        let Some(BlockContent::Offer { call, grant, .. }) =
            card.map(|b| &b.content)
        else {
            panic!("A card");
        };
        assert_eq!((call, *grant), (&id(3).to_string(), view::Grant::Mail));

        let google = ConnectionProvider::Google;
        log.connect(connection(home(), 1, google, address, vec![Grant::Mail]));
        let approve = Request::Approve {
            call: id(3),
            allow: true,
            sig: None,
        };
        let body = asks(Some(chat()), approve);
        let re = log.write(home().into(), body);
        let approval = Payload::Approval {
            call: id(3),
            allow: true,
            sig: None,
        };
        log.node(id(4), approval, Some(re));
        let connected = OfferState::Connected {
            address: address.to_owned(),
        };
        assert_eq!(log.offer_state(id(3)), Some(connected.clone()));

        log.offer(id(5), "calendar", Some(Gate::Approval));
        let not_now = Request::Approve {
            call: id(5),
            allow: false,
            sig: None,
        };
        let body = asks(Some(chat()), not_now);
        log.state.write(0, body, &keys()).unwrap();
        assert_eq!(log.offer_state(id(5)), Some(OfferState::Declined));

        let mut log = started();
        log.offer(id(3), "calendar", Some(Gate::Approval));
        let result = Payload::ToolResult {
            call: format!("call_{}", id(3)),
            output: Vec::new(),
            is_error: true,
        };
        log.node(id(4), result, None);
        assert_eq!(log.offer_state(id(3)), Some(OfferState::MovedOn));

        log.connect(connection(home(), 1, google, address, vec![Grant::Mail]));
        log.offer(id(5), "mail", None);
        assert_eq!(log.offer_state(id(5)), Some(connected));
        for (node, kind) in [(id(6), "calendar"), (id(7), "contacts")] {
            log.offer(node, kind, None);
            assert_eq!(log.offer_state(node), None);
            let blocks = log.blocks();
            let plain = blocks.iter().find(|b| b.key == node.to_string());
            let plain = plain.map(|block| &block.content);
            assert!(matches!(plain, Some(BlockContent::ToolCall { .. })));
        }
    }

    impl Log {
        /// Writes `request_folder` call `node` with `input`, which waits for
        /// an approval if there is a `reason`.
        fn request_folder(
            &mut self,
            node: NodeId,
            input: &str,
            reason: Option<GateReason>,
        ) {
            let payload = Payload::ToolCall {
                call: format!("call_{node}"),
                name: "request_folder".to_owned(),
                input: input.to_owned(),
                gate: reason.map(|_| Gate::Approval),
                reason,
                preview: None,
            };
            self.node(node, payload, None);
        }

        /// Writes the result of `call`, failed or not, as node `node`.
        fn result(&mut self, call: NodeId, node: NodeId, is_error: bool) {
            let result = Payload::ToolResult {
                call: format!("call_{call}"),
                output: Vec::new(),
                is_error,
            };
            self.node(node, result, None);
        }
    }

    /// A gated `request_folder` call shows as a card, not as an approval,
    /// with the command that shares its folder. Allowed, it reads "Shared"
    /// once its result does, and "Not shared yet" once the result fails;
    /// denied or passed by, "Not now". One that didn't ask, or whose input
    /// this client doesn't take, is a plain call.
    #[test]
    fn a_request_for_a_folder_shows_as_a_card() {
        let mut log = started();
        let input = serde_json::json!({
            "path": "~/My Docs",
            "access": "read",
            "why": "To read\nthe notes",
        });
        let input = &input.to_string();
        log.request_folder(id(3), input, Some(GateReason::ShareGuarded));
        assert!(!log.keys().contains(&approval_key(id(3))));
        let card = |state| BlockContent::FolderRequest {
            call: id(3).to_string(),
            path: "~/My Docs".to_owned(),
            change: false,
            why: Some("To read the notes".to_owned()),
            computer: "Cloud".to_owned(),
            command: "lexebot folders add ~/'My Docs' --read-only".to_owned(),
            warning: asks_why(Some(GateReason::ShareGuarded)),
            state,
        };
        assert_eq!(log.block(id(3)), Some(card(FolderRequestState::Asked)));

        // "I've shared it", on its way, then written, then the result.
        let approve = Request::Approve {
            call: id(3),
            allow: true,
            sig: None,
        };
        log.state
            .write(0, asks(Some(chat()), approve), &keys())
            .unwrap();
        let answering = FolderRequestState::Answering { allow: true };
        assert_eq!(log.block(id(3)), Some(card(answering)));
        log.approve(id(3), true, id(4));
        assert_eq!(log.block(id(3)), Some(card(answering)));
        log.result(id(3), id(5), false);
        let shared = card(FolderRequestState::Shared);
        assert_eq!(log.block(id(3)), Some(shared));

        let ended = [
            (Some(true), FolderRequestState::NotShared),
            (Some(false), FolderRequestState::NotNow),
            (None, FolderRequestState::NotNow),
        ];
        for (allow, ended) in ended {
            let mut log = started();
            log.request_folder(id(3), input, Some(GateReason::Share));
            if let Some(allow) = allow {
                log.approve(id(3), allow, id(4));
            }
            log.result(id(3), id(5), true);
            let Some(BlockContent::FolderRequest { state, warning, .. }) =
                log.block(id(3))
            else {
                panic!("A card");
            };
            assert_eq!((state, warning), (ended, None), "{allow:?}");
        }

        let mut log = started();
        log.request_folder(id(3), input, None);
        let relative = r#"{"path":"docs","access":"read"}"#;
        log.request_folder(id(4), relative, Some(GateReason::Share));
        for node in [id(3), id(4)] {
            let plain = log.block(node);
            assert!(matches!(plain, Some(BlockContent::ToolCall { .. })));
        }
        assert!(log.keys().contains(&approval_key(id(4))));
    }

    /// A gated call that a stopped turn left waiting shows as the next
    /// message leaves it, asking nothing: a folder request "Not now", an
    /// offer passed by, and any other call failed, with no approval. The
    /// stop's notice stays.
    #[test]
    fn a_stopped_turn_leaves_nothing_to_answer() {
        let folder = r#"{"path":"~/docs","access":"read"}"#;
        let shell = Payload::ToolCall {
            call: "call_shell".to_owned(),
            name: "shell".to_owned(),
            input: r#"{"command":"uname -s"}"#.to_owned(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: None,
        };
        let answerable = |content: &BlockContent| match content {
            BlockContent::Approval { state, .. } =>
                !matches!(state, ApprovalState::Answered { .. }),
            BlockContent::FolderRequest { state, .. } => matches!(
                state,
                FolderRequestState::Asked
                    | FolderRequestState::Answering { .. }
            ),
            BlockContent::Offer { state, .. } => *state == OfferState::Waiting,
            _ => false,
        };
        for kind in ["folder", "offer", "shell"] {
            let mut log = started();
            let sent = ask_turn(&mut log, message("Look"));
            log.user(id(3), "Look", sent);
            match kind {
                "folder" =>
                    log.request_folder(id(4), folder, Some(GateReason::Share)),
                "offer" => log.offer(id(4), "mail", Some(Gate::Approval)),
                _ => log.node(id(4), shell.clone(), None),
            }
            ack(&mut log, sent, Outcome::Stopped);

            let blocks = log.blocks();
            assert!(
                !blocks.iter().any(|b| answerable(&b.content)),
                "{blocks:?}"
            );
            let shown = [id(3).to_string(), id(4).to_string()];
            let end = request_key("end", sent);
            assert_eq!(log.keys()[2..], [&shown[..], &[end]].concat());
            match (kind, log.block(id(4))) {
                ("folder", Some(BlockContent::FolderRequest { state, .. })) =>
                    assert_eq!(state, FolderRequestState::NotNow),
                ("offer", Some(BlockContent::Offer { state, .. })) =>
                    assert_eq!(state, OfferState::MovedOn),
                (
                    "shell",
                    Some(BlockContent::ToolCall { status, output, .. }),
                ) => assert_eq!((status, output), (ToolStatus::Failed, vec![])),
                (kind, other) => panic!("{kind}: {other:?}"),
            }
        }
    }

    /// An offer's card shows its `why` as the tool takes it, and none for
    /// an older call; one naming an account connected for other grants
    /// says so, as the home's record had it when the offer was made.
    #[test]
    fn an_offer_says_why_and_what_it_adds() {
        use serde_json::json;

        let mut log = started();
        let google = ConnectionProvider::Google;
        let ada = "ada@example.com";
        let grants = vec![Grant::Calendar, Grant::Files];
        log.connect(connection(home(), 1, google, ada, grants));
        let long = "a".repeat(offer::MAX_WHY_CHARS + 1);
        let why = "To look for the Hatch order";
        let adds = "ada@example.com is connected for calendar and files. \
                    This adds mail.";
        let cases = [
            (json!({ "kind": "mail" }), None, None),
            (
                json!({ "kind": "mail", "why": " To look\n" }),
                Some("To look"),
                None,
            ),
            (json!({ "kind": "mail", "why": long }), None, None),
            (
                json!({ "kind": "mail", "why": why, "account": ada }),
                Some(why),
                Some(adds),
            ),
            (
                json!({ "kind": "files", "why": why, "account": ada }),
                Some(why),
                None,
            ),
        ];
        for (n, (input, why, adds)) in (3..).zip(cases) {
            let input = input.to_string();
            log.offer_of(id(n), &input, Some(Gate::Approval));
            let lines = (why.map(str::to_owned), adds.map(str::to_owned));
            assert_eq!(log.offer_lines(id(n)), lines, "{input}");
        }

        // Named before Ada connected, or once she broke, it adds to nothing.
        let mut log = started();
        let mail = json!({ "kind": "mail", "why": why, "account": ada });
        let mail = mail.to_string();
        log.offer_of(id(3), &mail, Some(Gate::Approval));
        log.connect(connection(home(), 1, google, ada, vec![Grant::Calendar]));
        let broken = Connection {
            state: ConnectionState::Broken {
                why: "Google refused the grant".to_owned(),
            },
            ..connection(home(), 1, google, ada, vec![Grant::Calendar])
        };
        log.connect(broken);
        log.offer_of(id(4), &mail, Some(Gate::Approval));
        for node in [id(3), id(4)] {
            assert_eq!(log.offer_lines(node), (Some(why.to_owned()), None));
        }
    }

    /// An offer that names a provider, or an account there, shows that
    /// provider's button alone, the account's though it ended while the
    /// offer waits. "Connected" names the connection that settled it, made
    /// after it at that provider, or the one its result names; a broken
    /// connection gives nothing.
    #[test]
    fn an_offer_names_what_it_connects() {
        let mut log = started();
        let google = ConnectionProvider::Google;
        let ada = "ada@example.com";
        log.connect(connection(home(), 1, google, ada, vec![Grant::Mail]));
        let cases = [
            (r#"{"kind":"mail"}"#, None),
            (
                r#"{"kind":"mail","provider":"microsoft"}"#,
                Some(view::ConnectionProvider::Microsoft),
            ),
            (
                r#"{"kind":"mail","account":" ADA@example.com"}"#,
                Some(view::ConnectionProvider::Google),
            ),
        ];
        for (n, (input, provider)) in (3..).zip(cases) {
            log.offer_of(id(n), input, Some(Gate::Approval));
            assert_eq!(log.offered_provider(id(n)), provider, "{input}");
        }

        // Ada was there before the offer, and Bob connected after it.
        let mut log = started();
        log.connect(connection(home(), 1, google, ada, vec![Grant::Mail]));
        let another = r#"{"kind":"mail","another":true}"#;
        log.offer_of(id(3), another, Some(Gate::Approval));
        let bob = "bob@example.com";
        log.connect(connection(home(), 2, google, bob, vec![Grant::Mail]));
        log.settle(id(3), id(4));
        let connected = |address: &str| {
            Some(OfferState::Connected {
                address: address.to_owned(),
            })
        };
        assert_eq!(log.offer_state(id(3)), connected(bob));
        let text = "{\"connected\":\"carol@outlook.com\",\"grants\":\"mail\",\
                    \"note\":\"Suggest next steps.\"}";
        let result = Payload::ToolResult {
            call: format!("call_{}", id(3)),
            output: vec![Part::Text {
                text: text.to_owned(),
            }],
            is_error: false,
        };
        log.node(id(5), result, None);
        assert_eq!(log.offer_state(id(3)), connected("carol@outlook.com"));

        // Ada at Google is named, then disconnected; Ada at Microsoft
        // doesn't settle the offer, and Bob at Google does.
        let mut log = started();
        log.connect(connection(home(), 1, google, ada, vec![Grant::Mail]));
        let mend = r#"{"kind":"mail","account":"ada@example.com"}"#;
        log.offer_of(id(3), mend, Some(Gate::Approval));
        log.connect(Connection {
            state: ConnectionState::Disconnected { revoked: true },
            ..connection(home(), 1, google, ada, vec![Grant::Mail])
        });
        let microsoft = ConnectionProvider::Microsoft;
        log.connect(connection(home(), 2, microsoft, ada, vec![Grant::Mail]));
        let named = Some(view::ConnectionProvider::Google);
        assert_eq!(log.offered_provider(id(3)), named);
        log.connect(connection(home(), 3, google, bob, vec![Grant::Mail]));
        log.settle(id(3), id(4));
        assert_eq!(log.offer_state(id(3)), connected(bob));

        // Ada at Microsoft, connected after the offer beside Ada at Google,
        // goes by her name.
        let mut log = started();
        log.connect(connection(home(), 1, google, ada, vec![Grant::Mail]));
        log.offer_of(id(3), another, Some(Gate::Approval));
        log.connect(connection(home(), 2, microsoft, ada, vec![Grant::Mail]));
        log.settle(id(3), id(4));
        let name = "ada@example.com (Microsoft)";
        assert_eq!(log.offer_state(id(3)), connected(name));

        let mut log = started();
        let broken = Connection {
            state: ConnectionState::Broken {
                why: "Google refused the grant".to_owned(),
            },
            ..connection(home(), 1, google, ada, vec![Grant::Mail])
        };
        log.connect(broken);
        log.offer(id(3), "mail", None);
        assert_eq!(log.offer_state(id(3)), None);
    }

    impl Log {
        /// Writes `ask_user` call `n` with `input`, and its result as node
        /// `n + 1`, failed or not, if there is one.
        fn ask(&mut self, n: u8, input: &str, failed: Option<bool>) {
            let call = Payload::ToolCall {
                call: format!("call_{n}"),
                name: "ask_user".to_owned(),
                input: input.to_owned(),
                gate: None,
                reason: None,
                preview: None,
            };
            self.node(id(n), call, None);
            let Some(is_error) = failed else { return };
            let result = Payload::ToolResult {
                call: format!("call_{n}"),
                output: vec![Part::Text {
                    text: "Asked.".to_owned(),
                }],
                is_error,
            };
            self.node(id(n + 1), result, None);
        }

        /// The block of node `node`.
        fn block(&mut self, node: NodeId) -> Option<BlockContent> {
            let key = node.to_string();
            let block = self.blocks().into_iter().find(|b| b.key == key);
            block.map(|block| block.content)
        }
    }

    fn ask_input(question: &str, options: &[&str]) -> String {
        serde_json::json!({ "question": question, "options": options })
            .to_string()
    }

    /// The card of question `call`, cleaned, in `state`.
    fn question_card(call: u8, state: QuestionState) -> BlockContent {
        BlockContent::Question {
            call: id(call).to_string(),
            question: "Which size?".to_owned(),
            options: vec!["Small".to_owned(), "Large".to_owned()],
            state,
        }
    }

    /// An `ask_user` call that ran shows as a card of its question and
    /// options, cleaned. It waits until a message follows it, sent or in
    /// the chat, which answers it with an option's text or other words, as
    /// on the branch shown.
    #[test]
    fn a_question_shows_as_a_card() {
        let input = ask_input("Which\n size?\u{202E}", &["Small", "Large"]);
        let asked = || {
            let mut log = started();
            log.ask(3, &input, Some(false));
            log
        };
        let mut log = asked();
        let waiting = question_card(3, QuestionState::Waiting);
        assert_eq!(log.block(id(3)), Some(waiting));
        let picked = |picked| QuestionState::Answered { picked };
        log.send("Small");
        assert_eq!(log.block(id(3)), Some(question_card(3, picked(Some(0)))));

        let mut log = asked();
        let re = ask_turn(&mut log, message("Large"));
        log.user(id(5), "Large", re);
        assert_eq!(log.block(id(3)), Some(question_card(3, picked(Some(1)))));

        // An edit of the answer is another branch.
        show_head(&mut log, id(4));
        let re = ask_turn(&mut log, message("Medium, if there is one"));
        log.user(id(6), "Medium, if there is one", re);
        assert_eq!(log.block(id(3)), Some(question_card(3, picked(None))));
        show_head(&mut log, id(5));
        assert_eq!(log.block(id(3)), Some(question_card(3, picked(Some(1)))));
    }

    /// A question's input reads as its tool takes it: of a field given
    /// twice, for one, the last counts.
    #[test]
    fn a_question_reads_as_its_tool_takes_it() {
        let input = concat!(
            r#"{"question":"Which?","question":"Which size?","#,
            r#""options":["Small","Large"]}"#,
        );
        let mut log = started();
        log.ask(3, input, Some(false));
        let waiting = question_card(3, QuestionState::Waiting);
        assert_eq!(log.block(id(3)), Some(waiting));
    }

    /// A question shows as a plain call while it is written or runs, and
    /// once it failed, or if the tool wouldn't take its input.
    #[test]
    fn a_question_that_cant_show_is_a_plain_call() {
        let good = ask_input("Which size?", &["Small", "Large"]);
        let long = "a".repeat(81);
        let inputs = [
            (good.clone(), None),
            (good, Some(true)),
            (ask_input("Which size?", &["Small"]), Some(false)),
            (ask_input("Which size?", &["Small", &long]), Some(false)),
            (ask_input("Which size?", &["Small", "small"]), Some(false)),
            ("{\"question\":".to_owned(), Some(false)),
        ];
        for (input, failed) in inputs {
            let mut log = started();
            log.ask(3, &input, failed);
            let block = log.block(id(3));
            let Some(BlockContent::ToolCall { title, .. }) = block else {
                panic!("A plain call: {input}, {failed:?}, {block:?}");
            };
            let action = match failed {
                Some(false) => "Asked",
                _ => "Asking",
            };
            assert_eq!(title.action, action);
        }
    }

    /// The card of hand-over `call`, cleaned, in `state`.
    fn hand_over_card(call: u8, state: QuestionState) -> BlockContent {
        BlockContent::HandOver {
            call: id(call).to_string(),
            task: "Sign in to shop.example".to_owned(),
            answers: vec!["Done".to_owned(), "I couldn't".to_owned()],
            state,
        }
    }

    /// A `browser_hand_over` call that ran shows as a card of its task,
    /// cleaned, and of its two answers. It waits until a message follows
    /// it, which answers it as a question's does.
    #[test]
    fn a_hand_over_shows_as_a_card() {
        let input = r#"{"task":"Sign in to\nshop.example\u202e"}"#;
        let handed_over = || {
            let mut log = started();
            let ran = Some(("Handed over.", &[][..], false));
            log.call(3, HandOver::TOOL, input, ran);
            log
        };
        let mut log = handed_over();
        let waiting = hand_over_card(3, QuestionState::Waiting);
        assert_eq!(log.block(id(3)), Some(waiting));
        let picked = |picked| QuestionState::Answered { picked };
        log.send(HandOver::COULD_NOT);
        let couldnt = hand_over_card(3, picked(Some(1)));
        assert_eq!(log.block(id(3)), Some(couldnt));

        let mut log = handed_over();
        log.send("Never mind, I'll do it later");
        assert_eq!(log.block(id(3)), Some(hand_over_card(3, picked(None))));
    }

    /// A hand-over shows as a plain call while it is written or runs, and
    /// once it failed, or if the tool wouldn't take its input.
    #[test]
    fn a_hand_over_that_cant_show_is_a_plain_call() {
        let good = r#"{"task":"Sign in"}"#;
        let long = format!(r#"{{"task":"{}"}}"#, "a".repeat(81));
        let inputs = [
            (good, None),
            (good, Some(true)),
            (r#"{"task":" "}"#, Some(false)),
            (long.as_str(), Some(false)),
            ("{}", Some(false)),
        ];
        for (input, failed) in inputs {
            let mut log = started();
            let result = failed.map(|failed| ("Handed over.", &[][..], failed));
            log.call(3, HandOver::TOOL, input, result);
            let block = log.block(id(3));
            let Some(BlockContent::ToolCall { title, .. }) = block else {
                panic!("A plain call: {input}, {failed:?}, {block:?}");
            };
            let action = match failed {
                Some(false) => "Handed over",
                _ => "Handing over",
            };
            assert_eq!(title.action, action);
        }
    }

    /// Whether call `node`'s block offers to watch the browser.
    fn watches(log: &mut Log, node: NodeId) -> bool {
        match log.block(node) {
            Some(BlockContent::ToolCall { watch, .. }) => watch,
            block => panic!("A call: {block:?}"),
        }
    }

    /// A browser call written in a cloud home's chat offers to watch the
    /// tab, run or not; another tool's call doesn't, nor does a browser
    /// call still being written, or one in a machine home's chat.
    #[test]
    fn a_browser_call_offers_to_watch() {
        let mut log = started();
        let opened = Some(("Opened.", &[][..], false));
        log.call(3, "browser_open", "{}", opened);
        assert!(watches(&mut log, id(3)));
        log.call(5, "browser_read", "{}", None);
        assert!(watches(&mut log, id(5)));
        log.call(7, "shell", "{}", None);
        assert!(!watches(&mut log, id(7)));
        log.delta(id(9), DeltaField::ToolName, "browser_click");
        assert!(!watches(&mut log, id(9)));

        let mut log = started_on(Log::with_home(HomeKind::Machine));
        log.call(3, "browser_open", "{}", None);
        assert!(!watches(&mut log, id(3)));
    }

    /// A cloud home's chat offers its browser once a browser call of it is
    /// written, whatever branch shows, as the chat keeps one tab; a machine
    /// home's chat never does.
    #[test]
    fn a_chat_with_a_browser_call_offers_its_browser() {
        let browser = |log: &Log| log.state.chat_view().unwrap().browser;
        let mut log = started();
        log.call(3, "shell", "{}", None);
        log.delta(id(5), DeltaField::ToolName, "browser_click");
        assert!(!browser(&log));
        log.call(5, "browser_click", "{}", None);
        assert!(browser(&log));
        show_head(&mut log, id(2));
        assert!(browser(&log));

        let mut log = started_on(Log::with_home(HomeKind::Machine));
        log.call(3, "browser_open", "{}", None);
        assert!(!browser(&log));
    }

    /// A running browser call whose output ends with the line it says while
    /// it waits for the user to give back control is titled with it, until
    /// its output goes on. Another tool's call keeps its own title.
    #[test]
    fn a_waiting_browser_call_says_so() {
        let title = |name: &str, pieces: &[&str]| {
            let mut log = started();
            log.call(3, name, "{}", None);
            for piece in pieces {
                log.delta(id(4), DeltaField::ToolOutput, piece);
            }
            match log.block(id(3)) {
                Some(BlockContent::ToolCall { title, .. }) => title,
                block => panic!("A call: {block:?}"),
            }
        };
        let waiting = ToolTitle {
            action: browser::WAITING.to_owned(),
            detail: None,
        };
        let line = format!("{}\n", browser::WAITING);
        assert_eq!(title("browser_read", &["Reading.\n", &line]), waiting);
        let read = title("browser_read", &[&line, "Read."]);
        assert_eq!(read.action, "Reading the page");
        assert_eq!(title("shell", &[&line]).action, "Running");
    }

    impl Log {
        /// Writes `show_pictures` call `n` with `input`, and its result as
        /// node `n + 1`, of the text `said` and `blobs`, failed or not, if
        /// there is one.
        fn show(
            &mut self,
            n: u8,
            input: &str,
            result: Option<(&str, &[BlobRef], bool)>,
        ) {
            self.call(n, Pictures::TOOL, input, result);
        }

        /// Writes call `n` of tool `name` with `input`, and its result as
        /// node `n + 1`, of the text `said` and `blobs`, failed or not, if
        /// there is one.
        fn call(
            &mut self,
            n: u8,
            name: &str,
            input: &str,
            result: Option<(&str, &[BlobRef], bool)>,
        ) {
            let call = Payload::ToolCall {
                call: format!("call_{n}"),
                name: name.to_owned(),
                input: input.to_owned(),
                gate: None,
                reason: None,
                preview: None,
            };
            self.node(id(n), call, None);
            let Some((said, blobs, is_error)) = result else {
                return;
            };
            let blobs =
                blobs.iter().map(|blob| Part::Blob { blob: blob.clone() });
            let result = Payload::ToolResult {
                call: format!("call_{n}"),
                output: [Part::Text {
                    text: said.to_owned(),
                }]
                .into_iter()
                .chain(blobs)
                .collect(),
                is_error,
            };
            self.node(id(n + 1), result, None);
        }
    }

    /// Blob `n`, a picture of `media_type` and `size` bytes.
    fn picture_blob(n: u8, media_type: &str, size: u64) -> BlobRef {
        BlobRef {
            hash: BlobHash::from_array([n; 32]),
            name: Some(format!("picture-{n}.jpg")),
            media_type: media_type.to_owned(),
            size,
            rest: Map::new(),
        }
    }

    /// Three pictures to show: the first with a caption and a link, both to
    /// be cleaned, the second with neither, the third with a caption.
    fn pictures_input() -> String {
        serde_json::json!({ "pictures": [
            {
                "url": "https://cdn.example/1.jpg",
                "caption": " Blue\n mug ",
                "link": "https://shop.example/blue",
            },
            { "url": "https://cdn.example/2.png", "link": "" },
            { "url": "https://cdn.example/3.png", "caption": "Red mug" },
        ] })
        .to_string()
    }

    /// A `show_pictures` call that showed pictures shows as a card of each
    /// shown, in order, with its blob, caption and link, cleaned: a JPEG or
    /// a PNG of at most 1 MiB.
    #[test]
    fn pictures_show_as_a_card() {
        let said = r#"{"shown":[1,3],"not_shown":[{"picture":2,"why":"no"}]}"#;
        let max = PictureView::MAX_SIZE;
        let blobs = [
            picture_blob(1, "image/jpeg", 1000),
            picture_blob(3, "image/png", max),
        ];
        let mut log = started();
        log.show(3, &pictures_input(), Some((said, &blobs, false)));
        let picture = |blob, caption: &str, link: Option<&str>| PictureView {
            file: AttachmentView::of(blob),
            caption: Some(caption.to_owned()),
            link: link.map(str::to_owned),
        };
        let expected = BlockContent::Pictures {
            call: id(3).to_string(),
            pictures: vec![
                picture(
                    &blobs[0],
                    "Blue mug",
                    Some("https://shop.example/blue"),
                ),
                picture(&blobs[1], "Red mug", None),
            ],
        };
        assert_eq!(log.block(id(3)), Some(expected));
    }

    /// A `show_pictures` call shows as a plain call while it is written or
    /// runs, once it failed, and if the tool wouldn't take its input, its
    /// result doesn't pair a blob with each picture it says it showed, or
    /// a device wouldn't draw one of them.
    #[test]
    fn pictures_that_cant_show_are_a_plain_call() {
        let good = pictures_input();
        let shown = r#"{"shown":[1]}"#;
        let jpeg = |size| [picture_blob(1, "image/jpeg", size)];
        let gif = [picture_blob(1, "image/gif", 1000)];
        let two = [
            picture_blob(1, "image/jpeg", 1),
            picture_blob(2, "image/png", 1),
        ];
        let over = PictureView::MAX_SIZE + 1;
        let none = r#"{"shown":[],"not_shown":[{"picture":1,"why":"no"}]}"#;
        let cases = [
            (good.clone(), None),
            (good.clone(), Some((shown, &jpeg(1)[..], true))),
            (good.clone(), Some((none, &[][..], true))),
            (good.clone(), Some((shown, &jpeg(over)[..], false))),
            (good.clone(), Some((shown, &gif[..], false))),
            (good.clone(), Some((shown, &two[..], false))),
            (
                good.clone(),
                Some((r#"{"shown":[1,2]}"#, &jpeg(1)[..], false)),
            ),
            (
                good.clone(),
                Some((r#"{"shown":[4]}"#, &jpeg(1)[..], false)),
            ),
            (good, Some(("Shown.", &jpeg(1)[..], false))),
            (
                r#"{"pictures":[]}"#.to_owned(),
                Some((shown, &jpeg(1)[..], false)),
            ),
            (
                r#"{"pictures":"#.to_owned(),
                Some((shown, &jpeg(1)[..], false)),
            ),
        ];
        for (input, result) in cases {
            let mut log = started();
            log.show(3, &input, result);
            let block = log.block(id(3));
            let Some(BlockContent::ToolCall { title, .. }) = block else {
                panic!("A plain call: {input}, {result:?}, {block:?}");
            };
            let action = match result {
                Some((_, _, false)) => "Showed pictures",
                _ => "Showing pictures",
            };
            assert_eq!(title.action, action);
        }
    }

    /// Three products to show: the first with its picture and every label,
    /// to be cleaned, the second without a picture, the third with one.
    fn products_input() -> String {
        serde_json::json!({ "products": [
            {
                "name": " Blue\n mug \u{202E}",
                "link": "https://shop.example/blue",
                "price": "$18.00",
                "shop": "Mug\u{200F} Shop",
                "note": "Won't break",
                "picture": "https://cdn.example/1.jpg",
            },
            { "name": "Green mug", "link": "https://shop.example/green" },
            {
                "name": "Red mug",
                "link": "https://shop.example/red",
                "picture": "https://cdn.example/3.png",
            },
        ] })
        .to_string()
    }

    /// A `show_products` call shows as a card of each product, in order,
    /// cleaned, each with the blob of its picture if the result shows it: a
    /// JPEG or a PNG of at most 1 MiB. A product without a picture, or
    /// whose picture wasn't shown, has none.
    #[test]
    fn products_show_as_cards() {
        let said = r#"{"shown":[1],"not_shown":[{"picture":3,"why":"no"}]}"#;
        let blobs = [picture_blob(1, "image/jpeg", PictureView::MAX_SIZE)];
        let mut log = started();
        log.call(
            3,
            Products::TOOL,
            &products_input(),
            Some((said, &blobs, false)),
        );
        let product = |name: &str, link: &str| ProductView {
            name: name.to_owned(),
            link: format!("https://shop.example/{link}"),
            price: None,
            shop: None,
            note: None,
            picture: None,
        };
        let expected = BlockContent::Products {
            call: id(3).to_string(),
            products: vec![
                ProductView {
                    price: Some("$18.00".to_owned()),
                    shop: Some("Mug Shop".to_owned()),
                    note: Some("Won't break".to_owned()),
                    picture: Some(AttachmentView::of(&blobs[0])),
                    ..product("Blue mug", "blue")
                },
                product("Green mug", "green"),
                product("Red mug", "red"),
            ],
        };
        assert_eq!(log.block(id(3)), Some(expected));

        // Products whose pictures all failed show without them.
        let none = r#"{"shown":[],"not_shown":[{"picture":1,"why":"no"}]}"#;
        let mut log = started();
        log.call(
            3,
            Products::TOOL,
            &products_input(),
            Some((none, &[], false)),
        );
        let Some(BlockContent::Products { products, .. }) = log.block(id(3))
        else {
            panic!("A card of products");
        };
        assert!(products.iter().all(|p| p.picture.is_none()));
    }

    /// A `show_products` call shows as a plain call while it is written or
    /// runs, once it failed, and if the tool wouldn't take its input, its
    /// result doesn't pair a blob with each picture it says it showed, or a
    /// device wouldn't draw one of them.
    #[test]
    fn products_that_cant_show_are_a_plain_call() {
        let good = products_input();
        let shown = r#"{"shown":[1]}"#;
        let jpeg = |size| [picture_blob(1, "image/jpeg", size)];
        let gif = [picture_blob(1, "image/gif", 1000)];
        let over = PictureView::MAX_SIZE + 1;
        let bad_link =
            good.replace("https://shop.example/green", "javascript:x");
        let cases = [
            (good.clone(), None),
            (good.clone(), Some((shown, &jpeg(1)[..], true))),
            (good.clone(), Some((shown, &jpeg(over)[..], false))),
            (good.clone(), Some((shown, &gif[..], false))),
            (good.clone(), Some((shown, &[][..], false))),
            (
                good.clone(),
                Some((r#"{"shown":[2]}"#, &jpeg(1)[..], false)),
            ),
            (
                good.clone(),
                Some((r#"{"shown":[4]}"#, &jpeg(1)[..], false)),
            ),
            (good.clone(), Some(("Shown.", &[][..], false))),
            (bad_link, Some((shown, &jpeg(1)[..], false))),
            (
                r#"{"products":[]}"#.to_owned(),
                Some((r#"{"shown":[]}"#, &[][..], false)),
            ),
        ];
        for (input, result) in cases {
            let mut log = started();
            log.call(3, Products::TOOL, &input, result);
            let block = log.block(id(3));
            let Some(BlockContent::ToolCall { title, .. }) = block else {
                panic!("A plain call: {input}, {result:?}, {block:?}");
            };
            let action = match result {
                Some((_, _, false)) => "Showed products",
                _ => "Showing products",
            };
            assert_eq!(title.action, action);
        }
    }

    /// Two places to show: the first with its picture and every label, to
    /// be cleaned, the second bare.
    fn places_input() -> String {
        serde_json::json!({ "places": [
            {
                "name": " Harbor Park\n Courts \u{202E}",
                "kind": "Tennis courts",
                "address": "12 Quay Street",
                "rating": { "score": 4.5, "by": "Rate It", "count": 120 },
                "hours": "Lights until 10 PM",
                "note": "Six lit courts",
                "link": "https://rate.example/harbor-park",
                "picture": "https://cdn.example/1.jpg",
            },
            { "name": "Elm Courts" },
        ] })
        .to_string()
    }

    /// A `show_places` call shows as a card of each place, in order,
    /// cleaned, each with the blob of its picture if the result shows it,
    /// and its rating to one decimal. A place without a picture, or whose
    /// picture wasn't shown, has none.
    #[test]
    fn places_show_as_cards() {
        let said = r#"{"shown":[1]}"#;
        let blobs = [picture_blob(1, "image/jpeg", PictureView::MAX_SIZE)];
        let mut log = started();
        log.call(
            3,
            Places::TOOL,
            &places_input(),
            Some((said, &blobs, false)),
        );
        let elm = PlaceCardView {
            name: "Elm Courts".to_owned(),
            kind: None,
            address: None,
            rating: None,
            hours: None,
            note: None,
            link: None,
            picture: None,
        };
        let harbor = PlaceCardView {
            name: "Harbor Park Courts".to_owned(),
            kind: Some("Tennis courts".to_owned()),
            address: Some("12 Quay Street".to_owned()),
            rating: Some(RatingView {
                score: "4.5".to_owned(),
                by: "Rate It".to_owned(),
                count: Some(120),
            }),
            hours: Some("Lights until 10 PM".to_owned()),
            note: Some("Six lit courts".to_owned()),
            link: Some("https://rate.example/harbor-park".to_owned()),
            picture: Some(AttachmentView::of(&blobs[0])),
        };
        let expected = BlockContent::Places {
            call: id(3).to_string(),
            places: vec![harbor, elm.clone()],
        };
        assert_eq!(log.block(id(3)), Some(expected));

        // A place whose picture failed shows without it, and a whole score
        // has its decimal.
        let none = r#"{"shown":[],"not_shown":[{"picture":1,"why":"no"}]}"#;
        let input = places_input().replace("4.5", "4");
        let mut log = started();
        log.call(3, Places::TOOL, &input, Some((none, &[], false)));
        let Some(BlockContent::Places { places, .. }) = log.block(id(3)) else {
            panic!("A card of places");
        };
        assert_eq!(places[0].picture, None);
        let score = places[0].rating.as_ref().map(|r| r.score.as_str());
        assert_eq!(score, Some("4.0"));
        assert_eq!(places[1], elm);
    }

    /// A `show_places` call shows as a plain call while it is written or
    /// runs, once it failed, and if the tool wouldn't take its input, or its
    /// result doesn't pair a blob with each picture it says it showed, or a
    /// device wouldn't draw one of them.
    #[test]
    fn places_that_cant_show_are_a_plain_call() {
        let good = places_input();
        let shown = r#"{"shown":[1]}"#;
        let jpeg = |size| [picture_blob(1, "image/jpeg", size)];
        let over = PictureView::MAX_SIZE + 1;
        let unrated = good.replace("4.5", "9");
        let cases = [
            (good.clone(), None),
            (good.clone(), Some((shown, &jpeg(1)[..], true))),
            (good.clone(), Some((shown, &jpeg(over)[..], false))),
            (
                good.clone(),
                Some((r#"{"shown":[2]}"#, &jpeg(1)[..], false)),
            ),
            (good, Some(("Shown.", &[][..], false))),
            (unrated, Some((shown, &jpeg(1)[..], false))),
            (
                r#"{"places":[]}"#.to_owned(),
                Some((r#"{"shown":[]}"#, &[][..], false)),
            ),
        ];
        for (input, result) in cases {
            let mut log = started();
            log.call(3, Places::TOOL, &input, result);
            let block = log.block(id(3));
            let Some(BlockContent::ToolCall { title, .. }) = block else {
                panic!("A plain call: {input}, {result:?}, {block:?}");
            };
            let action = match result {
                Some((_, _, false)) => "Showed places",
                _ => "Showing places",
            };
            assert_eq!(title.action, action);
        }
    }

    /// A `show_order` call that ran shows as a card of the order, cleaned;
    /// it shows as a plain call while it is written or runs, once it
    /// failed, and if the tool wouldn't take its input.
    #[test]
    fn an_order_shows_as_a_card() {
        let input = serde_json::json!({
            "shop": "Mug\u{202E} Shop",
            "stage": "out_for_delivery",
            "items": ["Blue mug", " Red\nmug "],
            "tracking": "1Z999",
            "link": "https://shop.example/orders/1",
        })
        .to_string();
        let said = "The user sees the order's card.";
        let mut log = started();
        log.call(3, Order::TOOL, &input, Some((said, &[], false)));
        let expected = BlockContent::Order {
            call: id(3).to_string(),
            order: OrderView {
                shop: "Mug Shop".to_owned(),
                stage: OrderStage::OutForDelivery,
                items: vec!["Blue mug".to_owned(), "Red mug".to_owned()],
                number: None,
                total: None,
                placed: None,
                carrier: None,
                tracking: Some("1Z999".to_owned()),
                arrives: None,
                link: Some("https://shop.example/orders/1".to_owned()),
            },
        };
        assert_eq!(log.block(id(3)), Some(expected));

        let returned = input.replace("out_for_delivery", "returned");
        let cases = [
            (input.clone(), None),
            (input, Some((said, &[][..], true))),
            (returned, Some((said, &[][..], false))),
        ];
        for (input, result) in cases {
            let mut log = started();
            log.call(3, Order::TOOL, &input, result);
            let block = log.block(id(3));
            let Some(BlockContent::ToolCall { .. }) = block else {
                panic!("A plain call: {input}, {result:?}, {block:?}");
            };
        }
    }

    /// A home's connections show by address, and of the disconnected only
    /// the last, while no other is to its account. A Google connection
    /// names the other homes connected to the same account, as Google
    /// revokes per account.
    #[test]
    fn shows_each_homes_connections() {
        let mut log = Log::new();
        log.write(
            other_device(),
            Body::Home(Home {
                home: other_home(),
                home_kind: HomeKind::Machine.into(),
                name: "Laptop".to_owned(),
                pk: *other_home_key().public_key(),
                retired: false,
                rest: Map::new(),
            }),
        );
        let (google, microsoft) =
            (ConnectionProvider::Google, ConnectionProvider::Microsoft);
        let mail = || vec![Grant::Mail, Grant::Unknown];
        log.connect(connection(home(), 1, google, "b@example.com", mail()));
        log.connect(connection(home(), 2, microsoft, "a@work.example", mail()));
        let theirs =
            connection(other_home(), 3, google, "B@example.com", mail());
        log.connect(theirs);
        let shown = |log: &Log| log.state.connection_views(home());
        let views = shown(&log);
        let addresses = views.iter().map(|v| v.address.as_str());
        assert_eq!(
            addresses.collect::<Vec<_>>(),
            ["a@work.example", "b@example.com"]
        );
        assert_eq!(views[0].also_on, Vec::<String>::new());
        assert_eq!(views[1].also_on, ["Laptop"]);
        assert_eq!(views[1].grants, [view::Grant::Mail]);
        let work = Some("https://myapps.microsoft.com".to_owned());
        assert_eq!(views[0].revoke_at, work);

        // Disconnected, Microsoft's shows until the account connects again.
        let gone = |n: u8, provider| Connection {
            state: ConnectionState::Disconnected { revoked: false },
            ..connection(home(), n, provider, "a@work.example", mail())
        };
        log.connect(gone(2, microsoft));
        let disconnected =
            view::ConnectionState::Disconnected { revoked: false };
        assert_eq!(shown(&log)[0].state, disconnected);
        log.connect(connection(home(), 4, microsoft, "a@work.example", mail()));
        let views = shown(&log);
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].id, ConnectionId::from_array([4; 16]).to_string());

        // Only the last disconnected shows.
        log.connect(gone(4, microsoft));
        log.connect(Connection {
            state: ConnectionState::Disconnected { revoked: true },
            ..connection(home(), 1, google, "b@example.com", mail())
        });
        let views = shown(&log);
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].address, "b@example.com");
    }

    /// A chat's whole life: asked for and shown at once, created and
    /// answered by its home, rewound, renamed, then deleted.
    #[test]
    fn a_chats_whole_life() {
        let mut log = Log::new();
        let request = Request::NewChat {
            chat: chat(),
            text: "Hi there".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let body = asks(None, request);
        let record = log.state.write(0, body, &keys()).unwrap();
        let summary = |log: &Log| log.state.chat_summaries().pop().unwrap();
        assert_eq!(summary(&log).title, "Hi there");
        assert!(summary(&log).pending);

        let re = log.append(record);
        let created = |title: &str| Body::Chat {
            chat: chat(),
            home: home(),
            title: title.to_owned(),
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        log.write(home().into(), created("Greeting"));
        log.user(id(1), "Hi there", re);
        log.assistant(id(2), "Hello", "");
        let ack = |re| Body::Ack {
            re,
            outcome: Outcome::Done,
            cut: false,
        };
        log.write(home().into(), ack(re));
        assert!(!summary(&log).pending);
        assert_eq!(summary(&log).title, "Greeting");

        // A second turn, then the head moved back to before it.
        let record = log.send("More");
        let re = log.append(record);
        log.user(id(3), "More", re);
        log.assistant(id(4), "Yes", "");
        log.write(home().into(), ack(re));
        assert_eq!(log.keys().len(), 4);
        let rewind = Request::SetHead { head: Some(id(2)) };
        let body = asks(Some(chat()), rewind);
        let record = log.state.write(0, body, &keys()).unwrap();
        let re = log.append(record);
        log.write(
            home().into(),
            Body::Head {
                chat: chat(),
                head: Some(id(2)),
                re: Some(re),
            },
        );
        assert_eq!(log.keys(), [id(1).to_string(), id(2).to_string()]);

        log.write(home().into(), created("Hello again"));
        assert_eq!(summary(&log).title, "Hello again");

        let record = log.state.write(0, Body::Delete { chat: chat() }, &keys());
        log.append(record.unwrap());
        assert_eq!(log.state.chat_summaries(), []);
        assert_eq!(log.state.model.rejected(), []);
    }

    /// A title its home writes after a chat's first turn, a `chat` record
    /// that answers nothing, changes only the chat's title: a turn that
    /// waits still waits, and the open chat shows the same blocks.
    #[test]
    fn a_homes_title_changes_only_the_title() {
        let mut log = started();
        let record = log.send("More");
        log.append(record);
        let summary = |log: &Log| log.state.chat_summaries().pop().unwrap();
        let (before, blocks) = (summary(&log), log.blocks());
        assert_eq!(before.run, RunView::Queued);

        let title = Body::Chat {
            chat: chat(),
            home: home(),
            title: "Greetings".to_owned(),
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        log.write(home().into(), title);
        let after = summary(&log);
        assert_eq!(after.title, "Greetings");
        assert_eq!((after.run, after.pending), (before.run, before.pending));
        assert_eq!(log.blocks(), blocks);
        assert_eq!(log.state.model.rejected(), []);
    }

    /// This device's records leave the outbox only in the order it wrote
    /// them, each as it sealed it. One out of order refuses the log and
    /// keeps the outbox; a rejected one says what was refused; a copy of
    /// one taken already changes nothing.
    #[test]
    fn this_devices_records_come_in_order() {
        let mut log = started();
        let request = Request::NewChat {
            chat: ChatId::from_array([0xc2; 16]),
            text: "New".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let new_chat = asks(None, request);
        let new_chat = log.state.write(0, new_chat, &keys()).unwrap();
        let send = log.send("To the new chat");
        let hashes = log
            .state
            .outbox
            .iter()
            .map(|mine| sha256::digest(&mine.sealed).to_array())
            .collect::<Vec<_>>();
        let signed = |record: &Record| {
            Some(SignedRecord::sign(&account_key(), record.clone()))
        };

        // The send, delivered first, is out of order.
        let applied =
            log.state
                .apply(log.seq + 1, signed(&send), Some(hashes[1]), true);
        assert!(applied.is_err());
        assert_eq!(log.state.outbox.len(), 2);

        // In order, each leaves, and other bytes at an `n` don't pass.
        let mut state = started().state;
        state.outbox = log.state.outbox.clone();
        let seq = state.model.seq();
        let other = Some([0; 32]);
        assert!(
            state
                .apply(seq + 1, signed(&new_chat), other, true)
                .is_err()
        );
        let mut state = started().state;
        state.outbox = log.state.outbox.clone();
        state
            .apply(seq + 1, signed(&new_chat), Some(hashes[0]), true)
            .unwrap();
        assert_eq!(state.outbox.len(), 1);
        state
            .apply(seq + 2, signed(&send), Some(hashes[1]), true)
            .unwrap();
        assert!(state.outbox.is_empty());

        // A copy, as of a retried append, changes nothing.
        state
            .apply(seq + 3, signed(&send), Some(hashes[1]), true)
            .unwrap();
        assert!(state.once.is_empty());
    }

    /// Of the credit history's reads, one runs at a time, a later one
    /// overtakes it, and only a first page's balance counts. A failed read
    /// says why, and keeps what was read.
    #[test]
    fn reads_credits_in_turn() {
        let mut log = started();
        let state = &mut log.state;
        let page = |balance_micro, next: Option<&str>| {
            let entry = CreditEntry {
                kind: CreditEntryKind::Compute,
                at: 0,
                micro: -1,
                total_micro: -1,
                note: None,
                paid_cents: None,
                period: None,
            };
            let offer = Offer {
                plan_cents: 2_500,
                allowance_micro: 5_000_000,
                topup_min_cents: 1_000,
                topup_default_cents: 2_500,
                topup_max_cents: 100_000,
                plan_methods: Vec::new(),
                topup_methods: Vec::new(),
                lexe_read_only: false,
                plan_free_months: 0,
                search_micro: None,
                apple: None,
            };
            Ok(CreditsResponse {
                balance_micro,
                spendable_micro: balance_micro,
                plan: None,
                free: None,
                offer,
                wallet: None,
                methods: PayMethods::default(),
                entries: vec![entry],
                next: next.map(str::to_owned),
            })
        };
        let view = |state: &AccountState| state.credit_history_view().unwrap();
        let balance = |state: &AccountState| {
            view(state).credits.map(|credits| credits.balance_micro)
        };

        let top = state.read_credits();
        state.credits_read(top, true, page(100, Some("first")));
        let (more, before) = state.read_more_credits().unwrap();
        assert_eq!(before, "first");
        assert!(state.read_more_credits().is_none());

        // A read from the top overtakes the next page's.
        let top = state.read_credits();
        state.credits_read(more, false, page(7, None));
        assert!(view(state).loading);
        assert_eq!(view(state).entries.len(), 1);
        state.credits_read(top, true, page(200, Some("second")));
        assert_eq!(balance(state), Some(200));
        assert!(view(state).more);

        // A later page's balance is older than the first's.
        let (more, _) = state.read_more_credits().unwrap();
        state.credits_read(more, false, page(999, None));
        assert_eq!(balance(state), Some(200));
        assert_eq!(view(state).entries.len(), 2);
        assert!(!view(state).more);

        let top = state.read_credits();
        let down = ErrorView::new(ErrorKind::Network, "Down");
        state.credits_read(top, true, Err(down.clone()));
        assert_eq!(view(state).error, Some(down));
        assert!(!view(state).loading);
        assert_eq!(view(state).entries.len(), 2);
    }

    /// A requested chat that no home has answered shows when it was asked,
    /// whether only the outbox has its request or the log does too.
    #[test]
    fn a_requested_chat_keeps_its_time() {
        let mut log = started();
        let request = Request::NewChat {
            chat: ChatId::from_array([0xc3; 16]),
            text: "Later".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let at = 1_700_000_000_000;
        let body = asks(None, request);
        let record = log.state.write(at, body, &keys()).unwrap();
        let requested = |state: &AccountState| {
            let chats = state.chat_summaries().into_iter();
            chats
                .filter(|chat| chat.pending)
                .map(|chat| chat.updated_at)
        };
        assert_eq!(requested(&log.state).collect::<Vec<_>>(), [at]);

        let hash = sha256::digest(&log.state.outbox[0].sealed).to_array();
        let signed = SignedRecord::sign(&account_key(), record);
        log.state
            .apply(log.seq + 1, Some(signed), Some(hash), true)
            .unwrap();
        assert!(log.state.outbox.is_empty());
        assert_eq!(requested(&log.state).collect::<Vec<_>>(), [at]);
    }

    /// The replica's records of this device's are checked against the
    /// outbox as fresh ones are: one from before the outbox's first passes,
    /// while one out of order refuses the log.
    #[test]
    fn replays_this_devices_records_against_the_outbox() {
        let mut log = started();
        let taken = log.send("Taken");
        log.send("First");
        let second = log.send("Second");
        let signed = |record: &Record| {
            Some(SignedRecord::sign(&account_key(), record.clone()))
        };
        let hash = |n: u64| {
            let mine = log.state.outbox.iter().find(|m| m.record.n == n);
            mine.map(|mine| sha256::digest(&mine.sealed).to_array())
        };

        // As after a restart, once the log took the first of them.
        let mut state = started().state;
        state.outbox = log.state.outbox[1..].to_vec();
        let seq = state.model.seq();
        state
            .apply(seq + 1, signed(&taken), hash(taken.n), false)
            .unwrap();
        let applied =
            state.apply(seq + 2, signed(&second), hash(second.n), false);
        assert!(applied.is_err());
        assert_eq!(state.outbox.len(), 2);
    }

    /// Whose a message or an approval is comes from the request that the
    /// model says it answers, never from what its home wrote in it.
    #[test]
    fn a_home_cant_say_whose_it_is() {
        let mut log = started();
        log.state.device_name = Some("Phone".to_owned());
        let claimed = Payload::User {
            text: "Not mine".to_owned(),
            attachments: Vec::new(),
            author: device(),
            from: Some(RecordRef {
                writer: device(),
                n: 999,
            }),
            tz: None,
        };
        log.node(id(3), claimed, None);
        let mine = |log: &mut Log| {
            let blocks = log.blocks();
            let users = blocks.iter().filter_map(|b| match &b.content {
                BlockContent::User { mine, text, .. } =>
                    Some((*mine, text.clone())),
                _ => None,
            });
            users.collect::<Vec<_>>()
        };
        let users = mine(&mut log);
        assert_eq!(users[0], (true, "Hi".to_owned()));
        assert_eq!(users[1], (false, "Not mine".to_owned()));

        // Two gated calls, which both devices asked to approve: the home
        // answers the other device's request for one, and this device's for
        // the other.
        let call = |n: u8| Payload::ToolCall {
            call: format!("call_{n}"),
            name: "write".to_owned(),
            input: "{}".to_owned(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: None,
        };
        let approve = |n: u8| {
            let request = Request::Approve {
                call: id(n),
                allow: true,
                sig: None,
            };
            asks(Some(chat()), request)
        };
        let approval = |n: u8| Payload::Approval {
            call: id(n),
            allow: true,
            sig: None,
        };
        log.node(id(4), call(4), None);
        log.write(other_device(), approve(4));
        let record = log.state.write(0, approve(4), &keys()).unwrap();
        let other_re = RecordRef {
            writer: other_device(),
            n: log.counts[&other_device()] - 1,
        };
        log.append(record);
        log.node(id(5), approval(4), Some(other_re));
        log.node(id(6), call(6), None);
        let record = log.state.write(0, approve(6), &keys()).unwrap();
        let mine_re = record.as_ref();
        log.append(record);
        log.node(id(7), approval(6), Some(mine_re));

        let by = |log: &mut Log, call: NodeId| {
            let blocks = log.blocks();
            blocks.into_iter().find_map(|b| match b.content {
                BlockContent::Approval {
                    call: c,
                    state: ApprovalState::Answered { by, .. },
                    ..
                } if c == call.to_string() => Some(by),
                _ => None,
            })
        };
        assert_eq!(by(&mut log, id(4)), Some(None));
        assert_eq!(by(&mut log, id(6)), Some(Some("Phone".to_owned())));
    }

    /// What a running shell call, `id(3)`, shows of its output, streamed in
    /// `pieces` for its result, `id(4)`.
    fn running_output(pieces: impl IntoIterator<Item = String>) -> String {
        let mut log = started();
        let call = Payload::ToolCall {
            call: "call_3".to_owned(),
            name: "shell".to_owned(),
            input: "{}".to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node(id(3), call, None);
        for piece in pieces {
            log.delta(id(4), DeltaField::ToolOutput, &piece);
        }
        let key = id(3).to_string();
        let block = log.blocks().into_iter().find(|b| b.key == key);
        let Some(BlockContent::ToolCall {
            status: ToolStatus::Running,
            output,
            ..
        }) = block.map(|block| block.content)
        else {
            panic!("A running call");
        };
        match output.as_slice() {
            [OutputPart::Text { text }] => text.clone(),
            _ => panic!("Its output's text"),
        }
    }

    /// A running call shows its output's last lines, as its result will keep
    /// them, under a count of the rest, however the output came: in many
    /// reads, in one larger than what is kept, or as the home's own tail of
    /// it, to a device that started watching late.
    #[test]
    fn a_running_call_shows_its_outputs_last_lines() {
        let lines =
            |from: usize| (from..=10_000).map(|i| format!("line {i}\n"));
        let many = running_output(lines(1));
        let note = "[8000 earlier lines not shown]\nline 8001\n";
        assert!(many.starts_with(note), "{}", &many[..40]);
        assert!(many.ends_with("\nline 9999\nline 10000\n"));
        assert_eq!(running_output([lines(1).collect()]), many);

        let late =
            running_output([format!("…{}", lines(2).collect::<String>())]);
        let note = "[7999 earlier lines not shown]\nline 8001\n";
        assert!(late.starts_with(note), "{}", &late[..40]);
    }

    /// A running call's output in one unbroken line shows its end, from a
    /// character's start, and says that earlier output isn't shown.
    #[test]
    fn a_running_calls_unbroken_output_shows_its_end() {
        let shown = running_output((0..30).map(|_| "語".repeat(1_000)));
        let kept = shown.strip_prefix("[Earlier output not shown]\n");
        let kept = kept.expect("A note");
        assert_eq!(kept.len(), 17_066 * 3);
        assert!(kept.chars().all(|c| c == '語'));
    }

    /// A message moved past a gated call: the home ended it with an error
    /// and no answer, so it shows as failed and asks for none.
    #[test]
    fn a_call_moved_past_asks_nothing() {
        let mut log = started();
        let call = Payload::ToolCall {
            call: "call_3".to_owned(),
            name: "shell".to_owned(),
            input: "{}".to_owned(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: None,
        };
        log.node(id(3), call, None);
        assert!(log.keys().contains(&approval_key(id(3))));

        let result = Payload::ToolResult {
            call: "call_3".to_owned(),
            output: Vec::new(),
            is_error: true,
        };
        log.node(id(4), result, None);
        assert!(!log.keys().contains(&approval_key(id(3))));
        let failed = log.blocks().into_iter().any(|block| {
            matches!(
                block.content,
                BlockContent::ToolCall {
                    status: ToolStatus::Failed,
                    ..
                }
            )
        });
        assert!(failed);
    }

    /// A failed shell call whose command ran reads as run, as the shell
    /// tool's last paragraph says: one that exited non-zero, which carries
    /// its exit status, one that timed out, one killed, and one whose runner
    /// failed. One refused before it ran, one whose text was cut to fit the
    /// log, and another tool's read as calls that failed.
    #[test]
    fn a_failed_shell_call_that_ran_reads_as_run() {
        let cut = "[Cut to fit the log: 10 of 20 bytes kept.]";
        let runner = "The command's runner failed; its exit status is unknown.";
        let ended = [
            ("shell", "Dec 1\n\nCommand exited with code 1".to_owned()),
            ("shell", "Command exited with code 127".to_owned()),
            (
                "shell",
                "starting\n\nCommand timed out after 5 seconds".to_owned(),
            ),
            ("shell", "Command was killed".to_owned()),
            ("shell", format!("partial\n\n{runner}")),
            (
                "shell",
                "Invalid timeout: must be a finite number of seconds"
                    .to_owned(),
            ),
            ("shell", format!("a\n\nCommand exited with code 2\n\n{cut}")),
            ("read", "Command exited with code 1".to_owned()),
        ];
        let mut log = started();
        for ((name, text), n) in ended.into_iter().zip((3..).step_by(2)) {
            let call = Payload::ToolCall {
                call: format!("call_{n}"),
                name: name.to_owned(),
                input: r#"{"command":"date"}"#.to_owned(),
                gate: None,
                reason: None,
                preview: None,
            };
            log.node(id(n), call, None);
            let result = Payload::ToolResult {
                call: format!("call_{n}"),
                output: vec![Part::Text { text }],
                is_error: true,
            };
            log.node(id(n + 1), result, None);
        }

        let shown = log
            .blocks()
            .into_iter()
            .filter_map(|block| match block.content {
                BlockContent::ToolCall {
                    status: ToolStatus::Failed,
                    exit_code,
                    title,
                    ..
                } => Some((exit_code, title.action)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let said = [
            (Some(1), "Ran"),
            (Some(127), "Ran"),
            (None, "Ran"),
            (None, "Ran"),
            (None, "Ran"),
            (None, "Running"),
            (None, "Running"),
            (None, "Reading"),
        ];
        assert_eq!(shown, said.map(|(code, action)| (code, action.to_owned())));
    }

    /// An approval says why it asks when its call's node gives a reason
    /// this version knows: a call outside a machine's sandbox, an older
    /// node's call that read mail first, or a step that can't be taken
    /// back, carries the words, and a call that gives no reason, or a later
    /// version's, carries none.
    #[test]
    fn an_approval_says_why_it_asks() {
        let mut log = started();
        let call = |n: u8, reason| Payload::ToolCall {
            call: format!("call_{n}"),
            name: "shell".to_owned(),
            input: "{}".to_owned(),
            gate: Some(Gate::Approval),
            reason,
            preview: None,
        };
        log.node(id(3), call(3, Some(GateReason::Unsandboxed)), None);
        log.node(id(4), call(4, Some(GateReason::Exposed)), None);
        log.node(id(5), call(5, None), None);
        log.node(id(6), call(6, Some(GateReason::Unknown)), None);
        log.node(id(7), call(7, Some(GateReason::Pays)), None);

        let whys = log
            .blocks()
            .into_iter()
            .filter_map(|block| match block.content {
                BlockContent::Approval { why, .. } => Some(why),
                _ => None,
            })
            .collect::<Vec<_>>();
        let unsandboxed = "This computer runs commands outside a sandbox, so \
                           the agent asks first.";
        let exposed = "This chat has read your mail or calendar, so the agent \
                       asks first.";
        let pays = "This commits your money. It can't be taken back.";
        let said = [Some(unsandboxed), Some(exposed), None, None, Some(pays)];
        assert_eq!(whys, said.map(|why| why.map(str::to_owned)));
    }

    /// An approval says what its call will do, as its node's preview says,
    /// capped as this release's home caps it, as a home of another may
    /// write more, and laid out by the forms of its lines; a node without a
    /// preview says nothing more. The call's own block shows none of it.
    #[test]
    fn an_approval_says_what_its_call_will_do() {
        // The block of a call that gives `preview`, and its approval's.
        let shown = |preview: Option<&str>| {
            let mut log = started();
            let call = Payload::ToolCall {
                call: "call_3".to_owned(),
                name: "delete_event".to_owned(),
                input: r#"{"id":"e1","notify":true}"#.to_owned(),
                gate: Some(Gate::Approval),
                reason: None,
                preview: preview.map(str::to_owned),
            };
            log.node(id(3), call, None);
            let blocks = log.blocks();
            let call = blocks.iter().find_map(|block| match &block.content {
                BlockContent::ToolCall { .. } => Some(block.content.clone()),
                _ => None,
            });
            let said = blocks.iter().find_map(|block| match &block.content {
                BlockContent::Approval { preview, .. } => Some(preview.clone()),
                _ => None,
            });
            (call.expect("A call"), said.expect("An approval"))
        };
        // A preview of `name` alone and plain `rows`.
        let plain = |name: String, rows: Vec<String>| PreviewView {
            subject: PreviewSubject::DeletedEvent,
            name,
            detail: None,
            rows: rows
                .into_iter()
                .map(|text| PreviewRow::Text { text })
                .collect(),
            notes: Vec::new(),
        };

        let deletes = "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                       Note: Emails the guest, bo@example.com\n\
                       Deletes the event";
        let (previewed, said) = shown(Some(deletes));
        let laid_out = PreviewView {
            subject: PreviewSubject::DeletedEvent,
            name: "“Sync”".to_owned(),
            detail: Some("Fri, Dec 18, 2026, 3:00\u{a0}PM".to_owned()),
            rows: vec![PreviewRow::Text {
                text: "Deletes the event".to_owned(),
            }],
            notes: vec![PreviewNote {
                text: "Emails the guest, bo@example.com".to_owned(),
                list: None,
            }],
        };
        assert_eq!(said, Some(laid_out));
        let (call, said) = shown(None);
        assert_eq!(said, None);
        assert_eq!(previewed, call);

        let numbers = (1..=13).map(|n| n.to_string()).collect::<Vec<_>>();
        let (_, said) = shown(Some(&numbers.join("\n")));
        let mut cut = numbers[..12].to_vec();
        cut[11].push('…');
        let first = cut.remove(0);
        assert_eq!(said, Some(plain(first, cut)));
        let long = format!("\u{202E}{}\nDeletes it", "a".repeat(1300));
        let (_, said) = shown(Some(&long));
        let cut = format!("{}…", "a".repeat(1199));
        assert_eq!(said, Some(plain(cut, Vec::new())));
    }

    /// The approval of a press that pays shows its preview's lines as they
    /// are: what the model said it settles, as a note here, is no note.
    #[test]
    fn a_press_that_pays_is_previewed_plain() {
        let mut log = started();
        let settles = "Note: no charge today";
        let preview =
            text::press_preview("“Pay · now”", "shop.example", None, settles);
        let call = Payload::ToolCall {
            call: "call_3".to_owned(),
            name: "browser_click".to_owned(),
            input: r#"{"pays":true}"#.to_owned(),
            gate: Some(Gate::SignedApproval),
            reason: Some(GateReason::Pays),
            preview: Some(preview),
        };
        log.node(id(3), call, None);

        let said =
            log.blocks()
                .into_iter()
                .find_map(|block| match block.content {
                    BlockContent::Approval { preview, .. } => preview,
                    _ => None,
                });
        let plain = PreviewView {
            subject: PreviewSubject::Other,
            name: "Press “Pay · now” on shop.example".to_owned(),
            detail: None,
            rows: vec![PreviewRow::Text {
                text: settles.to_owned(),
            }],
            notes: Vec::new(),
        };
        assert_eq!(said, Some(plain));
    }

    /// An approval names what its call does as the call's block does, not
    /// by the tool's name.
    #[test]
    fn an_approval_reads_as_its_calls_title() {
        let mut log = started();
        let call = Payload::ToolCall {
            call: "call_3".to_owned(),
            name: "shell".to_owned(),
            input: r#"{"command":"ls -la"}"#.to_owned(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: None,
        };
        log.node(id(3), call, None);

        let titles = log
            .blocks()
            .into_iter()
            .filter_map(|block| match block.content {
                BlockContent::ToolCall { title, .. }
                | BlockContent::Approval { title, .. } => Some(title),
                _ => None,
            })
            .collect::<Vec<_>>();
        let running = ToolTitle {
            action: "Running".to_owned(),
            detail: Some("ls -la".to_owned()),
        };
        assert_eq!(titles, [running.clone(), running]);
    }

    /// An approval of a connector's tool names the connector and the tool,
    /// as its preview's first line does, else as its input does.
    #[test]
    fn an_approval_names_a_connectors_tool() {
        let approval = |name: &str, preview: Option<&str>| {
            let mut log = started();
            let input = serde_json::json!({
                "connector": "HEY",
                "tool": "create_todo",
                "arguments": { "title": "Milk" },
            });
            let call = Payload::ToolCall {
                call: "call_3".to_owned(),
                name: name.to_owned(),
                input: input.to_string(),
                gate: Some(Gate::Approval),
                reason: None,
                preview: preview.map(str::to_owned),
            };
            log.node(id(3), call, None);
            let mut blocks = log.blocks().into_iter();
            let approval = blocks.find_map(|block| match block.content {
                BlockContent::Approval {
                    title,
                    calls_connector,
                    ..
                } => Some((title.action, title.detail, calls_connector)),
                _ => None,
            });
            approval.expect("An approval")
        };
        let titled = |action: &str| (action.to_owned(), None, true);

        let previewed = "HEY · Create a to-do\ntitle: Milk";
        let call = "call_connector_tool";
        assert_eq!(
            approval(call, Some(previewed)),
            titled("HEY · Create a to-do")
        );
        assert_eq!(approval(call, None), titled("HEY · create_todo"));
        let (action, _, marked) = approval("create_todo", Some(previewed));
        assert_ne!(action, "HEY · Create a to-do");
        assert!(!marked);
    }

    /// A connector's call and a press that pays are of no event, whatever
    /// their tool is called.
    #[test]
    fn a_connectors_call_and_a_paying_press_are_of_no_event() {
        let input = r#"{"connector":"HEY","tool":"update_event"}"#;
        let subject = |name: &str, reason: Option<GateReason>| {
            let mut log = started();
            let call = Payload::ToolCall {
                call: "call_3".to_owned(),
                name: name.to_owned(),
                input: input.to_owned(),
                gate: Some(Gate::Approval),
                reason,
                preview: Some("HEY · update_event\ntitle: Sync".to_owned()),
            };
            log.node(id(3), call, None);
            let mut blocks = log.blocks().into_iter();
            let preview = blocks.find_map(|block| match block.content {
                BlockContent::Approval { preview, .. } => preview,
                _ => None,
            });
            preview.expect("A preview").subject
        };
        let pays = Some(GateReason::Pays);
        assert_eq!(subject("call_connector_tool", None), PreviewSubject::Other);
        assert_eq!(subject("update_event", pays), PreviewSubject::Other);
        assert_eq!(subject("update_event", None), PreviewSubject::ChangedEvent);
    }

    /// Writes call `n` of tool `name` with arguments `input`, and as node
    /// `n + 1` its result of `output`, unless none.
    fn called(
        log: &mut Log,
        n: u8,
        (name, input): (&str, &str),
        output: Option<(Vec<Part>, bool)>,
    ) {
        let call = Payload::ToolCall {
            call: format!("call_{n}"),
            name: name.to_owned(),
            input: input.to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node(id(n), call, None);
        let Some((output, is_error)) = output else {
            return;
        };
        let result = Payload::ToolResult {
            call: format!("call_{n}"),
            output,
            is_error,
        };
        log.node(id(n + 1), result, None);
    }

    /// A result of text alone.
    fn said(text: &str) -> Option<(Vec<Part>, bool)> {
        let text = text.to_owned();
        Some((vec![Part::Text { text }], false))
    }

    /// What each call shares with the next if they did the same thing.
    fn repeated(log: &mut Log) -> Vec<Option<String>> {
        log.blocks()
            .into_iter()
            .filter_map(|block| match block.content {
                BlockContent::ToolCall { repeats, .. } => Some(repeats),
                _ => None,
            })
            .collect()
    }

    /// Calls did the same thing if their titles' actions are the same,
    /// whatever they acted on, and whichever tool made them; commands only
    /// if they are the same command, though their titles cut both alike.
    #[test]
    fn calls_that_did_the_same_thing_repeat() {
        let long = |end: &str| format!("echo {}{end}", "a".repeat(250));
        let (one, two) = (long("1"), long("2"));
        let command = |command: &str| {
            serde_json::json!({ "command": command }).to_string()
        };
        let calls = [
            ("create_event", r#"{"title":"Standup"}"#.to_owned()),
            ("create_event", r#"{"title":"Lunch"}"#.to_owned()),
            ("read", r#"{"path":"notes.md"}"#.to_owned()),
            ("read_page", r#"{"url":"https://example.com"}"#.to_owned()),
            ("shell", command("npm test")),
            ("shell", command("npm test")),
            ("shell", command("git status")),
            ("shell", command(&one)),
            ("shell", command(&two)),
        ];
        let mut log = started();
        for ((name, input), n) in calls.iter().zip((3..).step_by(2)) {
            called(&mut log, n, (name, input), said("Done"));
        }

        let titles = log
            .blocks()
            .into_iter()
            .filter_map(|block| match block.content {
                BlockContent::ToolCall { title, .. } => Some(title),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(titles[7], titles[8]);
        let repeats = [
            "Added an event".to_owned(),
            "Added an event".to_owned(),
            "Read".to_owned(),
            "Read".to_owned(),
            "Ran\nnpm test".to_owned(),
            "Ran\nnpm test".to_owned(),
            "Ran\ngit status".to_owned(),
            format!("Ran\n{one}"),
            format!("Ran\n{two}"),
        ];
        assert_eq!(repeated(&mut log), repeats.map(Some));
    }

    /// Only a call that finished repeats: done or failed, with text alone or
    /// nothing, and not asked first. One that failed is marked, so that it
    /// repeats only calls that failed. One that gave back a file, was denied
    /// or allowed, runs or waits shows its own line.
    #[test]
    fn only_a_call_that_finished_repeats() {
        let read = ("read", r#"{"path":"notes.md"}"#);
        let asked = |n: u8| Payload::ToolCall {
            call: format!("call_{n}"),
            name: read.0.to_owned(),
            input: read.1.to_owned(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: None,
        };
        let answer = |n: u8, allow| Payload::Approval {
            call: id(n),
            allow,
            sig: None,
        };
        let file = Part::Blob {
            blob: picture_blob(1, "image/png", 10),
        };
        let mut log = started();
        called(&mut log, 3, read, said("Notes"));
        called(&mut log, 5, read, Some((Vec::new(), false)));
        called(&mut log, 7, read, Some((Vec::new(), true)));
        called(&mut log, 9, read, Some((vec![file], false)));
        log.node(id(11), asked(11), None);
        log.node(id(12), answer(11, false), None);
        log.node(id(13), asked(13), None);
        log.node(id(14), answer(13, true), None);
        let result = Payload::ToolResult {
            call: "call_13".to_owned(),
            output: said("Notes").unwrap().0,
            is_error: false,
        };
        log.node(id(15), result, None);
        called(&mut log, 16, read, None);
        log.node(id(17), asked(17), None);

        let statuses = log
            .blocks()
            .into_iter()
            .filter_map(|block| match block.content {
                BlockContent::ToolCall { status, .. } => Some(status),
                _ => None,
            })
            .collect::<Vec<_>>();
        let shown = [
            ToolStatus::Done,
            ToolStatus::Done,
            ToolStatus::Failed,
            ToolStatus::Done,
            ToolStatus::Denied,
            ToolStatus::Done,
            ToolStatus::Running,
            ToolStatus::Waiting,
        ];
        assert_eq!(statuses, shown);
        let read = Some("Read".to_owned());
        let failed = Some("\nReading".to_owned());
        let repeats =
            [read.clone(), read, failed, None, None, None, None, None];
        assert_eq!(repeated(&mut log), repeats);

        // Failed calls of one tool share theirs, whatever their inputs, as
        // calls that went well do, and a failed command's holds its command.
        let error = |text: &str| {
            let text = text.to_owned();
            Some((vec![Part::Text { text }], true))
        };
        let command = r#"{"command":"npm test"}"#;
        let mut log = started();
        for (path, n) in ["a.md", "b.md", "c.md"].into_iter().zip([3, 5, 7]) {
            let input = serde_json::json!({ "path": path }).to_string();
            let missing = error("No such file");
            called(&mut log, n, ("read", input.as_str()), missing);
        }
        let exited = error("1 failing\n\nCommand exited with code 1");
        called(&mut log, 9, ("shell", command), exited);
        called(&mut log, 11, ("shell", command), said("1 passing"));
        let repeats = [
            "\nReading",
            "\nReading",
            "\nReading",
            "\nRan\nnpm test",
            "Ran\nnpm test",
        ];
        assert_eq!(repeated(&mut log), repeats.map(|r| Some(r.to_owned())));
    }

    /// A call's effects show on its block, whether the agent logged them
    /// after its result or before, and so it shows its own line. An effect
    /// that follows no call has its own block.
    #[test]
    fn a_call_shows_its_effects() {
        let mail = ("send_mail", r#"{"to":"sam@example.com"}"#);
        let effect = |what: &str| Payload::Effect {
            what: what.to_owned(),
            detail: serde_json::json!({ "to": "sam@example.com" }),
        };
        let mut log = started();
        log.node(id(3), effect("Paid"), None);
        called(&mut log, 4, mail, said("Sent"));
        log.node(id(6), effect("Sent a mail"), None);
        called(&mut log, 7, mail, None);
        log.node(id(8), effect("Sent a mail"), None);
        let result = Payload::ToolResult {
            call: "call_7".to_owned(),
            output: said("Sent").unwrap().0,
            is_error: false,
        };
        log.node(id(9), result, None);

        let blocks = log.blocks();
        let shown = blocks.iter().filter_map(|block| match &block.content {
            BlockContent::ToolCall {
                effects, repeats, ..
            } => {
                let [effect] = &effects[..] else { return None };
                Some(format!("{}, repeats: {}", effect.what, repeats.is_some()))
            }
            BlockContent::Effect { what, .. } => Some(what.clone()),
            _ => None,
        });
        let sent = "Sent a mail, repeats: false";
        assert_eq!(shown.collect::<Vec<_>>(), ["Paid", sent, sent]);
        let detail = blocks.iter().find_map(|block| match &block.content {
            BlockContent::ToolCall { effects, .. } => Some(&effects[0].detail),
            _ => None,
        });
        let detail = serde_json::from_str::<serde_json::Value>(detail.unwrap());
        assert_eq!(detail.unwrap()["to"], "sam@example.com");
    }

    /// A call that shows versions shows its own line: its own, as one of
    /// two calls after the same result, or its turn's, as the last call of
    /// a turn with no reply.
    #[test]
    fn a_call_with_versions_shows_its_own_line() {
        let node = |n: u8| id(n).to_string();
        let read = ("read", r#"{"path":"notes.md"}"#);
        let calls = |log: &mut Log| {
            let blocks = log.blocks().into_iter();
            blocks
                .filter(|b| matches!(b.content, BlockContent::ToolCall { .. }))
                .map(|block| block.key)
                .collect::<Vec<_>>()
        };
        let mut log = started();
        called(&mut log, 3, read, said("Notes"));
        called(&mut log, 5, read, said("Notes"));
        show_head(&mut log, id(4));
        called(&mut log, 7, read, said("Notes"));
        assert_eq!(calls(&mut log), [node(3), node(7)]);
        assert_eq!(repeated(&mut log), [Some("Read".to_owned()), None]);

        let mut log = started();
        let sent = ask_turn(&mut log, message("Look"));
        log.user(id(3), "Look", sent);
        called(&mut log, 4, read, said("Notes"));
        called(&mut log, 6, read, said("Notes"));
        ack(&mut log, sent, Outcome::Done);
        let again = ask_turn(&mut log, Request::Regenerate { node: id(3) });
        show_head(&mut log, id(3));
        log.assistant(id(8), "Found it", "");
        ack(&mut log, again, Outcome::Done);
        show_head(&mut log, id(7));
        assert_eq!(calls(&mut log), [node(4), node(6)]);
        assert_eq!(versions(&mut log), [(node(6), of(0, 2, None, Some(8)))]);
        assert_eq!(repeated(&mut log), [Some("Read".to_owned()), None]);
    }

    /// A session speaks only for its own home's chats, and what it streams
    /// stays streaming until the log has its node: after the run ends, for
    /// a while, then it goes.
    #[test]
    fn a_session_streams_only_its_own() {
        let mut log = started();
        let other_home = HomeId::from_array([0xa2; 16]);
        let delta = |text: &str| ToClient::Delta {
            chat: chat(),
            item: id(9),
            field: DeltaField::Text,
            text: text.to_owned(),
        };
        let run = |state| {
            ToClient::Run(Run {
                chat: chat(),
                state,
                error: None,
            })
        };
        log.state.on_message(other_home, delta("Not its chat"), 0);
        log.state.on_message(other_home, run(RunState::Thinking), 0);
        assert!(log.state.live.is_empty());
        assert_eq!(log.state.chat_view().unwrap().run, RunView::Idle);

        log.state.on_message(home(), delta("Streamed"), 0);
        let item = ToClient::Item {
            chat: chat(),
            node: id(9),
        };
        log.state.on_message(home(), item, 0);
        log.state.on_message(home(), run(RunState::Idle), 1_000);
        let streaming = |log: &mut Log| {
            log.blocks().iter().any(|b| {
                matches!(
                    b.content,
                    BlockContent::Assistant {
                        streaming: true,
                        ..
                    }
                )
            })
        };
        assert!(streaming(&mut log));
        log.state.prune_live(10_999);
        assert!(streaming(&mut log));
        log.state.prune_live(11_000);
        assert!(!streaming(&mut log));
        assert_eq!(log.keys().len(), 2);
    }

    /// A turn's clock and a running call's start when this device first
    /// shows them, hold, and stop once the turn ends, though its call never
    /// had a result.
    #[test]
    fn clocks_start_when_first_shown() {
        let mut log = started();
        let clocks = |log: &mut Log, now| {
            log.state.note_waits(now);
            let waiting_since = log.state.chat_view().unwrap().waiting_since;
            let blocks = log.state.blocks(chat(), now);
            let call = blocks.into_iter().find_map(|b| match b.content {
                BlockContent::ToolCall { working_since, .. } => working_since,
                _ => None,
            });
            (waiting_since, call)
        };
        assert_eq!(clocks(&mut log, 1_000), (None, None));

        let send = Request::Send {
            text: "More".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        let sent = ask_turn(&mut log, send);
        assert_eq!(clocks(&mut log, 2_000), (Some(2_000), None));

        let call = Payload::ToolCall {
            call: "call_3".to_owned(),
            name: "shell".to_owned(),
            input: "{}".to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node(id(3), call, None);
        assert_eq!(clocks(&mut log, 3_000), (Some(2_000), Some(3_000)));
        assert_eq!(clocks(&mut log, 4_000), (Some(2_000), Some(3_000)));

        ack(&mut log, sent, Outcome::Done);
        assert_eq!(clocks(&mut log, 5_000), (None, None));
    }

    /// The chat's run, as its home reports it.
    fn run(state: RunState) -> ToClient {
        ToClient::Run(Run {
            chat: chat(),
            state,
            error: None,
        })
    }

    /// A piece of the chat's answer, as its home streams it.
    fn piece() -> ToClient {
        ToClient::Delta {
            chat: chat(),
            item: id(9),
            field: DeltaField::Text,
            text: "Well".to_owned(),
        }
    }

    /// When the open chat's wait began, as the views show it at `now`.
    fn waiting_since(log: &mut Log, now: u64) -> Option<u64> {
        log.state.note_waits(now);
        log.state.chat_view().unwrap().waiting_since
    }

    /// A turn waits from what this device last heard of it: its send, a run,
    /// a streamed piece, once a second at most, or a call's result.
    #[test]
    fn a_wait_counts_from_what_was_last_heard() {
        let mut log = started();
        let send = Request::Send {
            text: "More".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        ask_turn(&mut log, send);
        assert_eq!(waiting_since(&mut log, 1_000), Some(1_000));

        log.state.on_message(home(), run(RunState::Thinking), 3_000);
        assert_eq!(waiting_since(&mut log, 4_000), Some(3_000));

        // Each piece restarts it, but the next at most a second later.
        log.state.on_message(home(), piece(), 6_000);
        assert_eq!(waiting_since(&mut log, 6_000), Some(6_000));
        log.state.on_message(home(), piece(), 6_999);
        assert_eq!(waiting_since(&mut log, 6_999), Some(6_000));
        log.state.on_message(home(), piece(), 7_000);
        assert_eq!(waiting_since(&mut log, 7_000), Some(7_000));

        // A call runs 14 s: then its result, and the run thinking again.
        log.state.on_message(home(), run(RunState::Tool), 8_000);
        assert_eq!(waiting_since(&mut log, 21_000), Some(8_000));
        let result = ToClient::Item {
            chat: chat(),
            node: id(10),
        };
        log.state.on_message(home(), result, 22_000);
        log.state
            .on_message(home(), run(RunState::Thinking), 22_000);
        assert_eq!(waiting_since(&mut log, 37_000), Some(22_000));
    }

    /// A turn that waits on its home's wake counts from the wake's start,
    /// through its steps, and then from its end.
    #[test]
    fn a_wake_counts_through_its_steps() {
        let mut log = started();
        let send = Request::Send {
            text: "More".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        ask_turn(&mut log, send);
        assert_eq!(waiting_since(&mut log, 1_000), Some(1_000));

        let waking = |step| HomeState::Waking { step };
        log.state.set_home_state(home(), waking(WakeStep::Placing));
        assert_eq!(waiting_since(&mut log, 2_000), Some(2_000));
        log.state.set_home_state(home(), waking(WakeStep::Booting));
        assert_eq!(waiting_since(&mut log, 30_000), Some(2_000));
        log.state.set_home_state(home(), waking(WakeStep::Starting));
        assert_eq!(waiting_since(&mut log, 40_000), Some(2_000));

        log.state.session_opened(home());
        assert_eq!(waiting_since(&mut log, 45_000), Some(45_000));
        log.state
            .on_message(home(), run(RunState::Thinking), 46_000);
        assert_eq!(waiting_since(&mut log, 47_000), Some(46_000));
    }

    /// The quiet counts from when the turn's wait began, so the clock reads
    /// 20 s as the quiet shows. Both restart as the chat opens again, as its
    /// home streams it only to the devices that watch it.
    #[test]
    fn the_quiet_counts_from_the_wait() {
        let mut log = started();
        let send = Request::Send {
            text: "More".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        ask_turn(&mut log, send);
        log.state.note_waits(1_000);
        let effects =
            log.state.on_message(home(), run(RunState::Thinking), 1_000);
        let [Effect::ModelQuiet { count, .. }] = effects[..] else {
            panic!("No count of quiet");
        };
        log.state.on_message(home(), piece(), 5_000);

        let quiet = |log: &mut Log, now| {
            let left = log.state.quiet_left(chat(), count, now);
            log.state.note_waits(now);
            let view = log.state.chat_view().unwrap();
            (left, view.model_quiet, view.waiting_since)
        };
        let second = Some(Duration::from_secs(1));
        assert_eq!(quiet(&mut log, 24_000), (second, false, Some(5_000)));
        assert_eq!(quiet(&mut log, 25_000), (None, true, Some(5_000)));

        let effects = log.state.watched(chat(), 30_000);
        assert!(matches!(effects, Some(Effect::ModelQuiet { .. })));
        let view = log.state.chat_view().unwrap();
        assert_eq!(
            (view.model_quiet, view.waiting_since),
            (false, Some(30_000))
        );
    }

    /// A call's time holds while its chat isn't shown, and goes once the
    /// chat's turn ends, though the chat isn't shown again.
    #[test]
    fn a_calls_time_goes_with_its_turn() {
        let mut log = started();
        let send = Request::Send {
            text: "More".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        let sent = ask_turn(&mut log, send);
        let call = Payload::ToolCall {
            call: "call_3".to_owned(),
            name: "shell".to_owned(),
            input: "{}".to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node(id(3), call, None);
        log.state.note_waits(1_000);
        log.state.blocks(chat(), 1_000);
        let times = |log: &Log| {
            log.state
                .working_since
                .values()
                .map(HashMap::len)
                .sum::<usize>()
        };
        assert_eq!(times(&log), 1);

        // Another chat shows a while, and then this one again.
        log.state.open = None;
        log.state.note_waits(5_000);
        log.state.open = Some(chat());
        log.state.note_waits(9_000);
        let blocks = log.state.blocks(chat(), 9_000);
        let since = blocks.into_iter().find_map(|b| match b.content {
            BlockContent::ToolCall { working_since, .. } => working_since,
            _ => None,
        });
        assert_eq!(since, Some(1_000));

        // Its turn ends while another chat shows.
        log.state.open = None;
        ack(&mut log, sent, Outcome::Done);
        log.state.note_waits(10_000);
        assert_eq!(times(&log), 0);
        assert!(log.state.working_since.is_empty());
    }

    /// What a home streamed and never finished, as a failed turn leaves
    /// it, goes once its run is idle and the log answers its chat, in either
    /// order. What it finished waits for its node, and an item of a run that
    /// streams on stays.
    #[test]
    fn a_turns_end_drops_what_its_home_never_finished() {
        let run = |state| {
            ToClient::Run(Run {
                chat: chat(),
                state,
                error: None,
            })
        };
        let send = || {
            let request = Request::Send {
                text: "Again".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            };
            asks(Some(chat()), request)
        };
        let failed = |re| Body::Ack {
            re,
            outcome: Outcome::Failed {
                message: "Down".to_owned(),
            },
            cut: false,
        };
        let live = |log: &Log| {
            log.state
                .live
                .iter()
                .map(|live| live.id)
                .collect::<Vec<_>>()
        };
        for idle_first in [true, false] {
            let mut log = started();
            let re = log.write(device(), send());
            log.state.on_message(home(), run(RunState::Thinking), 0);
            log.delta(id(3), DeltaField::Text, "Cut");
            log.delta(id(4), DeltaField::Text, "Finished");
            let item = ToClient::Item {
                chat: chat(),
                node: id(4),
            };
            log.state.on_message(home(), item, 0);
            if idle_first {
                log.state.on_message(home(), run(RunState::Idle), 0);
                assert_eq!(live(&log), [id(3), id(4)]);
                log.write(home().into(), failed(re));
            } else {
                log.write(home().into(), failed(re));
                assert_eq!(live(&log), [id(3), id(4)]);
                log.state.on_message(home(), run(RunState::Idle), 0);
            }
            assert_eq!(live(&log), [id(4)]);
            log.assistant(id(4), "Finished", "");
            assert!(live(&log).is_empty());
        }

        let mut log = started();
        let re = log.write(device(), send());
        log.state.on_message(home(), run(RunState::Thinking), 0);
        log.delta(id(3), DeltaField::Text, "Streaming");
        log.write(home().into(), failed(re));
        assert_eq!(live(&log), [id(3)]);
    }

    /// Writers' counts that skip by nearly all of a u64 add up to as much
    /// as `withheld` holds, no more.
    #[test]
    fn withheld_saturates() {
        let mut log = started();
        for byte in [0xd5, 0xd6] {
            let record = Record {
                v: Record::VERSION,
                epoch: 0,
                writer: WriterId::from_array([byte; 16]),
                n: u64::MAX - 1,
                at: 0,
                body: Body::Delete { chat: chat() },
                device: None,
            };
            log.append(record);
        }
        assert_eq!(log.state.sync_view().withheld, u64::MAX);
    }

    /// A request of this device's that the log rejects says so, naming it.
    /// A send's text, a new chat's included, goes back to its composer, but
    /// not a Continue's.
    #[test]
    fn a_rejected_request_says_so() {
        let chat = ChatId::from_array([0xee; 16]);
        let send = asks(
            Some(chat),
            Request::Send {
                text: "Nowhere".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            },
        );
        let unsent = Update::Unsent {
            chat: Some(chat.to_string()),
            text: "Nowhere".to_owned(),
            attachments: Vec::new(),
        };
        // A Continue came from no composer, and has no words to quote.
        let continuation = asks(
            Some(chat),
            Request::Send {
                text: "Continue".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: true,
            },
        );
        let new_chat = Body::Request {
            home: HomeId::from_array([0xee; 16]),
            chat: None,
            request: Request::NewChat {
                chat,
                text: "No home".to_owned(),
                attachments: Vec::new(),
                model: None,
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed: false,
            },
            run: None,
            trial: None,
        };
        let new_unsent = Update::Unsent {
            chat: None,
            text: "No home".to_owned(),
            attachments: Vec::new(),
        };
        let rename = asks(
            Some(chat),
            Request::Rename {
                title: "Nothing".to_owned(),
            },
        );
        let cases = [
            (send, "“Nowhere”", Some(unsent)),
            (continuation, "refused the continuation.", None),
            (new_chat, "“No home”", Some(new_unsent)),
            (rename, "the new title", None),
        ];

        for (body, named, unsent) in cases {
            let mut log = started();
            let record = log.state.write(0, body, &keys()).unwrap();
            log.append(record);
            assert!(log.state.outbox.is_empty());
            let Some(Update::Error { error }) = log.state.once.pop() else {
                panic!("No error last");
            };
            assert!(error.message.contains(named), "{}", error.message);
            assert_eq!(log.state.once, Vec::from_iter(unsent));
        }
    }

    /// A send shows at once, stays while the log has only the request, and
    /// the home's user node replaces it.
    #[test]
    fn a_send_is_corrected_by_the_home() {
        let mut log = started();
        let record = log.send("More");
        let pending = format!("send-{}-{}", device(), record.n);
        let keys = log.keys();
        assert_eq!(
            keys,
            [id(1).to_string(), id(2).to_string(), pending.clone()]
        );
        assert_eq!(log.state.chat_view().unwrap().run, RunView::Queued);

        let re = log.append(record);
        assert_eq!(log.keys().last(), Some(&pending));
        assert!(log.state.outbox.is_empty());

        log.user(id(3), "More", re);
        let blocks = log.blocks();
        assert_eq!(blocks.len(), 3);
        assert!(matches!(
            &blocks[2].content,
            BlockContent::User { mine: true, text, .. } if text == "More"
        ));
    }

    /// A message shows its emphasis and quotes, while it is sent and once
    /// the log has it, beside its text as typed.
    #[test]
    fn a_message_shows_its_emphasis_and_quotes() {
        let typed = "Plan **three** *quiet*\ndays\n> in Lisbon";
        let text = |text: &str| Inline::Text {
            text: text.to_owned(),
        };
        let inlines = vec![
            text("Plan "),
            Inline::Strong {
                inlines: vec![text("three")],
            },
            text(" "),
            Inline::Emphasis {
                inlines: vec![text("quiet")],
            },
            text("\ndays"),
        ];
        let quoted = MdBlock::Paragraph {
            inlines: vec![text("in Lisbon")],
        };
        let in_blocks = [
            MdBlock::Paragraph { inlines },
            MdBlock::Quote {
                blocks: vec![quoted],
            },
        ];
        let mut log = started();
        let record = log.send(typed);
        assert!(matches!(
            &log.blocks()[2].content,
            BlockContent::PendingSend { text, shown, .. }
                if text == typed && *shown == in_blocks
        ));

        let re = log.append(record);
        log.user(id(3), typed, re);
        assert!(matches!(
            &log.blocks()[2].content,
            BlockContent::User { text, shown, .. }
                if text == typed && *shown == in_blocks
        ));
    }

    /// A record its writer's key didn't sign changes nothing. A holder of
    /// the agent secret who forges this device's next record, with the
    /// cloud home's key, leaves the device's own record in the outbox, and
    /// that record is no replay when the log gets it.
    #[test]
    fn a_forged_record_changes_nothing() {
        let mut log = started();
        let record = log.send("More");
        let forged = Record {
            body: Body::Delete { chat: chat() },
            ..record.clone()
        };
        log.seq += 1;
        log.state
            .apply(
                log.seq,
                Some(SignedRecord::sign(&home_key(), forged)),
                None,
                true,
            )
            .unwrap();
        let outbox = log.state.outbox.iter().map(|mine| &mine.record);
        assert!(outbox.eq([&record]));
        assert_eq!(log.state.model.next_n(&device()), record.n);
        assert!(log.state.chat_view().is_some());

        log.append(record);
        assert!(log.state.outbox.is_empty());
        assert_eq!(log.state.model.rejected(), []);
        assert_eq!(log.state.model.dropped().count, 1);
    }

    /// While the replica is rebuilt, a device numbers its records from the
    /// outbox, or else from those the log took lately, and writes nothing
    /// while it keeps neither, until the rebuild passes the old replica's
    /// end.
    #[test]
    fn numbers_its_records_while_the_replica_is_rebuilt() {
        let request = || {
            let send = Request::Send {
                text: "Hi".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            };
            asks(Some(chat()), send)
        };
        let mut state = AccountState::new(
            Device::with_writer(device()),
            Model::new(*account_key().public_key(), 0),
        );
        state.mark = Some(Mark {
            seq: 10,
            at: 0,
            hash: [0; 32],
            chain: None,
        });
        state.write(0, request(), &keys()).unwrap_err();
        assert!(state.outbox.is_empty());

        state.recent.push_back((6, [0; 32]));
        assert_eq!(state.write(0, request(), &keys()).unwrap().n, 7);
        assert_eq!(state.write(0, request(), &keys()).unwrap().n, 8);

        let mut state = AccountState::new(
            Device::with_writer(device()),
            Model::new(*account_key().public_key(), 0),
        );
        assert_eq!(state.write(0, request(), &keys()).unwrap().n, 0);
    }

    /// A streamed item keeps its keys, and its markdown, when the log gets
    /// it.
    #[test]
    fn a_streamed_item_keeps_its_keys() {
        let mut log = started();
        let record = log.send("Go on");
        let re = log.append(record);
        log.user(id(3), "Go on", re);
        log.state.on_message(
            home(),
            ToClient::Run(Run {
                chat: chat(),
                state: RunState::Thinking,
                error: None,
            }),
            0,
        );
        log.delta(id(4), DeltaField::Reasoning, "Hmm");
        log.delta(id(4), DeltaField::Text, "# Title\n\nSome ");
        log.delta(id(4), DeltaField::Text, "*text*");
        let streamed = log.blocks();
        let keys = streamed.iter().map(|b| b.key.clone()).collect::<Vec<_>>();
        assert_eq!(
            &keys[3..],
            [format!("{}-reasoning", id(4)), id(4).to_string()]
        );
        let BlockContent::Assistant {
            markdown: streamed_markdown,
            streaming: true,
            ..
        } = &streamed[4].content
        else {
            panic!("Not streaming");
        };
        assert_eq!(log.state.chat_view().unwrap().run, RunView::Thinking);

        // Deltas for another chat, as after switching, are dropped.
        log.state.open = None;
        log.delta(id(4), DeltaField::Text, " lost");
        log.state.open = Some(chat());

        log.state.on_message(
            home(),
            ToClient::Item {
                chat: chat(),
                node: id(4),
            },
            0,
        );
        log.assistant(id(4), "# Title\n\nSome *text*", "Hmm");
        let logged = log.blocks();
        assert_eq!(
            logged.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
            keys
        );
        let BlockContent::Assistant {
            markdown,
            streaming: false,
            ..
        } = &logged[4].content
        else {
            panic!("Still streaming");
        };
        assert_eq!(markdown, streamed_markdown);
        assert!(log.state.live.is_empty());
    }

    /// A call being written shows as a card with its name as soon as its
    /// home says it, then with its input as it comes, and what it acts on
    /// once that argument is whole. A delta of a field this version doesn't
    /// know shows nothing, and a call from a home that says no name shows
    /// with none.
    #[test]
    fn a_call_being_written_shows_its_name() {
        let mut log = started();
        let shown = log.blocks().len();
        let writing =
            |name: Option<&str>, input: &str| BlockContent::ToolCall {
                node: id(4).to_string(),
                name: name.map(str::to_owned),
                title: ToolTitle::of(name, input, ToolStatus::Writing, None),
                repeats: None,
                input: input.to_owned(),
                status: ToolStatus::Writing,
                exit_code: None,
                working_since: None,
                output: Vec::new(),
                effects: Vec::new(),
                watch: false,
                branches: None,
            };

        log.delta(id(4), DeltaField::ToolName, "write_file");
        let blocks = log.blocks();
        assert_eq!(blocks.len(), shown + 1);
        assert_eq!(blocks[shown].key, id(4).to_string());
        assert_eq!(blocks[shown].content, writing(Some("write_file"), ""));
        log.delta(id(4), DeltaField::ToolInput, "{\"path\":");
        let call = log.blocks().remove(shown).content;
        assert_eq!(call, writing(Some("write_file"), "{\"path\":"));

        log.delta(id(5), DeltaField::Unknown, "Later");
        log.delta(id(4), DeltaField::Unknown, "Later");
        let call = log.blocks().remove(shown).content;
        assert_eq!(call, writing(Some("write_file"), "{\"path\":"));
        assert_eq!(log.blocks().len(), shown + 1);

        log.delta(id(4), DeltaField::ToolInput, "\"a.md\",\"content\":\"x");
        let BlockContent::ToolCall { title, .. } =
            log.blocks().remove(shown).content
        else {
            panic!("Not a call");
        };
        let detail = Some("a.md".to_owned());
        let action = "Writing".to_owned();
        assert_eq!(title, ToolTitle { action, detail });

        let mut log = started();
        log.delta(id(4), DeltaField::ToolInput, "{}");
        let call = log.blocks().remove(shown).content;
        assert_eq!(call, writing(None, "{}"));
    }

    /// A full cache of titles starts over, and a call's title reads the
    /// same from it as before.
    #[test]
    fn the_titles_kept_are_bounded() {
        let mut log = started();
        let call = Payload::ToolCall {
            call: "call_3".to_owned(),
            name: "shell".to_owned(),
            input: r#"{"command":"ls"}"#.to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node(id(3), call, None);
        let title = |log: &mut Log| {
            let mut blocks = log.blocks().into_iter();
            blocks.find_map(|block| match block.content {
                BlockContent::ToolCall { title, .. } => Some(title),
                _ => None,
            })
        };
        let shown = title(&mut log).unwrap();
        assert_eq!(shown.detail.as_deref(), Some("ls"));

        // Fills the cache with `n` other calls' titles.
        let fill = |log: &mut Log, n: usize| {
            let other = |n: usize| {
                let mut bytes = [0xff; 16];
                let n = u64::try_from(n).unwrap().to_be_bytes();
                bytes[..8].copy_from_slice(&n);
                (NodeId::from_array(bytes), true)
            };
            let titles = (0..n).map(|n| (other(n), shown.clone()));
            log.state.titles = titles.collect();
        };
        let max = AccountState::MAX_TITLES;
        fill(&mut log, max - 1);
        assert_eq!(title(&mut log).as_ref(), Some(&shown));
        assert_eq!(log.state.titles.len(), max);
        fill(&mut log, max);
        assert_eq!(title(&mut log).as_ref(), Some(&shown));
        assert_eq!(log.state.titles.len(), 1);
    }

    /// A delete drops at once what the client holds of the chat beyond the
    /// model: the calls' titles, which a render makes again, what its home
    /// streamed, and the turns that ended early, with their errors' words.
    /// A fork keeps what it reaches.
    #[test]
    fn a_delete_drops_what_the_chat_left_beyond_the_model() {
        let mut log = started();
        let call = Payload::ToolCall {
            call: "call_3".to_owned(),
            name: "shell".to_owned(),
            input: r#"{"command":"ls"}"#.to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node(id(3), call, None);
        let sent = ask_turn(&mut log, message("Look"));
        ack(&mut log, sent, failed("Can't read the notes"));
        log.delta(id(4), DeltaField::Text, "Streamed");

        // A fork from the call, streaming too.
        let fork = ChatId::from_array([0xc8; 16]);
        let body = Body::Chat {
            chat: fork,
            home: home(),
            title: "Fork".to_owned(),
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        log.write(home().into(), body);
        let body = Body::Head {
            chat: fork,
            head: Some(id(3)),
            re: None,
        };
        log.write(home().into(), body);
        log.state.open = Some(fork);
        let delta = ToClient::Delta {
            chat: fork,
            item: id(5),
            field: DeltaField::Text,
            text: "Forked".to_owned(),
        };
        log.state.on_message(home(), delta, 0);
        log.state.open = Some(chat());
        log.blocks();
        assert!(!log.state.titles.is_empty());
        assert_eq!(log.state.live.len(), 2);
        assert!(log.state.turn_ends.contains_key(&chat()));

        log.write(other_device(), Body::Delete { chat: chat() });
        assert!(log.state.titles.is_empty());
        let live = log.state.live.iter().map(|live| live.chat);
        assert_eq!(live.collect::<Vec<_>>(), [fork]);
        assert!(log.state.turn_ends.is_empty());
        let mut blocks = log.state.blocks(fork, 0).into_iter();
        let title = blocks.find_map(|block| match block.content {
            BlockContent::ToolCall { title, .. } => title.detail,
            _ => None,
        });
        assert_eq!(title.as_deref(), Some("ls"));
    }

    /// An item's reasoning streams until its answer or a call begins,
    /// whichever comes first.
    #[test]
    fn reasoning_streams_until_the_answer_begins() {
        let reasoning = |log: &mut Log, item: u8| {
            let key = reasoning_key(id(item));
            let blocks = log.blocks();
            let block = blocks.into_iter().find(|b| b.key == key).unwrap();
            let BlockContent::Reasoning { streaming, .. } = block.content
            else {
                panic!("Not reasoning");
            };
            streaming
        };
        let mut log = started();
        log.delta(id(3), DeltaField::Reasoning, "Hmm");
        assert!(reasoning(&mut log, 3));
        log.delta(id(3), DeltaField::Text, "Sure");
        assert!(!reasoning(&mut log, 3));
        // Reasoning that goes on after the answer began streams no more.
        log.delta(id(3), DeltaField::Reasoning, ", then");
        assert!(!reasoning(&mut log, 3));

        log.delta(id(4), DeltaField::Reasoning, "A call");
        assert!(reasoning(&mut log, 4));
        log.delta(id(4), DeltaField::ToolName, "write_file");
        assert!(!reasoning(&mut log, 4));

        // A home that says no name begins a call with its input.
        log.delta(id(5), DeltaField::Reasoning, "Another");
        assert!(reasoning(&mut log, 5));
        log.delta(id(5), DeltaField::ToolInput, "{");
        assert!(!reasoning(&mut log, 5));
    }

    /// A home that streams a turn's reply before it writes the turn's
    /// message, as one waking does, shows the message above the reply, and
    /// one sent while it streams below. Nothing moves as the nodes land.
    #[test]
    fn a_reply_streamed_before_its_message() {
        let mut log = started();
        let record = log.send("Again");
        let again = log.append(record);
        log.delta(id(4), DeltaField::Text, "Sure");
        let record = log.send("More");
        let more = log.append(record);
        let send = |re| request_key("send", re);
        let node = |n| id(n).to_string();
        assert_eq!(log.keys()[2..], [send(again), node(4), send(more)]);

        log.user(id(3), "Again", again);
        assert_eq!(log.keys()[2..], [node(3), node(4), send(more)]);
        let item = ToClient::Item {
            chat: chat(),
            node: id(4),
        };
        log.state.on_message(home(), item, 0);
        log.assistant(id(4), "Sure", "");
        assert_eq!(log.keys()[2..], [node(3), node(4), send(more)]);
    }

    /// What a home streamed goes once it says it halted, as it writes
    /// nothing more, and what it streams after shows nothing.
    #[test]
    fn a_halted_homes_stream_goes() {
        let mut log = started();
        let status = |halted: Option<&str>| ToClient::Status {
            computer: ComputerState::Ready,
            runs: Vec::new(),
            sandbox: None,
            lexebot: None,
            update: None,
            halted: halted.map(str::to_owned),
            disk: None,
            changes_files: false,
            checks_writes: false,
            watches_files: false,
            has_trash: false,
            sets_secret_uses: false,
            stops_through: false,
            sets_effort: false,
            selects_model: false,
            shares_files: false,
            enforces_tee_only: false,
            incognito: false,
            no_computer: false,
            privacy_edit: None,
            reaches_outside_tee: false,
            enclaves: None,
        };
        log.delta(id(3), DeltaField::Text, "Cut");
        log.state.on_message(home(), status(None), 0);
        assert_eq!(log.state.live.len(), 1);
        log.state.on_message(home(), status(Some("Changed")), 0);
        assert!(log.state.live.is_empty());
        log.delta(id(3), DeltaField::Text, " short");
        assert!(log.state.live.is_empty());
    }

    /// Asks for a turn on `chat()` as this device, logged at once.
    fn ask_turn(log: &mut Log, request: Request) -> RecordRef {
        log.write(device(), asks(Some(chat()), request))
    }

    /// Answers request `re` as its home.
    fn ack(log: &mut Log, re: RecordRef, outcome: Outcome) {
        log.write(
            home().into(),
            Body::Ack {
                re,
                outcome,
                cut: false,
            },
        );
    }

    /// Ends turn `re` as its home, cut off at the model's token limit.
    fn ack_cut(log: &mut Log, re: RecordRef, outcome: Outcome) {
        log.write(
            home().into(),
            Body::Ack {
                re,
                outcome,
                cut: true,
            },
        );
    }

    /// A second turn runs out of credit mid-reply.
    pub(crate) fn interrupt_reply(log: &mut Log) {
        let sent = ask_turn(log, message("Again"));
        log.user(id(3), "Again", sent);
        log.assistant(id(4), "The answer is", "");
        ack(log, sent, Outcome::NoCredit);
    }

    fn failed(message: &str) -> Outcome {
        Outcome::Failed {
            message: message.to_owned(),
        }
    }

    /// Shows the branch that `head` ends, as its home.
    fn show_head(log: &mut Log, head: NodeId) {
        let body = Body::Head {
            chat: chat(),
            head: Some(head),
            re: None,
        };
        log.write(home().into(), body);
    }

    /// A failure's notice, with its "Try again", shows only while the path
    /// goes no further than where the turn failed, one for each place, the
    /// latest; and each branch shows its own. A reload, which rebuilds them
    /// from the log, shows the same.
    #[test]
    fn a_failures_notice_lasts_until_the_chat_goes_on() {
        let end = |re| request_key("end", re);
        let node = |n| id(n).to_string();
        let mut log = started();
        let send = Request::Send {
            text: "Again".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        let sent = ask_turn(&mut log, send);
        log.user(id(3), "Again", sent);
        ack(&mut log, sent, failed("Down"));
        assert_eq!(log.keys()[2..], [node(3), end(sent)]);

        // "Try again" fails again before writing a node: one notice, the
        // latest, whether its turn runs or has ended.
        let regenerate = Request::Regenerate { node: id(3) };
        let again = ask_turn(&mut log, regenerate.clone());
        assert_eq!(log.keys()[2..], [node(3), end(sent)]);
        ack(&mut log, again, failed("Down again"));
        assert_eq!(log.keys()[2..], [node(3), end(again)]);

        // Once the next try's first node is on the path, none shows.
        let third = ask_turn(&mut log, regenerate.clone());
        log.assistant(id(4), "Here", "");
        assert_eq!(log.keys()[2..], [node(3), node(4)]);
        ack(&mut log, third, Outcome::Done);

        // A branch that failed partway shows its notice after where it got
        // to, and the other branch of the message shows none.
        let fourth = ask_turn(&mut log, regenerate);
        show_head(&mut log, id(3));
        log.assistant(id(5), "Hal", "");
        ack(&mut log, fourth, failed("Cut off"));
        assert_eq!(log.keys()[2..], [node(3), node(5), end(fourth)]);
        show_head(&mut log, id(4));
        assert_eq!(log.keys()[2..], [node(3), node(4)]);
        show_head(&mut log, id(5));
        assert_eq!(log.keys()[2..], [node(3), node(5), end(fourth)]);

        let mut reloaded = log.reload();
        assert_eq!(reloaded.blocks(chat(), 0), log.blocks());

        // A message sent after it takes the notice away too.
        let next = ask_turn(
            &mut log,
            Request::Send {
                text: "Hello?".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            },
        );
        log.user(id(6), "Hello?", next);
        assert_eq!(log.keys()[2..], [node(3), node(5), node(6)]);
        let mut reloaded = log.reload();
        assert_eq!(reloaded.blocks(chat(), 0), log.blocks());
    }

    /// Want of credit goes as a failure does once the chat goes on, but a
    /// stop stays where it happened, as does a stop at the step bound,
    /// whose "Continue" follows it.
    #[test]
    fn a_stop_stays_once_the_chat_goes_on() {
        let end = |re| request_key("end", re);
        let node = |n| id(n).to_string();
        let outcomes = [
            (Outcome::Stopped, true),
            (Outcome::Steps { steps: 200 }, true),
            (Outcome::NoCredit, false),
        ];
        for (outcome, stays) in outcomes {
            let mut log = started();
            let send = |text: &str| Request::Send {
                text: text.to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            };
            let sent = ask_turn(&mut log, send("Go"));
            log.user(id(3), "Go", sent);
            log.assistant(id(4), "Half", "");
            ack(&mut log, sent, outcome.clone());
            assert_eq!(log.keys()[2..], [node(3), node(4), end(sent)]);

            let next = ask_turn(&mut log, send("Continue"));
            log.user(id(5), "Continue", next);
            let expected = match stays {
                true => vec![node(3), node(4), end(sent), node(5)],
                false => vec![node(3), node(4), node(5)],
            };
            assert_eq!(log.keys()[2..], expected, "{outcome:?}");
        }
    }

    /// A turn done with nothing to show has an end's notice of its own once
    /// it ends, and carries its versions there once regenerated. Unlike a
    /// failure's, it stays once the chat goes on, with a later message after
    /// it, so the UIs offer its Try again only on the chat's last block. A
    /// turn that shows a reply, or a call before an empty reply, has none,
    /// and one that wrote no node loses its notice to a version that answers
    /// its message.
    #[test]
    fn a_turn_done_with_nothing_to_show_says_so() {
        let node = |n: u8| id(n).to_string();
        let end = |re| request_key("end", re);
        let mut log = started();
        let sent = ask_turn(&mut log, message("Hi"));
        log.user(id(3), "Hi", sent);
        log.assistant(id(4), "", "");
        assert_eq!(log.keys()[2..], [node(3)]);
        ack(&mut log, sent, Outcome::Done);
        assert_eq!(log.keys()[2..], [node(3), end(sent)]);
        assert_eq!(no_answers(&mut log), [(end(sent), None)]);

        let again = ask_turn(&mut log, Request::Regenerate { node: id(3) });
        show_head(&mut log, id(3));
        log.assistant(id(5), "", "");
        assert_eq!(log.keys()[2..], [node(3)]);
        ack(&mut log, again, Outcome::Done);
        let versions = Some(of(1, 2, Some(4), None));
        let kept = [(end(again), versions)];
        assert_eq!(no_answers(&mut log), kept);
        let mut reloaded = log.reload();
        assert_eq!(reloaded.blocks(chat(), 0), log.blocks());

        let next = ask_turn(&mut log, message("Look"));
        log.user(id(6), "Look", next);
        call(&mut log, 7, true);
        log.assistant(id(9), "", "");
        ack(&mut log, next, Outcome::Done);
        assert_eq!(log.keys()[2..], [node(3), end(again), node(6), node(7)]);
        assert_eq!(no_answers(&mut log), kept);

        let last = ask_turn(&mut log, message("And?"));
        log.user(id(10), "And?", last);
        log.assistant(id(11), "Done", "");
        ack(&mut log, last, Outcome::Done);
        assert_eq!(log.keys()[6..], [node(10), node(11)]);
        assert_eq!(no_answers(&mut log), kept);

        let more = ask_turn(&mut log, message("More"));
        log.user(id(12), "More", more);
        ack(&mut log, more, Outcome::Done);
        assert_eq!(log.keys()[8..], [node(12), end(more)]);
        let retry = ask_turn(&mut log, Request::Regenerate { node: id(12) });
        log.assistant(id(13), "Sure", "");
        ack(&mut log, retry, Outcome::Done);
        assert_eq!(log.keys()[8..], [node(12), node(13)]);
        assert_eq!(no_answers(&mut log), kept);
        let mut reloaded = log.reload();
        assert_eq!(reloaded.blocks(chat(), 0), log.blocks());
    }

    /// A turn done with only a thought has no answer either, and its notice
    /// shows under the thought, but a reply after the thought answers. A
    /// turn that showed a call before its thought has no notice, as one with
    /// an empty reply after a call has none, and a stopped turn that kept
    /// only a thought ends as stopped.
    #[test]
    fn a_turn_done_with_only_a_thought_has_no_answer() {
        let node = |n: u8| id(n).to_string();
        let thought = |n: u8| reasoning_key(id(n));
        let end = |re| request_key("end", re);
        let mut log = started();
        let sent = ask_turn(&mut log, message("Hi"));
        log.user(id(3), "Hi", sent);
        log.assistant(id(4), "", "Nothing to add");
        ack(&mut log, sent, Outcome::Done);
        assert_eq!(log.keys()[2..], [node(3), thought(4), end(sent)]);
        assert_eq!(no_answers(&mut log), [(end(sent), None)]);

        let again = ask_turn(&mut log, Request::Regenerate { node: id(3) });
        show_head(&mut log, id(3));
        log.assistant(id(5), "Hello", "Say hello");
        ack(&mut log, again, Outcome::Done);
        assert_eq!(log.keys()[2..], [node(3), thought(5), node(5)]);
        assert!(no_answers(&mut log).is_empty());

        show_head(&mut log, id(4));
        let next = ask_turn(&mut log, message("Look"));
        log.user(id(6), "Look", next);
        call(&mut log, 7, true);
        log.assistant(id(9), "", "Found nothing");
        ack(&mut log, next, Outcome::Done);
        let last = ask_turn(&mut log, message("And?"));
        log.user(id(10), "And?", last);
        log.assistant(id(11), "", "Let me see");
        ack(&mut log, last, Outcome::Stopped);
        let shown = [
            node(3),
            thought(4),
            end(sent),
            node(6),
            node(7),
            thought(9),
            node(10),
            thought(11),
            end(last),
        ];
        assert_eq!(log.keys()[2..], shown);
        let versions = Some(of(0, 2, None, Some(5)));
        assert_eq!(no_answers(&mut log), [(end(sent), versions)]);
        let mut reloaded = log.reload();
        assert_eq!(reloaded.blocks(chat(), 0), log.blocks());
    }

    /// A turn that failed on a thought alone shows the thought, then its
    /// failure's notice, and no notice of no answer beside it.
    #[test]
    fn a_turn_failed_with_only_a_thought_says_why_once() {
        let mut log = started();
        let sent = ask_turn(&mut log, message("Hi"));
        log.user(id(3), "Hi", sent);
        log.assistant(id(4), "", "Hmm");
        ack(&mut log, sent, failed("No answer"));
        let shown = [
            id(3).to_string(),
            reasoning_key(id(4)),
            request_key("end", sent),
        ];
        assert_eq!(log.keys()[2..], shown);
        let last = log.blocks().pop().unwrap().content;
        let outcome = TurnOutcome::Failed {
            message: "No answer".to_owned(),
        };
        let branches = None;
        assert_eq!(last, BlockContent::TurnEnd { outcome, branches });
    }

    /// A cut-off turn says so under what it showed: a reply, a call and a
    /// thought, or a thought alone, where its notice takes the place of its
    /// failure's or of no answer's. It stays once the chat goes on. A turn
    /// whose ack isn't `cut` ends as its outcome says.
    #[test]
    fn a_cut_turn_says_so_and_stays() {
        let node = |n: u8| id(n).to_string();
        let why = "The model reached its reply limit";
        let failure = TurnOutcome::Failed {
            message: why.to_owned(),
        };
        // Whether the turn made a call, the text of its last response, its
        // ack's outcome, and the notices it has if that isn't `cut`.
        let cases = [
            (false, "Half a", Outcome::Done, vec![]),
            (true, "", Outcome::Done, vec![]),
            (false, "", failed(why), vec![failure]),
            (false, "", Outcome::Done, vec![TurnOutcome::NoAnswer]),
        ];
        for (called, text, outcome, uncut) in cases {
            let case = format!("{called} {text:?} {outcome:?}");
            let turn = || {
                let mut log = started();
                let sent = ask_turn(&mut log, message("Go"));
                log.user(id(3), "Go", sent);
                if called {
                    call(&mut log, 4, true);
                }
                log.assistant(id(6), text, "Hmm");
                (log, sent)
            };
            let (mut log, sent) = turn();
            ack(&mut log, sent, outcome.clone());
            assert_eq!(ends(&mut log), uncut, "{case}");

            let (mut log, sent) = turn();
            ack_cut(&mut log, sent, outcome);
            let mut shown = vec![node(3)];
            shown.extend(called.then(|| node(4)));
            shown.push(reasoning_key(id(6)));
            shown.extend((!text.is_empty()).then(|| node(6)));
            shown.push(request_key("end", sent));
            assert_eq!(log.keys()[2..], shown, "{case}");
            assert_eq!(ends(&mut log), [TurnOutcome::Cut], "{case}");

            let next = ask_turn(&mut log, message("Continue"));
            log.user(id(7), "Continue", next);
            log.assistant(id(8), "Done", "");
            ack(&mut log, next, Outcome::Done);
            shown.extend([node(7), node(8)]);
            assert_eq!(log.keys()[2..], shown, "{case}");
            assert_eq!(ends(&mut log), [TurnOutcome::Cut], "{case}");
            let mut reloaded = log.reload();
            assert_eq!(reloaded.blocks(chat(), 0), log.blocks(), "{case}");
        }
    }

    /// What a Continue sends says so, pending and once the home wrote it,
    /// from this device or another, under the cut turn's notice. The same
    /// text typed doesn't. A reload shows the same.
    #[test]
    fn a_continuation_is_no_message_of_the_users() {
        // The chat's messages, and whether each `continues`.
        let messages = |log: &mut Log| {
            let blocks = log.blocks();
            assert_eq!(log.reload().blocks(chat(), 0), blocks);
            let messages =
                blocks.iter().filter_map(|block| match block.content {
                    BlockContent::User { continues, .. } =>
                        Some(("sent", continues)),
                    BlockContent::PendingSend { continues, .. } =>
                        Some(("pending", continues)),
                    _ => None,
                });
            messages.collect::<Vec<_>>()
        };
        for writer in [device(), other_device()] {
            for continues in [true, false] {
                let mut log = started();
                let cut = ask_turn(&mut log, message("Go"));
                log.user(id(3), "Go", cut);
                log.assistant(id(4), "Half a", "Hmm");
                ack_cut(&mut log, cut, Outcome::Done);
                let shows = |log: &mut Log, last| {
                    let shown = [("sent", false), ("sent", false), last];
                    assert_eq!(messages(log), shown, "{writer}");
                    assert_eq!(ends(log), [TurnOutcome::Cut], "{writer}");
                };

                let request = Request::Send {
                    text: "Continue".to_owned(),
                    attachments: Vec::new(),
                    tz: None,
                    after_stop: None,
                    continues,
                };
                let next = log.write(writer, asks(Some(chat()), request));
                shows(&mut log, ("pending", continues));
                log.user(id(5), "Continue", next);
                shows(&mut log, ("sent", continues));
                log.assistant(id(6), "Done", "");
                ack(&mut log, next, Outcome::Done);
                shows(&mut log, ("sent", continues));
            }
        }
    }

    /// A cut-off turn run again and cut off again shows its versions on its
    /// notice, and its other version, once shown, shows its own. A reload
    /// shows the same.
    #[test]
    fn a_cut_turns_versions_show_on_its_notice() {
        let node = |n: u8| id(n).to_string();
        let end = |re| request_key("end", re);
        let mut log = started();
        let sent = ask_turn(&mut log, message("Go"));
        log.user(id(3), "Go", sent);
        log.assistant(id(4), "", "Hmm");
        ack_cut(&mut log, sent, failed("At its limit"));
        assert!(versions(&mut log).is_empty());

        let again = ask_turn(&mut log, Request::Regenerate { node: id(3) });
        show_head(&mut log, id(3));
        log.assistant(id(5), "", "Hmm, again");
        ack_cut(&mut log, again, Outcome::Done);
        let shown = [node(3), reasoning_key(id(5)), end(again)];
        assert_eq!(log.keys()[2..], shown);
        assert_eq!(ends(&mut log), [TurnOutcome::Cut]);
        let second = of(1, 2, Some(4), None);
        assert_eq!(versions(&mut log), [(end(again), second)]);

        show_head(&mut log, id(4));
        let shown = [node(3), reasoning_key(id(4)), end(sent)];
        assert_eq!(log.keys()[2..], shown);
        assert_eq!(ends(&mut log), [TurnOutcome::Cut]);
        let first = of(0, 2, None, Some(5));
        assert_eq!(versions(&mut log), [(end(sent), first)]);

        let mut reloaded = log.reload();
        assert_eq!(reloaded.blocks(chat(), 0), log.blocks());
    }

    /// How the turns shown ended, by their notices.
    fn ends(log: &mut Log) -> Vec<TurnOutcome> {
        let blocks = log.blocks().into_iter();
        let ends = blocks.filter_map(|block| match block.content {
            BlockContent::TurnEnd { outcome, .. } => Some(outcome),
            _ => None,
        });
        ends.collect()
    }

    /// The notices of no answer, by key, with the versions they carry.
    fn no_answers(log: &mut Log) -> Vec<(String, Option<Branches>)> {
        let blocks = log.blocks().into_iter();
        let notices = blocks.filter_map(|block| match block.content {
            BlockContent::TurnEnd {
                outcome: TurnOutcome::NoAnswer,
                branches,
            } => Some((block.key, branches)),
            _ => None,
        });
        notices.collect()
    }

    /// Another device's message shows, not as this device's, and a turn that
    /// failed shows after where it got to.
    #[test]
    fn another_devices_failed_turn() {
        let mut log = started();
        let request = Request::Send {
            text: "From my phone".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        let re = log.write(other_device(), asks(Some(chat()), request));
        let pending = log.blocks();
        assert!(matches!(
            pending.last().map(|b| &b.content),
            Some(BlockContent::PendingSend { .. })
        ));

        log.user(id(3), "From my phone", re);
        log.write(
            home().into(),
            Body::Ack {
                re,
                outcome: Outcome::Failed {
                    message: "No credit".to_owned(),
                },
                cut: false,
            },
        );
        let blocks = log.blocks();
        assert!(matches!(
            &blocks[2].content,
            BlockContent::User { mine: false, .. }
        ));
        assert_eq!(blocks[3].key, format!("end-{}-{}", re.writer, re.n));
        assert_eq!(
            blocks[3].content,
            BlockContent::TurnEnd {
                outcome: TurnOutcome::Failed {
                    message: "No credit".to_owned(),
                },
                branches: None,
            }
        );
        assert_eq!(log.state.chat_view().unwrap().run, RunView::Idle);

        // Rewound to before it, the failure isn't on the path.
        log.write(
            home().into(),
            Body::Head {
                chat: chat(),
                head: Some(id(2)),
                re: None,
            },
        );
        assert_eq!(log.keys(), [id(1).to_string(), id(2).to_string()]);
    }

    fn message(text: &str) -> Request {
        Request::Send {
            text: text.to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        }
    }

    /// Writes call `n`, and its result as node `n + 1` if `done`.
    fn call(log: &mut Log, n: u8, done: bool) {
        let call = Payload::ToolCall {
            call: format!("call_{n}"),
            name: "shell".to_owned(),
            input: "{}".to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node(id(n), call, None);
        if done {
            let result = Payload::ToolResult {
                call: format!("call_{n}"),
                output: Vec::new(),
                is_error: false,
            };
            log.node(id(n + 1), result, None);
        }
    }

    /// The blocks that show versions, by key.
    fn versions(log: &mut Log) -> Vec<(String, Branches)> {
        log.blocks()
            .into_iter()
            .filter_map(|mut block| {
                let versions = branches_mut(&mut block.content)?.take()?;
                Some((block.key, versions))
            })
            .collect()
    }

    /// Version `index` of `count`, between nodes `previous` and `next`.
    fn of(
        index: u32,
        count: u32,
        previous: Option<u8>,
        next: Option<u8>,
    ) -> Branches {
        Branches {
            index,
            count,
            previous: previous.map(|n| id(n).to_string()),
            next: next.map(|n| id(n).to_string()),
        }
    }

    /// A regenerated turn of reasoning, a call and an answer shows its
    /// versions on its answer alone, and its other version, once shown,
    /// shows whole, with them on its own answer. A reload shows the same.
    #[test]
    fn a_turns_versions_show_on_its_answer() {
        let node = |n: u8| id(n).to_string();
        let answer = |log: &mut Log, first: u8, text: &str| {
            log.assistant(id(first), "", "Let me look");
            call(log, first + 1, true);
            log.assistant(id(first + 3), text, "");
        };
        let mut log = started();
        let sent = ask_turn(&mut log, message("Weather?"));
        log.user(id(3), "Weather?", sent);
        answer(&mut log, 4, "Sunny");
        ack(&mut log, sent, Outcome::Done);

        let again = ask_turn(&mut log, Request::Regenerate { node: id(3) });
        show_head(&mut log, id(3));
        answer(&mut log, 8, "Rainy");
        ack(&mut log, again, Outcome::Done);
        let shown = [node(3), reasoning_key(id(8)), node(9), node(11)];
        assert_eq!(log.keys()[2..], shown);
        assert_eq!(versions(&mut log), [(node(11), of(1, 2, Some(4), None))]);

        show_head(&mut log, id(7));
        let shown = [node(3), reasoning_key(id(4)), node(5), node(7)];
        assert_eq!(log.keys()[2..], shown);
        assert_eq!(versions(&mut log), [(node(7), of(0, 2, None, Some(8)))]);

        let mut reloaded = log.reload();
        assert_eq!(reloaded.blocks(chat(), 0), log.blocks());
    }

    /// A turn with no answer shows its versions on its end's notice, else on
    /// its last call: a regeneration that failed before writing anything
    /// leads back to the turn it would have replaced. A try that wrote
    /// nothing isn't a version once another follows it.
    #[test]
    fn a_turn_without_an_answer_shows_its_versions() {
        let node = |n: u8| id(n).to_string();
        let end = |re| request_key("end", re);
        let mut log = started();
        let sent = ask_turn(&mut log, message("Look"));
        log.user(id(3), "Look", sent);
        call(&mut log, 4, true);
        call(&mut log, 6, false);
        ack(&mut log, sent, Outcome::Stopped);
        assert!(versions(&mut log).is_empty());

        let regenerate = Request::Regenerate { node: id(3) };
        let again = ask_turn(&mut log, regenerate.clone());
        show_head(&mut log, id(3));
        ack(&mut log, again, failed("Down"));
        assert_eq!(log.keys()[2..], [node(3), end(again)]);
        assert_eq!(versions(&mut log), [(end(again), of(1, 2, Some(4), None))]);

        let third = ask_turn(&mut log, regenerate.clone());
        log.assistant(id(7), "Found it", "");
        ack(&mut log, third, Outcome::Done);
        assert_eq!(versions(&mut log), [(node(7), of(1, 2, Some(4), None))]);

        let fourth = ask_turn(&mut log, regenerate);
        show_head(&mut log, id(3));
        call(&mut log, 8, true);
        ack(&mut log, fourth, Outcome::Done);
        assert_eq!(log.keys()[2..], [node(3), node(8)]);
        assert_eq!(versions(&mut log), [(node(8), of(2, 3, Some(7), None))]);

        show_head(&mut log, id(6));
        assert_eq!(log.keys()[2..], [node(3), node(4), node(6), end(sent)]);
        let shown = of(0, 3, None, Some(7));
        assert_eq!(versions(&mut log), [(end(sent), shown)]);
    }

    /// While a new version streams, its versions show once a block can
    /// carry them, with the move to the other, and move to its last answer,
    /// and a piece of that answer changes its block alone, keeping them.
    #[test]
    fn a_streaming_turns_versions_move_with_its_answer() {
        let node = |n: u8| id(n).to_string();
        let mut log = started();
        let again = ask_turn(&mut log, Request::Regenerate { node: id(1) });
        show_head(&mut log, id(1));
        let shown = of(1, 2, Some(2), None);
        log.delta(id(3), DeltaField::Reasoning, "Hmm");
        assert!(versions(&mut log).is_empty());
        log.delta(id(3), DeltaField::Text, "Hel");
        assert_eq!(versions(&mut log), [(node(3), shown.clone())]);

        let mut blocks = log.blocks();
        log.delta(id(3), DeltaField::Text, "lo");
        let changed = log.state.delta_blocks(
            chat(),
            id(3),
            DeltaField::Text,
            0,
            &mut blocks,
        );
        assert_eq!(changed.map(|blocks| blocks.len()), Some(1));
        assert_eq!(blocks, log.blocks());

        log.delta(id(4), DeltaField::ToolName, "shell");
        log.delta(id(4), DeltaField::ToolInput, "{}");
        assert_eq!(versions(&mut log), [(node(3), shown.clone())]);
        log.delta(id(6), DeltaField::Text, "Done");
        assert_eq!(versions(&mut log), [(node(6), shown.clone())]);

        log.assistant(id(3), "Hello", "Hmm");
        call(&mut log, 4, true);
        log.assistant(id(6), "Done", "");
        assert_eq!(versions(&mut log), [(node(6), shown.clone())]);
        ack(&mut log, again, Outcome::Done);
        assert_eq!(versions(&mut log), [(node(6), shown)]);
    }

    /// A regenerated turn whose call waits for approval shows its versions
    /// on the call, with the move to the other, while it waits and once the
    /// turn ends.
    #[test]
    fn a_waiting_calls_versions_show_on_the_call() {
        let node = |n: u8| id(n).to_string();
        let mut log = started();
        let again = ask_turn(&mut log, Request::Regenerate { node: id(1) });
        show_head(&mut log, id(1));
        let gated = Payload::ToolCall {
            call: "call_3".to_owned(),
            name: "shell".to_owned(),
            input: "{}".to_owned(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: None,
        };
        log.node(id(3), gated, None);
        assert_eq!(log.state.run(&chat()), RunView::WaitingApproval);
        assert_eq!(versions(&mut log), [(node(3), of(1, 2, Some(2), None))]);

        let approval = Payload::Approval {
            call: id(3),
            allow: false,
            sig: None,
        };
        log.node(id(4), approval, None);
        ack(&mut log, again, Outcome::Done);
        assert_eq!(versions(&mut log), [(node(3), of(1, 2, Some(2), None))]);
    }

    /// A message's own versions, its edits, stay on its block, with the move
    /// to the other while its turn is open too, and its edit's only reply
    /// shows none.
    #[test]
    fn an_edits_versions_stay_on_its_message() {
        let mut log = started();
        let body = Body::Head {
            chat: chat(),
            head: None,
            re: None,
        };
        log.write(home().into(), body);
        let edit = Request::Edit {
            node: id(1),
            text: "Hey".to_owned(),
            attachments: Vec::new(),
            tz: None,
        };
        let re = ask_turn(&mut log, edit);
        log.user(id(3), "Hey", re);
        log.assistant(id(4), "Hey there", "");
        let edited = [(id(3).to_string(), of(1, 2, Some(1), None))];
        assert_eq!(versions(&mut log), edited);
        ack(&mut log, re, Outcome::Done);
        assert_eq!(versions(&mut log), edited);
    }

    /// A turn that shows only a thought carries its versions once it is
    /// over, and none while it is open, as a reply, a call or an end may yet
    /// follow the thought: on its end's notice, as a done turn's of no
    /// answer, or on the thought once no notice shows, as a failed turn's
    /// once the chat goes on past it. A turn with a reply carries them on
    /// the reply.
    #[test]
    fn a_thought_alone_carries_its_turns_versions_once_over() {
        let end = |re| request_key("end", re);
        let mut log = started();
        let again = ask_turn(&mut log, Request::Regenerate { node: id(1) });
        show_head(&mut log, id(1));
        log.assistant(id(3), "", "Nothing to add");
        assert_eq!(log.keys(), [id(1).to_string(), reasoning_key(id(3))]);
        assert!(versions(&mut log).is_empty());
        ack(&mut log, again, Outcome::Done);
        let shown = versions(&mut log);
        assert_eq!(shown, [(end(again), of(1, 2, Some(2), None))]);

        let third = ask_turn(&mut log, Request::Regenerate { node: id(1) });
        show_head(&mut log, id(1));
        log.assistant(id(4), "Here", "Let me think");
        ack(&mut log, third, Outcome::Done);
        let shown = versions(&mut log);
        assert_eq!(shown, [(id(4).to_string(), of(2, 3, Some(3), None))]);

        show_head(&mut log, id(3));
        let shown = versions(&mut log);
        assert_eq!(shown, [(end(again), of(1, 3, Some(2), Some(4)))]);

        let fourth = ask_turn(&mut log, Request::Regenerate { node: id(1) });
        show_head(&mut log, id(1));
        log.assistant(id(5), "", "Hmm");
        ack(&mut log, fourth, failed("Down"));
        let shown = versions(&mut log);
        assert_eq!(shown, [(end(fourth), of(3, 4, Some(4), None))]);
        let next = ask_turn(&mut log, message("More?"));
        log.user(id(6), "More?", next);
        let shown = versions(&mut log);
        assert_eq!(shown, [(reasoning_key(id(5)), of(3, 4, Some(4), None))]);
    }

    /// Chat `n` on the home, with ten turns of another device's message, a
    /// reply with its thought, a call and its result: 40 nodes, all finished.
    fn seed_chat(log: &mut Log, n: u64) -> ChatId {
        let mut bytes = [0xc5; 16];
        bytes[..8].copy_from_slice(&n.to_be_bytes());
        let chat = ChatId::from_array(bytes);
        let body = Body::Chat {
            chat,
            home: home(),
            title: format!("Chat {n}"),
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        log.write(home().into(), body);
        let reply = "A **reply** with `code` and a [link](https://a.test).\n\n";
        for turn in 0..10_u64 {
            let text = format!("Message {turn}");
            let request = Request::Send {
                text: text.clone(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            };
            let re = log.write(other_device(), asks(Some(chat), request));
            let call = format!("call_{turn}");
            let payloads = [
                Payload::User {
                    text,
                    attachments: Vec::new(),
                    author: re.writer,
                    from: Some(re),
                    tz: None,
                },
                Payload::Assistant {
                    text: reply.repeat(10),
                    reasoning: Some("Some *thought* first. ".repeat(10)),
                    model: ModelId::from("glm-5.3"),
                    usage: None,
                },
                Payload::ToolCall {
                    call: call.clone(),
                    name: "shell".to_owned(),
                    input: format!(r#"{{"command":"ls {turn}"}}"#),
                    gate: None,
                    reason: None,
                    preview: None,
                },
                Payload::ToolResult {
                    call,
                    output: vec![Part::Text {
                        text: "Out".to_owned(),
                    }],
                    is_error: false,
                },
            ];
            for (i, payload) in (0_u64..).zip(payloads) {
                let mut bytes = bytes;
                bytes[8..].copy_from_slice(&(turn * 4 + i).to_be_bytes());
                let node = Node {
                    id: NodeId::from_array(bytes),
                    chat,
                    parent: log.state.model.chat(&chat).and_then(|c| c.head),
                    at: 0,
                    re: None,
                    payload,
                    harness: None,
                };
                log.write(home().into(), Body::Node(node));
            }
            let outcome = Outcome::Done;
            log.write(
                home().into(),
                Body::Ack {
                    re,
                    outcome,
                    cut: false,
                },
            );
        }
        chat
    }

    /// What the parsed markdown and the calls' titles kept hold: entries,
    /// and bytes of text.
    fn kept(state: &AccountState) -> [(usize, usize); 2] {
        let markdown = state.markdown.values();
        let titles = state.titles.values();
        [
            (
                state.markdown.len(),
                markdown.map(|b| markdown::text_bytes(b)).sum(),
            ),
            (
                state.titles.len(),
                titles
                    .map(|t| {
                        t.action.len()
                            + t.detail.as_ref().map_or(0, String::len)
                    })
                    .sum(),
            ),
        ]
    }

    /// A session that opens 50, then 200, chats of 40 finished nodes, one
    /// after another, keeps the parsed markdown of the open chat's alone, so
    /// as much as after the first; and a chat opened again shows what it
    /// showed. Run with `--nocapture` for what is kept.
    #[test]
    fn opening_many_chats_keeps_the_open_ones_markdown() {
        for count in [50, 200] {
            let mut log = Log::new();
            let chats = (0..count).map(|n| seed_chat(&mut log, n));
            let chats = chats.collect::<Vec<_>>();
            let mut first = None;
            for &chat in &chats {
                log.state.open = Some(chat);
                let blocks = log.state.blocks(chat, 0);
                first.get_or_insert_with(|| {
                    let [markdown, _] = kept(&log.state);
                    (blocks, markdown)
                });
            }
            let [markdown, (titles, title_bytes)] = kept(&log.state);
            let (entries, bytes) = markdown;
            eprintln!(
                "{count} chats: markdown {entries} entries, {bytes} B; \
                 titles {titles} entries, {title_bytes} B"
            );
            let (blocks, after_one) = first.unwrap();
            assert_eq!(markdown, after_one, "{count} chats");
            // Each of the open chat's 10 messages, replies and thoughts.
            assert_eq!(entries, 30);

            log.state.open = Some(chats[0]);
            assert_eq!(log.state.blocks(chats[0], 0), blocks);
        }
    }
}
