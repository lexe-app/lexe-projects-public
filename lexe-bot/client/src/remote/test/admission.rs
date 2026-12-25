//! The desktop verifier, the provision-key transcript and the handoff
//! between the two tasks that open a screen.

use lexe_cloud_attest::{
    ReleasePolicy, VerifyError,
    desktop::{self, Policy},
    log::LogError,
};
use lexe_cloud_core::{
    admission::DesktopWake,
    attest::{AttestationDoc, Nonce},
};

use super::*;
use crate::{
    desktop_view::DesktopFailure,
    remote::{Remote, TaskError, Unlocked, cloud::Target},
};

const COLLATERAL: &str = include_str!(
    "../../../../../lexe-cloud/attest/tests/fixtures/azure-collateral.json"
);

/// The real Azure fixture has a stand-in certificate digest and predates
/// admission. Use its original challenge and time with a test release log.
#[test]
fn logged_desktop_service_and_key_host_checks_are_distinct() {
    let doc = serde_json::from_str::<AttestationDoc>(include_str!(
        "../../../../../lexe-cloud/attest/tests/fixtures/azure-3-doc.json"
    ))
    .unwrap();
    let image = serde_json::from_str::<ImageRelease>(include_str!(
        "../../../../../lexe-cloud/attest/tests/fixtures/azure-3-manifest.json"
    ))
    .unwrap();
    let collateral =
        serde_json::from_str::<QuoteCollateralV3>(COLLATERAL).unwrap();
    let log = TestLog::new();
    let release = log.entry(
        LogEvent::Release {
            version: doc.release.clone(),
            image: image.clone(),
        },
        1,
    );
    let verify = |target: Target, revocations: &[ReleaseProof]| {
        let policy = ReleasePolicy::Logged {
            policy: &log.policy,
            proof: &release,
            revocations,
        };
        let now = UNIX_EPOCH + Duration::from_secs(1_794_027_600);
        target.verify(&doc, &doc.nonce, &doc.tls_cert, policy, &collateral, now)
    };
    let wake = DesktopWake {
        owner: UserPk::new([1; 32]),
        instance_id: InstanceId::from_array([2; 16]),
        data_disk_id: DataDiskId::from_array([3; 16]),
        container_id: ContainerId::from_array([4; 16]),
    };
    let desktop = Target::Desktop(wake, Ctx::ADMISSION);
    assert_eq!(verify(desktop, &[]).unwrap().1, Some(false));
    assert_eq!(verify(Target::ServiceOnly, &[]).unwrap().1, None);
    assert!(matches!(
        verify(Target::Desktop(wake, Policy::Required), &[]),
        Err(desktop::Error::NotEnforcing)
    ));
    assert!(matches!(
        verify(Target::Kms, &[]),
        Err(desktop::Error::Verification(VerifyError::RoleNotQuoted))
    ));
    let revoked = log.entry(
        LogEvent::Revocation {
            image_id: image.image_id,
            reason: "test".to_owned(),
        },
        2,
    );
    assert!(matches!(
        verify(desktop, &[revoked]),
        Err(desktop::Error::Verification(VerifyError::Log(
            LogError::Revoked(_)
        )))
    ));
}

/// Make a second task for the unlocked account, so a test can pause
/// between checking a host and using it.
fn task(client: &Client) -> Ctx {
    let config = config();
    let ctx = Remote {
        cloud_site: deploy::site_name(&config.cloud_url).unwrap(),
        config: Arc::new(config),
        shared: Arc::default(),
    }
    .ctx(client.inner());
    let me = client
        .inner()
        .read(|s| Unlocked::of(s.session.account().unwrap()));
    ctx.lock().lease = Some(Lease::new(()));
    ctx.lock().epoch = me.epoch;
    ctx.with_me(Some(me))
}

#[tokio::test(start_paused = true)]
async fn a_screen_check_cannot_move_to_another_owner_or_unlock() {
    let (client, platform, _watch) = signed_up().await;
    let ctx = task(&client);
    let epoch = ctx.lock().epoch;
    let host = ctx.desktop_host(epoch, None).await.ok().unwrap();
    let wake = host.wake;
    assert_eq!(Some(wake.owner), platform.servers().cloud_user);
    assert!(matches!(
        ctx.verify_desktop(None, wake, Nonce::new([9; 32]), Policy::Required)
            .await,
        Err(TaskError::Other(_))
    ));
    let other = DesktopWake {
        owner: UserPk::new([7; 32]),
        ..wake
    };
    assert!(matches!(
        ctx.desktop_host(epoch, Some(other)).await,
        Err(DesktopFailure::Untrusted { .. })
    ));
    let mut wrong = ctx.desktop_host(epoch, None).await.ok().unwrap();
    wrong.wake = other;
    assert!(matches!(
        ctx.desktop_stream(wrong).await,
        Err(DesktopFailure::Untrusted { .. })
    ));
    ctx.lock().epoch += 1;
    let mut next = ctx.clone();
    next.me.as_mut().unwrap().epoch += 1;
    assert!(next.desktop_stream(host).await.is_err());
    assert!(platform.servers().screen.agreed.is_empty());
}

