//! `lexe-cloud`: provision containers onto lexe.cloud hosts once they prove
//! what they run, and reach the browser in a desktop through lexe.cloud.

use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, IsTerminal, Read, Write},
    mem,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::ExitCode,
    str::FromStr,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, anyhow, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use clap::{Parser, Subcommand, ValueEnum};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::{Expect, ReleasePolicy, fetch::INTEL_PCS_URL};
use lexe_cloud_client::{
    Collateral, HostClient,
    browser::{
        self, Acted, Chunk, DEFAULT_SESSION, MAX_CHUNK, MAX_SCRIPT, MAX_SCROLL,
        MAX_UPLOAD, MAX_WAIT, MIN_PORT, PROTOCOL_VERSION, ReadStep, Reply,
        Request, Screenshot, Step, View, text,
    },
    cache::{self, Cache},
    cloud::{CloudClient, CloudError},
    desktop::{DesktopClient, Stream, Timings, Trust},
    home_dir,
    login::{self, Kept},
    port_forward,
    service::{self, Service},
};
use lexe_cloud_core::{
    api::{InviteRequest, NewInvite},
    hostd_api::{
        ContainerService, ControlToken, ProvisionRequest, ProvisionWait,
    },
    ids::{ContainerId, DataDiskId, InstanceId},
    keys::RootSecret,
    kms::{
        self, CachedKey, CertKey, KmsHostId, RecordsRequest, SealingKeyRequest,
        TargetPolicy,
    },
    log::{LogPolicy, ReleaseProof},
    release::{ReleaseManifest, VmPolicy},
};
use lexe_crypto::rng::SysRng;
use lexe_hex::hex;
use secrecy::ExposeSecret;
use serde::de::DeserializeOwned;
use tokio::net::TcpListener;
use url::Url;

/// The largest file `download` copies, unless `--max-size` says otherwise.
const MAX_DOWNLOAD: u64 = 1 << 30;

/// What a client with no pin can't know of a user's cached keys.
const NO_PIN: &str = "Without --cert-key, this client has no record of a \
    cached key. One made from another browser or app may last until it \
    expires, up to 30 days after it was made, and can only be withdrawn \
    from where it was made.";

/// lexe.cloud's API: prod's, the default.
const DEFAULT_URL: &str = "https://app.lexe.cloud";
/// Staging's API.
const STAGING_URL: &str = "https://staging.lexe.cloud";
/// The policy of each of lexe.cloud's own sites' release logs, as its images
/// build it in.
const BUILT_IN_POLICIES: [(&str, &str); 2] = [
    (
        DEFAULT_URL,
        include_str!("../../nix/hosts/prod-log-policy.json"),
    ),
    (
        STAGING_URL,
        include_str!("../../nix/hosts/staging-log-policy.json"),
    ),
];

/// The lexe-browser skill, as of this build.
const SKILL: &str = include_str!("../../../skills/lexe-browser/SKILL.md");
/// How a copy of the lexe-browser skill begins, of any version.
const SKILL_HEAD: &str = "---\nname: lexe-browser\n";

/// The most of stdin's line `login` reads: far more than a root secret.
const MAX_GIVEN_SECRET: u64 = 1024;

#[derive(Parser)]
#[command(
    name = "lexe-cloud",
    version,
    about = "Drive the browser in your lexe.cloud desktop, and start \
             desktops on verified hosts"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Keep your account's root secret on this computer, for `--url`.
    ///
    /// The `browser` commands find it there. Asks for it without showing it,
    /// or reads a line of stdin, signs in to `--url` to check that the
    /// account is there, and prints the account's public key.
    Login(LoginArgs),
    /// Remove the root secret `login` kept for `--url`.
    Logout(SiteArgs),
    /// The skill that shows an agent how to drive the browser in your
    /// desktop, as of this CLI.
    #[command(subcommand)]
    Skill(SkillCommand),
    /// Write a fresh root secret to a new file, hex, and print its
    /// account's public key.
    Keygen {
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Print the account's public key for a root secret file. No network.
    Pubkey {
        /// The root secret, hex, as `keygen` writes it.
        root_secret_file: PathBuf,
    },
    /// Start a container on a host with the user's host secret, derived from
    /// their root secret.
    Provision(ProvisionArgs),
    /// List a host's containers.
    Status(StatusArgs),
    /// Stop a container and close its volumes.
    Sleep(SleepArgs),
    /// Leave the host secret with a host's KMS, for wakes with
    /// nobody present, take it back, or read what the service did with it.
    #[command(subcommand)]
    Keys(KeysCommand),
    /// The browser in your desktop at lexe.cloud.
    ///
    /// Each step wakes your desktop and verifies it first if it needs it.
    /// A page's lines are its text and the things on it to act on, each
    /// with its reference, as `[e3]`, which a step names as `e3` or `@e3`.
    #[command(subcommand)]
    Browser(BrowserCommand),
    /// Make an invite as an admin of `--url`, and print its link.
    ///
    /// The link signs up one account that the site's sign-up would refuse,
    /// until it lapses. It is printed alone on stdout, and what it is on
    /// stderr.
    Invite(InviteArgs),
}

#[derive(clap::Args)]
struct LoginArgs {
    #[command(flatten)]
    site: SiteArgs,
    /// Replace another root secret kept for `--url`.
    #[arg(long)]
    replace: bool,
}

/// lexe.cloud, by its URL.
#[derive(Clone, clap::Args)]
struct SiteArgs {
    /// lexe.cloud's URL: prod's unless given.
    #[arg(
        long,
        value_name = "API_URL",
        env = "LEXE_CLOUD_URL",
        default_value = DEFAULT_URL
    )]
    url: String,
}

