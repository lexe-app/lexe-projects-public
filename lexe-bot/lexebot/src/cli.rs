//! The CLI: logs this machine in and out, installs its service, and talks
//! to a running `lexebot` over its local socket.

use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::{BTreeSet, VecDeque},
    env,
    fs::File,
    io::{self, BufRead, IsTerminal, Write},
    path::{self, Path},
    process,
    time::Duration,
};

use anyhow::{Context, anyhow, bail};
use fast_qr::{ECL, QRBuilder};
use lexe_bot_agent::harness::HarnessError;
use lexe_bot_core::{
    api::HomeConfig,
    attach::AttachFlow,
    ids::{AccountNumber, ChatId, NodeId},
    log::{Mode, Node, Outcome, Part, Payload, RecordRef, Request},
    session::{DeltaField, Run, RunState, ToClient, ToHome},
};
use lexe_crypto::rng::SysRng;
use secrecy::{ExposeSecret, SecretString};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    net::{
        UnixStream,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    },
};

use crate::{
    backend::{self, Backend},
    folders::{
        Access, Share,
        ask::{self, Asker, Named},
    },
    local::{
        self, About, ChatSummary, FromCli, LocalReply, LocalRequest, ToCli,
    },
    login::{
        self, CodeAsk, Found, Leaving, Locked, Login, SignInBy, Unfinished,
        attach::{self, Added},
    },
    memory,
    proxy::State,
    release,
    run::Removed,
    sandbox::Machine,
    service::{NoAnswer, NoManager, Service, Unit},
    start::{self, MachineConfig, MachineFiles, Place, RunLock},
    time,
    update::{self, Update},
    vault::{Changed, Kept, OldSecret, Vault, VaultKind},
};

/// A connection to `lexebot`'s local socket.
pub struct Connection {
    lines: Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
    /// What came while [`Self::reply`] waited for something else, in order.
    later: VecDeque<ToCli>,
    /// The home, as `lexebot` says first.
    pub about: About,
}

/// `lexebot` waits to start the home, so it answers nothing else.
#[derive(Debug, thiserror::Error)]
#[error("Waiting: {}.", self.why())]
pub enum Waiting {
    NoCredit,
    KeyRefused,
    /// This lexebot is too old for the backend, or for the account's log,
    /// which a later release reset.
    UpdateRequired(String),
}

/// `lexebot` waits out a failure before it starts the home, as it says.
#[derive(Debug, thiserror::Error)]
#[error("Waiting: {0}.")]
struct WaitingOut(String);

impl Waiting {
    fn why(&self) -> &str {
        match self {
            Self::NoCredit => "the account has no credit left",
            Self::KeyRefused => "the backend refuses this home's key",
            Self::UpdateRequired(why) => why,
        }
    }
}

impl Connection {
    pub async fn open(socket: &Path) -> anyhow::Result<Self> {
        let stream = UnixStream::connect(socket).await.with_context(|| {
            let socket = socket.display();
            format!("No lexebot at {socket}; is it running?")
        })?;
        Self::on(stream).await
    }

    /// A connection on `stream`, once `lexebot` says who it is. Fails with
    /// [`Waiting`] or [`WaitingOut`] if it says it waits to start instead.
    async fn on(stream: UnixStream) -> anyhow::Result<Self> {
        let (read, write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let first = lines.next_line().await?.context("lexebot hung up")?;
        let about = match serde_json::from_str(&first)? {
            ToCli::Local(LocalReply::About(about)) => about,
            ToCli::Local(LocalReply::NoCredit) =>
                return Err(Waiting::NoCredit.into()),
            ToCli::Local(LocalReply::KeyRefused) =>
                return Err(Waiting::KeyRefused.into()),
            ToCli::Local(LocalReply::UpdateRequired { why }) =>
                return Err(Waiting::UpdateRequired(why).into()),
            ToCli::Local(LocalReply::Error { message }) =>
                return Err(WaitingOut(helpers::shown(&message).into()).into()),
            _ => bail!("lexebot didn't say who it is"),
        };
        Ok(Self {
            lines,
            write,
            later: VecDeque::new(),
            about,
        })
    }

    pub async fn send(
        &mut self,
        message: impl Into<FromCli>,
    ) -> anyhow::Result<()> {
        let mut line = serde_json::to_vec(&message.into())?;
        line.push(b'\n');
        self.write.write_all(&line).await?;
        Ok(())
    }

    /// The next line from `lexebot`; `None` once it hangs up.
    pub async fn recv(&mut self) -> anyhow::Result<Option<ToCli>> {
        if let Some(message) = self.later.pop_front() {
            return Ok(Some(message));
        }
        self.read().await
    }

    async fn read(&mut self) -> anyhow::Result<Option<ToCli>> {
        let Some(line) = self.lines.next_line().await? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_str(&line)?))
    }

    /// Waits for a reply that `pick` takes, keeping the others for
    /// [`Self::recv`].
    async fn reply<T>(
        &mut self,
        mut pick: impl FnMut(&LocalReply) -> Option<T>,
    ) -> anyhow::Result<T> {
        loop {
            let message = self.read().await?.context("lexebot hung up")?;
            match &message {
                ToCli::Local(LocalReply::Error { message }) =>
                    bail!("{}", helpers::shown(message)),
                ToCli::Local(reply) =>
                    if let Some(picked) = pick(reply) {
                        return Ok(picked);
                    },
                ToCli::Session(_) => (),
            }
            self.later.push_back(message);
        }
    }

    /// Submits `request` about `chat`, returning its name in the log.
    async fn submit(
        &mut self,
        chat: Option<ChatId>,
        request: Request,
    ) -> anyhow::Result<RecordRef> {
        self.send(LocalRequest::Submit { chat, request }).await?;
        self.reply(|reply| match reply {
            LocalReply::Submitted { re } => Some(*re),
            _ => None,
        })
        .await
    }

    /// Approves or denies the gated call `chat` waits on.
    async fn approve(
        &mut self,
        chat: ChatId,
        allow: bool,
    ) -> anyhow::Result<()> {
        let nodes = self.path(chat).await?;
        let Some(call) = nodes.last().filter(|node| {
            matches!(node.payload, Payload::ToolCall { gate: Some(_), .. })
        }) else {
            println!("Nothing waits for approval.");
            return Ok(());
        };
        let call = call.id;
        let request = Request::Approve {
            call,
            allow,
            sig: None,
        };
        self.submit(Some(chat), request).await?;
        Ok(())
    }

    /// A request that sends `text` to `chat`, or starts a chat with it, and
    /// the chat it sends to.
    fn message(chat: Option<ChatId>, text: String) -> (ChatId, Request) {
        let attachments = Vec::new();
        let Some(chat) = chat else {
            let chat = ChatId::from_rng(&mut SysRng::new());
            let model = None;
            let request = Request::NewChat {
                chat,
                text,
                attachments,
                model,
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed: false,
            };
            return (chat, request);
        };
        let request = Request::Send {
            text,
            attachments,
            tz: None,
            after_stop: None,
            continues: false,
        };
        (chat, request)
    }

    async fn path(&mut self, chat: ChatId) -> anyhow::Result<Vec<Node>> {
        self.send(LocalRequest::Path { chat }).await?;
        self.reply(|reply| match reply {
            LocalReply::Path { chat: of, nodes } if *of == chat =>
                Some(nodes.clone()),
            _ => None,
        })
        .await
    }
}

