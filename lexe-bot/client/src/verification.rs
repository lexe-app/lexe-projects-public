//! What this device checked of the hosts it gives the cloud home's secrets
//! to, for Settings' Verification page: the cloud home's host, before it
//! provisions it, and the key service's, before it leaves the cloud home's
//! key there. Beside them, what the cloud home last reported of its
//! checkers, which verify Tinfoil's enclaves for it: this device checks no
//! enclave itself.
//!
//! The device keeps the last check of each host that passed, and the last
//! that failed after it, as it saw them, and the cloud home's last report:
//! in its own storage, neither sealed nor synced, which a sign-out clears
//! with the rest. Nothing is fetched and no check runs for the page. A kept
//! record is read as untrusted: one that is too large, doesn't parse or
//! holds a field out of bounds reads as none.

use dcap_qvl::TcbStatus;
use lexe_bot_core::{
    enclave::{EnclaveCheck, EnclaveReport, Enclaves, Measurement, Program},
    log::HomeKind as LogHomeKind,
    text,
};
use lexe_cloud_attest::Verified;
use lexe_cloud_core::{
    measure::{Measurements, Sha256Digest},
    role::{RecordedRole, Role},
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{account::AccountState, config::Config, view::ErrorView};

// --- Views --- //

/// What this device checked of the hosts that the cloud home's key goes
/// to.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct VerificationView {
    pub cloud_home: HostCheckView,
    /// The host of lexe.cloud's key service.
    pub key_host: HostCheckView,
    /// What the cloud home last reported of its checkers, if it has.
    pub enclaves: Option<EnclavesView>,
    /// The lexe.cloud release from which a cloud home reports them.
    pub enclaves_since: String,
    /// The release log this build trusts; `None` in a development build,
    /// which trusts any host.
    pub log: Option<ReleaseLogView>,
    /// Whether the account has a computer of its own.
    pub computer: bool,
    /// lexe.cloud's page that verifies a host.
    pub verify_url: String,
    /// lexe.cloud's page that shows its release log.
    pub log_url: String,
}

/// A release log, by its name.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ReleaseLogView {
    pub name: String,
    /// Its public key, in hex.
    pub key: String,
}

/// This device's checks of a host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct HostCheckView {
    /// The last that passed.
    pub passed: Option<PassedCheckView>,
    /// The last, if it failed after `passed`.
    pub failed: Option<FailedCheckView>,
}

/// A check that passed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PassedCheckView {
    /// In unix milliseconds, by this device's clock.
    pub at: u64,
    /// What the host proved; `None` in a development build, whose hosts'
    /// evidence is fake and proves only that the host answered on the
    /// connection checked.
    pub proof: Option<ProofView>,
}

/// What a host proved.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ProofView {
    /// Whether a virtual TPM that Microsoft certified signed its
    /// measurements, as on an Azure confidential VM.
    pub vtpm: bool,
    /// Whether its virtual TPM records that it is a key host, which has run
    /// no tenant since it started; never for the cloud home's host.
    pub key_host_role: bool,
    /// The lexe.cloud release it runs.
    pub version: String,
    /// That release, as the log names it; `None` if the build trusts any
    /// release.
    pub release: Option<ReleaseView>,
    pub tcb: TcbView,
    /// Its live measurements, named as lexe.cloud's pages name them.
    pub measurements: Vec<MeasurementView>,
    /// Whether the check proved a desktop reservation for this account on
    /// that boot. A legacy desktop check gives `false`. Older records and
    /// non-desktop checks give `None`.
    pub desktop_wake: Option<bool>,
}

/// A lexe.cloud release, as its log names it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ReleaseView {
    /// When it was released, as "2026-11-07".
    pub date: String,
    /// The git revision it was built from, cut to 12 characters.
    pub revision: String,
    /// The SHA-256 of its image, in hex.
    pub image: String,
    /// Where it says how to rebuild it, if a UI may link there: an `https`
    /// address that opens the host it shows.
    pub link: Option<String>,
}

/// A measurement, or a value checked beside it, by its name.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct MeasurementView {
    pub name: String,
    /// In hex, but for an enclave's measurement type and verifier.
    pub value: String,
}

/// How Intel rates a host's firmware, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TcbView {
    UpToDate,
    /// Intel lists advisories for its level, which lexe.cloud accepts.
    Advisories {
        ids: Vec<String>,
    },
}

/// A check that failed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct FailedCheckView {
    /// In unix milliseconds, by this device's clock.
    pub at: u64,
    /// Why, as the wake or the deposit that it failed showed it.
    pub error: String,
}

/// What the cloud home last reported of its checkers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct EnclavesView {
    /// When this device got the report, in unix milliseconds, by its clock.
    pub at: u64,
    pub models: EnclaveCheckView,
    /// Web search's, unless the home has no web search.
    pub search: Option<EnclaveCheckView>,
}

/// What a service's checker last verified of its enclave, tagged by its
/// `state`, as [`EnclaveCheck`] says.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EnclaveCheckView {
    Direct,
    Checking,
    Failed,
    Verified { report: EnclaveReportView },
    Unknown,
}

/// What a checker verified of an enclave, as a UI shows it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct EnclaveReportView {
    /// The enclave's host name.
    pub host: String,
    /// The GitHub repository of the release it runs.
    pub repo: String,
    /// That release's tag, if the report names it.
    pub release: Option<String>,
    /// That release's page on GitHub, if a UI may link there.
    pub release_link: Option<String>,
    /// When the checker verified the enclave, in unix milliseconds, by the
    /// home's clock.
    pub verified_at: u64,
    /// The checker, by name and version, if the report names it.
    pub proxy: Option<String>,
    /// What the report has of the release's digest, both measurements, the
    /// enclave's platform, its keys and the library that verified them,
    /// named as a list shows them.
    pub measurements: Vec<MeasurementView>,
}