#[derive(Subcommand)]
enum SkillCommand {
    /// Write the skill to `<dir>/lexe-browser/SKILL.md`, in place of a copy
    /// of another version.
    Install {
        /// The folder of your agent's skills: `~/.claude/skills` unless
        /// given.
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Print the skill, for an agent that keeps its skills elsewhere.
    Print,
}

#[derive(Subcommand)]
enum BrowserCommand {
    /// Run the browser service, as each desktop does.
    Serve(ServeArgs),
    /// Check that the browser service in your desktop answers. Prints the
    /// service's version.
    Ping(CallArgs),
    /// Go to a page in the session's tab, opening one if it has none, and
    /// wait for it to load. Prints its title and address.
    Open {
        /// The page's address; `https://` if it names no scheme.
        #[arg(value_name = "URL")]
        address: String,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Go back a page in the session's tab.
    Back(StepArgs),
    /// Go forward a page in the session's tab.
    Forward(StepArgs),
    /// Load the page anew.
    Reload(StepArgs),
    /// Print the page's lines.
    Snapshot(ReadArgs),
    /// Print the page's lines, or those that hold a text.
    Read(ReadArgs),
    /// Print what a thing on the page holds.
    #[command(subcommand)]
    Get(GetCommand),
    /// Click a thing. Prints the page it went to, or the lines that
    /// changed.
    Click {
        /// The thing's reference, as the page's lines show it: `e3`.
        reference: Reference,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Move the mouse onto a thing, as for a menu that opens under it.
    Hover {
        /// The thing's reference, as the page's lines show it: `e3`.
        reference: Reference,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Drag a thing onto another with the mouse. Both must show at once.
    Drag {
        /// The thing's reference, as the page's lines show it: `e3`.
        from: Reference,
        /// The reference of the thing to drop it on.
        to: Reference,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Check a checkbox, radio button or switch, unless it is checked.
    Check {
        /// Its reference, as the page's lines show it: `e3`.
        reference: Reference,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Uncheck a checkbox or switch, unless it is unchecked.
    Uncheck {
        /// Its reference, as the page's lines show it: `e3`.
        reference: Reference,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Replace what a field holds with a text.
    Fill(FillArgs),
    /// Not yet: `fill` replaces what a field holds, and nothing adds to it
    /// yet.
    Type {
        /// Whatever is given, which only gets the line saying so.
        #[arg(
            hide = true,
            num_args = 0..,
            allow_hyphen_values = true,
            trailing_var_arg = true
        )]
        given: Vec<String>,
    },
    /// Press a key, to what has the focus: Enter, Escape, Tab, Shift+Tab,
    /// an arrow (ArrowUp), PageUp, PageDown, Home, End, Backspace, Delete
    /// or Space.
    Press {
        /// The key, by its name above.
        key: String,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Choose an option of a list, by the text it shows.
    Select {
        /// The list's reference, as the page's lines show it: `e3`.
        reference: Reference,
        /// The option, by the text it shows.
        option: String,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Scroll the page, or what holds a thing, with the mouse's wheel.
    Scroll(ScrollArgs),
    /// Take a picture of the page, as a PNG, and print where it went.
    Screenshot {
        /// The file to write, which must not exist; else a new one in the
        /// temporary folder.
        path: Option<PathBuf>,
        /// The whole page, to its first 4,096 pixels across and 16,384 down,
        /// rather than what shows.
        #[arg(long)]
        full: bool,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Run a script in the page, and print what it gives: a string as it
    /// is, anything else as JSON.
    Eval(EvalArgs),
    /// Put a file from this computer into a file field, or into the file
    /// chooser a click on a thing opens. The page sees the file's name.
    Upload {
        /// The thing's reference, as the page's lines show it: `e3`.
        reference: Reference,
        /// The file, of 16 MiB at most.
        file: PathBuf,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Copy a file the browser downloaded, from the Downloads folder in
    /// your desktop to this computer, and print where it went.
    Download {
        /// The file's name, as the path a step printed for it ends.
        name: String,
        /// The file to write, which must not exist; else `<name>` here.
        path: Option<PathBuf>,
        /// The largest file to copy, in bytes: 1 GiB by default.
        #[arg(long, default_value_t = MAX_DOWNLOAD)]
        max_size: u64,
        #[command(flatten)]
        step: StepArgs,
    },
    /// The browser's tabs: each session uses one.
    #[command(subcommand)]
    Tab(TabCommand),
    /// Wait for a text on the page, its load, a selector's match, or a
    /// time.
    Wait(WaitArgs),
    /// Let the browser in your desktop reach servers on this computer: a
    /// connection to a port on localhost there reaches the same port on
    /// localhost here. Runs until Ctrl-C, or until the desktop sleeps,
    /// which it doesn't keep awake.
    PortForward(PortForwardArgs),
}

#[derive(clap::Args)]
struct ServeArgs {
    /// The address to listen on.
    #[arg(long)]
    listen: SocketAddr,
    /// The browser's command, on the `PATH`.
    #[arg(long, env = "LEXE_CLOUD_BROWSER", default_value = "brave")]
    browser: String,
    /// The X display the browser shows on: the desktop's.
    #[arg(long, env = "LEXE_CLOUD_BROWSER_DISPLAY", default_value = ":1")]
    display: String,
}

/// The ports a port-forward forwards, and the desktop it forwards them to.
#[derive(clap::Args)]
struct PortForwardArgs {
    /// The ports, 1 to 8 of them, each 1024 or above.
    #[arg(
        required = true,
        value_parser = clap::value_parser!(u16).range(i64::from(MIN_PORT)..),
    )]
    ports: Vec<u16>,
    #[command(flatten)]
    desktop: DesktopArgs,
}

/// Where a call goes, and how its answer prints.
#[derive(Clone, clap::Args)]
struct CallArgs {
    #[command(flatten)]
    desktop: DesktopArgs,
    /// Print the answer as JSON, as the service gave it.
    #[arg(long)]
    json: bool,
    /// Print how long each part took, on stderr.
    #[arg(long)]
    timing: bool,
}

/// A step's call, and the session it is taken in.
#[derive(Clone, clap::Args)]
struct StepArgs {
    #[command(flatten)]
    call: CallArgs,
    /// The browser session, by name: each has a tab of its own.
    #[arg(
        long,
        env = "LEXE_CLOUD_BROWSER_SESSION",
        default_value = DEFAULT_SESSION,
        value_parser = parse_session,
    )]
    session: String,
}

/// Which of the page's lines print.
#[derive(clap::Args)]
struct ReadArgs {
    /// Only the things to act on, under their headings and parts.
    #[arg(short, long)]
    interactive: bool,
    /// Only the lines that hold this text, ignoring case, each after its
    /// number.
    #[arg(long)]
    find: Option<String>,
    /// From this line on, as a read that stopped short says.
    #[arg(long)]
    from: Option<usize>,
    #[command(flatten)]
    step: StepArgs,
}

#[derive(Subcommand)]
enum GetCommand {
    /// Print a thing's line, and the lines under it.
    Text {
        /// The thing's reference, as the page's lines show it: `e3`.
        reference: Reference,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Print the page's title.
    Title(StepArgs),
    /// Print the page's address.
    Url(StepArgs),
}

#[derive(clap::Args)]
struct FillArgs {
    /// The field's reference, as the page's lines show it: `e3`.
    reference: Reference,
    /// What the field is to hold.
    text: String,
    /// Press Enter after.
    #[arg(long)]
    enter: bool,
    #[command(flatten)]
    step: StepArgs,
}

#[derive(clap::Args)]
struct EvalArgs {
    /// The script, as JavaScript: its last expression is what it gives,
    /// once a promise it gives settles.
    #[arg(required_unless_present = "stdin", conflicts_with = "stdin")]
    script: Option<String>,
    /// Read the script from stdin.
    #[arg(long)]
    stdin: bool,
    #[command(flatten)]
    step: StepArgs,
}

/// Which way a scroll goes, and how far.
#[derive(clap::Args)]
struct ScrollArgs {
    /// Which way to go on the page.
    direction: Direction,
    /// How far, in pixels.
    #[arg(
        default_value_t = 300,
        value_parser = clap::value_parser!(i32).range(1..=i64::from(MAX_SCROLL)),
    )]
    pixels: i32,
    /// Scroll with the mouse over this thing, as for a panel that scrolls on
    /// its own, rather than over the page's middle.
    #[arg(long = "in", value_name = "REFERENCE")]
    over: Option<Reference>,
    #[command(flatten)]
    step: StepArgs,
}

#[derive(Copy, Clone, ValueEnum)]
enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Subcommand)]
enum TabCommand {
    /// List the tabs, by number.
    List(StepArgs),
    /// Open a new tab, the session's from now on, and go to a page in it if
    /// one is given.
    New {
        /// The page's address; `https://` if it names no scheme.
        #[arg(value_name = "URL")]
        address: Option<String>,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Make a tab the session's, and print its page.
    Switch {
        /// The tab's number, as `tab list` prints it: `2` or `t2`.
        number: TabNumber,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Close a tab, and list those left.
    Close {
        /// The tab's number, as `tab list` prints it: `2` or `t2`.
        number: TabNumber,
        #[command(flatten)]
        step: StepArgs,
    },
}

/// What a wait waits for: a text on the page, its load, a selector's match,
/// or a time.
#[derive(clap::Args)]
struct WaitArgs {
    /// Wait this many milliseconds, here, taking no step.
    #[arg(
        required_unless_present_any = ["text", "load", "selector"],
        conflicts_with_all = ["text", "load", "selector"],
        value_parser = parse_wait_ms,
    )]
    ms: Option<u32>,
    /// Wait until a line of the page holds this text, ignoring case, and
    /// print those lines.
    #[arg(long, conflicts_with_all = ["load", "selector"])]
    text: Option<String>,
    /// Wait until the page has loaded, then gone quiet, and print its title
    /// and address.
    #[arg(long, conflicts_with = "selector")]
    load: bool,
    /// Wait until this CSS selector matches on the page, and print its
    /// title and address.
    #[arg(long)]
    selector: Option<String>,
    /// How long to wait for the text, the load or the selector, in
    /// milliseconds.
    #[arg(long, default_value = "25000", value_parser = parse_wait_ms)]
    timeout: u32,
    /// Taken by a time too, which waits here, so that every `browser`
    /// command takes the same flags.
    #[command(flatten)]
    step: StepArgs,
}

/// A thing's reference, as `e3`: `@e3` and `[e3]` name it too.
#[derive(Clone)]
struct Reference(String);

/// A tab's number, as `2`: `t2` names it too.
#[derive(Clone, Copy)]
struct TabNumber(u32);

/// Your account at lexe.cloud, by its root secret.
#[derive(Clone, clap::Args)]
struct AccountArgs {
    #[command(flatten)]
    site: SiteArgs,
    /// A file holding your root secret, hex, as `keygen` writes it: the one
    /// `login` kept for `--url` unless given. The environment variable holds
    /// the file's path, not the secret.
    #[arg(long, env = "LEXE_CLOUD_ROOT_SECRET_FILE")]
    root_secret_file: Option<PathBuf>,
}

/// Your desktop at lexe.cloud, and what its host must prove.
#[derive(Clone, clap::Args)]
struct DesktopArgs {
    #[command(flatten)]
    account: AccountArgs,
    /// The release log's policy (`policy.json`) that your desktop's host
    /// must prove its release by: built in for prod's URL and staging's,
    /// and needed for any other. The environment variable holds the file's
    /// path, not the policy.
    #[arg(long, env = "LEXE_CLOUD_LOG_POLICY")]
    log_policy: Option<PathBuf>,
    /// Trust a development host's fake evidence, which proves nothing. Only
    /// with a loopback `--url`.
    #[arg(long, conflicts_with = "log_policy")]
    allow_fake_host: bool,
    /// Require a fresh measured reservation on this boot for every open.
    #[arg(long, conflicts_with = "allow_fake_host")]
    require_admission: bool,
}

#[derive(clap::Args)]
struct InviteArgs {
    #[command(flatten)]
    account: AccountArgs,
    /// Whom the invite is for, as `/admin` lists it.
    #[arg(long)]
    note: Option<String>,
}

#[derive(Subcommand)]
enum KeysCommand {
    /// Cache the host secret for a desktop, in place of any cached key there.
    /// Prints the KMS host's identity, which `withdraw` and `records` take,
    /// and the cached key as the KMS host holds it.
    #[command(alias = "deposit")]
    Cache(CacheArgs),
    /// Withdraw the cached key from the KMS host that holds it.
    Withdraw(PinnedKmsHostArgs),
    /// Print the cached key and the record of its releases, from the KMS host
    /// that holds it.
    Records(PinnedKmsHostArgs),
    /// Print the links of the handoffs that moved cached keys to a KMS host,
    /// then its own, once it has handed off.
    Handoffs(HostArgs),
}

/// A KMS host, and the user whose cached key it is.
#[derive(clap::Args)]
struct KmsHostArgs {
    #[command(flatten)]
    host: HostArgs,
    /// The user's root secret, hex, as `keygen` writes it.
    #[arg(long)]
    root_secret_file: PathBuf,
}

/// The KMS host that holds the cached key, as `keys cache` printed it.
#[derive(clap::Args)]
struct PinnedKmsHostArgs {
    #[command(flatten)]
    kms_host: KmsHostArgs,
    /// Its certificate key, as `keys cache` printed it, or its SPKI in
    /// hex: new at every start of its hostd, so it names the very process
    /// that holds the cached key, or handed it off to a host its links lead
    /// to. Without it, the host is any KMS host, and a cached key made
    /// elsewhere is beyond reach.
    #[arg(long)]
    cert_key: Option<String>,
}

#[derive(clap::Args)]
struct CacheArgs {
    #[command(flatten)]
    kms_host: KmsHostArgs,
    /// The release log's policy (`policy.json`) the KMS must
    /// release by.
    #[arg(long)]
    log_policy: PathBuf,
    /// The desktop the host secret may be released for.
    #[arg(long)]
    instance_id: InstanceId,
    #[arg(long)]
    data_disk_id: DataDiskId,
    /// A container service of the hosts' to run for the container, by name.
    #[arg(long)]
    service: Option<String>,
    /// The service's config, a JSON file; `null` without one.
    #[arg(long, requires = "service")]
    service_config: Option<PathBuf>,
}

/// A host, and what it must prove before the client talks to it.
#[derive(clap::Args)]
struct HostArgs {
    #[command(flatten)]
    endpoint: EndpointArgs,
    /// The release manifest (`releases.json`) whose releases to trust.
    #[arg(long)]
    manifest: PathBuf,
    /// Also trust debug releases. Development only.
    #[arg(long)]
    allow_debug: bool,
}

#[derive(clap::Args)]
struct EndpointArgs {
    /// hostd's URL, e.g. `https://10.3.1.7:7443`.
    url: String,
    /// Collateral from `lexe-cloud-attest fetch-collateral`, instead of
    /// fetching it.
    #[arg(long, conflicts_with = "pccs")]
    collateral: Option<PathBuf>,
    /// The PCS or PCCS to fetch collateral from.
    #[arg(long, default_value = INTEL_PCS_URL)]
    pccs: String,
}

#[derive(clap::Args)]
struct ProvisionArgs {
    #[command(flatten)]
    endpoint: EndpointArgs,
    /// Legacy provisioning without a measured reservation.
    #[arg(
        long,
        required_unless_present = "release_proof",
        conflicts_with_all = ["release_proof", "log_policy", "revocations"]
    )]
    manifest: Option<PathBuf>,
    /// Also trust debug releases. Development only.
    #[arg(long, conflicts_with = "release_proof")]
    allow_debug: bool,
    /// Require a measured desktop reservation using this logged release proof.
    #[arg(long, requires = "log_policy")]
    release_proof: Option<PathBuf>,
    /// The caller's trusted release log keys, witnesses and floor.
    #[arg(long, requires = "release_proof")]
    log_policy: Option<PathBuf>,
    /// Proven revocations from `lexe-cloud-log revocations`.
    #[arg(long, requires = "release_proof")]
    revocations: Option<PathBuf>,
    /// The user's root secret, hex, as `keygen` writes it.
    #[arg(long)]
    root_secret_file: PathBuf,
    #[arg(long)]
    tenant_id: ContainerId,
    #[arg(long)]
    instance_id: InstanceId,
    #[arg(long)]
    data_disk_id: DataDiskId,
    /// The data disk was provisioned before: fail rather than have the host
    /// format a blank disk in its place.
    #[arg(long)]
    expect_existing: bool,
    /// A container service of the host's to run for the container, by name.
    #[arg(long)]
    service: Option<String>,
    /// The service's config, a JSON file; `null` without one.
    #[arg(long, requires = "service")]
    service_config: Option<PathBuf>,
    /// When the host answers: `desktop`, once the container's desktop accepts
    /// connections, or `claimed`, once the container has its slot and its
    /// service has started. Provisioning goes on to the end either way.
    #[arg(long, default_value = "desktop", value_parser = parse_wait)]
    wait: ProvisionWait,
}

#[derive(clap::Args)]
struct StatusArgs {
    #[command(flatten)]
    host: HostArgs,
    /// The host's control-plane bearer token.
    #[arg(long)]
    control_token_file: PathBuf,
}

