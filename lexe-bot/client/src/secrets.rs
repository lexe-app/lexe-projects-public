//! The secrets a cloud home keeps for its agent to use by name, which the
//! user adds, puts to other uses and deletes in Settings: listed from the
//! log, and changed through the home's session.
//!
//! A change goes to the home once its session is open, and wakes a home
//! asleep. The value of a secret put rests in this device only until then:
//! the message that carries it is handed to the session, and nothing keeps
//! a copy. A change of uses carries no value. A change sent that has no
//! answer in [`ANSWER_WAIT`](crate::files::ANSWER_WAIT), as from a home too
//! old to know secrets, or whose session ends first, fails.

use std::collections::{BTreeMap, BTreeSet};

use lexe_bot_core::{
    ids::HomeId,
    log::{HomeKind as LogHomeKind, SecretUse, UserSecret},
    secret::{self, Refusal, SecretField},
    session::{SecretOutcome, SecretValue, ToHome},
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{
    account::AccountState,
    client::Effect,
    intent::Secret,
    view::{ErrorKind, ErrorView, HomeState},
};

// --- Views --- //

/// The secrets a cloud home keeps, and the change this device asked of
/// them.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct HomeSecretsView {
    /// Those the log shows it keeping, by name.
    pub kept: Vec<SecretView>,
    /// The change this device asked last, until dismissed.
    pub change: Option<SecretChangeView>,
    /// The home takes `set_secret_uses`, as its last status said; false
    /// until one has, and from a home too old to.
    pub sets_uses: bool,
}

/// A secret a home keeps, as the log names it: never its value.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SecretView {
    pub name: String,
    pub uses: Vec<SecretUseView>,
    /// Its sites, for the `request` and `page` uses: those a request with
    /// it may reach, and whose pages it may be typed into.
    pub sites: Vec<String>,
}

/// Where the agent may use a secret's value.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum SecretUseView {
    /// In requests to its sites, which lexe.bot makes for the agent.
    Request,
    /// In the environment of a program on the computer.
    Program,
    /// Typed into a page of its sites, which lexe.bot does for the agent.
    Page,
    /// A use this version doesn't know.
    Unknown,
}

/// A change this device asked of a home's secrets.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SecretChangeView {
    /// The secret it is to.
    pub name: String,
    /// It deletes the secret, rather than keeping it.
    pub deleting: bool,
    /// This device's check passed it, so it goes, or went, to the home, and
    /// the form that made a put no longer needs the value.
    pub accepted: bool,
    pub state: SecretChangeState,
}

/// Where a change is, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SecretChangeState {
    /// Going to the home, which wakes for it, or waiting for its answer.
    Saving,
    /// The home made it, and the log lists it.
    Done,
    /// As `why` says, for the user, about the form's `field` if one.
    Failed {
        field: Option<SecretFieldView>,
        why: String,
    },
}

/// A field of the form that adds a secret.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum SecretFieldView {
    Name,
    Value,
    Uses,
    Sites,
}

// --- State --- //

/// The change this device asked of each home's secrets.
#[derive(Default)]
pub(crate) struct SecretChanges {
    homes: BTreeMap<HomeId, Change>,
    /// The number of the last request made.
    requests: u64,
    /// The homes that take `set_secret_uses`, as their last status said,
    /// kept while their session is closed: a change of uses then waits for
    /// it, as a put does.
    sets_uses: BTreeSet<HomeId>,
}

struct Change {
    view: SecretChangeView,
    request: u64,
    /// The message, until it is sent: a put's carries the value.
    unsent: Option<ToHome>,
}

impl AccountState {
    // --- Intents --- //

    /// Asks cloud home `home` to keep secret `name` with `value`, for
    /// `uses`, with `sites`, one per line, for `request` and `page`: in the
    /// place of the change it shows, and of any secret of that name. What
    /// this device can check fails at once, and sends nothing.
    pub fn put_secret(
        &mut self,
        home: HomeId,
        name: String,
        value: Secret,
        uses: Vec<SecretUseView>,
        sites: &str,
    ) -> Result<Vec<Effect>, ErrorView> {
        self.keeps_secrets(home)?;
        let (uses, sites) = helpers::uses(uses, sites);
        let checked = secret::check(&name, value.expose(), &uses, &sites);
        if let Err(refusal) = checked {
            self.refuse_secret(home, name, refusal);
            return Ok(Vec::new());
        }

        let request = self.secret_changes.next_request();
        let value = SecretValue::new(value.expose().to_owned());
        let message = ToHome::PutSecret {
            request,
            name: name.clone(),
            value,
            uses,
            sites,
        };
        Ok(self.change_secret(home, name, false, request, message))
    }

