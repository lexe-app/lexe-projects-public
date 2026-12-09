//! What a home's checkers verified of the enclaves it calls, as each status
//! reports it. A checker is Tinfoil's `tinfoil-proxy`, which verifies an
//! enclave before it passes any request on, and says what it verified in its
//! verification document: the release the enclave runs, its measurements,
//! and the keys the proxy pinned. Each is public, for a user to compare with
//! what Tinfoil publishes. A home reads the document from a program it
//! doesn't control, and a client reads the report from a home, so both
//! check it alike ([`EnclaveReport::try_from`]).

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
    pub code: Measurement,
    /// The measurement the enclave's hardware reported, which matched
    /// `code`.
    pub enclave: Measurement,
    /// The fingerprint of the TLS key the enclave attested, which the
    /// checker pins its connection to.
    pub tls_key: String,
    /// The HPKE key the enclave attested, which the checker seals each
    /// request's body to.
    pub hpke_key: String,
    /// When the checker verified the enclave, in unix milliseconds.
    pub verified_at: u64,
    /// The library that verified it, as `tinfoil-go` `0.15.0`.
    pub verifier: Program,
    /// The checker, as `tinfoil-proxy` `0.2.3`.
    pub proxy: Program,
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
    /// printable ASCII without spaces.
    fn try_from(report: UncheckedReport) -> Result<Self, OutOfBounds> {
        use helpers::{hex, host, name};
        let UncheckedReport {
            host: host_name,
            repo,
            release,
            digest,
            code,
            enclave,
            tls_key,
            hpke_key,
            verified_at: _,
            verifier,
            proxy,
        } = &report;
        host("host", host_name)?;
        name("repo", repo)?;
        release
            .as_deref()
            .map_or(Ok(()), |tag| name("release", tag))?;
        hex("digest", digest)?;
        helpers::measurement("code", code)?;
        helpers::measurement("enclave", enclave)?;
        hex("tls_key", tls_key)?;
        hex("hpke_key", hpke_key)?;
        for (field, program) in [("verifier", verifier), ("proxy", proxy)] {
            name(field, &program.name)?;
            name(field, &program.version)?;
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
            code: Measurement {
                kind: MULTI.to_owned(),
                registers: vec![snp.clone(), "75".repeat(48), "a7".repeat(48)],
            },
            enclave: Measurement {
                kind: SNP.to_owned(),
                registers: vec![snp],
            },
            tls_key: "cc".repeat(32),
            hpke_key: "d0".repeat(32),
            verified_at: 1_796_774_114_566,
            verifier: Program {
                name: "tinfoil-go".to_owned(),
                version: "0.15.0".to_owned(),
            },
            proxy: Program {
                name: "tinfoil-proxy".to_owned(),
                version: "0.2.3".to_owned(),
            },
        }
    }

    /// A verified check, as it goes over the wire and back.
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
        assert_eq!(serde_json::to_value(&enclaves).unwrap(), json);
        assert_eq!(serde_json::from_value::<Enclaves>(json).unwrap(), enclaves);

        let direct = Enclaves {
            models: EnclaveCheck::Direct,
            search: None,
        };
        let json = json!({ "models": { "state": "direct" } });
        assert_eq!(serde_json::to_value(&direct).unwrap(), json);
        assert_eq!(serde_json::from_value::<Enclaves>(json).unwrap(), direct);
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

    /// Each field is refused out of its bounds or alphabet, and each bound
    /// is inclusive.
    #[test]
    fn a_report_out_of_bounds_is_refused() {
        type Change = fn(&mut UncheckedReport);
        let hex = |n| "a".repeat(n);
        let cases: [(&str, Change); 19] = [
            ("host", |r| r.host = format!("{}.sh", "a".repeat(251))),
            ("host", |r| r.host = "router_0.tinfoil.sh".to_owned()),
            ("host", |r| r.host = String::new()),
            ("repo", |r| r.repo = "a".repeat(101)),
            ("repo", |r| r.repo = "tinfoilsh/model router".to_owned()),
            ("release", |r| r.release = Some("v0.0.1\n".to_owned())),
            ("digest", |r| r.digest = "a".repeat(129)),
            ("digest", |r| r.digest = "0x93".to_owned()),
            ("code", |r| r.code.kind = "a".repeat(201)),
            ("code", |r| r.code.kind = "predicate\u{7}".to_owned()),
            ("code", |r| r.code.kind = format!("{SNP}\u{202e}fdp")),
            ("code", |r| r.code.registers = vec!["aa".to_owned(); 9]),
            ("code", |r| r.code.registers.clear()),
            ("enclave", |r| r.enclave.registers[0].push('g')),
            ("tls_key", |r| r.tls_key = "cc:cc".to_owned()),
            ("hpke_key", |r| r.hpke_key.push(' ')),
            ("verifier", |r| r.verifier.name = "tinfoil go".to_owned()),
            ("verifier", |r| r.verifier.version = "é".to_owned()),
            ("proxy", |r| r.proxy.version = "a".repeat(101)),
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
        longest.code.kind = "a".repeat(200);
        longest.code.registers = vec![hex(128); 8];
        EnclaveReport::try_from(longest).unwrap();
    }
}
