//! A cloud home that lexe.bot wakes without its computer: the device
//! verifies the host it runs on, and provisions `lexebot` there.

use super::*;

/// A device that may start a home without its computer, signed up, whose
/// server picks that start.
async fn picked() -> (Client, Arc<TestPlatform>, Watch, HomeId) {
    let (client, platform) = client_with(without_computer());
    let (client, platform, watch) = sign_up_shown(client, platform).await;
    platform.servers().picks_without_computer = true;
    let home = cloud_home(&platform).await;
    (client, platform, watch, home)
}

/// Waits until the host of the home without its computer was given `n`
/// services.
async fn provisioned_without_computer(platform: &TestPlatform, n: usize) {
    let what = format!("{n} services without the computer");
    let done =
        async || platform.servers().provisioned_without_computer.len() >= n;
    poll_until(&what, done).await;
}

/// A wake asks for the start without the computer, and the device gives
/// the host it runs on the home's service and the secret the desktop's
/// would get; its `lexebot` then comes online.
#[tokio::test(start_paused = true)]
async fn a_home_woken_without_its_computer_runs_there() {
    let (client, platform, mut watch, home) = picked().await;
    let _heard = lexebot_heard(&platform, &client, home);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned_without_computer(&platform, 1).await;
    watch.until("online", state_is(home, ONLINE)).await;

    let servers = platform.servers();
    let asked = |url: &String| url.ends_with("/wake?without_computer=true");
    assert!(servers.urls.iter().any(asked));
    assert!(servers.provisioned.is_empty());
    let request = &servers.provisioned_without_computer[0];
    assert_eq!(request.id(), &servers.service_only.as_ref().unwrap().id);
    let service = request.service();
    assert_eq!(service.name(), "lexe-bot");
    let config = serde_json::from_value::<HomeConfig>(service.config().clone());
    assert_eq!(config.unwrap().home, home);
    let secret = client.inner().read(|state| {
        let keys = &state.session.account().expect("Unlocked").keys;
        let host_secret = keys.root.derive_host_secret();
        *host_secret
            .derive_service_secret(service.name())
            .expose_secret()
    });
    assert_eq!(request.service_secret().expose_secret(), &secret);
}

/// A device whose config doesn't say it may never asks for the start
/// without the computer, so its home wakes on its desktop.
#[tokio::test(start_paused = true)]
async fn only_a_device_that_may_asks_for_it() {
    let (client, platform, _watch) = signed_up().await;
    platform.servers().picks_without_computer = true;
    let home = cloud_home(&platform).await;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;

    let servers = platform.servers();
    assert!(
        !servers
            .urls
            .iter()
            .any(|url| url.contains("without_computer"))
    );
    assert!(servers.provisioned_without_computer.is_empty());
}

/// A device whose config doesn't say it may shows a home that another
/// device woke without its computer as its desktop reads: asleep.
#[tokio::test(start_paused = true)]
async fn only_a_device_that_may_shows_the_wake() {
    let (client, platform, mut watch) = signed_up().await;
    let home = cloud_home(&platform).await;
    watch
        .until("asleep", state_is(home, HomeState::Asleep))
        .await;
    platform.servers().lists_without_computer = Some(DesktopState::Waking);
    let reads = platform.servers().homes_reads;
    servers_hold(&platform, "later reads", |s| s.homes_reads > reads + 1).await;

    let shown = client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        account.state.home_states.get(&home).cloned()
    });
    assert_eq!(shown, Some(HomeState::Asleep));
}

/// A home already running without its computer, as another device
/// started it, is joined: its host is given nothing again.
#[tokio::test(start_paused = true)]
async fn a_wake_joins_a_home_running_without_its_computer() {
    let (client, platform, mut watch, home) = picked().await;
    // A running service needs no desktop check or new provision key.
    platform.servers().misattest = true;
    platform.servers().service_only = Some(FakeServiceOnly {
        service: Some(ServiceOnlyState::Running),
        ..FakeServiceOnly::new()
    });
    let _heard = lexebot_heard(&platform, &client, home);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    watch.until("online", state_is(home, ONLINE)).await;
    assert!(platform.servers().provisioned_without_computer.is_empty());
}

/// A home still waking without its computer by the wake's answer is read
/// until it is awake, and only then provisioned.
#[tokio::test(start_paused = true)]
async fn a_home_waking_without_its_computer_is_read_until_awake() {
    let (client, platform, _watch, home) = picked().await;
    platform.servers().place_after = Some(3);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned_without_computer(&platform, 1).await;

    let servers = platform.servers();
    let reads = servers.urls.iter();
    let reads = reads.filter(|url| url.ends_with("/api/v1/service-only"));
    assert_eq!(reads.count(), 3);
    assert_eq!(servers.service_only.as_ref().unwrap().reads_left, 0);
}

/// A home awake without its computer, whose desktop reads asleep, is not
/// taken for one whose computer went to sleep while its session opens.
#[tokio::test(start_paused = true)]
async fn a_home_without_its_computer_starts_while_its_desktop_sleeps() {
    let (client, platform, mut watch, home) = picked().await;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned_without_computer(&platform, 1).await;
    let starting = HomeState::Waking {
        step: WakeStep::Starting,
    };
    watch.until("starting", state_is(home, starting)).await;

    // Its desktop reads asleep, as while it runs without it, so the
    // session, which finds no `lexebot` yet, reads the home itself.
    platform.servers().asleep = true;
    let read = |s: &Servers| {
        s.urls
            .iter()
            .any(|url| url.ends_with("/api/v1/service-only"))
    };
    servers_hold(&platform, "a read without the computer", read).await;
    lexebot_up(&platform, &client, home);
    let up = |state: &HomeState| matches!(state, HomeState::Online { .. });
    let shown = shown_until(&mut watch, home, up).await;
    assert!(!shown.iter().any(|s| failed(s) || asleep(s)), "{shown:?}");
}

/// A service that fails to start without its computer fails the home's
/// start, with the host's words.
#[tokio::test(start_paused = true)]
async fn a_failed_start_without_its_computer_says_why() {
    let (client, platform, mut watch, home) = picked().await;
    platform.servers().fail_service = Some("No lexebot here".to_owned());
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let message = "Cloud failed to start, with this error from Cloud's \
                   server: No lexebot here";
    let failed = HomeState::Failed {
        error: ErrorView::new(ErrorKind::Other, message),
    };
    watch
        .until("the failed start", state_is(home, failed))
        .await;
}
