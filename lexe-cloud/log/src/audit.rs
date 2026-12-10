//! The KMS log's audit: that each KMS host it records was one, by its report
//! and the release log, and that its handoffs chain from host to host, each
//! signed by the host that handed off.
//!
//! A [`Finding`] fails the log when the log is not what it claims: a KMS
//! host whose report is missing, does not match its entry, or does not
//! verify as a KMS host's on a release the release log had published and
//! not revoked; or a link not signed by its old host, from or to a host the
//! log has not recorded, or one that forks or loops the chain. A note is
//! worth knowing but breaks no claim: a release revoked after its host was
//! recorded, a chain that breaks, and entries recorded out of time order.

use std::{
    collections::{BTreeMap, HashMap},
    error::Error,
    fmt, fs,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, anyhow, ensure};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::{
    Expect,
    log::{verify_checkpoint, verify_note_signature},
};
use lexe_cloud_core::{
    kms::{CertKey, HandoffLink, KmsHostId},
    kms_log::{HostReport, KmsLogEntry, KmsLogEvent, KmsLogPolicy},
    log::{Checkpoint, Entry, LogEvent, LogPolicy, SignedEntry, SignedNote},
    measure::Sha256Digest,
    release::{ImageRelease, VmPolicy},
};

use crate::{
    dir::{KmsLogDir, LogDir, TILE_WIDTH, leaf_tiles, report_path},
    merkle,
};

/// What an audit found.
#[derive(Clone, Debug, Default)]
pub struct Audit {
    /// Each failure and note, in log order.
    pub findings: Vec<Finding>,
    /// The host the last handoff went to, if any.
    pub head: Option<KmsHostId>,
}

/// A failure or a note, about an entry or the whole log.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    pub level: Level,
    /// The entry's index; `None` for the whole log.
    pub index: Option<u64>,
    pub message: String,
}

/// Whether a finding fails the log.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Level {
    /// The log is not what it claims.
    Failed,
    /// Worth knowing, though the log holds.
    Note,
}

impl Audit {
    /// Whether nothing failed.
    pub fn passed(&self) -> bool {
        self.failures() == 0
    }

    pub fn failures(&self) -> usize {
        self.count(Level::Failed)
    }

    pub fn notes(&self) -> usize {
        self.count(Level::Note)
    }

    fn count(&self, level: Level) -> usize {
        self.findings.iter().filter(|f| f.level == level).count()
    }

    fn push(&mut self, level: Level, index: Option<u64>, message: String) {
        self.findings.push(Finding {
            level,
            index,
            message,
        });
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.level {
            Level::Failed => "FAILED",
            Level::Note => "NOTE",
        };
        let message = &self.message;
        match self.index {
            Some(index) => write!(f, "{level} entry {index}: {message}"),
            None => write!(f, "{level}: {message}"),
        }
    }
}

/// Audits `kms_log`, which `kms_policy` names, against `release_log`, which
/// `release_policy` names. With `since`, a checkpoint of the KMS log kept
/// from an earlier audit, the log must extend it.
///
/// `verify_report` verifies a report as a KMS host's running one of the
/// releases given, at the time given: when its entry was recorded. The CLI
/// passes [`verify_hardware`]. `now` is in seconds since the Unix epoch.
pub fn audit(
    kms_log: &KmsLogDir,
    kms_policy: &KmsLogPolicy,
    release_log: &LogDir,
    release_policy: &LogPolicy,
    since: Option<&SignedNote>,
    verify_report: impl Fn(&HostReport, &VmPolicy, SystemTime) -> anyhow::Result<()>,
    now: u64,
) -> Audit {
    let mut auditor = Auditor {
        kms_log,
        release_log,
        release_policy,
        verify_report,
        now,
        hosts: HashMap::new(),
        audit: Audit::default(),
    };

    // No entry can be judged unless both logs are whole.
    let whole = check_release_log(release_log, release_policy)
        .context("Release log")
        .and_then(|()| check_kms_log(kms_log, kms_policy, since));
    if let Err(e) = whole {
        auditor.audit.push(Level::Failed, None, format!("{e:#}"));
        return auditor.audit;
    }

    let mut last_recorded_at = 0;
    for (index, (signed, entry)) in (0..).zip(kms_log.entries()) {
        let KmsLogEntry { recorded_at, event } = entry;
        if *recorded_at < last_recorded_at {
            let message = format!(
                "Recorded at {recorded_at}, before the entry ahead of it, \
                 at {last_recorded_at}"
            );
            auditor.audit.push(Level::Note, Some(index), message);
        }
        last_recorded_at = *recorded_at;

        let note = signed.parse();
        let key = &kms_policy.log_key;
        let result =
            match verify_note_signature(&note, KmsLogEntry::KEY_NAME, key) {
                Some(true) => match event {
                    KmsLogEvent::KmsHost {
                        host,
                        release,
                        report,
                    } => auditor.kms_host(
                        index,
                        *recorded_at,
                        host,
                        release,
                        report,
                    ),
                    KmsLogEvent::Handoff(link) => auditor.handoff(index, link),
                },
                _ => Err(anyhow!("Not signed by the log's key")),
            };
        if let Err(e) = result {
            auditor
                .audit
                .push(Level::Failed, Some(index), format!("{e:#}"));
        }
    }
    auditor.audit
}

/// The KMS host a report is of: its certificate's key, and its VM.
pub fn report_host(report: &HostReport) -> anyhow::Result<KmsHostId> {
    let cert_key = lexe_cloud_attest::cert_key(&report.tls_cert)
        .context("The report's certificate is malformed")?;
    let cert_key = CertKey::try_from_slice(&cert_key)
        .context("The report's certificate key is not a P-256 point")?;
    let vm = report.doc.evidence.vm().context("The report names no VM")?;
    Ok(KmsHostId { cert_key, vm })
}

