//! The files a user attaches, put on the home's computer before the model
//! reads the message that carries them, at the paths its text names.

use lexe_bot_agent::{
    computer::ComputerError,
    test_utils::endpoint::{Reply, ScriptedEndpoint},
    uploads,
};
use lexe_bot_core::log::{self, BlobRef, MAX_ATTACHMENTS, Outcome};
use serde_json::Map;

use super::*;
use crate::plan;

/// A message's two attachments, of one name, are put at their two paths
/// before the model reads it, which gives each by its name, made safe as
/// for its path, and its path. Run again, the turn finds them there and
/// writes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn attachments_are_placed_where_the_model_reads() {
    let mut world = World::new(HomeKind::Machine).await;
    let replies = [Reply::text("Read both"), Reply::text("Again")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let first = helpers::attach(&world, "notes.txt", b"first");
    let second = helpers::attach(&world, "../../notes.txt", b"second!");
    let first_path = uploads::path(&first);
    let second_path = uploads::path(&second);
    assert_ne!(first_path, second_path);
    assert!(second_path.ends_with("/notes.txt"), "{second_path}");

    let chat = chat_id();
    let new = world.request(
        None,
        Request::NewChat {
            chat,
            text: "Read these".to_owned(),
            attachments: vec![first.clone(), second.clone()],
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        },
    );
    world.answered(new).await;
    assert_eq!(helpers::failure(&world, new), None);
    assert_eq!(world.computer.file(&first_path).unwrap(), b"first");
    assert_eq!(world.computer.file(&second_path).unwrap(), b"second!");
    assert_eq!(world.computer.writes(), 2);
    let text = format!(
        "Read these\n\n[Attached: notes.txt (text/plain, 5 bytes), saved at \
         {first_path}]\n\n[Attached: notes.txt (text/plain, 7 bytes), saved \
         at {second_path}]"
    );
    let asked = &endpoint.requests()[0]["messages"][1]["content"];
    // The files' lines come before the note of when the message was sent.
    let (said, sent) =
        asked.as_str().unwrap().split_once("\n\n[Sent ").unwrap();
    assert_eq!(said, text);
    let (sent, reminder) = sent.split_once('\n').unwrap();
    assert!(reminder.starts_with(OPENING_REMINDER));
    assert!(
        sent.ends_with("the person's time zone is not known]"),
        "{sent}"
    );

    let node = user_node(&world.model(), &chat, "Read these").unwrap();
    let again = world.request(Some(chat), Request::Regenerate { node });
    world.answered(again).await;
    assert_eq!(helpers::failure(&world, again), None);
    assert_eq!(endpoint.requests().len(), 2);
    assert_eq!(world.computer.writes(), 2);
    assert_eq!(world.backend.blob_reads(), 2);
    running.stop().await;
}

/// A new chat of files alone is titled by its first file's name, as a
/// device titles it while the log lacks the chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_of_files_alone_is_titled_by_its_first() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![say("Read both")]]).await;
    let first = helpers::attach(&world, " report.pdf ", b"first");
    let second = helpers::attach(&world, "notes.txt", b"second");
    let chat = chat_id();
    let new = world.request(
        None,
        Request::NewChat {
            chat,
            text: " \n".to_owned(),
            attachments: vec![first, second],
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        },
    );
    world.answered(new).await;
    let title = world.model().chat(&chat).unwrap().title.clone();
    assert_eq!(title, "report.pdf");
    running.stop().await;
}

