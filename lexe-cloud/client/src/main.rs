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
use lexe_cloud_attest::fetch::INTEL_PCS_URL;
use lexe_cloud_client::{Collateral, HostClient};
use lexe_cloud_core::{
    hostd_api::{ControlToken, ProvisionRequest, ProvisionWait, TenantService},
    ids::{DataDiskId, InstanceId, TenantId},
    keys::RootSecret,
    release::{ReleaseManifest, VmPolicy},
};
use lexe_crypto::rng::SysRng;
use lexe_hex::hex;
use secrecy::ExposeSecret;
use serde::de::DeserializeOwned;

#[derive(Parser)]
#[command(version, about = "Provision lexe.cloud tenants onto attested hosts")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Write a fresh root secret to a new file, hex.
    Keygen {
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Start a tenant on a host with the user's host secret, derived from
    /// their root secret.
    Provision(ProvisionArgs),
    /// List a host's tenants.
    Status(StatusArgs),
    /// Stop a tenant and close its volumes.
    Sleep(SleepArgs),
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
        Command::Provision(args) => provision(args).await,
        Command::Status(args) => status(args).await,
        Command::Sleep(args) => sleep(args).await,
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
        .with_context(|| format!("Failed to write {}", output.display()))
}

async fn provision(args: ProvisionArgs) -> anyhow::Result<()> {
    let path = &args.root_secret_file;
    let root_secret = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?
        .trim()
        .parse::<RootSecret>()
        .with_context(|| {
            format!("Malformed root secret in {}", path.display())
        })?;
    let service = match args.service {
        Some(name) => {
            let config = match &args.service_config {
                Some(path) => read_json(path)?,
                None => serde_json::Value::Null,
            };
            Some(TenantService::new(name, config)?)
        }
        None => None,
    };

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
    use clap::CommandFactory;
    use lexe_cloud_core::hostd_api::ProvisionWait;

    use super::{Args, parse_wait};

    /// Verify the clap command tree (arg ids, defaults, subcommand names).
    #[test]
    fn verify_cli() {
        Args::command().debug_assert();
    }

    /// `--wait` takes the API's names.
    #[test]
    fn parses_wait() {
        assert_eq!(parse_wait("desktop").unwrap(), ProvisionWait::Desktop);
        assert_eq!(parse_wait("claimed").unwrap(), ProvisionWait::Claimed);
        assert!(parse_wait("Claimed").is_err());
    }
}
