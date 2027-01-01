//! Writing model choices and projecting this device's replayed answers.

use std::collections::BTreeSet;

use lexe_bot_core::{
    enclave::EnclaveCheck,
    ids::{ChatId, HomeId, ModelId},
    log::{
        Body, HomeKind, ModelSelection, ModelTarget, Outcome, Privacy,
        PrivacyChange, PrivacyRevision, Record, RecordRef, Request,
        model::{Chat, PendingRequest, SelectionContext},
    },
};

use super::{AccountState, CONFIRM_NON_TEE_SWITCH, TEE_ONLY_ROUTE_REFUSAL};
use crate::{
    intent::ModelChoiceWarning,
    keys::Keys,
    view::{
        ErrorKind, ErrorView, ModelChoiceOption, ModelSelectionOutcome,
        ModelSelectionTarget, ModelSelectionView, PrivacyLevelView,
        PrivacyRestrictionsView, SyncState,
    },
};

const CHANGED: &str = "The chat changed. Choose a model again.";

/// The most recent model choice from this device accepted by the log.
pub(super) struct LoggedSelection {
    /// The signed request's writer and count.
    re: RecordRef,
    /// The request's sequence number, for purges.
    seq: u64,
    /// The target and revisions the device wrote.
    intent: ModelSelection,
    /// A refusal while the choice still named the current revisions.
    refusal: Option<(u64, String)>,
    /// The chat revision proved by the accepted pair.
    confirmed: Option<RecordRef>,
}

impl AccountState {
    /// The opaque revisions for the model choice shown in the chat header.
    pub(super) fn model_selection_seen(
        &self,
        chat: &ChatId,
        home: &HomeId,
    ) -> Option<String> {
        if !self.selects_model.contains(home) || self.deleting(chat) {
            return None;
        }
        let context = self.model.selection_context(chat)?;
        Some(self.model_selection_snapshot(chat, context))
    }

    /// Includes the chat and epoch so the same snapshot cannot be used
    /// in another chat or after an account reset.
    fn model_selection_snapshot(
        &self,
        chat: &ChatId,
        context: SelectionContext,
    ) -> String {
        serde_json::to_string(&(
            self.model.epoch(),
            chat,
            context.selection,
            context.history,
            context.privacy,
        ))
        .expect("Model choice references serialize")
    }

    /// Prepares the exact TEE choice for the usual signed outbox write.
    /// The caller holds the account state lock through that write.
    pub(crate) fn select_model(
        &self,
        chat: ChatId,
        home: HomeId,
        model: ModelId,
        seen: &str,
    ) -> Result<Request, ErrorView> {
        let context = self.choice_context(&chat, &home)?;
        if self.model_selection_snapshot(&chat, context) != seen {
            return Err(refuse(CHANGED));
        }
        Ok(selection_request(ModelTarget::Tee(model), context))
    }

    /// Rechecks the exact model and the warning shown before numbering a
    /// choice.
    pub(crate) fn choose_model(
        &self,
        chat: &Chat,
        model: ModelId,
        seen: &str,
        warning: ModelChoiceWarning,
    ) -> Result<(Request, bool), ErrorView> {
        let context = self.choice_context(&chat.id, &chat.home)?;
        let route = self.model_choice_route(&chat.home);
        let privacy = self.privacy_restrictions();
        let snapshot = self.model_selection_snapshot(&chat.id, context);
        let option = self.model_choice_option(
            &chat.home,
            &model.0,
            Ok(&snapshot),
            route,
            &privacy,
        );
        if let Some(why) = option.unavailable {
            return Err(refuse(&why));
        }
        if option.seen.as_deref() != Some(seen) {
            return Err(refuse(CHANGED));
        }
        let (target, suppress) = match (option.level, option.warns, warning) {
            (Some(PrivacyLevelView::Tee), _, _) =>
                (ModelTarget::Tee(model), false),
            (_, false, _) => (ModelTarget::ZdrWarningOff(model), false),
            (_, true, ModelChoiceWarning::None) =>
                return Err(refuse(CONFIRM_NON_TEE_SWITCH)),
            (_, true, warning) => (
                ModelTarget::ZdrConfirmed(model),
                warning == ModelChoiceWarning::ConfirmedAndSuppress,
            ),
        };
        Ok((selection_request(target, context), suppress))
    }