impl AccountState {
    pub fn verification_view(&self) -> VerificationView {
        let verification = &self.verification;
        let cloud_url = &verification.cloud_url;
        let computer = self.homes().into_iter().any(|home| {
            !home.retired && *home.home_kind == LogHomeKind::Machine
        });
        VerificationView {
            cloud_home: verification.cloud_home.view(Host::CloudHome),
            key_host: verification.key_host.view(Host::KeyHost),
            enclaves: verification.enclaves.as_ref().map(EnclaveChecks::view),
            enclaves_since: EnclaveChecks::SINCE.to_owned(),
            log: verification.log.clone(),
            computer,
            verify_url: format!("{cloud_url}/verify"),
            log_url: format!("{cloud_url}/transparency"),
        }
    }
}

// --- The record --- //

/// A host that this device checks.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Host {
    CloudHome,
    KeyHost,
}

/// The account's checks, with what the page shows beside them, from the
/// client's config.
#[derive(Clone, Debug, Default)]
pub(crate) struct Verification {
    pub cloud_home: HostChecks,
    pub key_host: HostChecks,
    pub enclaves: Option<EnclaveChecks>,
    log: Option<ReleaseLogView>,
    /// lexe.cloud's origin, which serves its site too.
    cloud_url: String,
}

/// This device's checks of a host, as it keeps them under [`Host::key`].
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct HostChecks {
    /// The last that passed.
    passed: Option<Passed>,
    /// The last, if it failed after `passed`.
    failed: Option<Failed>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Passed {
    /// In unix milliseconds, by this device's clock.
    at: u64,
    /// `None` for a host whose evidence is fake, of which only the binding
    /// to the connection is checked.
    proof: Option<Proof>,
}

/// What a host proved, from its [`Verified`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Proof {
    version: String,
    release: Option<Release>,
    tcb: Tcb,
    measurements: Measurements,
    /// Whether its virtual TPM records that it is a key host. Absent from
    /// an older record, which reads as not recorded.
    #[serde(default)]
    key_host_role: bool,
    /// Historical desktop check on that boot only. Legacy is false.
    /// Older records and non-desktop checks say nothing about admission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    desktop_wake: Option<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Release {
    date: String,
    revision: String,
    image_id: Sha256Digest,
    /// Empty if it was out of bounds.
    url: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Tcb {
    UpToDate,
    Advisories { ids: Vec<String> },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Failed {
    /// In unix milliseconds, by this device's clock.
    at: u64,
    error: String,
}

/// What the cloud home last reported of its checkers, as this device keeps
/// it under [`Self::KEY`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct EnclaveChecks {
    /// When this device got it, in unix milliseconds, by its clock.
    at: u64,
    models: EnclaveCheck,
    search: Option<EnclaveCheck>,
}

impl Host {
    /// What a check's error calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::CloudHome => "Cloud's server",
            Self::KeyHost => "lexe.cloud's key server",
        }
    }

    /// Where the device keeps its checks.
    pub fn key(self) -> &'static str {
        match self {
            Self::CloudHome => "host-checks:cloud-home",
            Self::KeyHost => "host-checks:key-host",
        }
    }
}

impl Verification {
    /// No checks yet, by a client built with `config`.
    pub fn new(config: &Config) -> Self {
        let log = config.release_log.as_ref().map(|log| ReleaseLogView {
            name: log.log_name.clone(),
            key: log.log_key.to_string(),
        });
        Self {
            log,
            cloud_url: config.cloud_url.clone(),
            ..Self::default()
        }
    }

    pub fn checks(&self, host: Host) -> &HostChecks {
        match host {
            Host::CloudHome => &self.cloud_home,
            Host::KeyHost => &self.key_host,
        }
    }

    pub fn set_checks(&mut self, host: Host, checks: HostChecks) {
        match host {
            Host::CloudHome => self.cloud_home = checks,
            Host::KeyHost => self.key_host = checks,
        }
    }
}

impl HostChecks {
    /// The most a kept record may take, in bytes.
    const MAX_BYTES: usize = 16 * 1024;

    /// The checks kept as `json`; none if they are too large, don't parse
    /// or hold a field out of bounds. A failure that isn't later than the
    /// pass is dropped, as [`Self::fail`] never keeps one.
    pub fn kept(json: &[u8]) -> Self {
        let checks = (json.len() <= Self::MAX_BYTES)
            .then(|| serde_json::from_slice::<Self>(json).ok())
            .flatten();
        let mut checks = checks.filter(Self::bounded).unwrap_or_default();
        let passed_at = checks.passed.as_ref().map(|passed| passed.at);
        checks
            .failed
            .take_if(|failed| passed_at.is_some_and(|at| failed.at <= at));
        checks
    }

    /// A check at `at` passed, proving `proof`, which clears any failure.
    pub fn pass(&mut self, at: u64, proof: Option<Proof>) {
        self.passed = Some(Passed { at, proof });
        self.failed = None;
    }

    /// A check at `at` failed with `error`. It came after the last pass, so
    /// it is dated after it even if the clock was set back.
    pub fn fail(&mut self, at: u64, error: &ErrorView) {
        let after_pass = self.passed.as_ref().map(|p| p.at.saturating_add(1));
        let at = at.max(after_pass.unwrap_or_default());
        let error = bounds::cut(&error.message, bounds::ERROR);
        self.failed = Some(Failed { at, error });
    }

