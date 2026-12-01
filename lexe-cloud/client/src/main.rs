//! `lexe-cloud`: provision tenants onto lexe.cloud hosts once they prove
//! what they run.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};

use anyhow::Context;
use clap::{Parser, Subcommand};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::fetch::INTEL_PCS_URL;
use lexe_cloud_client::{Collateral, HostClient};
use lexe_cloud_core::{
    hostd_api::{ControlToken, ProvisionRequest, ProvisionWait, TenantService},
    ids::{DataDiskId, InstanceId, TenantId},
    key_service::{
        self, CertKey, Deposit, DepositKeyRequest, KeyHostId, RecordsRequest,
        TargetPolicy,
    },
    keys::RootSecret,
    log::LogPolicy,
    release::{ReleaseManifest, VmPolicy},
};
use lexe_crypto::rng::SysRng;
use lexe_hex::hex;
use secrecy::ExposeSecret;
use serde::de::DeserializeOwned;

/// What a client with no pin can't know of a user's deposits.
const NO_PIN: &str = "Without --cert-key, this client has no record of a \
    deposit. One made from another browser or app may last until it \
    expires, up to 30 days after it was made, and can only be withdrawn \
    from where it was made.";

#[derive(Parser)]
#[command(version, about = "Provision lexe.cloud tenants onto attested hosts")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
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
    /// Start a tenant on a host with the user's host secret, derived from
    /// their root secret.
    Provision(ProvisionArgs),
    /// List a host's tenants.
    Status(StatusArgs),
    /// Stop a tenant and close its volumes.
    Sleep(SleepArgs),
    /// Leave the host secret with a host's key service, for wakes with
    /// nobody present, take it back, or read what the service did with it.
    #[command(subcommand)]
    Keys(KeysCommand),
}

#[derive(Subcommand)]
enum KeysCommand {
    /// Deposit the host secret for a desktop, in place of any deposit there.
    /// Prints the key host's identity, which `withdraw` and `records` take,
    /// and the deposit as the key host holds it.
    Deposit(DepositArgs),
    /// Withdraw the deposit from the key host that holds it.
    Withdraw(PinnedKeyHostArgs),
    /// Print the deposit and the record of its releases, from the key host
    /// that holds it.
    Records(PinnedKeyHostArgs),
    /// Print the links of the handoffs that moved deposits to a key host,
    /// then its own, once it has handed off.
    Handoffs(HostArgs),
}

/// A key host, and the user whose deposit it is.
#[derive(clap::Args)]
struct KeyHostArgs {
    #[command(flatten)]
    host: HostArgs,
    /// The user's root secret, hex, as `keygen` writes it.
    #[arg(long)]
    root_secret_file: PathBuf,
}

/// The key host that holds the deposit, as `keys deposit` printed it.
#[derive(clap::Args)]
struct PinnedKeyHostArgs {
    #[command(flatten)]
    key_host: KeyHostArgs,
    /// Its certificate key, as `keys deposit` printed it, or its SPKI in
    /// hex: new at every start of its hostd, so it names the very process
    /// that holds the deposit, or handed it off to a host its links lead to.
    /// Without it, the host is any key host, and a deposit made elsewhere is
    /// beyond reach.
    #[arg(long)]
    cert_key: Option<String>,
}

#[derive(clap::Args)]
struct DepositArgs {
    #[command(flatten)]
    key_host: KeyHostArgs,
    /// The release log's policy (`policy.json`) the key service must
    /// release by.
    #[arg(long)]
    log_policy: PathBuf,
    /// The desktop the host secret may be released for.
    #[arg(long)]
    instance_id: InstanceId,
    #[arg(long)]
    data_disk_id: DataDiskId,
    /// A tenant service of the hosts' to run for the tenant, by name.
    #[arg(long)]
    service: Option<String>,
    /// The service's config, a JSON file; `null` without one.
    #[arg(long, requires = "service")]
    service_config: Option<PathBuf>,
}