#[derive(clap::Args)]
struct SleepArgs {
    #[command(flatten)]
    host: HostArgs,
    #[arg(long)]
    tenant_id: ContainerId,
    /// The host's control-plane bearer token.
    #[arg(long)]
    control_token_file: PathBuf,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let result = match Args::parse().command {
        Command::Login(args) => log_in(args).await,
        Command::Logout(args) => log_out(&args),
        Command::Skill(SkillCommand::Install { dir }) => install_skill(dir),
        Command::Skill(SkillCommand::Print) => {
            print!("{SKILL}");
            Ok(())
        }
        Command::Keygen { output } => keygen(&output),
        Command::Pubkey { root_secret_file } => pubkey(&root_secret_file),
        Command::Provision(args) => provision(args).await,
        Command::Status(args) => status(args).await,
        Command::Sleep(args) => sleep(args).await,
        Command::Keys(KeysCommand::Cache(args)) => cache_key(args).await,
        Command::Keys(KeysCommand::Withdraw(args)) => withdraw(args).await,
        Command::Keys(KeysCommand::Records(args)) => records(args).await,
        Command::Keys(KeysCommand::Handoffs(args)) => handoffs(args).await,
        Command::Browser(command) => browser(command).await,
        Command::Invite(args) => invite(args).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn keygen(output: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;

    let root_secret = RootSecret::from_rng(&mut SysRng::new());
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options
        .open(output)
        .with_context(|| format!("Failed to create {}", output.display()))?;
    let hex = hex::encode(root_secret.expose_secret());
    writeln!(file, "{hex}")
        .with_context(|| format!("Failed to write {}", output.display()))?;
    print_user_pk(&root_secret);
    Ok(())
}

fn pubkey(root_secret_file: &Path) -> anyhow::Result<()> {
    print_user_pk(&read_root_secret(root_secret_file)?);
    Ok(())
}

/// Prints the public key that names the root secret's account, hex, on
/// stdout. Never the secret.
fn print_user_pk(root_secret: &RootSecret) {
    let user_pk = root_secret.derive_user_pk();
    println!("{user_pk}");
}

/// Keeps the root secret a person gives where the `browser` commands find it
/// for lexe.cloud at `--url`, once the site signs its account in, as
/// [`keep_signed_in`] does, and prints the account's public key.
async fn log_in(args: LoginArgs) -> anyhow::Result<()> {
    let LoginArgs {
        site: SiteArgs { url },
        replace,
    } = args;
    let path = login::default_path(&url, env::var_os)?;
    let cache_path = cache::default_path()?;
    let root_secret = login::parse(&read_given_secret()?)?;
    let sites = [DEFAULT_URL, STAGING_URL];
    let lines =
        keep_signed_in(&url, sites, &root_secret, replace, &path, &cache_path)
            .await?;
    for line in lines {
        eprintln!("{line}");
    }
    print_user_pk(&root_secret);
    let ping = command("browser ping", &url);
    eprintln!("Next, `{ping}` checks that your desktop answers.");
    Ok(())
}

/// Signs in to lexe.cloud at `url` with `root_secret`'s user key, then keeps
/// `root_secret` at `path`, and the token in the cache at `cache_path`, for
/// the next step: the lines that say what it did. Another root secret kept
/// at `path` is refused before any request, unless `replace`.
///
/// A site with no account for the root secret keeps nothing. If `url` is one
/// of lexe.cloud's own `sites`, the other is asked too, and the error names
/// it if it signs the account in. A site that can't be asked, or refuses the
/// sign-in for another reason, gets a warning, and the root secret is kept:
/// a login never fails for the network's sake.
async fn keep_signed_in(
    url: &str,
    sites: [&str; 2],
    root_secret: &RootSecret,
    replace: bool,
    path: &Path,
    cache_path: &Path,
) -> anyhow::Result<Vec<String>> {
    let shown = path.display();
    let kept = login::kept(path, root_secret)?;
    if kept == Kept::Other && !replace {
        let again = command("login --replace", url);
        bail!(
            "{shown} holds another root secret: `{again}` puts this one in \
             its place"
        );
    }

    let cloud = CloudClient::new(url)?;
    let site = cloud.site().as_str();
    let user_key = root_secret.derive_user_key_pair();
    let mut lines = Vec::new();
    let token = match cloud.sign_in(&user_key).await {
        Ok(token) => {
            lines.push(format!("Signed in to {site}"));
            Some(token)
        }
        Err(e) if e.status() == Some(404) => {
            let none = cloud.sign_in_failed(e);
            // A request signed for the other site, whose token is dropped.
            if let Some(other) = other_site(url, sites) {
                let other_cloud = CloudClient::new(other)?;
                if other_cloud.sign_in(&user_key).await.is_ok() {
                    let other_name = other_cloud.site().as_str();
                    let run = command("login", other);
                    bail!(
                        "{none}, so it wasn't saved. {other_name} has one: \
                         run `{run}`"
                    );
                }
            }
            bail!("{none}, so it wasn't saved");
        }
        Err(e) if unanswered(&e) => {
            let ping = command("browser ping", url);
            lines.push(format!(
                "warning: Couldn't check the account at {site}: {e:#}. \
                 `{ping}` checks it later"
            ));
            None
        }
        Err(e) => {
            lines.push(format!(
                "warning: {site} refused to sign the account in: {e}"
            ));
            None
        }
    };

    let saved = match kept {
        Kept::Nothing => {
            login::write(path, root_secret)?;
            format!("Saved the root secret to {shown}")
        }
        Kept::Same => format!("{shown} holds this root secret already"),
        Kept::Other => {
            login::write(path, root_secret)?;
            format!("Replaced the root secret in {shown}")
        }
    };
    lines.push(saved);

    // The next step signs in no second time.
    if let Some(token) = token {
        let user_pk = root_secret.derive_user_pk().to_string();
        let account = cache::account_key(cloud.api_url(), &user_pk);
        let mut cache = Cache::load(cache_path);
        cache.set_token(&account, Some(token));
        cache.save(cache_path)?;
    }
    Ok(lines)
}

/// The other of lexe.cloud's own `sites`, if `url` is one of them.
fn other_site<'a>(url: &str, [a, b]: [&'a str; 2]) -> Option<&'a str> {
    match (same_site(url, a), same_site(url, b)) {
        (true, _) => Some(b),
        (_, true) => Some(a),
        _ => None,
    }
}

/// Whether `e`, from a sign-in, says that the site couldn't be asked: it
/// didn't answer as lexe.cloud does, or answered that it is busy or failing.
fn unanswered(e: &CloudError) -> bool {
    e.status()
        .is_none_or(|status| status == 429 || status >= 500)
}

/// The root secret a person gives: typed at a prompt that doesn't show it,
/// if stdin is a terminal, else stdin's first line.
fn read_given_secret() -> anyhow::Result<String> {
    let failed = "Failed to read the root secret";
    if io::stdin().is_terminal() {
        return rpassword::prompt_password("Root secret: ").context(failed);
    }
    let mut line = String::new();
    io::stdin()
        .lock()
        .take(MAX_GIVEN_SECRET)
        .read_line(&mut line)
        .context(failed)?;
    Ok(line)
}

/// Removes the root secret `login` kept for lexe.cloud at `--url`, and says
/// whether there was one. Never a file given by flag or variable.
fn log_out(args: &SiteArgs) -> anyhow::Result<()> {
    let path = login::default_path(&args.url, env::var_os)?;
    let shown = path.display();
    match login::remove(&path)? {
        true => println!("Removed the root secret in {shown}"),
        false => println!("There was no root secret at {shown}"),
    }
    Ok(())
}

/// Makes an invite as the admin `args` name, and prints its link alone on
/// stdout, and what it is on stderr.
async fn invite(args: InviteArgs) -> anyhow::Result<()> {
    let InviteArgs { account, note } = args;
    let root_secret = account.root_secret()?;
    let (invite, link) =
        make_invite(&account.site.url, &root_secret, note).await?;
    let days = invite.expires_at.saturating_sub(invite.created_at) / 86_400;
    let what = match &invite.note {
        Some(note) => format!("An invite for \"{note}\""),
        None => "An invite".to_owned(),
    };
    eprintln!("{what}, which signs up one account within {days} days:");
    println!("{link}");
    Ok(())
}

/// Signs in to lexe.cloud at `url` with `root_secret`, an admin's, and makes
/// an invite with `note`: the invite, and its link.
async fn make_invite(
    url: &str,
    root_secret: &RootSecret,
    note: Option<String>,
) -> anyhow::Result<(NewInvite, String)> {
    let cloud = CloudClient::new(url)?;
    let user_key = root_secret.derive_user_key_pair();
    let token = cloud
        .sign_in(&user_key)
        .await
        .map_err(|e| cloud.sign_in_failed(e))?;
    let request = InviteRequest { note };
    let site = cloud.site().as_str();
    let invite = match cloud.create_invite(&token.token, &request).await {
        // The admin API answers 404 to all but admins.
        Err(e) if e.status() == Some(404) => bail!(
            "{site} made no invite: this root secret's account is no admin \
             there, or the site makes no invites"
        ),
        made => made.with_context(|| format!("{site} made no invite"))?,
    };
    let link = invite_link(url, &invite.code)?;
    Ok((invite, link))
}

/// The link that signs up with invite `code` at lexe.cloud at `url`, as
/// `/admin` makes it: `<origin>/app#invite=<code>`.
fn invite_link(url: &str, code: &str) -> anyhow::Result<String> {
    let url = Url::parse(url)
        .with_context(|| format!("lexe.cloud's URL is malformed: {url}"))?;
    let origin = url.origin().ascii_serialization();
    Ok(format!("{origin}/app#invite={code}"))
}

/// What `skill install` found where the skill goes.
#[derive(Debug, PartialEq, Eq)]
enum Installed {
    /// Nothing.
    New,
    /// A copy of another version, which it replaced.
    Replaced,
    /// This version's copy, which it left.
    Current,
}

/// Writes the lexe-browser skill as of this build to
/// `<dir>/lexe-browser/SKILL.md`, `dir` being `~/.claude/skills` unless
/// given, and says what it did.
fn install_skill(dir: Option<PathBuf>) -> anyhow::Result<()> {
    let dir = match dir {
        Some(dir) => dir,
        None => home_dir(env::var_os)?.join(".claude/skills"),
    };
    let path = dir.join("lexe-browser/SKILL.md");
    let shown = path.display();
    match save_skill(&path)? {
        Installed::New =>
            println!("Installed the lexe-browser skill at {shown}"),
        Installed::Replaced => println!(
            "Replaced the lexe-browser skill at {shown} with this version's"
        ),
        Installed::Current =>
            println!("{shown} holds this version's lexe-browser skill already"),
    }
    Ok(())
}

