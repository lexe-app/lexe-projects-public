//! Every field of an [`AttestationDoc`] a human would want, without
//! verifying any of it. A part that fails to parse shows its error.

use std::fmt::{self, Display};

use dcap_qvl::{configs::RustCryptoConfig, intel, quote::Quote};
use der::Decode;
use lexe_cloud_core::attest::{AttestationDoc, Evidence, TpmQuote};
use lexe_hex::hex;
use lexe_sha256::sha256;
use x509_cert::Certificate;

use crate::{
    hcl::HclReport,
    tpm::{QuoteAttest, QuoteSignature},
};

/// A titled list of fields.
pub struct Section {
    pub title: &'static str,
    pub fields: Vec<(String, String)>,
}

impl Section {
    fn new(title: &'static str) -> Self {
        Self {
            title,
            fields: Vec::new(),
        }
    }

    fn add(&mut self, key: impl Into<String>, value: impl Display) {
        self.fields.push((key.into(), value.to_string()));
    }
}

impl Display for Section {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "== {}", self.title)?;
        let width = self.fields.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
        for (key, value) in &self.fields {
            writeln!(f, "{key:<width$}  {value}")?;
        }
        Ok(())
    }
}

pub fn inspect(doc: &AttestationDoc) -> Vec<Section> {
    let mut document = Section::new("Document");
    document.add("version", doc.version);
    document.add("release", &doc.release);
    document.add("nonce", doc.nonce);
    document.add("tls-cert", doc.tls_cert);

    let evidence = match &doc.evidence {
        Evidence::AzureCvm(evidence) => {
            document.add("platform", "azure-cvm");
            let mut sections = td_quote(&evidence.td_quote);
            sections.push(hcl_report(&evidence.hcl_report));
            sections.push(ak_chain(&evidence.ak_cert_chain));
            sections.extend(tpm_quote(&evidence.tpm_quote));
            sections
        }
        Evidence::Tdx(evidence) => {
            document.add("platform", "tdx");
            td_quote(&evidence.td_quote)
        }
    };
    [document].into_iter().chain(evidence).collect()
}

/// The quote's header and body, then its PCK certificate.
fn td_quote(raw: &[u8]) -> Vec<Section> {
    let mut section = Section::new("TD quote");
    let quote = match Quote::parse(raw) {
        Ok(quote) => quote,
        Err(e) => {
            section.add("error", e);
            return vec![section];
        }
    };

    let header = &quote.header;
    section.add("version", header.version);
    section.add("tee-type", format!("{:#x}", header.tee_type));
    section.add("qe-vendor-id", hex::display(&header.qe_vendor_id));
    section.add("qe-id", hex::display(&header.user_data[..16]));
    section.add("qe-svn", header.qe_svn);
    section.add("pce-svn", header.pce_svn);
    if let Some(td) = quote.report.as_td10() {
        let fields: [(&str, &[u8]); 15] = [
            ("tee-tcb-svn", &td.tee_tcb_svn),
            ("mr-seam", &td.mr_seam),
            ("mr-signer-seam", &td.mr_signer_seam),
            ("seam-attributes", &td.seam_attributes),
            ("td-attributes", &td.td_attributes),
            ("xfam", &td.xfam),
            ("mrtd", &td.mr_td),
            ("mr-config-id", &td.mr_config_id),
            ("mr-owner", &td.mr_owner),
            ("mr-owner-config", &td.mr_owner_config),
            ("rtmr0", &td.rt_mr0),
            ("rtmr1", &td.rt_mr1),
            ("rtmr2", &td.rt_mr2),
            ("rtmr3", &td.rt_mr3),
            ("report-data", &td.report_data),
        ];
        for (key, value) in fields {
            section.add(key, hex::display(value));
        }
    }
    if let Some(td15) = quote.report.as_td15() {
        section.add("tee-tcb-svn2", hex::display(&td15.tee_tcb_svn2));
        section.add("mr-service-td", hex::display(&td15.mr_service_td));
    }

    vec![section, pck(&quote)]
}