/// A message sent while a turn runs has its attachment put on the computer
/// as the turn takes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_steers_attachment_is_placed() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![say("Hello")],
        vec![say("Thinking"), Step::Wait, say("Seen")],
    ];
    let (running, _) = world.start(scripts).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    world.answered(new).await;

    let first = world.send(chat, "first");
    let running_turn = [
        "user: hi",
        "assistant: Hello",
        "user: first",
        "assistant: Thinking",
    ];
    world.path_is(chat, &running_turn).await;
    let plan = helpers::attach(&world, "plan.txt", b"plan");
    let steer =
        helpers::send(&mut world, chat, "Also this", vec![plan.clone()]);
    world.answered(first).await;
    world.answered(steer).await;
    assert_eq!(helpers::failure(&world, steer), None);
    let tail = &path(&world.model(), &chat)[4..];
    assert_eq!(tail, ["user: Also this", "assistant: Seen"]);
    assert_eq!(world.computer.file(uploads::path(&plan)).unwrap(), b"plan");
    running.stop().await;
}

/// A message whose attachment can't be put on the computer ends its turn
/// with why, naming the file, and the model isn't called on it: a blob
/// the backend lacks, one whose bytes aren't what its hash names, one the
/// read budget refuses, and a write the computer refuses. Run again, the
/// turn tries again.
#[tokio::test(flavor = "multi_thread")]
async fn an_unplaced_attachment_ends_its_turn() {
    let mut world = World::new(HomeKind::Machine).await;
    let scripts = vec![vec![say("Hello")], vec![say("Read it")]];
    let (running, _) = world.start(scripts).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    world.answered(new).await;
    let (missing, wrong, budget, refused) = (
        helpers::missing(&world, "missing.txt", b"missing"),
        helpers::attach(&world, "wrong.txt", b"wrong"),
        helpers::attach(&world, "budget.txt", b"budget"),
        helpers::attach(&world, "refused.txt", b"refused"),
    );
    let other = world.account.log_key().seal_blob(&mut SysRng::new(), b"o");
    world.backend.put_blob(wrong.hash, other.unwrap().data);
    let cases = [
        (
            missing,
            "Couldn't put missing.txt on the computer. The file's upload \
             didn't finish, or the account was reset after the file was \
             sent, so lexe.bot's server doesn't have the file",
        ),
        (
            wrong,
            "Couldn't put wrong.txt on the computer. The file that \
             lexe.bot's server sent doesn't match the attached file",
        ),
        (
            budget,
            "Couldn't put budget.txt on the computer. The account has \
             reached its download limit for now. Try again later",
        ),
        (
            refused.clone(),
            "Couldn't put refused.txt on the computer. The computer refused \
             to save the file. Reason: No space left on device",
        ),
    ];
    let mut expected = vec!["user: hi".to_owned(), "assistant: Hello".into()];
    for (attachment, why) in cases {
        let name = attachment.name.clone().unwrap();
        match name.as_str() {
            "budget.txt" => world.backend.refuse_blob_reads(1),
            "refused.txt" => world.computer.refuse_writes(Some(
                ComputerError::Other("No space left on device".to_owned()),
            )),
            _ => (),
        }
        let sent = helpers::send(&mut world, chat, &name, vec![attachment]);
        world.answered(sent).await;
        assert_eq!(helpers::failure(&world, sent).as_deref(), Some(why));
        expected.push(format!("user: {name}"));
        assert_eq!(path(&world.model(), &chat), expected);
        world.computer.refuse_writes(None);
    }
    assert_eq!(world.computer.writes(), 0);

    // Run again, the last message's turn puts its file there.
    let node = user_node(&world.model(), &chat, "refused.txt").unwrap();
    let again = world.request(Some(chat), Request::Regenerate { node });
    world.answered(again).await;
    assert_eq!(helpers::failure(&world, again), None);
    let placed = world.computer.file(uploads::path(&refused));
    assert_eq!(placed.unwrap(), b"refused");
    expected.push("assistant: Read it".to_owned());
    assert_eq!(path(&world.model(), &chat), expected);
    running.stop().await;
}

