//! The account's side of its incognito chats: what the person asks of them,
//! what their homes say, and how they show. [`Incognito`] holds them.
//!
//! The rest of the account's state never learns of one: `chat_home` and
//! `held_chat` know saved chats alone, so an intent or a call that takes a
//! chat refuses these unless it is handled here.
//!
//! [`Incognito`]: crate::incognito::Incognito

use std::sync::Arc;

use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::{ChatId, Effort, HomeId, ModelId, NodeId},
    log::{MAX_ATTACHMENTS, Payload, RecordRef},
    session::{
        IncognitoEvent, IncognitoOutcome, IncognitoPrivacy, IncognitoRefusal,
        IncognitoRequest, IncognitoRun,
    },
};

use super::{
    AccountState, CONFIRM_NON_TEE_SWITCH, Changed, TEE_ONLY_ROUTE_REFUSAL,
    TurnEnd, helpers,
};
use crate::{
    client::Effect,
    incognito::{INTERRUPTED, Image, IncognitoChat, Route, Stopped},
    intent::{Intent, ModelChoiceWarning},
    keys::Keys,
    picture::Kind,
    view::{
        AttachmentView, ChatSummary, ChatView, ConfirmModelView, ErrorKind,
        ErrorView, IncognitoView, ModelChoiceOption, PrivacyLevelView, RunView,
        TurnOutcome,
    },
    zones,
};

/// An incognito chat's title until its first message gives it one.
const UNTITLED: &str = "Incognito chat";

impl AccountState {
    // --- Intents --- //

    /// Applies `intent` if it is an incognito chat's, and returns what came
    /// of it. `None` leaves it to the saved chats.
    pub(crate) fn dispatch_incognito(
        &mut self,
        intent: &Intent,
        keys: &Keys,
        now: u64,
        tz: Option<&str>,
    ) -> Option<Result<Vec<Effect>, ErrorView>> {
        if let Intent::StartIncognito = intent {
            return Some(self.start_incognito(now));
        }
        let (Intent::EndIncognito { chat }
        | Intent::SetIncognitoDraft { chat, .. }
        | Intent::RemoveIncognitoImage { chat, .. }
        | Intent::SendIncognito { chat }
        | Intent::Stop { chat }
        | Intent::Approve { chat, .. }
        | Intent::ChooseModel { chat, .. }
        | Intent::SetEffort { chat, .. }
        | Intent::Focus { chat: Some(chat) }
        | Intent::Typing { chat: Some(chat) }
        | Intent::Tap { chat: Some(chat) }) = intent
        else {
            return None;
        };
        let found = self.incognito_chat(chat);
        let (chat, home) = match (found, intent) {
            (Ok(chat), _) => (chat.id, chat.home),
            (
                Err(error),
                Intent::EndIncognito { .. }
                | Intent::SetIncognitoDraft { .. }
                | Intent::RemoveIncognitoImage { .. }
                | Intent::SendIncognito { .. },
            ) => return Some(Err(error)),
            (Err(_), _) => return None,
        };

        let done = match intent {
            Intent::EndIncognito { .. } => {
                self.end_incognito(chat);
                Ok(())
            }
            Intent::SetIncognitoDraft { text, .. } => {
                if let Some(chat) = self.incognito.chat_mut(&chat) {
                    chat.draft.text.clone_from(text);
                }
                Ok(())
            }
            Intent::RemoveIncognitoImage { image, .. } => {
                if let Some(chat) = self.incognito.chat_mut(&chat) {
                    chat.draft.images.retain(|held| !held.is(image));
                }
                Ok(())
            }
            Intent::SendIncognito { .. } => {
                let sent = self.send_incognito(chat, tz, now);
                return Some(sent.map(|()| {
                    let ready = Effect::Ready { home, make: true };
                    let sends = self.incognito_sends(home, now);
                    [ready].into_iter().chain(sends).collect()
                }));
            }
            Intent::Stop { .. } => {
                self.stop_incognito(chat, now);
                Ok(())
            }
            Intent::Approve { call, allow, .. } =>
                self.answer_incognito(chat, home, call, *allow, keys),
            Intent::ChooseModel {
                model,
                seen,
                warning,
                ..
            } => self.choose_incognito_model(chat, model, seen, *warning),
            Intent::SetEffort { effort, .. } => {
                if let Some(chat) = self.incognito.chat_mut(&chat) {
                    chat.effort = Some(effort.clone().map(Effort));
                }
                Ok(())
            }
            // No chat's id goes with the wake, and no `typing`, as nothing of
            // the chat warms a cache before it is sent.
            Intent::Focus { .. } =>
                return Some(Ok(vec![Effect::Ready { home, make: true }])),
            _ => {
                let wake = self
                    .rewake(home)
                    .then_some(Effect::Ready { home, make: true });
                return Some(Ok(wake.into_iter().collect()));
            }
        };
        Some(
            done.map(|()| {
                self.incognito_sends(home, now).into_iter().collect()
            }),
        )
    }

