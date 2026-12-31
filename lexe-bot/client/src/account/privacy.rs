//! Device privacy edits and their projection after the log folds them.

use lexe_bot_core::{
    ids::{ModelId, WriterId},
    log::{Body, ModelChoice, Privacy, PrivacyChange, PrivacyRevision, Record},
};

use super::AccountState;
use crate::{
    intent::PrivacyChangeView,
    keys::Keys,
    view::{
        ErrorKind, ErrorView, ModelChoiceView, PrivacyEditOutcome,
        PrivacyEditView, PrivacyRestrictionsView, PrivacyValuesView,
        PrivacyView,
    },
};

impl AccountState {
    pub(super) fn privacy_view(&self) -> Option<PrivacyView> {
        let epoch = self.model.epoch()?;
        let preferences = self.model.privacy();
        let settings = self.model.settings();
        let locked_model = settings
            .and_then(|settings| settings.model.as_ref())
            .map(|model| model.0.clone());
        let seen = serde_json::to_string(&(
            self.device.writer,
            epoch,
            preferences.revision,
        ))
        .expect("Privacy references serialize");
        let (asked, latest) = self.asked_privacy();
        let non_tee_memory_allowed = self.model.non_tee_memory_allowed();
        let in_force = self.restrictions_for(&asked);
        let last_edit = latest
            .map(|change| PrivacyEditView {
                change: change.into(),
                outcome: PrivacyEditOutcome::Pending,
            })
            .or_else(|| self.last_privacy_edit.clone());
        Some(PrivacyView {
            tee_only: preferences.tee_only,
            non_tee_memory: preferences.non_tee_memory,
            warn_on_switch: preferences.warn_on_switch,
            unlocked_model: (&preferences.unlocked_model).into(),
            locked_model,
            locked_model_fixed: settings.is_some_and(|s| s.model_fixed),
            non_tee_memory_allowed,
            asked,
            in_force,
            seen,
            last_edit,
        })
    }

    /// Account restrictions including edits this device has queued.
    pub(super) fn privacy_restrictions(&self) -> PrivacyRestrictionsView {
        self.restrictions_for(&self.asked_privacy().0)
    }

    fn asked_privacy(&self) -> (PrivacyValuesView, Option<&PrivacyChange>) {
        let prefs = self.model.privacy();
        let mut asked = PrivacyValuesView {
            tee_only: prefs.tee_only,
            non_tee_memory: prefs.non_tee_memory,
            warn_on_switch: prefs.warn_on_switch,
            unlocked_model: (&prefs.unlocked_model).into(),
        };
        let mut latest = None;
        for change in self.queued_privacy() {
            match change {
                PrivacyChange::TeeOnly(value) => asked.tee_only = *value,
                PrivacyChange::WarnOnSwitch(value) =>
                    asked.warn_on_switch = *value,
                PrivacyChange::NonTeeMemory(value) =>
                    asked.non_tee_memory = *value,
                PrivacyChange::UnlockedModel(value) =>
                    asked.unlocked_model = value.into(),
            }
            latest = Some(change);
        }
        (asked, latest)
    }

    fn restrictions_for(
        &self,
        asked: &PrivacyValuesView,
    ) -> PrivacyRestrictionsView {
        let prefs = self.model.privacy();
        PrivacyRestrictionsView {
            tee_only: prefs.tee_only || asked.tee_only,
            warn_on_switch: prefs.warn_on_switch || asked.warn_on_switch,
            non_tee_memory_allowed: self.model.non_tee_memory_allowed()
                && !asked.tee_only
                && asked.non_tee_memory,
        }
    }