    /// The checks of `host`, as the page shows them.
    fn view(&self, host: Host) -> HostCheckView {
        let passed = self.passed.as_ref().map(|passed| PassedCheckView {
            at: passed.at,
            proof: passed.proof.as_ref().map(|proof| proof.view(host)),
        });
        let failed = self.failed.as_ref().map(|failed| FailedCheckView {
            at: failed.at,
            error: failed.error.clone(),
        });
        HostCheckView { passed, failed }
    }

    fn bounded(&self) -> bool {
        let passed = self.passed.as_ref().and_then(|p| p.proof.as_ref());
        let failed = self.failed.as_ref();
        passed.is_none_or(Proof::bounded)
            && failed.is_none_or(|f| bounds::fits(&f.error, bounds::ERROR))
    }
}

impl Proof {
    /// What `verified` proved of its host.
    pub fn of(verified: &Verified, desktop_wake: Option<bool>) -> Self {
        let quote = &verified.quote;
        let tcb = match quote.tcb_status {
            TcbStatus::UpToDate => Tcb::UpToDate,
            // `verify` passes no status that lexe.cloud doesn't accept.
            _ => Tcb::Advisories {
                ids: quote
                    .advisory_ids
                    .iter()
                    .take(bounds::IDS)
                    .map(|id| bounds::cut(id, bounds::FIELD))
                    .collect(),
            },
        };
        let release = verified.release.as_ref().map(|release| Release {
            date: bounds::cut(&release.release_date, bounds::FIELD),
            revision: bounds::cut(&release.revision, bounds::FIELD),
            image_id: release.image_id,
            url: Some(&release.release_url)
                .filter(|url| bounds::fits(url, bounds::URL))
                .cloned()
                .unwrap_or_default(),
        });
        let key_host = RecordedRole::Role(Role::KmsHost);
        Self {
            version: bounds::cut(&verified.version.to_string(), bounds::FIELD),
            release,
            tcb,
            measurements: verified.measurements,
            key_host_role: verified.role == Some(key_host),
            desktop_wake,
        }
    }

    /// What `host` proved, as the page shows it.
    fn view(&self, host: Host) -> ProofView {
        let release = self.release.as_ref().map(|release| ReleaseView {
            date: release.date.clone(),
            revision: release.revision.chars().take(12).collect(),
            image: release.image_id.to_string(),
            link: Some(&release.url).filter(|url| https_link(url)).cloned(),
        });
        let tcb = match &self.tcb {
            Tcb::UpToDate => TcbView::UpToDate,
            Tcb::Advisories { ids } => TcbView::Advisories { ids: ids.clone() },
        };
        let measurements = match self.measurements {
            Measurements::AzureCvm(m) => vec![
                ("PCR 4", m.pcr4.to_string()),
                ("PCR 9", m.pcr9.to_string()),
                ("PCR 11", m.pcr11.to_string()),
            ],
            Measurements::Tdx(m) => vec![
                ("MRTD", m.mrtd.to_string()),
                ("RTMR 0", m.rtmr0.to_string()),
                ("RTMR 1", m.rtmr1.to_string()),
                ("RTMR 2", m.rtmr2.to_string()),
                ("RTMR 3", m.rtmr3.to_string()),
            ],
        };
        let measurements = measurements.into_iter().map(|(name, value)| {
            let name = name.to_owned();
            MeasurementView { name, value }
        });
        let vtpm = matches!(self.measurements, Measurements::AzureCvm(_));
        let desktop_wake = self.desktop_wake.filter(|&reserved| {
            host == Host::CloudHome
                && !self.key_host_role
                && (!reserved || (vtpm && release.is_some()))
        });
        ProofView {
            vtpm,
            key_host_role: host == Host::KeyHost && self.key_host_role,
            version: self.version.clone(),
            release,
            tcb,
            measurements: measurements.collect(),
            desktop_wake,
        }
    }

    fn bounded(&self) -> bool {
        use bounds::{FIELD, fits};
        let release = self.release.as_ref().is_none_or(|r| {
            fits(&r.date, FIELD)
                && fits(&r.revision, FIELD)
                && fits(&r.url, bounds::URL)
        });
        let tcb = match &self.tcb {
            Tcb::UpToDate => true,
            Tcb::Advisories { ids } =>
                ids.len() <= bounds::IDS && ids.iter().all(|id| fits(id, FIELD)),
        };
        fits(&self.version, FIELD) && release && tcb
    }
}

impl EnclaveChecks {
    /// Where the device keeps it.
    pub const KEY: &str = "enclave-checks:cloud-home";
    /// The lexe.cloud release from which a cloud home reports its checkers,
    /// which the page names until one has. If the report ships in another
    /// release, this is the one place to correct.
    const SINCE: &str = "0.0.53";
    /// The most a kept record may take, in bytes: more than two reports at
    /// their bounds.
    const MAX_BYTES: usize = 16 * 1024;

    /// The cloud home's report `enclaves`, which this device got at `at`.
    pub fn new(at: u64, enclaves: Enclaves) -> Self {
        let Enclaves { models, search } = enclaves;
        Self { at, models, search }
    }

    /// The report kept as `json`, or none if it is too large or doesn't
    /// parse. Parsing checks each report again.
    pub fn kept(json: &[u8]) -> Option<Self> {
        let fits = json.len() <= Self::MAX_BYTES;
        fits.then(|| serde_json::from_slice(json).ok()).flatten()
    }

    /// What its models' checker verified.
    pub fn models(&self) -> &EnclaveCheck {
        &self.models
    }

