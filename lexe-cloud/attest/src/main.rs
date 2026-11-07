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
    Verified,
    fetch::{self, INTEL_PCS_URL},
    inspect,
};
use lexe_cloud_core::{
    attest::{AttestationDoc, Evidence, Nonce},
    measure::{Measurements, Sha256Digest},
    release::{ReleaseManifest, VmPolicy},
};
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
    #[arg(long, value_parser = parse_hex32)]
    nonce: [u8; 32],
    /// SHA-256 of the DER certificate the host's TLS endpoint presented,
    /// hex.
    #[arg(long, value_parser = parse_hex32)]
    tls_cert: [u8; 32],
    /// The release manifest (`releases.json`) whose releases to trust.
    #[arg(long)]
    manifest: PathBuf,
    /// Also trust debug releases. Development only.
    #[arg(long)]
    allow_debug: bool,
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
    let manifest = read_json::<ReleaseManifest>(&args.manifest)?;
    let policy = VmPolicy {
        allow_debug: args.allow_debug,
        ..VmPolicy::from_manifest(&manifest)
    };
    let collateral = match &args.collateral {
        Some(path) => read_json::<QuoteCollateralV3>(path)?,
        None => fetch(&args.pccs, td_quote(&doc)).await?,
    };

    let result = lexe_cloud_attest::verify(
        &doc,
        &Nonce::new(args.nonce),
        &Sha256Digest::new(args.tls_cert),
        &policy,
        &collateral,
        SystemTime::now(),
    );
    match result {
        Ok(verified) => {
            print_verified(&verified);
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
        (Some(doc), _) => td_quote(&read_json(doc)?).to_vec(),
        (None, Some(quote)) => fs::read(quote)
            .with_context(|| format!("Couldn't read {}", quote.display()))?,
        (None, None) => unreachable!("clap requires one"),
    };
    let collateral = fetch(&args.pccs, &td_quote).await?;
    let json = serde_json::to_string_pretty(&collateral)?;
    fs::write(&args.output, json + "\n")
        .with_context(|| format!("Couldn't write {}", args.output.display()))?;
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
        .context("Couldn't fetch collateral")
}

fn print_verified(verified: &Verified) {
    let quote = &verified.quote;
    println!("verified: release {}", verified.version);
    if let Some(release) = &verified.release {
        println!("image-id: {}", release.image_id);
        println!("revision: {}", release.revision);
        println!("debug: {}", release.debug);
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
    println!("tcb-status: {}", quote.tcb_status);
    println!("advisories: {}", quote.advisory_ids.join(", "));
    println!("ppid: {}", hex::encode(&quote.pck.ppid));
    println!("fmspc: {}", hex::encode(quote.pck.fmspc));
}

fn td_quote(doc: &AttestationDoc) -> &[u8] {
    match &doc.evidence {
        Evidence::AzureCvm(evidence) => &evidence.td_quote,
        Evidence::Tdx(evidence) => &evidence.td_quote,
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let json = fs::read_to_string(path)
        .with_context(|| format!("Couldn't read {}", path.display()))?;
    serde_json::from_str(&json)
        .with_context(|| format!("Couldn't parse {}", path.display()))
}

fn parse_hex32(s: &str) -> Result<[u8; 32], hex::FromHexError> {
    let mut out = [0u8; 32];
    hex::decode_to_slice(s, &mut out)?;
    Ok(out)
}