impl From<LocalRequest> for FromCli {
    fn from(request: LocalRequest) -> Self {
        Self::Local(request)
    }
}

impl From<ToHome> for FromCli {
    fn from(message: ToHome) -> Self {
        Self::Session(message)
    }
}

/// `error`, of `lexebot login` or `logout`, as shown: a machine home's words
/// if the backend refused this lexebot as too old.
pub fn reworded(error: anyhow::Error) -> anyhow::Error {
    if backend::says_too_old(&error) {
        anyhow!(Place::MACHINE_TOO_OLD)
    } else {
        error
    }
}

/// The backend that `lexebot login` logs in to unless given one: that of
/// the deployment that lexebot was installed from.
pub fn installed_backend() -> anyhow::Result<&'static str> {
    update::Layout::of_user()?.installed_backend()
}

/// `lexebot login --password`: asks for the account's email or number and
/// its password, and by email for the code mailed there, then makes this
/// machine a home; or finishes the login that began to.
pub async fn login(
    state_dir: &Path,
    options: &Login,
    vault_kind: VaultKind,
) -> anyhow::Result<()> {
    start::ensure_socket_fits(state_dir)?;
    // The account key lives in this process until it exits.
    memory::guard()?;
    let listed = state_dir.join(MachineFiles::FOLDERS).exists();
    start::create_state_dir(state_dir)?;
    let locked = Locked::take(state_dir, vault_kind)?;
    let (config, name) = match login::find(&locked)? {
        Found::Home(home) =>
            return Err(login::already_home(&locked, &home.config)),
        Found::Unfinished(unfinished) => {
            let Unfinished { config, name, .. } = &unfinished;
            let HomeConfig {
                backend_url,
                home,
                account,
                ..
            } = config;
            login::ensure_private(backend_url)?;
            let name = helpers::shown(name);
            println!("A login of this machine to {backend_url}, as home");
            println!(
                "{home}, \"{name}\", of account {account}, is unfinished."
            );
            let password = helpers::ask_password()?;
            let config = login::finish(&locked, &unfinished, &password).await?;
            (config, name.into_owned())
        }
        Found::Nothing => {
            let Login {
                backend_url,
                provider_url,
                name,
                ..
            } = options;
            login::ensure_private(backend_url)?;
            login::ensure_private(provider_url)?;
            let name = helpers::shown(name);
            println!("Logging this machine in to {backend_url} as \"{name}\",");
            println!("whose model provider is {provider_url}.");
            let who = helpers::ask("Email or account number: ")?;
            let password = helpers::ask_password()?;
            let config = if who.contains('@') {
                let fake_mail = login::fake_mail(backend_url, &who)?;
                let mut ask_code = |ask| {
                    match ask {
                        CodeAsk::First { mail_kept: true } => println!(
                            "Mail to this address is kept here, not sent. \
                             Read it at {fake_mail}"
                        ),
                        CodeAsk::First { mail_kept: false } => (),
                        CodeAsk::Again => println!("Wrong or expired code."),
                    }
                    helpers::ask("Code from your email: ")
                };
                let by = SignInBy::Email {
                    email: who,
                    ask_code: &mut ask_code,
                };
                login::login(&locked, options, by, &password).await?
            } else {
                let by = SignInBy::Number(who.parse::<AccountNumber>()?);
                login::login(&locked, options, by, &password).await?
            };
            (config, name.into_owned())
        }
    };
    let HomeConfig { home, account, .. } = config;
    println!(
        "This machine is now home {home}, \"{name}\", of account {account}."
    );
    ask_to_share(state_dir, listed);
    println!("`lexebot install` runs it whenever you are logged in here.");
    Ok(())
}

/// `lexebot login`: adds this machine to the account of a device where its
/// user is signed in, which opens the link it shows on the web client at
/// `web_url`. Then it installs the service, named `service`, unless there
/// is none to install, and on Linux offers to keep it running after logout.
/// Where no manager runs a service, or installing it fails, it says how to
/// start `lexebot` instead.
pub async fn attach(
    state_dir: &Path,
    options: &Login,
    web_url: &str,
    vault_kind: VaultKind,
    service: Option<Option<String>>,
) -> anyhow::Result<()> {
    start::ensure_socket_fits(state_dir)?;
    // The home's keys live in this process until it exits.
    memory::guard()?;
    let listed = state_dir.join(MachineFiles::FOLDERS).exists();
    start::create_state_dir(state_dir)?;
    let locked = Locked::take(state_dir, vault_kind)?;
    let added = attach::login(&locked, options, web_url, &mut Terminal).await?;
    drop(locked);

    let Added { name, .. } = added;
    let name = helpers::shown(&name);
    println!("This computer is on your account as \"{name}\".");
    println!(
        "Use it from lexe.bot on any device. To let another device in, run"
    );
    println!("`lexebot pair` here.");
    ask_to_share(state_dir, listed);
    let Some(service) = service else {
        println!("`lexebot install` runs it whenever you are logged in here.");
        return Ok(());
    };
    match helpers::install(state_dir, service) {
        Ok(Ok(())) if cfg!(target_os = "linux") => helpers::offer_linger()?,
        Ok(Ok(())) => (),
        Ok(Err(none)) =>
            print!("{}", helpers::start_it(none.why(), state_dir)?),
        // The computer is added all the same, so it says how to start it.
        Err(e) => {
            let failed = "Installing the service failed";
            if let Ok(words) = helpers::start_it(failed, state_dir) {
                print!("{words}");
            }
            return Err(e);
        }
    }
    Ok(())
}

