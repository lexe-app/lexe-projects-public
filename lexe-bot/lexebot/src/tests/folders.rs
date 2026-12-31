//! A machine home's shared folders: the local socket changes the list, and
//! a `request_folder` call waits at its card until the list shares what it
//! asks, which approves it.

use std::{fs, path::PathBuf};

use lexe_bot_agent::test_utils::endpoint::Reply;

use super::*;
use crate::{
    cli::Connection,
    folders::{self, Access, Folders, Share},
    local::{LocalReply, LocalRequest, ToCli},
    run::ReleaseGates,
    start::MachineFiles,
    test_utils::MachineWiring,
};

/// The path of a chat whose model asks for `~/docs`, to read.
const ASKED: [&str; 3] =
    ["user: Read my notes", "assistant: ", "call r1 (gated)"];

/// A machine home whose user's home folder holds `docs`, and whose list
/// shares nothing, its model `endpoint`'s.
pub(super) struct MachineHome {
    _temp: TempDir,
    /// The user's home folder, in [`Self::outside`].
    pub home: PathBuf,
    /// A folder outside the home folder.
    pub outside: PathBuf,
    pub running: Running,
    pub local: Connection,
}

impl MachineHome {
    pub(super) async fn start(
        world: &World,
        endpoint: &ScriptedEndpoint,
    ) -> Self {
        Self::start_with_gates(world, endpoint, ReleaseGates::default()).await
    }

    pub(super) async fn start_with_gates(
        world: &World,
        endpoint: &ScriptedEndpoint,
        gates: ReleaseGates,
    ) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let outside = temp.path().canonicalize().unwrap();
        let home = outside.join("home");
        fs::create_dir_all(home.join("docs")).unwrap();
        Folders::create_empty(world.dir.path()).unwrap();
        let endpoint = EndpointWiring {
            url: endpoint.url().to_owned(),
            computer: world.computer.clone(),
        };
        let wiring = MachineWiring {
            endpoint,
            home: home.clone(),
        };
        let config = world.start_config().await;
        let running = Running::start_with_gates(config, &wiring, gates, None)
            .await
            .unwrap();
        let socket = world.dir.path().join(MachineFiles::SOCKET);
        let local = Connection::open(&socket).await.unwrap();
        Self {
            _temp: temp,
            home,
            outside,
            running,
            local,
        }
    }

    /// Sends `request` through the local socket, as `lexebot folders` does,
    /// and returns the list it answers with, or the error.
    pub(super) async fn folders(
        &mut self,
        request: LocalRequest,
    ) -> Result<Vec<Share>, String> {
        self.local.send(request).await.unwrap();
        loop {
            match self.local.recv().await.unwrap() {
                Some(ToCli::Local(LocalReply::Folders { shared })) =>
                    return Ok(shared),
                Some(ToCli::Local(LocalReply::Error { message })) =>
                    return Err(message),
                _ => (),
            }
        }
    }

    pub(super) fn share(&self, rel: &str, access: Access) -> Share {
        Share {
            path: self.home.join(rel),
            access,
        }
    }
}

/// The model's replies: a request for `~/docs`, to read, then `after`.
pub(super) fn asking(after: &str) -> [Reply; 2] {
    let input = r#"{"path": "~/docs", "access": "read", "why": "To read it"}"#;
    [
        Reply::calls("", &[("r1", "request_folder", input)]),
        Reply::text(after),
    ]
}

/// `ASKED`, then `rest`.
pub(super) fn asked<'a>(rest: &[&'a str]) -> Vec<&'a str> {
    ASKED.iter().chain(rest).copied().collect()
}

