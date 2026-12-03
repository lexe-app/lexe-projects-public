//! A start whose sign-in or `home/start` fails in a way that may pass, as
//! while the backend restarts, waits it out, and one that fails for good
//! ends at once.

use lexe_bot_core::{api::BotErrorKind, log::HomeKind};
use reqwest::StatusCode;

use super::*;
use crate::{cli::Connection, start::MachineFiles, test_utils::Lines};

/// A call of the start's that the fake backend can refuse.
#[derive(Copy, Clone, Debug)]
enum Call {
    SignIn,
    Start,
}

impl Call {
    fn refuse(self, backend: &FakeBackend, status: StatusCode) {
        let kind = match status {
            StatusCode::SERVICE_UNAVAILABLE => BotErrorKind::Server,
            StatusCode::NOT_FOUND => BotErrorKind::NotFound,
            _ => BotErrorKind::Rejection,
        };
        match self {
            Self::SignIn => backend.refuse_sign_ins(status, kind),
            Self::Start => backend.refuse_starts(status, kind),
        }
    }

    fn let_through(self, backend: &FakeBackend) {
        match self {
            Self::SignIn => backend.let_sign_ins_through(),
            Self::Start => backend.let_starts_through(),
        }
    }
}

/// A sign-in or a `home/start` answered 503 for a while is waited out.
#[tokio::test(flavor = "multi_thread")]
async fn a_failure_for_now_is_waited_out() {
    let cases = [
        (Call::SignIn, "the sign-in", "can't sign the home in"),
        (Call::Start, "the home's start", "can't start the home"),
    ];
    for (call, what, cant) in cases {
        let world = World::new(HomeKind::Machine).await;
        call.refuse(&world.backend, StatusCode::SERVICE_UNAVAILABLE);
        let why =
            format!("the backend {cant} for now: The backend answered 503");
        waits_out(&world, what, &why, async {
            call.let_through(&world.backend);
        })
        .await;
    }
}

/// A sign-in that finds no backend listening, as while it restarts, is
/// waited out.
#[tokio::test(flavor = "multi_thread")]
async fn a_backend_that_is_down_is_waited_out() {
    let world = World::new(HomeKind::Machine).await;
    world.backend.stop_listening().await;
    let why = "the backend can't sign the home in for now: Request failed";
    waits_out(&world, "the sign-in", why, world.backend.listen_again()).await;
}

/// A sign-in or a `home/start` refused for good, as a bad request, still
/// ends the start at once, as before either waited.
#[tokio::test(flavor = "multi_thread")]
async fn a_failure_for_good_ends_the_start() {
    let failed_start = "Failed to start with the backend";
    let cases = [
        (Call::SignIn, StatusCode::BAD_REQUEST, "Failed to sign in"),
        (Call::Start, StatusCode::BAD_REQUEST, failed_start),
        (Call::Start, StatusCode::NOT_FOUND, failed_start),
    ];
    for (call, status, failed) in cases {
        let world = World::new(HomeKind::Cloud).await;
        let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
        call.refuse(&world.backend, status);
        let start = Running::start(world.start_config().await, &wiring);

        let started = tokio::time::timeout(PATIENCE, start).await.unwrap();
        let error = started.err().unwrap();
        assert_eq!(error.to_string(), failed, "{call:?} {status}: {error:#}");
    }
}

/// A refusal whose body isn't lexe.bot's own error, as a proxy's page that
/// may echo a signed address, is said by its status alone: the start waits
/// out a 502, then ends on a 403, and neither leaves any of the page in a
/// log line or in the error the start ends with.
#[tokio::test(flavor = "multi_thread")]
async fn a_proxys_page_is_said_nowhere() {
    let (lines, _logging) = Lines::capture();
    let world = World::new(HomeKind::Cloud).await;
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let marker = "sig=marker-7f3a";
    let page = format!("<html>Bad gateway for /v1/home/start?{marker}</html>");
    let backend = &world.backend;
    backend.refuse_starts_with_page(StatusCode::BAD_GATEWAY, &page);
    let start = Running::start(world.start_config().await, &wiring);

    // Once the start waits out the 502, its next try meets a 403.
    let refused = async {
        let waiting = |line: &String| line.ends_with("; trying again");
        while !lines.lines().iter().any(waiting) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        backend.refuse_starts_with_page(StatusCode::FORBIDDEN, &page);
    };
    let both = async { tokio::join!(start, refused) };
    let (ended, ()) = tokio::time::timeout(PATIENCE, both).await.unwrap();

    let error = format!("{:#}", ended.err().unwrap());
    let failed = "Failed to start with the backend: The backend answered 403 \
                  Forbidden";
    assert_eq!(error, failed);
    let lines = lines.lines();
    assert!(lines.iter().any(|line| line.contains("403")), "{lines:#?}");
    assert!(
        !lines.iter().any(|line| line.contains(marker)),
        "{lines:#?}"
    );
}

/// Starts `world`'s machine home, whose call of `what` fails for now, and
/// checks that it says `why` on its socket as it waits. Then, once `mend`
/// lets the call through, checks that the home starts, having logged one
/// line as the wait began and one as it ended.
async fn waits_out(world: &World, what: &str, why: &str, mend: impl Future) {
    let (lines, _logging) = Lines::capture();
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let start = Running::start(world.start_config().await, &wiring);
    tokio::pin!(start);

    // Polled first, the start binds its socket before it signs in, and the
    // socket answers once the wait begins.
    let said = tokio::select! {
        biased;
        started = &mut start => panic!("Started: {:?}", started.err()),
        said = Connection::open(&socket) => said.err().unwrap(),
    };
    let said = said.to_string();
    assert!(said.starts_with(&format!("Waiting: {why}")), "{said}");

    mend.await;
    let running = tokio::time::timeout(PATIENCE, start).await.unwrap();
    let running = running.unwrap();
    let lines = lines.lines();
    let waited = lines
        .iter()
        .filter(|line| line.contains(what))
        .collect::<Vec<_>>();
    assert_eq!(waited.len(), 2, "{lines:#?}");
    let began = format!("for {what} failed: ");
    assert!(waited[0].contains(&began), "{}", waited[0]);
    assert!(waited[0].ends_with("; trying again"), "{}", waited[0]);
    let ended = format!("Reached the backend for {what} again");
    assert!(waited[1].ends_with(&ended), "{}", waited[1]);
    running.stop().await;
}