/// Asks at the end of a login what to share with the agent, before the
/// service starts, as [`ask::after_login`] does. The login is done, so a
/// failure here only says so.
fn ask_to_share(state_dir: &Path, listed: bool) {
    let ask = || -> anyhow::Result<()> {
        let home = env::var_os("HOME").context("HOME is not set")?;
        let machine = Machine::of(Path::new(&home), state_dir);
        ask::after_login(&machine, listed, &mut Terminal)
    };
    if let Err(e) = ask() {
        println!("No folder was shared: {e:#}");
        println!("Share one with: lexebot folders add <dir>");
    }
}

/// The terminal, where `lexebot login` shows its link and asks for a yes.
struct Terminal;

impl attach::Person for Terminal {
    fn show(&mut self, link: &SecretString) {
        let link = link.expose_secret();
        let minutes = AttachFlow::LIFE_SECS / 60;
        println!(
            "Open this link on a phone or computer where you are signed in to"
        );
        println!("lexe.bot:");
        println!();
        println!("  {link}");
        println!();
        match helpers::qr_code(link) {
            Some(code) => print!("{code}"),
            None => println!("(Its QR code shows here on a terminal.)"),
        }
        println!();
        println!(
            "Waiting for you to approve it there. The link works for {minutes} \
             minutes."
        );
    }

    fn approves(&mut self, account: AccountNumber) -> anyhow::Result<bool> {
        println!();
        println!("Add this computer to account {account}?");
        let typed = helpers::ask(
            "Check that your device shows the same account number, then type \
             yes: ",
        )?;
        let yes = typed == "yes";
        if yes {
            println!("Added. Waiting for your device to finish…");
        }
        Ok(yes)
    }
}

impl Asker for Terminal {
    fn terminal(&self) -> bool {
        io::stdin().is_terminal() && io::stdout().is_terminal()
    }

    fn say(&mut self, line: &str) {
        println!("{}", helpers::shown(line));
    }

    fn ask(&mut self, prompt: &str) -> anyhow::Result<String> {
        helpers::ask(&helpers::shown(prompt))
    }
}

/// `lexebot logout`: retires the home with the account's password, once its
/// service, `name` or the one `install` recorded, and every `lexebot` it runs
/// have stopped; then removes what login kept.
pub async fn logout(
    state_dir: &Path,
    service: Option<String>,
    vault_kind: VaultKind,
) -> anyhow::Result<()> {
    // The account key lives in this process until it exits.
    memory::guard()?;
    let locked = Locked::take(state_dir, vault_kind)?;
    let service = Service::of(state_dir, service)?;
    let leaving = Leaving::read(&locked).await?;
    let HomeConfig {
        home,
        account,
        backend_url,
        ..
    } = &leaving.config;
    if let Err(e) = &leaving.kept {
        println!("lexebot can't read home {home}'s secrets: {e:#}");
        println!("So nothing shows that the home is this machine's, and");
        println!("logout retires nothing; it removes what lexebot keeps here.");
        let _stopped = helpers::stop_home(&service, state_dir).await?;
        match leaving.abandon(&locked) {
            Ok(()) => println!("Removed what lexebot kept for it."),
            Err(e) => println!("{e:#}"),
        }
        bail!(
            "Home {home} still shows in account {account}; retire it from a \
             device signed in to the account"
        );
    }
    let left = match leaving.gone {
        Some(gone) => Some(format!("Account {account} {gone}")),
        None if leaving.removed =>
            Some(format!("Home {home} was removed from account {account}")),
        None => None,
    };
    if let Some(left) = left {
        println!("{left}, which leaves nothing to");
        println!("retire; logout removes what lexebot keeps here.");
        let _stopped = helpers::stop_home(&service, state_dir).await?;
        login::forget(&locked, &leaving.config)?;
        println!("Removed what lexebot kept for home {home}.");
        return Ok(());
    }
    let name = match &leaving.named {
        Some(named) => format!(", \"{}\"", helpers::shown(&named.name)),
        None if leaving.changed => String::new(),
        None => ", which the log doesn't name".to_owned(),
    };
    println!("Logging home {home} of account {account}{name},");
    println!("out of {backend_url}.");
    if leaving.changed {
        println!("config.json was changed outside lexebot: give the password");
        println!("only if that is the backend you logged in to.");
    }
    let password = helpers::ask_password()?;
    let retiring = leaving.check(&password).await?;
    let _stopped = helpers::stop_home(&service, state_dir).await?;

    match retiring.retire().await? {
        true => println!("Retired home {home}."),
        false => println!("The log doesn't name home {home} as a live home."),
    }
    if let Err(e) = retiring.delete().await {
        println!("The backend still lists home {home}: {e}");
    }
    login::forget(&locked, &leaving.config)?;
    println!("Removed what lexebot kept for it.");
    Ok(())
}

/// `lexebot install`: installs service `name`, or the platform's default, in
/// place of the home's earlier one, which it records. Refuses where no
/// manager runs a service.
pub fn install(state_dir: &Path, name: Option<String>) -> anyhow::Result<()> {
    let Err(none) = helpers::install(state_dir, name)? else {
        return Ok(());
    };
    let why = none.why();
    let command = Unit::this(state_dir)?.command();
    bail!(
        "{why}, so lexebot can't install its service. Start it yourself, \
         and keep it running: {command}"
    )
}