    /// Starts an incognito chat where a new chat goes, and opens it.
    fn start_incognito(&mut self, now: u64) -> Result<Vec<Effect>, ErrorView> {
        let home = self
            .new_chat_home()
            .filter(|home| self.can_start_incognito(home))
            .ok_or_else(|| {
                self.incognito_refused(IncognitoRefusal::Unsupported)
            })?;
        let chat = self.incognito.start(home, now);
        Ok(self.open_chat(Some(chat), now))
    }

    /// Ends `chat` and closes it if it is open.
    fn end_incognito(&mut self, chat: ChatId) {
        self.incognito.end(chat);
        self.forget_chat(chat);
        self.markdown.clear();
        self.heard_at.remove(&chat);
        self.working_since.remove(&chat);
        if self.open == Some(chat) {
            self.open = None;
        }
    }

    /// Adds the image `name`, of `media_type`, to `chat`'s draft.
    pub(crate) fn attach_incognito(
        &mut self,
        chat: &str,
        name: String,
        media_type: &str,
        data: Vec<u8>,
    ) -> Result<AttachmentView, ErrorView> {
        let chat = self.incognito_chat(chat)?;
        let id = chat.id;
        if chat.draft.images.len() >= MAX_ATTACHMENTS {
            return Err(ErrorView::too_many_files());
        }
        let kind = Kind::attached(media_type)
            .filter(|kind| kind.check_attached(&data).is_ok())
            .ok_or_else(|| {
                ErrorView::new(
                    ErrorKind::Other,
                    "An incognito chat takes JPEG, PNG, GIF and WebP images.",
                )
            })?;
        let image = Image::new(name, kind.media_type(), data)
            .map_err(|why| self.incognito_refused(why))?;
        let view = image.view();
        if let Some(chat) = self.incognito.chat_mut(&id) {
            chat.draft.images.push(image);
        }
        Ok(view)
    }

    /// Sends `chat`'s draft, which stays if it is refused.
    fn send_incognito(
        &mut self,
        id: ChatId,
        tz: Option<&str>,
        now: u64,
    ) -> Result<(), ErrorView> {
        let Some(chat) = self.incognito.chat(&id) else {
            return Ok(());
        };
        let home = chat.home;
        if !chat.idle() {
            return Err(other("Wait for this chat's turn or Stop to finish."));
        }
        if chat.draft.text.trim().is_empty() && chat.draft.images.is_empty() {
            return Err(other("Write a message or add an image first."));
        }
        if chat.draft.images.len() > MAX_ATTACHMENTS {
            return Err(ErrorView::too_many_files());
        }
        Self::check_message(&chat.draft.text)?;
        if self.home(&home).is_none_or(|home| home.retired) {
            return Err(other("This chat's home is gone."));
        }
        self.refuse_unpaired(&home)?;
        self.refuse_halted(&home)?;
        if self.heard(&home) && !self.incognito.offered(&home) {
            return Err(self.incognito_refused(IncognitoRefusal::Unsupported));
        }
        // A home not heard from may not have said its level. Its status is
        // checked before anything goes.
        self.incognito_route(chat)?;

        // The home refuses a path with a zone it doesn't know.
        let tz = tz
            .filter(|tz| zones::zone_view(tz).is_some())
            .map(str::to_owned);
        self.incognito
            .send(id, self.device.writer, tz, now)
            .map_err(|why| self.incognito_refused(why))
    }

