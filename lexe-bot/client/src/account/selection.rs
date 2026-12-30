//! Writing model choices and projecting this device's replayed answers.

use lexe_bot_core::{
    ids::{ChatId, HomeId, ModelId},
    log::{
        Body, ModelSelection, ModelTarget, Outcome, Record, RecordRef, Request,
        model::{PendingRequest, SelectionContext},
    },
};

use super::AccountState;
use crate::view::{
    ErrorKind, ErrorView, ModelSelectionOutcome, ModelSelectionView,
};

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
        let refuse = |message| ErrorView::new(ErrorKind::Other, message);
        if !self.selects_model.contains(&home) {
            return Err(refuse("This home doesn't take model choices."));
        }
        if self.turn_open(&chat)
            || self.unanswered().any(|asked| {
                asked.chat == Some(chat) && asked.request.is_turn()
            })
        {
            return Err(refuse("Wait for this chat's turn or Stop to finish."));
        }
        if self.unanswered().any(|asked| {
            asked.chat == Some(chat)
                && matches!(asked.request, Request::SelectModel { .. })
        }) {
            return Err(refuse(
                "This chat already has a model choice waiting.",
            ));
        }
        let Some(context) = self
            .model
            .selection_context(&chat)
            .filter(|_| !self.deleting(&chat))
        else {
            return Err(refuse("This chat isn't ready for a model choice."));
        };
        if self.model_selection_snapshot(&chat, context) != seen {
            return Err(refuse("The chat changed. Choose a model again."));
        }
        let intent = Some(ModelSelection {
            target: ModelTarget::Tee(model),
            selection: context.selection,
            history: context.history,
            privacy: context.privacy,
        });
        Ok(Request::SelectModel { intent })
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
            Body::Purge { seqs, .. } => {
                // Forget what a replay of the husks can no longer read.
                let erased = |seq| {
                    seqs.iter().any(|&(first, count)| {
                        (first..first + count).contains(&seq)
                    })
                };
                self.model_selections.retain(|_, choice| {
                    if choice
                        .refusal
                        .as_ref()
                        .is_some_and(|(ack, _)| erased(*ack))
                    {
                        choice.refusal = None;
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
        let ModelTarget::Tee(model) = &intent.target else {
            return None;
        };
        Some(ModelSelectionView {
            model: model.0.clone(),
            outcome,
        })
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