/// Verifies `report` as the fleet did, with the collateral it carries: a KMS
/// host on one of `releases`, at `at`. Its document answers the control
/// plane's nonce, which an audit takes on trust.
pub fn verify_hardware(
    report: &HostReport,
    releases: &VmPolicy,
    at: SystemTime,
) -> anyhow::Result<()> {
    let HostReport {
        doc, collateral, ..
    } = report;
    let collateral = collateral
        .as_ref()
        .context("The report has no collateral")?;
    let tls_cert = report.tls_cert_hash();
    let expect = Expect::KmsHost;
    lexe_cloud_attest::verify(
        doc, &doc.nonce, &tls_cert, releases, expect, collateral, at,
    )?;
    Ok(())
}

/// The most entries a log may have for an audit to fetch it. A KMS log
/// grows by two entries a roll and a release log by one a release, so no
/// real log comes near.
const MAX_TREE_SIZE: u64 = 100_000;
/// The most bytes an audit reads of a checkpoint: a few lines, and a
/// signature line of about 100 bytes from the log and each witness.
const MAX_CHECKPOINT_LEN: usize = 16 * 1024;
/// The most bytes an audit reads of a level 0 tile: 256 hashes.
const MAX_TILE_LEN: usize = TILE_WIDTH as usize * 32;
/// The most bytes an audit reads of an entry bundle: 256 entries, each at
/// most `u16::MAX` bytes after its 2-byte length.
const MAX_BUNDLE_LEN: usize = TILE_WIDTH as usize * (2 + u16::MAX as usize);

/// A file over the most bytes an audit reads of its kind.
#[derive(Debug)]
pub struct TooLarge {
    url: String,
    max_len: usize,
}

impl fmt::Display for TooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { url, max_len } = self;
        write!(f, "{url}: more than {max_len} bytes")
    }
}

impl Error for TooLarge {}

/// Copies the log served at `url` into `dir`: its checkpoint, and the tiles
/// and entries [`TileLog::open`](crate::dir::TileLog::open) reads. Fails on
/// a file over its kind's limit, or a log of more entries than an audit
/// fetches.
pub async fn fetch_log(
    client: &reqwest::Client,
    url: &str,
    dir: &Path,
) -> anyhow::Result<()> {
    let note = fetch(client, url, "checkpoint", MAX_CHECKPOINT_LEN, dir)
        .await?
        .with_context(|| format!("{url} has no checkpoint"))?;
    let note = String::from_utf8(note).context("Checkpoint is not UTF-8")?;
    let note = SignedNote::try_from(note).context("Malformed checkpoint")?;
    let checkpoint =
        Checkpoint::parse(note.parse().text).context("Malformed checkpoint")?;
    let size = checkpoint.tree_size;
    ensure!(
        size <= MAX_TREE_SIZE,
        "{url} has {size} entries, more than the {MAX_TREE_SIZE} an audit \
         fetches"
    );

    for path in leaf_tiles(size) {
        let max_len = if path.starts_with("tile/entries/") {
            MAX_BUNDLE_LEN
        } else {
            MAX_TILE_LEN
        };
        let file = fetch(client, url, &path, max_len, dir).await?;
        ensure!(file.is_some(), "{url}/{path} is not found");
    }
    Ok(())
}

/// Copies from `url` the reports that the KMS log copied into `dir` names,
/// and returns those left out as too large. A report the server lacks, or
/// one over [`HostReport::MAX_FILE_LEN`], is left out, for the audit to fail.
pub async fn fetch_reports(
    client: &reqwest::Client,
    url: &str,
    dir: &Path,
) -> anyhow::Result<Vec<TooLarge>> {
    let log = KmsLogDir::open(dir)?;
    let mut too_large = Vec::new();
    for (_, entry) in log.entries() {
        let KmsLogEvent::KmsHost { report, .. } = &entry.event else {
            continue;
        };
        let (path, max_len) = (report_path(report), HostReport::MAX_FILE_LEN);
        // Any error but the report's size fails the copy.
        if let Err(e) = fetch(client, url, &path, max_len, dir).await {
            too_large.push(e.downcast::<TooLarge>()?);
        }
    }
    Ok(too_large)
}

/// GETs `url/path` into `dir/path`, and returns it; `None` if the server
/// has no such file. Stops reading, and fails with [`TooLarge`], once the
/// body is over `max_len` bytes.
async fn fetch(
    client: &reqwest::Client,
    url: &str,
    path: &str,
    max_len: usize,
    dir: &Path,
) -> anyhow::Result<Option<Vec<u8>>> {
    let url = format!("{url}/{path}");
    let failed = || format!("Failed to fetch {url}");
    let response = client.get(&url).send().await.with_context(failed)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let mut response = response.error_for_status().with_context(failed)?;
    let mut file = Vec::new();
    while let Some(chunk) = response.chunk().await.with_context(failed)? {
        if file.len() + chunk.len() > max_len {
            return Err(TooLarge { url, max_len }.into());
        }
        file.extend_from_slice(&chunk);
    }

    let path = dir.join(path);
    let parent = path.parent().expect("Has a parent");
    fs::create_dir_all(parent)
        .and_then(|()| fs::write(&path, &file))
        .with_context(|| format!("Failed to write {}", path.display()))?;
    Ok(Some(file))
}

/// Checks that `log` is the one `policy` names, whole and cosigned, and that
/// the release key signed every entry.
fn check_release_log(log: &LogDir, policy: &LogPolicy) -> anyhow::Result<()> {
    let origin = &log.checkpoint().origin;
    let name = &policy.log_name;
    ensure!(
        origin == name,
        "The log is {origin}, not the policy's {name}"
    );
    log.check(&policy.log_key)?;
    verify_checkpoint(log.note(), policy)?;
    for (index, (signed, _)) in (0..).zip(log.entries()) {
        let key = &policy.release_key;
        let note = signed.parse();
        let signed = verify_note_signature(&note, SignedEntry::KEY_NAME, key);
        ensure!(
            signed == Some(true),
            "Entry {index} is not signed by the release key"
        );
    }
    Ok(())
}

