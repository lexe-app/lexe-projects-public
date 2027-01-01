//! The title an incognito chat's first turn may offer its device.

use super::*;
use crate::{incognito::Incognito, title::INSTRUCTION};

/// A cloud home whose model is in an enclave, which answers the chat with
/// `replies` and title requests with `titles`.
async fn start(
    world: &mut World,
    replies: impl IntoIterator<Item = Reply>,
    titles: impl IntoIterator<Item = Reply>,
) -> (ScriptedEndpoint, Running) {
    let (provider, running) = start_session_home(world, true, replies).await;
    provider.set_aside(test_utils::is_title);
    provider.push_aside(titles);
    (provider, running)
}

/// The next message of the person's in the chat of `run`, whose path so far
/// is `path`.
fn follow_up(run: &IncognitoRun, path: &[Node]) -> (IncognitoRun, Node) {
    let id = NodeId::from_rng(&mut SysRng::new());
    let user = Node {
        id,
        parent: path.last().map(|node| node.id),
        ..path[0].clone()
    };
    let run = IncognitoRun {
        turn: id,
        ..run.clone()
    };
    (run, user)
}

/// The first completed turn, here one that waited for an approval, offers
/// its title to the device that ran it alone. The model that writes it gets
/// the chat's own cache values, and the request is metered. The home saves
/// no title, and the chat's later turns offer none.
#[tokio::test]
async fn a_first_turn_offers_its_device_a_title() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (provider, running) = start(
        &mut world,
        [
            Reply::calls("quokka plan", &[PROBE_CALL]).with_usage(23, 5),
            Reply::text("quokka answer").with_usage(31, 6),
            Reply::text("quokka again").with_usage(37, 7),
        ],
        [Reply::text("\"Quokka title quokka.\"").with_usage(11, 3)],
    )
    .await;
    let home = &running.home;
    let mut owner = connect(&world, true).await;
    let mut other = connect(&world, true).await;
    assert!(capable(&mut owner).await);
    assert!(capable(&mut other).await);
    let before = Saved::read(&world, home);
    let (diagnostics, _capture) =
        test_utils::Lines::capture_at(tracing::Level::DEBUG);
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let chat = run.chat;
    other.send(ToHome::Watch { chat: Some(chat) }).await;
    let mut path = vec![user];
    run_path(&mut owner, &run, &path).await;
    let ended = outcome(&mut owner, &mut path).await;
    let IncognitoOutcome::Approval { call, receipt } = ended else {
        panic!("Expected an approval, got {ended:?}");
    };
    assert_eq!(provider.asides(), Vec::<Value>::new());

    approve(&mut owner, &run, &path, call, receipt).await;
    let (mut ended, mut titled) = (None, None);
    while ended.is_none() || titled.is_none() {
        match private_event(&mut owner).await {
            IncognitoEvent::Node { node, .. } => path.push(node),
            IncognitoEvent::Delta { .. } => (),
            IncognitoEvent::Finished { outcome, .. } => ended = Some(outcome),
            IncognitoEvent::Title { chat, turn, title } =>
                titled = Some((chat, turn, title)),
            _ => panic!("Expected a turn's events"),
        }
    }
    assert_eq!(ended, Some(IncognitoOutcome::Done));
    let title = "Quokka title quokka".to_owned();
    assert_eq!(titled, Some((chat, run.turn, title)));

    let asides = provider.asides();
    let [request] = &asides[..] else {
        panic!("Expected one title request");
    };
    assert_eq!(request["messages"][0]["content"], INSTRUCTION);
    assert_eq!(
        request["messages"][1]["content"],
        "The person wrote:\nprivate title and input\n\n\
         The answer began:\nquokka plan\n\nquokka answer"
    );
    let writer = home.tap.title_model().unwrap();
    assert_eq!(request["model"], writer.0);
    assert_eq!(request["prompt_cache_key"], "2a".repeat(16));
    assert_eq!(request["user_cache_secret"], "2b".repeat(32));

    let (run, user) = follow_up(&run, &path);
    path.push(user);
    run_path(&mut owner, &run, &path).await;
    let ended = outcome(&mut owner, &mut path).await;
    assert_eq!(ended, IncognitoOutcome::Done);
    ordinary(&mut owner, chat).await;
    ordinary(&mut other, chat).await;
    assert_eq!(provider.asides().len(), 1);

    assert_eq!(Saved::read(&world, home), before);
    no_private(&diagnostics);
    running.stop().await;
    assert_eq!(world.backend.log(), before.log);
    let usage = world.backend.usage().into_iter().flat_map(|u| u.models);
    let used = usage.fold((0, 0), |(input, output), (_, usage)| {
        (input + usage.input_tokens, output + usage.output_tokens)
    });
    assert_eq!(used, (23 + 31 + 37 + 11, 5 + 6 + 7 + 3));
}

