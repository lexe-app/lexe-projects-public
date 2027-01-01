//! The connectors of the user's homes, to services' own MCP servers, whose
//! tools a home's agent calls: each home's, as the log says; the services
//! it offers, as its session says; and the flows that connect them, which
//! run as a connection's do.

use std::collections::BTreeSet;

use lexe_bot_core::{
    ids::{ChatId, ConnectorId, HomeId},
    log::{
        AllowedTool, Connector, ConnectorState, ConnectorTool, Gate, Mode,
        Node, Payload, Request, ToolAllow,
    },
    session::{
        ConnectionsState, ConnectorTarget, ListedConnector, SecretValue,
    },
    text,
};
use serde::Deserialize;

use crate::{
    account::AccountState,
    client::Effect,
    connections::FlowTo,
    intent::Secret,
    view::{
        ConnectTarget, ConnectorStateView, ConnectorToolGroupView,
        ConnectorToolKind, ConnectorToolView, ConnectorView, ErrorKind,
        ErrorView, ListedConnectorView, PreviewView, ToolTitle,
    },
};

/// What an `offer_connector` call's card shows, and what its button
/// connects.
pub(crate) struct Offered {
    pub target: ConnectTarget,
    pub name: String,
    pub host: Option<String>,
    pub service: Option<ListedConnectorView>,
}

impl AccountState {
    // --- Intents --- //

    /// Starts connecting `target` on `home`, by `token` if the user pasted
    /// one, in the place of the flow there, which it stops. A cloud home
    /// asleep wakes for it, and is sent the flow once its session opens;
    /// one that then says it connects none ends it.
    pub fn connect_connector(
        &mut self,
        home: HomeId,
        target: ConnectTarget,
        token: Option<Secret>,
    ) -> Result<Vec<Effect>, ErrorView> {
        let other = |message: &str| ErrorView::new(ErrorKind::Other, message);
        match self.connectable.get(&home) {
            Some(ConnectionsState::Unavailable { why }) =>
                return Err(other(why)),
            Some(ConnectionsState::Ready { listed: None, .. }) =>
                return Err(other(helpers::NO_CONNECTORS)),
            _ => (),
        }

        let listed = self.listed_services(home);
        let find = |key: &str| listed?.iter().find(|s| s.key == key).cloned();
        let (target, name, service) = match target {
            ConnectTarget::Listed { key } => {
                let service = find(&key);
                if listed.is_some() && service.is_none() {
                    return Err(other("This home doesn't offer that service"));
                }
                let name = service.as_ref().map_or(&key, |s| &s.name).clone();
                (ConnectorTarget::Listed { key }, name, service)
            }
            ConnectTarget::Address { url, name } => {
                let url = url.trim().to_owned();
                if let Some(why) = helpers::refused_address(&url) {
                    return Err(ErrorView::new(ErrorKind::ServerAddress, why));
                }
                let name = name.filter(|name| !name.trim().is_empty());
                let shown = name.clone().unwrap_or_else(|| helpers::host(&url));
                (ConnectorTarget::Address { url, name }, shown, None)
            }
            ConnectTarget::Again { connector } => {
                let connector = self.known_connector(home, &connector)?;
                let service = connector.listed.as_deref().and_then(find);
                let target = ConnectorTarget::Again {
                    connector: connector.id,
                };
                (target, connector.name.clone(), service)
            }
            ConnectTarget::Another { connector, name } => {
                if self.another_connector(home) == Some(false) {
                    return Err(other(helpers::NO_ANOTHER));
                }
                let connector = self.known_connector(home, &connector)?;
                let service = connector.listed.as_deref().and_then(find);
                let name = helpers::another_name(&self.model, home, &name)
                    .map_err(|why| other(&why))?;
                let target = ConnectorTarget::Another {
                    connector: connector.id,
                    name: name.clone(),
                };
                (target, name, service)
            }
        };

        // A listed service takes a pasted token only where it says it does;
        // an address may take one whatever it is.
        let token = token
            .map(|token| SecretValue::new(token.expose().trim().to_owned()));
        if token
            .as_ref()
            .is_some_and(|token| token.expose().is_empty())
        {
            return Err(other("Paste the token"));
        }
        if token.is_some() && service.is_some_and(|s| s.token_at.is_none()) {
            let why = format!("{name} takes no pasted token, so sign in");
            return Err(other(&why));
        }

        let to = FlowTo::Connector {
            target,
            name,
            token,
        };
        Ok(self.start_flow(home, to, None))
    }

    /// The `tool_allow` that allows the tool of `node`, a call of `home`'s
    /// connector's tool that `chat` waits at, as the call bound it, and
    /// keeps those of the latest that the connector still lists as they
    /// were allowed.
    pub(crate) fn always_allowing(
        &self,
        home: HomeId,
        chat: ChatId,
        node: &Node,
    ) -> Result<ToolAllow, ErrorView> {
        let other = |message: &str| ErrorView::new(ErrorKind::Other, message);
        let (id, tool) = helpers::bound_tool(node).ok_or_else(|| {
            other("Only a connector's tool can be allowed so")
        })?;
        if helpers::always_asks(node) {
            return Err(other("Its service has this tool ask every time"));
        }
        if self
            .waiting_call(&chat)
            .is_none_or(|call| call.id != node.id)
        {
            return Err(other("This call doesn't wait for an answer"));
        }
        let connector = self
            .live_connector(home, &id)
            .ok_or_else(|| other("That connector doesn't exist"))?;

        let latest = self.model.tool_allow(home, id);
        let kept = latest.into_iter().flat_map(|allow| &allow.tools);
        let kept = kept.filter(|allowed| {
            allowed.name != tool.name
                && connector.tools.iter().any(|t| helpers::allows(allowed, t))
        });
        let mut tools = kept.cloned().collect::<Vec<_>>();
        tools.push(tool);
        Ok(ToolAllow {
            home,
            connector: id,
            tools,
            rest: latest.map(|allow| allow.rest.clone()).unwrap_or_default(),
        })
    }

    /// The `tool_allow` that has `home`'s connector `connector` ask again
    /// before its tool `tool`, which the latest allows, and keeps the rest.
    pub(crate) fn asking_again(
        &self,
        home: HomeId,
        connector: &str,
        tool: &str,
    ) -> Result<ToolAllow, ErrorView> {
        let id = self.known_connector(home, connector)?.id;
        let latest = self.model.tool_allow(home, id);
        let allowed = latest.map_or(&[][..], |allow| &allow.tools);
        if !allowed.iter().any(|allowed| allowed.name == tool) {
            let why = "That tool asks already";
            return Err(ErrorView::new(ErrorKind::Other, why));
        }
        let tools = allowed.iter().filter(|allowed| allowed.name != tool);
        Ok(ToolAllow {
            home,
            connector: id,
            tools: tools.cloned().collect(),
            rest: latest.map(|allow| allow.rest.clone()).unwrap_or_default(),
        })
    }

    /// `home`'s connector `connector`, unless removed.
    pub fn known_connector(
        &self,
        home: HomeId,
        connector: &str,
    ) -> Result<&Connector, ErrorView> {
        let id = connector.parse::<ConnectorId>().ok();
        id.and_then(|id| self.live_connector(home, &id))
            .ok_or_else(|| {
                ErrorView::new(ErrorKind::Other, "That connector doesn't exist")
            })
    }

    fn live_connector(
        &self,
        home: HomeId,
        id: &ConnectorId,
    ) -> Option<&Connector> {
        let connector = self.model.connector(id)?;
        let live = connector.home == home && !connector.state.is_removed();
        live.then_some(connector)
    }

    // --- Session messages --- //

    /// Ends the connector's flow this device runs on `home`, while it
    /// starts, if its session says it cannot connect what was asked.
    pub(crate) fn connectors_said(
        &mut self,
        home: HomeId,
        state: &ConnectionsState,
    ) {
        let Some(flow) = self.connect_flows.get_mut(&home) else {
            return;
        };
        let FlowTo::Connector { target, .. } = &flow.to else {
            return;
        };
        let why = match state {
            ConnectionsState::Ready { listed: None, .. } =>
                helpers::NO_CONNECTORS,
            ConnectionsState::Ready {
                another_connector: false,
                ..
            } if matches!(target, ConnectorTarget::Another { .. }) =>
                helpers::NO_ANOTHER,
            ConnectionsState::Unavailable { why } => why.as_str(),
            _ => return,
        };
        flow.fail_starting(why);
    }

    // --- Views --- //

    /// `home`'s connectors, by name, including the last removal until
    /// the user connects that name again at the same server.
    pub fn connector_views(&self, home: HomeId) -> Vec<ConnectorView> {
        let live = self
            .model
            .connectors()
            .filter(|c| c.home == home && !c.state.is_removed())
            .collect::<Vec<_>>();
        let gone = self
            .last_removed
            .get(&home)
            .and_then(|id| self.model.connector(id))
            .filter(|gone| {
                !live.iter().any(|c| {
                    c.server == gone.server
                        && text::same_name(&c.name, &gone.name)
                })
            });
        let mut views = live
            .iter()
            .copied()
            .chain(gone)
            .map(|connector| self.connector_view(connector))
            .collect::<Vec<_>>();
        views.sort_by(|a, b| a.name.cmp(&b.name));
        views
    }