    fn answer_incognito(
        &mut self,
        chat: ChatId,
        home: HomeId,
        call: &str,
        allow: bool,
        keys: &Keys,
    ) -> Result<(), ErrorView> {
        self.refuse_halted(&home)?;
        let call = helpers::parse_id::<NodeId>(call)?;
        let nodes = self.incognito.chat(&chat).map(|chat| &chat.nodes);
        let node = nodes
            .and_then(|nodes| nodes.iter().find(|node| node.id == call))
            .ok_or_else(|| {
                self.incognito_refused(IncognitoRefusal::Approval)
            })?;
        let sig = keys.sign_approval(node, allow)?;
        self.incognito
            .answer(chat, call, allow, sig)
            .map_err(|why| self.incognito_refused(why))
    }

    fn stop_incognito(&mut self, chat: ChatId, now: u64) {
        match self.incognito.stop(chat) {
            Stopped::Nothing => (),
            Stopped::Unsent => self.close_incognito_turn(chat, None, true, now),
            Stopped::Paused => {
                let stopped = Some(TurnOutcome::Stopped);
                self.close_incognito_turn(chat, stopped, false, now);
            }
        }
    }

    // --- Models --- //

    /// Picks `model` for `chat` alone. The account keeps nothing of the pick
    /// or of its warning's answer.
    fn choose_incognito_model(
        &mut self,
        id: ChatId,
        model: &str,
        seen: &str,
        warning: ModelChoiceWarning,
    ) -> Result<(), ErrorView> {
        let Some(chat) = self.incognito.chat(&id) else {
            return Ok(());
        };
        let asked = self
            .incognito_confirm(chat)
            .filter(|ask| ask.model == model && ask.seen == seen);
        let warns = match asked {
            Some(_) => true,
            None => {
                let choices = self.incognito_choices(chat);
                let choice = choices
                    .into_iter()
                    .find(|choice| choice.model == model)
                    .ok_or_else(|| {
                        other("That model isn't available on this home.")
                    })?;
                if let Some(why) = choice.unavailable {
                    return Err(other(&why));
                }
                if choice.seen.as_deref() != Some(seen) {
                    return Err(other(
                        "The chat changed. Choose a model again.",
                    ));
                }
                choice.warns
            }
        };
        if warns && warning == ModelChoiceWarning::None {
            return Err(other(CONFIRM_NON_TEE_SWITCH));
        }

        let model = ModelId(model.to_owned());
        let confirmed = self
            .turn_level(&chat.home, Some(&model))
            .filter(|_| warns)
            .map(|level| self.route(model.clone(), level));
        if let Some(chat) = self.incognito.chat_mut(&id) {
            chat.model = Some(model);
            chat.confirmed = confirmed.or(chat.confirmed.take());
        }
        Ok(())
    }

    /// The models that `chat` may pick, as for a saved chat.
    fn incognito_choices(
        &self,
        chat: &IncognitoChat,
    ) -> Vec<ModelChoiceOption> {
        let ready = match chat.idle() {
            true => self
                .refuse_unpaired(&chat.home)
                .and_then(|()| self.refuse_halted(&chat.home)),
            false => Err(other("Wait for this chat's turn or Stop to finish.")),
        };
        let snapshot = ready.map(|()| self.incognito_snapshot(chat));
        let snapshot = snapshot.as_deref().map_err(|e| e.message.as_str());
        self.choice_options(&chat.home, snapshot)
    }

    /// What `chat`'s model choices were offered under.
    fn incognito_snapshot(&self, chat: &IncognitoChat) -> String {
        let revision = self.model.privacy().revision;
        serde_json::to_string(&(chat.id, &chat.model, revision))
            .expect("Model choice references serialize")
    }