/// `lexebot uninstall`: uninstalls service `name`, or the one `install`
/// recorded.
pub fn uninstall(state_dir: &Path, name: Option<String>) -> anyhow::Result<()> {
    let service = Service::of(state_dir, name)?;
    let name = &service.name;
    match service.uninstall(state_dir)? {
        true =>
            println!("Removed {name}. `lexebot logout` logs this machine out."),
        false => println!("No service {name} is installed."),
    }
    if Service::of(state_dir, None)?.name == *name {
        start::remove_file(&state_dir.join(MachineFiles::SERVICE))?;
    }
    Ok(())
}

/// `lexebot update`: installs the deployment's latest release, if it is
/// newer than this one, and restarts service `name`, or the one `install`
/// recorded, on it.
pub async fn update(
    state_dir: &Path,
    name: Option<String>,
) -> anyhow::Result<()> {
    let update = Update::of_user(state_dir)?;
    let this = update.this.name();
    let deployment = update.deployment;
    let link = &update.layout.link;
    let restart = || update::restart(state_dir, name, link);
    match update.run(restart).await? {
        update::Outcome::Latest =>
            println!("This lexebot, {this}, is {deployment}'s latest release."),
        update::Outcome::Older(latest) => {
            let latest = latest.name();
            println!("This lexebot, {this}, is newer than {deployment}'s");
            println!("latest release, {latest}, so it stays.");
        }
        update::Outcome::Updated(new, restart) => {
            let new = new.name();
            println!("Updated lexebot from {this} to {new}.");
            match restart {
                update::Restart::Restarted =>
                    println!("Restarted its service, which runs {new} now."),
                update::Restart::NoService => {
                    println!("No service runs lexebot here: restart any");
                    println!("`lexebot run` to run {new}.");
                }
                update::Restart::NoHome =>
                    println!("`lexebot login` makes this machine a home."),
            }
        }
    }
    Ok(())
}

/// `lexebot status`, with the home's service named `service` or as `install`
/// recorded it.
pub async fn status(
    state_dir: &Path,
    service: Option<String>,
    vault_kind: VaultKind,
) -> anyhow::Result<()> {
    // It reads the home's secrets from the vault.
    memory::guard()?;
    let MachineConfig { config, json } = start::read_machine_config(state_dir)?;
    let service = Service::of(state_dir, service)?;
    println!("home      {}", config.home);
    println!("account   {}", config.account);
    let vault = Vault::of(vault_kind, state_dir, config.home);
    let kept = vault.load(&json);
    if let Err(e) = &kept
        && e.is::<Changed>()
    {
        println!("CHANGED   {e}");
    }
    if let Some(secret) = vault.old_secret() {
        println!("SECRET    {}", OldSecret(secret));
    }
    let name = &service.name;
    match service.state() {
        Ok(state) => println!("service   {name}: {state}"),
        Err(e) => println!("service   {name}: {e:#}"),
    }
    if let Ok(Some(program)) = service.program()
        && !program.exists()
    {
        let program = program.display();
        println!("          runs {program}, which is gone: `lexebot install`");
    }
    let socket = state_dir.join(MachineFiles::SOCKET);
    let mut conn = match Connection::open(&socket).await {
        Ok(conn) => conn,
        Err(e) => {
            let waiting = e.downcast_ref::<Waiting>().map(Waiting::why);
            let out = e.downcast_ref::<WaitingOut>().map(|out| out.0.as_str());
            match waiting.or(out) {
                Some(why) =>
                    println!("lexebot   waiting: {}", helpers::shown(why)),
                None =>
                    println!("lexebot   not answering on {}", socket.display()),
            }
            if let Ok(kept) = &kept
                && helpers::removed(&config, kept).await
            {
                println!("REMOVED   {Removed}");
            }
            return Ok(());
        }
    };
    conn.send(ToHome::Watch { chat: None }).await?;
    let About {
        seq,
        halted,
        log,
        mode,
        sandbox_off,
        unauthentic,
        unauthentic_last,
        version: running,
        enclave,
        ..
    } = &conn.about;
    // The daemon runs the program it started with, which an update may
    // since have replaced.
    let shown = running
        .as_deref()
        .map_or("from before numbered releases".into(), helpers::shown);
    println!("version   {shown}");
    let this = release::VERSION.as_str();
    if running.as_deref() != Some(this) {
        println!("          this lexebot is {this}: `lexebot install` runs it");
    }
    println!("log       read to {seq}");
    let mode = match mode {
        Mode::Auto => "auto: calls run without asking",
        _ => "ask: calls that change things ask for approval",
    };
    println!("mode      {mode}");
    match sandbox_off {
        None => println!("sandbox   in force: commands run in it"),
        Some(why) => {
            println!("SANDBOX   off: {}", helpers::shown(why));
            println!("          so commands and searches always ask");
        }
    }
    helpers::print_enclave(enclave.as_ref(), &config);
    if let Some(why) = halted {
        println!("HALTED    {}", helpers::shown(why));
    }
    if let Some(why) = log {
        println!("LOG       {}", helpers::shown(why));
    }
    if *unauthentic > 0 {
        let last = unauthentic_last.iter().map(u64::to_string);
        let last = last.collect::<Vec<_>>().join(", ");
        println!("DROPPED   {unauthentic} records no writer signed, or that");
        println!("          don't open, the last at {last}");
    }
    loop {
        let message = conn.recv().await?.context("lexebot hung up")?;
        if let ToCli::Session(ToClient::Status { computer, runs, .. }) = message
        {
            println!("computer  {computer:?}");
            for run in runs {
                let Run { chat, state, error } = run;
                let error = error.map(|e| format!(": {e}")).unwrap_or_default();
                let error = helpers::shown(&error);
                println!("running   {chat} {state:?}{error}");
            }
            return Ok(());
        }
    }
}

