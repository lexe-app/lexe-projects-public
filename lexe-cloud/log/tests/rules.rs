//! The client rule of `BUILD.md` R1, end to end: a log built by the
//! publisher, cosigned over HTTP by fake witnesses, and verified by
//! `lexe-cloud-attest` as a client would.

use std::{
    fs,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use lexe_byte_array::ByteArray;
use lexe_cloud_attest::{
    Expect, ReleasePolicy, VerifyError, desktop,
    log::{LogError, verify_release},
};
use lexe_cloud_core::{
    admission::DesktopWake,
    attest::{AttestationDoc, Nonce},
    ids::{ContainerId, DataDiskId, InstanceId},
    keys::UserPk,
    log::{
        Floor, LogEntry, LogEvent, LogPolicy, Note, ReleaseProof, SignedNote,
        WitnessKey,
    },
    measure::Sha256Digest,
    release::{ImageRelease, VmPolicy},
};
use lexe_cloud_log::{dir::LogDir, sign, witness};
use lexe_crypto::ed25519;
use lexe_tokio::task::LxTask;
use tempfile::TempDir;
use tokio::net::TcpListener;

const ORIGIN: &str = "example.com/releases";
const AZURE_3_DOC: &str =
    include_str!("../../attest/tests/fixtures/azure-3-doc.json");
const AZURE_3_MANIFEST: &str =
    include_str!("../../attest/tests/fixtures/azure-3-manifest.json");
const AZURE_COLLATERAL: &str =
    include_str!("../../attest/tests/fixtures/azure-collateral.json");

/// A log, its keys, and two fake witnesses serving on localhost.
struct Setup {
    dir: TempDir,
    log: LogDir,
    log_key: ed25519::KeyPair,
    release_key: ed25519::KeyPair,
    witnesses: Vec<(String, WitnessKey)>,
}

impl Setup {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let log_key = ed25519::KeyPair::for_test(1);
        let log = LogDir::init(dir.path(), ORIGIN, &log_key).unwrap();

        let mut witnesses = Vec::new();
        for i in 1..=2 {
            let name = format!("witness.example/w{i}");
            let key = ed25519::KeyPair::for_test(10 + i);
            let witness_key = WitnessKey {
                name: name.clone(),
                key: *key.public_key(),
            };
            let witness = witness::FakeWitness::new(
                name,
                key,
                ORIGIN.to_owned(),
                *log_key.public_key(),
            );
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            LxTask::spawn("witness", Arc::new(witness).serve(listener))
                .detach();
            witnesses.push((url, witness_key));
        }

        Self {
            dir,
            log,
            log_key,
            release_key: ed25519::KeyPair::for_test(2),
            witnesses,
        }
    }

    /// The policy of a client that trusts these keys and both witnesses.
    fn policy(&self) -> LogPolicy {
        LogPolicy {
            allow_debug: false,
            floor: None,
            log_key: *self.log_key.public_key(),
            log_name: ORIGIN.to_owned(),
            release_key: *self.release_key.public_key(),
            witness_keys: self
                .witnesses
                .iter()
                .map(|(_, k)| k.clone())
                .collect(),
            witness_threshold: 2,
        }
    }

    fn append(&mut self, version: semver::Version, image: ImageRelease) {
        let (release_key, log_key) = (&self.release_key, &self.log_key);
        self.log
            .append_release(version, image, 1, release_key, log_key)
            .unwrap();
    }

    fn revoke(&mut self, image_id: Sha256Digest) {
        let (release_key, log_key) = (&self.release_key, &self.log_key);
        let reason = "CVE-2026-0001".to_owned();
        self.log
            .revoke(image_id, reason, 2, release_key, log_key)
            .unwrap();
    }

    /// Asks the first `count` witnesses to cosign.
    async fn cosign(&mut self, count: usize) {
        let client = reqwest::Client::new();
        for (url, _) in &self.witnesses[..count] {
            let lines = witness::request_cosignatures(&client, url, &self.log)
                .await
                .unwrap();
            self.log.add_cosignatures(&lines).unwrap();
        }
    }

    /// The proof of `version`, as a client receives it: JSON.
    fn bundle(&self, version: &semver::Version) -> ReleaseProof {
        let (index, ..) = self
            .log
            .releases()
            .find(|(_, logged, _)| *logged == version)
            .unwrap();
        let json = serde_json::to_string(&self.log.prove(index)).unwrap();
        serde_json::from_str(&json).unwrap()
    }

    fn revocations(&self) -> Vec<ReleaseProof> {
        let revocations = self.log.revocations();
        revocations
            .map(|(index, _)| self.log.prove(index))
            .collect()
    }
}

