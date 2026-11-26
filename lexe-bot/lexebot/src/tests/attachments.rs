//! The files a user attaches, put on the home's computer before the model
//! reads the message that carries them, at the paths its text names.

use lexe_bot_agent::{
    computer::ComputerError,
    test_utils::endpoint::{Reply, ScriptedEndpoint},
    uploads,
};
use lexe_bot_core::log::{BlobRef, Outcome};
use serde_json::{Map, json};

use super::*;

/// A message's two attachments, of one name, are put at their two paths
/// before the model reads it, which names them. Run again, the turn finds
/// them there and writes nothing.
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
        },
    );
    world.answered(new).await;
    assert_eq!(helpers::failure(&world, new), None);
    assert_eq!(world.computer.file(&first_path).unwrap(), b"first");
    assert_eq!(world.computer.file(&second_path).unwrap(), b"second!");
    assert_eq!(world.computer.writes(), 2);
    let text = format!(
        "Read these\n\n[Attached: {first_path} (text/plain, 5 bytes)]\n\n\
         [Attached: {second_path} (text/plain, 7 bytes)]"
    );
    let asked = &endpoint.requests()[0]["messages"][1];
    assert_eq!(*asked, json!({ "role": "user", "content": text }));

    let node = user_node(&world.model(), &chat, "Read these").unwrap();
    let again = world.request(Some(chat), Request::Regenerate { node });
    world.answered(again).await;
    assert_eq!(helpers::failure(&world, again), None);
    assert_eq!(endpoint.requests().len(), 2);
    assert_eq!(world.computer.writes(), 2);
    assert_eq!(world.backend.blob_reads(), 2);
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
            "Couldn't put missing.txt on the computer: it isn't on the \
             server, as its upload didn't finish or the account was reset \
             since it was sent",
        ),
        (
            wrong,
            "Couldn't put wrong.txt on the computer: what the server sent \
             doesn't match its hash",
        ),
        (
            budget,
            "Couldn't put budget.txt on the computer: the account has read \
             as much as it may for now. Try again later",
        ),
        (
            refused.clone(),
            "Couldn't put refused.txt on the computer: the computer refused \
             to write it: No space left on device",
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
    let why = "Couldn't put missing.txt on the computer: it isn't on the \
               server, as its upload didn't finish or the account was reset \
               since it was sent";
    assert_eq!(helpers::failure(&world, new).as_deref(), Some(why));
    assert_eq!(helpers::failure(&world, steer).as_deref(), Some(why));
    let kept = ["user: hi", "assistant: Thinking", "user: Also this"];
    world.path_is(chat, &kept).await;
    running.stop().await;
}

mod helpers {
    use super::*;

    /// An attachment of `data` named `name`, which the backend lacks.
    pub(super) fn missing(world: &World, name: &str, data: &[u8]) -> BlobRef {
        sealed(world, name, data).0
    }

    /// An attachment of `data` named `name`, uploaded as a device does.
    pub(super) fn attach(world: &World, name: &str, data: &[u8]) -> BlobRef {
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
        world.request(Some(chat), Request::Send { text, attachments })
    }

    /// Why request `re` failed, if its ack says it did.
    pub(super) fn failure(world: &World, re: RecordRef) -> Option<String> {
        let records = test_utils::records(&world.backend, &world.account);
        records.into_iter().find_map(|record| match record.body {
            Body::Ack {
                re: of,
                outcome: Outcome::Failed { message },
            } if of == re => Some(message),
            _ => None,
        })
    }
}
