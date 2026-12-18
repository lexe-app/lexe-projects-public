//! The user's secrets that the home keeps in its vault (SPEC section 14):
//! kept, given other uses and deleted as a client asks, and read by name
//! for the agent's tools. A secret's record follows its entry, as a
//! connection's does, and the log decides which exist: a tool uses one only
//! while the log shows it kept, with the uses and sites the log shows.

use async_trait::async_trait;
use lexe_bot_core::{
    ids::HomeId,
    log::{Body, SecretUse, UserSecret},
    secret::{self, Refusal, SecretField},
    session::{SecretOutcome, SecretValue},
    vault::{SecretEntry, Vault, VaultEntry},
};

use super::{ConnectionSource, Connections, VaultState, WriteError};
use crate::user_secrets::{Kept, SecretSource};

impl Connections {
    /// Why a secret is neither kept nor used before [`Self::start`] ends.
    const SECRETS_STARTING: &str =
        "Cloud is still loading your secrets, so try again soon";

    /// Keeps secret `name`, of `value`, for `uses`, with `sites`, as a client
    /// asks, in place of any of that name: writes the vault, then the record.
    /// Waits for the vault's first read.
    pub(crate) async fn put_secret(
        &self,
        name: String,
        value: SecretValue,
        uses: Vec<SecretUse>,
        sites: Vec<String>,
    ) -> SecretOutcome {
        let checked = secret::check(&name, value.expose(), &uses, &sites);
        if let Err(refusal) = checked {
            return SecretOutcome::Refused(refusal);
        }
        self.until_started().await;
        let mut held = self.vault.lock().await;
        let VaultState::Open { vault, .. } = &*held else {
            return refused(Self::unopened(&held));
        };
        let replaces = vault.secrets().any(|entry| entry.name == name);
        if !replaces && vault.secrets().count() >= secret::MAX_SECRETS {
            let max = secret::MAX_SECRETS;
            return refused(format!(
                "Cloud keeps at most {max} secrets, so delete a secret first"
            ));
        }

        // Scrubbed before anything may carry it.
        self.secrets.add_user(value.expose());
        self.keep(&mut held, name, value, uses, sites).await
    }

    /// Uses secret `name` for `uses`, with `sites`, as a client asks,
    /// keeping its value: writes the vault, then the record, as a put does.
    /// Refuses a name the log doesn't show kept, or whose value the vault
    /// doesn't hold. Waits for the vault's first read.
    pub(crate) async fn set_secret_uses(
        &self,
        name: String,
        uses: Vec<SecretUse>,
        sites: Vec<String>,
    ) -> SecretOutcome {
        let checked = secret::check_name(&name)
            .map_err(|why| Refusal::of(SecretField::Name, why))
            .and_then(|()| secret::check_uses(&uses, &sites));
        if let Err(refusal) = checked {
            return SecretOutcome::Refused(refusal);
        }
        self.until_started().await;
        let mut held = self.vault.lock().await;
        let VaultState::Open { vault, .. } = &*held else {
            return refused(Self::unopened(&held));
        };
        let recorded = self.log.read(|model| {
            model
                .secret(&self.home, &name)
                .is_some_and(|s| !s.is_deleted())
        });
        let entry = vault.secrets().find(|entry| entry.name == name);
        let Some(entry) = entry.filter(|_| recorded) else {
            let why = format!("No secret is named {name}");
            return SecretOutcome::Refused(Refusal::of(SecretField::Name, why));
        };

        let value = SecretValue::new(entry.value.clone());
        self.keep(&mut held, name, value, uses, sites).await
    }