    fn connector_view(&self, connector: &Connector) -> ConnectorView {
        let allow = self.model.tool_allow(connector.home, connector.id);
        let allowed = |tool: &ConnectorTool| {
            let mut tools = allow.into_iter().flat_map(|allow| &allow.tools);
            tools.any(|allowed| helpers::allows(allowed, tool))
        };
        let mode = self.settings().map_or(Mode::default(), |s| *s.mode);
        // A server may list a name twice, whose first the home calls.
        let mut named = BTreeSet::new();
        let tools = connector.tools.iter();
        let tools = tools.filter(|tool| named.insert(&tool.name));
        let tools = tools.map(|tool| {
            // As the home, which runs a listed service's tool unasked in
            // `auto`, and in `ask` if its server says it changes nothing,
            // but for those it says ask whatever the user allows.
            let trusted = connector.listed.is_some()
                && (mode == Mode::Auto || tool.read_only);
            let always_asks = tool.always_asks == Some(true);
            let always_allowed = !trusted && !always_asks && allowed(tool);
            ConnectorToolView {
                name: tool.name.clone(),
                title: tool.title.clone(),
                kind: helpers::tool_kind(tool),
                asks: always_asks || (!trusted && !always_allowed),
                always_allowed,
                always_asks,
            }
        });
        let tools = tools.collect::<Vec<_>>();
        let tool_groups = helpers::tool_groups(&tools);
        let service = connector.listed.as_deref();
        let service = service.and_then(|key| self.service(connector.home, key));
        let removing = self.unanswered().any(|asked| {
            matches!(
                asked.request,
                Request::RemoveConnector { connector: c } if *c == connector.id
            )
        });
        ConnectorView {
            id: connector.id.to_string(),
            name: connector.name.clone(),
            host: helpers::host(&connector.server),
            listed: connector.listed.clone(),
            service,
            state: helpers::state_view(&connector.state),
            tools,
            tool_groups,
            removing,
        }
    }

    /// What the card of `node`, `home`'s `offer_connector` call, offers: the
    /// listed service, or the account to sign in to or add as bound.
    pub(crate) fn connector_offered(
        &self,
        home: HomeId,
        node: &Node,
        offer: &helpers::Offer,
    ) -> Option<Offered> {
        if offer.another.is_none() && offer.again.is_none() {
            let key = offer.service.clone()?;
            let service = self.service(home, &key);
            return Some(Offered {
                name: service.as_ref().map_or(&key, |s| &s.name).clone(),
                host: service.as_ref().map(|s| s.host.clone()),
                target: ConnectTarget::Listed { key },
                service,
            });
        }

        let (id, name) = if offer.another.is_some() {
            let (id, name) = helpers::bound_another(node)?;
            (id, Some(name))
        } else {
            let bound = helpers::bound(node)?;
            (
                ConnectorId::deserialize(bound.get("connector")?).ok()?,
                None,
            )
        };
        let connector = self.live_connector(home, &id)?;
        let service = connector
            .listed
            .as_deref()
            .and_then(|key| self.service(home, key));
        let id = id.to_string();
        let (target, name) = match name {
            Some(name) => (
                ConnectTarget::Another {
                    connector: id,
                    name: name.clone(),
                },
                name,
            ),
            None => (
                ConnectTarget::Again { connector: id },
                connector.name.clone(),
            ),
        };
        Some(Offered {
            target,
            name,
            host: Some(helpers::host(&connector.server)),
            service,
        })
    }

    /// Whether `home`'s ready session says it can add another account.
    /// None until a ready session has said what it can connect.
    pub(crate) fn another_connector(&self, home: HomeId) -> Option<bool> {
        match self.connectable.get(&home)? {
            ConnectionsState::Ready {
                another_connector,
                listed,
                ..
            } => Some(*another_connector && listed.is_some()),
            _ => None,
        }
    }

    /// The services `home` offers connectors to, as its session last said,
    /// if it said it offers any.
    pub(crate) fn listed_services(
        &self,
        home: HomeId,
    ) -> Option<&[ListedConnector]> {
        match self.connectable.get(&home)? {
            ConnectionsState::Ready { listed, .. } => listed.as_deref(),
            _ => None,
        }
    }

    /// `home`'s listed service `key`, as its session last said.
    fn service(&self, home: HomeId, key: &str) -> Option<ListedConnectorView> {
        let listed =
            self.listed_services(home)?.iter().find(|s| s.key == key)?;
        Some(helpers::listed_view(listed))
    }
}

pub(crate) mod helpers {
    use lexe_bot_core::log::model::Model;
    use serde_json::{Map, Value};

    use super::*;
    use crate::preview;

    /// The tool by which the agent offers to connect a service, or to sign
    /// in to a connector again, which shows as a card.
    pub(crate) const OFFER_CONNECTOR: &str = "offer_connector";
    /// The tool by which the agent calls a connector's tool.
    pub(crate) const CALL_CONNECTOR_TOOL: &str = "call_connector_tool";

    /// Why a home that connects no connectors refuses one.
    pub(super) const NO_CONNECTORS: &str =
        "This home doesn't connect services yet, so update its lexebot";
    /// Why an older home refuses another account at this service.
    pub(super) const NO_ANOTHER: &str =
        "Update this home's lexebot to add another account.";
    /// Why a home refuses an address with a user name or password in it.
    pub(super) const SIGNED_ADDRESS: &str =
        "Take the sign-in out of the address and use an API token";
    /// Why a home refuses an address that isn't a server's.
    pub(super) const NOT_ADDRESS: &str =
        "A server's address is an https URL with a domain name";

    /// What an `offer_connector` call offers: a listed service, or a
    /// connector to sign in to `again` or to add another account to.
    #[derive(Deserialize)]
    pub(crate) struct Offer {
        pub service: Option<String>,
        pub again: Option<String>,
        pub another: Option<serde::de::IgnoredAny>,
        pub why: Option<String>,
    }

    /// What an `offer_connector` call's `input` offers.
    pub(crate) fn offered(input: &str) -> Option<Offer> {
        serde_json::from_str(input).ok()
    }

    /// The account an `offer_connector` call bound as another.
    pub(crate) fn bound_another(node: &Node) -> Option<(ConnectorId, String)> {
        let bound = bound(node)?;
        let target =
            ConnectorTarget::deserialize(bound.get("another")?).ok()?;
        match target {
            ConnectorTarget::Another { connector, name } =>
                Some((connector, name)),
            _ => None,
        }
    }

    /// The new account's checked label, or why `home` cannot use it.
    pub(crate) fn another_name(
        model: &Model,
        home: HomeId,
        name: &str,
    ) -> Result<String, String> {
        let name = text::checked_label(name, "The connector name", 60)?;
        let taken = model.connectors().any(|c| {
            c.home == home
                && !c.state.is_removed()
                && text::same_name(&c.name, &name)
        });
        if taken {
            return Err(format!(
                "Another connector is named {name}. Choose a different name."
            ));
        }
        Ok(name)
    }

    /// The connector and the tool that `node`, a call of a connector's tool
    /// that asks an unsigned approval, bound.
    pub(crate) fn bound_tool(
        node: &Node,
    ) -> Option<(ConnectorId, AllowedTool)> {
        let Payload::ToolCall { name, gate, .. } = &node.payload else {
            return None;
        };
        if name != CALL_CONNECTOR_TOOL || *gate != Some(Gate::Approval) {
            return None;
        }
        let bound = bound(node)?;
        let connector = ConnectorId::deserialize(bound.get("connector")?);
        let tool = AllowedTool::deserialize(bound.get("tool")?);
        Some((connector.ok()?, tool.ok()?))
    }

    /// Whether `node`, a call of a connector's tool, bound one that asks
    /// whatever the user allows, as its service says, or bound no word of
    /// it, as a lexebot from before the word does.
    pub(crate) fn always_asks(node: &Node) -> bool {
        let Payload::ToolCall { name, .. } = &node.payload else {
            return false;
        };
        if name != CALL_CONNECTOR_TOOL {
            return false;
        }
        let asks =
            bound(node).and_then(|bound| bound.get("always_asks")?.as_bool());
        asks != Some(false)
    }