/// The local socket lists, shares and stops sharing folders, and refuses
/// what `Folders` refuses: outside the home folder, a folder that holds it,
/// and one to read only, though that one shares to change.
#[tokio::test(flavor = "multi_thread")]
async fn the_local_socket_changes_the_list() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let mut machine = MachineHome::start(&world, &endpoint).await;
    let own = machine.share(folders::OWN, Access::Change);
    let docs = machine.share("docs", Access::Read);

    let listed = machine.folders(LocalRequest::Folders).await;
    assert_eq!(listed, Ok(vec![own.clone()]));
    let share = LocalRequest::Share {
        path: docs.path.clone(),
        access: Access::Read,
    };
    let listed = machine.folders(share).await;
    assert_eq!(listed, Ok(vec![own.clone(), docs.clone()]));

    let outside = machine.outside.clone();
    let beside = outside.join("beside");
    fs::create_dir(&beside).unwrap();
    let share = |path: &PathBuf, access| LocalRequest::Share {
        path: path.clone(),
        access,
    };
    let (shown, home) = (outside.display(), machine.home.display());
    let holds = format!("{shown} holds {home}, so it is never shared whole");
    for access in [Access::Read, Access::Change] {
        let refused = machine.folders(share(&outside, access)).await;
        assert_eq!(refused, Err(holds.clone()));
    }
    let shown = beside.display();
    let open = format!("{shown} is already open to the agent to read");
    let refused = machine.folders(share(&beside, Access::Read)).await;
    assert_eq!(refused, Err(open));
    let changed = Share {
        path: beside.clone(),
        access: Access::Change,
    };
    let listed = machine.folders(share(&beside, Access::Change)).await;
    assert_eq!(listed, Ok(vec![own.clone(), docs.clone(), changed.clone()]));

    let unshare = || LocalRequest::Unshare {
        path: docs.path.clone(),
    };
    assert_eq!(machine.folders(unshare()).await, Ok(vec![own, changed]));
    let unshared = format!("{} isn't shared", docs.path.display());
    assert_eq!(machine.folders(unshare()).await, Err(unshared));
    machine.running.stop().await;
}

/// A call that asks for a folder waits at its card until the user shares
/// the folder on the computer, which approves the call, so the turn goes
/// on.
#[tokio::test(flavor = "multi_thread")]
async fn sharing_a_folder_approves_the_call_that_asked_for_it() {
    let mut world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(asking("Read it")).await;
    let mut machine = MachineHome::start(&world, &endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "Read my notes");
    world.path_is(chat, &ASKED).await;

    // A share of another folder approves nothing.
    fs::create_dir(machine.home.join("other")).unwrap();
    let share = LocalRequest::Share {
        path: machine.home.join("other"),
        access: Access::Change,
    };
    machine.folders(share).await.unwrap();
    let share = LocalRequest::Share {
        path: machine.home.join("docs"),
        access: Access::Read,
    };
    machine.folders(share).await.unwrap();
    let shared = "result r1: The user shares ~/docs with you now, to read.";
    let expected = asked(&["allowed", shared, "assistant: Read it"]);
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    machine.running.stop().await;
}

/// The user's "I've shared it" while the folder isn't shared shares
/// nothing: the call says how the user shares it.
#[tokio::test(flavor = "multi_thread")]
async fn an_approval_alone_shares_nothing() {
    let mut world = World::new(HomeKind::Machine).await;
    let replies = asking("Tell me once shared");
    let endpoint = ScriptedEndpoint::start(replies).await;
    let mut machine = MachineHome::start(&world, &endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "Read my notes");
    world.path_is(chat, &ASKED).await;

    let call = head(&world.model(), &chat).unwrap();
    world.approve(chat, call, true);
    let unshared = "error r1: ~/docs isn't shared yet. The user shares it on \
        the computer itself, by running this there: lexebot folders add \
        ~/docs --read-only; nothing else can.";
    let after = "assistant: Tell me once shared";
    world
        .path_is(chat, &asked(&["allowed", unshared, after]))
        .await;
    let own = machine.share(folders::OWN, Access::Change);
    assert_eq!(machine.folders(LocalRequest::Folders).await, Ok(vec![own]));
    machine.running.stop().await;
}