/// A host, and what it must prove before the client talks to it.
#[derive(clap::Args)]
struct HostArgs {
    /// hostd's URL, e.g. `https://10.3.1.7:7443`.
    url: String,
    /// The release manifest (`releases.json`) whose releases to trust.
    #[arg(long)]
    manifest: PathBuf,
    /// Also trust debug releases. Development only.
    #[arg(long)]
    allow_debug: bool,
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
    host: HostArgs,
    /// The user's root secret, hex, as `keygen` writes it.
    #[arg(long)]
    root_secret_file: PathBuf,
    #[arg(long)]
    tenant_id: TenantId,
    #[arg(long)]
    instance_id: InstanceId,
    #[arg(long)]
    data_disk_id: DataDiskId,
    /// The data disk was provisioned before: fail rather than have the host
    /// format a blank disk in its place.
    #[arg(long)]
    expect_existing: bool,
    /// A tenant service of the host's to run for the tenant, by name.
    #[arg(long)]
    service: Option<String>,
    /// The service's config, a JSON file; `null` without one.
    #[arg(long, requires = "service")]
    service_config: Option<PathBuf>,
    /// When the host answers: `desktop`, once the tenant's desktop accepts
    /// connections, or `claimed`, once the tenant has its slot and its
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
    tenant_id: TenantId,
    /// The host's control-plane bearer token.
    #[arg(long)]
    control_token_file: PathBuf,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let result = match Args::parse().command {
        Command::Keygen { output } => keygen(&output),
        Command::Pubkey { root_secret_file } => pubkey(&root_secret_file),
        Command::Provision(args) => provision(args).await,
        Command::Status(args) => status(args).await,
        Command::Sleep(args) => sleep(args).await,
        Command::Keys(KeysCommand::Deposit(args)) => deposit(args).await,
        Command::Keys(KeysCommand::Withdraw(args)) => withdraw(args).await,
        Command::Keys(KeysCommand::Records(args)) => records(args).await,
        Command::Keys(KeysCommand::Handoffs(args)) => handoffs(args).await,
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

    let host = connect(&args.host).await?;
    let status = host
        .provision(&request)
        .await
        .context("Failed to provision")?;
    print_json(&status)
}

async fn status(args: StatusArgs) -> anyhow::Result<()> {
    let control_token = read_control_token(&args.control_token_file)?;
    let host = connect(&args.host).await?;
    let tenants = host
        .tenants(&control_token)
        .await
        .context("Failed to list tenants")?;
    print_json(&tenants)
}

async fn sleep(args: SleepArgs) -> anyhow::Result<()> {
    let control_token = read_control_token(&args.control_token_file)?;
    let host = connect(&args.host).await?;
    let tenant_id = &args.tenant_id;
    host.sleep(tenant_id, &control_token)
        .await
        .context("Failed to sleep")?;
    eprintln!("Tenant {tenant_id} sleeps");
    Ok(())
}

async fn deposit(args: DepositArgs) -> anyhow::Result<()> {
    let root_secret = read_root_secret(&args.key_host.root_secret_file)?;
    let deposit = Deposit {
        instance_id: args.instance_id,
        data_disk_id: args.data_disk_id,
        host_secret: root_secret.derive_host_secret(),
        service: read_service(args.service, args.service_config.as_deref())?,
    };
    let trusted = TargetPolicy::Log(read_json::<LogPolicy>(&args.log_policy)?);
    let deposit = Some((&deposit, &trusted));
    leave(&args.key_host, None, &root_secret, deposit).await
}

/// Checks that `host` holds the deposit: it is the key host whose
/// certificate key is `pinned`, hex, or the one that host's handoffs moved
/// the deposit to, which this says on stderr with the identity to pin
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
        .context("Failed to read the key host's handoffs")?;
    let reached = key_service::follow(&pinned, &handoffs.links);
    let here = |to: &KeyHostId| {
        to.cert_key.as_slice() == host.host_pk() && host.vm() == Some(&to.vm)
    };
    anyhow::ensure!(
        reached.as_ref().is_some_and(here),
        "This is not the key host that holds the deposit, nor one it handed \
         off to: its hostd restarted, which dropped the deposit, or this is \
         another host. The deposit lasts until it expires, at the \
         `expires_at` `keys deposit` printed."
    );
    let identity = serde_json::json!({ "key_host": key_host_id(host) });
    let identity = serde_json::to_string_pretty(&identity)?;
    eprintln!(
        "The deposit moved to this key host, by a handoff from the pinned \
         one. Pin this one next:\n{identity}"
    );
    Ok(())
}

/// The key host's identity, as `keys deposit` prints it.
fn key_host_id(host: &HostClient) -> serde_json::Value {
    let cert_key = hex::encode(host.host_pk());
    serde_json::json!({ "cert_key": cert_key, "vm": host.vm() })
}

/// A key host's certificate key, as `--cert-key` takes it: the uncompressed
/// P-256 point, in hex, as `keys deposit` prints it and `/app` shows it, or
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

async fn withdraw(args: PinnedKeyHostArgs) -> anyhow::Result<()> {
    let root_secret = read_root_secret(&args.key_host.root_secret_file)?;
    let pinned = args.cert_key.as_deref();
    leave(&args.key_host, Some(pinned), &root_secret, None).await
}

