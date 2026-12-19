//! The agent's use of the secrets that the user keeps on a cloud home (SPEC
//! section 14), by name, never seeing a value: `secret_request`, which
//! `lexebot` makes itself (`request`), `shell` with `secrets`, which sets
//! them in one command's environment (`shell`), `browser_type` with
//! `secret`, which types one into a page of its sites (the browser's), and
//! the `<secrets>` section that tells the model which there are.

use std::sync::Arc;

use async_trait::async_trait;
use lexe_bot_agent::tools::Tool;
use lexe_bot_core::{
    ids::HomeId,
    log::{HomeKind, SecretUse, UserSecret, model::Model},
    session::SecretValue,
};
use reqwest::Url;

pub(crate) mod request;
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

/// Where `secret_request`, and the fetches of a home without a computer,
/// reach a site.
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

/// The sections that end the system prompt of each request of a turn on
/// `home`, read once as the turn starts: on a cloud home, `<secrets>`,
/// which says how to use them, and lists those that the log, as `model`
/// reads it, shows it keeping, never a value.
pub fn sections(model: &Model, home: &HomeId) -> Vec<(String, String)> {
    let kind = model.home(home).map(|home| *home.home_kind);
    if kind != Some(HomeKind::Cloud) {
        return Vec::new();
    }
    vec![("secrets".to_owned(), section(model.secrets(home)))]
}

/// Refuses `secret` for `used` unless it has that use, in words that name
/// the uses it has, and how to use it so.
pub(crate) fn check_use(
    secret: &UserSecret,
    used: SecretUse,
) -> Result<(), String> {
    if secret.uses.contains(&used) {
        return Ok(());
    }
    let name = &secret.name;
    let wanted = match used {
        SecretUse::Request => "requests",
        SecretUse::Program => "programs",
        SecretUse::Page => "pages",
        SecretUse::Unknown => "that",
    };
    let uses = helpers::uses(secret);
    let hows = secret.uses.iter().filter_map(|used| helpers::how(*used));
    let hows = hows.collect::<Vec<_>>();
    match uses.is_empty() {
        true => Err(format!("{name} isn't for {wanted}")),
        false => Err(format!(
            "{name} isn't for {wanted}, only for {}: {}",
            uses.join("; "),
            hows.join(", or "),
        )),
    }
}

/// Whether `url` is on one of `sites`: `https` on the default port, its
/// host one of them.
pub(crate) fn on_sites(url: &Url, sites: &[String]) -> bool {
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https"
        && url.port().is_none()
        && sites.iter().any(|site| site == host)
}

/// The `<secrets>` section's text: how to use a secret, and those `kept`.
pub(crate) fn section<'a>(
    kept: impl Iterator<Item = &'a UserSecret>,
) -> String {
    let kept = kept.map(helpers::line).collect::<Vec<_>>();
    let kept = match kept.is_empty() {
        true => "None: the user keeps no secret now.".to_owned(),
        false => kept.join("\n"),
    };
    let (rules, heading) = (helpers::RULES, helpers::HEADING);
    format!("{rules}\n\n{heading}\n{kept}")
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
        - To fill a field of a page in your browser with a secret, such as \
        a password, call browser_type with the secret's name in `secret`, \
        in place of `text`. lexe.bot types it, only on a page of one of the \
        secret's sites.\n\
        Never ask the user for a key, a token or a password in the chat, \
        nor to paste one there for you to fill a page with: ask them to add \
        it as a secret in Settings, and to tell you its name. For a sign-in \
        the user would rather do themself, a code sent to them, or a puzzle \
        that tests whether you are human, hand the browser to them with \
        browser_hand_over. When you hand over a sign-in to a site, say once \
        that a password saved as a secret in Settings lets you sign in there \
        yourself next time. Never try to print or read a value; one that \
        shows reads as [secret].";

    /// The list's heading.
    pub(super) const HEADING: &str = "The user's secrets right now. \
        lexe.bot rewrites this list each time the user sends a message, so \
        it is newer than everything in the chat below. The user can add, \
        change or delete a secret at any time, also in the middle of a \
        chat: a secret that you used earlier and that is not listed here \
        has since been deleted, and you can no longer use it.";

    /// `secret`'s line in the list: its name and uses, with its sites.
    pub(super) fn line(secret: &UserSecret) -> String {
        let name = &secret.name;
        let uses = uses(secret).join("; ");
        format!("- {name}: for {uses}")
    }

    /// `secret`'s uses, in words, with its sites.
    pub(super) fn uses(secret: &UserSecret) -> Vec<String> {
        let sites = secret.sites.join(", ");
        let uses = secret.uses.iter().filter_map(|used| match used {
            SecretUse::Request => Some(format!("requests to {sites}")),
            SecretUse::Program => Some("programs".to_owned()),
            SecretUse::Page => Some(format!("pages on {sites}")),
            SecretUse::Unknown => None,
        });
        uses.collect()
    }

    /// How the model uses a secret as `used`.
    pub(super) fn how(used: SecretUse) -> Option<&'static str> {
        match used {
            SecretUse::Request => Some("call secret_request with it"),
            SecretUse::Program => Some("call shell with it in `secrets`"),
            SecretUse::Page => Some("call browser_type with it in `secret`"),
            SecretUse::Unknown => None,
        }
    }
}