/// The fixture manifest: release 0.1.0, predicting `azure-3-doc.json`'s PCRs.
fn azure_3_release() -> (semver::Version, ImageRelease) {
    let json = serde_json::from_str::<serde_json::Value>(AZURE_3_MANIFEST);
    let mut json = json.unwrap();
    let version = json["version"].take().as_str().unwrap().parse().unwrap();
    (version, serde_json::from_value(json).unwrap())
}

fn image(id: u8, debug: bool) -> ImageRelease {
    ImageRelease {
        image_id: Sha256Digest::new([id; 32]),
        debug,
        ..azure_3_release().1
    }
}

fn v(minor: u64) -> semver::Version {
    semver::Version::new(0, minor, 0)
}

/// A client that has never seen a release accepts one from the log alone,
/// and then trusts a host whose measurements match it.
#[tokio::test]
async fn release_from_the_log_alone_is_accepted() {
    let mut setup = Setup::new().await;
    let (version, image) = azure_3_release();
    setup.append(version.clone(), image.clone());
    setup.cosign(2).await;
    let proof = setup.bundle(&version);
    let policy = setup.policy();

    let logged = verify_release(&proof, &policy, &[]).unwrap();
    assert_eq!(logged.version, version);
    assert_eq!(logged.image, image);
    let floor = Floor {
        tree_size: 1,
        version: version.clone(),
    };
    assert_eq!(logged.floor, floor);

    // The host's attestation document, verified against the logged release.
    let doc = serde_json::from_str::<AttestationDoc>(AZURE_3_DOC).unwrap();
    let collateral = serde_json::from_str(AZURE_COLLATERAL).unwrap();
    let nonce =
        "537b95660b3d877b0756f5699daf2f0b633b568e2803570d78826180b1469ab1"
            .parse::<Nonce>()
            .unwrap();
    let tls_cert =
        "750b4f33676b7ab91f404a066e89abde7a1c39fc366e69c0eaf702d0abab6067"
            .parse::<Sha256Digest>()
            .unwrap();
    // Within the fixtures' validity; see `attest/tests/fixtures/README.md`.
    let now = UNIX_EPOCH + Duration::from_secs(1_794_027_600);
    let verify = |policy| {
        lexe_cloud_attest::verify(
            &doc,
            &nonce,
            &tls_cert,
            policy,
            Expect::AnyHost,
            &collateral,
            now,
        )
    };
    let logged = ReleasePolicy::Logged {
        policy: &policy,
        proof: &proof,
        revocations: &[],
    };
    let wake = DesktopWake {
        owner: UserPk::new([1; 32]),
        container_id: ContainerId::from_array([2; 16]),
        instance_id: InstanceId::from_array([3; 16]),
        data_disk_id: DataDiskId::from_array([4; 16]),
    };
    let desktop = |policy, admission| {
        desktop::verify(
            &doc,
            &nonce,
            &tls_cert,
            policy,
            desktop::Requirement::Wake(wake, admission),
            &collateral,
            now,
        )
        .map(|(_, assurance)| assurance)
    };
    let compatible = desktop::Policy::Compatible;
    assert_eq!(
        desktop(logged, compatible).unwrap(),
        desktop::Assurance::Legacy
    );
    assert!(matches!(
        desktop(logged, desktop::Policy::Required),
        Err(desktop::Error::NotEnforcing)
    ));
    let verified = verify(logged).unwrap();
    assert_eq!(verified.release, Some(image.clone()));
    assert_eq!(verified.floor, Some(floor));

    // A release whose measurements the host does not have is no help.
    setup.append(v(2), self::image(2, false));
    setup.cosign(2).await;
    let other = setup.bundle(&v(2));
    let other = ReleasePolicy::Logged {
        policy: &policy,
        proof: &other,
        revocations: &[],
    };
    assert!(matches!(verify(other), Err(VerifyError::Untrusted(_))));

    // Pinned mode still works.
    let mut pinned = VmPolicy::dangerous_trust_any();
    pinned.trusted_releases = Some([(version, image)].into());
    assert!(verify((&pinned).into()).is_ok());

    setup.revoke(verified.release.unwrap().image_id);
    setup.cosign(2).await;
    let revocations = setup.revocations();
    let revoked = ReleasePolicy::Logged {
        policy: &policy,
        proof: &proof,
        revocations: &revocations,
    };
    assert!(matches!(
        desktop(revoked, compatible),
        Err(desktop::Error::Verification(VerifyError::Log(
            LogError::Revoked(_)
        ))),
    ));
}