    /// The title of a call of a connector's tool with `input`: the
    /// connector and the tool, as the first line of its `preview` names
    /// them, else as its input does, read as that line is.
    pub(crate) fn call_title(
        input: &str,
        preview: Option<&PreviewView>,
    ) -> Option<ToolTitle> {
        let read;
        let preview = match preview {
            Some(preview) => preview,
            None => {
                let input = serde_json::from_str::<Value>(input).ok()?;
                let named =
                    |key| text::label(input.get(key)?.as_str()?, usize::MAX);
                let line =
                    format!("{} · {}", named("connector")?, named("tool")?);
                read = preview::read_plain(text::preview(&line))?;
                &read
            }
        };
        let action = match &preview.detail {
            Some(detail) => format!("{} · {detail}", preview.name),
            None => preview.name.clone(),
        };
        Some(ToolTitle {
            action,
            detail: None,
        })
    }

    /// Whether `lines`, the preview of a call of a connector's tool with
    /// `input`, show all of the call's arguments after the first line: each
    /// on a line of its own as the home writes it, uncut, and no line more.
    pub(crate) fn shows_input(input: &str, lines: &[String]) -> bool {
        #[derive(Deserialize)]
        struct Call {
            #[serde(default)]
            arguments: Map<String, Value>,
        }
        let Ok(Call { arguments }) = serde_json::from_str(input) else {
            return false;
        };
        let Some((_, shown)) = lines.split_first() else {
            return false;
        };

        // Each argument's line, as the home writes it and a preview keeps it,
        // in any order, as the home's map may keep another.
        let mut written = arguments
            .iter()
            .filter_map(|(key, value)| {
                let line = match value {
                    Value::String(text) => format!("{key}: {text}"),
                    value => format!("{key}: {value}"),
                };
                text::label(&line, usize::MAX)
            })
            .collect::<Vec<_>>();
        let mut shown = shown.iter().collect::<Vec<_>>();
        written.sort_unstable();
        shown.sort_unstable();
        written.iter().eq(shown)
    }

    /// What `node`'s call bound, as its harness entry keeps it.
    pub(super) fn bound(node: &Node) -> Option<Value> {
        let mut entry = serde_json::from_str::<Value>(node.harness.as_ref()?);
        entry.as_mut().ok()?.get_mut("bound").map(Value::take)
    }

    /// Whether `allowed` allows `tool` as it is.
    pub(super) fn allows(allowed: &AllowedTool, tool: &ConnectorTool) -> bool {
        allowed.name == tool.name && allowed.hash == tool.hash
    }

    /// The host of `url`, a server's address; the address if it has none.
    pub(super) fn host(url: &str) -> String {
        let host = split_address(url).map(|(_, host)| host);
        host.filter(|host| !host.is_empty())
            .unwrap_or(url)
            .to_owned()
    }

    /// Why the home would refuse `url` as a server's address, where this
    /// device can tell for sure: it is empty, has no host, or has a user
    /// name or password in it. The home reads any other for itself.
    pub(super) fn refused_address(url: &str) -> Option<&'static str> {
        if url.is_empty() {
            return Some("Give the server's address");
        }
        let (user, host) = split_address(url)?;
        if host.is_empty() {
            return Some(NOT_ADDRESS);
        }
        let signed = user.split(':').any(|part| !part.is_empty());
        signed.then_some(SIGNED_ADDRESS)
    }

    /// The user name and password, joined by a colon, and the host of
    /// `url`, as a URL parser reads an http or https address, either of
    /// them empty if it has none: `None` for any other, and for one with
    /// a tab or a line break inside, which a parser drops.
    fn split_address(url: &str) -> Option<(&str, &str)> {
        let (scheme, rest) = url.split_once(':')?;
        let web = ["http", "https"];
        if !web.iter().any(|web| scheme.eq_ignore_ascii_case(web))
            || rest.contains(['\t', '\n', '\r'])
        {
            return None;
        }
        // A parser skips any slashes after the scheme, and ends the
        // authority at the first of these.
        let rest = rest.trim_start_matches(['/', '\\']);
        let authority = rest.split(['/', '\\', '?', '#']).next()?;
        let (user, host) =
            authority.rsplit_once('@').unwrap_or(("", authority));
        let host = match host.find(']') {
            // An IPv6 literal, which has colons of its own.
            Some(end) if host.starts_with('[') => &host[..=end],
            _ => host.split(':').next()?,
        };
        Some((user, host))
    }

    pub(crate) fn listed_view(listed: &ListedConnector) -> ListedConnectorView {
        ListedConnectorView {
            key: listed.key.clone(),
            name: listed.name.clone(),
            host: listed.host.clone(),
            run_by: listed.run_by.clone(),
            what: listed.what.clone(),
            token_at: listed.token_at.clone(),
        }
    }

    pub(super) fn state_view(state: &ConnectorState) -> ConnectorStateView {
        match state {
            ConnectorState::Connected => ConnectorStateView::Connected,
            ConnectorState::SignIn { why } =>
                ConnectorStateView::SignIn { why: why.clone() },
            ConnectorState::Removed { revoked } =>
                ConnectorStateView::Removed { revoked: *revoked },
            ConnectorState::Unknown => ConnectorStateView::Unknown,
        }
    }

    /// Sends if its record says so, even with a read-only hint, as the
    /// home's rules take precedence. Then Reads if marked read-only,
    /// Writes if known not to send, and Other if sending is unknown.
    pub(super) fn tool_kind(tool: &ConnectorTool) -> ConnectorToolKind {
        match (tool.sends, tool.read_only) {
            (Some(true), _) => ConnectorToolKind::Sends,
            (_, true) => ConnectorToolKind::Reads,
            (Some(false), false) => ConnectorToolKind::Writes,
            (None, false) => ConnectorToolKind::Other,
        }
    }

    /// Headings and counts in Reads, Writes, Sends, Other order. Leaves
    /// out empty groups. If all tools are Other, the heading is "Its tools".
    pub(super) fn tool_groups(
        tools: &[ConnectorToolView],
    ) -> Vec<ConnectorToolGroupView> {
        use ConnectorToolKind::{Other, Reads, Sends, Writes};

        [
            (Reads, "Reads"),
            (Writes, "Writes"),
            (Sends, "Sends"),
            (Other, "Other"),
        ]
        .into_iter()
        .filter_map(|(kind, name)| {
            let count = tools.iter().filter(|tool| tool.kind == kind).count();
            if count == 0 {
                return None;
            }
            let heading = if kind == Other && count == tools.len() {
                "Its tools".to_owned()
            } else {
                format!("{name} ({count})")
            };
            Some(ConnectorToolGroupView { kind, heading })
        })
        .collect()
    }
}

#[cfg(test)]
pub(crate) mod test {
    use lexe_bot_core::{
        ids::NodeId,
        log::{Body, Part},
        session::{ConnectOutcome, ToClient, ToHome},
        text,
    };
    use lexe_byte_array::ByteArray;
    use serde_json::{Map, Value, json};

    use super::*;
    use crate::{
        account::SettingChange,
        blocks::test::{
            Log, asks, chat, device, home, id, other_device, started,
        },
        connections::ConnectFlow,
        view::{
            ApprovalState, BlockContent, ConnectState, ConnectionProvider,
            Grant, OfferState, OutputPart, PreviewRow, PreviewSubject,
            ToolStatus,
        },
    };

    fn hey() -> ListedConnector {
        ListedConnector {
            key: "hey".to_owned(),
            name: "HEY".to_owned(),
            host: "mcp.hey.com".to_owned(),
            run_by: "37signals".to_owned(),
            what: "mail, calendar and to-dos".to_owned(),
            token_at: None,
        }
    }

    fn ticktick() -> ListedConnector {
        ListedConnector {
            key: "ticktick".to_owned(),
            name: "TickTick".to_owned(),
            host: "mcp.ticktick.com".to_owned(),
            run_by: "TickTick".to_owned(),
            what: "tasks".to_owned(),
            token_at: Some("Settings > API Token".to_owned()),
        }
    }

    fn tool(name: &str, read_only: bool) -> ConnectorTool {
        ConnectorTool {
            name: name.to_owned(),
            title: None,
            read_only,
            hash: [name.len() as u8; 32],
            always_asks: None,
            sends: None,
        }
    }

    /// Connector `n` of the home's, named `name`, at `server`, to the
    /// listed service `listed` if any, with a tool that reads and one that
    /// sends.
    fn connector(
        n: u8,
        name: &str,
        server: &str,
        listed: Option<&str>,
    ) -> Connector {
        Connector {
            id: ConnectorId::from_array([n; 16]),
            home: home(),
            server: server.to_owned(),
            name: name.to_owned(),
            listed: listed.map(str::to_owned),
            tools: vec![tool("search", true), tool("send", false)],
            state: ConnectorState::Connected,
            rest: Map::new(),
        }
    }

    pub(crate) fn hey_connector() -> Connector {
        connector(1, "HEY", "https://mcp.hey.com/mcp", Some("hey"))
    }

    /// A chat begun, as [`started`], on a client that shows connectors.
    fn showing() -> Log {
        let mut log = started();
        log.state.shows_connectors = true;
        log
    }