/// The PCK certificate: who Intel says the platform is.
fn pck(quote: &Quote) -> Section {
    let mut section = Section::new("PCK certificate");
    let chain = match intel::extract_cert_chain(quote) {
        Ok(chain) => chain,
        Err(e) => {
            section.add("error", e);
            return section;
        }
    };
    let Some(leaf) = chain.first() else {
        section.add("error", "empty PCK chain");
        return section;
    };

    cert_fields(&mut section, "", leaf);
    match intel::parse_pck_extension_with::<RustCryptoConfig>(leaf) {
        Ok(ext) => {
            let flag = |flag: Option<bool>| {
                flag.map_or("absent".to_owned(), |f| f.to_string())
            };
            section.add("ppid", hex::display(&ext.ppid));
            section.add("fmspc", hex::display(&ext.fmspc));
            section.add("pce-id", hex::display(&ext.pce_id));
            section.add("pce-svn", ext.pce_svn);
            section.add("cpu-svn", hex::display(&ext.cpu_svn));
            section.add("sgx-type", ext.sgx_type);
            let instance_id =
                ext.platform_instance_id.as_deref().map(hex::encode);
            section
                .add("platform-instance-id", instance_id.unwrap_or_default());
            section.add("dynamic-platform", flag(ext.dynamic_platform));
            section.add("cached-keys", flag(ext.cached_keys));
            section.add("smt-enabled", flag(ext.smt_enabled));
        }
        Err(e) => section.add("sgx-extension-error", e),
    }
    for (i, der) in chain.iter().enumerate().skip(1) {
        cert_fields(&mut section, &format!("chain[{i}]."), der);
    }
    section
}

fn hcl_report(raw: &[u8]) -> Section {
    let mut section = Section::new("HCL report");
    let hcl = match HclReport::parse(raw) {
        Ok(hcl) => hcl,
        Err(e) => {
            section.add("error", e);
            return section;
        }
    };
    section.add("td-report.mrtd", hex::display(hcl.mr_td()));
    section.add("td-report.report-data", hex::display(hcl.report_data()));
    section.add("claims-sha256", sha256::digest(hcl.runtime_claims));

    let claims = match hcl.claims() {
        Ok(claims) => claims,
        Err(e) => {
            section.add("claims-error", e);
            return section;
        }
    };
    for key in &claims.keys {
        section.add(format!("keys.{}", key.kid), &key.kty);
    }
    let vm_configuration = claims.vm_configuration.as_ref();
    for (key, value) in vm_configuration
        .and_then(|v| v.as_object())
        .into_iter()
        .flatten()
    {
        let value = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned);
        section.add(format!("vm-configuration.{key}"), value);
    }
    if let Some(user_data) = &claims.user_data {
        section.add("user-data", user_data);
    }
    section
}

fn ak_chain(chain: &[Vec<u8>]) -> Section {
    let mut section = Section::new("AK certificate chain");
    if chain.is_empty() {
        section.add("error", "empty: no proof of cloud");
    }
    for (i, der) in chain.iter().enumerate() {
        cert_fields(&mut section, &format!("[{i}]."), der);
    }
    section
}

/// The TPM quote, then the PCR values it covers.
fn tpm_quote(quote: &TpmQuote) -> Vec<Section> {
    let mut section = Section::new("TPM quote");
    match QuoteAttest::parse(&quote.attest) {
        Ok(attest) => {
            section
                .add("qualified-signer", hex::display(attest.qualified_signer));
            section.add("extra-data", hex::display(attest.extra_data));
            section.add("clock", attest.clock);
            section.add("reset-count", attest.reset_count);
            section.add("restart-count", attest.restart_count);
            section.add("safe", attest.safe);
            section.add(
                "firmware-version",
                format!("{:#x}", attest.firmware_version),
            );
            for selection in &attest.pcr_selections {
                let alg = format!("pcr-select.{:#06x}", selection.hash_alg);
                section.add(alg, format!("{:?}", selection.pcrs));
            }
            section.add("pcr-digest", hex::display(attest.pcr_digest));
        }
        Err(e) => section.add("attest-error", e),
    }
    match QuoteSignature::parse(&quote.signature) {
        Ok(signature) => {
            let scheme = signature.scheme;
            section.add("signature", format!("{scheme:?}, SHA-256"));
        }
        Err(e) => section.add("signature-error", e),
    }

    let mut pcrs = Section::new("PCRs (SHA-256)");
    for (index, value) in &quote.pcrs {
        pcrs.add(index.to_string(), value);
    }
    vec![section, pcrs]
}

