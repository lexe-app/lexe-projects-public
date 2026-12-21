//! What a home's checkers verified of the enclaves it calls, as each status
//! reports it. A checker is Tinfoil's `tinfoil-proxy`, which verifies an
//! enclave before it passes any request on, and says what it verified in its
//! verification document: the release the enclave runs and the keys the
//! proxy pinned, and in 0.2's document the enclave's measurements as well.
//! Each is public, for a user to compare with what Tinfoil publishes. A home
//! reads the document from a program it doesn't control, and a client reads
//! the report from a home, so both check it alike
//! ([`EnclaveReport::try_from`]).
//!
//! Beside them, a chat's [`PrivacyLevel`]: whether its words go only to
//! enclaves that a home checked.

use std::ops::Deref;

use serde::{Deserialize, Serialize};
use serde_with::{DefaultOnError, serde_as};

/// What the home's checkers last verified of the enclaves it calls. A check
/// this version can't read, a report that fails its check among them, reads
/// as [`EnclaveCheck::Unknown`], so that the status still reads.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Enclaves {
    /// The models'.
    #[serde_as(as = "DefaultOnError")]
    #[serde(default)]
    pub models: EnclaveCheck,
    /// Web search's, unless the home has no web search.
    #[serde_as(as = "Option<DefaultOnError>")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<EnclaveCheck>,
}

/// What a service's checker last verified of its enclave, tagged by its
/// `state`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EnclaveCheck {
    /// The home calls the service with no checker between, as a computer
    /// whose provider isn't Tinfoil's, or a development stack, does.
    Direct,
    /// The checker is starting.
    Checking,
    /// No report could be read: the checker failed, isn't answering, or
    /// answered what the home can't read.
    Failed,
    /// What the checker's document says it last verified.
    Verified(Box<EnclaveReport>),
    /// A state this version doesn't know, or a report it refuses.
    #[default]
    #[serde(other)]
    Unknown,
}

/// Who besides the user can read a chat's words, by where the words go. A
/// home records a chat's level for the chat's life, and the server lists
/// each model's. The variants go from the most private, so the least private
/// of two levels is the greater.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyLevel {
    /// The words go only to enclaves that the home checked.
    Tee,
    /// A host outside any enclave reads the words and promises to keep
    /// nothing.
    Zdr,
    /// The words go wherever the home was told to send them, unchecked, as
    /// from a home that calls its provider directly. A level that this
    /// version doesn't know reads as this one, never as a more private one.
    #[serde(other)]
    Unchecked,
}

/// What a checker said it verified of an enclave, as its document says it,
/// not yet checked.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UncheckedReport {
    /// The enclave's host name, as `router-0.tinfoil.sh`.
    pub host: String,
    /// The GitHub repository of the release the enclave runs, as
    /// `tinfoilsh/confidential-model-router`.
    pub repo: String,
    /// That release's tag, as `v0.0.183`, if the document names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    /// The digest that Tinfoil's GitHub release and Sigstore's log give for
    /// the release.
    pub digest: String,
    /// The release's measurement, as its signed record gives it.
    // compat: A report from tinfoil-proxy 0.3's summary has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Measurement>,
    /// The measurement the enclave's hardware reported, which matched
    /// `code`.
    // compat: A report from tinfoil-proxy 0.3's summary has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enclave: Option<Measurement>,
    /// The enclave's hardware, as `sev-snp` or `tdx`, if the document
    /// names it.
    // compat: A report from tinfoil-proxy 0.2's document has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// The fingerprint of the TLS key the enclave attested, which the
    /// checker pins its connection to.
    pub tls_key: String,
    /// The HPKE key the enclave attested, which tinfoil-proxy 0.2 seals
    /// each request's body to.
    // compat: A report from tinfoil-proxy 0.3's summary has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hpke_key: Option<String>,
    /// When the checker verified the enclave, in unix milliseconds.
    pub verified_at: u64,
    /// The library that verified it, as `tinfoil-go` `0.15.0`.
    // compat: A report from tinfoil-proxy 0.3's summary has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verifier: Option<Program>,
    /// The checker, as `tinfoil-proxy` `0.3.0`.
    // compat: A report from tinfoil-proxy 0.3's summary has one only from a
    // machine home's own proxy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<Program>,
}

