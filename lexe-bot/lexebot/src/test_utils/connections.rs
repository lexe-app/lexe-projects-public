//! A home's connections as a test sets them, for the agent's tools.

use std::{collections::BTreeMap, sync::Mutex};

use async_trait::async_trait;
use lexe_bot_core::{
    ids::ConnectionId,
    log::{Connection, ConnectionProvider, Grant},
};

use crate::connections::{AccessToken, ConnectionSource, TokenError};

/// Connections whose tokens are fixed, at an API that a test serves.
pub struct FakeConnections {
    /// Where every provider's API is.
    api_base: String,
    connections: Mutex<Vec<Connection>>,
    tokens: Mutex<BTreeMap<ConnectionId, Result<String, TokenError>>>,
    /// The connections whose token was invalidated, in order.
    invalidated: Mutex<Vec<ConnectionId>>,
}

impl FakeConnections {
    pub fn new(api_base: &str) -> Self {
        Self {
            api_base: api_base.to_owned(),
            connections: Mutex::new(Vec::new()),
            tokens: Mutex::new(BTreeMap::new()),
            invalidated: Mutex::new(Vec::new()),
        }
    }

    /// Adds `connection`, whose access token is `token`.
    pub fn add(
        &self,
        connection: Connection,
        token: Result<String, TokenError>,
    ) {
        self.tokens.lock().unwrap().insert(connection.id, token);
        self.connections.lock().unwrap().push(connection);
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

    async fn access_token(
        &self,
        connection: &ConnectionId,
    ) -> Result<AccessToken, TokenError> {
        let tokens = self.tokens.lock().unwrap();
        let token = tokens.get(connection).ok_or(TokenError::NotConnected)?;
        token.clone().map(AccessToken::new)
    }

    fn invalidate(&self, connection: &ConnectionId) {
        self.invalidated.lock().unwrap().push(*connection);
    }

    fn api_base(&self, _: ConnectionProvider, _: Grant) -> Option<String> {
        Some(self.api_base.clone())
    }
}
