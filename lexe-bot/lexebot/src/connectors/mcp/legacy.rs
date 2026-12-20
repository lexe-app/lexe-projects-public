//! The legacy era of Streamable HTTP (2025-03-26 to 2025-11-25): a session
//! that `initialize` opens and the server may end, and streams that may
//! carry the server's requests, or end early to be resumed.

use reqwest::{RequestBuilder, Response, StatusCode, header};
use serde_json::{Map, Value, json};

use super::{
    Client, Era, LAST_EVENT_ID, LEGACY, MAX_SESSION_ID_LEN, McpError,
    PROTOCOL_VERSION, SESSION_ID, helpers,
};

/// A legacy server's session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Session {
    /// The revision `initialize` agreed.
    version: &'static str,
    /// Its `Mcp-Session-Id`, if the server gave one.
    id: Option<String>,
}

impl Client {
    /// `method` in a legacy session, made again once if the server ended
    /// it.
    pub(super) async fn legacy(
        &self,
        token: Option<&str>,
        method: &str,
        params: &Map<String, Value>,
    ) -> Result<Map<String, Value>, McpError> {
        let session = self.session(token).await?;
        let sent = self.in_session(token, &session, method, params).await?;
        if let Some(result) = sent {
            return Ok(result);
        }
        self.forget(&session).await;
        let session = self.session(token).await?;
        let sent = self.in_session(token, &session, method, params).await?;
        sent.ok_or_else(|| {
            let msg = "The server ended its new session at once";
            McpError::Failed(msg.to_owned())
        })
    }

    /// Resumes, with a GET, a stream of `session`'s after `last_id`.
    pub(super) async fn resume(
        &self,
        token: Option<&str>,
        session: &Session,
        last_id: &str,
    ) -> Result<Response, McpError> {
        let request = self
            .http
            .get(self.url.clone())
            .header(header::ACCEPT, "text/event-stream")
            .header(LAST_EVENT_ID, last_id);
        let request = session.headers(helpers::authorized(request, token));
        let response = helpers::checked(helpers::send(request).await?)?;
        if !response.status().is_success() {
            return Err(helpers::refusal_in(response).await);
        }
        Ok(response)
    }

    /// Answers a server's request on a stream: a `ping` with an empty
    /// result, and anything else, such as sampling, with an error, as this
    /// client offers nothing.
    pub(super) async fn reply(
        &self,
        token: Option<&str>,
        session: &Session,
        request: &Map<String, Value>,
    ) -> Result<(), McpError> {
        let id = request.get("id");
        let ping =
            request.get("method").and_then(Value::as_str) == Some("ping");
        let reply = match ping {
            true => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            false => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Not offered" },
            }),
        };
        // What the server answers the reply with changes nothing.
        helpers::send(self.post_in(token, session, &reply))
            .await
            .map(drop)
    }

    /// The session, opened if there is none.
    async fn session(&self, token: Option<&str>) -> Result<Session, McpError> {
        let mut era = self.era.lock().await;
        if let Era::Legacy(Some(session)) = &*era {
            return Ok(session.clone());
        }
        let session = self.initialize(token).await?;
        *era = Era::Legacy(Some(session.clone()));
        Ok(session)
    }

    /// Forgets `session`, which the server ended, unless a new one is made.
    async fn forget(&self, session: &Session) {
        let mut era = self.era.lock().await;
        if matches!(&*era, Era::Legacy(Some(known)) if known == session) {
            *era = Era::Legacy(None);
        }
    }

    /// Opens a session: `initialize`, then `notifications/initialized`.
    async fn initialize(
        &self,
        token: Option<&str>,
    ) -> Result<Session, McpError> {
        let id = self.next_id();
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "protocolVersion": LEGACY[0],
                "capabilities": {},
                "clientInfo": helpers::client_info(),
            },
        });
        let request = self.post(token, &body);
        let response = helpers::checked(helpers::send(request).await?)?;
        if !response.status().is_success() {
            return Err(helpers::refusal_in(response).await);
        }
        let id_of = |value: &header::HeaderValue| {
            let id = value.to_str().ok()?;
            let visible = id.bytes().all(|byte| byte.is_ascii_graphic());
            let fits = (1..=MAX_SESSION_ID_LEN).contains(&id.len());
            (visible && fits).then(|| id.to_owned())
        };
        let session_id = match response.headers().get(SESSION_ID) {
            None => None,
            Some(value) => Some(id_of(value).ok_or_else(|| {
                let msg = "The server gave a session id that isn't one";
                McpError::Failed(msg.to_owned())
            })?),
        };

        // A request the server makes before it answers is in the session.
        let mut session = Session {
            version: LEGACY[0],
            id: session_id,
        };
        let answer = self.answer(response, id, Some((token, &session))).await?;
        let agreed = helpers::result_of(answer)?;
        let agreed = agreed.get("protocolVersion").and_then(Value::as_str);
        session.version = LEGACY
            .into_iter()
            .find(|version| Some(*version) == agreed)
            .ok_or_else(|| {
                let msg = "The server speaks no MCP revision this client does";
                McpError::Failed(msg.to_owned())
            })?;

        let note = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
        });
        let request = self.post_in(token, &session, &note);
        let response = helpers::checked(helpers::send(request).await?)?;
        if !response.status().is_success() {
            return Err(helpers::refusal_in(response).await);
        }
        Ok(session)
    }

    /// `method` in `session`: its result, or `None` if the server ended the
    /// session.
    async fn in_session(
        &self,
        token: Option<&str>,
        session: &Session,
        method: &str,
        params: &Map<String, Value>,
    ) -> Result<Option<Map<String, Value>>, McpError> {
        let id = self.next_id();
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let request = self.post_in(token, session, &body);
        let response = helpers::checked(helpers::send(request).await?)?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND && session.id.is_some() {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(helpers::refusal_in(response).await);
        }
        let answer = self.answer(response, id, Some((token, session))).await?;
        helpers::result_of(answer).map(Some)
    }

    /// A POST of `body` in `session`.
    fn post_in(
        &self,
        token: Option<&str>,
        session: &Session,
        body: &Value,
    ) -> RequestBuilder {
        session.headers(self.post(token, body))
    }
}

impl Session {
    /// `request` with the session's headers: its id, and its revision from
    /// 2025-06-18, which brought that header.
    fn headers(&self, mut request: RequestBuilder) -> RequestBuilder {
        if self.version >= "2025-06-18" {
            request = request.header(PROTOCOL_VERSION, self.version);
        }
        if let Some(id) = &self.id {
            request = request.header(SESSION_ID, id);
        }
        request
    }
}
