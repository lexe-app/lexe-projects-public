//! The free tier's day's credits: a wake of the cloud home spends them only
//! on a client that can start the home without its computer, a new chat
//! goes past a cloud home they can't wake, and a pause for want of a
//! sign-in has a token minted at once.

use lexe_bot_core::api::{FreePause, TrialStatus};

use super::*;
use crate::desktop_view::{DesktopClosed, DesktopViewEvent, LOOK_EVERY};

/// The free tier's day of 100 credits, with `used_micro` of them used,
/// paused for `paused` if it is.
fn day(used_micro: i64, paused: Option<FreePause>) -> FreeStatus {
    FreeStatus {
        daily_micro: 100_000,
        used_micro,
        resets_at: 1_794_614_400,
        paused,
        trial: TrialStatus::default(),
    }
}

/// A device of `config`, signed up to an account on the free tier whose
/// day is `day`, with a balance of `balance_micro`, which is what its
/// cloud computer may spend; once the device shows that credit.
async fn free_account(
    config: Config,
    day: FreeStatus,
    balance_micro: i64,
) -> (Client, Arc<TestPlatform>, Watch, HomeId) {
    let (client, platform) = client_with(config);
    {
        let mut servers = platform.servers();
        servers.balance_micro = balance_micro;
        servers.spendable_micro = Some(balance_micro);
        servers.free = Some(day);
    }
    let (client, platform, mut watch) = sign_up_shown(client, platform).await;
    let home = cloud_home(&platform).await;
    let read = |w: &Watch| w.credits.as_ref().is_some_and(|c| c.free.is_some());
    watch.until("the free tier's credit", read).await;
    (client, platform, watch, home)
}

/// A send to a new chat.
fn send(text: &str) -> Intent {
    Intent::Send {
        chat: None,
        text: text.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    }
}

const FAST_READS: usize = 9;

/// End a turn just after a poll and wait for the next read. Return
/// its index so the test can check when the following reads came.
async fn end_turn(
    client: &Client,
    platform: &TestPlatform,
    home: HomeId,
    no_credit: bool,
) -> usize {
    let writer = Writer::of(client);
    client.dispatch(send("Hi"));
    servers_hold(platform, "a pending turn", |s| {
        writer.read(s).pending(&home).count() == 1
    })
    .await;
    homes_polled(platform).await;
    let first = {
        let mut servers = platform.servers();
        if no_credit {
            servers.free = Some(day(100_000, None));
            servers.spendable_micro = Some(0);
            servers.balance_micro = 0;
        }
        writer.answer(&mut servers, home);
        servers.poll_times_ms.len()
    };
    servers_hold(platform, "the read after the turn", |s| {
        s.poll_times_ms.len() > first
    })
    .await;
    let servers = platform.servers();
    let times = &servers.poll_times_ms;
    let gap = times[first] - times[first - 1];
    assert!(gap < (Ctx::HOMES_POLL / 3).as_millis() as u64);
    first
}

/// On the paused clock the immediate read is followed by nine short
/// intervals, then an ordinary one.
async fn check_charge_reads(platform: &TestPlatform, first: usize) {
    let last = first + FAST_READS;
    servers_hold(platform, "the ordinary poll", |s| {
        s.poll_times_ms.len() > last + 1
    })
    .await;
    let servers = platform.servers();
    let times = &servers.poll_times_ms;
    let ordinary = Ctx::HOMES_POLL.as_millis() as u64;
    for pair in times[first..=last].windows(2) {
        assert!((ordinary / 3..ordinary).contains(&(pair[1] - pair[0])));
    }
    assert!(times[last + 1] - times[last] >= ordinary);
}

#[tokio::test(start_paused = true)]
async fn a_reply_brings_the_next_charge_to_the_composer() {
    let (client, platform, mut watch, home) =
        free_account(without_computer(), day(80_000, None), 1).await;
    let first = end_turn(&client, &platform, home, false).await;
    homes_polled(&platform).await;
    platform.servers().free = Some(day(95_000, None));
    watch
        .until("the low credit warning", |w| {
            w.credits
                .as_ref()
                .and_then(|c| c.summary.as_ref())
                .is_some_and(|summary| summary.standing == CreditsStanding::Low)
        })
        .await;
    check_charge_reads(&platform, first).await;
}