/// Leaves a deposit with the key host, once it shows it releases by the
/// policy the deposit comes with, or withdraws the user's for `None` from
/// the key host, `pinned`, if `Some`, by its certificate key. Prints the key
/// host's identity, and what it then holds, as it signed it.
async fn leave(
    args: &KeyHostArgs,
    pinned: Option<Option<&str>>,
    root_secret: &RootSecret,
    deposit: Option<(&Deposit, &TargetPolicy)>,
) -> anyhow::Result<()> {
    let host = connect(&args.host).await?;
    if let Some(pinned) = pinned {
        check_pinned(&host, pinned).await?;
    }
    let request = DepositKeyRequest {
        owner: root_secret.derive_user_pk(),
        nonce: *host.nonce(),
    };
    let response = host
        .deposit_key(&request)
        .await
        .context("Failed to get a deposit key")?;
    // A withdrawal goes to any key host, whatever it releases by.
    let (deposit, trusted) = match deposit {
        Some((deposit, trusted)) => (Some(deposit), trusted),
        None => (None, &response.policy),
    };
    let user_key = root_secret.derive_user_key_pair();
    let rng = &mut SysRng::new();
    let host_pk = host.host_pk();
    let sealed =
        response.seal(rng, &request, host_pk, trusted, &user_key, deposit)?;
    let answer = host.deposit(&sealed).await.context("Failed to deposit")?;
    let state = response.check_answer(&request, host_pk, &answer, deposit)?;
    print_json(&serde_json::json!({
        "key_host": key_host_id(&host),
        "state": state,
    }))
}

async fn records(args: PinnedKeyHostArgs) -> anyhow::Result<()> {
    let root_secret = read_root_secret(&args.key_host.root_secret_file)?;
    let host = connect(&args.key_host.host).await?;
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
    let host = connect(&args).await?;
    let handoffs = host
        .handoffs()
        .await
        .context("Failed to read the handoffs")?;
    print_json(&handoffs)
}

/// Verifies the host, and says what it proved on stderr.
async fn connect(args: &HostArgs) -> anyhow::Result<HostClient> {
    let manifest = read_json::<ReleaseManifest>(&args.manifest)?;
    let policy = VmPolicy {
        allow_debug: args.allow_debug,
        ..VmPolicy::from_manifest(&manifest)
    };
    let collateral = match &args.collateral {
        Some(path) => Collateral::Given(read_json(path)?),
        None => Collateral::Fetch {
            pccs_url: args.pccs.clone(),
        },
    };

    let host = HostClient::connect(&args.url, &policy, collateral).await?;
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
    Ok(host)
}

/// Parses a [`ProvisionWait`] by its name in the hostd API.
fn parse_wait(name: &str) -> anyhow::Result<ProvisionWait> {
    serde_json::from_value(name.into()).with_context(|| {
        format!("Expected `desktop` or `claimed`, not `{name}`")
    })
}

fn read_root_secret(path: &Path) -> anyhow::Result<RootSecret> {
    fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?
        .trim()
        .parse::<RootSecret>()
        .with_context(|| format!("Malformed root secret in {}", path.display()))
}

/// The tenant service `name`, if any, with the config in `config_path`, or
/// `null` without one.
fn read_service(
    name: Option<String>,
    config_path: Option<&Path>,
) -> anyhow::Result<Option<TenantService>> {
    let Some(name) = name else {
        return Ok(None);
    };
    let config = match config_path {
        Some(path) => read_json(path)?,
        None => serde_json::Value::Null,
    };
    Ok(Some(TenantService::new(name, config)?))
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
    use clap::{CommandFactory, Parser};
    use lexe_cloud_core::hostd_api::ProvisionWait;

    use super::{
        Args, Command, KeysCommand, NO_PIN, parse_cert_key, parse_wait,
    };

    /// Verify the clap command tree (arg ids, defaults, subcommand names).
    #[test]
    fn verify_cli() {
        Args::command().debug_assert();
    }

    /// `withdraw` and `records` take the key host's identity, or none, in
    /// which case they can't know of a deposit made elsewhere.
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

    /// `--cert-key` takes the point `keys deposit` prints, or the key's SPKI.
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

    /// `--wait` takes the API's names.
    #[test]
    fn parses_wait() {
        assert_eq!(parse_wait("desktop").unwrap(), ProvisionWait::Desktop);
        assert_eq!(parse_wait("claimed").unwrap(), ProvisionWait::Claimed);
        assert!(parse_wait("Claimed").is_err());
    }
}