    fn choice_context(
        &self,
        chat: &ChatId,
        home: &HomeId,
    ) -> Result<SelectionContext, ErrorView> {
        if !self.selects_model.contains(home) {
            return Err(refuse("This home doesn't take model choices."));
        }
        self.refuse_unpaired(home)?;
        self.refuse_halted(home)?;
        if self.turn_open(chat)
            || self.unanswered().any(|asked| {
                asked.chat == Some(*chat) && asked.request.is_turn()
            })
        {
            return Err(refuse("Wait for this chat's turn or Stop to finish."));
        }
        if self.unanswered().any(|asked| {
            asked.chat == Some(*chat)
                && matches!(asked.request, Request::SelectModel { .. })
        }) {
            return Err(refuse(
                "This chat already has a model choice waiting.",
            ));
        }
        self.model
            .selection_context(chat)
            .filter(|_| !self.deleting(chat))
            .ok_or_else(|| refuse("This chat isn't ready for a model choice."))
    }

    pub(super) fn model_choices(&self, chat: &Chat) -> Vec<ModelChoiceOption> {
        if !self.selects_model.contains(&chat.home) {
            return Vec::new();
        }
        let snapshot = self
            .choice_context(&chat.id, &chat.home)
            .map(|context| self.model_selection_snapshot(&chat.id, context));
        let snapshot = snapshot.as_deref().map_err(|e| e.message.as_str());
        self.choice_options(&chat.home, snapshot)
    }

    /// Each listed model as a choice for a chat on `home`, whose revisions
    /// are `snapshot`, or which takes no choice now for the reason given.
    pub(super) fn choice_options(
        &self,
        home: &HomeId,
        snapshot: Result<&str, &str>,
    ) -> Vec<ModelChoiceOption> {
        let route = self.model_choice_route(home);
        let privacy = self.privacy_restrictions();
        let mut listed = BTreeSet::new();
        self.models
            .iter()
            .filter(|model| listed.insert(model.id.as_str()))
            .map(|model| {
                self.model_choice_option(
                    home, &model.id, snapshot, route, &privacy,
                )
            })
            .collect()
    }

    fn model_choice_route(&self, home: &HomeId) -> Option<PrivacyLevelView> {
        match self.models_check(home) {
            Some(EnclaveCheck::Direct) => Some(PrivacyLevelView::Unchecked),
            Some(
                EnclaveCheck::Verified(_)
                | EnclaveCheck::Checking
                | EnclaveCheck::Failed,
            ) => Some(PrivacyLevelView::Tee),
            Some(EnclaveCheck::Unknown) | None => None,
        }
    }

    fn model_choice_option(
        &self,
        home: &HomeId,
        model: &str,
        snapshot: Result<&str, &str>,
        route: Option<PrivacyLevelView>,
        privacy: &PrivacyRestrictionsView,
    ) -> ModelChoiceOption {
        use PrivacyLevelView::{Tee, Unchecked, Zdr};

        let mut listings = self.models.iter().filter(|m| m.id == model);
        let listed = listings
            .next()
            .filter(|_| listings.next().is_none())
            .map(|m| m.level);
        let level = match (route, listed) {
            (Some(Tee), Some(Tee)) => Some(Tee),
            (Some(Unchecked), _) => Some(Unchecked),
            _ => None,
        };
        let available = || {
            let snapshot = snapshot?;
            if model.is_empty()
                || model.contains(char::is_whitespace)
                || self.free_tier_model().is_some_and(|free| free.0 != model)
            {
                return Err("That model isn't available on this home.");
            }
            let Some(listed) = listed else {
                return Err("That model isn't available on this home.");
            };
            match (route, listed) {
                (Some(Tee), Tee) => (),
                (Some(Unchecked), Zdr)
                    if self.home(home).is_some_and(|home| {
                        *home.home_kind == HomeKind::Machine
                    }) && self.enforces_tee_only.contains(home) =>
                    if privacy.tee_only {
                        return Err(TEE_ONLY_ROUTE_REFUSAL);
                    },
                (None, _) =>
                    return Err(
                        "This home hasn't reported how it reaches its models.",
                    ),
                (Some(Tee), _) =>
                    return Err("Choose a model that runs in an enclave."),
                _ =>
                    return Err(
                        "This home can't switch to that model outside a TEE.",
                    ),
            }
            let warns = level != Some(Tee) && privacy.warn_on_switch;
            let snapshot = serde_json::to_string(&(
                self.device.writer,
                snapshot,
                home,
                model,
                listed,
                level,
                privacy,
            ))
            .expect("Model choice snapshot serializes");
            Ok((snapshot, warns))
        };
        let (seen, warns, unavailable) = match available() {
            Ok((seen, warns)) => (Some(seen), warns, None),
            Err(why) => (None, false, Some(why.to_owned())),
        };
        ModelChoiceOption {
            model: model.to_owned(),
            level,
            warns,
            seen,
            unavailable,
        }
    }