    pub(crate) fn set_privacy(
        &mut self,
        at: u64,
        seen: &str,
        change: PrivacyChangeView,
        keys: &Keys,
    ) -> Result<Record, ErrorView> {
        let changed = || {
            ErrorView::new(
                ErrorKind::Other,
                "Privacy settings changed. Review them and try again.",
            )
        };
        let (writer, epoch, after) =
            serde_json::from_str::<(WriterId, u32, Option<PrivacyRevision>)>(
                seen,
            )
            .map_err(|_| changed())?;
        if writer != self.device.writer || Some(epoch) != self.model.epoch() {
            return Err(changed());
        }
        let change = PrivacyChange::from(change);
        let restricts = matches!(
            change,
            PrivacyChange::TeeOnly(true)
                | PrivacyChange::NonTeeMemory(false)
                | PrivacyChange::WarnOnSwitch(true)
        );
        if !restricts {
            if self.queued_privacy().next().is_some() {
                return Err(ErrorView::new(
                    ErrorKind::Other,
                    "Wait for the last privacy change to finish.",
                ));
            }
            if after != self.model.privacy().revision {
                return Err(changed());
            }
        }
        self.write(at, Body::Privacy(Privacy::V1 { after, change }), keys)
    }

    pub(super) fn queued_privacy(
        &self,
    ) -> impl Iterator<Item = &PrivacyChange> {
        self.outbox
            .iter()
            .filter_map(|mine| match &mine.record.body {
                Body::Privacy(Privacy::V1 { change, .. }) => Some(change),
                _ => None,
            })
    }

    /// Reads the result immediately after each edit folds, so a later
    /// record in the same batch cannot hide a successful edit.
    pub(super) fn note_privacy_edit(&mut self, seq: u64, record: &Record) {
        if record.writer != self.device.writer {
            return;
        }
        let Body::Privacy(edit) = &record.body else {
            return;
        };
        let Privacy::V1 { change, .. } = edit else {
            self.last_privacy_edit = None;
            return;
        };
        let revision = PrivacyRevision {
            seq,
            record: record.as_ref(),
        };
        let outcome = if self.model.privacy().revision == Some(revision) {
            PrivacyEditOutcome::Done
        } else {
            PrivacyEditOutcome::Changed
        };
        self.last_privacy_edit = Some(PrivacyEditView {
            change: change.into(),
            outcome,
        });
    }
}

impl From<PrivacyChangeView> for PrivacyChange {
    fn from(change: PrivacyChangeView) -> Self {
        match change {
            PrivacyChangeView::TeeOnly { value } => Self::TeeOnly(value),
            PrivacyChangeView::NonTeeMemory { value } =>
                Self::NonTeeMemory(value),
            PrivacyChangeView::WarnOnSwitch { value } =>
                Self::WarnOnSwitch(value),
            PrivacyChangeView::UnlockedModel { value } => {
                let choice = match value {
                    ModelChoiceView::Unset => ModelChoice::Unset,
                    ModelChoiceView::LastUsed { model } =>
                        ModelChoice::LastUsed(ModelId(model)),
                    ModelChoiceView::Fixed { model } =>
                        ModelChoice::Fixed(ModelId(model)),
                };
                Self::UnlockedModel(choice)
            }
        }
    }
}

impl From<&PrivacyChange> for PrivacyChangeView {
    fn from(change: &PrivacyChange) -> Self {
        match change {
            PrivacyChange::TeeOnly(value) => Self::TeeOnly { value: *value },
            PrivacyChange::NonTeeMemory(value) =>
                Self::NonTeeMemory { value: *value },
            PrivacyChange::WarnOnSwitch(value) =>
                Self::WarnOnSwitch { value: *value },
            PrivacyChange::UnlockedModel(choice) => Self::UnlockedModel {
                value: choice.into(),
            },
        }
    }
}

impl From<&ModelChoice> for ModelChoiceView {
    fn from(choice: &ModelChoice) -> Self {
        match choice {
            ModelChoice::Unset => Self::Unset,
            ModelChoice::LastUsed(model) => Self::LastUsed {
                model: model.0.clone(),
            },
            ModelChoice::Fixed(model) => Self::Fixed {
                model: model.0.clone(),
            },
        }
    }
}