/// `lexebot pair`.
pub async fn pair(socket: &Path) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    conn.send(LocalRequest::Pair).await?;
    let (code, expires_at) = conn
        .reply(|reply| match reply {
            LocalReply::PairCode { code, expires_at } =>
                Some((code.clone(), *expires_at)),
            _ => None,
        })
        .await?;
    let minutes = expires_at.saturating_sub(time::now_secs()) / 60;
    println!("Pairing code: {}", helpers::shown(&code));
    println!("Type it on the new device within {minutes} minutes.");
    Ok(())
}

/// `lexebot folders`: the folders shared with the agent, its own first.
pub async fn folders(socket: &Path) -> anyhow::Result<()> {
    let home = env::var_os("HOME").context("HOME is not set")?;
    let shared = helpers::folders(socket, LocalRequest::Folders).await?;
    for share in shared {
        let path = share.shown(Path::new(&home));
        println!("{path}  {}", share.access.shown());
    }
    Ok(())
}

/// `lexebot folders add`: shares the folder `dir` to `access`. If it is a
/// link, or holds keys or logins, only once the user types `y`, unless
/// `yes`.
pub async fn share(
    socket: &Path,
    dir: &Path,
    access: Access,
    yes: bool,
) -> anyhow::Result<()> {
    let home = env::var_os("HOME").context("HOME is not set")?;
    let named =
        Named::new(Path::new(&home), dir).map_err(anyhow::Error::msg)?;
    if !yes && !named.confirmed(&mut Terminal)? {
        bail!("Not shared");
    }

    let request = LocalRequest::Share {
        path: named.real.clone(),
        access,
    };
    let shared = helpers::folders(socket, request).await?;
    let share = shared.into_iter().find(|share| share.path == named.real);
    let share = share.context("lexebot didn't share it")?;
    let path = share.shown(Path::new(&home));
    println!("Shared {path}, to {}.", share.access.shown());
    Ok(())
}

/// `lexebot folders remove`: stops sharing the folder shared as `dir`.
pub async fn unshare(socket: &Path, dir: &Path) -> anyhow::Result<()> {
    let path = path::absolute(dir)?;
    let request = LocalRequest::Unshare { path: path.clone() };
    helpers::folders(socket, request).await?;
    println!("Stopped sharing {}.", path.display());
    Ok(())
}

/// `lexebot chats`.
pub async fn chats(socket: &Path) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    conn.send(LocalRequest::Chats).await?;
    let mut chats = conn
        .reply(|reply| match reply {
            LocalReply::Chats { chats } => Some(chats.clone()),
            _ => None,
        })
        .await?;
    chats.sort_by_key(|chat| Reverse(chat.updated));
    for chat in chats {
        let here = if chat.home == conn.about.home {
            ""
        } else {
            " (another home)"
        };
        let running = if chat.running { " [running]" } else { "" };
        let ChatSummary { chat, title, .. } = chat;
        let title = helpers::shown(&title);
        println!("{chat}  {title}{here}{running}");
    }
    Ok(())
}

/// `lexebot logs`: the daemon's log, followed.
pub async fn logs(socket: &Path) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    conn.send(LocalRequest::Logs).await?;
    while let Some(line) = conn.recv().await? {
        match line {
            ToCli::Local(LocalReply::Log { line }) =>
                println!("{}", helpers::shown(&line)),
            ToCli::Local(LocalReply::Error { message }) =>
                bail!("{}", helpers::shown(&message)),
            _ => (),
        }
    }
    Ok(())
}

/// `lexebot send`: sends `text` to `chat`, or to a new chat, and prints the
/// reply as it streams, until the home answers.
pub async fn send(
    socket: &Path,
    chat: Option<ChatId>,
    text: String,
) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    let (to, request) = Connection::message(chat, text);
    conn.send(ToHome::Watch { chat: Some(to) }).await?;
    let re = conn.submit(chat, request).await?;
    let chat = to;
    let mut view = View::new(Some(chat));
    view.mine.insert(re);
    loop {
        match conn.recv().await?.context("lexebot hung up")? {
            ToCli::Local(LocalReply::Answered {
                re: answered,
                outcome,
            }) if answered == re => {
                let nodes = conn.path(chat).await?;
                view.show_new(&nodes);
                view.end_line();
                return match helpers::why_ended(&outcome) {
                    Some(why) => bail!("{why}"),
                    None => Ok(()),
                };
            }
            ToCli::Session(message) => view.take(&mut conn, message).await?,
            _ => (),
        }
    }
}

/// `lexebot chat`: a chat in the terminal, `chat` or a new one.
pub async fn chat(socket: &Path, chat: Option<ChatId>) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    let mut chat = chat;
    let mut view = View::new(chat);
    conn.send(ToHome::Watch { chat }).await?;
    if let Some(chat) = chat {
        let nodes = conn.path(chat).await?;
        view.show_new(&nodes);
    }
    println!("Type a message; /stop, /approve, /deny or /quit.");
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    loop {
        tokio::select! {
            line = stdin.next_line() => {
                let Some(line) = line? else { return Ok(()) };
                let line = line.trim();
                match (line, chat) {
                    ("", _) => (),
                    ("/quit", _) => return Ok(()),
                    ("/stop", Some(chat)) =>
                        conn.send(ToHome::Stop { chat, turn: None }).await?,
                    ("/approve" | "/deny", Some(chat)) =>
                        conn.approve(chat, line == "/approve").await?,
                    (text, _) => {
                        let (to, request) =
                            Connection::message(chat, text.to_owned());
                        if chat.is_none() {
                            view.chat = Some(to);
                            conn.send(ToHome::Watch { chat: Some(to) }).await?;
                        }
                        let re = conn.submit(chat, request).await?;
                        chat = Some(to);
                        view.mine.insert(re);
                    }
                }
            }
            line = conn.recv() => match line?.context("lexebot hung up")? {
                ToCli::Session(message) => view.take(&mut conn, message).await?,
                ToCli::Local(LocalReply::Answered { outcome, .. }) => {
                    if let Some(why) = helpers::why_ended(&outcome) {
                        view.end_line();
                        println!("! {why}");
                    }
                }
                _ => (),
            },
        }
    }
}