    /// A turn carries no choice reference. Check this device's choice
    /// under the same lock that numbers the turn.
    pub(crate) fn check_model_choice(
        &self,
        chat: &ChatId,
    ) -> Result<(), ErrorView> {
        if self.model_selection(chat).is_some_and(|choice| {
            choice.outcome == ModelSelectionOutcome::Pending
        }) {
            return Err(ErrorView::new(
                ErrorKind::Other,
                "Wait for the model to finish switching.",
            ));
        }
        Ok(())
    }

    /// Observes only accepted log records, including on replay from disk.
    pub(super) fn note_model_selection(
        &mut self,
        seq: u64,
        record: &Record,
        answered: Option<&PendingRequest>,
    ) {
        match &record.body {
            Body::Request {
                chat: Some(chat),
                request: Request::SelectModel { intent },
                ..
            } if record.writer == self.device.writer => {
                if let Some(intent) = intent {
                    self.model_selections.insert(
                        *chat,
                        LoggedSelection {
                            re: record.as_ref(),
                            seq,
                            intent: intent.clone(),
                            refusal: None,
                            confirmed: None,
                        },
                    );
                } else {
                    self.model_selections.remove(chat);
                }
            }
            Body::Ack {
                outcome: Outcome::Failed { message },
                ..
            } if !message.is_empty() => {
                if let Some(answered) = answered
                    && let Some(chat) = answered.chat
                    && let Some(choice) = self.model_selections.get_mut(&chat)
                    && choice.re == answered.re
                    && self.model.selection_context(&chat)
                        == Some(context_of(&choice.intent))
                {
                    choice.refusal = Some((seq, message.clone()));
                }
            }
            Body::Ack {
                outcome: Outcome::Done,
                ..
            } => {
                if let Some(chat) = answered.and_then(|a| a.chat)
                    && let Some(revision) = self.confirmed_choice(&chat)
                    && let Some(choice) = self.model_selections.get_mut(&chat)
                {
                    choice.confirmed = Some(revision);
                }
            }
            Body::Privacy(Privacy::V1 {
                after,
                change: PrivacyChange::WarnOnSwitch(false),
            }) if record.writer == self.device.writer
                && self.model.privacy().revision
                    == Some(PrivacyRevision {
                        seq,
                        record: record.as_ref(),
                    }) =>
            {
                // The edit can also come from Settings. Both use the same
                // record, and replay hides the completed switch in either case.
                self.model_selections.retain(|chat, choice| {
                    matches!(choice.intent.target, ModelTarget::Tee(_))
                        || choice.intent.privacy != *after
                        || !self.model.selection_context(chat).is_some_and(
                            |context| {
                                choice.confirmed == Some(context.selection)
                                    && choice.intent.history == context.history
                            },
                        )
                });
            }
            Body::Purge { seqs, .. } => {
                // Forget what a replay of the husks can no longer read.
                let erased = |seq| {
                    seqs.iter().any(|&(first, count)| {
                        (first..first + count).contains(&seq)
                    })
                };
                self.model_selections.retain(|chat, choice| {
                    if choice
                        .refusal
                        .as_ref()
                        .is_some_and(|(ack, _)| erased(*ack))
                    {
                        choice.refusal = None;
                    }
                    if let Some(confirmed) = choice.confirmed
                        && self
                            .model
                            .selection_result(chat, &confirmed)
                            .is_none()
                    {
                        choice.confirmed = None;
                    }
                    !erased(choice.seq)
                });
            }
            _ => {}
        }
    }