    /// The route outside a TEE that the person has to confirm before `chat`
    /// sends, if any. An account that sends to TEEs alone has none to confirm.
    fn incognito_confirm(
        &self,
        chat: &IncognitoChat,
    ) -> Option<ConfirmModelView> {
        let (model, level) = self.incognito_model(chat)?;
        if self.privacy_restrictions().tee_only
            || !self.needs_confirmation(chat, &model, level)
        {
            return None;
        }
        let snapshot = self.incognito_snapshot(chat);
        let level = PrivacyLevelView::of(level);
        let seen = serde_json::to_string(&(snapshot, &model, level))
            .expect("Model choice references serialize");
        Some(ConfirmModelView {
            model: model.0,
            level,
            seen,
        })
    }

    fn needs_confirmation(
        &self,
        chat: &IncognitoChat,
        model: &ModelId,
        level: PrivacyLevel,
    ) -> bool {
        level != PrivacyLevel::Tee
            && self.privacy_restrictions().warn_on_switch
            && chat.confirmed != Some(self.route(model.clone(), level))
    }

    /// `model` at `level`, under the privacy settings in the log.
    fn route(&self, model: ModelId, level: PrivacyLevel) -> Route {
        Route {
            model,
            level,
            revision: self.model.privacy().revision,
        }
    }

    /// The model that `chat`'s next turn runs on, and who can read it, if
    /// this device knows both.
    fn incognito_model(
        &self,
        chat: &IncognitoChat,
    ) -> Option<(ModelId, PrivacyLevel)> {
        let model = self.turn_model(chat.model.as_ref())?;
        let level = self.turn_level(&chat.home, chat.model.as_ref())?;
        Some((ModelId(model), level))
    }

    /// [`Self::incognito_model`], unless the account's privacy settings refuse
    /// it or the person has yet to confirm it.
    fn incognito_route(
        &self,
        chat: &IncognitoChat,
    ) -> Result<Option<(ModelId, PrivacyLevel)>, ErrorView> {
        let Some((model, level)) = self.incognito_model(chat) else {
            return Ok(None);
        };
        if level != PrivacyLevel::Tee && self.privacy_restrictions().tee_only {
            return Err(other(TEE_ONLY_ROUTE_REFUSAL));
        }
        if self.needs_confirmation(chat, &model, level) {
            return Err(other(CONFIRM_NON_TEE_SWITCH));
        }
        Ok(Some((model, level)))
    }

    /// The run of `chat`'s queued message, as its home's status and the
    /// account's settings stand.
    fn incognito_run(
        &self,
        chat: &IncognitoChat,
    ) -> Result<IncognitoRun, ErrorView> {
        let (model, level) = self.incognito_route(chat)?.ok_or_else(|| {
            other("This home hasn't reported how it reaches its models.")
        })?;
        let message = chat
            .nodes
            .last()
            .ok_or_else(|| self.incognito_refused(IncognitoRefusal::Path))?;
        let tz = match &message.payload {
            Payload::User { tz, .. } => tz.clone(),
            _ => None,
        };
        let route = self.route(model, level);
        Ok(IncognitoRun {
            chat: chat.id,
            turn: message.id,
            effort: self.incognito_effort(chat).map(Effort),
            privacy: IncognitoPrivacy {
                level,
                revision: IncognitoPrivacy::revision(route.revision),
                confirmed: chat.confirmed.as_ref() == Some(&route),
            },
            model: route.model,
            tz,
            cache: chat.cache,
        })
    }

    /// The effort that `chat`'s next turn runs with.
    fn incognito_effort(&self, chat: &IncognitoChat) -> Option<String> {
        let settings = self.settings();
        let effort = match &chat.effort {
            Some(effort) => effort.as_ref(),
            None => settings.as_deref().and_then(|s| s.effort.as_ref()),
        };
        self.chat_effort(&chat.home, chat.model.as_ref(), effort)
    }

    // --- Turns --- //