/// Checks that `log` is the one `policy` names, and whole, and that it
/// extends `since`, if given.
fn check_kms_log(
    log: &KmsLogDir,
    policy: &KmsLogPolicy,
    since: Option<&SignedNote>,
) -> anyhow::Result<()> {
    let origin = &log.checkpoint().origin;
    let name = &policy.log_name;
    ensure!(
        origin == name,
        "The KMS log is {origin}, not the policy's {name}"
    );
    log.check(&policy.log_key).context("KMS log")?;

    let Some(since) = since else {
        return Ok(());
    };
    let note = since.parse();
    let signed = verify_note_signature(&note, name, &policy.log_key);
    ensure!(
        signed == Some(true),
        "The checkpoint given is not signed by the KMS log's key"
    );
    let since = Checkpoint::parse(note.text)
        .context("The checkpoint given is malformed")?;
    let leaves = log.leaves();
    let size = since.tree_size;
    let extends = usize::try_from(size).is_ok_and(|size| {
        size <= leaves.len() && merkle::root(&leaves[..size]) == since.root_hash
    });
    ensure!(
        since.origin == *origin && extends,
        "The KMS log does not extend the checkpoint given, of {size} entries"
    );
    Ok(())
}

/// An audit in progress.
struct Auditor<'a, V> {
    kms_log: &'a KmsLogDir,
    release_log: &'a LogDir,
    release_policy: &'a LogPolicy,
    verify_report: V,
    now: u64,
    /// Each KMS host recorded so far, by its certificate key.
    hosts: HashMap<CertKey, Recorded>,
    audit: Audit,
}

/// A KMS host the log recorded, and whether it took over or handed off.
struct Recorded {
    host: KmsHostId,
    took_over: bool,
    handed_off: bool,
}

impl<'a, V> Auditor<'a, V>
where
    V: Fn(&HostReport, &VmPolicy, SystemTime) -> anyhow::Result<()>,
{
    /// Checks a KMS host's entry against its report and the release log.
    fn kms_host(
        &mut self,
        index: u64,
        recorded_at: u64,
        host: &KmsHostId,
        release: &semver::Version,
        report_hash: &Sha256Digest,
    ) -> anyhow::Result<()> {
        let cert_key = host.cert_key;
        ensure!(
            !self.hosts.contains_key(&cert_key),
            "Host {cert_key} is already recorded"
        );
        // Recorded whatever else this entry fails, so that its handoffs are
        // judged on their own.
        let recorded = Recorded {
            host: *host,
            took_over: false,
            handed_off: false,
        };
        self.hosts.insert(cert_key, recorded);
        ensure!(
            recorded_at <= self.now,
            "Recorded at {recorded_at}, in the future"
        );

        // The report is the entry's.
        let file = self.kms_log.report(report_hash)?;
        let report = serde_json::from_slice::<HostReport>(&file)
            .with_context(|| format!("Report {report_hash} is malformed"))?;
        let reported = report_host(&report)?;
        ensure!(
            reported.cert_key == cert_key,
            "The report is of host {}",
            reported.cert_key
        );
        ensure!(
            reported.vm == host.vm,
            "The report is of VM {}",
            reported.vm
        );
        let reported = &report.doc.release;
        ensure!(reported == release, "The report is of release {reported}");

        // The release log had published the release, and not revoked it.
        let (published_at, image) = self
            .release(release)
            .with_context(|| format!("Release {release} is not logged"))?;
        ensure!(
            published_at <= recorded_at,
            "Release {release} was published at {published_at}, after this \
             entry"
        );
        let revoked_at = self.revoked_at(&image.image_id);
        if let Some(revoked_at) = revoked_at {
            ensure!(
                revoked_at > recorded_at,
                "Release {release} was revoked at {revoked_at}, before this \
                 entry"
            );
        }

        let releases = VmPolicy {
            allow_debug: self.release_policy.allow_debug,
            trusted_releases: Some(BTreeMap::from([(
                release.clone(),
                image.clone(),
            )])),
        };
        let at = UNIX_EPOCH + Duration::from_secs(recorded_at);
        (self.verify_report)(&report, &releases, at)
            .context("The report does not verify")?;

        if let Some(revoked_at) = revoked_at {
            let message =
                format!("Release {release} was revoked since, at {revoked_at}");
            self.audit.push(Level::Note, Some(index), message);
        }
        Ok(())
    }

    /// Checks a handoff's link, and follows the chain along it.
    fn handoff(
        &mut self,
        index: u64,
        link: &HandoffLink,
    ) -> anyhow::Result<()> {
        let HandoffLink { from, to, .. } = link;
        link.verify(from)
            .map_err(|_| anyhow!("The link is not signed by {from}"))?;
        let old = self
            .hosts
            .get(from)
            .with_context(|| format!("Host {from} has no earlier entry"))?;
        ensure!(!old.handed_off, "Host {from} already handed off");
        let new = self.hosts.get(&to.cert_key).with_context(|| {
            format!("Host {} has no earlier entry", to.cert_key)
        })?;
        ensure!(
            new.host.vm == to.vm,
            "The link is to VM {}, not host {}'s",
            to.vm,
            to.cert_key
        );
        ensure!(
            to.cert_key != *from && !new.took_over && !new.handed_off,
            "The link loops back to host {}",
            to.cert_key
        );

        // Keys move along one chain: a link from any other host than the
        // last one's new host breaks it.
        if let Some(head) = self.audit.head.filter(|h| h.cert_key != *from) {
            let message = format!(
                "Every cached key held by {} was lost here, or moved \
                 without a record",
                head.cert_key
            );
            self.audit.push(Level::Note, Some(index), message);
        }
        self.hosts.get_mut(from).expect("Checked").handed_off = true;
        self.hosts.get_mut(&to.cert_key).expect("Checked").took_over = true;
        self.audit.head = Some(*to);
        Ok(())
    }

    /// When release `version` was published, and its image.
    fn release(
        &self,
        version: &semver::Version,
    ) -> Option<(u64, &'a ImageRelease)> {
        let entries = self.release_log.entries();
        entries.iter().find_map(|(_, entry)| match &entry.event {
            LogEvent::Release {
                version: logged,
                image,
            } if logged == version => Some((entry.published_at, image)),
            _ => None,
        })
    }

    /// When the image `image_id` was revoked, if it was.
    fn revoked_at(&self, image_id: &Sha256Digest) -> Option<u64> {
        let entries = self.release_log.entries();
        entries.iter().find_map(|(_, entry)| match &entry.event {
            LogEvent::Revocation {
                image_id: revoked, ..
            } if revoked == image_id => Some(entry.published_at),
            _ => None,
        })
    }
}