/// A home without a computer refuses a message's attachment with words
/// that say what would open it, and the model isn't called on it.
#[tokio::test(flavor = "multi_thread")]
async fn an_attachment_without_a_computer_is_refused_with_words() {
    let mut world = World::without_computer().await;
    let (running, _) = world.start(vec![vec![say("Never")]]).await;
    chat_only::vouch(&running, None);
    let notes = helpers::attach(&world, "notes.txt", b"notes");
    let chat = chat_id();
    let new = world.request(
        None,
        Request::NewChat {
            chat,
            text: "Read this".to_owned(),
            attachments: vec![notes],
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        },
    );
    world.answered(new).await;
    let why = "Couldn't open notes.txt: without a computer, lexe.bot can't \
               open attachments. Send your message without it, or start \
               the plan to give your agent a computer.";
    assert_eq!(helpers::failure(&world, new).as_deref(), Some(why));
    world.path_is(chat, &["user: Read this"]).await;
    running.stop().await;
}

/// A message sent while a turn runs whose attachment can't be put on the
/// computer stays on the path, and the turn ends after it with why.
#[tokio::test(flavor = "multi_thread")]
async fn an_unplaced_steer_ends_the_turn_after_its_message() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Thinking"), Step::Wait, say("Never")]];
    let (running, _) = world.start(scripts).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    let running_turn = ["user: hi", "assistant: Thinking"];
    world.path_is(chat, &running_turn).await;
    let missing = helpers::missing(&world, "missing.txt", b"missing");
    let steer = helpers::send(&mut world, chat, "Also this", vec![missing]);
    world.answered(new).await;
    world.answered(steer).await;
    let why = "Couldn't put missing.txt on the computer. The file's upload \
               didn't finish, or the account was reset after the file was \
               sent, so lexe.bot's server doesn't have the file";
    assert_eq!(helpers::failure(&world, new).as_deref(), Some(why));
    assert_eq!(helpers::failure(&world, steer).as_deref(), Some(why));
    let kept = ["user: hi", "assistant: Thinking", "user: Also this"];
    world.path_is(chat, &kept).await;
    running.stop().await;
}

/// A message of more files than one may carry is refused at once, in a
/// device's words for it, and none of its files is fetched: a new chat's
/// first, a message that opens a turn, and one sent while a turn runs,
/// which goes on to take the next, of as many files as one may carry.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_of_too_many_files_is_refused() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![say("Hello")],
        vec![say("Thinking"), Step::Wait, say("Seen")],
    ];
    let (running, _) = world.start(scripts).await;
    let too_many = (0..=MAX_ATTACHMENTS)
        .map(|n| helpers::attach(&world, &format!("{n}.txt"), b"file"))
        .collect::<Vec<_>>();
    let most = too_many[..MAX_ATTACHMENTS].to_vec();
    let why = Some(log::too_many_files());

    let unmade = chat_id();
    let new = world.request(
        None,
        Request::NewChat {
            chat: unmade,
            text: "Read these".to_owned(),
            attachments: too_many.clone(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        },
    );
    world.answered(new).await;
    assert_eq!(helpers::failure(&world, new), why);
    assert!(world.model().chat(&unmade).is_none());

    let chat = chat_id();
    let hi = world.new_chat(chat, "hi");
    world.answered(hi).await;
    let opens = helpers::send(&mut world, chat, "Read these", too_many.clone());
    world.answered(opens).await;
    assert_eq!(helpers::failure(&world, opens), why);

    let first = world.send(chat, "first");
    let running_turn = [
        "user: hi",
        "assistant: Hello",
        "user: first",
        "assistant: Thinking",
    ];
    world.path_is(chat, &running_turn).await;
    let steer = helpers::send(&mut world, chat, "Also these", too_many);
    world.answered(steer).await;
    assert_eq!(helpers::failure(&world, steer), why);
    assert_eq!(world.backend.blob_reads(), 0);

    let steer = helpers::send(&mut world, chat, "Read these", most);
    world.answered(first).await;
    world.answered(steer).await;
    assert_eq!(helpers::failure(&world, steer), None);
    let tail = &path(&world.model(), &chat)[2..];
    let ran = [
        "user: first",
        "assistant: Thinking",
        "user: Read these",
        "assistant: Seen",
    ];
    assert_eq!(tail, ran);
    assert_eq!(world.computer.writes(), MAX_ATTACHMENTS);
    running.stop().await;
}