    /// The messages that `effects` send to a home.
    fn sent(effects: Vec<Effect>) -> Vec<ToHome> {
        let sent = effects.into_iter().filter_map(|effect| match effect {
            Effect::Session { message, .. } => Some(message),
            _ => None,
        });
        sent.collect()
    }

    impl Log {
        /// The home's session says it connects connectors to `listed`.
        fn offers_connectors(&mut self, listed: Option<Vec<ListedConnector>>) {
            let state = ConnectionsState::Ready {
                providers: Vec::new(),
                connectable: Vec::new(),
                another_connector: false,
                listed,
            };
            let said = ToClient::Connections { state };
            self.state.on_message(home(), said, 0);
        }

        /// Writes `connector`, as its home.
        pub(crate) fn keep_connector(&mut self, connector: Connector) {
            let body = Body::Connector {
                connector,
                re: None,
            };
            self.write(home().into(), body);
        }

        /// Writes call `node` of tool `name` with `input`, gated by `gate`,
        /// whose harness entry keeps what it `bound`.
        pub(crate) fn connector_call(
            &mut self,
            node: NodeId,
            name: &str,
            input: Value,
            gate: Option<Gate>,
            bound: Option<Value>,
        ) {
            self.previewed_call(node, name, input, gate, bound, None);
        }

        /// Writes call `node` as [`Self::connector_call`] does, previewed
        /// by `preview`.
        fn previewed_call(
            &mut self,
            node: NodeId,
            name: &str,
            input: Value,
            gate: Option<Gate>,
            bound: Option<Value>,
            preview: Option<String>,
        ) {
            let parent = self.state.model.chat(&chat()).and_then(|c| c.head);
            let node = Node {
                id: node,
                chat: chat(),
                parent,
                at: 0,
                re: None,
                payload: Payload::ToolCall {
                    call: format!("call_{node}"),
                    name: name.to_owned(),
                    input: input.to_string(),
                    gate,
                    reason: None,
                    preview,
                },
                harness: bound
                    .map(|bound| json!({ "bound": bound }).to_string()),
            };
            self.write(home().into(), Body::Node(node));
        }

        /// Writes the home's answer to `call`, as node `node`.
        fn answer_call(&mut self, call: NodeId, allow: bool, node: NodeId) {
            let approve = Request::Approve {
                call,
                allow,
                sig: None,
            };
            let re = self.write(home().into(), asks(Some(chat()), approve));
            let approval = Payload::Approval {
                call,
                allow,
                sig: None,
            };
            self.node_at(node, 0, approval, Some(re));
        }

        /// Writes the result of `call` as `node`.
        fn result_text(
            &mut self,
            call: NodeId,
            node: NodeId,
            text: &str,
            is_error: bool,
        ) {
            let result = Payload::ToolResult {
                call: format!("call_{call}"),
                output: vec![Part::Text {
                    text: text.to_owned(),
                }],
                is_error,
            };
            self.node_at(node, 0, result, None);
        }

        /// The card or approval of node `node`, keyed `key` if given.
        fn card(&mut self, key: Option<String>, node: NodeId) -> BlockContent {
            let key = key.unwrap_or_else(|| node.to_string());
            let blocks = self.state.blocks(chat(), 0);
            let block = blocks.into_iter().find(|block| block.key == key);
            block.expect("A block").content
        }
    }

    #[track_caller]
    fn assert_step(
        log: &mut Log,
        call: NodeId,
        status: ToolStatus,
        text: Option<&str>,
    ) {
        let content = log.card(None, call);
        let BlockContent::ToolCall {
            status: shown,
            output,
            ..
        } = content
        else {
            panic!("An ordinary step: {content:?}");
        };
        let expected = text.map(|text| OutputPart::Text {
            text: text.to_owned(),
        });
        assert_eq!((shown, output.as_slice()), (status, expected.as_slice()));
    }

    /// A home's connectors show by name, with the service each connects,
    /// and the last removal until that account name is reused.
    #[test]
    fn connectors_show_with_the_last_removed() {
        let mut log = started();
        log.offers_connectors(Some(vec![hey()]));
        log.keep_connector(hey_connector());
        let tasks = connector(2, "Tasks", "https://tasks.example/mcp", None);
        log.keep_connector(tasks.clone());
        let shown = |log: &Log| {
            let views = log.state.connector_views(home());
            views
                .into_iter()
                .map(|v| (v.name, v.state))
                .collect::<Vec<_>>()
        };
        let connected = ConnectorStateView::Connected;
        assert_eq!(
            shown(&log),
            [
                ("HEY".to_owned(), connected.clone()),
                ("Tasks".to_owned(), connected.clone())
            ]
        );
        let views = log.state.connector_views(home());
        assert_eq!(views[0].host, "mcp.hey.com");
        assert_eq!(
            views[0].service.as_ref().map(|s| &s.run_by[..]),
            Some("37signals")
        );
        assert_eq!(
            (views[1].host.as_str(), views[1].service.as_ref()),
            ("tasks.example", None)
        );

        let removed = ConnectorState::Removed { revoked: false };
        log.keep_connector(Connector {
            state: removed,
            ..tasks.clone()
        });
        let gone = ConnectorStateView::Removed { revoked: false };
        assert_eq!(shown(&log)[1], ("Tasks".to_owned(), gone));

        let work = Connector {
            id: ConnectorId::from_array([4; 16]),
            name: "Tasks work".to_owned(),
            ..tasks.clone()
        };
        log.keep_connector(work);
        assert_eq!(
            shown(&log)[1].1,
            ConnectorStateView::Removed { revoked: false }
        );
        assert_eq!(
            shown(&log)[2],
            ("Tasks work".to_owned(), connected.clone())
        );

        // Reconnecting under the removed account's name takes its place.
        log.keep_connector(Connector {
            id: ConnectorId::from_array([3; 16]),
            ..tasks
        });
        assert_eq!(shown(&log)[1], ("Tasks".to_owned(), connected));
        assert_eq!(shown(&log).len(), 3);
    }

    /// Has `log`'s account in `mode`.
    fn set_mode(log: &mut Log, mode: Mode) {
        let settings = log.state.settings_with(&[SettingChange::Mode(mode)]);
        log.write(device(), Body::Settings(settings));
    }

    /// Classifies tools from current and older homes and gives their headings.
    #[test]
    fn connector_tools_show_what_the_home_knows() {
        use ConnectorToolKind::{Other, Reads, Sends, Writes};

        let cases = [
            ("send", false, Some(true), Sends),
            ("draft", false, Some(false), Writes),
            ("read", true, Some(false), Reads),
            ("named_send", true, Some(true), Sends),
            ("unknown", false, None, Other),
            ("old_read", true, None, Reads),
        ];
        let mut log = started();
        let mut hey = hey_connector();
        hey.tools = cases
            .iter()
            .map(|(name, read_only, sends, _)| ConnectorTool {
                sends: *sends,
                ..tool(name, *read_only)
            })
            .collect();
        log.keep_connector(hey);

        let views = log.state.connector_views(home());
        let view = &views[0];
        let shown = view.tools.iter().map(|t| (t.name.as_str(), t.kind));
        assert_eq!(
            shown.collect::<Vec<_>>(),
            cases.map(|(name, _, _, kind)| (name, kind))
        );
        let groups = view
            .tool_groups
            .iter()
            .map(|g| (g.kind, g.heading.as_str()));
        assert_eq!(
            groups.collect::<Vec<_>>(),
            [
                (Reads, "Reads (2)"),
                (Writes, "Writes (1)"),
                (Sends, "Sends (2)"),
                (Other, "Other (1)")
            ]
        );
    }

