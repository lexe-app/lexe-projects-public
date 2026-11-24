//! A start whose reads of the log are refused waits out a refusal for now,
//! reading on from the last record read, and ends at one for good.

use lexe_bot_core::{api::BotErrorKind, log::HomeKind};
use reqwest::StatusCode;

use super::*;
use crate::{cli::Connection, start::MachineFiles};

/// A start whose second page of the log is refused for a while, as past
/// the account's budget for reads or by a failing server, waits in the
/// process, saying why on a machine home's socket. Once reads are let
/// through it starts, having asked for no page twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_for_now_is_waited_out() {
    let rate_limited =
        (StatusCode::TOO_MANY_REQUESTS, BotErrorKind::RateLimited);
    let failing = (StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server);
    let cases = [
        (HomeKind::Machine, rate_limited),
        (HomeKind::Cloud, rate_limited),
        (HomeKind::Cloud, failing),
    ];
    for (kind, (status, error_kind)) in cases {
        let world = paged(kind).await;
        let socket = world.dir.path().join(MachineFiles::SOCKET);
        let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
        world.backend.refuse_reads(1, status, error_kind);
        let start = Running::start(world.start_config().await, &wiring);
        tokio::pin!(start);

        // Asked once three reads were refused, so it is waiting.
        let asked = async {
            world.backend.wait_refused_reads(3).await;
            match kind {
                HomeKind::Machine => Connection::open(&socket).await.err(),
                _ => None,
            }
        };
        let said = tokio::select! {
            started = &mut start => panic!("Started: {:?}", started.err()),
            said = asked => said,
        };
        if let Some(error) = said {
            let said = error.to_string();
            let why = "Waiting: the log can't be read for now: \
                       The backend answered 429 Too Many Requests";
            assert!(said.starts_with(why), "{said}");
        }

        world.backend.let_reads_through();
        let running = tokio::time::timeout(PATIENCE, start).await.unwrap();
        let reads = world.backend.answered_reads();
        assert_eq!(reads[..4], [0, 1, 2, 3], "{kind:?}: {reads:?}");
        running.unwrap().stop().await;
    }
}

/// A refusal that says the home or this lexebot is wrong still ends the
/// start at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_for_good_ends_the_start() {
    let refusals = [
        (StatusCode::BAD_REQUEST, BotErrorKind::Rejection),
        (StatusCode::GONE, BotErrorKind::AccountDeleted),
        (StatusCode::UPGRADE_REQUIRED, BotErrorKind::UpdateRequired),
    ];
    for (status, error_kind) in refusals {
        let world = paged(HomeKind::Cloud).await;
        let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
        world.backend.refuse_reads(1, status, error_kind);
        let start = Running::start(world.start_config().await, &wiring);

        let started = tokio::time::timeout(PATIENCE, start).await.unwrap();
        let error = started.err().unwrap();
        assert_eq!(error.to_string(), "Failed to read the log", "{error:#}");
        assert_eq!(world.backend.answered_reads(), [0], "{status}");
    }
}

/// A world whose log of 5 records a start reads in 4 pages, as each read
/// gives 2 records: the last one read, as the anchor, and one more.
async fn paged(kind: HomeKind) -> World {
    let mut world = World::new(kind).await;
    for name in ["B", "C", "D", "E"] {
        let home = HomeId::from_rng(&mut SysRng::new());
        world
            .device
            .add_home(&world.backend, home, HomeKind::Machine, name);
    }
    assert_eq!(world.backend.log().len(), 5);
    world.backend.page_reads(2);
    world
}
