//! A fake of Tinfoil's search server, for a dev stack's homes to search:
//!
//! ```sh
//! cargo run -p lexebot --features test-utils --example fake-search -- 127.0.0.1:3320
//! ```
//!
//! serves it at `http://127.0.0.1:3320/mcp`, the `LEXE_BOT_SEARCH_URL` of a
//! cloud home that searches it. Without an address it takes a free port.

use std::{env, net::SocketAddr};

use lexebot::test_utils::search::FakeSearch;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() {
    let addr = match env::args().nth(1) {
        Some(addr) => addr.parse::<SocketAddr>().expect("An address"),
        None => SocketAddr::from(([127, 0, 0, 1], 0)),
    };
    let listener = TcpListener::bind(addr).await.expect("Binds");
    let fake = FakeSearch::serve(listener);
    println!("Serving the fake search at {}", fake.url);
    std::future::pending::<()>().await;
}