#[tokio::test(start_paused = true)]
async fn a_second_reply_renews_fast_reads_past_the_first_charge() {
    let (client, platform, _watch, home) =
        free_account(without_computer(), day(80_000, None), 1).await;
    let first = end_turn(&client, &platform, home, false).await;
    let second = end_turn(&client, &platform, home, false).await;
    assert!(second <= first + FAST_READS);

    // The first charge arrives while the second is still outstanding.
    platform.servers().free = Some(day(85_000, None));
    check_charge_reads(&platform, second).await;
}

#[tokio::test(start_paused = true)]
async fn no_credit_interrupts_even_a_short_poll_wait() {
    let (client, platform, mut watch, home) =
        free_account(without_computer(), day(80_000, None), 1).await;
    let first = end_turn(&client, &platform, home, false).await;
    let refused = end_turn(&client, &platform, home, true).await;
    assert!(refused <= first + FAST_READS);
    watch
        .until("out of credit", |w| {
            w.credits
                .as_ref()
                .is_some_and(|c| credit_reason(c).is_some())
        })
        .await;
}

/// With the day's credits left and no balance, a send wakes the cloud home
/// without its computer, as lexe.bot picks.
#[tokio::test(start_paused = true)]
async fn the_days_credits_wake_the_cloud_home_without_its_computer() {
    let (client, platform, watch, _) =
        free_account(without_computer(), day(38_000, None), 0).await;
    assert_eq!(credit_reason(watch.credits.as_ref().unwrap()), None);
    client.dispatch(send("Hi"));
    let started =
        async || !platform.servers().provisioned_without_computer.is_empty();
    poll_until("the home without its computer", started).await;

    let servers = platform.servers();
    assert_eq!(servers.refused_wakes, 0);
    assert!(servers.provisioned.is_empty());
}

/// A device that can't start the cloud home without its computer wakes it
/// on none of the day's credits, which lexe.bot would refuse: it shows the
/// home can't wake, a new chat goes to the person's own computer, and a
/// focus wakes nothing. The user's own wake asks all the same, and is
/// refused.
#[tokio::test(start_paused = true)]
async fn only_a_device_that_may_wakes_on_the_days_credits() {
    let (client, platform, mut watch, home) =
        free_account(config(), day(38_000, None), 0).await;
    let writer = Writer::of(&client);
    let laptop = machine_home(&platform, &writer, "Laptop", false);
    watch.until("the laptop", shows(laptop)).await;
    let (new_chat_home, cannot_wake) = client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        (
            account.state.new_chat_home(),
            account.state.cannot_wake(&home),
        )
    });
    assert_eq!(new_chat_home, Some(laptop));
    assert!(cannot_wake);
    let wakes = || {
        let servers = platform.servers();
        (servers.refused_wakes, servers.wakes)
    };
    for _ in 0..3 {
        client.dispatch(Intent::Focus { chat: None });
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(wakes(), (0, 0));

    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    poll_until("the refused wake", async || wakes() == (1, 0)).await;
    assert!(platform.servers().provisioned_without_computer.is_empty());
}

/// With the day's credits left and no balance, the cloud home would wake
/// without the computer that its desktop runs on, so a view of the desktop
/// closes at once and wakes nothing.
#[tokio::test]
async fn the_desktop_closes_on_a_home_without_its_computer() {
    let (client, platform, _watch, home) =
        free_account(without_computer(), day(38_000, None), 0).await;
    let view = client.desktop_view(&home.to_string());
    let closed = DesktopViewEvent::Closed {
        cause: DesktopClosed::WithoutComputer,
        why: "On free credits, Cloud runs without its computer, so it has no \
              desktop. A computer comes with the plan."
            .to_owned(),
    };
    assert_eq!(view.next().await, closed);
    tokio::time::sleep(LOOK_EVERY * 5).await;
    let servers = platform.servers();
    let wakes = (servers.refused_wakes, servers.wakes);
    assert_eq!((wakes, servers.computerless_wakes), ((0, 0), 0));
    assert!(servers.provisioned_without_computer.is_empty());
}