/// A chat as the terminal shows it: each node once, and the reply's text
/// as it streams.
struct View {
    /// None until a new chat's first message.
    chat: Option<ChatId>,
    /// The requests sent from here, whose messages the terminal shows as
    /// typed.
    mine: BTreeSet<RecordRef>,
    shown: BTreeSet<NodeId>,
    /// The item whose text is being printed.
    streaming: Option<NodeId>,
}

impl View {
    fn new(chat: Option<ChatId>) -> Self {
        Self {
            chat,
            mine: BTreeSet::new(),
            shown: BTreeSet::new(),
            streaming: None,
        }
    }

    async fn take(
        &mut self,
        conn: &mut Connection,
        message: ToClient,
    ) -> anyhow::Result<()> {
        match message {
            ToClient::Delta {
                chat,
                item,
                field: DeltaField::Text,
                text,
            } if Some(chat) == self.chat => {
                if self.streaming != Some(item) {
                    self.end_line();
                    print!("bot: ");
                    self.streaming = Some(item);
                }
                print!("{}", helpers::shown(&text));
                let _ = io::stdout().flush();
            }
            ToClient::Item { chat, node } if Some(chat) == self.chat => {
                if self.streaming == Some(node) {
                    self.shown.insert(node);
                }
                let nodes = conn.path(chat).await?;
                self.show_new(&nodes);
            }
            ToClient::Run(run) if Some(run.chat) == self.chat =>
                match run.state {
                    RunState::WaitingApproval => {
                        self.end_line();
                        println!("(waiting for /approve or /deny)");
                    }
                    RunState::Idle => self.end_line(),
                    _ => (),
                },
            _ => (),
        }
        Ok(())
    }