/// A certificate's identity, under `prefix`.
fn cert_fields(section: &mut Section, prefix: &str, der: &[u8]) {
    let cert = match Certificate::from_der(der) {
        Ok(cert) => cert,
        Err(e) => {
            section.add(format!("{prefix}error"), e);
            return;
        }
    };
    let tbs = cert.tbs_certificate();
    section.add(format!("{prefix}subject"), tbs.subject());
    section.add(format!("{prefix}issuer"), tbs.issuer());
    section.add(
        format!("{prefix}serial"),
        hex::display(tbs.serial_number().as_bytes()),
    );
    section.add(format!("{prefix}not-before"), tbs.validity().not_before);
    section.add(format!("{prefix}not-after"), tbs.validity().not_after);
    section.add(format!("{prefix}sha256"), sha256::digest(der));
}

#[cfg(test)]
mod test {
    use lexe_cloud_core::{
        attest::{AttestationDoc, Nonce, TdxEvidence, qualifying_data},
        measure::Sha256Digest,
    };

    use super::*;
    use crate::test_utils::*;

    fn field<'a>(sections: &'a [Section], title: &str, key: &str) -> &'a str {
        let section = sections.iter().find(|s| s.title == title).unwrap();
        let (_, value) = section.fields.iter().find(|(k, _)| k == key).unwrap();
        value
    }

    #[test]
    fn shows_a_real_azure_doc() {
        let sections = inspect(&azure_3_doc());
        let field = |title, key| field(&sections, title, key);
        let (nonce, tls_cert) = azure_3_challenge();

        assert_eq!(field("Document", "platform"), "azure-cvm");
        assert_eq!(
            field("PCK certificate", "ppid"),
            "3057232a80f3b2e054b69dcc46f9c7b8"
        );
        assert_eq!(field("PCK certificate", "fmspc"), "90c06f000000");
        assert_eq!(
            field("HCL report", "vm-configuration.vmUniqueId"),
            "6f417093-155c-4449-9680-bc614c460069"
        );
        assert_eq!(
            field("AK certificate chain", "[0].subject"),
            "CN=c12345067eb0.ConfidentialVM.Azure.windows.net"
        );
        assert_eq!(
            field("TPM quote", "extra-data"),
            hex::encode(&qualifying_data(&nonce, &tls_cert))
        );
        assert_eq!(field("TPM quote", "pcr-select.0x000b"), "[4, 9, 11]");
        assert_eq!(field("TPM quote", "signature"), "Pkcs1v15, SHA-256");
        assert_eq!(
            field("PCRs (SHA-256)", "4"),
            "b863cc12451d109d0339c3ece3cbf4ba06d52eb04f5a0939f9a85455c13478a5"
        );
    }

    #[test]
    fn shows_parse_errors() {
        let doc = AttestationDoc {
            version: AttestationDoc::VERSION,
            release: semver::Version::new(0, 1, 0),
            nonce: Nonce::new([1; 32]),
            tls_cert: Sha256Digest::new([2; 32]),
            evidence: Evidence::Tdx(TdxEvidence {
                td_quote: AZURE_2_QUOTE[..100].to_vec(),
            }),
        };
        let sections = inspect(&doc);
        assert_eq!(field(&sections, "Document", "platform"), "tdx");
        assert!(!field(&sections, "TD quote", "error").is_empty());
    }
}
