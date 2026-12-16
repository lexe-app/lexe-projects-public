//! `lexebot login`: adding this machine to the account of a device where
//! its user is signed in, by the handshake of [`lexe_bot_core::attach`],
//! which the backend's mailbox relays. Nobody types the password here.
//!
//! The machine opens the flow before it shows the link, so that nobody who
//! reads the link can open the flow in its place. The device's reply holds
//! the home's [`MachineKeys`](lexe_bot_core::keys::MachineKeys), never `A`.
//! The machine keeps them, with a home key it made, only once its user typed
//! yes and the log names the home with that key, as the device writes it
//! then. Until then it writes nothing in its state directory.

use std::{fs, time::Duration};

use anyhow::{Context, anyhow};
use lexe_bot_core::{
    api::{AttachWrite, BotErrorKind, HomeConfig},
    attach::{AttachFlow, AttachMessage, MachineAttach, MachineHello},
    ids::{AccountNumber, HomeId},
    keys::{AttachSecret, HomeKey},
    log::{Home, HomeKind},
};
use lexe_crypto::{ed25519, rng::SysRng};
use secrecy::SecretString;
use tokio::time::Instant;

use super::{Found, Locked, Login, Unfinished};
use crate::{
    backend::{Backend, BackendError},
    pairing::Pairing,
    start::MachineFiles,
    vault::Kept,
};

/// How long the machine waits, once its user typed yes, for the log to
/// name its home.
pub const RECORD_WAIT: Duration = Duration::from_secs(60);

/// How long the machine waits between reads of the log, and after a read of
/// the mailbox that failed for a while.
const RETRY: Duration = Duration::from_secs(2);

/// Whoever is at this machine: shown the link, and asked to approve.
pub trait Person {
    /// Shows `link`, which a signed-in device opens to add this machine.
    fn show(&mut self, link: &SecretString);

    /// Whether to add this machine to `account`, which the device that
    /// opened the link names: on a typed `yes` alone.
    fn approves(&mut self, account: AccountNumber) -> anyhow::Result<bool>;
}

/// Why nothing was added, in the terminal's words.
#[derive(Copy, Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum NotAdded {
    /// Its user typed something other than yes, or the reply couldn't be
    /// read.
    #[error("Nothing was added.")]
    Declined,
    /// The flow ended at the mailbox before the machine answered.
    #[error("The link has expired. Run lexebot login again.")]
    Expired,
    /// The device's reply held no keys for the home, as an app older than
    /// this lexebot sends.
    #[error(
        "Update the lexe.bot app on your phone, or reload lexe.bot, then run \
         `lexebot login` again."
    )]
    NoKeys,
    /// The log didn't name the home within [`RECORD_WAIT`].
    #[error(
        "Your device didn't finish adding this computer. Look at it for why, \
         then run lexebot login again."
    )]
    Unrecorded,
}

/// What [`login`] made this machine.
pub struct Added {
    pub config: HomeConfig,
    /// The home's name in the log.
    pub name: String,
}

/// Adds this machine, whose state directory `locked` holds, as `login`
/// says, to the account of the device that opens the link `person` is
/// shown, on the web client at `web_url`, once `person` approves. Then it
/// keeps what the home needs, as [`super::login`] does, and pairs the
/// device. Refuses a machine that is already a home, or in the middle of a
/// login.
pub async fn login(
    locked: &Locked,
    login: &Login,
    web_url: &str,
    person: &mut impl Person,
) -> anyhow::Result<Added> {
    let home = HomeId::from_rng(&mut SysRng::new());
    login_with(locked, login, web_url, person, home).await
}

/// [`login`], as home `home`, as a computer that reuses another's id does.
#[cfg(feature = "test-utils")]
pub async fn login_as(
    locked: &Locked,
    login: &Login,
    web_url: &str,
    person: &mut impl Person,
    home: HomeId,
) -> anyhow::Result<Added> {
    login_with(locked, login, web_url, person, home).await
}

/// [`login`], as home `home`.
async fn login_with(
    locked: &Locked,
    login: &Login,
    web_url: &str,
    person: &mut impl Person,
    home: HomeId,
) -> anyhow::Result<Added> {
    match super::find(locked)? {
        Found::Nothing => (),
        Found::Home(home) =>
            return Err(super::already_home(locked, &home.config)),
        Found::Unfinished(unfinished) => return Err(unfinished.refusal()),
    }
    let (mut unfinished, kept, device_pk) =
        match handshake(login, web_url, person, home).await {
            Ok(added) => added,
            Err(e) => {
                // Nothing is written, so the state directory is empty if
                // login made it.
                let _ = fs::remove_dir(locked.dir());
                return Err(e);
            }
        };

    super::helpers::keep(locked, &mut unfinished, &kept)?;
    let state_dir = locked.dir();
    let paired = state_dir.join(MachineFiles::PAIRED);
    Pairing::open(&paired)
        .and_then(|mut pairing| pairing.paired(device_pk))
        .with_context(|| format!("Failed to write {}", paired.display()))
        .map_err(super::helpers::unfinished_error)?;
    super::helpers::write_config(state_dir, &unfinished.config)?;
    let Unfinished { config, name, .. } = unfinished;
    Ok(Added { config, name })
}