#[cfg(test)]
mod test {
    use std::path::PathBuf;

    use axum::http::{StatusCode, Uri};
    use lexe_cloud_core::{
        attest::{AttestationDoc, AzureCvmEvidence, Evidence, Nonce, TpmQuote},
        session::HostSig,
    };
    use lexe_crypto::ed25519;
    use lexe_tokio::task::LxTask;
    use rcgen::{CertificateParams, PKCS_ECDSA_P256_SHA256};
    use ring::{
        rand::SystemRandom,
        signature::{
            ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _,
        },
    };
    use tempfile::TempDir;
    use tokio::net::TcpListener;

    use super::*;

    const KMS_ORIGIN: &str = "example.com/kms-log";
    const RELEASE_ORIGIN: &str = "example.com/releases";
    /// When every audit runs.
    const NOW: u64 = 10_000;

    /// A host: its key, and its certificate's.
    struct Host {
        n: u8,
        cert: Vec<u8>,
        signer: EcdsaKeyPair,
        id: KmsHostId,
    }

    impl Host {
        /// Host `n`, on VM `n`.
        fn new(n: u8) -> Self {
            let key =
                rcgen::KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
            let params = CertificateParams::default();
            let cert = params.self_signed(&key).unwrap().der().to_vec();
            let signer = EcdsaKeyPair::from_pkcs8(
                &ECDSA_P256_SHA256_FIXED_SIGNING,
                &key.serialize_der(),
                &SystemRandom::new(),
            )
            .unwrap();
            let cert_key =
                CertKey::try_from_slice(signer.public_key().as_ref()).unwrap();
            let vm = evidence(n).vm().unwrap();
            let id = KmsHostId { cert_key, vm };
            Self {
                n,
                cert,
                signer,
                id,
            }
        }

        /// Its report, of `release`.
        fn report(&self, release: semver::Version) -> HostReport {
            let mut report = HostReport {
                doc: AttestationDoc {
                    version: AttestationDoc::VERSION,
                    release,
                    nonce: Nonce::new([1; 32]),
                    tls_cert: Sha256Digest::new([0; 32]),
                    evidence: evidence(self.n),
                },
                tls_cert: self.cert.clone(),
                collateral: None,
            };
            report.doc.tls_cert = report.tls_cert_hash();
            report
        }

        /// Its link to `to`.
        fn link(&self, to: &Host, at: u64) -> HandoffLink {
            let from = self.id.cert_key;
            let message = HandoffLink::signed_message(&from, &to.id, at);
            let sig = self.signer.sign(&SystemRandom::new(), &message);
            HandoffLink {
                from,
                to: to.id,
                at,
                sig: HostSig::try_from_slice(sig.unwrap().as_ref()).unwrap(),
            }
        }
    }

    /// VM `n`'s evidence, which no verifier but [`fake_verify`] accepts.
    fn evidence(n: u8) -> Evidence {
        Evidence::AzureCvm(AzureCvmEvidence {
            td_quote: Vec::new(),
            hcl_report: Vec::new(),
            ak_cert_chain: vec![vec![n]],
            tpm_quote: TpmQuote {
                attest: Vec::new(),
                signature: Vec::new(),
                pcrs: BTreeMap::new(),
            },
        })
    }

    /// Passes a report of a release the policy pins, but not a container
    /// host's.
    fn fake_verify(
        report: &HostReport,
        releases: &VmPolicy,
        _at: SystemTime,
    ) -> anyhow::Result<()> {
        let release = &report.doc.release;
        let trusted = releases.trusted_releases.as_ref().unwrap();
        ensure!(trusted.contains_key(release), "{release} is not pinned");
        ensure!(report.doc.nonce != container_host(), "Not a KMS host");
        Ok(())
    }

    /// The nonce that marks a container host's report for [`fake_verify`].
    fn container_host() -> Nonce {
        Nonce::new([9; 32])
    }

    fn v(minor: u64) -> semver::Version {
        semver::Version::new(0, minor, 0)
    }

    /// Release 0.1.0, published at 10, and 0.2.0, published at 100 and
    /// revoked at 500; and an empty KMS log.
    struct Setup {
        dir: TempDir,
        kms_log: KmsLogDir,
        kms_key: ed25519::KeyPair,
        release_log: LogDir,
        release_log_key: ed25519::KeyPair,
        release_key: ed25519::KeyPair,
    }

    impl Setup {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let kms_key = ed25519::KeyPair::for_test(1);
            let kms_log =
                KmsLogDir::init(&dir.path().join("kms"), KMS_ORIGIN, &kms_key)
                    .unwrap();