    /// Prints the nodes not yet shown.
    fn show_new(&mut self, nodes: &[Node]) {
        for node in nodes {
            if !self.shown.insert(node.id) {
                continue;
            }
            if self.streaming == Some(node.id) {
                continue;
            }
            self.end_line();
            let shown = helpers::shown;
            match &node.payload {
                Payload::User { from: Some(re), .. }
                    if self.mine.contains(re) =>
                    (),
                Payload::User { text, .. } => println!("you: {}", shown(text)),
                Payload::Assistant { text, .. } =>
                    println!("bot: {}", shown(text)),
                Payload::ToolCall {
                    name, input, gate, ..
                } => {
                    let gated = if gate.is_some() {
                        " (needs approval)"
                    } else {
                        ""
                    };
                    println!("[{} {}]{gated}", shown(name), shown(input));
                }
                Payload::Approval { allow, .. } => {
                    let verdict = if *allow { "allowed" } else { "denied" };
                    println!("[{verdict}]");
                }
                Payload::ToolResult {
                    output, is_error, ..
                } => {
                    let text = output
                        .iter()
                        .filter_map(|part| match part {
                            Part::Text { text } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("");
                    let label = if *is_error { "error" } else { "result" };
                    println!("[{label}] {}", shown(text.trim_end()));
                }
                Payload::Summary { text } =>
                    println!("[summary] {}", shown(text)),
                Payload::Effect { what, .. } =>
                    println!("[effect] {}", shown(what)),
                Payload::Unknown => (),
            }
        }
    }

    fn end_line(&mut self) {
        if self.streaming.take().is_some() {
            println!();
        }
    }
}

mod helpers {
    use super::*;

    /// Whether the backend refuses the home key `kept` signs in with as one
    /// it doesn't know, as once a device removed this machine from the
    /// account. A machine that keeps `A` hasn't registered its key yet.
    pub(super) async fn removed(config: &HomeConfig, kept: &Kept) -> bool {
        if !matches!(kept, Kept::Keys { .. }) {
            return false;
        }
        let backend = Backend::new(&config.backend_url, kept.reader_key());
        let signed_in =
            tokio::time::timeout(Duration::from_secs(10), backend.sign_in());
        matches!(signed_in.await, Ok(Err(e)) if e.is_unknown_key())
    }

    /// Installs service `name`, or the platform's default, in place of the
    /// home's earlier one, which it records, as `lexebot install` and
    /// `login` do. Where no manager runs a service, it installs none, and
    /// says why.
    pub(super) fn install(
        state_dir: &Path,
        name: Option<String>,
    ) -> anyhow::Result<Result<(), NoManager>> {
        start::ensure_socket_fits(state_dir)?;
        start::read_machine_config(state_dir)?;
        let service = Service::new(name)?;
        // One service runs a home.
        let earlier = Service::of(state_dir, None)?;
        if earlier.name != service.name && earlier.uninstall(state_dir)? {
            println!("Removed the home's earlier service, {}.", earlier.name);
        }
        if let Err(none) = service.install(&Unit::this(state_dir)?)? {
            return Ok(Err(none));
        }
        service.record(state_dir)?;
        let name = &service.name;
        println!(
            "Installed {name}: lexebot runs whenever you are logged in here,"
        );
        println!("and starts again if it fails.");
        Ok(Ok(()))
    }

    /// What login says where `why` says why no service runs the home at
    /// `state_dir`: how to start it instead.
    pub(super) fn start_it(
        why: &str,
        state_dir: &Path,
    ) -> anyhow::Result<String> {
        let command = Unit::this(state_dir)?.command();
        Ok(start_words(why, &command))
    }

    /// [`start_it`]'s words, for `command`.
    pub(super) fn start_words(why: &str, command: &str) -> String {
        format!(
            "{why}, so lexebot isn't\n\
             started for you. Start it yourself, and keep it running:\n\
             \n  {command}\n"
        )
    }

    /// Removes the home's `service` and stops the `lexebot` that runs it, if
    /// any, so that nothing runs as the home once it is gone. Returns the
    /// lock that proves it, to hold until then.
    pub(super) async fn stop_home(
        service: &Service,
        state_dir: &Path,
    ) -> anyhow::Result<RunLock> {
        /// How long a `lexebot` has to stop once asked to.
        const STOP_PATIENCE: Duration = Duration::from_secs(30);

        let name = &service.name;
        match service.uninstall(state_dir) {
            Ok(true) => println!("Removed the service {name}."),
            Ok(false) => (),
            // The home stops all the same, leaving the service for the user
            // to remove once systemd answers.
            Err(e) if e.is::<NoAnswer>() =>
                print!("{}", left_words(&e, name, &service.removal()?)),
            Err(e) => return Err(e),
        }
        local::stop_daemon(state_dir, STOP_PATIENCE, |pid| {
            println!("Stopping lexebot (pid {pid}).");
            // SAFETY: Only sends a signal.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
        })
        .await
    }

    /// What logout says where `unanswered` left service `name` installed,
    /// perhaps: how to remove it, by its `removal` commands.
    pub(super) fn left_words(
        unanswered: &anyhow::Error,
        name: &str,
        removal: &[String; 2],
    ) -> String {
        let [stop, remove] = removal;
        format!(
            "{unanswered}, so\n\
             the service {name} may still be installed. Once systemd\n\
             answers, remove it:\n\
             \n  {stop}\n  {remove}\n\n"
        )
    }

    /// Sends `request` to `lexebot` at `socket`, and returns the folders
    /// shared once it is done.
    pub(super) async fn folders(
        socket: &Path,
        request: LocalRequest,
    ) -> anyhow::Result<Vec<Share>> {
        let mut conn = Connection::open(socket).await?;
        conn.send(request).await?;
        conn.reply(|reply| match reply {
            LocalReply::Folders { shared } => Some(shared.clone()),
            _ => None,
        })
        .await
    }

    /// Asks the terminal for a line, after `prompt`.
    pub(super) fn ask(prompt: &str) -> anyhow::Result<String> {
        let mut tty = tty()?;
        write!(tty, "{prompt}")?;
        let mut line = String::new();
        io::BufReader::new(tty).read_line(&mut line)?;
        Ok(line.trim().to_owned())
    }

    /// `text` as a QR code of Unicode half blocks, two rows of modules to a
    /// line, black on white whatever the terminal's colors; none unless
    /// stdout is a terminal.
    pub(super) fn qr_code(text: &str) -> Option<String> {
        /// The light modules a reader needs around the code.
        const QUIET: usize = 4;

        if !io::stdout().is_terminal() {
            return None;
        }
        let qr = QRBuilder::new(text).ecl(ECL::M).build().ok()?;
        let size = qr.size;
        // Whether the module at `row` and `col` of the code with its quiet
        // zone is dark: a coordinate in the zone wraps past `size`.
        let dark = |row: usize, col: usize| {
            let (row, col) = (row.wrapping_sub(QUIET), col.wrapping_sub(QUIET));
            row < size && col < size && qr.data[row * size + col].value()
        };
        let side = size + 2 * QUIET;
        let mut drawn = String::new();
        for row in (0..side).step_by(2) {
            drawn.push_str("\x1b[30;107m");
            for col in 0..side {
                drawn.push(match (dark(row, col), dark(row + 1, col)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                });
            }
            drawn.push_str("\x1b[0m\n");
        }
        Some(drawn)
    }

    /// Offers to keep the home running once its user logs out, as Linux
    /// stops a user's services then, unless `loginctl enable-linger`.
    pub(super) fn offer_linger() -> anyhow::Result<()> {
        let prompt =
            "Keep it running after you log out of this computer? [y/N] ";
        let typed = ask(prompt)?;
        if !matches!(typed.to_lowercase().as_str(), "y" | "yes") {
            return Ok(());
        }
        let status = process::Command::new("loginctl")
            .arg("enable-linger")
            .status()
            .context("Failed to run loginctl")?;
        anyhow::ensure!(status.success(), "loginctl enable-linger {status}");
        Ok(())
    }

    /// Asks the terminal for the account's password, without echoing it.
    pub(super) fn ask_password() -> anyhow::Result<SecretString> {
        // For a clear error where there is no terminal; rpassword's is vague.
        tty()?;
        let password = rpassword::prompt_password("Password: ")?;
        Ok(SecretString::new(password))
    }

    /// The terminal, which `login` and `logout` take secrets from, never
    /// arguments or the environment.
    fn tty() -> anyhow::Result<File> {
        File::options()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .context(
                "lexebot asks for the password on a terminal, and has none",
            )
    }

    /// Says where the turns go: through `tinfoil-proxy` once it has checked
    /// Tinfoil's enclave, as `enclave` says, or else to the provider
    /// `config` names.
    pub(super) fn print_enclave(enclave: Option<&State>, config: &HomeConfig) {
        let Some(state) = enclave else {
            let provider = config.provider_url.as_deref().unwrap_or_default();
            let provider = shown(provider);
            println!("model     {provider}, unchecked");
            return;
        };
        match state {
            State::Ready { version, .. } => {
                let version = shown(version);
                println!(
                    "model     Tinfoil's enclave is checked by tinfoil-proxy \
                     {version}"
                );
            }
            State::Starting => println!(
                "model     tinfoil-proxy is checking Tinfoil's enclave"
            ),
            State::Failed(why) => {
                let why = shown(why);
                println!(
                    "MODEL     Tinfoil's enclave couldn't be checked: {why}"
                );
                println!("          so each turn fails");
            }
        }
    }

    /// Why a turn that ended with `outcome` ended early, for the terminal:
    /// why it failed, or the agent's words for a turn stopped at its bound.
    pub(super) fn why_ended(outcome: &Outcome) -> Option<String> {
        match outcome {
            Outcome::Failed { message } => Some(shown(message).into_owned()),
            Outcome::Steps { steps } =>
                Some(HarnessError::Steps(*steps as usize).to_string()),
            _ => None,
        }
    }

    /// `text` as the terminal may show it: newlines and tabs as they are,
    /// and every other control character as its escape, so that no text
    /// from the model, a tool, a title or the daemon can drive the
    /// terminal.
    pub(super) fn shown(text: &str) -> Cow<'_, str> {
        let drives = |c: char| c.is_control() && c != '\n' && c != '\t';
        if !text.chars().any(drives) {
            return Cow::Borrowed(text);
        }
        let mut shown = String::with_capacity(text.len());
        for c in text.chars() {
            match drives(c) {
                true => shown.extend(c.escape_default()),
                false => shown.push(c),
            }
        }
        Cow::Owned(shown)
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        api::BotErrorKind,
        ids::{AccountNumber, HomeId, WriterId},
    };
    use lexe_byte_array::ByteArray;
    use reqwest::StatusCode;

    use super::*;
    use crate::backend::BackendError;

    /// Login's or logout's refusal as too old says to run `lexebot update`;
    /// any other error shows as it is.
    #[test]
    fn a_too_old_login_names_the_update() {
        let msg = "This lexebot is too old for lexe.bot, so update lexebot";
        let msg = msg.to_owned();
        let refused = BackendError::Api {
            status: StatusCode::UPGRADE_REQUIRED,
            said: Some((BotErrorKind::UpdateRequired.code(), msg)),
        };
        let error = anyhow::Error::new(refused).context("Failed to log in");
        let shown = format!("{:#}", reworded(error));
        let expected =
            "This lexebot is too old for lexe.bot: run `lexebot update`";
        assert_eq!(shown, expected);

        let error = anyhow!("Wrong password").context("Failed to log in");
        let shown = format!("{:#}", reworded(error));
        assert_eq!(shown, "Failed to log in: Wrong password");
    }

    /// With no manager to run the service, login says how to start the
    /// home, and why, in either case.
    #[test]
    fn login_with_no_manager_says_how_to_start() {
        let words =
            helpers::start_words(NoManager::NoSystemd.why(), "lexebot run");
        let expected = "This computer has no systemd for your user, so \
                        lexebot isn't\nstarted for you. Start it yourself, \
                        and keep it running:\n\n  lexebot run\n";
        assert_eq!(words, expected);

        let words =
            helpers::start_words(NoManager::Unreached.why(), "lexebot run");
        assert!(words.starts_with("This login has no systemd for your user"));
    }

    /// Where systemd didn't answer, logout says the service may still be
    /// installed, and how to remove it.
    #[test]
    fn logout_unanswered_says_how_to_remove() {
        let unanswered = anyhow!(
            "systemctl --user is-system-running didn't answer within 10s"
        );
        let removal = [
            "systemctl --user disable --now lexebot.service".to_owned(),
            "rm /home/u/.config/systemd/user/lexebot.service".to_owned(),
        ];
        let words = helpers::left_words(&unanswered, "lexebot", &removal);
        let expected = "systemctl --user is-system-running didn't answer \
                        within 10s, so\nthe service lexebot may still be \
                        installed. Once systemd\nanswers, remove it:\n\n  \
                        systemctl --user disable --now lexebot.service\n  \
                        rm /home/u/.config/systemd/user/lexebot.service\n\n";
        assert_eq!(words, expected);
    }

    /// Control characters show as escapes, all but newline and tab.
    #[test]
    fn untrusted_text_drives_no_terminal() {
        let shown = |text| helpers::shown(text).into_owned();
        assert_eq!(shown("plain\ttext\n"), "plain\ttext\n");
        assert!(matches!(helpers::shown("plain"), Cow::Borrowed(_)));
        assert_eq!(
            shown("\x1b[2J\x1b]52;c;aGk=\x07"),
            "\\u{1b}[2J\\u{1b}]52;c;aGk=\\u{7}"
        );
        assert_eq!(shown("a\rb\u{9b}c"), "a\\rb\\u{9b}c");
    }

    /// `lexebot login` refuses a state directory whose socket's path is too
    /// long to bind, before it makes the directory.
    #[tokio::test]
    async fn login_refuses_a_socket_path_too_long() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("d".repeat(start::LongSocket::MAX));
        // A backend that login refuses before it asks for the account, should
        // it get that far.
        let options = Login {
            backend_url: "http://app.lexe.bot".to_owned(),
            provider_url: "https://inference.example/v1".to_owned(),
            name: "Test machine".to_owned(),
        };

        let error = login(&dir, &options, VaultKind::Files).await.unwrap_err();
        assert!(error.is::<start::LongSocket>(), "{error:#}");
        assert!(!dir.exists());
    }