    /// Shows the newest choice in the outbox, otherwise the one replayed
    /// from the log. Only the reducer's exact result can show Done.
    pub(super) fn model_selection(
        &self,
        chat: &ChatId,
    ) -> Option<ModelSelectionView> {
        let context = self.model.selection_context(chat);
        let outbox =
            self.outbox
                .iter()
                .rev()
                .find_map(|mine| match &mine.record.body {
                    Body::Request {
                        chat: Some(id),
                        request: Request::SelectModel { intent },
                        ..
                    } if id == chat => intent.as_ref(),
                    _ => None,
                });
        let (intent, outcome) = if let Some(intent) = outbox {
            let outcome = if context == Some(context_of(intent)) {
                ModelSelectionOutcome::Pending
            } else {
                ModelSelectionOutcome::Changed
            };
            (intent, outcome)
        } else {
            let choice = self.model_selections.get(chat)?;
            let result = context.and_then(|context| {
                self.model.selection_result(chat, &context.selection)
            });
            let outcome = if result == Some((choice.re, &choice.intent)) {
                ModelSelectionOutcome::Done
            } else if let Some((_, message)) = &choice.refusal {
                ModelSelectionOutcome::Refused {
                    message: message.clone(),
                }
            } else if self.model.selection_waiting(&choice.re) {
                ModelSelectionOutcome::Pending
            } else {
                ModelSelectionOutcome::Changed
            };
            (&choice.intent, outcome)
        };
        let target = match &intent.target {
            ModelTarget::Tee(_) => ModelSelectionTarget::Tee,
            ModelTarget::ZdrConfirmed(_) => ModelSelectionTarget::ZdrConfirmed,
            ModelTarget::ZdrWarningOff(_) =>
                ModelSelectionTarget::ZdrWarningOff,
        };
        Some(ModelSelectionView {
            model: intent.target.model().0.clone(),
            target,
            outcome,
        })
    }

    fn confirmed_choice(&self, chat: &ChatId) -> Option<RecordRef> {
        let choice = self.model_selections.get(chat)?;
        let revision = self.model.selection_context(chat)?.selection;
        (self.model.selection_result(chat, &revision)
            == Some((choice.re, &choice.intent)))
        .then_some(revision)
    }

    /// Queues the preference only once the exact switch is confirmed.
    pub(crate) fn complete_model_warning(
        &mut self,
        now: u64,
        keys: &Keys,
    ) -> Option<Record> {
        if self.suppress_model_warnings.is_empty()
            || matches!(self.sync, SyncState::Refused { .. })
        {
            return None;
        }
        let mut suppress = false;
        let mut held = std::mem::take(&mut self.suppress_model_warnings);
        held.retain(|chat, re| {
            let choice = self.model_selections.get(chat);
            if choice.is_some_and(|choice| choice.re == *re)
                && self.confirmed_choice(chat).is_some()
                && !self.deleting(chat)
            {
                suppress = true;
                return false;
            }
            self.model_choice_waiting(chat, re)
        });
        self.suppress_model_warnings = held;
        let prefs = self.model.privacy();
        if !suppress
            || !prefs.warn_on_switch
            || self.queued_privacy().next().is_some()
        {
            return None;
        }
        let after = prefs.revision;
        let change = PrivacyChange::WarnOnSwitch(false);
        self.write(now, Body::Privacy(Privacy::V1 { after, change }), keys)
            .ok()
    }

    fn model_choice_waiting(&self, chat: &ChatId, re: &RecordRef) -> bool {
        self.model.selection_waiting(re)
            || self.outbox.iter().any(|mine| {
                if mine.record.as_ref() != *re {
                    return false;
                }
                let Body::Request {
                    request:
                        Request::SelectModel {
                            intent: Some(intent),
                        },
                    ..
                } = &mine.record.body
                else {
                    return false;
                };
                self.model.selection_context(chat) == Some(context_of(intent))
            })
    }
}

fn refuse(message: &str) -> ErrorView {
    ErrorView::new(ErrorKind::Other, message)
}

fn selection_request(
    target: ModelTarget,
    context: SelectionContext,
) -> Request {
    Request::SelectModel {
        intent: Some(ModelSelection {
            target,
            selection: context.selection,
            history: context.history,
            privacy: context.privacy,
        }),
    }
}

/// The revisions the choice named, before the home wrote any answer.
fn context_of(intent: &ModelSelection) -> SelectionContext {
    SelectionContext {
        selection: intent.selection,
        history: intent.history,
        privacy: intent.privacy,
    }
}