    /// Begins the turn that goes to `home` next, if it takes one, and has its
    /// session take what waits for it.
    pub(super) fn incognito_sends(
        &mut self,
        home: HomeId,
        now: u64,
    ) -> Option<Effect> {
        while self.heard(&home)
            && !self.halted(&home)
            && let Some(chat) = self.incognito.next_queued(home)
        {
            let id = chat.id;
            let run = match (chat.resumes(), self.incognito.offered(&home)) {
                (_, false) =>
                    Err(self.incognito_refused(IncognitoRefusal::Unsupported)),
                (Some(run), true) => Ok(run.clone()),
                (None, true) => self.incognito_run(chat),
            };
            match run {
                Ok(run) => self.incognito.transfer(id, run),
                Err(error) => {
                    let message = error.message;
                    let failed = Some(TurnOutcome::Failed { message });
                    self.close_incognito_turn(id, failed, true, now);
                }
            }
            self.mark_changed(Changed::All);
        }
        self.incognito
            .has_outgoing(home)
            .then_some(Effect::Incognito(home))
    }

    /// Takes the requests that wait for `home`'s open session.
    pub(crate) fn take_incognito(
        &mut self,
        home: HomeId,
    ) -> Vec<IncognitoRequest> {
        self.incognito.take_outgoing(home)
    }

    /// Ends `chat`'s turn, with a notice of `outcome` if it gives one. A
    /// message that nothing came of returns to the draft if `unsend`.
    fn close_incognito_turn(
        &mut self,
        id: ChatId,
        outcome: Option<TurnOutcome>,
        unsend: bool,
        now: u64,
    ) {
        self.forget_live(id);
        let Some(chat) = self.incognito.chat_mut(&id) else {
            return;
        };
        if unsend && chat.unanswered() {
            chat.unsend();
        }
        chat.end_turn(now);
        let head = chat.nodes.last().map(|node| node.id);
        let Some(outcome) = outcome else { return };
        let ends = self.turn_ends.entry(id).or_default();
        // Its notice's key, which only has to differ in the chat.
        let re = RecordRef {
            writer: self.device.writer,
            n: ends.len() as u64,
        };
        ends.push(TurnEnd { re, head, outcome });
    }

    /// Ends the turns that `home`'s session ends with, at `now`. Each keeps
    /// what it received, and none is sent again.
    pub(super) fn incognito_session_ended(&mut self, home: HomeId, now: u64) {
        for chat in self.incognito.session_ended(home) {
            self.close_incognito_turn(chat, Some(interrupted()), false, now);
        }
    }