/// A valid signature from the same host for another wake or challenge
/// must not authorize delivery of this account's host secret.
#[tokio::test(start_paused = true)]
async fn provision_rejects_a_key_from_a_different_check() {
    let changes: [fn(&mut ProvisionKeyRequest); 4] = [
        |r| r.instance_id = InstanceId::from_array([8; 16]),
        |r| r.data_disk_id = DataDiskId::from_array([8; 16]),
        |r| r.container_id = ContainerId::from_array([8; 16]),
        |r| r.nonce = Nonce::new([8; 32]),
    ];
    for change in changes {
        let (client, platform, mut watch) = signed_up().await;
        let home = cloud_home(&platform).await;
        platform.servers().change_key_request = Some(change);
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        let shown = shown_until(&mut watch, home, failed).await;
        let Some(HomeState::Failed { error }) = shown.last() else {
            panic!("Expected a failed check");
        };
        assert!(error.message.contains("Not sealing"), "{error:?}");
        assert!(!sent_the_host_secret(&platform.servers()));
    }
}

/// An auth response or attestation in flight when this account ends must
/// never populate the next account's token cache or proof record.
#[tokio::test(start_paused = true)]
async fn a_late_answer_cannot_cross_an_unlock() {
    for auth in [true, false] {
        let (client, platform, _watch) = signed_up().await;
        let ctx = task(&client);
        let epoch = ctx.lock().epoch;
        let route = if auth { "/api/v1/auth" } else { "/attest" };
        {
            let mut servers = platform.servers();
            servers.hold_cloud_auth = auth;
            servers.hold_attestations = !auth;
        }
        let replace = async {
            servers_hold(&platform, route, |s| {
                s.held.iter().any(|u| route_ends(u, route))
            })
            .await;
            {
                let mut shared = ctx.lock();
                shared.epoch += 1;
                shared.cloud_token = None;
            }
            let mut servers = platform.servers();
            servers.hold_cloud_auth = false;
            servers.hold_attestations = false;
        };
        let (answer, ()) = tokio::join!(ctx.desktop_host(epoch, None), replace);
        assert!(answer.is_err());
        assert!(ctx.lock().cloud_token.is_none());
        assert!(
            platform
                .load("host-checks:cloud-home".into())
                .await
                .unwrap()
                .is_none()
        );
    }
}

/// Both consumers can fetch while another check is committing. Each must
/// then see the higher floor, as must an earlier screen awaiting its session.
#[tokio::test(start_paused = true)]
async fn overlapping_checks_reject_a_rollback_and_a_stale_screen() {
    let log = TestLog::new();
    let floor_key = format!(
        "release-floor:{}:{}",
        log.policy.log_name, log.policy.log_key
    );
    for (version, size, why) in [
        ("0.1.0", 6, "older than release 0.2.0"),
        ("0.3.0", 4, "smaller than tree size 5"),
    ] {
        let (client, platform, _watch) = signed_up().await;
        let mut ctx = task(&client);
        let epoch = ctx.lock().epoch;
        let mut host = ctx.desktop_host(epoch, None).await.ok().unwrap();
        host.floor = Some(Floor {
            version: "0.1.0".parse().unwrap(),
            tree_size: 4,
        });
        ctx.config = Arc::new(Config {
            environment: Environment::Staging,
            release_log: Some(log.policy.clone()),
            ..config()
        });
        {
            let mut servers = platform.servers();
            servers.trust = Some(log.trust(log.proof(version, size)));
            servers.collateral =
                Some(serde_json::from_str(COLLATERAL).unwrap());
            servers.urls.clear();
        }
        let verification = ctx.lock().verification.clone();
        let guard = verification.lock().await;
        let commit = async {
            servers_hold(&platform, "both reports", |s| {
                s.urls.iter().filter(|u| route_ends(u, "/attest")).count() == 2
            })
            .await;
            let floor = Floor {
                version: "0.2.0".parse().unwrap(),
                tree_size: 5,
            };
            ctx.keep_json(&floor_key, Some(&floor)).await.unwrap();
            drop(guard);
        };
        let desktop = ctx.verify_desktop(
            None,
            host.wake,
            Nonce::new([1; 32]),
            Ctx::ADMISSION,
        );
        let kms = ctx.verify_relayed(
            "/keys/attest",
            Nonce::new([2; 32]),
            Target::Kms,
            None,
        );
        let (desktop, kms, ()) = tokio::join!(desktop, kms, commit);
        for error in [desktop.err().unwrap(), kms.err().unwrap()] {
            assert!(error.to_string().contains(why), "{error}");
        }
        assert!(matches!(
            ctx.desktop_stream(host).await,
            Err(DesktopFailure::Untrusted { .. })
        ));
        assert!(platform.servers().screen.agreed.is_empty());
    }
}
