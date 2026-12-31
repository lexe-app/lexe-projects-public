//! A home's connections as a test sets them, for the agent's tools.

use std::{collections::BTreeMap, sync::Mutex};

use async_trait::async_trait;
use lexe_bot_core::{
    ids::ConnectionId,
    log::{Connection, ConnectionProvider, ConnectionState, Grant, SendMode},
};

use crate::connections::{AccessToken, ConnectionSource, TokenError};

/// Connections whose tokens are fixed, at an API that a test serves.
pub struct FakeConnections {
    /// Where every provider's API is.
    api_base: String,
    connections: Mutex<Vec<Connection>>,
    /// Each connection's access tokens: the first, until invalidated.
    tokens: Mutex<BTreeMap<ConnectionId, Vec<Result<String, TokenError>>>>,
    /// The connections whose token was invalidated, in order.
    invalidated: Mutex<Vec<ConnectionId>>,
    /// Why the home connects nothing, if it doesn't.
    unavailable: Mutex<Option<String>>,
    send_mode: Mutex<SendMode>,
    providers: Mutex<Vec<ConnectionProvider>>,
    /// When each connection was added, in order.
    connected_at: Mutex<BTreeMap<ConnectionId, u64>>,
}

impl FakeConnections {
    pub fn new(api_base: &str) -> Self {
        Self {
            api_base: api_base.to_owned(),
            connections: Mutex::new(Vec::new()),
            tokens: Mutex::new(BTreeMap::new()),
            invalidated: Mutex::new(Vec::new()),
            unavailable: Mutex::new(None),
            send_mode: Mutex::new(SendMode::Ask),
            providers: Mutex::new(vec![
                ConnectionProvider::Google,
                ConnectionProvider::Microsoft,
            ]),
            connected_at: Mutex::new(BTreeMap::new()),
        }
    }

    /// Has the home connect `providers` alone.
    pub fn set_providers(&self, providers: &[ConnectionProvider]) {
        *self.providers.lock().unwrap() = providers.to_vec();
    }

    /// Sets the account's `send` setting.
    pub fn set_send_mode(&self, send: SendMode) {
        *self.send_mode.lock().unwrap() = send;
    }

    /// Has the home connect nothing, as `why` says.
    pub fn set_unavailable(&self, why: &str) {
        *self.unavailable.lock().unwrap() = Some(why.to_owned());
    }

    /// Adds `connection`, whose access token is `token`.
    pub fn add(
        &self,
        connection: Connection,
        token: Result<String, TokenError>,
    ) {
        self.tokens
            .lock()
            .unwrap()
            .insert(connection.id, vec![token]);
        let mut connected_at = self.connected_at.lock().unwrap();
        let at = connected_at.values().max().map_or(1, |at| at + 1);
        connected_at.insert(connection.id, at);
        self.connections.lock().unwrap().push(connection);
    }

    /// Updates the logged connection while keeping its token.
    pub fn replace(&self, connection: Connection) {
        let mut connections = self.connections.lock().unwrap();
        let previous = connections.iter_mut().find(|c| c.id == connection.id);
        *previous.expect("Replacing an existing connection") = connection;
    }

    /// Has `connection`'s token be `token` once its current one is
    /// invalidated.
    pub fn then(&self, connection: &ConnectionId, token: String) {
        let mut tokens = self.tokens.lock().unwrap();
        tokens.entry(*connection).or_default().push(Ok(token));
    }

    /// The connections whose token was invalidated, in order.
    pub fn invalidated(&self) -> Vec<ConnectionId> {
        self.invalidated.lock().unwrap().clone()
    }
}

#[async_trait]
impl ConnectionSource for FakeConnections {
    fn connections(&self) -> Vec<Connection> {
        let connections = self.connections.lock().unwrap();
        let live = connections.iter().filter(|c| !c.state.is_disconnected());
        live.cloned().collect()
    }

    fn connected_at(&self, connection: &ConnectionId) -> Option<u64> {
        self.connected_at.lock().unwrap().get(connection).copied()
    }

    fn providers(&self) -> Vec<ConnectionProvider> {
        self.providers.lock().unwrap().clone()
    }

    async fn ready(&self) {}

    async fn access_token(
        &self,
        connection: &ConnectionId,
    ) -> Result<AccessToken, TokenError> {
        let tokens = self.tokens.lock().unwrap();
        let token = tokens.get(connection).and_then(|tokens| tokens.first());
        let token = token.ok_or(TokenError::NotConnected)?;
        token.clone().map(AccessToken::new)
    }

    fn invalidate(&self, connection: &ConnectionId) {
        let mut tokens = self.tokens.lock().unwrap();
        if let Some(tokens) = tokens.get_mut(connection)
            && tokens.len() > 1
        {
            let _ = tokens.remove(0);
        }
        self.invalidated.lock().unwrap().push(*connection);
    }

    /// Revokes as the real providers do: Google can, Microsoft can't.
    async fn disconnect(&self, id: &ConnectionId) -> Result<bool, String> {
        let mut connections = self.connections.lock().unwrap();
        let connection = connections.iter_mut().find(|c| c.id == *id);
        let connection = connection.ok_or("This connection doesn't exist")?;
        if connection.state.is_disconnected() {
            return Err("This account is already disconnected".to_owned());
        }
        let revoked = connection.provider != ConnectionProvider::Microsoft;
        connection.state = ConnectionState::Disconnected { revoked };
        Ok(revoked)
    }

    fn api_base(&self, _: ConnectionProvider, _: Grant) -> Option<String> {
        Some(self.api_base.clone())
    }

    fn unavailable(&self) -> Option<String> {
        self.unavailable.lock().unwrap().clone()
    }

    fn send_mode(&self) -> SendMode {
        *self.send_mode.lock().unwrap()
    }
}
