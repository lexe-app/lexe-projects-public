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

#[tokio::main]
async fn main() {
    let addr = match env::args().nth(1) {
        Some(addr) => addr.parse::<SocketAddr>().expect("An address"),
        None => SocketAddr::from(([127, 0, 0, 1], 0)),
    };
    let fake = FakeSearch::start_on(addr).await;
    println!("Serving the fake search at {}", fake.url);
    std::future::pending::<()>().await;
}
