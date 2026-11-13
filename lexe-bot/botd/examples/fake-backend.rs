//! A fake backend, and a machine home's state directory for it, so that
//! `botd run` and its CLI can be tried without the real backend:
//!
//! ```sh
//! cargo run -p lexe-bot-botd --features test-utils --example fake-backend -- /tmp/botd
//! botd --state-dir /tmp/botd run
//! botd --state-dir /tmp/botd chat
//! ```
//!
//! No model answers unless the environment names one, as
//! `test_utils::real_provider` says.

use std::{env, net::SocketAddr, path::PathBuf};

use lexe_bot_botd::test_utils::{self, Account, Device, backend::FakeBackend};
use lexe_bot_core::{ids::HomeId, log::HomeKind};
use lexe_crypto::rng::SysRng;

#[tokio::main]
async fn main() {
    let state_dir = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("botd-fake"));
    let addr = SocketAddr::from(([127, 0, 0, 1], 0));
    let backend = FakeBackend::start_on(addr).await;
    let mut account = Account::new();
    if let Some((url, provider)) = test_utils::real_provider() {
        let model = &provider.default_model;
        println!("Serving {model} from {url}");
        account.provider_url = url;
        backend.set_provider(provider);
    }
    let home = HomeId::from_rng(&mut SysRng::new());
    Device::new(&account).add_home(
        &backend,
        home,
        HomeKind::Machine,
        "This machine",
    );
    account.write_state_dir(&state_dir, &backend.url, home);

    let dir = state_dir.display();
    println!(
        "Fake backend at {}, home {home}. In another terminal:",
        backend.url
    );
    println!("  botd --state-dir {dir} run");
    println!("  botd --state-dir {dir} chat");
    tokio::signal::ctrl_c().await.unwrap();
}