    /// The report, as the page shows it.
    fn view(&self) -> EnclavesView {
        EnclavesView {
            at: self.at,
            models: EnclaveCheckView::of(&self.models),
            search: self.search.as_ref().map(EnclaveCheckView::of),
        }
    }
}

impl EnclaveCheckView {
    pub(crate) fn of(check: &EnclaveCheck) -> Self {
        match check {
            EnclaveCheck::Direct => Self::Direct,
            EnclaveCheck::Checking => Self::Checking,
            EnclaveCheck::Failed => Self::Failed,
            EnclaveCheck::Verified(report) => Self::Verified {
                report: EnclaveReportView::of(report),
            },
            EnclaveCheck::Unknown => Self::Unknown,
        }
    }
}

impl EnclaveReportView {
    fn of(report: &EnclaveReport) -> Self {
        let program = |p: &Program| format!("{} {}", p.name, p.version);
        let row = |name: &str, value: String| MeasurementView {
            name: name.to_owned(),
            value,
        };
        let digest = row("Release digest", report.digest.clone());
        let code = report.code.iter().flat_map(|m| Self::rows("Code", m));
        let enclave =
            report.enclave.iter().flat_map(|m| Self::rows("Enclave", m));
        let platform = report.platform.clone().map(|p| row("Platform", p));
        let tls_key = row("TLS key fingerprint", report.tls_key.clone());
        let hpke_key = report.hpke_key.clone().map(|key| row("HPKE key", key));
        let verifier = report
            .verifier
            .as_ref()
            .map(|v| row("Verifier", program(v)));
        let measurements = [digest]
            .into_iter()
            .chain(code)
            .chain(enclave)
            .chain(platform)
            .chain([tls_key])
            .chain(hpke_key)
            .chain(verifier)
            .collect();
        let release = report.release.as_deref();
        Self {
            host: report.host.clone(),
            repo: report.repo.clone(),
            release: release.map(str::to_owned),
            release_link: release
                .and_then(|tag| Self::release_link(&report.repo, tag)),
            verified_at: report.verified_at,
            proxy: report.proxy.as_ref().map(program),
            measurements,
        }
    }

    /// The rows of the measurement `of` names: its type, then each register,
    /// numbered if it has more than one.
    fn rows(of: &str, measurement: &Measurement) -> Vec<MeasurementView> {
        let Measurement { kind, registers } = measurement;
        let numbered = registers.len() > 1;
        let registers = registers.iter().zip(1..).map(|(register, n)| {
            let name = match numbered {
                true => format!("{of} register {n}"),
                false => format!("{of} register"),
            };
            MeasurementView {
                name,
                value: register.clone(),
            }
        });
        let kind = MeasurementView {
            name: format!("{of} measurement type"),
            value: kind.clone(),
        };
        std::iter::once(kind).chain(registers).collect()
    }

    /// The GitHub page of release `tag` of `repo`, if a UI may link to it:
    /// `repo` is `owner/name`, and each part and `tag` are of ASCII letters,
    /// digits, `.`, `_` and `-`, not starting with a `.`.
    fn release_link(repo: &str, tag: &str) -> Option<String> {
        let plain = |part: &str| {
            let allowed =
                |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
            !part.is_empty()
                && !part.starts_with('.')
                && part.chars().all(allowed)
        };
        let (owner, name) = repo.split_once('/')?;
        let url = format!("https://github.com/{repo}/releases/tag/{tag}");
        let plain = [owner, name, tag].into_iter().all(plain);
        (plain && https_link(&url)).then_some(url)
    }
}

#[cfg(feature = "fake")]
impl Verification {
    /// Checks at `at` of a staging build's hosts that passed, with made-up
    /// values: the cloud home's host up to date, the key host's with an
    /// advisory and its role recorded. With them, the cloud home's report
    /// at `at` that ten minutes before, its models' checker verified
    /// Tinfoil's router enclave, and its web search's checker verified
    /// Tinfoil's web search enclave and served a summary.
    pub(crate) fn fake(at: u64) -> Self {
        use lexe_bot_core::{deploy::Deployment, version::Software};
        use lexe_cloud_core::measure::AzureCvmMeasurements;

        let software = Software::this_build(Software::APP, "fake");
        let config =
            Config::deployed(Deployment::Staging, String::new(), software);
        let proof = |tcb, key_host_role| Proof {
            version: "0.4.2".to_owned(),
            release: Some(Release {
                date: "2026-12-01".to_owned(),
                revision: "4f1c2a9e7b3d5c8a1e0f6b2d9c4a7e3f1b5d8c2a".to_owned(),
                image_id: Sha256Digest::new([0x5a; 32]),
                url: "https://example.invalid/lexe-cloud/v0.4.2".to_owned(),
            }),
            tcb,
            measurements: Measurements::AzureCvm(AzureCvmMeasurements {
                pcr4: Sha256Digest::new([0x4c; 32]),
                pcr9: Sha256Digest::new([0x9e; 32]),
                pcr11: Sha256Digest::new([0xb1; 32]),
            }),
            key_host_role,
            desktop_wake: None,
        };
        let advisories = Tcb::Advisories {
            ids: vec!["INTEL-SA-00837".to_owned()],
        };
        let mut verification = Self::new(&config);
        verification
            .cloud_home
            .pass(at, Some(proof(Tcb::UpToDate, false)));
        verification
            .key_host
            .pass(at, Some(proof(advisories, true)));
        let verified_at = at.saturating_sub(10 * 60 * 1000);
        let verified = |report| EnclaveCheck::Verified(Box::new(report));
        let enclaves = Enclaves {
            models: verified(router_report(verified_at)),
            search: Some(verified(search_report(verified_at))),
        };
        verification.enclaves = Some(EnclaveChecks::new(at, enclaves));
        verification
    }
}

