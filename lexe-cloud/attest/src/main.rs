//! `lexe-cloud-attest`: inspect and verify lexe.cloud attestation documents.

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, SystemTime},
};

use anyhow::Context;
use clap::{Args, Parser};
use dcap_qvl::QuoteCollateralV3;
use lexe_cloud_attest::{
    Expect, ReleasePolicy, Verified,
    desktop::{self, Policy, Requirement},
    fetch::{self, INTEL_PCS_URL},
    inspect,
};
use lexe_cloud_core::{
    admission::DesktopWake,
    attest::{AttestationDoc, Nonce},
    log::{LogPolicy, ReleaseProof},
    measure::{Measurements, Sha256Digest},
    release::{ReleaseManifest, VmPolicy},
};
use lexe_hex::hex;
use serde::de::DeserializeOwned;

/// Exit status for a document that fails verification.
const UNTRUSTED: u8 = 1;
/// Exit status for any other error.
const ERROR: u8 = 2;

#[derive(Parser)]
#[command(about = "Inspect and verify lexe.cloud attestation documents")]
enum Command {
    /// Print every field of a document, unverified.
    Inspect {
        /// An attestation document (JSON).
        doc: PathBuf,
    },
    /// Verify a document. Exits 0 if the host is trusted, 1 if not.
    Verify(VerifyArgs),
    /// Fetch the Intel collateral for a document's TD quote.
    FetchCollateral(FetchArgs),
}

#[derive(Args)]
struct VerifyArgs {
    /// An attestation document (JSON).
    doc: PathBuf,
    /// The nonce the document must answer, hex.
    #[arg(long)]
    nonce: Nonce,
    /// SHA-256 of the DER certificate the host's TLS endpoint presented,
    /// hex.
    #[arg(long)]
    tls_cert: Sha256Digest,
    /// The release manifest (`releases.json`) whose releases to trust.
    #[arg(long, required_unless_present = "release_proof")]
    #[arg(conflicts_with = "release_proof")]
    manifest: Option<PathBuf>,
    /// Instead of a manifest: the host's proof that its release is in the
    /// release log, from `lexe-cloud-log bundle`.
    #[arg(long, requires = "log_policy")]
    release_proof: Option<PathBuf>,
    /// The release log's keys, witnesses and floor (a `LogPolicy`, JSON).
    #[arg(long, requires = "release_proof")]
    log_policy: Option<PathBuf>,
    /// Proven revocations, from `lexe-cloud-log revocations`.
    #[arg(long, requires = "release_proof")]
    revocations: Option<PathBuf>,
    /// Also trust debug releases. Development only.
    #[arg(long)]
    allow_debug: bool,
    /// Require a KMS host: one whose TPM records that it is one.
    #[arg(long)]
    kms_host: bool,
    /// Require measured desktop mode on this boot. Does not verify a wake.
    #[arg(long, requires = "release_proof")]
    #[arg(conflicts_with_all = ["manifest", "kms_host", "desktop_wake", "allow_debug"])]
    desktop_mode: bool,
    /// Require this boot's exact reservation. Supply the expected DesktopWake
    /// JSON with owner, container_id, instance_id and data_disk_id.
    #[arg(long, requires = "release_proof")]
    #[arg(conflicts_with_all = ["manifest", "kms_host", "allow_debug"])]
    desktop_wake: Option<PathBuf>,
    /// Collateral from `fetch-collateral`, instead of fetching it.
    #[arg(long, conflicts_with = "pccs")]
    collateral: Option<PathBuf>,
    /// The PCS or PCCS to fetch collateral from.
    #[arg(long, default_value = INTEL_PCS_URL)]
    pccs: String,
}