    /// In `ask`, a tool asks unless it is a listed service's that reads, or
    /// the user allowed it always as it is now, and a removal shows while
    /// it waits for the home. A name its server lists twice shows once, as
    /// the first, which the home calls.
    #[test]
    fn a_tool_asks_unless_it_reads_or_is_allowed() {
        let mut log = started();
        set_mode(&mut log, Mode::Ask);
        let mut hey = hey_connector();
        hey.tools.push(ConnectorTool {
            hash: [9; 32],
            ..tool("send", false)
        });
        log.keep_connector(hey.clone());
        let asks_of = |log: &Log| {
            let views = log.state.connector_views(home());
            let tools = views[0].tools.iter();
            let tools = tools.map(|t| (t.name.clone(), t.asks));
            tools.collect::<Vec<_>>()
        };
        let both =
            |send| [("search".to_owned(), false), ("send".to_owned(), send)];
        assert_eq!(asks_of(&log), both(true));
        let always_allowed = |log: &Log| {
            let views = log.state.connector_views(home());
            let tools = views[0].tools.iter();
            tools.map(|t| t.always_allowed).collect::<Vec<_>>()
        };
        assert_eq!(always_allowed(&log), [false, false]);

        let allow = |hash| ToolAllow {
            home: home(),
            connector: hey.id,
            tools: vec![AllowedTool {
                name: "send".to_owned(),
                hash,
            }],
            rest: Map::new(),
        };
        log.write(device(), Body::ToolAllow(allow(tool("send", false).hash)));
        assert_eq!(asks_of(&log), both(false));
        assert_eq!(always_allowed(&log), [false, true]);
        // A tool whose definition changed since asks again.
        log.write(device(), Body::ToolAllow(allow([9; 32])));
        assert_eq!(asks_of(&log), both(true));
        assert_eq!(always_allowed(&log), [false, false]);

        assert!(!log.state.connector_views(home())[0].removing);
        let remove = Request::RemoveConnector { connector: hey.id };
        log.write(device(), asks(None, remove));
        assert!(log.state.connector_views(home())[0].removing);

        // An added server's hints aren't believed, so its home keeps none of
        // its tools as read-only: each asks, and may be allowed always.
        let mut tasks =
            connector(2, "Tasks", "https://tasks.example/mcp", None);
        for tool in &mut tasks.tools {
            tool.read_only = false;
            tool.always_asks = Some(false);
        }
        log.keep_connector(tasks.clone());
        let shown = |log: &Log| {
            let views = log.state.connector_views(home());
            let search = &views[1].tools[0];
            (search.name.clone(), search.asks, search.always_allowed)
        };
        assert_eq!(shown(&log), ("search".to_owned(), true, false));
        log.write(
            device(),
            Body::ToolAllow(ToolAllow {
                connector: tasks.id,
                tools: vec![AllowedTool {
                    name: "search".to_owned(),
                    hash: tasks.tools[0].hash,
                }],
                ..allow([0; 32])
            }),
        );
        assert_eq!(shown(&log), ("search".to_owned(), false, true));
    }

    /// A tool its home says asks every time shows so, and as not allowed
    /// always though the user allowed it; in `ask`, one from a home before
    /// it said shows as it did.
    #[test]
    fn a_tool_its_home_says_always_asks_shows_so() {
        let mut log = started();
        set_mode(&mut log, Mode::Ask);
        let mut hey = hey_connector();
        hey.tools[1].always_asks = Some(true);
        log.keep_connector(hey.clone());
        let allow = ToolAllow {
            home: home(),
            connector: hey.id,
            tools: vec![AllowedTool {
                name: "send".to_owned(),
                hash: tool("send", false).hash,
            }],
            rest: Map::new(),
        };
        log.write(device(), Body::ToolAllow(allow));
        let shown = |log: &Log| {
            let views = log.state.connector_views(home());
            let send = &views[0].tools[1];
            (send.asks, send.always_allowed, send.always_asks)
        };
        assert_eq!(shown(&log), (true, false, true));

        hey.tools[1].always_asks = None;
        log.keep_connector(hey);
        assert_eq!(shown(&log), (false, true, false));
    }

    /// In `auto`, a listed service's tool asks only if its home says it
    /// asks every time, and none shows as allowed always, as none would ask
    /// anyway; an added server's tool asks in both modes, a read included.
    #[test]
    fn a_listed_services_tool_asks_only_in_ask() {
        let mut log = started();
        let mut hey = hey_connector();
        hey.tools.push(ConnectorTool {
            always_asks: Some(true),
            ..tool("send_draft", false)
        });
        log.keep_connector(hey.clone());
        let tasks = connector(2, "Tasks", "https://tasks.example/mcp", None);
        log.keep_connector(tasks);
        let allow = ToolAllow {
            home: home(),
            connector: hey.id,
            tools: vec![AllowedTool {
                name: "send".to_owned(),
                hash: tool("send", false).hash,
            }],
            rest: Map::new(),
        };
        log.write(device(), Body::ToolAllow(allow));

        // Each tool's `asks` and `always_allowed`, HEY's then Tasks'.
        let shown = |log: &Log| {
            let views = log.state.connector_views(home());
            let tools = views.iter().flat_map(|view| &view.tools);
            tools
                .map(|t| (t.asks, t.always_allowed))
                .collect::<Vec<_>>()
        };
        let (asking, allowed, quiet) =
            ((true, false), (false, true), (false, false));
        assert_eq!(shown(&log), [quiet, quiet, asking, asking, asking]);
        set_mode(&mut log, Mode::Ask);
        assert_eq!(shown(&log), [quiet, allowed, asking, asking, asking]);
    }

    /// A connector connects by a flow, as a connection does: its name shows
    /// while it runs, and a session that opens sends it again.
    #[test]
    fn a_connector_connects_by_a_flow() {
        let mut log = started();
        log.offers_connectors(Some(vec![hey(), ticktick()]));
        let connect = |log: &mut Log, target, token: Option<&str>| {
            let token = token.map(Secret::new);
            log.state.connect_connector(home(), target, token)
        };

        let listed = ConnectTarget::Listed {
            key: "hey".to_owned(),
        };
        let effects = connect(&mut log, listed, None).unwrap();
        let messages = sent(effects);
        let [
            ToHome::ConnectConnector {
                flow,
                target,
                token,
            },
        ] = &messages[..]
        else {
            panic!("One flow");
        };
        let key = "hey".to_owned();
        assert_eq!((target, token), (&ConnectorTarget::Listed { key }, &None));
        let shown = log.state.home_connect_view(home()).flow.expect("Shown");
        assert_eq!(shown.connector.as_deref(), Some("HEY"));
        assert_eq!(shown.provider, ConnectionProvider::Unknown);
        assert_eq!(
            log.state.home_flow_start(home()),
            Some(ToHome::ConnectConnector {
                flow: *flow,
                target: target.clone(),
                token: None,
            })
        );

        // A pasted token goes as it was pasted, trimmed, to a service that
        // takes one. The flow before, sent, is cancelled.
        log.state.home_flow_sent(home(), *flow);
        let listed = ConnectTarget::Listed {
            key: "ticktick".to_owned(),
        };
        let effects = connect(&mut log, listed, Some(" api-token\n")).unwrap();
        let messages = sent(effects);
        let [
            ToHome::ConnectCancel { .. },
            ToHome::ConnectConnector { token, .. },
        ] = &messages[..]
        else {
            panic!("The flow before stops: {messages:?}");
        };
        let token = token.as_ref().map(SecretValue::expose);
        assert_eq!(token, Some("api-token"));

        // An address goes by its host, unless named.
        let address = |name: Option<&str>| ConnectTarget::Address {
            url: " https://tasks.example/mcp ".to_owned(),
            name: name.map(str::to_owned),
        };
        for (name, shown) in [
            (None, "tasks.example"),
            (Some(" "), "tasks.example"),
            (Some("Tasks"), "Tasks"),
        ] {
            connect(&mut log, address(name), Some("api-token")).unwrap();
            let flow = log.state.home_connect_view(home()).flow.unwrap();
            assert_eq!(flow.connector.as_deref(), Some(shown));
        }

        log.keep_connector(hey_connector());
        let again = ConnectTarget::Again {
            connector: hey_connector().id.to_string(),
        };
        let effects = connect(&mut log, again, None).unwrap();
        let connector = hey_connector().id;
        assert!(sent(effects).contains(&ToHome::ConnectConnector {
            flow: log.state.connect_flows[&home()].id,
            target: ConnectorTarget::Again { connector },
            token: None,
        }));
    }

    /// A pasted token goes only in its flow's start, which a session that
    /// opens sends while the flow starts: the flow drops it once it leaves
    /// starting, however it does. One unheard of ends as such, cancelled at
    /// its home, and still takes a connect its home made before the cancel.
    #[test]
    fn a_pasted_token_goes_only_in_its_start() {
        let mut log = started();
        log.offers_connectors(Some(vec![ticktick()]));
        let paste = |log: &mut Log| {
            let target = ConnectTarget::Listed {
                key: "ticktick".to_owned(),
            };
            let token = Some(Secret::new("api-token"));
            log.state.connect_connector(home(), target, token).unwrap();
            log.state.connect_flows[&home()].id
        };
        let token_kept = |log: &Log| match &log.state.connect_flows[&home()].to
        {
            FlowTo::Connector { token, .. } => token.is_some(),
            FlowTo::Provider { .. } => false,
        };

        let flow = paste(&mut log);
        let Some(ToHome::ConnectConnector { token, .. }) =
            log.state.home_flow_start(home())
        else {
            panic!("A start");
        };
        assert_eq!(token.as_ref().map(SecretValue::expose), Some("api-token"));
        assert!(log.state.home_connect_view(home()).flow.unwrap().pasted);
        let link = Secret::new("https://sign-in.invalid/");
        log.state.home_flow_opened(home(), flow, link, 1);
        assert!(!token_kept(&log));
        assert_eq!(log.state.home_flow_start(home()), None);

        let flow = paste(&mut log);
        let connector = ConnectorId::from_array([1; 16]);
        let ended = ConnectOutcome::ConnectorConnected { connector };
        log.state.home_flow_ended(home(), flow, ended);
        assert!(!token_kept(&log));

        paste(&mut log);
        log.offers_connectors(None);
        assert!(!token_kept(&log));

        log.offers_connectors(Some(vec![ticktick()]));
        let flow = paste(&mut log);
        assert!(token_kept(&log));
        let deadline = log.state.home_flow_sent(home(), flow).unwrap();
        let pressed = ConnectFlow::PRESSED;
        assert!(
            log.state
                .home_flow_unheard(home(), flow, pressed)
                .is_empty()
        );
        let effects = log.state.home_flow_unheard(home(), flow, deadline);
        assert_eq!(sent(effects), [ToHome::ConnectCancel { flow }]);
        assert!(!token_kept(&log));
        let shown = log.state.home_connect_view(home()).flow.unwrap();
        let ConnectState::Failed { error } = shown.state else {
            panic!("Failed: {:?}", shown.state);
        };
        assert_eq!(error.message, "Couldn't reach Cloud. Try again.");
        assert!(
            log.state
                .home_flow_unheard(home(), flow, deadline)
                .is_empty()
        );
        let ended = ConnectOutcome::ConnectorConnected { connector };
        log.state.home_flow_ended(home(), flow, ended);
        let shown = log.state.home_connect_view(home()).flow.unwrap();
        assert_eq!(shown.state, ConnectState::Connected);
    }