/// A report of Tinfoil's router enclave, verified at `verified_at`, with
/// the values of a document that Tinfoil's proxy served.
#[cfg(any(test, feature = "fake"))]
pub(crate) fn router_report(verified_at: u64) -> EnclaveReport {
    use lexe_bot_core::enclave::UncheckedReport;

    let snp = "e518dffa3f52e2b80ff76ed0971c9c00ab4b5023fc243431bc50f4d83ec6a62e\
               c61cb6e40a267cdea3e6221ef230ef2a";
    let report = UncheckedReport {
        host: "router-0.tinfoil.sh".to_owned(),
        repo: "tinfoilsh/confidential-model-router".to_owned(),
        release: Some("v0.0.183".to_owned()),
        digest:
            "9377e043a4710799853e2ed0384b971f0f1b7af51ae9d5939242cd956c4b0279"
                .to_owned(),
        code: Some(Measurement {
            kind: "https://tinfoil.sh/predicate/snp-tdx-multiplatform/v1"
                .to_owned(),
            registers: vec![
                snp.to_owned(),
                "758adac43a82a5f3146342660caefea0a7714414dd9055c4a56d150227\
                 3d85bbad86d625096a206c9335c23d05df3f99"
                    .to_owned(),
                "a77dc4c1c382781b866d07d99f4db82442195f3b03f6b28f95f4f9a851\
                 1a5898e01e637fdf9084e63a5529b0e6321fe7"
                    .to_owned(),
            ],
        }),
        enclave: Some(Measurement {
            kind: "https://tinfoil.sh/predicate/sev-snp-guest/v2".to_owned(),
            registers: vec![snp.to_owned()],
        }),
        platform: None,
        tls_key:
            "cccfb2b8e7dd643ea0c6c7c28b6c28198ff95f79cc45c1eba88922e499b2c295"
                .to_owned(),
        hpke_key: Some(
            "d0faa32ef9fe9fe6fb6a91c5f0c1203a651688daeb2e1afb6bcf087e96726154"
                .to_owned(),
        ),
        verified_at,
        verifier: Some(Program {
            name: "tinfoil-go".to_owned(),
            version: "0.15.0".to_owned(),
        }),
        proxy: Some(Program {
            name: "tinfoil-proxy".to_owned(),
            version: "0.2.3".to_owned(),
        }),
    };
    EnclaveReport::try_from(report).expect("in bounds")
}

/// A report of Tinfoil's web search enclave, verified at `verified_at`,
/// with the values of a summary that tinfoil-proxy 0.3 served.
#[cfg(any(test, feature = "fake"))]
pub(crate) fn search_report(verified_at: u64) -> EnclaveReport {
    use lexe_bot_core::enclave::UncheckedReport;

    let report = UncheckedReport {
        host: "websearch.tinfoil.sh".to_owned(),
        repo: "tinfoilsh/confidential-websearch".to_owned(),
        release: Some("v0.6.6".to_owned()),
        digest:
            "992d209f9a80604890807cc9b511d5b0ab33b8b522b5bcbbef90531818c38dcc"
                .to_owned(),
        code: None,
        enclave: None,
        platform: Some("sev-snp".to_owned()),
        tls_key:
            "6bbce14f89f30ada19ea7b2ff9b75c9d11b92431db6bffd5c78ea380c496aba5"
                .to_owned(),
        hpke_key: None,
        verified_at,
        verifier: None,
        proxy: None,
    };
    EnclaveReport::try_from(report).expect("in bounds")
}

/// Whether `url` is an `https` address that a UI may link to: one that
/// opens the host it shows, as [`text::web_link`] checks, written with `//`
/// and a host, and without a space or control character, which both UIs'
/// own rules refuse as well.
fn https_link(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    let host = rest
        .strip_prefix("//")
        .and_then(|rest| rest.split(['/', '?', '#', ':']).next())
        .unwrap_or_default();
    let plain = !url.chars().any(|c| c.is_whitespace() || c.is_control());
    scheme.eq_ignore_ascii_case("https")
        && !host.is_empty()
        && plain
        && text::web_link(url)
}

/// The bounds of a kept record's text, in characters.
mod bounds {
    use super::*;

    /// A version, a date, a revision or an advisory's id.
    pub(super) const FIELD: usize = 64;
    /// The most advisory ids kept.
    pub(super) const IDS: usize = 64;
    pub(super) const URL: usize = 512;
    pub(super) const ERROR: usize = 1000;

    /// `text` as a label within `max`, cut if longer.
    pub(super) fn cut(text: &str, max: usize) -> String {
        text::cut_label(text, max).unwrap_or_default()
    }

    /// Whether `text` is empty, or a label within `max` as [`cut`] makes.
    pub(super) fn fits(text: &str, max: usize) -> bool {
        text.is_empty() || text::label(text, max).as_deref() == Some(text)
    }
}

#[cfg(test)]
mod test {
    use dcap_qvl::{PckCertFlag, PckIdentity, quote::TDReport10};
    use lexe_bot_core::enclave::UncheckedReport;
    use lexe_cloud_attest::tdx::VerifiedQuote;
    use lexe_cloud_core::{
        measure::{AzureCvmMeasurements, Sha384Digest, TdxMeasurements},
        release::ImageRelease,
    };

    use super::*;
    use crate::view::ErrorKind;