/// Writes [`SKILL`] to `path`, in place of a copy of another version, and of
/// no other file.
fn save_skill(path: &Path) -> anyhow::Result<Installed> {
    let shown = path.display();
    let installed = match fs::read(path) {
        Ok(old) if old == SKILL.as_bytes() => return Ok(Installed::Current),
        Ok(old) if old.starts_with(SKILL_HEAD.as_bytes()) =>
            Installed::Replaced,
        Ok(_) => bail!(
            "{shown} is not the lexe-browser skill: move it, then install \
             again"
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Installed::New,
        Err(e) =>
            return Err(e).with_context(|| format!("Failed to read {shown}")),
    };
    let dir = path.parent().context("The skill's path has no folder")?;
    fs::create_dir_all(dir)
        .with_context(|| format!("Failed to create {}", dir.display()))?;
    fs::write(path, SKILL)
        .with_context(|| format!("Failed to write {shown}"))?;
    Ok(installed)
}

async fn provision(args: ProvisionArgs) -> anyhow::Result<()> {
    let root_secret = read_root_secret(&args.root_secret_file)?;
    let service = read_service(args.service, args.service_config.as_deref())?;

    // The host gets the root secret's host secret and user key, never `R`.
    let request = ProvisionRequest {
        expect_existing: args.expect_existing,
        service,
        wait: args.wait,
        ..ProvisionRequest::new(
            args.tenant_id,
            args.instance_id,
            args.data_disk_id,
            &root_secret,
        )
    };

    let status = match (args.manifest, args.release_proof, args.log_policy) {
        (Some(manifest), None, None) => {
            let host = HostArgs {
                endpoint: args.endpoint,
                manifest,
                allow_debug: args.allow_debug,
            };
            let host = connect(&host, Expect::AnyHost).await?;
            host.provision(&request).await
        }
        (None, Some(proof), Some(policy)) => {
            let policy = read_json::<LogPolicy>(&policy)?;
            let proof = read_json::<ReleaseProof>(&proof)?;
            let revocations = args
                .revocations
                .as_deref()
                .map(read_json::<Vec<ReleaseProof>>)
                .transpose()?
                .unwrap_or_default();
            let trust = ReleasePolicy::Logged {
                policy: &policy,
                proof: &proof,
                revocations: &revocations,
            };
            HostClient::provision_desktop(
                &args.endpoint.url,
                trust,
                args.endpoint.collateral()?,
                &request,
            )
            .await
        }
        _ => unreachable!("clap requires one source of trust"),
    }
    .context("Failed to provision")?;
    print_json(&status)
}

async fn status(args: StatusArgs) -> anyhow::Result<()> {
    let control_token = read_control_token(&args.control_token_file)?;
    let host = connect(&args.host, Expect::AnyHost).await?;
    let containers = host
        .containers(&control_token)
        .await
        .context("Failed to list containers")?;
    print_json(&containers)
}

async fn sleep(args: SleepArgs) -> anyhow::Result<()> {
    let control_token = read_control_token(&args.control_token_file)?;
    let host = connect(&args.host, Expect::AnyHost).await?;
    let container_id = &args.tenant_id;
    host.sleep(container_id, &control_token)
        .await
        .context("Failed to sleep")?;
    eprintln!("Container {container_id} sleeps");
    Ok(())
}

async fn cache_key(args: CacheArgs) -> anyhow::Result<()> {
    let root_secret = read_root_secret(&args.kms_host.root_secret_file)?;
    let cached_key = CachedKey {
        instance_id: args.instance_id,
        data_disk_id: args.data_disk_id,
        host_secret: root_secret.derive_host_secret(),
        service: read_service(args.service, args.service_config.as_deref())?,
    };
    let trusted = TargetPolicy::Log(read_json::<LogPolicy>(&args.log_policy)?);
    let cached_key = Some((&cached_key, &trusted));
    leave(&args.kms_host, None, &root_secret, cached_key).await
}

/// Checks that `host` holds the cached key: it is the KMS host whose
/// certificate key is `pinned`, hex, or the one that host's handoffs moved
/// the cached key to, which this says on stderr with the identity to pin
/// next. A signed answer counts from that host alone. Without a pin, says
/// what this client can't know.
async fn check_pinned(
    host: &HostClient,
    pinned: Option<&str>,
) -> anyhow::Result<()> {
    let Some(pinned) = pinned else {
        eprintln!("{NO_PIN}");
        return Ok(());
    };
    let pinned = parse_cert_key(pinned)?;
    if host.host_pk() == pinned.as_slice() {
        return Ok(());
    }

    let handoffs = host
        .handoffs()
        .await
        .context("Failed to read the KMS host's handoffs")?;
    let reached = kms::follow(&pinned, &handoffs.links);
    let here = |to: &KmsHostId| {
        to.cert_key.as_slice() == host.host_pk() && host.vm() == Some(&to.vm)
    };
    anyhow::ensure!(
        reached.as_ref().is_some_and(here),
        "This is not the KMS host that holds the cached key, nor one it \
         handed off to: its hostd restarted, which dropped the cached key, \
         or this is another host. The cached key lasts until it expires, at \
         the `expires_at` `keys cache` printed."
    );
    let identity = serde_json::json!({ "key_host": kms_host_id(host) });
    let identity = serde_json::to_string_pretty(&identity)?;
    eprintln!(
        "The cached key moved to this KMS host, by a handoff from the pinned \
         one. Pin this one next:\n{identity}"
    );
    Ok(())
}

/// The KMS host's identity, as `keys cache` prints it.
/// Printed under `key_host`, the old word: people and scripts read it.
fn kms_host_id(host: &HostClient) -> serde_json::Value {
    let cert_key = hex::encode(host.host_pk());
    serde_json::json!({ "cert_key": cert_key, "vm": host.vm() })
}

/// A KMS host's certificate key, as `--cert-key` takes it: the uncompressed
/// P-256 point, in hex, as `keys cache` prints it and `/app` shows it, or
/// the key's DER SPKI, which ends in it.
fn parse_cert_key(cert_key: &str) -> anyhow::Result<CertKey> {
    /// A P-256 key's SPKI, before its point.
    const SPKI_PREFIX: &str =
        "3059301306072a8648ce3d020106082a8648ce3d030107034200";
    let cert_key = cert_key.to_ascii_lowercase();
    let point = cert_key.strip_prefix(SPKI_PREFIX).unwrap_or(&cert_key);
    point
        .parse::<CertKey>()
        .context("--cert-key is not a P-256 point or SPKI, hex")
}

async fn withdraw(args: PinnedKmsHostArgs) -> anyhow::Result<()> {
    let root_secret = read_root_secret(&args.kms_host.root_secret_file)?;
    let pinned = args.cert_key.as_deref();
    leave(&args.kms_host, Some(pinned), &root_secret, None).await
}

/// Leaves a cached key with the KMS host, once it shows it releases by the
/// policy the cached key comes with, or withdraws the user's for `None` from
/// the KMS host, `pinned`, if `Some`, by its certificate key. Prints the KMS
/// host's identity, and what it then holds, as it signed it.
async fn leave(
    args: &KmsHostArgs,
    pinned: Option<Option<&str>>,
    root_secret: &RootSecret,
    cached_key: Option<(&CachedKey, &TargetPolicy)>,
) -> anyhow::Result<()> {
    let host = connect(&args.host, Expect::KmsHost).await?;
    if let Some(pinned) = pinned {
        check_pinned(&host, pinned).await?;
    }
    let request = SealingKeyRequest {
        owner: root_secret.derive_user_pk(),
        nonce: *host.nonce(),
    };
    let response = host
        .sealing_key(&request)
        .await
        .context("Failed to get a sealing key")?;
    // A withdrawal goes to any KMS host, whatever it releases by.
    let (cached_key, trusted) = match cached_key {
        Some((cached_key, trusted)) => (Some(cached_key), trusted),
        None => (None, &response.policy),
    };
    let user_key = root_secret.derive_user_key_pair();
    let rng = &mut SysRng::new();
    let host_pk = host.host_pk();
    let sealed = response
        .seal(rng, &request, host_pk, trusted, &user_key, cached_key)?;
    let answer = host
        .cache_key(&sealed)
        .await
        .context("Failed to cache the key")?;
    let state =
        response.check_answer(&request, host_pk, &answer, cached_key)?;
    print_json(&serde_json::json!({
        "key_host": kms_host_id(&host),
        "state": state,
    }))
}

async fn records(args: PinnedKmsHostArgs) -> anyhow::Result<()> {
    let root_secret = read_root_secret(&args.kms_host.root_secret_file)?;
    let host = connect(&args.kms_host.host, Expect::KmsHost).await?;
    check_pinned(&host, args.cert_key.as_deref()).await?;
    let user_key = root_secret.derive_user_key_pair();
    let request = RecordsRequest::sign(&user_key, *host.nonce());
    let response = host
        .records(&request)
        .await
        .context("Failed to read the records")?;
    print_json(&response.check(&request, host.host_pk())?)
}

async fn handoffs(args: HostArgs) -> anyhow::Result<()> {
    // Any host with a KMS lists its links.
    let host = connect(&args, Expect::AnyHost).await?;
    let handoffs = host
        .handoffs()
        .await
        .context("Failed to read the handoffs")?;
    print_json(&handoffs)
}

async fn serve(args: ServeArgs) -> anyhow::Result<()> {
    let ServeArgs {
        listen,
        browser,
        display,
    } = args;
    let service = Service::new(browser, display)?;
    let listener = TcpListener::bind(listen)
        .await
        .with_context(|| format!("Failed to listen on {listen}"))?;
    eprintln!("The browser service listens on {listen}");
    service::serve(listener, service).await
}

/// Runs a browser `command`: the service, or one step in it.
async fn browser(command: BrowserCommand) -> anyhow::Result<()> {
    let read = |args: ReadArgs| {
        let view = match args.interactive {
            true => View::Actions,
            false => View::Full,
        };
        let read = ReadStep {
            view,
            from: args.from,
            find: args.find,
            within: None,
        };
        (args.step, Step::Read(read))
    };
    let fill = |args: FillArgs| {
        let FillArgs {
            reference: Reference(reference),
            text,
            enter,
            step,
        } = args;
        let fill = Step::Fill {
            reference,
            text,
            enter,
        };
        (step, fill)
    };
    let (args, step) = match command {
        BrowserCommand::Serve(args) => return serve(args).await,
        BrowserCommand::PortForward(args) => return port_forward(args).await,
        BrowserCommand::Ping(call) => {
            let session = DEFAULT_SESSION.to_owned();
            (StepArgs { call, session }, Step::Ping)
        }
        BrowserCommand::Open { address, step } => {
            let url = web_address(address);
            (step, Step::Open { url })
        }
        BrowserCommand::Back(step) => (step, Step::Back),
        BrowserCommand::Forward(step) => (step, Step::Forward),
        BrowserCommand::Reload(step) => (step, Step::Reload),
        BrowserCommand::Snapshot(args) | BrowserCommand::Read(args) =>
            read(args),
        BrowserCommand::Get(GetCommand::Text {
            reference: Reference(within),
            step,
        }) => {
            let within = ReadStep {
                within: Some(within),
                ..ReadStep::default()
            };
            (step, Step::Read(within))
        }
        BrowserCommand::Get(GetCommand::Title(step)) =>
            return take(step, Step::Page, |_, ok| text::title(ok)).await,
        BrowserCommand::Get(GetCommand::Url(step)) =>
            return take(step, Step::Page, |_, ok| text::url(ok)).await,
        BrowserCommand::Click {
            reference: Reference(reference),
            step,
        } => (step, Step::Click { reference }),
        BrowserCommand::Hover {
            reference: Reference(reference),
            step,
        } => (step, Step::Hover { reference }),
        BrowserCommand::Drag {
            from: Reference(from),
            to: Reference(to),
            step,
        } => (step, Step::Drag { from, to }),
        BrowserCommand::Check {
            reference: Reference(reference),
            step,
        } => {
            let checked = true;
            (step, Step::Check { reference, checked })
        }
        BrowserCommand::Uncheck {
            reference: Reference(reference),
            step,
        } => {
            let checked = false;
            (step, Step::Check { reference, checked })
        }
        BrowserCommand::Fill(args) => fill(args),
        BrowserCommand::Type { given: _ } => bail!(
            "There is no `type` yet: use `fill`, which replaces what the \
             field holds"
        ),
        BrowserCommand::Press { key, step } => (step, Step::Press { key }),
        BrowserCommand::Select {
            reference: Reference(reference),
            option,
            step,
        } => (step, Step::Select { reference, option }),
        BrowserCommand::Scroll(ScrollArgs {
            direction,
            pixels,
            over,
            step,
        }) => {
            let (dx, dy) = match direction {
                Direction::Up => (0, -pixels),
                Direction::Down => (0, pixels),
                Direction::Left => (-pixels, 0),
                Direction::Right => (pixels, 0),
            };
            let reference = over.map(|Reference(reference)| reference);
            (step, Step::Scroll { reference, dx, dy })
        }
        BrowserCommand::Tab(TabCommand::List(step)) => (step, Step::Tabs),
        BrowserCommand::Tab(TabCommand::New { address, step }) => {
            let url = address.map(web_address);
            (step, Step::NewTab { url })
        }
        BrowserCommand::Tab(TabCommand::Switch {
            number: TabNumber(number),
            step,
        }) => (step, Step::Switch { number }),
        BrowserCommand::Tab(TabCommand::Close {
            number: TabNumber(number),
            step,
        }) => (step, Step::Close { number }),
        BrowserCommand::Screenshot { path, full, step } =>
            return screenshot(step, path, full).await,
        BrowserCommand::Eval(EvalArgs {
            script,
            stdin,
            step,
        }) => {
            // clap takes one of the two.
            let script = match (script, stdin) {
                (Some(script), _) => script,
                (None, _) => {
                    let what = "the script from stdin";
                    let script = read_at_most(io::stdin(), MAX_SCRIPT, what)?;
                    String::from_utf8(script)
                        .context("Failed to read the script from stdin")?
                }
            };
            (step, Step::Eval { script })
        }
        BrowserCommand::Upload {
            reference: Reference(reference),
            file,
            step,
        } => return upload(step, reference, &file).await,
        BrowserCommand::Download {
            name,
            path,
            max_size,
            step,
        } => return download(step, name, path, max_size).await,
        BrowserCommand::Wait(WaitArgs {
            ms,
            text,
            load,
            selector,
            timeout: timeout_ms,
            step,
        }) => {
            // clap takes one of the four.
            let wait = match (text, load, selector) {
                (Some(text), _, _) => Step::WaitForText { text, timeout_ms },
                (None, true, _) => Step::WaitForLoad { timeout_ms },
                (None, false, Some(selector)) => Step::WaitForSelector {
                    selector,
                    timeout_ms,
                },
                (None, false, None) => {
                    let ms =
                        Duration::from_millis(ms.unwrap_or_default().into());
                    tokio::time::sleep(ms).await;
                    return Ok(());
                }
            };
            (step, wait)
        }
    };
    take(args, step, text::answer).await
}

/// Forwards the ports `args` name in your desktop to the same ports here,
/// until Ctrl-C, which ends it well, or until the stream ends.
async fn port_forward(args: PortForwardArgs) -> anyhow::Result<()> {
    let PortForwardArgs { ports, desktop: at } = args;
    browser::check_ports(&ports).map_err(|e| anyhow!(text::error(&e)))?;
    let (mut stream, _) = desktop(&at)?.open(Stream::PortForward).await?;
    if let Err(e) = port_forward::start(&mut stream, &ports).await {
        // Why the stream ended, if it ended early.
        stream.finish().await.context("The browser stream failed")?;
        return Err(e);
    }
    for port in &ports {
        println!(
            "Forwarding localhost:{port} in your desktop to localhost:{port} \
             here."
        );
    }

    let say = &mut |line: &str| eprintln!("{line}");
    tokio::select! {
        served = port_forward::serve(stream, &ports, say) => {
            served.context("The port-forward broke")?;
            bail!(
                "The port-forward ended, as your desktop slept or moved to \
                 another host. Run it again to wake the desktop."
            )
        }
        stopped = tokio::signal::ctrl_c() =>
            stopped.context("Failed to wait for Ctrl-C"),
    }
}

/// Takes a picture of the page, as `args` say, writes it to `path`, or a
/// new file in the temporary folder, and prints where.
async fn screenshot(
    args: StepArgs,
    path: Option<PathBuf>,
    full: bool,
) -> anyhow::Result<()> {
    let Some(ok) = answer(args, Step::Screenshot { full }).await? else {
        return Ok(());
    };
    let malformed = "The browser service's answer is malformed";
    let shot = serde_json::from_value::<Screenshot>(ok).context(malformed)?;
    let png = STANDARD.decode(shot.png).context(malformed)?;
    let path = path.unwrap_or_else(|| {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        let millis = since.unwrap_or_default().as_millis();
        env::temp_dir().join(format!("lexe-cloud-screenshot-{millis}.png"))
    });
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .with_context(|| format!("Failed to create {}", path.display()))?;
    file.write_all(&png)
        .with_context(|| format!("Failed to write {}", path.display()))?;
    println!("{}", path.display());
    Ok(())
}

/// Puts `file` into what `reference` names, as `args` say, and prints what
/// the page did.
async fn upload(
    args: StepArgs,
    reference: String,
    file: &Path,
) -> anyhow::Result<()> {
    let shown = file.display();
    let name = file.file_name().and_then(|name| name.to_str());
    let name =
        name.with_context(|| format!("{shown} has no file name in UTF-8"))?;
    let opened = File::open(file);
    let opened = opened.with_context(|| format!("Failed to read {shown}"))?;
    let data = read_at_most(opened, MAX_UPLOAD, &shown.to_string())?;
    let step = Step::Upload {
        reference,
        name: name.to_owned(),
        data: STANDARD.encode(data),
    };
    let Some(ok) = answer(args, step).await? else {
        return Ok(());
    };
    let malformed = "The browser service's answer is malformed";
    let acted = serde_json::from_value::<Acted>(ok).context(malformed)?;
    print!("{}", text::acted(&acted));
    Ok(())
}

/// Copies the file `name` from the Downloads folder in your desktop to
/// `path`, or `<name>` here, a chunk a step, as `args` say, if it is
/// `max_size` bytes at most, and prints where, or that and its size as JSON
/// with `--json`.
async fn download(
    mut args: StepArgs,
    name: String,
    path: Option<PathBuf>,
    max_size: u64,
) -> anyhow::Result<()> {
    browser::check_file_name(&name)?;
    let path = path.unwrap_or_else(|| PathBuf::from(&name));
    // The chunks' answers are read here, not printed.
    let json = mem::take(&mut args.call.json);
    let malformed = "The browser service's answer is malformed";
    let fetch = async |from| {
        let name = name.clone();
        let ok = answer(args.clone(), Step::Download { name, from }).await?;
        serde_json::from_value::<Chunk>(ok.context(malformed)?)
            .context(malformed)
    };
    let size = save_download(&path, max_size, fetch).await?;
    match json {
        true => print_json(&serde_json::json!({ "path": path, "size": size }))?,
        false => println!("{}", path.display()),
    }
    Ok(())
}

/// Writes the file whose chunks `fetch` answers, by where each starts, to
/// `path`, which must not exist: its size. A file left part written is
/// removed.
async fn save_download(
    path: &Path,
    max_size: u64,
    fetch: impl AsyncFnMut(u64) -> anyhow::Result<Chunk>,
) -> anyhow::Result<u64> {
    let shown = path.display();
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("Failed to create {shown}"))?;
    let copied = copy_download(&mut file, path, max_size, fetch).await;
    if copied.is_err() {
        let _ = fs::remove_file(path);
    }
    copied
}