/// The same release, signed by the release key but never logged, is not in
/// any checkpoint; nor is an entry from a log with another key.
#[tokio::test]
async fn signed_but_unlogged_release_is_rejected() {
    let mut setup = Setup::new().await;
    let (version, image) = azure_3_release();
    setup.append(version.clone(), image.clone());
    setup.cosign(2).await;
    let policy = setup.policy();

    let unlogged = LogEntry {
        published_at: 1_794_027_600,
        event: LogEvent::Release {
            version: version.clone(),
            image: image.clone(),
        },
    };
    let mut proof = setup.bundle(&version);
    proof.entry = sign::sign_entry(&unlogged, &setup.release_key);
    assert_eq!(
        verify_release(&proof, &policy, &[]),
        Err(LogError::NotIncluded),
    );

    // A shadow log, with its own key, that only the victim is shown.
    let shadow_dir = tempfile::tempdir().unwrap();
    let shadow_key = ed25519::KeyPair::for_test(3);
    let mut shadow =
        LogDir::init(shadow_dir.path(), ORIGIN, &shadow_key).unwrap();
    shadow
        .append_release(version, image, 1, &setup.release_key, &shadow_key)
        .unwrap();
    assert_eq!(
        verify_release(&shadow.prove(0), &policy, &[]),
        Err(LogError::LogSignatureMissing),
    );
}

/// A checkpoint counts only once `threshold` distinct witness keys cosign it.
#[tokio::test]
async fn too_few_cosignatures_are_rejected() {
    let mut setup = Setup::new().await;
    let (version, image) = azure_3_release();
    setup.append(version.clone(), image);
    let mut policy = setup.policy();
    let too_few = |found| LogError::TooFewCosignatures { found, needed: 2 };

    let proof = setup.bundle(&version);
    assert_eq!(verify_release(&proof, &policy, &[]), Err(too_few(0)));
    setup.cosign(1).await;
    let proof = setup.bundle(&version);
    assert_eq!(verify_release(&proof, &policy, &[]), Err(too_few(1)));

    // One witness listed under two names is still one witness.
    let (_, first) = &setup.witnesses[0];
    let alias = WitnessKey {
        name: "witness.example/alias".to_owned(),
        key: first.key,
    };
    policy.witness_keys = vec![first.clone(), alias];
    assert_eq!(verify_release(&proof, &policy, &[]), Err(too_few(1)));

    setup.cosign(2).await;
    let proof = setup.bundle(&version);
    let policy = setup.policy();
    assert!(verify_release(&proof, &policy, &[]).is_ok());

    // A forged cosignature from a trusted witness taints the checkpoint.
    let name = "witness.example/w2";
    let Note {
        text,
        mut signatures,
    } = proof.checkpoint.parse();
    let forged = signatures.iter_mut().find(|s| s.name == name).unwrap();
    forged.signature[8] ^= 1;
    let checkpoint = SignedNote::new(text, &signatures).unwrap();
    let forged = ReleaseProof {
        checkpoint,
        ..proof.clone()
    };
    assert_eq!(
        verify_release(&forged, &policy, &[]),
        Err(LogError::CosignatureInvalid(name.to_owned())),
    );
}