/// Once a balance pays for the cloud computer, as after the plan starts, a
/// home online without its computer still has no desktop. So a view of it
/// closes at once, saying the desktop comes with the next wake, and wakes
/// nothing.
#[tokio::test]
async fn the_desktop_waits_for_the_next_wake_once_a_balance_pays() {
    let (client, platform, mut watch, home) =
        free_account(without_computer(), day(38_000, None), 0).await;
    let mut greeting = FakeLexebot::greeting();
    if let ToClient::Status {
        computer,
        no_computer,
        ..
    } = &mut greeting[0]
    {
        *computer = ComputerState::Absent;
        *no_computer = true;
    }
    lexebot_greets(&platform, &client, home, greeting);
    client.dispatch(send("Hi"));
    watch.until("online", online(home)).await;

    {
        let mut servers = platform.servers();
        servers.balance_micro = 2_400_000;
        servers.spendable_micro = Some(2_400_000);
    }
    let paid = |w: &Watch| {
        w.credits
            .as_ref()
            .is_some_and(|c| c.balance_micro == 2_400_000)
    };
    watch.until("the balance", paid).await;
    let wakes = {
        let servers = platform.servers();
        (servers.refused_wakes, servers.wakes)
    };
    let view = client.desktop_view(&home.to_string());
    let closed = DesktopViewEvent::Closed {
        cause: DesktopClosed::ComputerAtNextWake,
        why: "Cloud is still running without its computer, so it has no \
              desktop yet. Cloud goes to sleep within a few minutes of \
              finishing its replies, and the desktop comes when Cloud next \
              wakes."
            .to_owned(),
    };
    assert_eq!(view.next().await, closed);
    tokio::time::sleep(LOOK_EVERY * 5).await;
    let servers = platform.servers();
    assert_eq!((servers.refused_wakes, servers.wakes), wakes);
    assert_eq!(servers.provisioned_without_computer.len(), 1);
    assert!(servers.provisioned.is_empty());
}

