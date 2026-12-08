//! A fake backend, and a machine home's state directory for it, so that
//! `lexebot run` and its CLI can be tried without the real backend:
//!
//! ```sh
//! cargo run -p lexebot --features test-utils --example fake-backend -- /tmp/lexebot
//! lexebot --state-dir /tmp/lexebot run
//! lexebot --state-dir /tmp/lexebot chat
//! ```
//!
//! No model answers unless the environment names one, as
//! `test_utils::real_provider` says.
//!
//! With `--login <file>`, it writes no state directory, and takes the first
//! line of `file` as the account's password, for `lexebot login` to log in
//! with. On macOS, only this works, as `lexebot` there reads a home's secrets
//! only from the keychain, where `lexebot login` keeps them:
//!
//! ```sh
//! cargo run -p lexebot --features test-utils --example fake-backend -- /tmp/lexebot --login /tmp/password
//! lexebot --state-dir /tmp/lexebot login --password --backend <its URL>
//! ```

use std::{env, fs, net::SocketAddr, path::PathBuf};

use lexe_bot_core::{ids::HomeId, log::HomeKind};
use lexe_crypto::rng::SysRng;
use lexebot::test_utils::{self, Account, Device, backend::FakeBackend};

#[tokio::main]
async fn main() {
    let args = env::args().collect::<Vec<_>>();
    let state_dir = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("lexebot-fake"));
    let password = match args.get(2..4) {
        Some([flag, file]) if flag == "--login" => {
            let text = fs::read_to_string(file).expect("Reads the password");
            Some(text.lines().next().unwrap_or_default().to_owned())
        }
        _ => None,
    };
    if cfg!(target_os = "macos") && password.is_none() {
        eprintln!(
            "lexebot on macOS reads a home's secrets only from the keychain: \
             give --login <file>, then run `lexebot login`"
        );
        std::process::exit(2);
    }
    let addr = SocketAddr::from(([127, 0, 0, 1], 0));
    let backend = FakeBackend::start_on(addr).await;
    let mut account = Account::new();
    if let Some((url, provider)) = test_utils::real_provider() {
        let model = &provider.default_model;
        println!("Serving {model} from {url}");
        account.provider_url = url;
        backend.set_provider(provider);
    }
    let dir = state_dir.display();
    let url = &backend.url;
    if let Some(password) = password {
        backend.set_password(account.password(&password));
        let number = account.number;
        println!(
            "Fake backend at {url}, account {number}. In another terminal:"
        );
        println!(
            "  lexebot --state-dir {dir} login --password --backend {url}"
        );
        tokio::signal::ctrl_c().await.unwrap();
        return;
    }
    let home = HomeId::from_rng(&mut SysRng::new());
    Device::new(&account).add_home(
        &backend,
        home,
        HomeKind::Machine,
        "This machine",
    );
    account.write_state_dir(&state_dir, url, home);

    println!("Fake backend at {url}, home {home}. In another terminal:");
    println!("  lexebot --state-dir {dir} run");
    println!("  lexebot --state-dir {dir} chat");
    tokio::signal::ctrl_c().await.unwrap();
}