    /// Keeps secret `name`, of `value`, for `uses`, with `sites`, in the
    /// open vault `held`, in place of any entry of that name, whose fields
    /// this version doesn't know it keeps; then writes its record.
    async fn keep(
        &self,
        held: &mut VaultState,
        name: String,
        value: SecretValue,
        uses: Vec<SecretUse>,
        sites: Vec<String>,
    ) -> SecretOutcome {
        let keep = |vault: &mut Vault| {
            let rest = vault
                .secrets()
                .find(|entry| entry.name == name)
                .map(|entry| entry.rest.clone())
                .unwrap_or_default();
            drop_secret(vault, &name);
            vault.entries.push(VaultEntry::Secret(SecretEntry {
                name: name.clone(),
                value: value.expose().to_owned(),
                uses: uses.iter().map(|used| (*used).into()).collect(),
                sites: sites.clone(),
                rest,
            }));
        };
        match self.write(held, keep).await {
            Ok(()) => (),
            Err(WriteError::TooLong(_)) =>
                return refused(
                    "Cloud has no room for this secret, so delete a secret, \
                     or save a shorter secret",
                ),
            Err(e) => {
                tracing::warn!("Failed to keep a secret: {e}");
                return refused(e.to_string());
            }
        }

        let secret = UserSecret {
            home: self.home,
            name,
            uses,
            sites,
        };
        if let Err(e) = self.log.append(vec![Body::Secret(secret)]).await {
            return refused(format!("Saving the secret failed: {e}"));
        }
        SecretOutcome::Done
    }

    /// Deletes secret `name`, as a client asks: drops its entry if the vault
    /// opened, then writes it deleted. Waits for the vault's first read.
    pub(crate) async fn delete_secret(&self, name: String) -> SecretOutcome {
        self.until_started().await;
        let mut held = self.vault.lock().await;
        let recorded = self.log.read(|model| {
            model
                .secret(&self.home, &name)
                .is_some_and(|s| !s.is_deleted())
        });
        let entry = match &*held {
            VaultState::Open { vault, .. } =>
                vault.secrets().any(|entry| entry.name == name),
            _ => false,
        };
        if !recorded && !entry {
            return refused(format!("No secret is named {name}"));
        }

        if entry {
            let drop = |vault: &mut Vault| drop_secret(vault, &name);
            if let Err(e) = self.write(&mut held, drop).await {
                // The record below has the next start drop it, and no tool
                // uses it meanwhile; a halted home writes neither.
                tracing::warn!("Failed to drop a secret: {e}");
            }
        }
        if let Err(e) = self.log.append(vec![deleted(self.home, name)]).await {
            return refused(format!("Deleting the secret failed: {e}"));
        }
        self.restart_if_none_left(&mut held);
        self.show(&held);
        SecretOutcome::Done
    }

    /// Why the vault `held`, which isn't open, keeps no secret.
    fn unopened(held: &VaultState) -> String {
        match held {
            VaultState::Absent { why } | VaultState::Unreadable { why, .. } =>
                why.clone(),
            VaultState::Unread | VaultState::Open { .. } =>
                Self::SECRETS_STARTING.to_owned(),
        }
    }
}

#[async_trait]
impl SecretSource for Connections {
    async fn secret(&self, name: &str) -> Result<Kept, String> {
        // The start holds the vault until it ends, however long the backend
        // takes, so a tool waits for it as for a token, no longer.
        self.ready().await;
        if !*self.started.borrow() {
            return Err(Self::SECRETS_STARTING.to_owned());
        }
        let held = self.vault.lock().await;
        let kept = self.log.read(|model| {
            let kept = model.secret(&self.home, name).cloned();
            kept.filter(|secret| !secret.is_deleted())
        });
        let Some(secret) = kept else {
            return Err(format!("No secret is named {name}"));
        };
        let VaultState::Open { vault, .. } = &*held else {
            return Err(Self::unopened(&held));
        };
        let entry = vault.secrets().find(|entry| entry.name == name);
        let entry = entry.ok_or_else(|| {
            format!("This home lost the value of {name}; add it again")
        })?;
        Ok(Kept {
            secret,
            value: SecretValue::new(entry.value.clone()),
        })
    }
}

/// The record of secret `name` of `home` deleted.
pub(super) fn deleted(home: HomeId, name: String) -> Body {
    Body::Secret(UserSecret {
        home,
        name,
        uses: Vec::new(),
        sites: Vec::new(),
    })
}

/// Drops secret `name`'s entry from `vault`.
fn drop_secret(vault: &mut Vault, name: &str) {
    vault.entries.retain(|entry| {
        !matches!(entry, VaultEntry::Secret(entry) if entry.name == name)
    });
}

fn refused(why: impl Into<String>) -> SecretOutcome {
    SecretOutcome::Refused(Refusal::whole(why))
}