    #[test]
    fn only_the_cloud_home_shows_a_recorded_desktop_check() {
        for wake in [None, Some(false), Some(true)] {
            let mut checks = HostChecks::default();
            checks.pass(1_000, Some(Proof::of(&verified(), wake)));
            let json = serde_json::to_value(&checks).unwrap();
            let field = json["passed"]["proof"].get("desktop_wake");
            assert_eq!(field.is_some(), wake.is_some());
            let read = HostChecks::kept(&serde_json::to_vec(&json).unwrap());
            assert_eq!(read, checks);
            let shown = |host| {
                let passed = read.view(host).passed.unwrap();
                passed.proof.unwrap().desktop_wake
            };
            assert_eq!(shown(Host::CloudHome), wake);
            assert_eq!(shown(Host::KeyHost), None);
        }
    }

    #[test]
    fn hides_a_reservation_inconsistent_with_the_kept_proof() {
        let mut proof = Proof::of(&verified(), Some(true));
        proof.key_host_role = true;
        assert_eq!(proof.view(Host::CloudHome).desktop_wake, None);
        proof.key_host_role = false;
        proof.release = None;
        assert_eq!(proof.view(Host::CloudHome).desktop_wake, None);
    }

    /// A good check keeps what its `Verified` proved, as the page shows it.
    #[test]
    fn a_good_check_keeps_what_the_host_proved() {
        let mut checks = HostChecks::default();
        checks.pass(1_000, Some(Proof::of(&verified(), None)));

        let passed = checks.view(Host::CloudHome).passed.unwrap();
        assert_eq!(passed.at, 1_000);
        let proof = passed.proof.unwrap();
        assert!(proof.vtpm);
        assert!(!proof.key_host_role);
        assert_eq!(proof.version, "0.4.2");
        assert_eq!(
            proof.release,
            Some(ReleaseView {
                date: "2026-12-01".to_owned(),
                revision: "4f1c2a9e7b3d".to_owned(),
                image: "5a".repeat(32),
                link: Some("https://example.com/lexe-cloud/v0.4.2".to_owned()),
            })
        );
        assert_eq!(proof.tcb, TcbView::UpToDate);
        let names = proof.measurements.iter().map(|m| m.name.as_str());
        assert_eq!(names.collect::<Vec<_>>(), ["PCR 4", "PCR 9", "PCR 11"]);
        assert_eq!(proof.measurements[0].value, "4c".repeat(32));
    }

    /// A status Intel lists advisories for shows them; a TD booted directly
    /// has no vTPM, and its registers are named as lexe.cloud names them.
    #[test]
    fn a_good_check_shows_advisories_and_registers() {
        let mut verified = verified();
        verified.quote.tcb_status = TcbStatus::SWHardeningNeeded;
        verified.quote.advisory_ids = vec!["INTEL-SA-00837".to_owned()];
        let digest = Sha384Digest::new([0x11; 48]);
        verified.measurements = Measurements::Tdx(TdxMeasurements {
            mrtd: digest,
            rtmr0: digest,
            rtmr1: digest,
            rtmr2: digest,
            rtmr3: digest,
        });
        let proof = Proof::of(&verified, Some(true)).view(Host::CloudHome);

        assert!(!proof.vtpm);
        assert_eq!(proof.desktop_wake, None);
        let ids = vec!["INTEL-SA-00837".to_owned()];
        assert_eq!(proof.tcb, TcbView::Advisories { ids });
        let names = proof.measurements.iter().map(|m| m.name.as_str());
        assert_eq!(
            names.collect::<Vec<_>>(),
            ["MRTD", "RTMR 0", "RTMR 1", "RTMR 2", "RTMR 3"],
        );
    }

    /// A failure after a good check shows beside it, until a later good
    /// check clears it.
    #[test]
    fn a_failure_shows_beside_the_last_good_check() {
        let error = ErrorView::new(ErrorKind::Other, "It failed a check");
        let mut checks = HostChecks::default();
        checks.fail(1_000, &error);
        checks.pass(2_000, None);
        checks.fail(3_000, &error);

        let view = checks.view(Host::CloudHome);
        assert_eq!(view.passed.map(|p| p.at), Some(2_000));
        let failed = FailedCheckView {
            at: 3_000,
            error: "It failed a check".to_owned(),
        };
        assert_eq!(view.failed, Some(failed));

        checks.pass(4_000, None);
        assert_eq!(checks.view(Host::CloudHome).failed, None);

        // A clock set back still dates a failure after the pass.
        checks.fail(3_500, &error);
        let failed = checks.view(Host::CloudHome).failed.unwrap();
        assert_eq!(failed.at, 4_001);
    }

    /// The key host's page shows its role only if its virtual TPM records a
    /// key host; the cloud home's host never shows one.
    #[test]
    fn shows_only_a_recorded_key_host_role() {
        let shown = |role, host| {
            let mut verified = verified();
            verified.role = role;
            Proof::of(&verified, None).view(host).key_host_role
        };
        let key_host = Some(RecordedRole::Role(Role::KmsHost));
        assert!(shown(key_host, Host::KeyHost));
        assert!(!shown(key_host, Host::CloudHome));
        assert!(!shown(None, Host::KeyHost));
        let tenant = RecordedRole::Role(Role::ContainerHost);
        for role in [RecordedRole::Unset, tenant, RecordedRole::Other] {
            assert!(!shown(Some(role), Host::KeyHost));
        }
    }

