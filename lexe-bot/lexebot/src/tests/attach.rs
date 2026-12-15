//! `lexebot login` from a device: the machine's end of the attach handshake,
//! through the fake backend's mailbox, with a test's device at the other.

use std::path::Path;

use lexe_bot_core::{
    attach::{DeviceAttach, DeviceReply},
    ids::AccountNumber,
    keys::AttachSecret,
};
use lexe_crypto::ed25519;
use secrecy::{ExposeSecret, SecretString};
use tokio::sync::oneshot;

use super::*;
use crate::{
    login::{
        Locked, Login,
        attach::{self, NotAdded, Person},
    },
    start::{self, Credentials, MachineFiles},
    vault::Kept,
};

/// The machine's user, who hands the device the link and approves whatever
/// account it names.
struct Approving(Option<oneshot::Sender<SecretString>>);

impl Person for Approving {
    fn show(&mut self, link: &SecretString) {
        let link = SecretString::new(link.expose_secret().clone());
        let _ = self.0.take().expect("Shown once").send(link);
    }

    fn approves(&mut self, _: AccountNumber) -> anyhow::Result<bool> {
        Ok(true)
    }
}

/// A new machine added from a device that sends its home's keys keeps
/// them, with its home key, and no `A`. The device registered that key,
/// which the machine then signs in and runs with.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_machine_attaches_with_its_keys() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");

    let (added, home) = from_device(&backend, &account, &dir, true).await;
    let added = added.unwrap();
    let home = home.expect("The machine said yes");
    assert_eq!(added.config.home, home);
    let start = Start::machine(&dir, VaultKind::Files).unwrap();
    let Credentials::Machine(kept) = &start.credentials else {
        panic!("Not a machine's credentials");
    };
    let home_key = start.credentials.home_key(&home);
    let pk = *home_key.public_key();
    let keys = Kept::Keys {
        keys: account.agent_secret().derive_machine_keys(&home),
        home_key,
    };
    assert!(kept.same_keys(&keys));
    assert!(!dir.join(MachineFiles::SECRET).exists());
    assert_eq!(backend.home_key(&home), Some(pk));

    let wiring = TestWiring {
        harness: Arc::new(ScriptedHarness::new(Vec::new())),
        computer: Arc::new(MemoryComputer::new(ComputerState::Ready)),
    };
    let running = Running::start(start, &wiring).await.unwrap();
    running.stop().await;
    assert!(backend.home_sign_ins(&home) > 0);
}

/// A new machine given a reply without its home's keys, as an app older
/// than it sends, answers no and keeps nothing, and says to update the
/// app. The device adds no home.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_machine_refuses_a_reply_without_keys() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");

    let (added, home) = from_device(&backend, &account, &dir, false).await;
    let error = added.err().expect("Added with `A`");
    assert_eq!(error.downcast_ref::<NotAdded>(), Some(&NotAdded::NoKeys));
    assert_eq!(
        error.to_string(),
        "Update the lexe.bot app on your phone, or reload lexe.bot, then run \
         `lexebot login` again.",
    );
    assert_eq!(home, None);
    // A login that failed removes the state directory if it is empty.
    assert!(!dir.exists());
    assert!(backend.homes().is_empty());
    assert!(backend.log().is_empty());
}

/// Runs `lexebot login` from a device in the state directory `dir`, with a
/// device of `account` that replies with the home's keys if `keys`, else
/// with `A`, as an older app does: what the login made, and the home the
/// device added, if any.
async fn from_device(
    backend: &FakeBackend,
    account: &Account,
    dir: &Path,
    keys: bool,
) -> (anyhow::Result<attach::Added>, Option<HomeId>) {
    start::create_state_dir(dir).unwrap();
    let locked = Locked::take(dir, VaultKind::Files).unwrap();
    let login = Login {
        backend_url: backend.url.clone(),
        provider_url: "http://127.0.0.1:1/v1".to_owned(),
        name: "Test machine".to_owned(),
    };
    let (show, shown) = oneshot::channel();
    let mut person = Approving(Some(show));
    let web_url = "http://127.0.0.1:1";
    let machine = attach::login(&locked, &login, web_url, &mut person);
    let device = add_from_device(backend, account, shown, keys);
    tokio::time::timeout(Duration::from_secs(30), async {
        tokio::join!(machine, device)
    })
    .await
    .expect("The handshake ended")
}

/// A device of `account` that opens the link `shown` brings, and replies
/// with the home's keys if `keys`, else with `A`. If the machine says yes,
/// it registers the machine's home key and writes its record, as an app
/// does. The home it added, if any.
async fn add_from_device(
    backend: &FakeBackend,
    account: &Account,
    shown: oneshot::Receiver<SecretString>,
    keys: bool,
) -> Option<HomeId> {
    let link = shown.await.unwrap();
    let secret = AttachSecret::from_link(link.expose_secret()).unwrap();
    let flow = secret.derive_flow_id();
    let hello = backend.attach_message(flow, 1).await;
    let rng = &mut SysRng::new();
    let (device, hello) = DeviceAttach::read_hello(rng, &secret, &hello)
        .expect("The device reads the hello");
    assert!(hello.keys);

    let a = account.agent_secret();
    let device_key = ed25519::KeyPair::from_seed(&[7; 32]);
    let reply = DeviceReply {
        account: account.number,
        account_pk: *account.account_key().public_key(),
        agent_secret: (!keys).then(|| account.agent_secret()),
        device_pk: *device_key.public_key(),
        keys: keys.then(|| a.derive_machine_keys(&hello.home)),
    };
    let (awaiting, message) = device.reply(&reply).unwrap();
    backend.attach_reply(flow, message);
    let answer = backend.attach_message(flow, 3).await;
    if !awaiting.read_answer(&answer).unwrap().accept {
        return None;
    }
    backend.register_home_key(hello.home, hello.home_pk);
    let name = "Test machine";
    let (home, pk) = (hello.home, hello.home_pk);
    Device::new(account).add_home_with(
        backend,
        home,
        HomeKind::Machine,
        name,
        pk,
    );
    Some(home)
}