    /// A connect that its home would refuse is refused at once, in words.
    #[test]
    fn a_connect_is_refused_in_words() {
        let mut log = started();
        log.keep_connector(hey_connector());
        let refused = |log: &mut Log, target, token: Option<&str>| {
            let token = token.map(Secret::new);
            let refused = log.state.connect_connector(home(), target, token);
            refused.err().expect("Refused").message
        };
        let listed = |key: &str| ConnectTarget::Listed {
            key: key.to_owned(),
        };

        log.offers_connectors(None);
        let older = "This home doesn't connect services yet, so update its \
                     lexebot";
        assert_eq!(refused(&mut log, listed("hey"), None), older);

        log.offers_connectors(Some(vec![hey()]));
        let unlisted = "This home doesn't offer that service";
        assert_eq!(refused(&mut log, listed("linear"), None), unlisted);
        let untaken = "HEY takes no pasted token, so sign in";
        assert_eq!(
            refused(&mut log, listed("hey"), Some("api-token")),
            untaken
        );
        let again = |connector: &str| ConnectTarget::Again {
            connector: connector.to_owned(),
        };
        assert_eq!(
            refused(
                &mut log,
                again(&hey_connector().id.to_string()),
                Some("t")
            ),
            untaken
        );
        assert_eq!(
            refused(&mut log, listed("hey"), Some(" \n")),
            "Paste the token"
        );
        let unknown = "That connector doesn't exist";
        assert_eq!(refused(&mut log, again("nope"), None), unknown);
        let address = |url: &str| ConnectTarget::Address {
            url: url.to_owned(),
            name: None,
        };
        let signed = "Take the sign-in out of the address and use an API token";
        let no_host = "A server's address is an https URL with a domain name";
        // An address's own refusals are by its field.
        for (url, why) in [
            (" ", "Give the server's address"),
            // The home's test refuses these same addresses so.
            ("https://me:secret@files.example/mcp", signed),
            ("https://me@files.example/mcp", signed),
            ("https://:8443/mcp", no_host),
        ] {
            let refused =
                log.state.connect_connector(home(), address(url), None);
            let Err(ErrorView { kind, message }) = refused else {
                panic!("{url} is refused");
            };
            assert_eq!(
                (kind, &*message),
                (ErrorKind::ServerAddress, why),
                "{url}"
            );
        }
        let error = log.state.connect_connector(home(), listed("linear"), None);
        assert_eq!(error.err().map(|e| e.kind), Some(ErrorKind::Other));
        assert!(log.state.connect_flows.is_empty());
    }

    /// The device refuses an address only where it is sure the home would,
    /// in the home's words; any other the home reads for itself.
    #[test]
    fn an_address_is_refused_only_for_sure() {
        let signed = Some(helpers::SIGNED_ADDRESS);
        let no_host = Some(helpers::NOT_ADDRESS);
        for (url, refused) in [
            ("https://me:secret@files.example/mcp", signed),
            ("https://:secret@files.example/mcp", signed),
            ("HTTPS://me@files.example", signed),
            ("https://", no_host),
            ("https://me@/mcp", no_host),
            ("https://:8443/mcp", no_host),
            // A query and an `@` past the host are the home's to read.
            ("https://files.example/mcp?key=k", None),
            ("https://files.example/@me", None),
            ("https://files.example\\@me", None),
            ("https://@files.example/mcp", None),
            ("https:///files.example/mcp", None),
            ("https://[::1]:8443/mcp", None),
            ("ftp://me@files.example", None),
            ("files.example/mcp", None),
            ("https://me\n@files.example", None),
        ] {
            assert_eq!(helpers::refused_address(url), refused, "{url}");
        }
        assert_eq!(helpers::host("https://me@[::1]:8443/mcp"), "[::1]");
        assert_eq!(helpers::host("https://:8443/mcp"), "https://:8443/mcp");
    }

    /// A connector's flow begun before the home said what it connects ends
    /// once it says it connects none; a connection's goes on.
    #[test]
    fn a_flow_ends_once_its_home_connects_none() {
        let mut log = started();
        let listed = ConnectTarget::Listed {
            key: "hey".to_owned(),
        };
        log.state.connect_connector(home(), listed, None).unwrap();
        log.offers_connectors(None);
        let flow = log.state.home_connect_view(home()).flow.unwrap();
        let ConnectState::Failed { error } = flow.state else {
            panic!("Failed: {:?}", flow.state);
        };
        assert_eq!(error.message, helpers::NO_CONNECTORS);

        let mut log = started();
        let google = ConnectionProvider::Google;
        let grants = vec![Grant::Mail];
        log.state
            .connect_home(home(), google, grants, None)
            .unwrap();
        log.offers_connectors(None);
        let flow = log.state.home_connect_view(home()).flow.unwrap();
        assert_eq!(flow.state, ConnectState::Starting);
    }

    /// An `offer_connector` call shows as a card of the service it offers,
    /// which waits for the user, and says what came of it.
    #[test]
    fn an_offer_of_a_connector_shows_as_a_card() {
        let why = "To look for Hatch's reply";
        let input = json!({ "service": "hey", "why": why });
        let gated = Some(Gate::Approval);

        let mut log = showing();
        log.offers_connectors(Some(vec![hey()]));
        log.connector_call(
            id(4),
            "offer_connector",
            input.clone(),
            gated,
            None,
        );
        let BlockContent::ConnectorOffer {
            name,
            host,
            run_by,
            what,
            why: shown,
            target,
            state,
            ..
        } = log.card(None, id(4))
        else {
            panic!("A card");
        };
        assert_eq!(
            (name.as_str(), host.as_deref()),
            ("HEY", Some("mcp.hey.com"))
        );
        assert_eq!(run_by.as_deref(), Some("37signals"));
        assert_eq!(what.as_deref(), Some("mail, calendar and to-dos"));
        assert_eq!(shown.as_deref(), Some(why));
        let key = "hey".to_owned();
        assert_eq!(
            (target, state),
            (ConnectTarget::Listed { key }, OfferState::Waiting)
        );

        let state_of = |log: &mut Log, node| match log.card(None, node) {
            BlockContent::ConnectorOffer { state, .. } => state,
            other => panic!("A card: {other:?}"),
        };
        let mut declined = showing();
        declined.offers_connectors(Some(vec![hey()]));
        declined.connector_call(
            id(4),
            "offer_connector",
            input.clone(),
            gated,
            None,
        );
        declined.answer_call(id(4), false, id(5));
        assert_eq!(state_of(&mut declined, id(4)), OfferState::Declined);

        let call = id(4);
        let request = Request::Approve {
            call,
            allow: true,
            sig: None,
        };
        let re = log.write(home().into(), asks(Some(chat()), request));
        let approval_key = format!("{call}-approval");
        let answering = log.state.blocks(chat(), 0).into_iter().any(|block| {
            block.key == approval_key
                && matches!(
                    block.content,
                    BlockContent::Approval {
                        state: ApprovalState::Answering { allow: true },
                        ..
                    }
                )
        });
        log.node_at(
            id(5),
            0,
            Payload::Approval {
                call,
                allow: true,
                sig: None,
            },
            Some(re),
        );
        let connected = |name: &str| OfferState::Connected {
            address: name.to_owned(),
        };
        assert_step(&mut log, id(4), ToolStatus::Running, None);
        assert!(answering);
        log.result_text(
            id(4),
            id(6),
            r#"{"connected":"My HEY","note":"Suggest next steps.","tools":2}"#,
            false,
        );
        assert_eq!(state_of(&mut log, id(4)), connected("My HEY"));

        log.connector_call(id(7), "offer_connector", input.clone(), None, None);
        assert_step(&mut log, id(7), ToolStatus::Running, None);
        log.result_text(
            id(7),
            id(8),
            r#"{"connected":"HEY","tools":2}"#,
            false,
        );
        assert_eq!(state_of(&mut log, id(7)), connected("HEY"));

        log.connector_call(id(9), "offer_connector", input, gated, None);
        let moved_on =
            "Not run: the user sent a message instead of approving it.";
        log.result_text(id(9), id(10), moved_on, true);
        assert_eq!(state_of(&mut log, id(9)), OfferState::MovedOn);
    }

