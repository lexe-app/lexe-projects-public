//! The vTPM, through `tpm2-tools` for now. Each TPM command is one function
//! here, so it can move to `tss-esapi` or a pure-Rust TPM command marshaller
//! without touching its callers.

use std::{process::Stdio, time::Duration};

use anyhow::{Context, bail, ensure};
use lexe_cloud_attest::tpm::QuoteAttest;
use lexe_cloud_core::{attest::TpmQuote, measure::Sha256Digest};
use lexe_hex::hex;
use tokio::process::Command;

/// The kernel's TPM resource manager, which lets processes share the TPM.
const TCTI: &str = "device:/dev/tpmrm0";
/// How long one TPM command may take.
const TIMEOUT: Duration = Duration::from_secs(30);

/// Reads a whole NV index with owner authorization, which Azure leaves
/// empty.
// Rust replacement: `tss-esapi`'s `abstraction::nv::read_full`.
pub async fn nv_read(index: u32) -> anyhow::Result<Vec<u8>> {
    let mut cmd = Command::new("tpm2_nvread");
    cmd.args(["--tcti", TCTI, "--hierarchy", "o", &format!("{index:#x}")]);
    run(cmd).await
}

/// `TPM2_Quote` with the key at persistent `handle` over the SHA-256 bank of
/// `pcrs` (ascending), with the values of those PCRs. Checked with
/// [`check_quote`].
// Rust replacement: `tss-esapi`'s `Context::quote` and `pcr::read_all`.
pub async fn quote(
    handle: u32,
    pcrs: &[u8],
    qualifying_data: &[u8; 32],
) -> anyhow::Result<TpmQuote> {
    let dir = tempfile::tempdir().context("Failed to create a temp dir")?;
    let [attest_path, signature_path, values_path] =
        ["attest", "signature", "pcrs"].map(|name| dir.path().join(name));
    let pcr_list = pcrs.iter().map(u8::to_string).collect::<Vec<_>>();
    let pcr_list = format!("sha256:{}", pcr_list.join(","));

    let mut cmd = Command::new("tpm2_quote");
    cmd.args(["--tcti", TCTI])
        .args(["--key-context", &format!("{handle:#x}")])
        .args(["--pcr-list", &pcr_list])
        .args(["--qualification", &hex::encode(qualifying_data)])
        .args(["--hash-algorithm", "sha256"])
        .args(["--pcrs_format", "values"])
        .arg("--message")
        .arg(&attest_path)
        .arg("--signature")
        .arg(&signature_path)
        .arg("--pcr")
        .arg(&values_path);
    run(cmd).await?;

    let attest = tokio::fs::read(&attest_path).await?;
    let signature = tokio::fs::read(&signature_path).await?;
    // The `values` format: the digests back to back, in ascending PCR order.
    let values = tokio::fs::read(&values_path).await?;
    let values_len = values.len();
    ensure!(
        values_len == 32 * pcrs.len(),
        "{values_len} bytes of PCR values for {pcr_list}"
    );
    let pcrs = pcrs
        .iter()
        .zip(values.chunks_exact(32))
        .map(|(&index, value)| {
            (
                index,
                Sha256Digest::new(value.try_into().expect("32 bytes")),
            )
        })
        .collect();

    let quote = TpmQuote {
        attest,
        signature,
        pcrs,
    };
    check_quote(&quote, qualifying_data)?;
    Ok(quote)
}

/// Checks that `quote` signs `qualifying_data` and that its PCR values are
/// the ones the TPM quoted. They come from separate TPM commands, so a PCR
/// extended in between would make the quote unverifiable.
fn check_quote(
    quote: &TpmQuote,
    qualifying_data: &[u8; 32],
) -> anyhow::Result<()> {
    let attest =
        QuoteAttest::parse(&quote.attest).context("Malformed TPMS_ATTEST")?;
    ensure!(
        attest.extra_data == qualifying_data,
        "The quote signs other extra data"
    );
    ensure!(
        attest.pcr_digest == lexe_cloud_attest::tpm::pcr_digest(&quote.pcrs),
        "PCRs changed during the quote"
    );
    Ok(())
}

/// Runs a `tpm2-tools` command and returns its stdout.
async fn run(mut cmd: Command) -> anyhow::Result<Vec<u8>> {
    let program = cmd.as_std().get_program().to_string_lossy().into_owned();
    cmd.stdin(Stdio::null()).kill_on_drop(true);
    let output = tokio::time::timeout(TIMEOUT, cmd.output())
        .await
        .with_context(|| format!("{program} timed out"))?
        .with_context(|| format!("Failed to run {program}"))?;
    let status = output.status;
    if !status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stderr = stderr.trim();
        bail!("{program} failed ({status}): {stderr}");
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod test {
    use std::collections::BTreeMap;

    use super::*;

    /// A quote from `agentvm-nixos-cvm` over PCRs 4, 9 and 11, with
    /// `[7; 32]` as extra data.
    fn fixture() -> TpmQuote {
        let values = include_bytes!("../tests/fixtures/azure-quote-pcrs.bin");
        let pcrs = [4, 9, 11]
            .into_iter()
            .zip(values.chunks_exact(32))
            .map(|(i, v)| (i, Sha256Digest::new(v.try_into().unwrap())))
            .collect::<BTreeMap<_, _>>();
        TpmQuote {
            attest: include_bytes!("../tests/fixtures/azure-quote-attest.bin")
                .to_vec(),
            signature: Vec::new(),
            pcrs,
        }
    }

    #[test]
    fn check_quote_binds_extra_data_and_pcrs() {
        let mut quote = fixture();
        check_quote(&quote, &[7; 32]).unwrap();
        check_quote(&quote, &[8; 32]).unwrap_err();
        quote.pcrs.insert(11, Sha256Digest::new([1; 32]));
        check_quote(&quote, &[7; 32]).unwrap_err();
    }
}