    /// `lexebot install` refuses a state directory whose socket's path is too
    /// long to bind.
    #[test]
    fn install_refuses_a_socket_path_too_long() {
        let temp = tempfile::tempdir().unwrap();
        // No home, so that install would fail before it installs a service,
        // should it get that far.
        let dir = temp.path().join("d".repeat(start::LongSocket::MAX));

        let name = Some("bot.lexe.test".to_owned());
        let error = install(&dir, name).unwrap_err();
        assert!(error.is::<start::LongSocket>(), "{error:#}");
    }

    /// A reply waited for keeps what came before it, such as an answer.
    #[tokio::test]
    async fn a_reply_keeps_what_came_first() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let about = About {
            home: HomeId::from_array([1; 16]),
            account: AccountNumber::new(1_234_567_894).unwrap(),
            seq: 0,
            halted: None,
            log: None,
            mode: Mode::Ask,
            sandbox_off: None,
            unauthentic: 0,
            unauthentic_last: Vec::new(),
            version: None,
            enclave: None,
        };
        let re = RecordRef {
            writer: WriterId::from_array([2; 16]),
            n: 0,
        };
        let chat = ChatId::from_array([3; 16]);
        let lines = [
            LocalReply::About(about),
            LocalReply::Answered {
                re,
                outcome: Outcome::Done,
            },
            LocalReply::Path {
                chat,
                nodes: Vec::new(),
            },
        ];
        for line in lines {
            let mut json = serde_json::to_vec(&ToCli::Local(line)).unwrap();
            json.push(b'\n');
            theirs.write_all(&json).await.unwrap();
        }

        let mut conn = Connection::on(ours).await.unwrap();
        assert!(conn.path(chat).await.unwrap().is_empty());
        let answered = conn.recv().await.unwrap().unwrap();
        let ToCli::Local(LocalReply::Answered { re: answered, .. }) = answered
        else {
            panic!("Not the answer");
        };
        assert_eq!(answered, re);
    }
}