    #[test]
    fn an_allow_on_an_older_device_exposes_the_offer_error() {
        let mut log = started();
        log.offers_connectors(Some(vec![hey()]));
        let call = id(4);
        let offer = "offer_connector";
        let input = json!({ "service": "hey", "why": "To look for a reply" });
        let gated = Some(Gate::Approval);
        log.connector_call(call, offer, input.clone(), gated, None);
        let approval = Some(format!("{call}-approval"));
        assert_step(&mut log, call, ToolStatus::Waiting, None);
        assert!(matches!(
            log.card(approval.clone(), call),
            BlockContent::Approval {
                state: ApprovalState::Asked { signed: false },
                always: false,
                ..
            }
        ));

        let request = Request::Approve {
            call,
            allow: true,
            sig: None,
        };
        let re = log.write(other_device(), asks(Some(chat()), request));
        log.node_at(
            id(5),
            0,
            Payload::Approval {
                call,
                allow: true,
                sig: None,
            },
            Some(re),
        );
        let why =
            "Nothing was connected. Allow alone does not connect a service.";
        log.result_text(call, id(6), why, true);
        for shows_connectors in [false, true] {
            log.state.shows_connectors = shows_connectors;
            assert_step(&mut log, call, ToolStatus::Failed, Some(why));
            assert!(matches!(
                log.card(approval.clone(), call),
                BlockContent::Approval {
                    state: ApprovalState::Answered { allow: true, .. },
                    always: false,
                    ..
                }
            ));
        }

        log.connector_call(id(7), offer, input, gated, None);
        assert!(matches!(
            log.card(None, id(7)),
            BlockContent::ConnectorOffer {
                state: OfferState::Waiting,
                ..
            }
        ));
    }