    /// Takes `home`'s incognito `event`, at `now`. One of a turn that ended
    /// here, of a chat that ended, or from a newer home changes nothing.
    pub(super) fn take_incognito_event(
        &mut self,
        home: HomeId,
        event: IncognitoEvent,
        now: u64,
    ) -> Changed {
        let (chat, turn) = match &event {
            IncognitoEvent::Delta { chat, turn, .. }
            | IncognitoEvent::Picture { chat, turn, .. }
            | IncognitoEvent::Node { chat, turn, .. }
            | IncognitoEvent::Finished { chat, turn, .. }
            | IncognitoEvent::Refused { chat, turn, .. } => (*chat, *turn),
            IncognitoEvent::PathTaken { transfer, taken } => {
                let taken = self.incognito.taken(home, *transfer, *taken);
                if let Err(chat) = taken {
                    self.refuse_incognito(chat, IncognitoRefusal::Path, now);
                }
                return Changed::All;
            }
            IncognitoEvent::PathRefused { transfer, why } => {
                if let Some(chat) = self.incognito.sending(home, *transfer) {
                    self.refuse_incognito(chat, *why, now);
                }
                return Changed::All;
            }
            // It comes before or after its turn's end, so the turn may be
            // over.
            IncognitoEvent::Title { chat, title, .. } => {
                let chat = self.incognito.chat_mut(chat);
                let Some(chat) = chat.filter(|chat| chat.home == home) else {
                    return Changed::Dropped;
                };
                chat.title = Some(title.clone());
                return Changed::All;
            }
            IncognitoEvent::Unknown => return Changed::Dropped,
        };
        let Some(running) = self.incognito.running(home, chat, turn) else {
            return Changed::Dropped;
        };
        match event {
            IncognitoEvent::Delta {
                item, field, text, ..
            } => {
                let written = running.nodes.iter().any(|node| node.id == item);
                self.hear(chat, now);
                if written {
                    return Changed::Dropped;
                }
                let changed = self.stream(chat, item, field, &text);
                if self.open != Some(chat) {
                    return Changed::Dropped;
                }
                return changed;
            }
            // The node that names it comes next, and shows it.
            IncognitoEvent::Picture { hash, data, .. } => {
                running.pictures.insert(hash, Arc::new(data));
                self.hear(chat, now);
                return Changed::Dropped;
            }
            IncognitoEvent::Node { node, .. } => {
                let id = node.id;
                if running.take_node(node) {
                    running.updated_at = now;
                    self.live.retain(|live| live.id != id);
                    self.hear(chat, now);
                } else {
                    self.give_up_incognito(chat, now);
                }
            }
            IncognitoEvent::Finished { outcome, .. } =>
                self.finish_incognito(chat, outcome, now),
            IncognitoEvent::Refused { why, .. } =>
                self.refuse_incognito(chat, why, now),
            IncognitoEvent::PathTaken { .. }
            | IncognitoEvent::PathRefused { .. }
            | IncognitoEvent::Title { .. }
            | IncognitoEvent::Unknown => (),
        }
        Changed::All
    }

    fn finish_incognito(
        &mut self,
        id: ChatId,
        outcome: IncognitoOutcome,
        now: u64,
    ) {
        let outcome = match outcome {
            IncognitoOutcome::Done => {
                let last =
                    self.incognito.chat(&id).and_then(|c| c.nodes.last());
                last.is_some_and(Self::says_nothing)
                    .then_some(TurnOutcome::NoAnswer)
            }
            IncognitoOutcome::Cut => Some(TurnOutcome::Cut),
            IncognitoOutcome::Stopped => Some(TurnOutcome::Stopped),
            IncognitoOutcome::Approval { call, receipt } => {
                let paused = self
                    .incognito
                    .chat_mut(&id)
                    .is_some_and(|chat| chat.pause(call, receipt));
                if !paused {
                    self.give_up_incognito(id, now);
                }
                return;
            }
            IncognitoOutcome::Failed { why } =>
                return self.refuse_incognito(id, why, now),
            // A newer home's: whatever it was, the turn is over.
            IncognitoOutcome::Unknown => Some(interrupted()),
        };
        self.close_incognito_turn(id, outcome, false, now);
    }

    /// Ends `chat`'s turn, which its home refused or failed for `why`.
    fn refuse_incognito(
        &mut self,
        chat: ChatId,
        why: IncognitoRefusal,
        now: u64,
    ) {
        let message = why.to_string();
        let outcome = match why {
            IncognitoRefusal::NoCredit => TurnOutcome::NoCredit { message },
            _ => TurnOutcome::Failed { message },
        };
        self.close_incognito_turn(chat, Some(outcome), true, now);
    }

    /// Ends `chat`'s turn, whose home sent what doesn't fit its path.
    fn give_up_incognito(&mut self, chat: ChatId, now: u64) {
        self.incognito.give_up(chat);
        self.close_incognito_turn(chat, Some(interrupted()), false, now);
    }

    fn incognito_refused(&self, why: IncognitoRefusal) -> ErrorView {
        match why {
            IncognitoRefusal::NoCredit => self.no_credit(),
            IncognitoRefusal::TooLarge =>
                ErrorView::new(ErrorKind::TooLarge, why.to_string()),
            _ => other(&why.to_string()),
        }
    }

    // --- Views --- //

    /// Whether an incognito chat can start on `home` now.
    pub(super) fn can_start_incognito(&self, home: &HomeId) -> bool {
        self.heard(home)
            && !self.halted(home)
            && !self.needs_pairing(home)
            && self.incognito.offered(home)
    }