            let release_log_key = ed25519::KeyPair::for_test(2);
            let release_key = ed25519::KeyPair::for_test(3);
            let path = dir.path().join("releases");
            let mut release_log =
                LogDir::init(&path, RELEASE_ORIGIN, &release_log_key).unwrap();
            for (minor, published_at) in [(1, 10), (2, 100)] {
                let image = ImageRelease {
                    image_id: Sha256Digest::new([minor as u8; 32]),
                    revision: "0".repeat(40),
                    release_date: "2026-12-01".to_owned(),
                    release_url: String::new(),
                    debug: false,
                    azure_cvm: None,
                    tdx: None,
                };
                release_log
                    .append_release(
                        v(minor),
                        image,
                        published_at,
                        &release_key,
                        &release_log_key,
                    )
                    .unwrap();
            }
            let reason = "CVE-2026-0001".to_owned();
            let revoked = Sha256Digest::new([2; 32]);
            release_log
                .revoke(revoked, reason, 500, &release_key, &release_log_key)
                .unwrap();

            Self {
                dir,
                kms_log,
                kms_key,
                release_log,
                release_log_key,
                release_key,
            }
        }

        fn kms_policy(&self) -> KmsLogPolicy {
            KmsLogPolicy {
                log_key: *self.kms_key.public_key(),
                log_name: KMS_ORIGIN.to_owned(),
            }
        }

        fn release_policy(&self) -> LogPolicy {
            LogPolicy {
                allow_debug: false,
                floor: None,
                log_key: *self.release_log_key.public_key(),
                log_name: RELEASE_ORIGIN.to_owned(),
                release_key: *self.release_key.public_key(),
                witness_keys: Vec::new(),
                witness_threshold: 0,
            }
        }

        fn kms_dir(&self) -> PathBuf {
            self.dir.path().join("kms")
        }

        fn record(&mut self, event: KmsLogEvent, recorded_at: u64) -> u64 {
            let entry = KmsLogEntry { recorded_at, event };
            self.kms_log.record(entry, &self.kms_key).unwrap()
        }

        /// Records `host`, on release 0.1.0, and returns its report's hash.
        fn record_host(
            &mut self,
            host: &Host,
            recorded_at: u64,
        ) -> Sha256Digest {
            self.record_report(host.id, &host.report(v(1)), recorded_at)
        }

        /// Records `host` by `report`, and returns the report's hash.
        fn record_report(
            &mut self,
            host: KmsHostId,
            report: &HostReport,
            recorded_at: u64,
        ) -> Sha256Digest {
            let hash = self.kms_log.add_report(&report.to_file()).unwrap();
            let event = KmsLogEvent::KmsHost {
                host,
                release: report.doc.release.clone(),
                report: hash,
            };
            self.record(event, recorded_at);
            hash
        }

        fn record_link(&mut self, from: &Host, to: &Host, at: u64) -> u64 {
            self.record(KmsLogEvent::Handoff(from.link(to, at)), at)
        }

        fn audit(&self) -> Audit {
            self.audit_log(&self.kms_log, None)
        }

        fn audit_log(
            &self,
            kms_log: &KmsLogDir,
            since: Option<&SignedNote>,
        ) -> Audit {
            let (kms_policy, release_policy) =
                (self.kms_policy(), self.release_policy());
            audit(
                kms_log,
                &kms_policy,
                &self.release_log,
                &release_policy,
                since,
                fake_verify,
                NOW,
            )
        }