/// Writes the chunks `fetch` answers, in turn, to `file` at `path`: the
/// file's size, which the first chunk gives, unless it is over `max_size`.
async fn copy_download(
    file: &mut File,
    path: &Path,
    max_size: u64,
    mut fetch: impl AsyncFnMut(u64) -> anyhow::Result<Chunk>,
) -> anyhow::Result<u64> {
    let malformed = "The browser service's answer is malformed";
    let mut chunk = fetch(0).await?;
    // The first chunk's size is the file's, for the whole copy.
    let size = chunk.size;
    ensure!(
        size <= max_size,
        "The file is {size} bytes, over the limit of {max_size}: a larger \
         --max-size copies it"
    );
    let mut written = 0u64;
    loop {
        ensure!(chunk.size == size, "The file changed while it was copied");
        let data = STANDARD.decode(&chunk.data).context(malformed)?;
        // A chunk is within its bound and the file's size.
        let end = written.checked_add(data.len() as u64);
        let end = end.filter(|&end| data.len() <= MAX_CHUNK && end <= size);
        written = end.context(malformed)?;
        file.write_all(&data)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        let Some(next) = chunk.next else {
            ensure!(
                written == size,
                "The browser service ended the copy at {written} of {size} \
                 bytes"
            );
            return Ok(size);
        };
        // The next chunk starts where this one, which wasn't empty, ended.
        ensure!(next == written && !data.is_empty(), malformed);
        eprintln!("{written} of {size} bytes");
        chunk = fetch(next).await?;
    }
}

/// Takes `step` in the browser in your desktop, as `args` say, and prints
/// its answer as `print` writes it, or as JSON with `--json`: an error if it
/// failed.
async fn take(
    args: StepArgs,
    step: Step,
    print: fn(&Step, serde_json::Value) -> serde_json::Result<String>,
) -> anyhow::Result<()> {
    let Some(ok) = answer(args, step.clone()).await? else {
        return Ok(());
    };
    let text = print(&step, ok)
        .context("The browser service's answer is malformed")?;
    print!("{text}");
    Ok(())
}

/// Takes `step` in the browser in your desktop, as `args` say: its answer,
/// unless `--json` printed it, or an error if it failed.
async fn answer(
    args: StepArgs,
    step: Step,
) -> anyhow::Result<Option<serde_json::Value>> {
    let StepArgs { call, session } = args;
    let began = Instant::now();
    let desktop = desktop(&call.desktop)?;
    let (mut stream, timings) = desktop.open(Stream::Browser).await?;

    let stepped = Instant::now();
    let request = Request {
        v: PROTOCOL_VERSION,
        session,
        step,
    };
    let reply = browser::call(&mut stream, &request).await;
    let step_time = stepped.elapsed();
    // Why the stream ended, if it ended early.
    stream.finish().await.context("The browser stream failed")?;
    let reply = reply
        .context("Failed to reach the browser service")?
        .context("The browser service closed without an answer")?;
    if call.timing {
        print_timings(&timings, step_time, began.elapsed());
    }

    if call.json {
        println!("{}", serde_json::to_string(&reply)?);
    }
    match reply {
        Reply::Ok(_) if call.json => Ok(None),
        Reply::Ok(ok) => Ok(Some(ok)),
        Reply::Error(e) => bail!("{}", text::error(&e)),
    }
}

impl AccountArgs {
    /// The account's root secret: from `--root-secret-file`, else the one
    /// `login` kept for `--url`.
    fn root_secret(&self) -> anyhow::Result<RootSecret> {
        if let Some(path) = &self.root_secret_file {
            return read_root_secret(path);
        }
        let url = &self.site.url;
        let path = login::default_path(url, env::var_os)?;
        login::read(&path)?.with_context(|| {
            let (shown, run) = (path.display(), command("login", url));
            format!(
                "There is no root secret at {shown}: run `{run}` to keep \
                 yours there"
            )
        })
    }
}

/// Your desktop at lexe.cloud, as `args` name it.
fn desktop(args: &DesktopArgs) -> anyhow::Result<DesktopClient> {
    let url = &args.account.site.url;
    let root_secret = args.account.root_secret()?;
    // clap takes `--log-policy` or `--allow-fake-host`, if either.
    let trust = match (&args.log_policy, args.allow_fake_host) {
        (Some(path), _) => Trust::Log(read_json(path)?),
        (None, true) => Trust::Fake,
        (None, false) => Trust::Log(built_in_policy(url).with_context(|| {
            format!(
                "{url} has no built-in policy: give its release log's policy \
                 with --log-policy"
            )
        })?),
    };
    let cloud = CloudClient::new(url)?;
    let client =
        DesktopClient::new(cloud, root_secret, trust, cache::default_path()?)?;
    Ok(if args.require_admission {
        client.require_admission()
    } else {
        client
    })
}

/// The policy built in for the release log of lexe.cloud at `url`, if `url`
/// has the scheme, host and port of one of lexe.cloud's own sites. A policy
/// says whose releases a host may prove, so it holds at no other name.
fn built_in_policy(url: &str) -> Option<LogPolicy> {
    let (_, policy) = BUILT_IN_POLICIES
        .iter()
        .find(|(site, _)| same_site(site, url))?;
    Some(serde_json::from_str(policy).expect("A log policy"))
}

/// Whether URLs `a` and `b` have the same scheme, host and port.
fn same_site(a: &str, b: &str) -> bool {
    let origin = |url: &str| Url::parse(url).ok().map(|url| url.origin());
    origin(a).is_some_and(|a| origin(b) == Some(a))
}

/// `lexe-cloud <name>`, with `--url <url>` unless `url` is the default.
fn command(name: &str, url: &str) -> String {
    match url == DEFAULT_URL {
        true => format!("lexe-cloud {name}"),
        false => format!("lexe-cloud {name} --url {url}"),
    }
}

/// Prints how long each part of a step took, by the wall clock, on stderr:
/// each part from the cache shows as `cached`, and starting the desktop
/// shows only when it was needed.
fn print_timings(timings: &Timings, step: Duration, total: Duration) {
    let ms = |d: Duration| format!("{} ms", d.as_millis());
    let part = |d: Option<Duration>| d.map_or("cached".to_owned(), ms);
    let mut lines = vec![
        ("sign-in", part(timings.sign_in)),
        ("wake", part(timings.wake)),
        ("verify", part(timings.verify)),
    ];
    if let Some(start) = timings.start {
        lines.push(("start", ms(start)));
    }
    lines.push(("session", ms(timings.session)));
    lines.push(("step", ms(step)));
    lines.push(("total", ms(total)));
    for (label, value) in lines {
        eprintln!("{label:<8} {value}");
    }
}

/// A web page's `address`, with `https://` if it names no scheme.
fn web_address(address: String) -> String {
    match address.contains("://") {
        true => address,
        false => format!("https://{address}"),
    }
}

/// What `read` gives, `what`, refused beyond `max` bytes without reading
/// more.
fn read_at_most(
    read: impl Read,
    max: usize,
    what: &str,
) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    read.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("Failed to read {what}"))?;
    if bytes.len() > max {
        bail!("Refused {what}: it is over {max} bytes");
    }
    Ok(bytes)
}

/// A wait's time in milliseconds, within [`MAX_WAIT`].
fn parse_wait_ms(ms: &str) -> anyhow::Result<u32> {
    let ms = ms.parse::<u32>()?;
    let max = MAX_WAIT.as_millis();
    if u128::from(ms) > max {
        bail!("A wait waits {max} ms at most");
    }
    Ok(ms)
}

/// A session's name, as `--session` takes it.
fn parse_session(session: &str) -> anyhow::Result<String> {
    browser::check_session(session)?;
    Ok(session.to_owned())
}

impl FromStr for Reference {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> anyhow::Result<Self> {
        let reference = s.strip_prefix('@').unwrap_or(s);
        let reference = reference
            .strip_prefix('[')
            .and_then(|r| r.strip_suffix(']'))
            .unwrap_or(reference);
        let number = reference.strip_prefix('e').unwrap_or_default();
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            bail!("A reference is as a page's lines show it, as e3 or @e3");
        }
        Ok(Self(reference.to_owned()))
    }
}

impl FromStr for TabNumber {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> anyhow::Result<Self> {
        let number = s.strip_prefix('t').unwrap_or(s);
        let number = number.parse().map_err(|_| {
            anyhow!("A tab's number is as `tab list` prints it: 2 or t2")
        })?;
        Ok(Self(number))
    }
}