/// An enclave's measurement: the registers of the platform `kind` names.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    /// Tinfoil's predicate type, a URL such as
    /// `https://tinfoil.sh/predicate/sev-snp-guest/v2`.
    pub kind: String,
    /// In hex.
    pub registers: Vec<String>,
}

/// A program of Tinfoil's, as a document names it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Program {
    pub name: String,
    pub version: String,
}

/// An [`UncheckedReport`] whose every string is bounded and of its
/// alphabet, so that a client may show it as it is. Reading one checks it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedReport", into = "UncheckedReport")]
pub struct EnclaveReport(UncheckedReport);

/// Why a report was refused: the field out of its bounds or alphabet.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[error("the report's {0} is out of its bounds")]
pub struct OutOfBounds(pub &'static str);

impl EnclaveReport {
    /// The longest hex string: a register, a digest or a key.
    pub const MAX_HEX: usize = 128;
    pub const MAX_REGISTERS: usize = 8;
    /// The longest host name, as DNS has it.
    pub const MAX_HOST: usize = 253;
    /// The longest repository, tag, program name or version.
    pub const MAX_NAME: usize = 100;
    pub const MAX_KIND: usize = 200;
}

impl TryFrom<UncheckedReport> for EnclaveReport {
    type Error = OutOfBounds;

    /// `report`, unless a string in it is empty, over its bound, or holds a
    /// character outside its alphabet: hex, a host name's, or else
    /// printable ASCII without spaces. An absent field passes.
    fn try_from(report: UncheckedReport) -> Result<Self, OutOfBounds> {
        use helpers::{hex, host, name};
        let UncheckedReport {
            host: host_name,
            repo,
            release,
            digest,
            code,
            enclave,
            platform,
            tls_key,
            hpke_key,
            verified_at: _,
            verifier,
            proxy,
        } = &report;
        host("host", host_name)?;
        name("repo", repo)?;
        if let Some(tag) = release {
            name("release", tag)?;
        }
        hex("digest", digest)?;
        for (field, measurement) in [("code", code), ("enclave", enclave)] {
            if let Some(measurement) = measurement {
                helpers::measurement(field, measurement)?;
            }
        }
        if let Some(platform) = platform {
            name("platform", platform)?;
        }
        hex("tls_key", tls_key)?;
        if let Some(key) = hpke_key {
            hex("hpke_key", key)?;
        }
        for (field, program) in [("verifier", verifier), ("proxy", proxy)] {
            if let Some(program) = program {
                name(field, &program.name)?;
                name(field, &program.version)?;
            }
        }
        Ok(Self(report))
    }
}

impl From<EnclaveReport> for UncheckedReport {
    fn from(report: EnclaveReport) -> Self {
        report.0
    }
}

impl Deref for EnclaveReport {
    type Target = UncheckedReport;

    fn deref(&self) -> &UncheckedReport {
        &self.0
    }
}

mod helpers {
    use super::*;

    pub(super) fn hex(field: &'static str, s: &str) -> Result<(), OutOfBounds> {
        check(field, s, EnclaveReport::MAX_HEX, |c| c.is_ascii_hexdigit())
    }

    pub(super) fn host(
        field: &'static str,
        s: &str,
    ) -> Result<(), OutOfBounds> {
        let allowed = |c: char| c.is_ascii_alphanumeric() || "-.".contains(c);
        check(field, s, EnclaveReport::MAX_HOST, allowed)
    }

    pub(super) fn name(
        field: &'static str,
        s: &str,
    ) -> Result<(), OutOfBounds> {
        check(field, s, EnclaveReport::MAX_NAME, |c| c.is_ascii_graphic())
    }

    pub(super) fn kind(
        field: &'static str,
        s: &str,
    ) -> Result<(), OutOfBounds> {
        check(field, s, EnclaveReport::MAX_KIND, |c| c.is_ascii_graphic())
    }

    pub(super) fn measurement(
        field: &'static str,
        measurement: &Measurement,
    ) -> Result<(), OutOfBounds> {
        let Measurement {
            kind: of,
            registers,
        } = measurement;
        kind(field, of)?;
        let count = 1..=EnclaveReport::MAX_REGISTERS;
        if !count.contains(&registers.len()) {
            return Err(OutOfBounds(field));
        }
        registers
            .iter()
            .try_for_each(|register| hex(field, register))
    }

    /// Checks that `s` has 1 to `max` characters, each `allowed`.
    fn check(
        field: &'static str,
        s: &str,
        max: usize,
        allowed: impl Fn(char) -> bool,
    ) -> Result<(), OutOfBounds> {
        let fits = (1..=max).contains(&s.chars().count());
        match fits && s.chars().all(allowed) {
            true => Ok(()),
            false => Err(OutOfBounds(field)),
        }
    }
}

#[cfg(test)]
mod test {
    use serde_json::json;

    use super::*;

    const MULTI: &str = "https://tinfoil.sh/predicate/snp-tdx-multiplatform/v1";
    const SNP: &str = "https://tinfoil.sh/predicate/sev-snp-guest/v2";

    /// A report as Tinfoil's router enclave gives one.
    fn report() -> UncheckedReport {
        let snp = "e5".repeat(48);
        UncheckedReport {
            host: "router-0.tinfoil.sh".to_owned(),
            repo: "tinfoilsh/confidential-model-router".to_owned(),
            release: Some("v0.0.183".to_owned()),
            digest: "93".repeat(32),
            code: Some(Measurement {
                kind: MULTI.to_owned(),
                registers: vec![snp.clone(), "75".repeat(48), "a7".repeat(48)],
            }),
            enclave: Some(Measurement {
                kind: SNP.to_owned(),
                registers: vec![snp],
            }),
            platform: None,
            tls_key: "cc".repeat(32),
            hpke_key: Some("d0".repeat(32)),
            verified_at: 1_796_774_114_566,
            verifier: Some(Program {
                name: "tinfoil-go".to_owned(),
                version: "0.15.0".to_owned(),
            }),
            proxy: Some(Program {
                name: "tinfoil-proxy".to_owned(),
                version: "0.2.3".to_owned(),
            }),
        }
    }

    /// A report of Tinfoil's web search enclave, from a tinfoil-proxy 0.3
    /// summary.
    fn summary() -> UncheckedReport {
        UncheckedReport {
            host: "websearch.tinfoil.sh".to_owned(),
            repo: "tinfoilsh/confidential-websearch".to_owned(),
            release: Some("v0.6.6".to_owned()),
            digest: "99".repeat(32),
            code: None,
            enclave: None,
            platform: Some("sev-snp".to_owned()),
            tls_key: "6b".repeat(32),
            hpke_key: None,
            verified_at: 1_797_780_476_414,
            verifier: None,
            proxy: None,
        }
    }

    /// The value of a field that [`report`] has.
    fn some<T>(field: &mut Option<T>) -> &mut T {
        field.as_mut().unwrap()
    }

    /// A verified check, as it goes over the wire, byte for byte, and back.
    #[test]
    fn a_verified_check_reads_as_it_was_sent() {
        let verified = EnclaveReport::try_from(report()).unwrap();
        let enclaves = Enclaves {
            models: EnclaveCheck::Verified(Box::new(verified)),
            search: Some(EnclaveCheck::Checking),
        };
        let snp = "e5".repeat(48);
        let json = json!({
            "models": {
                "state": "verified",
                "host": "router-0.tinfoil.sh",
                "repo": "tinfoilsh/confidential-model-router",
                "release": "v0.0.183",
                "digest": "93".repeat(32),
                "code": {
                    "kind": MULTI,
                    "registers": [snp, "75".repeat(48), "a7".repeat(48)],
                },
                "enclave": { "kind": SNP, "registers": [snp] },
                "tls_key": "cc".repeat(32),
                "hpke_key": "d0".repeat(32),
                "verified_at": 1_796_774_114_566u64,
                "verifier": { "name": "tinfoil-go", "version": "0.15.0" },
                "proxy": { "name": "tinfoil-proxy", "version": "0.2.3" },
            },
            "search": { "state": "checking" },
        });
        // With `preserve_order`, `json!` keeps its keys in the order given.
        let sent = serde_json::to_string(&enclaves).unwrap();
        assert_eq!(sent, json.to_string());
        assert_eq!(serde_json::from_value::<Enclaves>(json).unwrap(), enclaves);

        let direct = Enclaves {
            models: EnclaveCheck::Direct,
            search: None,
        };
        let json = json!({ "models": { "state": "direct" } });
        assert_eq!(serde_json::to_value(&direct).unwrap(), json);
        assert_eq!(serde_json::from_value::<Enclaves>(json).unwrap(), direct);
    }

    /// A summary's report goes over the wire without the fields it lacks,
    /// and back.
    #[test]
    fn a_summarys_report_reads_as_it_was_sent() {
        let verified = EnclaveReport::try_from(summary()).unwrap();
        let check = EnclaveCheck::Verified(Box::new(verified));
        let json = json!({
            "state": "verified",
            "host": "websearch.tinfoil.sh",
            "repo": "tinfoilsh/confidential-websearch",
            "release": "v0.6.6",
            "digest": "99".repeat(32),
            "platform": "sev-snp",
            "tls_key": "6b".repeat(32),
            "verified_at": 1_797_780_476_414u64,
        });
        assert_eq!(serde_json::to_string(&check).unwrap(), json.to_string());
        assert_eq!(
            serde_json::from_value::<EnclaveCheck>(json).unwrap(),
            check
        );
    }

    /// A client from before a report could lack measurements reads a
    /// summary's report as unknown, and still reads a full report beside
    /// it.
    #[test]
    fn an_older_reader_reads_a_summarys_report_as_unknown() {
        /// [`UncheckedReport`] before a report could lack measurements.
        #[derive(Debug, PartialEq, Deserialize)]
        struct OlderReport {
            host: String,
            repo: String,
            #[serde(default)]
            release: Option<String>,
            digest: String,
            code: Measurement,
            enclave: Measurement,
            tls_key: String,
            hpke_key: String,
            verified_at: u64,
            verifier: Program,
            proxy: Program,
        }
        /// [`EnclaveCheck`] with [`OlderReport`], in part.
        #[derive(Debug, Default, PartialEq, Deserialize)]
        #[serde(tag = "state", rename_all = "snake_case")]
        enum OlderCheck {
            Verified(Box<OlderReport>),
            #[default]
            #[serde(other)]
            Unknown,
        }
        /// [`Enclaves`] with [`OlderCheck`].
        #[serde_as]
        #[derive(Debug, Deserialize)]
        struct OlderEnclaves {
            #[serde_as(as = "DefaultOnError")]
            #[serde(default)]
            models: OlderCheck,
            #[serde_as(as = "Option<DefaultOnError>")]
            #[serde(default)]
            search: Option<OlderCheck>,
        }

        let summary = EnclaveReport::try_from(summary()).unwrap();
        let json = serde_json::to_value(&summary).unwrap();
        assert!(serde_json::from_value::<OlderReport>(json).is_err());

        let full = EnclaveReport::try_from(report()).unwrap();
        let enclaves = Enclaves {
            models: EnclaveCheck::Verified(Box::new(full)),
            search: Some(EnclaveCheck::Verified(Box::new(summary))),
        };
        let json = serde_json::to_value(&enclaves).unwrap();
        let read = serde_json::from_value::<OlderEnclaves>(json).unwrap();
        assert!(matches!(read.models, OlderCheck::Verified(_)));
        assert_eq!(read.search, Some(OlderCheck::Unknown));
    }

    /// A state this version doesn't know, a check that isn't one, and a
    /// report that fails its check read as unknown, beside the checks that
    /// read.
    #[test]
    fn a_check_it_cant_read_is_unknown() {
        let mut bad = serde_json::to_value(report()).unwrap();
        bad["host"] = json!("router 0");
        bad["state"] = json!("verified");
        let cases = [json!({ "state": "attested_twice" }), json!(7), bad];
        for check in cases {
            let failed = json!({ "state": "failed" });
            let json = json!({ "models": check, "search": failed });
            let expected = Enclaves {
                models: EnclaveCheck::Unknown,
                search: Some(EnclaveCheck::Failed),
            };
            assert_eq!(
                serde_json::from_value::<Enclaves>(json).unwrap(),
                expected
            );
        }
        let json = json!({ "search": { "state": "verified" } });
        let expected = Enclaves {
            models: EnclaveCheck::Unknown,
            search: Some(EnclaveCheck::Unknown),
        };
        assert_eq!(serde_json::from_value::<Enclaves>(json).unwrap(), expected);
    }

    /// Each level reads as it was sent, and one this version doesn't know as
    /// the least private.
    #[test]
    fn an_unknown_level_reads_as_unchecked() {
        use PrivacyLevel::{Tee, Unchecked, Zdr};
        for (level, name) in
            [(Tee, "tee"), (Zdr, "zdr"), (Unchecked, "unchecked")]
        {
            assert_eq!(serde_json::to_value(level).unwrap(), json!(name));
            let read = serde_json::from_value::<PrivacyLevel>(json!(name));
            assert_eq!(read.unwrap(), level);
        }
        let later =
            serde_json::from_value::<PrivacyLevel>(json!("unknown_level"));
        assert_eq!(later.unwrap(), Unchecked);
        assert!(Tee < Zdr && Zdr < Unchecked);
    }

    /// Each field is refused out of its bounds or alphabet, and each bound
    /// is inclusive.
    #[test]
    fn a_report_out_of_bounds_is_refused() {
        type Change = fn(&mut UncheckedReport);
        let hex = |n| "a".repeat(n);
        let cases: [(&str, Change); 20] = [
            ("host", |r| r.host = format!("{}.sh", "a".repeat(251))),
            ("host", |r| r.host = "router_0.tinfoil.sh".to_owned()),
            ("host", |r| r.host = String::new()),
            ("repo", |r| r.repo = "a".repeat(101)),
            ("repo", |r| r.repo = "tinfoilsh/model router".to_owned()),
            ("release", |r| r.release = Some("v0.0.1\n".to_owned())),
            ("digest", |r| r.digest = "a".repeat(129)),
            ("digest", |r| r.digest = "0x93".to_owned()),
            ("code", |r| some(&mut r.code).kind = "a".repeat(201)),
            ("code", |r| {
                some(&mut r.code).kind = "predicate\u{7}".to_owned();
            }),
            ("code", |r| {
                some(&mut r.code).kind = format!("{SNP}\u{202e}fdp");
            }),
            ("code", |r| {
                some(&mut r.code).registers = vec!["aa".to_owned(); 9];
            }),
            ("code", |r| some(&mut r.code).registers.clear()),
            ("enclave", |r| some(&mut r.enclave).registers[0].push('g')),
            ("platform", |r| r.platform = Some("sev snp".to_owned())),
            ("tls_key", |r| r.tls_key = "cc:cc".to_owned()),
            ("hpke_key", |r| some(&mut r.hpke_key).push(' ')),
            ("verifier", |r| {
                some(&mut r.verifier).name = "tinfoil go".to_owned();
            }),
            ("verifier", |r| {
                some(&mut r.verifier).version = "é".to_owned();
            }),
            ("proxy", |r| some(&mut r.proxy).version = "a".repeat(101)),
        ];
        for (field, change) in cases {
            let mut changed = report();
            change(&mut changed);
            let refused = EnclaveReport::try_from(changed);
            assert_eq!(refused, Err(OutOfBounds(field)), "{field}");
        }

        let mut longest = report();
        longest.host = format!("{}.sh", "a".repeat(250));
        longest.repo = "a".repeat(100);
        longest.release = None;
        longest.digest = hex(128);
        let code = some(&mut longest.code);
        code.kind = "a".repeat(200);
        code.registers = vec![hex(128); 8];
        longest.platform = Some("a".repeat(100));
        EnclaveReport::try_from(longest).unwrap();
    }
}