/// Runs the handshake for `login`, as home `home`, then waits for the log
/// to name it: the login to keep, the home's secrets, and the device to
/// pair.
async fn handshake(
    login: &Login,
    web_url: &str,
    person: &mut impl Person,
    home: HomeId,
) -> anyhow::Result<(Unfinished, Kept, ed25519::PublicKey)> {
    let url = &login.backend_url;
    super::ensure_private(url)?;
    super::ensure_private(&login.provider_url)?;
    super::ensure_private(web_url)?;

    let mut rng = SysRng::new();
    let secret = AttachSecret::from_rng(&mut rng);
    let home_key = HomeKey::from_rng(&mut rng);
    let hello = MachineHello {
        home,
        home_pk: *home_key.public_key(),
        keys: true,
        name: login.name.clone(),
    };
    let name = hello
        .shown_name()
        .context("Name this computer with --name")?;
    let (machine, message) = MachineAttach::start(&mut rng, &secret, &hello)?;
    let mailbox = Mailbox::open(url, secret.derive_flow_id(), message).await?;
    person.show(&secret.link(web_url));

    // A message 2 the machine can't read is nobody's to approve.
    let reply = mailbox.reply().await?;
    let (reply, answering) = machine
        .read_reply(&reply)
        .map_err(|e| anyhow!(e).context(NotAdded::Declined))?;
    // Answering no ends the device's flow at once, with nothing added.
    let Some(keys) = reply.keys else {
        let _ = mailbox.answer(answering.answer(false)).await;
        return Err(NotAdded::NoKeys.into());
    };
    let approved = person.approves(reply.account);
    let accept = matches!(approved, Ok(true));
    let answered = mailbox.answer(answering.answer(accept)).await;
    if !approved? {
        return Err(NotAdded::Declined.into());
    }
    answered?;

    let config = HomeConfig {
        // Only a cloud home's config is deposited.
        config_version: 0,
        backend_url: url.clone(),
        provider_url: Some(login.provider_url.clone()),
        home: hello.home,
        account: reply.account,
        account_pk: reply.account_pk,
        connect_url: None,
    };
    let kept = Kept::Keys { keys, home_key };
    recorded(&config, &kept).await?;
    let unfinished = Unfinished {
        config,
        name,
        kept: false,
    };
    Ok((unfinished, kept, reply.device_pk))
}

/// Waits up to [`RECORD_WAIT`] for the log of `config`'s account to name
/// its home as this machine made it, which the device writes once its user
/// typed yes: a machine home with `kept`'s key, not retired. It reads the
/// log signed in with that key.
async fn recorded(config: &HomeConfig, kept: &Kept) -> anyhow::Result<()> {
    let until = Instant::now() + RECORD_WAIT;
    let reader =
        || super::helpers::reader(config, kept.log_key(), kept.reader_key());
    let mut log = reader();
    let (id, pk) = (config.home, *kept.home_key().public_key());
    let made = |home: &Home| {
        *home.home_kind == HomeKind::Machine && home.pk == pk && !home.retired
    };
    loop {
        let read = log.catch_up().await;
        if log.read(|model| model.home(&id).is_some_and(made)) {
            return Ok(());
        }
        if Instant::now() >= until {
            return Err(match read {
                Ok(()) => anyhow!(NotAdded::Unrecorded),
                Err(e) => anyhow!(e).context(NotAdded::Unrecorded),
            });
        }
        // The backend knows the key only once the device registers it, as
        // it adds the home. A reader refused the key would wait out the
        // refusal before it offered the key again, so a new one offers it.
        if read.as_ref().is_err_and(BackendError::is_unknown_key) {
            log = reader();
        }
        tokio::time::sleep(RETRY).await;
    }
}

/// The machine's flow at the backend's mailbox, at `url`.
struct Mailbox<'a> {
    url: &'a str,
    flow: AttachFlow,
    /// When the mailbox forgets the flow.
    ends: Instant,
}

impl<'a> Mailbox<'a> {
    /// Opens flow `flow` with message 1, `hello`.
    async fn open(
        url: &'a str,
        flow: AttachFlow,
        hello: AttachMessage,
    ) -> anyhow::Result<Self> {
        let ends = Instant::now() + Duration::from_secs(AttachFlow::LIFE_SECS);
        let write = AttachWrite {
            flow,
            message: hello,
        };
        Backend::attach_open(url, &write)
            .await
            .context("The backend couldn't make the link")?;
        Ok(Self { url, flow, ends })
    }

    /// Message 2, the device's reply, which it waits for until the flow
    /// ends.
    async fn reply(&self) -> anyhow::Result<AttachMessage> {
        loop {
            match Backend::attach_reply(self.url, self.flow).await {
                Ok(Some(message)) => return Ok(message),
                Ok(None) => (),
                Err(e) if e.kind() == Some(BotErrorKind::NotFound) =>
                    return Err(NotAdded::Expired.into()),
                Err(e) if e.is_transient() => tokio::time::sleep(RETRY).await,
                Err(e) =>
                    return Err(anyhow!(e).context("Failed to read the reply")),
            }
            if Instant::now() >= self.ends {
                return Err(NotAdded::Expired.into());
            }
        }
    }

    /// Writes message 3, the machine's answer.
    async fn answer(&self, answer: AttachMessage) -> anyhow::Result<()> {
        let write = AttachWrite {
            flow: self.flow,
            message: answer,
        };
        match Backend::attach_answer(self.url, &write).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == Some(BotErrorKind::NotFound) =>
                Err(NotAdded::Expired.into()),
            Err(e) => Err(anyhow!(e).context("Failed to answer the device")),
        }
    }
}