/// A logged revocation of the image rejects it; a forged one is refused.
#[tokio::test]
async fn revoked_image_is_rejected() {
    let mut setup = Setup::new().await;
    let (version, image) = azure_3_release();
    setup.append(version.clone(), image.clone());
    setup.cosign(2).await;
    let before = setup.bundle(&version);
    setup.append(v(2), self::image(2, false));
    setup.revoke(self::image(2, false).image_id);
    setup.cosign(2).await;
    let policy = setup.policy();

    // Another image's revocation does not matter.
    let revocations = setup.revocations();
    assert!(verify_release(&before, &policy, &revocations).is_ok());

    setup.revoke(image.image_id);
    setup.cosign(2).await;
    let revocations = setup.revocations();
    assert_eq!(
        verify_release(&before, &policy, &revocations),
        Err(LogError::Revoked("CVE-2026-0001".to_owned())),
    );
    // The release's newest proof is revoked too.
    let after = setup.bundle(&version);
    assert!(verify_release(&after, &policy, &revocations).is_err());

    // A revocation counts only with a proof that holds, and a release is
    // not a revocation.
    let mut unproven = revocations[1].clone();
    unproven.proof.leaf_index = 0;
    let invalid = |e| Err(LogError::RevocationInvalid(Box::new(e)));
    assert_eq!(
        verify_release(&before, &policy, &[unproven]),
        invalid(LogError::NotIncluded),
    );
    assert_eq!(
        verify_release(&before, &policy, &[after]),
        invalid(LogError::NotARevocation),
    );
}

/// Trust never rolls back: not to an older release, nor to a smaller
/// checkpoint than one already accepted.
#[tokio::test]
async fn older_than_the_floor_is_rejected() {
    let mut setup = Setup::new().await;
    setup.append(v(1), image(1, false));
    setup.append(v(2), image(2, false));
    setup.cosign(2).await;
    let mut policy = setup.policy();

    let accepted = verify_release(&setup.bundle(&v(2)), &policy, &[]).unwrap();
    policy.floor = Some(accepted.floor);
    assert_eq!(
        verify_release(&setup.bundle(&v(1)), &policy, &[]),
        Err(LogError::ReleaseRollback {
            found: v(1),
            floor: v(2),
        }),
    );
    assert!(verify_release(&setup.bundle(&v(2)), &policy, &[]).is_ok());

    policy.floor = Some(Floor {
        tree_size: 3,
        version: v(1),
    });
    assert_eq!(
        verify_release(&setup.bundle(&v(2)), &policy, &[]),
        Err(LogError::CheckpointRollback(3)),
    );
}