impl EndpointArgs {
    fn collateral(&self) -> anyhow::Result<Collateral> {
        Ok(match &self.collateral {
            Some(path) => Collateral::Given(read_json(path)?),
            None => Collateral::Fetch {
                pccs_url: self.pccs.clone(),
            },
        })
    }
}

/// Verifies the host as a host of the role `expect` names, and says what it
/// proved on stderr.
async fn connect(
    args: &HostArgs,
    expect: Expect,
) -> anyhow::Result<HostClient> {
    let manifest = read_json::<ReleaseManifest>(&args.manifest)?;
    let policy = VmPolicy {
        allow_debug: args.allow_debug,
        ..VmPolicy::from_manifest(&manifest)
    };
    let endpoint = &args.endpoint;
    let host = HostClient::connect(
        &endpoint.url,
        &policy,
        expect,
        endpoint.collateral()?,
    )
    .await?;
    let verified = host.verified();
    let version = &verified.version;
    let tcb_status = &verified.quote.tcb_status;
    let image_id = verified
        .release
        .as_ref()
        .map(|release| release.image_id.to_string())
        .unwrap_or_default();
    eprintln!(
        "Verified: release {version}, image {image_id}, TCB {tcb_status}"
    );
    if let Some(role) = &verified.role {
        eprintln!("Its TPM records {role}");
    }
    Ok(host)
}

/// Parses a [`ProvisionWait`] by its name in the hostd API.
fn parse_wait(name: &str) -> anyhow::Result<ProvisionWait> {
    serde_json::from_value(name.into()).with_context(|| {
        format!("Expected `desktop` or `claimed`, not `{name}`")
    })
}

fn read_root_secret(path: &Path) -> anyhow::Result<RootSecret> {
    login::read(path)?.with_context(|| {
        format!("Failed to read {}: there is no such file", path.display())
    })
}

/// The container service `name`, if any, with the config in `config_path`, or
/// `null` without one.
fn read_service(
    name: Option<String>,
    config_path: Option<&Path>,
) -> anyhow::Result<Option<ContainerService>> {
    let Some(name) = name else {
        return Ok(None);
    };
    let config = match config_path {
        Some(path) => read_json(path)?,
        None => serde_json::Value::Null,
    };
    Ok(Some(ContainerService::new(name, config)?))
}

fn read_control_token(path: &Path) -> anyhow::Result<ControlToken> {
    let token = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    Ok(ControlToken::new(token.trim().to_owned()))
}

fn print_json(value: &impl serde::Serialize) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

fn read_json<T: DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let json = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    serde_json::from_str(&json)
        .with_context(|| format!("Failed to parse {}", path.display()))
}

#[cfg(test)]
mod test {
    use std::{
        fs, io,
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::{SystemTime, UNIX_EPOCH},
    };

    use anyhow::Context;
    use axum::{
        Router,
        http::{HeaderMap, StatusCode, header::AUTHORIZATION},
        routing::post,
    };
    use base64::{Engine, engine::general_purpose::STANDARD};
    use clap::{CommandFactory, Parser};
    use lexe_cloud_client::{
        browser::{Chunk, MAX_CHUNK},
        cache::{self, Cache},
    };
    use lexe_cloud_core::{
        api::{InviteRequest, SignedRequest, SiteName, SiteNames},
        hostd_api::ProvisionWait,
        keys::RootSecret,
        log::LogPolicy,
    };
    use lexe_tokio::task::LxTask;
    use secrecy::Secret;
    use serde_json::json;
    use tokio::net::TcpListener;
    use url::Url;

    use super::{
        Args, BrowserCommand, Command, DEFAULT_URL, Installed, KeysCommand,
        MAX_DOWNLOAD, NO_PIN, Reference, SKILL, SKILL_HEAD, STAGING_URL,
        TabCommand, TabNumber, built_in_policy, invite_link, keep_signed_in,
        make_invite, parse_cert_key, parse_wait, read_at_most, read_json,
        save_download, save_skill,
    };

    /// Verify the clap command tree (arg ids, defaults, subcommand names).
    #[test]
    fn verify_cli() {
        Args::command().debug_assert();
    }

    #[test]
    fn provision_uses_a_manifest_or_a_logged_wake() {
        let id = "01".repeat(16);
        let parse = |trust: &str| {
            let line = format!(
                "lexe-cloud provision https://host --tenant-id {id} \
                 --instance-id {id} --data-disk-id {id} --root-secret-file r {trust}"
            );
            Args::try_parse_from(line.split_whitespace())
        };
        let log = "--release-proof proof --log-policy policy";
        assert!(parse("--manifest m --allow-debug").is_ok());
        assert!(parse(log).is_ok());
        assert!(parse(&format!("{log} --revocations revoked")).is_ok());
        assert!(parse(&format!("{log} --manifest m")).is_err());
        assert!(parse(&format!("{log} --allow-debug")).is_err());
        assert!(parse("--release-proof proof").is_err());
        assert!(parse("--log-policy policy").is_err());
        assert!(parse("--manifest m --revocations revoked").is_err());
        assert!(parse("--manifest m --log-policy policy").is_err());
        assert!(parse("").is_err());
    }