/// A model that never answers with a title doesn't hold up the turn's end,
/// and the home lets go of what it asked with once the bound passes.
#[tokio::test]
async fn a_title_never_holds_up_the_turn() {
    let mut world = World::new(HomeKind::Cloud).await;
    let replies = [Reply::text("quokka answer")];
    let (provider, running) =
        start(&mut world, replies, [Reply::silent()]).await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(&world, home);

    let (run, user) = open_turn(home, world.device.writer);
    run_path(&mut device, &run, &[user]).await;
    finished(&mut device, IncognitoOutcome::Done).await;
    world
        .until("the title request", |_| {
            (provider.asides().len() == 1).then_some(())
        })
        .await;
    // The turn itself holds nothing any more.
    assert!(!home.in_use.working(Instant::now()));
    let private = home.incognito.as_ref().unwrap();
    assert!(private.reserve(run.chat).is_some());

    tokio::time::pause();
    tokio::time::advance(Incognito::TITLE_BOUND).await;
    tokio::time::resume();
    hung_up(&provider).await;
    ordinary(&mut device, run.chat).await;
    assert_eq!(Saved::read(&world, home), before);
    running.stop().await;
}

/// A stop, as a device sends when it ends the chat, and the loss of the
/// session each drop what a title is being made from.
#[tokio::test]
async fn an_ended_chat_drops_its_title() {
    for lost in [false, true] {
        let mut world = World::new(HomeKind::Cloud).await;
        let replies = [Reply::text("quokka answer")];
        let (provider, running) =
            start(&mut world, replies, [Reply::silent()]).await;
        let home = &running.home;
        let mut device = connect(&world, true).await;
        assert!(capable(&mut device).await);
        let before = Saved::read(&world, home);

        let (run, user) = open_turn(home, world.device.writer);
        run_path(&mut device, &run, &[user]).await;
        finished(&mut device, IncognitoOutcome::Done).await;
        world
            .until("the title request", |_| {
                (provider.asides().len() == 1).then_some(())
            })
            .await;
        match lost {
            true => drop(device),
            false => {
                stop(&mut device, &run).await;
                ordinary(&mut device, run.chat).await;
            }
        }
        hung_up(&provider).await;
        assert_eq!(Saved::read(&world, home), before);
        running.stop().await;
    }
}

/// A title request that fails, and an answer that is no title, offer
/// nothing and say nothing.
#[tokio::test]
async fn a_failed_title_is_silent() {
    for title in [
        Reply::Status(400, "quokka failure".to_owned()),
        Reply::text("\"\""),
        Reply::text("Quokka quokka").ended_for("length"),
    ] {
        let mut world = World::new(HomeKind::Cloud).await;
        let replies = [Reply::text("quokka answer"), Reply::text("Again")];
        let (provider, running) = start(&mut world, replies, [title]).await;
        let home = &running.home;
        let mut device = connect(&world, true).await;
        assert!(capable(&mut device).await);
        let before = Saved::read(&world, home);
        let (diagnostics, _capture) =
            test_utils::Lines::capture_at(tracing::Level::DEBUG);
        trace_probe("public diagnostic");

        let (run, user) = open_turn(home, world.device.writer);
        let mut path = vec![user];
        run_path(&mut device, &run, &path).await;
        outcome(&mut device, &mut path).await;
        let (run, user) = follow_up(&run, &path);
        path.push(user);
        run_path(&mut device, &run, &path).await;
        outcome(&mut device, &mut path).await;
        ordinary(&mut device, run.chat).await;
        assert_eq!(provider.asides().len(), 1);
        assert_eq!(Saved::read(&world, home), before);
        no_private(&diagnostics);
        running.stop().await;
    }
}

/// No model outside an enclave is asked for a title.
#[tokio::test]
async fn a_model_outside_an_enclave_titles_nothing() {
    let mut world = World::new(HomeKind::Machine).await;
    let replies = [Reply::text("quokka answer"), Reply::text("Again")];
    let (provider, running) = start(&mut world, replies, []).await;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let (run, user) = open_turn(&running.home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    outcome(&mut device, &mut path).await;
    let (run, user) = follow_up(&run, &path);
    path.push(user);
    run_path(&mut device, &run, &path).await;
    outcome(&mut device, &mut path).await;
    assert_eq!(provider.asides(), Vec::<Value>::new());
    running.stop().await;
}

/// Waits until `provider`'s silent title request is dropped.
async fn hung_up(provider: &ScriptedEndpoint) {
    let hung_up = tokio::time::timeout(PATIENCE, provider.hangups(1));
    hung_up.await.expect("The title request is dropped");
}