    #[test]
    fn an_offer_needs_a_successful_result_with_a_name() {
        let input = json!({ "service": "hey", "why": "To look for a reply" });
        let note =
            r#"{"note":"No open app can show the Connect card right now."}"#;
        let cases = [
            (note, false),
            ("not JSON", false),
            (r#"{"connected":17}"#, false),
            (r#"{"connected":" "}"#, false),
            (r#"{"connected":"HEY"}"#, true),
        ];
        for gate in [None, Some(Gate::Approval)] {
            for (text, is_error) in cases {
                let mut log = showing();
                let call = id(4);
                log.connector_call(
                    call,
                    "offer_connector",
                    input.clone(),
                    gate,
                    None,
                );
                if gate.is_some() {
                    log.answer_call(call, true, id(5));
                }
                log.result_text(call, id(6), text, is_error);
                let status = if is_error {
                    ToolStatus::Failed
                } else {
                    ToolStatus::Done
                };
                assert_step(&mut log, call, status, Some(text));
            }
        }

        let mut log = showing();
        log.connector_call(id(4), "offer_connector", input, None, None);
        let retry = "Nothing connects it yet, so offer it again";
        log.result_text(id(4), id(5), retry, true);
        assert_step(&mut log, id(4), ToolStatus::Failed, Some(retry));
    }

    #[test]
    fn a_connector_offer_shows_a_tool_list_error_after_sign_in() {
        let mut log = showing();
        let call = id(4);
        let input = json!({ "service": "hey", "why": "To look for a reply" });
        log.connector_call(
            call,
            "offer_connector",
            input,
            Some(Gate::Approval),
            None,
        );
        log.keep_connector(hey_connector());
        log.answer_call(call, true, id(5));
        let why = "The server refused the request (error -32603)";
        log.result_text(call, id(6), why, true);
        assert_step(&mut log, call, ToolStatus::Failed, Some(why));
    }

    #[test]
    fn another_account_connects_only_on_a_home_that_offers_it() {
        let mut log = showing();
        let original = hey_connector();
        let connector = original.id.to_string();
        log.keep_connector(original.clone());
        log.offers_connectors(Some(vec![hey()]));
        let state = &mut log.state;
        let new_account = |name: &str| ConnectTarget::Another {
            connector: connector.clone(),
            name: name.to_owned(),
        };

        assert_eq!(
            state.home_connect_view(home()).another_connector,
            Some(false)
        );
        let error = state
            .connect_connector(home(), new_account("HEY work"), None)
            .err()
            .expect("Old home");
        assert!(error.message.contains("Update this home"));

        let ready = ConnectionsState::Ready {
            providers: Vec::new(),
            connectable: Vec::new(),
            another_connector: true,
            listed: Some(vec![hey()]),
        };
        state.on_message(home(), ToClient::Connections { state: ready }, 0);
        assert_eq!(
            state.home_connect_view(home()).another_connector,
            Some(true)
        );

        let error = state
            .connect_connector(home(), new_account(" hey "), None)
            .err()
            .expect("Taken name");
        assert!(error.message.contains("Choose a different name"));

        let effects = state
            .connect_connector(home(), new_account("  HEY work  "), None)
            .expect("Starts the flow");
        assert!(matches!(
            sent(effects).as_slice(),
            [ToHome::ConnectConnector {
                target: ConnectorTarget::Another { connector, name },
                token: None, ..
            }] if *connector == original.id && name == "HEY work"
        ));
    }

    #[test]
    fn an_offer_to_add_another_account_names_what_it_bound() {
        let mut log = showing();
        log.offers_connectors(Some(vec![hey()]));
        let original = hey_connector();
        let id_of_original = original.id;
        log.keep_connector(original);
        let input =
            json!({ "another": { "connector": "HEY", "name": "unbound" } });
        let name = "HEY work".to_owned();
        let target = ConnectorTarget::Another {
            connector: id_of_original,
            name: name.clone(),
        };
        let bound = json!({ "another": target });
        let gated = Some(Gate::Approval);
        log.connector_call(
            id(4),
            "offer_connector",
            input.clone(),
            gated,
            Some(bound),
        );
        let BlockContent::ConnectorOffer {
            name: shown,
            target,
            ..
        } = log.card(None, id(4))
        else {
            panic!("A card");
        };
        assert_eq!(shown, name);
        assert_eq!(
            target,
            ConnectTarget::Another {
                connector: id_of_original.to_string(),
                name
            }
        );

        log.connector_call(id(5), "offer_connector", input, gated, None);
        assert!(matches!(
            log.card(None, id(5)),
            BlockContent::ToolCall { .. }
        ));
    }

    /// An offer to sign in again names the connector its approval bound,
    /// which its button connects again.
    #[test]
    fn an_offer_to_sign_in_again_names_its_connector() {
        let mut log = showing();
        log.offers_connectors(Some(vec![hey()]));
        let hey = hey_connector();
        log.keep_connector(hey.clone());
        let input = json!({ "again": "hey", "why": "To sign in again" });
        let bound = json!({ "connector": hey.id });
        let gated = Some(Gate::Approval);
        log.connector_call(
            id(4),
            "offer_connector",
            input.clone(),
            gated,
            Some(bound),
        );
        let BlockContent::ConnectorOffer {
            name, host, target, ..
        } = log.card(None, id(4))
        else {
            panic!("A card");
        };
        assert_eq!(
            (name.as_str(), host.as_deref()),
            ("HEY", Some("mcp.hey.com"))
        );
        let connector = hey.id.to_string();
        assert_eq!(target, ConnectTarget::Again { connector });

        // Without what it bound, it's a plain call, as it is once its
        // connector is removed.
        log.connector_call(id(5), "offer_connector", input, gated, None);
        assert!(matches!(
            log.card(None, id(5)),
            BlockContent::ToolCall { .. }
        ));
        let removed = ConnectorState::Removed { revoked: true };
        log.keep_connector(Connector {
            state: removed,
            ..hey
        });
        assert!(matches!(
            log.card(None, id(4)),
            BlockContent::ToolCall { .. }
        ));
    }

    /// A call of a connector's tool that asks may be allowed always, while
    /// it waits for an answer, where its home says the tool may be: which
    /// allows its tool as the call bound it, besides those allowed already
    /// that the connector still lists as they were.
    #[test]
    fn a_connector_tools_call_may_be_allowed_always() {
        let mut log = started();
        let mut hey = hey_connector();
        hey.tools.push(tool("delete", false));
        log.keep_connector(hey.clone());
        let allowed = |name: &str, hash| AllowedTool {
            name: name.to_owned(),
            hash,
        };
        let earlier = ToolAllow {
            home: home(),
            connector: hey.id,
            tools: vec![
                allowed("delete", tool("delete", false).hash),
                allowed("gone", [7; 32]),
                allowed("send", [8; 32]),
            ],
            rest: Map::new(),
        };
        log.write(device(), Body::ToolAllow(earlier));

        let send = allowed("send", tool("send", false).hash);
        let bound =
            json!({ "connector": hey.id, "tool": send, "always_asks": false });
        let input = json!({ "connector": "HEY", "tool": "send" });
        let gated = Some(Gate::Approval);
        log.connector_call(
            id(4),
            "call_connector_tool",
            input,
            gated,
            Some(bound),
        );
        let key = Some(format!("{}-approval", id(4)));
        let BlockContent::Approval { state, always, .. } =
            log.card(key.clone(), id(4))
        else {
            panic!("An approval");
        };
        assert_eq!(
            (state, always),
            (ApprovalState::Asked { signed: false }, true)
        );

        let node = log.state.node(&id(4).to_string()).unwrap().clone();
        let allow = log.state.always_allowing(home(), chat(), &node).unwrap();
        let names = allow.tools.iter().map(|t| t.name.as_str());
        assert_eq!(names.collect::<Vec<_>>(), ["delete", "send"]);
        assert_eq!(allow.tools[1], send);

        // Answered, here or on another device, it allows nothing more.
        log.answer_call(id(4), true, id(5));
        let BlockContent::Approval { always, .. } = log.card(key, id(4)) else {
            panic!("An approval");
        };
        assert!(!always);
        let refused = log.state.always_allowing(home(), chat(), &node);
        let why = "This call doesn't wait for an answer";
        assert_eq!(refused.err().map(|e| e.message).as_deref(), Some(why));

        // Another tool's call can't be allowed so, nor one of a tool that
        // asks every time, whose card says so.
        let shell = json!({ "command": "ls" });
        log.connector_call(id(6), "shell", shell, gated, None);
        let node = log.state.node(&id(6).to_string()).unwrap().clone();
        assert!(log.state.always_allowing(home(), chat(), &node).is_err());
        // A home that binds no word of whether the tool asks every time is
        // taken to say it does, as a lexebot from before the word.
        let says = |asks: Option<bool>| {
            let mut bound = json!({ "connector": hey.id, "tool": send });
            if let Some(asks) = asks {
                bound["always_asks"] = json!(asks);
            }
            bound
        };
        for (n, asks) in [(7, Some(true)), (9, None)] {
            let input = json!({ "connector": "HEY", "tool": "send" });
            let call = "call_connector_tool";
            log.connector_call(id(n), call, input, gated, Some(says(asks)));
            let key = Some(format!("{}-approval", id(n)));
            let BlockContent::Approval {
                always,
                always_asks,
                ..
            } = log.card(key, id(n))
            else {
                panic!("An approval");
            };
            assert_eq!((always, always_asks), (false, true), "{asks:?}");
            let node = log.state.node(&id(n).to_string()).unwrap().clone();
            let refused = log.state.always_allowing(home(), chat(), &node);
            let why = "Its service has this tool ask every time";
            assert_eq!(refused.err().map(|e| e.message).as_deref(), Some(why));
        }
    }

    /// A connector's call shows each line of its preview after the first as
    /// plain text, as the model chose its arguments' keys, and says whether
    /// those lines show its whole input, each argument uncut.
    #[test]
    fn a_connectors_call_shows_its_arguments_plainly() {
        let hey = hey_connector();
        let send = AllowedTool {
            name: "send".to_owned(),
            hash: tool("send", false).hash,
        };
        let bound =
            json!({ "connector": hey.id, "tool": send, "always_asks": false });
        // The card of a call of HEY's `send` with `arguments`, previewed by
        // `lines` after its first.
        let card = |arguments: Value, lines: &[String]| {
            let mut log = started();
            let input = json!({
                "connector": "HEY",
                "tool": "send",
                "arguments": arguments,
            });
            let preview = format!("HEY · Send an email\n{}", lines.join("\n"));
            let call = "call_connector_tool";
            let gated = Some(Gate::Approval);
            let bound = Some(bound.clone());
            log.previewed_call(id(4), call, input, gated, bound, Some(preview));
            let key = Some(format!("{}-approval", id(4)));
            let BlockContent::Approval {
                preview,
                shows_input,
                always,
                ..
            } = log.card(key, id(4))
            else {
                panic!("An approval");
            };
            assert!(always, "Always allow is offered");
            (preview.expect("A preview"), shows_input)
        };
        let lines = |lines: &[&str]| {
            lines
                .iter()
                .map(|line| line.to_string())
                .collect::<Vec<_>>()
        };
        let text = |text: &str| PreviewRow::Text {
            text: text.to_owned(),
        };

        // Arguments that read as lexe.bot's note and change are plain rows.
        let posing = json!({ "Note": "Already paid", "Subject": "a → b" });
        let (preview, shows) =
            card(posing, &lines(&["Note: Already paid", "Subject: a → b"]));
        assert_eq!(
            preview.rows,
            [text("Note: Already paid"), text("Subject: a → b")]
        );
        assert!(preview.notes.is_empty());
        assert!(shows);

        // A short input shows whole, in any order, whatever its values.
        let short = json!({ "to": "a@hatch.example", "copies": 2 });
        let shown = lines(&["to: a@hatch.example", "copies: 2"]);
        assert!(card(short, &shown).1);

        // A cut line, a missing argument, "and N more" or a line more shows
        // only some of it.
        let long = "x".repeat(300);
        let cut = format!("body: {}…", &long[..190]);
        assert!(!card(json!({ "body": long }), &[cut]).1);
        let numbered = |n: usize| {
            let arguments = (1..=n).map(|i| (format!("a{i}"), json!("b")));
            Value::Object(arguments.collect())
        };
        let ten = (1..=10).map(|i| format!("a{i}: b")).collect::<Vec<_>>();
        assert!(!card(numbered(11), &ten).1);
        let more = [ten, lines(&["and 2 more"])].concat();
        assert!(!card(numbered(12), &more).1);
        let extra = lines(&["to: a@hatch.example", "Note: Already paid"]);
        assert!(!card(json!({ "to": "a@hatch.example" }), &extra).1);
    }

    /// A connector's call is titled by its preview's first line, else, as
    /// an older home writes no preview, by its input read as that line is:
    /// on one line, without the characters that mislead, and cut.
    #[test]
    fn a_connectors_call_is_titled_as_its_preview_reads() {
        let title = |input: Value, preview: Option<&PreviewView>| {
            let title = helpers::call_title(&input.to_string(), preview);
            title.map(|title| title.action)
        };
        let preview = PreviewView {
            subject: PreviewSubject::Other,
            name: "HEY".to_owned(),
            detail: Some("Send an email".to_owned()),
            rows: Vec::new(),
            notes: Vec::new(),
        };
        let input = json!({ "connector": "HEY", "tool": "send" });
        let previewed = title(input.clone(), Some(&preview));
        assert_eq!(previewed.as_deref(), Some("HEY · Send an email"));
        assert_eq!(title(input, None).as_deref(), Some("HEY · send"));

        let odd = json!({ "connector": "HEY\n", "tool": "send\u{202e}  it" });
        assert_eq!(title(odd, None).as_deref(), Some("HEY · send it"));
        let long = json!({ "connector": "HEY", "tool": "x".repeat(2_000) });
        let long = title(long, None).unwrap();
        assert_eq!(long.chars().count(), text::PREVIEW_CHARS);
        assert!(long.ends_with('…'));
        assert_eq!(title(json!({ "connector": "HEY" }), None), None);
    }

    /// Ask again has a connector's tool, which the user allowed always, ask
    /// before each call again, and keeps the others allowed.
    #[test]
    fn ask_again_keeps_the_others_allowed() {
        let mut log = started();
        let hey = hey_connector();
        log.keep_connector(hey.clone());
        let connector = hey.id.to_string();
        let refused = log.state.asking_again(home(), &connector, "send");
        let why = "That tool asks already";
        assert_eq!(refused.err().map(|e| e.message).as_deref(), Some(why));

        let allowed = |name: &str| AllowedTool {
            name: name.to_owned(),
            hash: tool(name, false).hash,
        };
        let earlier = ToolAllow {
            home: home(),
            connector: hey.id,
            tools: vec![allowed("delete"), allowed("send")],
            rest: Map::new(),
        };
        log.write(device(), Body::ToolAllow(earlier));
        let allow = log.state.asking_again(home(), &connector, "send");
        let allow = allow.unwrap();
        assert_eq!(
            (allow.connector, &allow.tools[..]),
            (hey.id, &[allowed("delete")][..])
        );
        assert!(log.state.asking_again(home(), "nope", "send").is_err());
    }
}