        /// The log as it now is on disk.
        fn reopen(&self) -> KmsLogDir {
            KmsLogDir::open(&self.kms_dir()).unwrap()
        }
    }

    /// Asserts that the audit found exactly `expected`: each a level, an
    /// entry and part of the message.
    #[track_caller]
    fn assert_found(audit: &Audit, expected: &[(Level, Option<u64>, &str)]) {
        let found = audit
            .findings
            .iter()
            .map(|f| (f.level, f.index))
            .collect::<Vec<_>>();
        let wanted = expected.iter().map(|(l, i, _)| (*l, *i));
        assert_eq!(found, wanted.collect::<Vec<_>>(), "{audit:#?}");
        for (finding, (_, _, text)) in audit.findings.iter().zip(expected) {
            assert!(finding.message.contains(text), "{finding} lacks {text:?}");
        }
    }

    /// Two hosts and a handoff between them pass, ending at the new host.
    #[test]
    fn a_roll_passes() {
        let mut setup = Setup::new();
        let (a, b) = (Host::new(1), Host::new(2));
        setup.record_host(&a, 100);
        setup.record_host(&b, 200);
        setup.record_link(&a, &b, 300);

        let audit = setup.audit();
        assert_found(&audit, &[]);
        assert_eq!(audit.head, Some(b.id));
    }

    /// A KMS host's report must be there, whole, and of the entry's host
    /// and release.
    #[test]
    fn kms_hosts_match_their_reports() {
        use Level::Failed;
        let mut setup = Setup::new();
        let (a, b, c, d) =
            (Host::new(1), Host::new(2), Host::new(3), Host::new(4));

        // Missing, then altered on disk, then malformed.
        let missing = KmsLogEvent::KmsHost {
            host: a.id,
            release: v(1),
            report: Sha256Digest::new([7; 32]),
        };
        setup.record(missing, 100);
        let altered = setup.record_host(&b, 100);
        let malformed = setup.kms_log.add_report(b"{}").unwrap();
        let event = KmsLogEvent::KmsHost {
            host: c.id,
            release: v(1),
            report: malformed,
        };
        setup.record(event, 100);

        // Another host's report, another VM's, and another release's.
        setup.record_report(d.id, &a.report(v(1)), 100);
        let mut other_vm = Host::new(5);
        other_vm.id.vm = Sha256Digest::new([5; 32]);
        setup.record_report(other_vm.id, &other_vm.report(v(1)), 100);
        let e = Host::new(6);
        let hash = setup.kms_log.add_report(&e.report(v(1)).to_file());
        let event = KmsLogEvent::KmsHost {
            host: e.id,
            release: v(2),
            report: hash.unwrap(),
        };
        setup.record(event, 100);

        // Recorded twice.
        setup.record_host(&b, 100);
        let altered = setup.kms_dir().join(report_path(&altered));
        fs::write(altered, b"altered").unwrap();

        assert_found(
            &setup.audit(),
            &[
                (Failed, Some(0), "Failed to read"),
                (Failed, Some(1), "does not hash to its name"),
                (Failed, Some(2), "malformed"),
                (Failed, Some(3), "The report is of host"),
                (Failed, Some(4), "The report is of VM"),
                (Failed, Some(5), "The report is of release 0.1.0"),
                (Failed, Some(6), "is already recorded"),
            ],
        );
    }

    /// A KMS host runs a release the release log had published and not
    /// revoked, and its report verifies.
    #[test]
    fn kms_hosts_run_logged_releases() {
        use Level::{Failed, Note};
        let mut setup = Setup::new();
        let hosts = (1..=6).map(Host::new).collect::<Vec<_>>();

        // Not logged, published after, revoked before, revoked since.
        setup.record_report(hosts[0].id, &hosts[0].report(v(3)), 600);
        setup.record_report(hosts[1].id, &hosts[1].report(v(2)), 50);
        setup.record_report(hosts[2].id, &hosts[2].report(v(2)), 600);
        setup.record_report(hosts[3].id, &hosts[3].report(v(2)), 400);
        // A container host, and one in the future.
        let mut report = hosts[4].report(v(1));
        report.doc.nonce = container_host();
        setup.record_report(hosts[4].id, &report, 600);
        setup.record_host(&hosts[5], NOW + 1);

        assert_found(
            &setup.audit(),
            &[
                (Failed, Some(0), "Release 0.3.0 is not logged"),
                (Note, Some(1), "before the entry ahead of it"),
                (Failed, Some(1), "published at 100, after this entry"),
                (Failed, Some(2), "revoked at 500, before this entry"),
                (Note, Some(3), "before the entry ahead of it"),
                (Note, Some(3), "revoked since, at 500"),
                (Failed, Some(4), "does not verify: Not a KMS host"),
                (Failed, Some(5), "in the future"),
            ],
        );
    }

    /// Links are signed by the old host, between hosts recorded before, and
    /// never fork or loop the chain.
    #[test]
    fn handoffs_chain_recorded_hosts() {
        use Level::Failed;
        let mut setup = Setup::new();
        let hosts = (1..=4).map(Host::new).collect::<Vec<_>>();
        let [a, b, c, d] = &hosts[..] else {
            unreachable!()
        };
        for host in [a, b, c] {
            setup.record_host(host, 100);
        }

        // Forged, from and to an unrecorded host, and to another VM.
        let mut forged = a.link(b, 200);
        forged.sig = c.link(b, 200).sig;
        setup.record(KmsLogEvent::Handoff(forged), 200);
        setup.record_link(d, a, 200);
        setup.record_link(a, d, 200);
        let mut other_vm = a.link(b, 200);
        other_vm.to.vm = Sha256Digest::new([5; 32]);
        let message =
            HandoffLink::signed_message(&a.id.cert_key, &other_vm.to, 200);
        let sig = a.signer.sign(&SystemRandom::new(), &message).unwrap();
        other_vm.sig = HostSig::try_from_slice(sig.as_ref()).unwrap();
        setup.record(KmsLogEvent::Handoff(other_vm), 200);

        // A fork, a loop back, and a link to itself.
        setup.record_link(a, b, 300);
        setup.record_link(a, c, 300);
        setup.record_link(b, a, 300);
        setup.record_link(c, c, 300);

        assert_found(
            &setup.audit(),
            &[
                (Failed, Some(3), "not signed by"),
                (Failed, Some(4), "has no earlier entry"),
                (Failed, Some(5), "has no earlier entry"),
                (Failed, Some(6), "The link is to VM"),
                (Failed, Some(8), "already handed off"),
                (Failed, Some(9), "loops back"),
                (Failed, Some(10), "loops back"),
            ],
        );
    }

    /// A broken chain, and time going backwards, are notes: the log holds.
    #[test]
    fn breaks_and_backward_times_are_notes() {
        use Level::Note;
        let mut setup = Setup::new();
        let hosts = (1..=4).map(Host::new).collect::<Vec<_>>();
        let [a, b, c, d] = &hosts[..] else {
            unreachable!()
        };
        for host in [a, b, c, d] {
            setup.record_host(host, 100);
        }
        setup.record_link(a, b, 300);
        setup.record_link(c, d, 200);

        let audit = setup.audit();
        let lost = format!("Every cached key held by {}", b.id.cert_key);
        assert_found(
            &audit,
            &[
                (Note, Some(5), "before the entry ahead of it"),
                (Note, Some(5), &lost),
            ],
        );
        assert!(audit.passed());
        assert_eq!((audit.failures(), audit.notes()), (0, 2));
        assert_eq!(audit.head, Some(d.id));
    }

    /// Either log failing its policy fails the audit, as does an entry the
    /// KMS log's key did not sign, or an altered tile or entry.
    #[test]
    fn the_logs_are_checked() {
        use Level::Failed;
        let mut setup = Setup::new();
        let a = Host::new(1);
        setup.record_host(&a, 100);

        let audit_with = |kms_policy: &KmsLogPolicy, policy: &LogPolicy| {
            audit(
                &setup.kms_log,
                kms_policy,
                &setup.release_log,
                policy,
                None,
                fake_verify,
                NOW,
            )
        };
        let mut release_policy = setup.release_policy();
        release_policy.release_key = *setup.kms_key.public_key();
        let found = audit_with(&setup.kms_policy(), &release_policy);
        assert_found(&found, &[(Failed, None, "Release log: Entry 0")]);

        let release_policy = setup.release_policy();
        let mut kms_policy = setup.kms_policy();
        kms_policy.log_name = "example.com/other".to_owned();
        let found = audit_with(&kms_policy, &release_policy);
        assert_found(&found, &[(Failed, None, "not the policy's")]);
        let mut kms_policy = setup.kms_policy();
        kms_policy.log_key = *setup.release_key.public_key();
        let found = audit_with(&kms_policy, &release_policy);
        assert_found(&found, &[(Failed, None, "KMS log")]);

        // An entry the release key signed.
        let entry = KmsLogEntry {
            recorded_at: 100,
            event: KmsLogEvent::Handoff(a.link(&a, 100)),
        };
        let (release_key, kms_key) = (&setup.release_key, &setup.kms_key);
        setup.kms_log.append(entry, release_key, kms_key).unwrap();
        assert_found(&setup.audit(), &[(Failed, Some(1), "Not signed")]);

        // An altered tile, then an altered entry.
        let tile = setup.kms_dir().join(leaf_tiles(2).nth(1).unwrap());
        let mut hashes = fs::read(&tile).unwrap();
        hashes[0] ^= 1;
        fs::write(&tile, &hashes).unwrap();
        let audit = setup.audit_log(&setup.reopen(), None);
        assert_found(&audit, &[(Failed, None, "does not match its tile")]);
        hashes[0] ^= 1;
        fs::write(&tile, &hashes).unwrap();

        let bundle = setup.kms_dir().join(leaf_tiles(2).next().unwrap());
        let mut entries = fs::read(&bundle).unwrap();
        let at = entries.windows(5).position(|w| w == b":100,").unwrap();
        entries[at + 3] = b'1';
        fs::write(&bundle, entries).unwrap();
        let audit = setup.audit_log(&setup.reopen(), None);
        assert_found(&audit, &[(Failed, None, "does not match its tile")]);
    }

    /// An audit given an earlier checkpoint fails a log that does not
    /// extend it.
    #[test]
    fn since_pins_the_log() {
        let mut setup = Setup::new();
        let (a, b) = (Host::new(1), Host::new(2));
        setup.record_host(&a, 100);
        let since = setup.kms_log.note().clone();
        setup.record_host(&b, 200);
        assert_found(&setup.audit_log(&setup.kms_log, Some(&since)), &[]);

        // The same key and origin, rewritten from the start.
        let dir = tempfile::tempdir().unwrap();
        let mut rewritten =
            KmsLogDir::init(dir.path(), KMS_ORIGIN, &setup.kms_key).unwrap();
        for host in [&b, &a] {
            let report =
                rewritten.add_report(&host.report(v(1)).to_file()).unwrap();
            let event = KmsLogEvent::KmsHost {
                host: host.id,
                release: v(1),
                report,
            };
            let entry = KmsLogEntry {
                recorded_at: 100,
                event,
            };
            rewritten.record(entry, &setup.kms_key).unwrap();
        }
        let audit = setup.audit_log(&rewritten, Some(&since));
        assert_found(&audit, &[(Level::Failed, None, "does not extend")]);

        // A checkpoint of another key's.
        let other = ed25519::KeyPair::for_test(9);
        let other_log = KmsLogDir::init(
            &setup.dir.path().join("other"),
            KMS_ORIGIN,
            &other,
        )
        .unwrap();
        let since = other_log.note();
        let audit = setup.audit_log(&setup.kms_log, Some(since));
        assert_found(&audit, &[(Level::Failed, None, "not signed")]);
    }

    /// The hardware verifier needs the report's collateral, and checks the
    /// document against the report's certificate.
    #[test]
    fn the_hardware_verifier_checks_the_report() {
        const DOC: &str =
            include_str!("../../attest/tests/fixtures/azure-3-doc.json");
        const COLLATERAL: &str =
            include_str!("../../attest/tests/fixtures/azure-collateral.json");
        let mut report = HostReport {
            doc: serde_json::from_str(DOC).unwrap(),
            tls_cert: Host::new(1).cert,
            collateral: None,
        };
        let releases = VmPolicy::dangerous_trust_any();
        let at = UNIX_EPOCH + Duration::from_secs(1_794_027_600);
        let err = verify_hardware(&report, &releases, at).unwrap_err();
        assert!(err.to_string().contains("no collateral"), "{err:#}");

        report.collateral = Some(serde_json::from_str(COLLATERAL).unwrap());
        let err = verify_hardware(&report, &releases, at).unwrap_err();
        let err = err.downcast::<lexe_cloud_attest::VerifyError>().unwrap();
        assert_eq!(err, lexe_cloud_attest::VerifyError::TlsCertMismatch);
    }

    /// Logs copied from where they are served audit as they do on disk; a
    /// report the server lacks fails.
    #[tokio::test]
    async fn served_logs_are_audited() {
        let mut setup = Setup::new();
        let (a, b) = (Host::new(1), Host::new(2));
        setup.record_host(&a, 100);
        setup.record_host(&b, 200);
        setup.record_link(&a, &b, 300);
        let url = serve(setup.dir.path().to_owned()).await;

        let client = reqwest::Client::new();
        let (_copy, kms_log, release_log) =
            copy(&client, &url, "kms").await.unwrap();
        let (kms_policy, release_policy) =
            (setup.kms_policy(), setup.release_policy());
        let audit_copy = |kms_log: &KmsLogDir, release_log: &LogDir| {
            audit(
                kms_log,
                &kms_policy,
                release_log,
                &release_policy,
                None,
                fake_verify,
                NOW,
            )
        };
        assert_found(&audit_copy(&kms_log, &release_log), &[]);

        let reports = setup.kms_dir().join("reports");
        let first = fs::read_dir(&reports).unwrap().next().unwrap();
        fs::remove_file(first.unwrap().path()).unwrap();
        let (_copy, kms_log, release_log) =
            copy(&client, &url, "kms").await.unwrap();
        let audit = audit_copy(&kms_log, &release_log);
        assert_eq!(audit.failures(), 1, "{audit:#?}");
        assert!(audit.findings[0].message.contains("Failed to read"));

        let err = copy(&client, &url, "none").await.err().unwrap();
        assert!(err.to_string().contains("has no checkpoint"), "{err:#}");
    }

    /// An audit reads no file over its kind's limit, nor a log of more
    /// entries than it fetches: either leaves the log unread. A report over
    /// its limit is left out, and fails its entry alone.
    #[tokio::test]
    async fn fetches_are_bounded() {
        let mut setup = Setup::new();
        let (a, b) = (Host::new(1), Host::new(2));
        setup.record_host(&a, 100);
        setup.record_host(&b, 200);
        setup.record_link(&a, &b, 300);
        let url = serve(setup.dir.path().to_owned()).await;
        let client = reqwest::Client::new();

        // A file at its limit is read (and found malformed); one byte more
        // fails the copy, naming the file and the limit.
        let mut tiles = leaf_tiles(3);
        let (bundle, tile) = (tiles.next().unwrap(), tiles.next().unwrap());
        let limits = [
            ("checkpoint", MAX_CHECKPOINT_LEN),
            (bundle.as_str(), MAX_BUNDLE_LEN),
            (tile.as_str(), MAX_TILE_LEN),
        ];
        for (path, max_len) in limits {
            let file = setup.kms_dir().join(path);
            let served = fs::read(&file).unwrap();
            fs::write(&file, vec![b'a'; max_len]).unwrap();
            let err = copy(&client, &url, "kms").await.err().unwrap();
            assert!(!err.is::<TooLarge>(), "{err:#}");

            fs::write(&file, vec![b'a'; max_len + 1]).unwrap();
            let err = copy(&client, &url, "kms").await.err().unwrap();
            let expected =
                format!("{url}/kms/{path}: more than {max_len} bytes");
            assert_eq!(err.to_string(), expected);
            fs::write(&file, served).unwrap();
        }

        // A log of more entries than an audit fetches is not fetched.
        let checkpoint = setup.kms_dir().join("checkpoint");
        let served = fs::read_to_string(&checkpoint).unwrap();
        let size = MAX_TREE_SIZE + 1;
        let longer = served.replacen("\n3\n", &format!("\n{size}\n"), 1);
        fs::write(&checkpoint, longer).unwrap();
        let err = copy(&client, &url, "kms").await.err().unwrap();
        let expected = format!(
            "{url}/kms has {size} entries, more than the {MAX_TREE_SIZE} an \
             audit fetches"
        );
        assert_eq!(err.to_string(), expected);
        fs::write(&checkpoint, served).unwrap();

        // A report over its limit is left out, and fails its entry alone.
        let reports = setup.kms_dir().join("reports");
        let report = fs::read_dir(&reports).unwrap().next().unwrap();
        let report = report.unwrap().path();
        let max_len = HostReport::MAX_FILE_LEN;
        fs::write(&report, vec![b'a'; max_len + 1]).unwrap();
        let copied = tempfile::tempdir().unwrap();
        let kms_url = format!("{url}/kms");
        fetch_log(&client, &kms_url, copied.path()).await.unwrap();
        let too_large = fetch_reports(&client, &kms_url, copied.path())
            .await
            .unwrap()
            .iter()
            .map(TooLarge::to_string)
            .collect::<Vec<_>>();
        let name = report.file_name().unwrap().to_str().unwrap();
        let expected =
            format!("{kms_url}/reports/{name}: more than {max_len} bytes");
        assert_eq!(too_large, [expected]);

        let (_copy, kms_log, release_log) =
            copy(&client, &url, "kms").await.unwrap();
        let (kms_policy, release_policy) =
            (setup.kms_policy(), setup.release_policy());
        let audit = audit(
            &kms_log,
            &kms_policy,
            &release_log,
            &release_policy,
            None,
            fake_verify,
            NOW,
        );
        assert_eq!(audit.failures(), 1, "{audit:#?}");
    }

    /// Serves `dir`'s files, and returns their URL.
    async fn serve(dir: PathBuf) -> String {
        let serve = move |uri: Uri| {
            let file = fs::read(dir.join(uri.path().trim_start_matches('/')));
            async move { file.map_err(|_| StatusCode::NOT_FOUND) }
        };
        let router = axum::Router::new().fallback(serve);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = async move { axum::serve(listener, router).await };
        LxTask::spawn("server", server).detach();
        url
    }

    /// Copies the KMS log served at `url/kms_path`, and the release log at
    /// `url/releases`.
    async fn copy(
        client: &reqwest::Client,
        url: &str,
        kms_path: &str,
    ) -> anyhow::Result<(TempDir, KmsLogDir, LogDir)> {
        let copy = tempfile::tempdir()?;
        let (kms, releases) =
            (copy.path().join("kms"), copy.path().join("releases"));
        let kms_url = format!("{url}/{kms_path}");
        fetch_log(client, &kms_url, &kms).await?;
        fetch_reports(client, &kms_url, &kms).await?;
        fetch_log(client, &format!("{url}/releases"), &releases).await?;
        Ok((copy, KmsLogDir::open(&kms)?, LogDir::open(&releases)?))
    }
}