    /// Asks cloud home `home` to use secret `name` for `uses`, with `sites`
    /// as `put_secret` takes them, keeping its value: checked, sent and
    /// shown as a put is.
    pub fn set_secret_uses(
        &mut self,
        home: HomeId,
        name: String,
        uses: Vec<SecretUseView>,
        sites: &str,
    ) -> Result<Vec<Effect>, ErrorView> {
        self.keeps_secrets(home)?;
        let (uses, sites) = helpers::uses(uses, sites);
        if let Err(refusal) = secret::check_uses(&uses, &sites) {
            self.refuse_secret(home, name, refusal);
            return Ok(Vec::new());
        }

        let request = self.secret_changes.next_request();
        let message = ToHome::SetSecretUses {
            request,
            name: name.clone(),
            uses,
            sites,
        };
        Ok(self.change_secret(home, name, false, request, message))
    }

    /// Asks cloud home `home` to delete secret `name`, as `put_secret` asks
    /// to keep one.
    pub fn delete_secret(
        &mut self,
        home: HomeId,
        name: String,
    ) -> Result<Vec<Effect>, ErrorView> {
        self.keeps_secrets(home)?;
        let request = self.secret_changes.next_request();
        let message = ToHome::DeleteSecret {
            request,
            name: name.clone(),
        };
        Ok(self.change_secret(home, name, true, request, message))
    }

    /// Forgets the change that `home` shows, which, if it is still to be
    /// sent, is then never sent.
    pub fn dismiss_secret_change(&mut self, home: HomeId) {
        self.secret_changes.homes.remove(&home);
    }

    /// Refuses `home` unless it is a cloud home, which alone keeps secrets.
    fn keeps_secrets(&self, home: HomeId) -> Result<(), ErrorView> {
        let found = self.home(&home);
        match found.is_some_and(|found| *found.home_kind == LogHomeKind::Cloud)
        {
            true => Ok(()),
            false => Err(ErrorView::new(
                ErrorKind::Other,
                "Only the cloud home keeps secrets",
            )),
        }
    }

    /// Makes the change that `home` shows to secret `name` one that this
    /// device's check refused, as `refusal` says, which sends nothing.
    fn refuse_secret(&mut self, home: HomeId, name: String, refusal: Refusal) {
        let view = SecretChangeView {
            name,
            deleting: false,
            accepted: false,
            state: helpers::refused(refusal),
        };
        let change = Change {
            view,
            request: 0,
            unsent: None,
        };
        self.secret_changes.homes.insert(home, change);
    }

    /// Makes `message`, numbered `request`, the change that `home` shows to
    /// secret `name`, and sends it: at once if `home`'s session is open,
    /// with a deadline for its answer, and otherwise once it opens, `home`
    /// woken for it.
    fn change_secret(
        &mut self,
        home: HomeId,
        name: String,
        deleting: bool,
        request: u64,
        message: ToHome,
    ) -> Vec<Effect> {
        let view = SecretChangeView {
            name,
            deleting,
            accepted: true,
            state: SecretChangeState::Saving,
        };
        let unsent = Some(message);
        let change = Change {
            view,
            request,
            unsent,
        };
        self.secret_changes.homes.insert(home, change);

        let mut effects = Vec::new();
        let online = matches!(
            self.home_states.get(&home),
            Some(HomeState::Online { .. })
        );
        if online && let Some((request, message)) = self.secret_to_send(home) {
            effects.push(Effect::Session { home, message });
            effects.push(Effect::SecretDeadline { home, request });
        }
        effects.push(Effect::Ready { home, make: true });
        effects
    }

    // --- Session messages --- //

    /// The change of `home`'s secrets still to be sent, with its number,
    /// for a session that opens to send: this device keeps none of it.
    pub fn secret_to_send(&mut self, home: HomeId) -> Option<(u64, ToHome)> {
        let change = self.secret_changes.homes.get_mut(&home)?;
        let message = change.unsent.take()?;
        Some((change.request, message))
    }

    /// `home` answered change `request` with `outcome`, which shows if it
    /// is the change `home` shows.
    pub fn secret_changed(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: SecretOutcome,
    ) {
        let Some(change) = self.secret_awaited(home, request) else {
            return;
        };
        change.view.state = match outcome {
            SecretOutcome::Done => SecretChangeState::Done,
            SecretOutcome::Refused(refusal) => helpers::refused(refusal),
            SecretOutcome::Unknown => helpers::failed(
                "The home answered in a way this version doesn't know. \
                 Check the list.",
            ),
        };
    }

