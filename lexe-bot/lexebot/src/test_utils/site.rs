//! A site that `secret_request` reaches in place of every site, as a build
//! for tests may: it answers each request with the `Authorization` header it
//! got, as a site may echo what it is sent.

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    http::{HeaderMap, header},
};
use tokio::{net::TcpListener, task::JoinHandle};

/// The fake, serving until dropped.
pub struct FakeSite {
    pub addr: SocketAddr,
    got: Arc<Mutex<Vec<String>>>,
    server: JoinHandle<()>,
}

impl FakeSite {
    pub async fn start() -> Self {
        let got = Arc::new(Mutex::new(Vec::new()));
        let kept = got.clone();
        let echo = move |headers: HeaderMap| {
            let kept = kept.clone();
            async move {
                let sent = headers.get(header::AUTHORIZATION);
                let sent = sent.and_then(|value| value.to_str().ok());
                let sent = sent.unwrap_or_default().to_owned();
                kept.lock().unwrap().push(sent.clone());
                format!("You sent {sent}")
            }
        };
        let router = Router::new().fallback(echo);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("Binds");
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.expect("Serves");
        });
        Self { addr, got, server }
    }

    /// The `Authorization` headers it got, oldest first.
    pub fn got(&self) -> Vec<String> {
        self.got.lock().unwrap().clone()
    }
}

impl Drop for FakeSite {
    fn drop(&mut self) {
        self.server.abort();
    }
}