/// A message of more files than one may carry, sent while a turn waits at
/// its gate, is refused at once and leaves the gate waiting for its
/// approval, which still opens it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_of_too_many_files_at_a_gate_is_refused() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![gated("c1", "rm a.txt")], vec![say("Removed")]];
    let (running, _) = world.start(scripts).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "remove a.txt");
    let gate = ["user: remove a.txt", "call c1 (gated)"];
    world.path_is(chat, &gate).await;
    Watcher::new(&running, chat)
        .until_run(RunState::WaitingApproval)
        .await;
    assert!(!plan::goes_on(&world.model(), &chat));

    let too_many = (0..=MAX_ATTACHMENTS)
        .map(|n| helpers::attach(&world, &format!("{n}.txt"), b"file"))
        .collect::<Vec<_>>();
    let sent = helpers::send(&mut world, chat, "Read these", too_many);
    world.answered(sent).await;
    assert_eq!(helpers::failure(&world, sent), Some(log::too_many_files()));
    let model = world.model();
    assert_eq!(path(&model, &chat), gate);
    assert!(model.running(&chat));
    assert!(!plan::goes_on(&model, &chat));
    assert_eq!(world.backend.blob_reads(), 0);

    let call = head(&model, &chat).unwrap();
    world.approve(chat, call, true);
    world.answered(new).await;
    assert_eq!(helpers::failure(&world, new), None);
    let ran = ["allowed", "result c1: ran rm a.txt", "assistant: Removed"];
    world.path_is(chat, &[&gate[..], &ran[..]].concat()).await;
    running.stop().await;
}

pub(super) mod helpers {
    use super::*;

    /// An attachment of `data` named `name`, which the backend lacks.
    pub(super) fn missing(world: &World, name: &str, data: &[u8]) -> BlobRef {
        sealed(world, name, data).0
    }

    /// An attachment of `data` named `name`, uploaded as a device does.
    pub(crate) fn attach(world: &World, name: &str, data: &[u8]) -> BlobRef {
        let (attachment, sealed) = sealed(world, name, data);
        world.backend.put_blob(attachment.hash, sealed);
        attachment
    }

    /// An attachment of `data` named `name`, and its sealed blob. Sealing
    /// draws a fresh key, so each call gives another hash.
    fn sealed(world: &World, name: &str, data: &[u8]) -> (BlobRef, Vec<u8>) {
        let key = world.account.log_key();
        let sealed = key.seal_blob(&mut SysRng::new(), data).unwrap();
        let attachment = BlobRef {
            hash: sealed.hash,
            name: Some(name.to_owned()),
            media_type: "text/plain".to_owned(),
            size: data.len() as u64,
            rest: Map::new(),
        };
        (attachment, sealed.data)
    }

    /// Sends `text` with `attachments` to `chat`.
    pub(super) fn send(
        world: &mut World,
        chat: ChatId,
        text: &str,
        attachments: Vec<BlobRef>,
    ) -> RecordRef {
        let text = text.to_owned();
        world.request(
            Some(chat),
            Request::Send {
                text,
                attachments,
                tz: None,
                after_stop: None,
                continues: false,
            },
        )
    }

    /// Why request `re` failed, if its ack says it did.
    pub(super) fn failure(world: &World, re: RecordRef) -> Option<String> {
        let records = test_utils::records(&world.backend, &world.account);
        records.into_iter().find_map(|record| match record.body {
            Body::Ack {
                re: of,
                outcome: Outcome::Failed { message },
                ..
            } if of == re => Some(message),
            _ => None,
        })
    }
}