    /// A kept role reads back, and a record kept before the role was reads
    /// as not recorded.
    #[test]
    fn reads_back_the_role_and_an_older_record_as_not_recorded() {
        let mut verified = verified();
        verified.role = Some(RecordedRole::Role(Role::KmsHost));
        let mut checks = HostChecks::default();
        checks.pass(1_000, Some(Proof::of(&verified, None)));
        let json = serde_json::to_vec(&checks).unwrap();
        assert_eq!(HostChecks::kept(&json), checks);

        let mut older = serde_json::to_value(&checks).unwrap();
        let proof = older["passed"]["proof"].as_object_mut().unwrap();
        proof.remove("key_host_role").unwrap();
        let older = HostChecks::kept(&serde_json::to_vec(&older).unwrap());
        let view = older.view(Host::KeyHost);
        let proof = view.passed.unwrap().proof.unwrap();
        assert!(!proof.key_host_role);
        assert_eq!(proof.version, "0.4.2");
    }

    /// Only an `https` address that opens the host it shows is a link.
    #[test]
    fn links_only_to_an_https_address_of_the_host_it_shows() {
        let link = |url: &str| {
            let mut verified = verified();
            verified.release.as_mut().unwrap().release_url = url.to_owned();
            let proof = Proof::of(&verified, None).view(Host::CloudHome);
            proof.release.unwrap().link
        };
        let https = "https://example.com/v0.4.2";
        assert_eq!(link(https).as_deref(), Some(https));
        assert_eq!(link("http://example.com/v0.4.2"), None);
        assert_eq!(link("https://example.com/a b"), None);
        assert_eq!(link("https://example.com/a\u{7f}"), None);
        assert_eq!(link("https:example.com"), None);
        assert_eq!(link("https:///example.com"), None);
        assert_eq!(link("https://:443/"), None);
        assert_eq!(link("https://example.com@evil.example/"), None);
        assert_eq!(link("javascript:alert(1)"), None);
        assert_eq!(link(""), None);
        assert_eq!(
            link(&format!("https://example.com/{}", "a".repeat(600))),
            None
        );
    }

    /// What the device keeps reads back the same, and a kept record that is
    /// too large, doesn't parse or holds a field out of bounds reads as none.
    #[test]
    fn reads_back_what_it_kept_and_a_bad_record_as_none() {
        let error = ErrorView::new(ErrorKind::Other, "It failed a check");
        let mut checks = HostChecks::default();
        checks.pass(1_000, Some(Proof::of(&verified(), None)));
        checks.fail(2_000, &error);
        let json = serde_json::to_vec(&checks).unwrap();
        assert_eq!(HostChecks::kept(&json), checks);

        let none = HostChecks::default();
        assert_eq!(HostChecks::kept(b"{not json"), none);
        assert_eq!(HostChecks::kept(&vec![b' '; 20_000]), none);
        let mut long = serde_json::to_value(&checks).unwrap();
        long["passed"]["proof"]["version"] = "1".repeat(65).into();
        let long = serde_json::to_vec(&long).unwrap();
        assert_eq!(HostChecks::kept(&long), none);
        let mut hidden = serde_json::to_value(&checks).unwrap();
        hidden["failed"]["error"] = "Fine\u{202E}".into();
        let hidden = serde_json::to_vec(&hidden).unwrap();
        assert_eq!(HostChecks::kept(&hidden), none);
    }

    /// A kept failure that isn't later than the kept pass reads as none,
    /// and the pass stays.
    #[test]
    fn reads_an_earlier_failure_as_none() {
        let error = ErrorView::new(ErrorKind::Other, "It failed a check");
        let mut checks = HostChecks::default();
        checks.pass(2_000, Some(Proof::of(&verified(), None)));
        checks.fail(2_500, &error);
        for at in [1_000, 2_000] {
            let mut earlier = serde_json::to_value(&checks).unwrap();
            earlier["failed"]["at"] = at.into();
            let earlier = serde_json::to_vec(&earlier).unwrap();
            let view = HostChecks::kept(&earlier).view(Host::CloudHome);
            assert_eq!(view.passed.map(|p| p.at), Some(2_000));
            assert_eq!(view.failed, None);
        }

        // With no pass, a failure stays.
        let mut failed = HostChecks::default();
        failed.fail(1_000, &error);
        let json = serde_json::to_vec(&failed).unwrap();
        assert_eq!(HostChecks::kept(&json), failed);
    }