    /// Fails change `request` of `home`'s if it is still unanswered.
    pub fn secret_unanswered(&mut self, home: HomeId, request: u64) {
        if let Some(change) = self.secret_awaited(home, request) {
            change.view.state = helpers::failed(
                "The home didn't answer. Check the list, and try again.",
            );
        }
    }

    /// `home`'s status said whether it takes `set_secret_uses`.
    pub fn secrets_status(&mut self, home: HomeId, sets_uses: bool) {
        match sets_uses {
            true => self.secret_changes.sets_uses.insert(home),
            false => self.secret_changes.sets_uses.remove(&home),
        };
    }

    /// `home`'s session ended: the change sent to it fails, as its answer
    /// can no longer come, while one still to be sent waits for the next.
    pub fn secrets_session_ended(&mut self, home: HomeId) {
        let Some(change) = self.secret_changes.homes.get_mut(&home) else {
            return;
        };
        if change.unsent.is_none()
            && change.view.state == SecretChangeState::Saving
        {
            change.view.state = helpers::failed(
                "The connection to the home broke before it answered. Check \
                 the list, and try again.",
            );
        }
    }

    /// The change of `home`'s that is sent as `request`, while it waits for
    /// its answer.
    fn secret_awaited(
        &mut self,
        home: HomeId,
        request: u64,
    ) -> Option<&mut Change> {
        let change = self.secret_changes.homes.get_mut(&home)?;
        let awaited = change.request == request
            && change.unsent.is_none()
            && change.view.state == SecretChangeState::Saving;
        awaited.then_some(change)
    }

    // --- Views --- //

    /// The secrets `home` keeps, and the change this device asked of them.
    pub fn home_secrets_view(&self, home: HomeId) -> HomeSecretsView {
        let kept = self.model.secrets(&home).map(helpers::secret_view);
        let change = self.secret_changes.homes.get(&home);
        HomeSecretsView {
            kept: kept.collect(),
            change: change.map(|change| change.view.clone()),
            sets_uses: self.secret_changes.sets_uses.contains(&home),
        }
    }
}

impl SecretChanges {
    fn next_request(&mut self) -> u64 {
        self.requests += 1;
        self.requests
    }
}

mod helpers {
    use super::*;

    /// `uses` as the session carries them, and the sites that `sites`
    /// gives, one per line, if one of them is on sites; else none.
    pub(super) fn uses(
        uses: Vec<SecretUseView>,
        sites: &str,
    ) -> (Vec<SecretUse>, Vec<String>) {
        let uses = uses.into_iter().map(wire_use).collect::<Vec<_>>();
        let sites = match uses.iter().any(|used| used.has_sites()) {
            true => self::sites(sites),
            false => Vec::new(),
        };
        (uses, sites)
    }

    /// The sites that `text` gives one per line, in lowercase, as a
    /// domain name is the same in any case; blank lines left out.
    fn sites(text: &str) -> Vec<String> {
        let lines = text.lines().map(str::trim);
        lines
            .filter(|line| !line.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    pub(super) fn refused(refusal: Refusal) -> SecretChangeState {
        let field = refusal.field.and_then(|field| match field {
            SecretField::Name => Some(SecretFieldView::Name),
            SecretField::Value => Some(SecretFieldView::Value),
            SecretField::Uses => Some(SecretFieldView::Uses),
            SecretField::Sites => Some(SecretFieldView::Sites),
            SecretField::Unknown => None,
        });
        SecretChangeState::Failed {
            field,
            why: refusal.why,
        }
    }

    pub(super) fn failed(why: &str) -> SecretChangeState {
        SecretChangeState::Failed {
            field: None,
            why: why.to_owned(),
        }
    }

    pub(super) fn secret_view(secret: &UserSecret) -> SecretView {
        let uses = secret.uses.iter().map(|used| match used {
            SecretUse::Request => SecretUseView::Request,
            SecretUse::Program => SecretUseView::Program,
            SecretUse::Page => SecretUseView::Page,
            SecretUse::Unknown => SecretUseView::Unknown,
        });
        SecretView {
            name: secret.name.clone(),
            uses: uses.collect(),
            sites: secret.sites.clone(),
        }
    }

    fn wire_use(used: SecretUseView) -> SecretUse {
        match used {
            SecretUseView::Request => SecretUse::Request,
            SecretUseView::Program => SecretUse::Program,
            SecretUseView::Page => SecretUse::Page,
            SecretUseView::Unknown => SecretUse::Unknown,
        }
    }
}