    /// `withdraw` and `records` take the KMS host's identity, or none, in
    /// which case they can't know of a cached key made elsewhere.
    #[test]
    fn the_pin_is_optional() {
        let parse = |args: &[&str]| {
            let base = ["lexe-cloud", "keys", "records", "https://h:7443"];
            let rest = ["--manifest", "m.json", "--root-secret-file", "r.hex"];
            let args = base.iter().chain(&rest).chain(args);
            match Args::try_parse_from(args).unwrap().command {
                Command::Keys(KeysCommand::Records(args)) => args.cert_key,
                _ => unreachable!(),
            }
        };
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&["--cert-key", "ab"]).as_deref(), Some("ab"));
        assert!(NO_PIN.contains("can only be withdrawn from where"));
    }

    /// `keys deposit`, the old name of `keys cache`, still parses as it,
    /// but the help lists only `cache`.
    #[test]
    fn deposit_is_a_hidden_cache() {
        let parse = |name: &str| {
            let id = "01".repeat(16);
            let line = format!(
                "lexe-cloud keys {name} https://h:7443 --manifest m.json \
                 --root-secret-file r.hex --log-policy p.json \
                 --instance-id {id} --data-disk-id {id}"
            );
            let args = Args::try_parse_from(line.split_whitespace()).unwrap();
            match args.command {
                Command::Keys(KeysCommand::Cache(cache)) =>
                    (cache.instance_id, cache.data_disk_id, cache.log_policy),
                _ => unreachable!(),
            }
        };
        assert_eq!(parse("deposit"), parse("cache"));

        let args = Args::command();
        let keys = args.find_subcommand("keys").unwrap();
        let cache = keys.find_subcommand("cache").unwrap();
        assert_eq!(cache.get_visible_aliases().count(), 0);
    }

    /// `--cert-key` takes the point `keys cache` prints, or the key's SPKI.
    #[test]
    fn cert_keys_parse_in_either_form() {
        let point = format!("04{}", "ab".repeat(64));
        let spki = format!(
            "3059301306072a8648ce3d020106082a8648ce3d030107034200{point}"
        );
        let parsed = parse_cert_key(&point).unwrap();
        assert_eq!(parsed.to_string(), point);
        assert_eq!(parse_cert_key(&spki).unwrap(), parsed);
        assert_eq!(parse_cert_key(&point.to_uppercase()).unwrap(), parsed);
        assert!(parse_cert_key("no").is_err());
        assert!(parse_cert_key("04ab").is_err());
    }

    /// A reference is taken as a page's lines show it, or with an `@`.
    #[test]
    fn references_parse_in_any_form() {
        for given in ["e3", "@e3", "[e3]", "@[e3]"] {
            assert_eq!(given.parse::<Reference>().unwrap().0, "e3");
        }
        for wrong in ["", "e", "3", "@", "e3x", "x3", "[e3"] {
            assert!(wrong.parse::<Reference>().is_err(), "{wrong}");
        }
    }

    /// `browser ping` takes a release log's policy or `--allow-fake-host`,
    /// not both, or neither, for the policy built in for its URL.
    #[test]
    fn ping_takes_one_trust_at_most() {
        let parse = |args: &[&str]| {
            let base = ["lexe-cloud", "browser", "ping"];
            let rest = ["--root-secret-file", "r.hex"];
            Args::try_parse_from(base.iter().chain(&rest).chain(args))
        };
        assert!(parse(&[]).is_ok());
        assert!(parse(&["--allow-fake-host"]).is_ok());
        assert!(parse(&["--require-admission"]).is_ok());
        assert!(parse(&["--require-admission", "--allow-fake-host"]).is_err());
        assert!(parse(&["--log-policy", "p.json"]).is_ok());
        let both = ["--allow-fake-host", "--log-policy", "p.json"];
        assert!(parse(&both).is_err());
        // A ping is of no session.
        assert!(parse(&["--allow-fake-host", "--session", "s"]).is_err());
    }

    /// Prod's and staging's URLs get the policies of their release logs, as
    /// their images build them in, and no other origin gets one, the apex's
    /// among them.
    #[test]
    fn built_in_policies_are_our_sites_alone() {
        let file = |env: &str| {
            let dir = env!("CARGO_MANIFEST_DIR");
            let path = format!("{dir}/../nix/hosts/{env}-log-policy.json");
            read_json::<LogPolicy>(Path::new(&path)).unwrap()
        };
        let (prod, staging) = (file("prod"), file("staging"));
        let urls = [
            DEFAULT_URL,
            "https://app.lexe.cloud/",
            "https://APP.lexe.cloud:443",
        ];
        for url in urls {
            assert_eq!(built_in_policy(url).as_ref(), Some(&prod), "{url}");
        }
        assert_eq!(built_in_policy(STAGING_URL).as_ref(), Some(&staging));
        // Each is its own site's log's.
        for (url, policy) in [(DEFAULT_URL, &prod), (STAGING_URL, &staging)] {
            let url = Url::parse(url).unwrap();
            let host = url.host_str().unwrap();
            assert_eq!(policy.log_name, format!("{host}/releases"));
            assert!(!policy.allow_debug);
        }

        let others = [
            "https://lexe.cloud",
            "http://app.lexe.cloud",
            "https://app.lexe.cloud:8443",
            "https://app.lexe.cloud.example.com",
            "https://example.com/app.lexe.cloud",
            "https://app.lexe.cloud@example.com",
            "wss://app.lexe.cloud",
            "http://localhost:3100",
            "app.lexe.cloud",
        ];
        for url in others {
            assert!(built_in_policy(url).is_none(), "{url}");
        }
    }

    /// `skill install` writes the skill where there is none, or a copy of
    /// another version, and leaves this version's copy, another skill's file
    /// and the files beside it.
    #[test]
    fn the_skill_replaces_its_own_copies_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("skills/lexe-browser");
        let path = folder.join("SKILL.md");
        let read = || fs::read_to_string(&path).unwrap();
        assert_eq!(save_skill(&path).unwrap(), Installed::New);
        assert_eq!(read(), SKILL);
        assert_eq!(save_skill(&path).unwrap(), Installed::Current);

        let beside = folder.join("notes.md");
        fs::write(&beside, "mine").unwrap();
        fs::write(&path, format!("{SKILL_HEAD}description: Older.\n---\n"))
            .unwrap();
        assert_eq!(save_skill(&path).unwrap(), Installed::Replaced);
        assert_eq!(read(), SKILL);
        assert_eq!(fs::read_to_string(&beside).unwrap(), "mine");

        let stranger = "---\nname: another\n---\n";
        fs::write(&path, stranger).unwrap();
        assert!(save_skill(&path).is_err());
        assert_eq!(read(), stranger);
        assert!(SKILL.starts_with(SKILL_HEAD));
    }

    /// A step's session is a name of at most 64 bytes.
    #[test]
    fn sessions_are_bounded() {
        let parse = |session: &str| {
            let args = ["lexe-cloud", "browser", "tab", "list"];
            let rest = ["--allow-fake-host", "--root-secret-file", "r.hex"];
            let session = ["--session", session];
            Args::try_parse_from(args.iter().chain(&rest).chain(&session))
        };
        assert!(parse(&"a".repeat(64)).is_ok());
        assert!(parse(&"a".repeat(65)).is_err());
    }

    /// A tab is named by its number, with or without a `t`.
    #[test]
    fn tab_numbers_parse_with_or_without_a_t() {
        assert_eq!("2".parse::<TabNumber>().unwrap().0, 2);
        assert_eq!("t2".parse::<TabNumber>().unwrap().0, 2);
        for wrong in ["", "t", "x2", "-1", "2t"] {
            assert!(wrong.parse::<TabNumber>().is_err(), "{wrong}");
        }
    }

    /// `args` as a `browser` command, on a desktop.
    fn browser(args: &[&str]) -> Result<BrowserCommand, clap::Error> {
        let base = ["lexe-cloud", "browser"];
        let desktop = ["--allow-fake-host", "--root-secret-file", "r.hex"];
        let args = base.iter().chain(args).chain(&desktop);
        match Args::try_parse_from(args)?.command {
            Command::Browser(command) => Ok(command),
            _ => unreachable!(),
        }
    }

    /// A wait takes a time, a text or the page's load, each within the
    /// longest wait.
    #[test]
    fn waits_take_a_time_a_text_or_a_load() {
        let wait = |args: &[&str]| match browser(&[&["wait"], args].concat()) {
            Ok(BrowserCommand::Wait(wait)) => Ok(wait),
            Ok(_) => unreachable!(),
            Err(error) => Err(error),
        };

        let time = wait(&["2000"]).unwrap();
        assert_eq!((time.ms, time.text), (Some(2000), None));
        let text = wait(&["--text", "Done"]).unwrap();
        assert_eq!((text.ms, text.timeout), (None, 25_000));
        let load = wait(&["--load", "--timeout", "500"]).unwrap();
        assert_eq!((load.ms, load.load, load.timeout), (None, true, 500));

        let wrong: [&[&str]; 6] = [
            &[],
            &["2000", "--text", "Done"],
            &["2000", "--load"],
            &["--load", "--text", "Done"],
            &["50001"],
            &["--text", "Done", "--timeout", "50001"],
        ];
        for wrong in wrong {
            assert!(wait(wrong).is_err(), "{wrong:?}");
        }
    }

    /// A scroll goes one way, 300 pixels unless told, within the bound.
    #[test]
    fn scrolls_go_a_way_within_the_bound() {
        let scroll =
            |args: &[&str]| match browser(&[&["scroll"], args].concat()) {
                Ok(BrowserCommand::Scroll(scroll)) => Ok(scroll),
                Ok(_) => unreachable!(),
                Err(error) => Err(error),
            };
        let down = scroll(&["down"]).unwrap();
        assert_eq!((down.pixels, down.over.is_none()), (300, true));
        let up = scroll(&["up", "10000", "--in", "@e3"]).unwrap();
        assert_eq!((up.pixels, up.over.unwrap().0.as_str()), (10_000, "e3"));
        let wrong: [&[&str]; 4] =
            [&["sideways"], &["down", "0"], &["down", "10001"], &[]];
        for wrong in wrong {
            assert!(scroll(wrong).is_err(), "{wrong:?}");
        }
    }

    /// A picture takes a path or none, a script its text or stdin, and a
    /// wait a selector alone.
    #[test]
    fn raw_page_commands_parse() {
        let shot = browser(&["screenshot", "shot.png", "--full"]).unwrap();
        let BrowserCommand::Screenshot { path, full, .. } = shot else {
            panic!("Not a screenshot");
        };
        assert_eq!((path.unwrap().to_str(), full), (Some("shot.png"), true));
        assert!(browser(&["screenshot"]).is_ok());
        assert!(browser(&["eval", "1 + 1"]).is_ok());
        assert!(browser(&["eval", "--stdin"]).is_ok());
        assert!(browser(&["eval"]).is_err());
        assert!(browser(&["eval", "1", "--stdin"]).is_err());
        let wait = browser(&["wait", "--selector", "#done"]).unwrap();
        let BrowserCommand::Wait(wait) = wait else {
            panic!("Not a wait");
        };
        assert_eq!(wait.selector.as_deref(), Some("#done"));
        for other in [&["--text", "Done"][..], &["--load"], &["2000"]] {
            let args = [&["wait", "--selector", "#done"][..], other].concat();
            assert!(browser(&args).is_err(), "{other:?}");
        }
    }

    /// A check and an uncheck take a reference, and a new tab an address
    /// or none.
    #[test]
    fn checks_and_new_tabs_parse() {
        let check = browser(&["check", "@e2"]).unwrap();
        assert!(matches!(check, BrowserCommand::Check { .. }));
        let uncheck = browser(&["uncheck", "e2"]).unwrap();
        assert!(matches!(uncheck, BrowserCommand::Uncheck { .. }));
        assert!(browser(&["check"]).is_err());
        for args in [&["tab", "new"][..], &["tab", "new", "example.com"]] {
            let new = browser(args).unwrap();
            let BrowserCommand::Tab(TabCommand::New { address, .. }) = new
            else {
                panic!("{args:?}");
            };
            assert_eq!(address.as_deref(), args.get(2).copied());
        }
    }

    /// An upload takes a reference and a file.
    #[test]
    fn uploads_take_a_reference_and_a_file() {
        let upload = browser(&["upload", "@e5", "photo.png"]).unwrap();
        let BrowserCommand::Upload {
            reference, file, ..
        } = upload
        else {
            panic!("Not an upload");
        };
        assert_eq!(reference.0, "e5");
        assert_eq!(file.to_str(), Some("photo.png"));
        assert!(browser(&["upload", "@e5"]).is_err());
    }

    /// A download takes a file's name, a path to write, or none, and the
    /// largest file to copy.
    #[test]
    fn downloads_take_a_name_and_a_path() {
        let parse = |args: &[&str]| {
            let download = [&["download"][..], args].concat();
            let BrowserCommand::Download {
                name,
                path,
                max_size,
                ..
            } = browser(&download).unwrap()
            else {
                panic!("Not a download: {args:?}");
            };
            (name, path.map(|path| path.display().to_string()), max_size)
        };
        let report = "report (1).pdf";
        let to = parse(&[report]);
        assert_eq!(to, (report.to_owned(), None, MAX_DOWNLOAD));
        let to = parse(&[report, "/tmp/r.pdf", "--max-size", "10"]);
        let path = Some("/tmp/r.pdf".to_owned());
        assert_eq!(to, (report.to_owned(), path, 10));
        assert!(browser(&["download"]).is_err());
    }

    /// A chunk of a download, as the service answers it.
    fn chunk(data: &[u8], size: u64, next: Option<u64>) -> Chunk {
        let data = STANDARD.encode(data);
        Chunk { data, size, next }
    }

    /// Saves a download whose chunks the service answers in turn: the
    /// file's size and bytes, or why it failed, which leaves no file; and
    /// where each chunk was asked from.
    async fn save(
        chunks: Vec<Chunk>,
        max_size: u64,
    ) -> (Result<(u64, Vec<u8>), String>, Vec<u64>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.pdf");
        let (mut chunks, mut asked) = (chunks.into_iter(), Vec::new());
        let fetch = async |from| {
            asked.push(from);
            chunks.next().context("Asked past the last chunk")
        };
        let saved = match save_download(&path, max_size, fetch).await {
            Ok(size) => Ok((size, fs::read(&path).unwrap())),
            Err(e) => {
                assert!(!path.exists(), "{e:#}");
                Err(format!("{e:#}"))
            }
        };
        (saved, asked)
    }

    /// A download copies each chunk of a file, or an empty file.
    #[tokio::test]
    async fn downloads_copy_each_chunk() {
        let chunks = vec![chunk(b"abcd", 7, Some(4)), chunk(b"efg", 7, None)];
        let (saved, asked) = save(chunks, MAX_DOWNLOAD).await;
        assert_eq!(saved, Ok((7, b"abcdefg".to_vec())));
        assert_eq!(asked, [0, 4]);
        let (saved, _) = save(vec![chunk(b"", 0, None)], MAX_DOWNLOAD).await;
        assert_eq!(saved, Ok((0, Vec::new())));
    }

    /// A download refuses a service that lies, and removes what it wrote:
    /// it copies a file of the first chunk's size, up to its own limit.
    #[tokio::test]
    async fn downloads_refuse_a_lying_service() {
        // Over the limit, refused before more is asked for or written.
        let (saved, asked) = save(vec![chunk(b"abcd", 11, Some(4))], 10).await;
        let over = "The file is 11 bytes, over the limit of 10: a larger \
                    --max-size copies it";
        assert_eq!(saved.unwrap_err(), over);
        assert_eq!(asked, [0]);

        // A size other than the first chunk's.
        let chunks = vec![chunk(b"abcd", 7, Some(4)), chunk(b"efgh", 8, None)];
        let (saved, _) = save(chunks, MAX_DOWNLOAD).await;
        assert_eq!(saved.unwrap_err(), "The file changed while it was copied");

        // An end before the size: a short last chunk, or none.
        let ended = |at| {
            format!("The browser service ended the copy at {at} of 7 bytes")
        };
        let chunks = vec![chunk(b"abcd", 7, Some(4)), chunk(b"ef", 7, None)];
        let (saved, _) = save(chunks, MAX_DOWNLOAD).await;
        assert_eq!(saved.unwrap_err(), ended(6));
        let (saved, _) = save(vec![chunk(b"", 7, None)], MAX_DOWNLOAD).await;
        assert_eq!(saved.unwrap_err(), ended(0));

        let long = vec![0; MAX_CHUNK + 1];
        let lies = [
            // A chunk over its bound.
            vec![chunk(&long, MAX_DOWNLOAD, Some(long.len() as u64))],
            // A chunk past the file's size.
            vec![chunk(b"abcdefgh", 7, None)],
            // A next that makes no progress, or skips.
            vec![chunk(b"abcd", 7, Some(4)), chunk(b"", 7, Some(4))],
            vec![chunk(b"abcd", 7, Some(5))],
        ];
        let malformed = "The browser service's answer is malformed";
        for chunks in lies {
            let (saved, _) = save(chunks, MAX_DOWNLOAD).await;
            assert_eq!(saved.unwrap_err(), malformed);
        }
    }

    /// `type` takes whatever it is given, so that it says to use `fill`,
    /// rather than how `type` is used.
    #[test]
    fn type_takes_anything() {
        let args = ["lexe-cloud", "browser", "type", "@e2", "hi", "--enter"];
        let parsed = Args::try_parse_from(args).unwrap().command;
        assert!(matches!(
            parsed,
            Command::Browser(BrowserCommand::Type { .. })
        ));
    }

    /// A read gives what is within its bound and refuses more, which it stops
    /// reading a byte past the bound: an endless input ends.
    #[test]
    fn reads_stop_past_their_bound() {
        assert_eq!(read_at_most(&b"abc"[..], 3, "it").unwrap(), b"abc");
        let error = read_at_most(io::repeat(b'a'), 3, "it").unwrap_err();
        assert_eq!(error.to_string(), "Refused it: it is over 3 bytes");
    }

    /// How a fake lexe.cloud answers a sign-in signed for it.
    #[derive(Clone, Copy)]
    enum Answer {
        /// A token.
        Token,
        /// lexe.cloud's error: its status and message.
        Error(u16, &'static str),
    }

    /// The token a fake lexe.cloud gives, and when it expires.
    const TOKEN: &str = "fake-token";
    const EXPIRES_AT: u64 = 4_000_000_000;

    /// A fake lexe.cloud at a loopback address, whose `POST /api/v1/auth`
    /// answers `answer` to a request signed for it, and 401 to any other: its
    /// URL, its site's name, and how many sign-ins it was asked for.
    async fn fake_site(answer: Answer) -> (String, String, Arc<AtomicUsize>) {
        fake_site_with(answer, Router::new()).await
    }

    /// A fake lexe.cloud, as [`fake_site`], that also serves `routes`.
    async fn fake_site_with(
        answer: Answer,
        routes: Router,
    ) -> (String, String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let name = listener.local_addr().unwrap().to_string();
        let sites = SiteNames {
            names: vec![name.parse::<SiteName>().unwrap()],
            takes_unnamed: false,
        };
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        let auth = move |request: String| async move {
            counted.fetch_add(1, Ordering::SeqCst);
            let request = serde_json::from_str::<SignedRequest>(&request);
            let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            let verified = request.unwrap().verify_for(since.as_secs(), &sites);
            let (status, body) = match (verified, answer) {
                (Err(e), _) =>
                    (401, json!({ "code": 102, "msg": e.to_string() })),
                (Ok(_), Answer::Token) =>
                    (200, json!({ "token": TOKEN, "expires_at": EXPIRES_AT })),
                (Ok(_), Answer::Error(status, msg)) =>
                    (status, json!({ "code": 100, "msg": msg })),
            };
            (StatusCode::from_u16(status).unwrap(), body.to_string())
        };
        let router = routes.route("/api/v1/auth", post(auth));
        let serving = async move { axum::serve(listener, router).await };
        LxTask::spawn_unlogged("fake lexe.cloud", serving).detach();
        (format!("http://{name}"), name, asked)
    }

    /// The code of a fake lexe.cloud's invites, and when they are made.
    const CODE: &str = "fake-code";
    const MADE_AT: u64 = 3_000_000_000;

    /// A fake lexe.cloud, as [`fake_site`] signing in with a token, whose
    /// `POST /api/v1/admin/invites` answers that token with lexe.cloud's
    /// error `refusal`, if any, else an invite with the note asked for, and
    /// any other token with 401: its URL and its site's name.
    async fn fake_admin_site(
        refusal: Option<(u16, &'static str)>,
    ) -> (String, String) {
        let invites = move |headers: HeaderMap, request: String| async move {
            let bearer = format!("Bearer {TOKEN}");
            let ours = headers
                .get(AUTHORIZATION)
                .is_some_and(|value| *value == bearer);
            let request = serde_json::from_str::<InviteRequest>(&request);
            let (status, body) = match (ours, refusal) {
                (false, _) =>
                    (401, json!({ "code": 101, "msg": "Unauthorized" })),
                (true, Some((status, msg))) =>
                    (status, json!({ "code": 100, "msg": msg })),
                (true, None) => (
                    201,
                    json!({
                        "id": "fake-id",
                        "code": CODE,
                        "created_at": MADE_AT,
                        "expires_at": MADE_AT + 7 * 86_400,
                        "note": request.unwrap().note,
                    }),
                ),
            };
            (StatusCode::from_u16(status).unwrap(), body.to_string())
        };
        let routes =
            Router::new().route("/api/v1/admin/invites", post(invites));
        let (url, name, _) = fake_site_with(Answer::Token, routes).await;
        (url, name)
    }

    /// The URL of a loopback port nothing listens on, and its site's name.
    async fn unreachable_site() -> (String, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let name = listener.local_addr().unwrap().to_string();
        (format!("http://{name}"), name)
    }

    /// A login's files, in a folder of their own.
    struct Files {
        _tmp: tempfile::TempDir,
        root_secret: PathBuf,
        cache: PathBuf,
    }

    impl Files {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let root_secret = tmp.path().join("lexe-cloud/site/root-secret");
            let cache = tmp.path().join("cache/lexe-cloud/cache.json");
            Self {
                _tmp: tmp,
                root_secret,
                cache,
            }
        }

        /// `login` at `url`, `sites` being lexe.cloud's own, with the root
        /// secret `01` 32 times.
        async fn log_in(
            &self,
            url: &str,
            sites: [&str; 2],
        ) -> anyhow::Result<Vec<String>> {
            let root_secret = root_secret(1);
            let (path, cache) = (&self.root_secret, &self.cache);
            keep_signed_in(url, sites, &root_secret, false, path, cache).await
        }

        /// The token cached for the root secret `01` 32 times at `url`.
        fn token(&self, url: &str) -> Option<String> {
            let user_pk = root_secret(1).derive_user_pk().to_string();
            let account =
                cache::account_key(&format!("{url}/api/v1"), &user_pk);
            let cache = Cache::load(&self.cache);
            cache.token(&account, 0).map(|token| token.token.clone())
        }
    }

    fn root_secret(byte: u8) -> RootSecret {
        RootSecret::new(Secret::new([byte; 32]))
    }

    /// A site that signs the account in gets the root secret kept, readable
    /// by its user alone, and the token cached for the next step.
    #[tokio::test]
    async fn a_login_signs_in_then_keeps_the_root_secret() {
        let (url, name, asked) = fake_site(Answer::Token).await;
        let files = Files::new();
        let lines = files.log_in(&url, [DEFAULT_URL, STAGING_URL]).await;
        let shown = files.root_secret.display();
        let saved = format!("Saved the root secret to {shown}");
        assert_eq!(lines.unwrap(), [format!("Signed in to {name}"), saved]);
        assert_eq!(asked.load(Ordering::SeqCst), 1);

        let kept = fs::read_to_string(&files.root_secret).unwrap();
        assert_eq!(kept, format!("{}\n", "01".repeat(32)));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::metadata(&files.root_secret).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(files.token(&url).as_deref(), Some(TOKEN));
    }

    /// One of lexe.cloud's own sites with no account for the root secret
    /// keeps nothing, and asks the other, with a request signed for it: one
    /// that signs it in is named, with the command that logs in to it, and
    /// its token is dropped. One that doesn't is not named.
    #[tokio::test]
    async fn an_unknown_account_is_looked_for_at_the_other_site() {
        let not_found = Answer::Error(404, "Not found");
        let (none_url, none_name, none_asked) = fake_site(not_found).await;
        let (has_url, has_name, has_asked) = fake_site(Answer::Token).await;
        let (both_url, both_name, both_asked) = fake_site(not_found).await;
        let no_account = |name: &str| {
            format!(
                "{name} has no account for this root secret, so it wasn't saved"
            )
        };

        // In either order.
        let (none, has) = (none_url.as_str(), has_url.as_str());
        for sites in [[none, has], [has, none]] {
            let files = Files::new();
            let error = files.log_in(none, sites).await.unwrap_err();
            let run = format!("lexe-cloud login --url {has_url}");
            let expected = format!(
                "{}. {has_name} has one: run `{run}`",
                no_account(&none_name)
            );
            assert_eq!(format!("{error:#}"), expected);
            assert!(!files.root_secret.exists());
            assert!(!files.cache.exists());
            assert_eq!(files.token(&has_url), None);
        }
        assert_eq!(none_asked.load(Ordering::SeqCst), 2);
        assert_eq!(has_asked.load(Ordering::SeqCst), 2);

        // Neither has it.
        let files = Files::new();
        let error = files.log_in(none, [none, &both_url]).await.unwrap_err();
        assert_eq!(format!("{error:#}"), no_account(&none_name));
        assert!(!format!("{error:#}").contains(&both_name));
        assert!(!files.root_secret.exists());
        assert_eq!(both_asked.load(Ordering::SeqCst), 1);
    }

    /// A site that is not one of lexe.cloud's own, with no account for the
    /// root secret, keeps nothing, and no other site is asked.
    #[tokio::test]
    async fn only_our_own_sites_ask_the_other() {
        let not_found = Answer::Error(404, "Not found");
        let (url, name, _) = fake_site(not_found).await;
        let (prod, _, prod_asked) = fake_site(Answer::Token).await;
        let (staging, _, staging_asked) = fake_site(Answer::Token).await;
        let files = Files::new();
        let sites = [prod.as_str(), &staging];
        let error = files.log_in(&url, sites).await.unwrap_err();
        let expected = format!(
            "{name} has no account for this root secret, so it wasn't saved"
        );
        assert_eq!(format!("{error:#}"), expected);
        assert!(!files.root_secret.exists());
        assert_eq!(prod_asked.load(Ordering::SeqCst), 0);
        assert_eq!(staging_asked.load(Ordering::SeqCst), 0);
    }

    /// A site that can't be asked, as it is unreachable, busy or failing,
    /// gets a warning, and the root secret is kept, with no token; another
    /// refusal gets the site's own words. No other site is asked.
    #[tokio::test]
    async fn a_login_never_fails_for_the_networks_sake() {
        let (other, _, other_asked) = fake_site(Answer::Token).await;
        let (unreachable, unreachable_name) = unreachable_site().await;
        let mut sites = vec![(unreachable, unreachable_name)];
        for answer in [
            Answer::Error(429, "Too many requests"),
            Answer::Error(500, "Internal error"),
        ] {
            let (url, name, _) = fake_site(answer).await;
            sites.push((url, name));
        }

        for (i, (url, name)) in sites.iter().enumerate() {
            let files = Files::new();
            let lines = files.log_in(url, [url, &other]).await.unwrap();
            let couldnt =
                format!("warning: Couldn't check the account at {name}: ");
            let ping = format!(
                "`lexe-cloud browser ping --url {url}` checks it later"
            );
            assert!(lines[0].starts_with(&couldnt), "{lines:?}");
            assert!(lines[0].ends_with(&ping), "{lines:?}");
            let said = match i {
                0 => "Failed to reach lexe.cloud",
                1 => "429: Too many requests",
                _ => "500: Internal error",
            };
            assert_eq!(lines[0].matches(said).count(), 1, "{lines:?}");
            assert!(lines[1].starts_with("Saved the root secret to "));
            assert!(files.root_secret.exists());
            assert!(!files.cache.exists());
        }

        let forbidden = Answer::Error(403, "This account is frozen");
        let (url, name, _) = fake_site(forbidden).await;
        let files = Files::new();
        let lines = files.log_in(&url, [&url, &other]).await.unwrap();
        let refused = format!(
            "warning: {name} refused to sign the account in: 403: This account is frozen"
        );
        assert_eq!(lines[0], refused);
        assert!(files.root_secret.exists());
        assert_eq!(other_asked.load(Ordering::SeqCst), 0);
    }

    /// Another root secret kept for the site is refused unless replaced,
    /// before any request.
    #[tokio::test]
    async fn another_root_secret_is_refused_before_any_request() {
        let (url, _, asked) = fake_site(Answer::Token).await;
        let files = Files::new();
        lexe_cloud_client::login::write(&files.root_secret, &root_secret(2))
            .unwrap();
        let error = files.log_in(&url, [&url, STAGING_URL]).await.unwrap_err();
        let replace = format!("`lexe-cloud login --replace --url {url}`");
        assert!(error.to_string().contains(&replace), "{error:#}");
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        let kept = fs::read_to_string(&files.root_secret).unwrap();
        assert_eq!(kept, format!("{}\n", "02".repeat(32)));
    }

    /// An admin's invite has the note given, if any, and its link opens the
    /// site's app with its code.
    #[tokio::test]
    async fn an_admin_makes_an_invite_link() {
        let (url, _) = fake_admin_site(None).await;
        let note = Some("For a tester".to_owned());
        let made = make_invite(&url, &root_secret(1), note.clone()).await;
        let (invite, link) = made.unwrap();
        assert_eq!(invite.note, note);
        assert_eq!(link, format!("{url}/app#invite={CODE}"));

        let made = make_invite(&url, &root_secret(1), None).await;
        assert_eq!(made.unwrap().0.note, None);
    }

    /// A refused invite says why, in the site's words, or in words that name
    /// the site for an account it doesn't have or one that isn't an admin's.
    #[tokio::test]
    async fn a_refused_invite_says_why() {
        let refused = |url: String| async move {
            let made = make_invite(&url, &root_secret(1), None).await;
            format!("{:#}", made.unwrap_err())
        };

        let (url, name) = fake_admin_site(Some((404, "Not found"))).await;
        let no_admin = format!(
            "{name} made no invite: this root secret's account is no admin \
             there, or the site makes no invites"
        );
        assert_eq!(refused(url).await, no_admin);

        let too_long = Some((400, "The note is too long"));
        let (url, name) = fake_admin_site(too_long).await;
        let said = format!("{name} made no invite: 400: The note is too long");
        assert_eq!(refused(url).await, said);

        let (url, name, _) = fake_site(Answer::Error(404, "Not found")).await;
        let no_account = format!("{name} has no account for this root secret");
        assert_eq!(refused(url).await, no_account);
    }

    /// An invite's link opens the app at the site's origin, as `/admin` makes
    /// it, however the site's URL is written.
    #[test]
    fn invite_links_open_the_sites_app() {
        for (url, origin) in [
            ("https://app.lexe.cloud", "https://app.lexe.cloud"),
            ("HTTPS://App.Lexe.Cloud:443/", "https://app.lexe.cloud"),
            ("http://localhost:5173", "http://localhost:5173"),
        ] {
            let link = invite_link(url, "c").unwrap();
            assert_eq!(link, format!("{origin}/app#invite=c"), "{url}");
        }
    }

    /// `--wait` takes the API's names.
    #[test]
    fn parses_wait() {
        assert_eq!(parse_wait("desktop").unwrap(), ProvisionWait::Desktop);
        assert_eq!(parse_wait("claimed").unwrap(), ProvisionWait::Claimed);
        assert!(parse_wait("Claimed").is_err());
    }
}