    /// A verified report shows its values, its measurements as a list names
    /// them, and a link to its release; another state shows as it is.
    #[test]
    fn shows_what_the_cloud_homes_checkers_verified() {
        let enclaves = Enclaves {
            models: EnclaveCheck::Verified(Box::new(router_report(2_000))),
            search: Some(EnclaveCheck::Checking),
        };
        let view = EnclaveChecks::new(3_000, enclaves).view();
        assert_eq!(view.at, 3_000);
        assert_eq!(view.search, Some(EnclaveCheckView::Checking));
        let EnclaveCheckView::Verified { report } = view.models else {
            panic!("not verified: {:?}", view.models);
        };
        assert_eq!(report.host, "router-0.tinfoil.sh");
        assert_eq!(report.repo, "tinfoilsh/confidential-model-router");
        assert_eq!(report.release.as_deref(), Some("v0.0.183"));
        let link = "https://github.com/tinfoilsh/confidential-model-router\
                    /releases/tag/v0.0.183";
        assert_eq!(report.release_link.as_deref(), Some(link));
        assert_eq!(report.verified_at, 2_000);
        assert_eq!(report.proxy.as_deref(), Some("tinfoil-proxy 0.2.3"));
        let names = report.measurements.iter().map(|m| m.name.as_str());
        let names = names.collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "Release digest",
                "Code measurement type",
                "Code register 1",
                "Code register 2",
                "Code register 3",
                "Enclave measurement type",
                "Enclave register",
                "TLS key fingerprint",
                "HPKE key",
                "Verifier",
            ]
        );
        let value = |name| {
            let row = report.measurements.iter().find(|m| m.name == name);
            row.unwrap().value.as_str()
        };
        assert_eq!(value("Release digest"), router_report(0).digest);
        assert_eq!(
            value("Enclave measurement type"),
            "https://tinfoil.sh/predicate/sev-snp-guest/v2"
        );
        assert_eq!(value("Verifier"), "tinfoil-go 0.15.0");
    }

    /// A summary's report shows only the rows it has, and names no
    /// checker.
    #[test]
    fn shows_a_summarys_report_by_what_it_has() {
        let summary = search_report(2_000);
        let report = EnclaveReportView::of(&summary);
        assert_eq!(report.host, "websearch.tinfoil.sh");
        assert_eq!(report.release.as_deref(), Some("v0.6.6"));
        assert_eq!(report.proxy, None);
        let rows = report
            .measurements
            .iter()
            .map(|m| (m.name.as_str(), m.value.as_str()));
        assert_eq!(
            rows.collect::<Vec<_>>(),
            [
                ("Release digest", summary.digest.as_str()),
                ("Platform", "sev-snp"),
                ("TLS key fingerprint", summary.tls_key.as_str()),
            ]
        );
    }

    /// A release links only by plain names: a repository as `owner/name`
    /// and a tag, none starting with a `.`; and a report without a tag
    /// links nowhere.
    #[test]
    fn links_only_to_a_release_of_plain_names() {
        let link = EnclaveReportView::release_link;
        let good = "https://github.com/a-b/c.d_e/releases/tag/v1.2-rc_3";
        assert_eq!(link("a-b/c.d_e", "v1.2-rc_3").as_deref(), Some(good));
        let bad = [
            ("a/b/c", "v1"),
            ("../x", "v1"),
            ("a/..", "v1"),
            ("a", "v1"),
            ("a/", "v1"),
            ("a/b", "v1?x=1"),
            ("a/b", "v1/x"),
            ("a/b", ".v1"),
            ("a/b", "v1#x"),
        ];
        for (repo, tag) in bad {
            assert_eq!(link(repo, tag), None, "{repo} {tag}");
        }

        let mut untagged = UncheckedReport::from(router_report(0));
        untagged.release = None;
        let untagged = EnclaveReport::try_from(untagged).unwrap();
        let view = EnclaveReportView::of(&untagged);
        assert_eq!((view.release, view.release_link), (None, None));
    }

    /// A report reads back as kept; one that is too large, doesn't parse or
    /// whose report fails its check reads as none.
    #[test]
    fn reads_back_a_report_and_a_bad_one_as_none() {
        let enclaves = Enclaves {
            models: EnclaveCheck::Verified(Box::new(router_report(2_000))),
            search: Some(EnclaveCheck::Failed),
        };
        let checks = EnclaveChecks::new(3_000, enclaves);
        let json = serde_json::to_vec(&checks).unwrap();
        assert_eq!(EnclaveChecks::kept(&json), Some(checks));

        assert_eq!(EnclaveChecks::kept(b"{\"at\":"), None);
        let mut padded = json.clone();
        padded.resize(EnclaveChecks::MAX_BYTES + 1, b' ');
        assert_eq!(EnclaveChecks::kept(&padded), None);
        let json = String::from_utf8(json).unwrap();
        let spaced = json.replace("router-0.tinfoil.sh", "router-0 tinfoil.sh");
        assert_eq!(EnclaveChecks::kept(spaced.as_bytes()), None);
    }

    /// A host that passed every check, with made-up values.
    fn verified() -> Verified {
        let report = TDReport10 {
            tee_tcb_svn: [0; 16],
            mr_seam: [0; 48],
            mr_signer_seam: [0; 48],
            seam_attributes: [0; 8],
            td_attributes: [0; 8],
            xfam: [0; 8],
            mr_td: [0; 48],
            mr_config_id: [0; 48],
            mr_owner: [0; 48],
            mr_owner_config: [0; 48],
            rt_mr0: [0; 48],
            rt_mr1: [0; 48],
            rt_mr2: [0; 48],
            rt_mr3: [0; 48],
            report_data: [0; 64],
        };
        let pck = PckIdentity {
            ppid: Vec::new(),
            cpu_svn: [0; 16],
            pce_svn: 0,
            pce_id: Vec::new(),
            fmspc: [0; 6],
            sgx_type: 0,
            platform_instance_id: None,
            dynamic_platform: PckCertFlag::Undefined,
            cached_keys: PckCertFlag::Undefined,
            smt_enabled: PckCertFlag::Undefined,
            platform_provider_id: None,
        };
        let measurements = AzureCvmMeasurements {
            pcr4: Sha256Digest::new([0x4c; 32]),
            pcr9: Sha256Digest::new([0x9e; 32]),
            pcr11: Sha256Digest::new([0xb1; 32]),
        };
        let release = ImageRelease {
            image_id: Sha256Digest::new([0x5a; 32]),
            revision: "4f1c2a9e7b3d5c8a1e0f6b2d9c4a7e3f1b5d8c2a".to_owned(),
            release_date: "2026-12-01".to_owned(),
            release_url: "https://example.com/lexe-cloud/v0.4.2".to_owned(),
            debug: false,
            azure_cvm: Some(measurements),
            tdx: None,
        };
        Verified {
            version: "0.4.2".parse().unwrap(),
            release: Some(release),
            floor: None,
            measurements: Measurements::AzureCvm(measurements),
            role: None,
            quote: VerifiedQuote {
                report,
                tcb_status: TcbStatus::UpToDate,
                advisory_ids: Vec::new(),
                pck,
            },
        }
    }
}