#[derive(Args)]
struct FetchArgs {
    /// An attestation document (JSON).
    #[arg(required_unless_present = "quote", conflicts_with = "quote")]
    doc: Option<PathBuf>,
    /// A raw TD quote, instead of a document.
    #[arg(long)]
    quote: Option<PathBuf>,
    /// Where to write the collateral (JSON).
    #[arg(short, long)]
    output: PathBuf,
    /// The PCS or PCCS to fetch from.
    #[arg(long, default_value = INTEL_PCS_URL)]
    pccs: String,
}

/// The releases to trust, read from [`VerifyArgs`]' files.
#[allow(clippy::large_enum_variant)] // Constructed once
enum Trust {
    Pinned(VmPolicy),
    Logged {
        policy: LogPolicy,
        proof: ReleaseProof,
        revocations: Vec<ReleaseProof>,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let result = match Command::parse() {
        Command::Inspect { doc } => run_inspect(&doc),
        Command::Verify(args) => run_verify(args).await,
        Command::FetchCollateral(args) => run_fetch_collateral(args).await,
    };
    result.unwrap_or_else(|e| {
        eprintln!("error: {e:#}");
        ExitCode::from(ERROR)
    })
}

fn run_inspect(path: &Path) -> anyhow::Result<ExitCode> {
    let doc = read_json::<AttestationDoc>(path)?;
    for section in inspect::inspect(&doc) {
        println!("{section}");
    }
    Ok(ExitCode::SUCCESS)
}

async fn run_verify(args: VerifyArgs) -> anyhow::Result<ExitCode> {
    let doc = read_json::<AttestationDoc>(&args.doc)?;
    let trust = Trust::read(&args)?;
    let requirement = match &args.desktop_wake {
        Some(path) => Some(Requirement::Wake(
            read_json::<DesktopWake>(path)?,
            Policy::Required,
        )),
        None if args.desktop_mode => Some(Requirement::Mode),
        None => None,
    };
    let collateral = match &args.collateral {
        Some(path) => read_json::<QuoteCollateralV3>(path)?,
        None => fetch(&args.pccs, doc.evidence.td_quote()).await?,
    };

    let policy = trust.policy();
    let now = SystemTime::now();
    let result = if let Some(requirement) = requirement {
        desktop::verify(
            &doc,
            &args.nonce,
            &args.tls_cert,
            policy,
            requirement,
            &collateral,
            now,
        )
        .map(|(host, _)| host)
    } else {
        let expect = if args.kms_host {
            Expect::KmsHost
        } else {
            Expect::AnyHost
        };
        lexe_cloud_attest::verify(
            &doc,
            &args.nonce,
            &args.tls_cert,
            policy,
            expect,
            &collateral,
            now,
        )
        .map_err(desktop::Error::from)
    };
    match result {
        Ok(verified) => {
            print_verified(&verified);
            match requirement {
                Some(Requirement::Mode) =>
                    println!("desktop mode verified for this boot"),
                Some(_) =>
                    println!("desktop reservation verified for this boot"),
                None => (),
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(e) => {
            eprintln!("verification failed: {e}");
            Ok(ExitCode::from(UNTRUSTED))
        }
    }
}

async fn run_fetch_collateral(args: FetchArgs) -> anyhow::Result<ExitCode> {
    let td_quote = match (&args.doc, &args.quote) {
        (Some(doc), _) => read_json::<AttestationDoc>(doc)?
            .evidence
            .td_quote()
            .to_vec(),
        (None, Some(quote)) => fs::read(quote)
            .with_context(|| format!("Failed to read {}", quote.display()))?,
        (None, None) => unreachable!("clap requires one"),
    };
    let collateral = fetch(&args.pccs, &td_quote).await?;
    let json = serde_json::to_string_pretty(&collateral)?;
    fs::write(&args.output, json + "\n").with_context(|| {
        format!("Failed to write {}", args.output.display())
    })?;
    Ok(ExitCode::SUCCESS)
}

async fn fetch(
    pcs_url: &str,
    td_quote: &[u8],
) -> anyhow::Result<QuoteCollateralV3> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()?;
    fetch::fetch_collateral(&client, pcs_url, td_quote)
        .await
        .context("Failed to fetch collateral")
}

fn print_verified(verified: &Verified) {
    let quote = &verified.quote;
    println!("verified: release {}", verified.version);
    if let Some(release) = &verified.release {
        println!("image-id: {}", release.image_id);
        println!("revision: {}", release.revision);
        println!("debug: {}", release.debug);
    }
    if let Some(floor) = &verified.floor {
        let (version, tree_size) = (&floor.version, floor.tree_size);
        println!("floor: release {version} at tree size {tree_size}");
    }
    match &verified.measurements {
        Measurements::AzureCvm(m) => {
            println!("platform: azure-cvm");
            println!("pcr4: {}", m.pcr4);
            println!("pcr9: {}", m.pcr9);
            println!("pcr11: {}", m.pcr11);
        }
        Measurements::Tdx(m) => {
            println!("platform: tdx");
            println!("mrtd: {}", m.mrtd);
            println!("rtmr0: {}", m.rtmr0);
            println!("rtmr1: {}", m.rtmr1);
            println!("rtmr2: {}", m.rtmr2);
            println!("rtmr3: {}", m.rtmr3);
        }
    }
    if let Some(role) = &verified.role {
        println!("role: {role}");
    }
    println!("tcb-status: {}", quote.tcb_status);
    println!("advisories: {}", quote.advisory_ids.join(", "));
    println!("ppid: {}", hex::display(&quote.pck.ppid));
    println!("fmspc: {}", hex::display(&quote.pck.fmspc));
}

impl Trust {
    fn read(args: &VerifyArgs) -> anyhow::Result<Self> {
        let paths = (&args.manifest, &args.release_proof, &args.log_policy);
        match paths {
            (Some(manifest), _, _) => {
                let manifest = read_json::<ReleaseManifest>(manifest)?;
                Ok(Self::Pinned(VmPolicy {
                    allow_debug: args.allow_debug,
                    ..VmPolicy::from_manifest(&manifest)
                }))
            }
            (None, Some(proof), Some(policy)) => {
                let mut policy = read_json::<LogPolicy>(policy)?;
                policy.allow_debug |= args.allow_debug;
                let revocations = match &args.revocations {
                    Some(path) => read_json(path)?,
                    None => Vec::new(),
                };
                Ok(Self::Logged {
                    policy,
                    proof: read_json(proof)?,
                    revocations,
                })
            }
            _ => unreachable!("clap requires a manifest or a release proof"),
        }
    }

    fn policy(&self) -> ReleasePolicy<'_> {
        match self {
            Self::Pinned(policy) => ReleasePolicy::Pinned(policy),
            Self::Logged {
                policy,
                proof,
                revocations,
            } => ReleasePolicy::Logged {
                policy,
                proof,
                revocations,
            },
        }
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let json = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    serde_json::from_str(&json)
        .with_context(|| format!("Failed to parse {}", path.display()))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn desktop_checks_are_logged_and_exclusive() {
        let hex = "01".repeat(32);
        let parse = |args: &str| {
            let line = format!(
                "attest verify doc --nonce {hex} --tls-cert {hex} {args}"
            );
            Command::try_parse_from(line.split_whitespace())
        };
        let log = "--release-proof proof --log-policy policy";
        for desktop in ["--desktop-mode", "--desktop-wake wake"] {
            assert!(parse(&format!("{log} {desktop}")).is_ok());
            assert!(parse(&format!("{log} {desktop} --kms-host")).is_err());
            assert!(parse(&format!("{log} {desktop} --allow-debug")).is_err());
            assert!(
                parse(&format!("--release-proof proof {desktop}")).is_err()
            );
            assert!(parse(&format!("--manifest manifest {desktop}")).is_err());
        }
        assert!(
            parse(&format!("{log} --desktop-mode --desktop-wake wake"))
                .is_err()
        );
        assert!(parse("--manifest manifest --kms-host").is_ok());
    }
}