/// Once the day's credits and the balance are spent, nothing wakes, and the
/// credit says why.
#[tokio::test(start_paused = true)]
async fn at_the_days_limit_nothing_wakes() {
    let (client, platform, watch, _) =
        free_account(without_computer(), day(100_000, None), 0).await;
    let credits = watch.credits.as_ref().unwrap();
    assert_eq!(credit_reason(credits), Some(WhyOut::DaySpent));
    client.dispatch(send("Hi"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let servers = platform.servers();
    assert_eq!((servers.refused_wakes, servers.wakes), (0, 0));
    assert!(servers.provisioned_without_computer.is_empty());
}

/// A trial's balance pays for the cloud computer, so a wake starts it with
/// its computer, whatever is left of the day.
#[tokio::test(start_paused = true)]
async fn a_balance_wakes_the_computer() {
    let (client, platform, _watch, _) =
        free_account(without_computer(), day(100_000, None), 2_400_000).await;
    client.dispatch(send("Hi"));
    provisioned(&platform, 1).await;
    assert!(platform.servers().provisioned_without_computer.is_empty());
}

/// A read that finds the day paused for want of a sign-in shows nothing of
/// it, and has a token minted at once, which ends the pause, then reads the
/// credit again.
#[tokio::test(start_paused = true)]
async fn a_sign_in_pause_mints_a_token_at_once() {
    let (_client, platform, mut watch, _) =
        free_account(config(), day(38_000, None), 0).await;
    let asked = token_asks(&platform);
    let reads = account_reads(&platform);
    platform.servers().free = Some(day(38_000, Some(FreePause::SignIn)));
    let shown = Cell::new(false);
    let read_after = |w: &Watch| {
        shown.set(shown.get() || paused(w));
        account_reads(&platform) >= reads + 3
    };
    watch.until("reads after the mint", read_after).await;
    assert!(!shown.get());
    assert_eq!(token_asks(&platform), asked + 1);
    assert_eq!(platform.servers().free.as_ref().unwrap().paused, None);
    let summary = watch.credits.as_ref().unwrap().summary.as_ref().unwrap();
    assert_eq!((summary.left, summary.saved), (62, 0));
}

/// A mint for the pause that fails fails the read, so the credit shown
/// stays as it was, and the token cached still serves the account's other
/// requests; the next read of the account mints again, which ends the
/// pause.
#[tokio::test(start_paused = true)]
async fn a_failed_mint_fails_the_read() {
    let (client, platform, mut watch, _) =
        free_account(config(), day(38_000, None), 0).await;
    let asked = token_asks(&platform);
    {
        let mut servers = platform.servers();
        let error = ErrorResponse::new(BotErrorKind::Server, "Failed");
        servers.refuse_on = Some(("/v1/auth", 500, error));
        servers.free = Some(day(38_000, Some(FreePause::SignIn)));
    }
    let shown = Cell::new(false);
    let failed = |w: &Watch| {
        shown.set(shown.get() || paused(w));
        token_asks(&platform) > asked
    };
    watch.until("a failed mint", failed).await;
    assert_eq!(credit_reason(watch.credits.as_ref().unwrap()), None);

    // The history's page goes on the token cached.
    client.dispatch(Intent::OpenCredits);
    let read = |w: &Watch| {
        shown.set(shown.get() || paused(w));
        w.credit_history.as_ref().is_some_and(|h| !h.loading)
    };
    watch.until("the history", read).await;
    assert_eq!(watch.credit_history.as_ref().unwrap().error, None);

    // The next read of the account mints again.
    let again = |w: &Watch| {
        shown.set(shown.get() || paused(w));
        token_asks(&platform) > asked + 1
    };
    watch.until("the next read's mint", again).await;

    platform.servers().refuse_on = None;
    let ended = |w: &Watch| {
        shown.set(shown.get() || paused(w));
        let servers = platform.servers();
        servers
            .free
            .as_ref()
            .is_some_and(|free| free.paused.is_none())
    };
    watch.until("the pause ended", ended).await;
    assert!(!shown.get());
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
}

/// A pause that stays after a mint that worked shows why, and no read
/// mints for it again; the credit history's first page then takes what it
/// finds too.
#[tokio::test(start_paused = true)]
async fn a_pause_that_outlasts_its_mint_shows() {
    let (client, platform, mut watch, _) =
        free_account(config(), day(38_000, None), 0).await;
    let asked = token_asks(&platform);
    {
        let mut servers = platform.servers();
        servers.sign_in_pause_stays = true;
        servers.free = Some(day(38_000, Some(FreePause::SignIn)));
    }
    watch.until("paused", paused).await;
    let credits = watch.credits.as_ref().unwrap();
    let words = "Your free credits were paused while you were away.";
    assert_eq!(credits.why_out_message.as_deref(), Some(words));
    let summary = credits.summary.as_ref().unwrap();
    assert_eq!(
        summary.standing,
        CreditsStanding::Out {
            why: WhyOut::SignIn
        }
    );
    assert_eq!(summary.action, CreditsAction::None);
    assert_eq!(summary.refill, None);

    let reads = account_reads(&platform);
    poll_until("more reads", async || account_reads(&platform) >= reads + 3)
        .await;
    assert_eq!(token_asks(&platform), asked + 1);

    // The history's first page takes the credit it finds, as the mint got a
    // token.
    {
        let mut servers = platform.servers();
        servers.hold_homes = true;
        servers.balance_micro = 5_000;
        servers.spendable_micro = Some(5_000);
    }
    client.dispatch(Intent::OpenCredits);
    watch.until("the page's credit", shows_balance(5_000)).await;
}

/// Reads while a mint for the pause is under way take nothing of what they
/// find, and mint nothing more: a read beside the homes' poll, which waits
/// on the mint, and the credit history's first page. The mint then ends
/// the pause.
#[tokio::test(start_paused = true)]
async fn reads_during_the_mint_take_nothing() {
    let (client, platform, mut watch, _) =
        free_account(config(), day(38_000, None), 0).await;
    let asked = token_asks(&platform);
    {
        let mut servers = platform.servers();
        servers.hold_bot_auth = true;
        servers.free = Some(day(38_000, Some(FreePause::SignIn)));
    }
    servers_hold(&platform, "the mint", minting).await;
    let shown = Cell::new(false);
    let reads = account_reads(&platform);
    client.dispatch(Intent::CheckPayment);
    let read = |w: &Watch| {
        shown.set(shown.get() || paused(w));
        account_reads(&platform) > reads
    };
    watch.until("a read beside the poll", read).await;
    client.dispatch(Intent::OpenCredits);
    let paged = |w: &Watch| {
        shown.set(shown.get() || paused(w));
        w.credit_history.as_ref().is_some_and(|h| !h.loading)
    };
    watch.until("the history", paged).await;

    platform.servers().hold_bot_auth = false;
    let ended = |w: &Watch| {
        shown.set(shown.get() || paused(w));
        let read = account_reads(&platform) > reads + 3;
        let servers = platform.servers();
        read && servers.free.as_ref().is_some_and(|f| f.paused.is_none())
    };
    watch.until("reads after the mint", ended).await;
    assert!(!shown.get());
    assert_eq!(token_asks(&platform), asked + 1);
}

/// A mint for the pause that fails while a read waits on it leaves the
/// next read to mint again.
#[tokio::test(start_paused = true)]
async fn a_mint_that_fails_with_a_read_meanwhile_is_asked_again() {
    let (client, platform, mut watch, _) =
        free_account(config(), day(38_000, None), 0).await;
    let asked = token_asks(&platform);
    {
        let mut servers = platform.servers();
        servers.hold_bot_auth = true;
        servers.free = Some(day(38_000, Some(FreePause::SignIn)));
    }
    servers_hold(&platform, "the mint", minting).await;
    let reads = account_reads(&platform);
    client.dispatch(Intent::CheckPayment);
    poll_until("a read beside the poll", async || {
        account_reads(&platform) > reads
    })
    .await;
    {
        let mut servers = platform.servers();
        let error = ErrorResponse::new(BotErrorKind::Server, "Failed");
        servers.refuse_on = Some(("/v1/auth", 500, error));
        servers.hold_bot_auth = false;
    }
    poll_until("a mint again", async || token_asks(&platform) > asked + 1)
        .await;

    platform.servers().refuse_on = None;
    let ended = |w: &Watch| {
        w.credits
            .as_ref()
            .and_then(|c| c.summary.as_ref())
            .is_some_and(|summary| summary.left == 62 && summary.saved == 0)
    };
    watch.until("the pause ended", ended).await;
}

/// After a mint that worked, a read that fails leaves the pause to show at
/// the next read, which mints nothing more.
#[tokio::test(start_paused = true)]
async fn a_failed_read_after_the_mint_mints_no_more() {
    let (_client, platform, mut watch, _) =
        free_account(config(), day(38_000, None), 0).await;
    let asked = token_asks(&platform);
    {
        let mut servers = platform.servers();
        servers.hold_bot_auth = true;
        servers.sign_in_pause_stays = true;
        servers.free = Some(day(38_000, Some(FreePause::SignIn)));
    }
    servers_hold(&platform, "the mint", minting).await;
    let reads = account_reads(&platform);
    {
        let mut servers = platform.servers();
        let error = ErrorResponse::new(BotErrorKind::Server, "Failed");
        servers.refuse_on = Some(("/v1/account", 500, error));
        servers.hold_bot_auth = false;
    }
    poll_until("the read after the mint", async || {
        account_reads(&platform) > reads
    })
    .await;

    platform.servers().refuse_on = None;
    watch.until("paused", paused).await;
    let reads = account_reads(&platform);
    poll_until("more reads", async || account_reads(&platform) >= reads + 3)
        .await;
    assert_eq!(token_asks(&platform), asked + 1);
}

/// A lock while a mint for the pause is under way leaves the next session
/// to mint for it afresh, once.
#[tokio::test(start_paused = true)]
async fn a_lock_during_the_mint_leaves_the_next_session_to_mint() {
    let (client, platform, mut watch, _) =
        free_account(config(), day(38_000, None), 0).await;
    {
        let mut servers = platform.servers();
        servers.hold_bot_auth = true;
        servers.sign_in_pause_stays = true;
        servers.free = Some(day(38_000, Some(FreePause::SignIn)));
    }
    servers_hold(&platform, "the mint", minting).await;
    lock_unread(&client, &mut watch, &platform).await;
    {
        let mut servers = platform.servers();
        servers.hold_bot_auth = false;
        servers.hold_homes = false;
    }

    // The session's own state starts with no mint, so the pause shows only
    // once a mint of this session worked.
    unlock(&client);
    watch.until("paused", paused).await;
    let asked = token_asks(&platform);
    let reads = account_reads(&platform);
    poll_until("more reads", async || account_reads(&platform) >= reads + 3)
        .await;
    assert_eq!(token_asks(&platform), asked);
}

/// A day of no credits reads as no free tier: nothing counts it or waits
/// for it, and an account with no balance reads as one without a plan.
#[tokio::test(start_paused = true)]
async fn a_day_of_no_credits_is_no_free_tier() {
    let (client, platform) = client_with(config());
    {
        let mut servers = platform.servers();
        servers.balance_micro = 0;
        servers.spendable_micro = Some(0);
        servers.free = Some(FreeStatus {
            daily_micro: 0,
            ..day(0, None)
        });
    }
    let (_client, _platform, mut watch) = sign_up_shown(client, platform).await;
    watch.until("the credit", |w| w.credits.is_some()).await;
    let credits = watch.credits.as_ref().unwrap();
    assert_eq!(credits.free, None);
    assert_eq!(credit_reason(credits), Some(WhyOut::NoPlan));
}

/// A wake whose host goes to sleep while it boots reads the pool it ran
/// on: with its computer, a balance spent shows the hold, and the home
/// asleep; without it, the day's credits left show that lexe.cloud gave up
/// on the host, though the balance is spent.
#[tokio::test(start_paused = true)]
async fn an_unbooted_wake_reads_its_own_pool() {
    for without in [false, true] {
        let balance = if without { 0 } else { 2_400_000 };
        let (client, platform, mut watch, home) =
            free_account(without_computer(), day(38_000, None), balance).await;
        platform.servers().place_after = Some(u32::MAX);
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        let booting = HomeState::Waking {
            step: WakeStep::Booting,
        };
        watch.until("booting", state_is(home, booting)).await;

        // The balance is spent, the day's credits are not, and the home
        // goes to sleep.
        {
            let mut servers = platform.servers();
            servers.balance_micro = 0;
            servers.spendable_micro = Some(0);
            servers.place_after = None;
            servers.asleep = true;
            servers.service_only = None;
        }
        let shown =
            shown_until(&mut watch, home, |s| failed(s) || asleep(s)).await;
        let ended = match without {
            true => HomeState::Failed {
                error: ErrorView::host_never_started(),
            },
            false => HomeState::Asleep,
        };
        assert_eq!(shown.last(), Some(&ended), "{without}: {shown:?}");
    }
}

/// Whether a mint of lexe.bot's token is held.
fn minting(servers: &Servers) -> bool {
    servers.held.iter().any(|url| url == BOT_AUTH_URL)
}

/// The credit shows the day paused for want of a sign-in.
fn paused(watch: &Watch) -> bool {
    let why = watch.credits.as_ref().and_then(credit_reason);
    why == Some(WhyOut::SignIn)
}

/// How many reads of the account lexe.bot was asked for.
fn account_reads(platform: &TestPlatform) -> usize {
    let servers = platform.servers();
    let read = |url: &&String| *url == "http://bot.test/v1/account";
    servers.urls.iter().filter(read).count()
}