/// Staging's dated trials are older than their release, as semver orders
/// them: the log takes a trial, a second the same day, then the release, and
/// no trial after it; a client that accepted a trial accepts the release, and
/// one that accepted the release refuses the trials.
#[tokio::test]
async fn trials_are_older_than_their_release() {
    let mut setup = Setup::new().await;
    let [trial, second, release, late] = [
        "0.1.1-20261211",
        "0.1.1-20261211.2",
        "0.1.1",
        "0.1.1-20261212",
    ]
    .map(|version| version.parse::<semver::Version>().unwrap());
    setup.append(v(1), image(1, false));
    setup.append(trial.clone(), image(2, false));
    setup.append(second.clone(), image(3, false));
    setup.append(release.clone(), image(4, false));
    let (release_key, log_key) = (&setup.release_key, &setup.log_key);
    let err = setup
        .log
        .append_release(late, image(5, false), 1, release_key, log_key)
        .unwrap_err();
    assert!(err.to_string().contains("not newer"), "{err}");
    setup.cosign(2).await;
    let mut policy = setup.policy();

    let accepted = verify_release(&setup.bundle(&trial), &policy, &[]).unwrap();
    policy.floor = Some(accepted.floor);
    assert!(verify_release(&setup.bundle(&release), &policy, &[]).is_ok());
    assert_eq!(
        verify_release(&setup.bundle(&v(1)), &policy, &[]),
        Err(LogError::ReleaseRollback {
            found: v(1),
            floor: trial.clone(),
        }),
    );

    let accepted =
        verify_release(&setup.bundle(&release), &policy, &[]).unwrap();
    policy.floor = Some(accepted.floor);
    for older in [trial, second] {
        assert_eq!(
            verify_release(&setup.bundle(&older), &policy, &[]),
            Err(LogError::ReleaseRollback {
                found: older,
                floor: release.clone(),
            }),
        );
    }
}

/// Trust holds through a roll, as the relay serves each host its own
/// release's proof from the live log: a browser whose floor is 0.1.0 keeps
/// accepting 0.1.0 hosts once 0.2.0 is logged, its floor's tree size growing
/// as its version stays, until it accepts a 0.2.0 host, and then refuses
/// 0.1.0.
#[tokio::test]
async fn floor_holds_through_a_roll() {
    let mut setup = Setup::new().await;
    setup.append(v(1), image(1, false));
    setup.cosign(2).await;
    let mut policy = setup.policy();
    let floor = |tree_size, version| Floor { tree_size, version };

    let accepted = verify_release(&setup.bundle(&v(1)), &policy, &[]).unwrap();
    assert_eq!(accepted.floor, floor(1, v(1)));
    policy.floor = Some(accepted.floor);

    // 0.2.0 is logged: 0.1.0's proof is at the bigger checkpoint now.
    setup.append(v(2), image(2, false));
    setup.cosign(2).await;
    let accepted = verify_release(&setup.bundle(&v(1)), &policy, &[]).unwrap();
    assert_eq!(accepted.floor, floor(2, v(1)));
    policy.floor = Some(accepted.floor);

    // Once it accepts a 0.2.0 host, 0.1.0 is a rollback.
    let accepted = verify_release(&setup.bundle(&v(2)), &policy, &[]).unwrap();
    assert_eq!(accepted.floor, floor(2, v(2)));
    policy.floor = Some(accepted.floor);
    assert_eq!(
        verify_release(&setup.bundle(&v(1)), &policy, &[]),
        Err(LogError::ReleaseRollback {
            found: v(1),
            floor: v(2),
        }),
    );
}

/// A tile edited on the CDN yields a proof that leads to another root.
#[tokio::test]
async fn tampered_tile_fails_inclusion() {
    let mut setup = Setup::new().await;
    setup.append(v(1), image(1, false));
    setup.append(v(2), image(2, false));
    setup.cosign(2).await;

    // Flip a bit of the second leaf's hash, the first leaf's sibling.
    let tile = setup.dir.path().join("tile/0/000.p/2");
    let mut hashes = fs::read(&tile).unwrap();
    hashes[32] ^= 1;
    fs::write(&tile, hashes).unwrap();

    let tampered = LogDir::open(setup.dir.path()).unwrap();
    assert!(tampered.check(setup.log_key.public_key()).is_err());
    assert_eq!(
        verify_release(&tampered.prove(0), &setup.policy(), &[]),
        Err(LogError::NotIncluded),
    );
}

#[tokio::test]
async fn debug_images_need_allow_debug() {
    let mut setup = Setup::new().await;
    setup.append(v(1), image(1, true));
    setup.cosign(2).await;
    let mut policy = setup.policy();
    let proof = setup.bundle(&v(1));

    assert_eq!(verify_release(&proof, &policy, &[]), Err(LogError::Debug));
    policy.allow_debug = true;
    assert!(verify_release(&proof, &policy, &[]).is_ok());
}