    /// Incognito chat `chat`, if this client holds it.
    pub(crate) fn incognito_chat(
        &self,
        chat: &str,
    ) -> Result<&IncognitoChat, ErrorView> {
        let id = helpers::parse_id::<ChatId>(chat)?;
        self.incognito
            .chat(&id)
            .ok_or_else(|| other("That incognito chat ended."))
    }

    /// What `chat`'s turn does.
    pub(super) fn incognito_run_view(&self, chat: &IncognitoChat) -> RunView {
        match !chat.idle() && self.halted(&chat.home) {
            true => RunView::Halted,
            false => chat.run(self.heard(&chat.home)),
        }
    }

    /// Adds the incognito chats to `chats`, the saved ones, by the time of
    /// their last act, after the pinned bots.
    pub(crate) fn add_incognito(&self, chats: &mut Vec<ChatSummary>) {
        for chat in self.incognito.chats() {
            let row = ChatSummary {
                id: chat.id.to_string(),
                home: chat.home.to_string(),
                title: Self::incognito_title(chat),
                updated_at: chat.updated_at,
                run: self.incognito_run_view(chat),
                pending: false,
                held: false,
                unread: false,
                bot: None,
                level: self.incognito_level(chat),
                incognito: true,
            };
            let pinned = |chat: &ChatSummary| {
                chat.bot.as_ref().is_some_and(|bot| bot.pin.is_some())
            };
            let at = chats
                .iter()
                .position(|c| !pinned(c) && c.updated_at <= row.updated_at)
                .unwrap_or(chats.len());
            chats.insert(at, row);
        }
    }

    /// The header of `chat`, the open one.
    pub(super) fn incognito_view(&self, chat: &IncognitoChat) -> ChatView {
        ChatView {
            id: chat.id.to_string(),
            home: chat.home.to_string(),
            title: Self::incognito_title(chat),
            model: self.turn_model(chat.model.as_ref()),
            recorded_model: chat.model.as_ref().map(|model| model.0.clone()),
            effort: self.incognito_effort(chat),
            asked_effort: None,
            model_selection_seen: None,
            model_choices: self.incognito_choices(chat),
            model_selection: None,
            run: self.incognito_run_view(chat),
            waiting_since: self.heard_at.get(&chat.id).map(|heard| {
                let woke = self.waking_since.get(&chat.home);
                *woke.unwrap_or(heard)
            }),
            model_quiet: false,
            cost: None,
            pending: false,
            held: false,
            browser: self.is_cloud(&chat.home) && chat.browses(),
            bot: None,
            level: self.incognito_level(chat),
            snapshot: None,
            incognito: Some(IncognitoView {
                text: chat.draft.text.clone(),
                images: chat.draft.images.iter().map(Image::view).collect(),
                confirm: self.incognito_confirm(chat),
            }),
        }
    }

    /// The least private level that `chat` was sent at, else its next turn's.
    fn incognito_level(
        &self,
        chat: &IncognitoChat,
    ) -> Option<PrivacyLevelView> {
        let next = || self.turn_level(&chat.home, chat.model.as_ref());
        chat.level.or_else(next).map(PrivacyLevelView::of)
    }

    /// The title `chat`'s home gave it, else one made here as a saved chat's
    /// first is.
    fn incognito_title(chat: &IncognitoChat) -> String {
        if let Some(title) = &chat.title {
            return title.clone();
        }
        let opening = chat.opening();
        opening
            .map(|(text, image)| helpers::pending_title(text, image))
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| UNTITLED.to_owned())
    }
}

/// How a turn ends whose home's last word of it this client didn't hear.
fn interrupted() -> TurnOutcome {
    TurnOutcome::Failed {
        message: INTERRUPTED.to_owned(),
    }
}

fn other(message: &str) -> ErrorView {
    ErrorView::new(ErrorKind::Other, message)
}

#[cfg(test)]
mod test;
