//! The agent's use of the secrets that the user keeps on a cloud home (SPEC
//! section 14), by name, never seeing a value: `secret_request`, which
//! `lexebot` makes itself (`request`), `shell` with `secrets`, which sets
//! them in one command's environment (`shell`), and the `<secrets>`
//! section that tells the model which there are.

use std::sync::Arc;

use async_trait::async_trait;
use lexe_bot_agent::tools::Tool;
use lexe_bot_core::{
    ids::HomeId,
    log::{HomeKind, SecretUse, UserSecret, model::Model},
    session::SecretValue,
};

mod request;
mod shell;
#[cfg(test)]
mod test;

/// Where the agent's tools find the user's secrets: the home's
/// [`Connections`](crate::connections::Connections), which keep them in its
/// vault.
#[async_trait]
pub trait SecretSource: Send + Sync {
    /// The secret named `name`, or why the agent can't have it, in words
    /// for the model.
    async fn secret(&self, name: &str) -> Result<Kept, String>;
}

/// A secret as the home keeps it.
pub struct Kept {
    /// As the log shows it.
    pub secret: UserSecret,
    pub value: SecretValue,
}

/// Where `secret_request` reaches a site.
#[derive(Clone, Debug)]
pub enum Reach {
    /// The site, on the public internet alone.
    Public,
    /// A test's own server at this address, over plain HTTP, in place of
    /// every site. Only a build for tests has it.
    #[cfg(any(test, feature = "test-utils"))]
    Local(std::net::SocketAddr),
}

impl Reach {
    /// The test's server that a build for tests names in
    /// `LEXE_BOT_TEST_SITES`, or else [`Self::Public`].
    pub fn from_env() -> Self {
        #[cfg(feature = "test-utils")]
        if let Ok(addr) = std::env::var("LEXE_BOT_TEST_SITES") {
            match addr.parse() {
                Ok(addr) => return Self::Local(addr),
                Err(e) => tracing::warn!("LEXE_BOT_TEST_SITES: {e}"),
            }
        }
        Self::Public
    }
}

/// `secret_request` and `shell` with `secrets`, which use what `source`
/// keeps, reaching sites as `reach` says. The `shell` replaces the agent
/// crate's.
pub fn tools(
    source: Arc<dyn SecretSource>,
    reach: Reach,
) -> [Arc<dyn Tool>; 2] {
    [
        Arc::new(request::SecretRequest::new(source.clone(), reach)),
        Arc::new(shell::SecretShell::new(source)),
    ]
}

/// The sections that each request of a turn on `home` ends with: on a
/// cloud home, `<secrets>`, which says how to use them, and lists those
/// that the log, as `model` reads it, shows it keeping, never a value.
pub fn sections(model: &Model, home: &HomeId) -> Vec<(String, String)> {
    let kind = model.home(home).map(|home| *home.home_kind);
    if kind != Some(HomeKind::Cloud) {
        return Vec::new();
    }
    vec![("secrets".to_owned(), section(model.secrets(home)))]
}

/// The `<secrets>` section's text: how to use a secret, and those `kept`.
pub(crate) fn section<'a>(
    kept: impl Iterator<Item = &'a UserSecret>,
) -> String {
    let kept = kept.map(helpers::line).collect::<Vec<_>>();
    let kept = match kept.is_empty() {
        true => "None yet.".to_owned(),
        false => kept.join("\n"),
    };
    format!("{}\n\nThe user's secrets:\n{kept}", helpers::RULES)
}

mod helpers {
    use super::*;

    /// How the model uses the user's secrets.
    pub(super) const RULES: &str = "The user keeps secrets here: keys, \
        tokens and passwords, each under a name. You never see a value, \
        only its name, and you use a secret by its name alone:\n\
        - To call one of a secret's sites, call secret_request with the \
        secret's name, and {{secret}} where its value goes: in the URL's \
        path or query, a header's value or the body. lexe.bot makes the \
        request and gives you the answer.\n\
        - For a program on the computer, call shell with the secret's name \
        in `secrets`. The command finds the value in its environment, \
        under the name in capitals with underscores: stripe-key is \
        STRIPE_KEY.\n\
        Never ask the user for a key, a token or a password in the chat: \
        ask them to add it as a secret in Settings, and to tell you its \
        name. Never try to print or read a value; one that shows reads as \
        [secret].";

    /// `secret`'s line in the list: its name and uses, with its sites.
    pub(super) fn line(secret: &UserSecret) -> String {
        let uses = secret.uses.iter().filter_map(|used| match used {
            SecretUse::Request => {
                let sites = secret.sites.join(", ");
                Some(format!("requests to {sites}"))
            }
            SecretUse::Program => Some("programs".to_owned()),
            SecretUse::Page | SecretUse::Unknown => None,
        });
        let name = &secret.name;
        let uses = uses.collect::<Vec<_>>().join("; ");
        format!("- {name}: for {uses}")
    }
}
