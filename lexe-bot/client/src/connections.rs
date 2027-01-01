//! The user's mail, calendar and files, connected to its homes: each home's
//! connections, as the log says; what it can connect, as its session says,
//! or the account for a cloud home whose session isn't open; and the flow
//! this device runs on it, which may connect a connector instead.

use std::time::Duration;

use lexe_bot_core::{
    ids::{ChatId, ConnectFlowId, ConnectionId, HomeId},
    log::{self, Connection, HomeKind, Request, model::Model},
    session::{
        CONNECTOR_WAIT_SECS, ConnectOutcome, Connectable, ConnectionsState,
        ConnectorTarget, SecretValue, ToHome,
    },
};
use lexe_crypto::rng::SysRng;

use crate::{
    account::AccountState,
    client::Effect,
    connectors,
    intent::Secret,
    view::{
        ConnectFlowView, ConnectState, ConnectableProvider, ConnectableView,
        ConnectionProvider, ConnectionState, ConnectionView, DrawnOpening,
        ErrorKind, ErrorView, Grant, HomeConnectView, HomeState,
    },
};

/// How long a flow has from its press for a session to send it, past which
/// it fails. While this client wakes or starts the flow's home, the flow
/// waits for the home.
pub(crate) const START_WAIT: Duration = match cfg!(test) {
    true => Duration::from_secs(2),
    false => Duration::from_secs(60),
};

/// How long a home has to say a word of a flow sent to it, from the latest
/// send or the close of the session that sent it, past which the flow
/// fails. Once the home has said a word, the flow waits for its end.
///
/// A home older than `connect_begun` says nothing of a connector's flow
/// before its URL or its end. A sign-in reaches its URL after a list of the
/// connector's tools and five requests of half a list's time, so four
/// lists' time outlasts it. A pasted token reaches its end after two lists
/// and one such request, but also after the token's write to the home's
/// vault, which tries for up to two minutes, and a record's append. So on a
/// slow backend a paste may outlast this, and fail though its home connects
/// it after, which then shows, as [`AccountState::home_flow_ended`] says.
pub(crate) const SILENT_WAIT: Duration =
    Duration::from_secs(4 * CONNECTOR_WAIT_SECS);

/// A flow this device runs that connects the user's mail, calendar or
/// files, or a connector, to a home.
pub(crate) struct ConnectFlow {
    pub id: ConnectFlowId,
    pub to: FlowTo,
    state: ConnectState,
    /// The key of the one deadline that counts. Its press arms
    /// [`Self::PRESSED`], and each send, or close of the session that sent
    /// it, arms the next key. Its home's word that it has begun or opened
    /// moves the key past every deadline armed, so that none counts until
    /// the flow is sent again. No key past the press is [`Self::PRESSED`],
    /// so a flow that opened reads as sent.
    deadline: u32,
    /// Whether the opening's connect line started it.
    first_chat: Option<FirstChat>,
}

/// A flow from the opening, with the model and the effort picked for its
/// first message, and whether its composer named that effort.
pub(crate) struct FirstChat {
    pub opening: DrawnOpening,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub names_effort: bool,
}

/// What a flow connects.
pub(crate) enum FlowTo {
    /// `grants` at `provider`.
    Provider {
        provider: log::ConnectionProvider,
        grants: Vec<log::Grant>,
    },
    /// `target`, a service's MCP server, which the user calls `name`: by
    /// `token`, if the user pasted one, which only its start sends, so it
    /// is dropped once the flow leaves starting.
    Connector {
        target: ConnectorTarget,
        name: String,
        token: Option<SecretValue>,
    },
}

impl ConnectFlow {
    /// The deadline its press arms.
    pub const PRESSED: u32 = 0;

    /// A new flow to `to`, starting, from the opening's connect line if
    /// `first_chat`.
    pub fn new(to: FlowTo, first_chat: Option<FirstChat>) -> Self {
        Self {
            id: ConnectFlowId::from_rng(&mut SysRng::new()),
            to,
            state: ConnectState::Starting,
            deadline: Self::PRESSED,
            first_chat,
        }
    }

    /// The message that starts it.
    pub fn start(&self) -> ToHome {
        let flow = self.id;
        match &self.to {
            FlowTo::Provider { provider, grants } => ToHome::Connect {
                flow,
                provider: *provider,
                grants: grants.clone(),
            },
            FlowTo::Connector { target, token, .. } =>
                ToHome::ConnectConnector {
                    flow,
                    target: target.clone(),
                    token: token.clone(),
                },
        }
    }

    /// Fails it for `why`, if it starts still; returns whether it did.
    pub fn fail_starting(&mut self, why: &str) -> bool {
        if self.state != ConnectState::Starting {
            return false;
        }
        let error = ErrorView::new(ErrorKind::Other, why);
        self.first_chat = None;
        self.set_state(ConnectState::Failed { error });
        true
    }

    /// Moves it on to `state`, dropping a pasted token past its start.
    fn set_state(&mut self, state: ConnectState) {
        if state != ConnectState::Starting
            && let FlowTo::Connector { token, .. } = &mut self.to
        {
            *token = None;
        }
        self.state = state;
    }

    /// Moves its deadline past those armed so far, returning the new one.
    fn next_deadline(&mut self) -> u32 {
        self.deadline = self.deadline.wrapping_add(1).max(Self::PRESSED + 1);
        self.deadline
    }

    /// Whether a session sent it. Only a send, or its home's word of it,
    /// moves its deadline past [`Self::PRESSED`].
    fn sent(&self) -> bool {
        self.deadline != Self::PRESSED
    }

    /// Whether its home runs it still, as far as this device knows.
    fn running(&self) -> bool {
        matches!(
            self.state,
            ConnectState::Starting | ConnectState::Open { .. }
        )
    }
}

impl AccountState {
    // --- Intents --- //

    /// Starts connecting `grants` at `provider` on `home`, in the place of
    /// the flow there, which it stops, from the opening's connect line if
    /// `first_chat`. A cloud home asleep wakes for it, and is sent the flow
    /// once its session opens.
    pub fn connect_home(
        &mut self,
        home: HomeId,
        provider: ConnectionProvider,
        grants: Vec<Grant>,
        first_chat: Option<FirstChat>,
    ) -> Result<Vec<Effect>, ErrorView> {
        let other = |message: &str| ErrorView::new(ErrorKind::Other, message);
        let provider = helpers::wire_provider(provider)
            .ok_or_else(|| other("Choose where to connect"))?;
        if grants.is_empty() {
            return Err(other("Choose what to connect"));
        }
        match self.can_connect(home) {
            Some(Err(why)) => return Err(other(why)),
            Some(Ok(connectable)) => {
                let at = connectable.iter().find(|c| c.provider == provider);
                let Some(at) = at else {
                    return Err(other("This home can't connect that provider"));
                };
                let mut wire = grants.iter().map(|g| helpers::wire_grant(*g));
                if !wire.all(|grant| at.grants.contains(&grant)) {
                    let name = provider.name();
                    let why = format!("This home can't connect that at {name}");
                    return Err(other(&why));
                }
            }
            None => (),
        }

        let grants = grants.into_iter().map(helpers::wire_grant).collect();
        let to = FlowTo::Provider { provider, grants };
        Ok(self.start_flow(home, to, first_chat))
    }

    /// Starts a flow to `to` on `home`, in the place of the flow there,
    /// which it stops, from the opening's connect line if `first_chat`.
    pub(crate) fn start_flow(
        &mut self,
        home: HomeId,
        to: FlowTo,
        first_chat: Option<FirstChat>,
    ) -> Vec<Effect> {
        let mut effects = self.dismiss_home_flow(home);
        let flow = ConnectFlow::new(to, first_chat);
        let message = flow.start();
        self.connect_flows.insert(home, flow);
        effects.push(Effect::Session { home, message });
        effects.push(Effect::Ready { home, make: true });
        effects
    }

    /// Forgets the flow this device runs on `home`, which stops it. One
    /// that a session sent is cancelled at the home.
    pub fn dismiss_home_flow(&mut self, home: HomeId) -> Vec<Effect> {
        match self.connect_flows.remove(&home) {
            Some(flow) if flow.running() && flow.sent() =>
                self.cancel_home_flow(home, flow.id),
            _ => Vec::new(),
        }
    }

    /// Cancels flow `flow` at `home`, holding the cancel until a session of
    /// the home takes it.
    fn cancel_home_flow(
        &mut self,
        home: HomeId,
        flow: ConnectFlowId,
    ) -> Vec<Effect> {
        self.held_cancels.insert(flow, home);
        let message = ToHome::ConnectCancel { flow };
        vec![Effect::Session { home, message }]
    }

    /// Sends by `send` the cancels held for `home`'s flows, or for flow
    /// `only` if given, and lets go of each that `send` takes.
    pub fn send_held_cancels(
        &mut self,
        home: HomeId,
        only: Option<ConnectFlowId>,
        mut send: impl FnMut(ToHome) -> bool,
    ) {
        self.held_cancels.retain(|&flow, &mut to| {
            let due = to == home && only.is_none_or(|only| only == flow);
            !(due && send(ToHome::ConnectCancel { flow }))
        });
    }

    // --- Session messages --- //

    /// The message that starts the flow this device runs on `home`, while
    /// it starts: a session that opens sends it, in case the home was out
    /// of reach when it started.
    pub fn home_flow_start(&self, home: HomeId) -> Option<ToHome> {
        let flow = self.connect_flows.get(&home)?;
        (flow.state == ConnectState::Starting).then(|| flow.start())
    }

    /// Flow `flow` on `home` was sent to the home, or the session that sent
    /// it closed, if this device runs it and it starts still. Returns the
    /// flow's new deadline, which replaces those armed before.
    pub fn home_flow_sent(
        &mut self,
        home: HomeId,
        flow: ConnectFlowId,
    ) -> Option<u32> {
        let shown = self.home_flow_mut(home, flow)?;
        (shown.state == ConnectState::Starting).then(|| shown.next_deadline())
    }

    /// Flow `flow` on `home` is at work there, if this device runs it, so
    /// no deadline counts until the flow is sent again.
    pub fn home_flow_begun(&mut self, home: HomeId, flow: ConnectFlowId) {
        if let Some(shown) = self.home_flow_mut(home, flow) {
            shown.next_deadline();
        }
    }

    /// Flow `flow` on `home` opened at `link`, if this device runs it and it
    /// was starting, so no deadline counts.
    pub fn home_flow_opened(
        &mut self,
        home: HomeId,
        flow: ConnectFlowId,
        link: Secret,
        expires_at: u64,
    ) {
        if let Some(shown) = self.home_flow_mut(home, flow)
            && shown.state == ConnectState::Starting
        {
            shown.next_deadline();
            shown.set_state(ConnectState::Open { link, expires_at });
        }
    }

    /// Flow `flow` on `home` ended as `outcome`, so its cancel, if held, is
    /// sent no more. If this device runs it, it ends; one that failed
    /// unheard still takes a connect, which its home may have made before
    /// the cancel reached it. Mail that the opening's connect line connected
    /// starts the first chat.
    pub fn home_flow_ended(
        &mut self,
        home: HomeId,
        flow: ConnectFlowId,
        outcome: ConnectOutcome,
    ) {
        self.held_cancels.remove(&flow);
        let connected = matches!(
            outcome,
            ConnectOutcome::Connected { .. }
                | ConnectOutcome::ConnectorConnected { .. }
        );
        let Some(shown) = self.home_flow_mut(home, flow) else {
            return;
        };
        let failed = matches!(shown.state, ConnectState::Failed { .. });
        if shown.running() || (failed && connected) {
            shown.set_state(helpers::ended(outcome));
            if let Some(first) = shown.first_chat.take()
                && shown.state == ConnectState::Connected
                && let FlowTo::Provider { grants, .. } = &shown.to
                && grants.contains(&log::Grant::Mail)
            {
                self.connected_mail = Some(first);
            }
        }
    }

    /// Flow `flow` on `home` passed deadline `deadline`. If the flow starts
    /// still and the deadline counts, no session sent it in time or its home
    /// said no word of it since, so it fails. If it was sent, it is
    /// cancelled at the home, as a dismissal cancels it.
    pub fn home_flow_unheard(
        &mut self,
        home: HomeId,
        flow: ConnectFlowId,
        deadline: u32,
    ) -> Vec<Effect> {
        let name = self
            .home(&home)
            .map_or("the home", |home| home.name.as_str());
        let why = format!("Couldn't reach {name}. Try again.");
        let Some(shown) = self
            .home_flow_mut(home, flow)
            .filter(|shown| shown.deadline == deadline)
        else {
            return Vec::new();
        };
        if !shown.fail_starting(&why) || !shown.sent() {
            return Vec::new();
        }
        self.cancel_home_flow(home, flow)
    }

    /// `home` failed to start, so the flow this device runs on it fails if
    /// no session sent it yet, as at its press's deadline.
    pub fn home_start_failed(&mut self, home: HomeId) -> Vec<Effect> {
        let Some(flow) = self.connect_flows.get(&home).map(|flow| flow.id)
        else {
            return Vec::new();
        };
        self.home_flow_unheard(home, flow, ConnectFlow::PRESSED)
    }

    fn home_flow_mut(
        &mut self,
        home: HomeId,
        flow: ConnectFlowId,
    ) -> Option<&mut ConnectFlow> {
        self.connect_flows
            .get_mut(&home)
            .filter(|shown| shown.id == flow)
    }

    // --- Views --- //

    /// The name of the connection of `home` that gives what `offer`, called
    /// at the log's record `shown`, offers, as its home counts it: a working
    /// one. Once `allowed`, the latest of those connected after the call, as
    /// the home answers an offer that a connection settled.
    pub(crate) fn offered_by(
        &self,
        home: HomeId,
        offer: &helpers::Offer,
        shown: Option<u64>,
        allowed: bool,
    ) -> Option<String> {
        let named =
            shown.and_then(|shown| offer.named_at(&self.model, home, shown));
        let live = helpers::live(&self.model, home);
        let mut fitting = live.iter().filter(|c| offer.fits(c, named.as_ref()));
        let connection = match shown.filter(|_| allowed) {
            None => fitting.next(),
            Some(since) => fitting
                .filter_map(|c| {
                    let at = self.model.connected_at(&c.id)?;
                    (at > since).then_some((at, c))
                })
                .max_by_key(|(at, _)| *at)
                .map(|(_, c)| c),
        };
        Some(connection?.name(&live))
    }

    /// The provider whose button alone `offer`'s card shows, if it names
    /// one: its `provider`, or that of the connection of `home` its
    /// `account` named when called, at the log's record `shown`.
    pub(crate) fn offered_provider(
        &self,
        home: HomeId,
        offer: &helpers::Offer,
        shown: Option<u64>,
    ) -> Option<log::ConnectionProvider> {
        offer.provider.or_else(|| {
            let named = offer.named_at(&self.model, home, shown?)?;
            Some(named.provider)
        })
    }

    /// The card's line saying that the connection `offer`'s `account`
    /// names, as `home`'s record had it at `shown`, is connected for other
    /// grants: "ada@example.com is connected for calendar. This adds mail."
    /// `None` if it names none, or one broken or granting the offer's.
    pub(crate) fn offer_adds(
        &self,
        home: HomeId,
        offer: &helpers::Offer,
        shown: Option<u64>,
    ) -> Option<String> {
        let named = offer.named_at(&self.model, home, shown?)?;
        let works = named.state == log::ConnectionState::Connected;
        if !works || named.grants.contains(&offer.grant) {
            return None;
        }
        let adds = helpers::grant_words(offer.grant)?;
        let others = named.grants.iter().copied();
        let others = others.filter_map(helpers::grant_words);
        let others = others.collect::<Vec<_>>().join(" and ");
        if others.is_empty() {
            return None;
        }
        let name = named.name(&helpers::live(&self.model, home));
        Some(format!(
            "{name} is connected for {others}. This adds {adds}."
        ))
    }

    /// `home`'s connections, by address: each not disconnected, and the one
    /// it disconnected last, while none of the others is to its account.
    pub fn connection_views(&self, home: HomeId) -> Vec<ConnectionView> {
        let live = self
            .model
            .connections()
            .filter(|c| c.home == home && !c.state.is_disconnected())
            .collect::<Vec<_>>();
        let gone = self
            .last_disconnected
            .get(&home)
            .and_then(|id| self.model.connection(id))
            .filter(|gone| {
                !live.iter().any(|c| helpers::same_account(c, gone))
            });
        let mut views = live
            .iter()
            .copied()
            .chain(gone)
            .map(|connection| self.connection_view(connection))
            .collect::<Vec<_>>();
        views.sort_by(|a, b| a.address.cmp(&b.address));
        views
    }

    fn connection_view(&self, connection: &Connection) -> ConnectionView {
        // Google revokes per account, so a disconnect ends the other homes'
        // connections to the same account too.
        let also_on = match connection.provider {
            log::ConnectionProvider::Google => self
                .model
                .connections()
                .filter(|other| {
                    other.home != connection.home
                        && !other.state.is_disconnected()
                        && helpers::same_account(other, connection)
                })
                .filter_map(|other| self.model.home(&other.home))
                .filter(|home| !home.retired)
                .map(|home| home.name.clone())
                .collect(),
            _ => Vec::new(),
        };
        ConnectionView {
            id: connection.id.to_string(),
            provider: helpers::provider_view(connection.provider),
            address: connection.address.clone(),
            grants: helpers::grant_views(&connection.grants),
            state: helpers::state_view(&connection.state),
            also_on,
            revoke_at: helpers::revoke_at(
                connection.provider,
                &connection.address,
            ),
        }
    }

    /// What `home` can connect, each provider with what it grants there, or
    /// `Err` with why it can't, as its session last said. A cloud home whose
    /// session isn't open, as while it sleeps, can connect what the account
    /// says the backend does, as can one whose connections are starting,
    /// which a flow waits for. None while unknown, as in the moment between
    /// a session's open and its home's first word.
    fn can_connect(
        &self,
        home: HomeId,
    ) -> Option<Result<Vec<Connectable>, &str>> {
        // The account names the providers alone, so a cloud home not heard
        // from is shown what this version grants at each. A grant the home
        // can't connect is refused there, in words.
        let from_account = || {
            let found = self.home(&home);
            let cloud = found.is_some_and(|h| *h.home_kind == HomeKind::Cloud);
            let backend = self.cloud_connectable.as_ref().filter(|_| cloud)?;
            let connectable = backend.iter().map(|&provider| Connectable {
                provider,
                grants: provider.grants().to_vec(),
            });
            Some(Ok(connectable.collect()))
        };
        match self.connectable.get(&home) {
            Some(ConnectionsState::Ready {
                providers,
                connectable,
                ..
            }) => Some(Ok(helpers::connectable(providers, connectable))),
            Some(ConnectionsState::Starting) => from_account(),
            Some(ConnectionsState::Unavailable { why }) => Some(Err(why)),
            Some(ConnectionsState::Unknown) => None,
            None => {
                let open = matches!(
                    self.home_states.get(&home),
                    Some(HomeState::Online { .. })
                );
                from_account().filter(|_| !open)
            }
        }
    }

    /// Whether `home` may connect `grant`, which it may unless it is known
    /// not to.
    pub(crate) fn may_connect(&self, home: HomeId, grant: log::Grant) -> bool {
        match self.can_connect(home) {
            Some(Ok(connectable)) => connectable.iter().any(|c| {
                c.provider != log::ConnectionProvider::Unknown
                    && c.grants.contains(&grant)
            }),
            Some(Err(_)) => false,
            None => true,
        }
    }

    /// What `home` can connect, and the flow this device runs on it.
    pub fn home_connect_view(&self, home: HomeId) -> HomeConnectView {
        let can = self.can_connect(home).map(|can| match can {
            Ok(connectable) => ConnectableView::Ready {
                providers: connectable
                    .iter()
                    .filter(|c| c.provider != log::ConnectionProvider::Unknown)
                    .map(|c| ConnectableProvider {
                        provider: helpers::provider_view(c.provider),
                        grants: helpers::grant_views(&c.grants),
                    })
                    .collect(),
            },
            Err(why) => ConnectableView::Unavailable {
                why: why.to_owned(),
            },
        });
        let flow = self.connect_flows.get(&home).map(|flow| {
            let (provider, grants, connector) = match &flow.to {
                FlowTo::Provider { provider, grants } => (
                    helpers::provider_view(*provider),
                    helpers::grant_views(grants),
                    None,
                ),
                FlowTo::Connector { name, .. } => (
                    ConnectionProvider::Unknown,
                    Vec::new(),
                    Some(name.clone()),
                ),
            };
            ConnectFlowView {
                provider,
                grants,
                connector,
                pasted: matches!(
                    flow.to,
                    FlowTo::Connector { token: Some(_), .. }
                ),
                state: flow.state.clone(),
            }
        });
        let listed = self.listed_services(home).map(|listed| {
            listed
                .iter()
                .map(connectors::helpers::listed_view)
                .collect()
        });
        HomeConnectView {
            another_connector: self.another_connector(home),
            can,
            listed,
            flow,
        }
    }

    /// The provider of `chat`'s home's cloud files, if one alone has them:
    /// that of each of its connections, not disconnected, that grants them.
    pub(crate) fn files_at(
        &self,
        chat: &ChatId,
    ) -> Option<log::ConnectionProvider> {
        let home = self.shown_home(chat)?;
        let mut providers = self
            .model
            .connections()
            .filter(|c| c.home == home && !c.state.is_disconnected())
            .filter(|c| c.grants.contains(&log::Grant::Files))
            .map(|c| c.provider);
        let first = providers.next()?;
        providers.all(|provider| provider == first).then_some(first)
    }
}

impl AccountState {
    // --- Account deletion --- //

    /// The connections that deleting the account has disconnected first:
    /// each not disconnected yet, on a home not retired.
    pub fn live_connections(&self) -> Vec<(HomeId, ConnectionId)> {
        self.model
            .connections()
            .filter(|c| !c.state.is_disconnected())
            .filter(|c| self.model.home(&c.home).is_some_and(|h| !h.retired))
            .map(|c| (c.home, c.id))
            .collect()
    }

    /// Whether a disconnect of `connection` waits for its home's answer.
    pub fn disconnect_asked(&self, connection: ConnectionId) -> bool {
        self.unanswered().any(|asked| {
            matches!(
                asked.request,
                Request::Disconnect { connection: c, .. } if *c == connection
            )
        })
    }

    /// Of `connections`, each the log doesn't show revoked: its address,
    /// and where the user takes lexe.bot's access to it away, if known.
    pub fn unrevoked(
        &self,
        connections: &[ConnectionId],
    ) -> Vec<(String, Option<String>)> {
        let revoked = log::ConnectionState::Disconnected { revoked: true };
        connections
            .iter()
            .filter_map(|id| self.model.connection(id))
            .filter(|c| c.state != revoked)
            .map(|c| {
                let at = helpers::revoke_at(c.provider, &c.address);
                (c.address.clone(), at)
            })
            .collect()
    }
}

pub(crate) mod helpers {
    use serde::Deserialize;

    use super::*;

    /// The tool by which the agent offers to connect the user's mail or
    /// calendar, which shows as a card.
    pub(crate) const OFFER_CONNECTION: &str = "offer_connection";

    /// What a home that says no grants of its own, an older one, connects
    /// at Google and Microsoft: every home has connected mail and calendar
    /// there since before homes said what each provider grants.
    const OLDER_HOME_GRANTS: &[log::Grant] =
        &[log::Grant::Mail, log::Grant::Calendar];

    /// What a home that said `providers` and `said` can connect: each
    /// provider with the grants it said that this version knows, or an
    /// older home's, left out where that is none.
    pub(super) fn connectable(
        providers: &[log::ConnectionProvider],
        said: &[Connectable],
    ) -> Vec<Connectable> {
        let grants = |provider| -> Vec<log::Grant> {
            if said.is_empty() {
                return match provider {
                    log::ConnectionProvider::Google
                    | log::ConnectionProvider::Microsoft =>
                        OLDER_HOME_GRANTS.to_vec(),
                    _ => Vec::new(),
                };
            }
            let said = said.iter().filter(|c| c.provider == provider);
            let grants = said.flat_map(|c| c.grants.iter().copied());
            grants.filter(|g| *g != log::Grant::Unknown).collect()
        };
        let connectable = providers.iter().map(|&provider| Connectable {
            provider,
            grants: grants(provider),
        });
        connectable.filter(|c| !c.grants.is_empty()).collect()
    }

    /// What an `offer_connection` call offers to connect: its `kind`, and
    /// the provider and the account it names, if any.
    #[derive(Deserialize)]
    pub(crate) struct Offer {
        #[serde(rename = "kind")]
        pub grant: log::Grant,
        pub provider: Option<log::ConnectionProvider>,
        pub account: Option<String>,
        /// What the agent will do with the connection; an older call has
        /// none.
        pub why: Option<String>,
    }

    impl Offer {
        /// Whether `connection` gives it, as its home counts it: working,
        /// it grants the kind, and at the provider named, or at that of
        /// `named`, the connection its `account` named when called.
        pub(crate) fn fits(
            &self,
            connection: &Connection,
            named: Option<&Connection>,
        ) -> bool {
            let provider = named.map(|named| named.provider).or(self.provider);
            connection.state == log::ConnectionState::Connected
                && connection.grants.contains(&self.grant)
                && provider.is_none_or(|p| p == connection.provider)
        }

        /// The connection of `home` its `account` named when called, at the
        /// log's record `shown`, though it may have ended since.
        pub(crate) fn named_at(
            &self,
            model: &Model,
            home: HomeId,
            shown: u64,
        ) -> Option<Connection> {
            let account = self.account.as_deref()?;
            let then = model.connections_at(home, shown).cloned();
            let then = then.collect::<Vec<_>>();
            let named = Connection::named(&then, account, Some(self.grant));
            named.ok().cloned()
        }
    }

    /// `home`'s connections that the log doesn't show disconnected, among
    /// which a connection is named.
    pub(super) fn live(model: &Model, home: HomeId) -> Vec<Connection> {
        let live = model.connections().filter(|connection| {
            connection.home == home && !connection.state.is_disconnected()
        });
        live.cloned().collect()
    }

    /// What an `offer_connection` call's `input` offers to connect.
    pub(crate) fn offered(input: &str) -> Option<Offer> {
        serde_json::from_str(input).ok()
    }

    /// `grant` in a sentence's words, as "mail"; `None` for one this
    /// version doesn't know.
    pub(super) fn grant_words(grant: log::Grant) -> Option<&'static str> {
        match grant {
            log::Grant::Mail => Some("mail"),
            log::Grant::Calendar => Some("calendar"),
            log::Grant::Files => Some("files"),
            log::Grant::Unknown => None,
        }
    }

    /// Whether `a` and `b` are to the same account, as far as the log says.
    pub(super) fn same_account(a: &Connection, b: &Connection) -> bool {
        a.provider == b.provider && a.address.eq_ignore_ascii_case(&b.address)
    }

    /// How a flow that ended as `outcome` shows.
    pub(super) fn ended(outcome: ConnectOutcome) -> ConnectState {
        let failed = |why: &str| ConnectState::Failed {
            error: ErrorView::new(ErrorKind::Other, why),
        };
        match outcome {
            ConnectOutcome::Connected { .. }
            | ConnectOutcome::ConnectorConnected { .. } =>
                ConnectState::Connected,
            ConnectOutcome::Failed { why } => failed(&why),
            ConnectOutcome::Expired => ConnectState::Expired,
            ConnectOutcome::Unknown => failed(
                "This version of lexe.bot can't read how the connection ended",
            ),
        }
    }

    /// Where the user takes lexe.bot's access to `address` away at
    /// `provider`.
    pub(super) fn revoke_at(
        provider: log::ConnectionProvider,
        address: &str,
    ) -> Option<String> {
        // The log doesn't say whether a Microsoft account is personal or a
        // work or school one, which take access away in different places,
        // so Microsoft's own mail domains are taken for personal ones.
        let personal = || {
            let domain = address.rsplit_once('@').map_or("", |(_, d)| d);
            let label = domain.split('.').next().unwrap_or_default();
            ["hotmail", "live", "msn", "outlook", "passport"]
                .iter()
                .any(|own| label.eq_ignore_ascii_case(own))
        };
        let url = match provider {
            log::ConnectionProvider::Google =>
                "https://myaccount.google.com/connections",
            log::ConnectionProvider::Microsoft if personal() =>
                "https://account.live.com/consent/Manage",
            log::ConnectionProvider::Microsoft =>
                "https://myapps.microsoft.com",
            log::ConnectionProvider::Dropbox =>
                "https://www.dropbox.com/account/connected_apps",
            log::ConnectionProvider::Unknown => return None,
        };
        Some(url.to_owned())
    }

    pub(crate) fn provider_view(
        provider: log::ConnectionProvider,
    ) -> ConnectionProvider {
        match provider {
            log::ConnectionProvider::Google => ConnectionProvider::Google,
            log::ConnectionProvider::Microsoft => ConnectionProvider::Microsoft,
            log::ConnectionProvider::Dropbox => ConnectionProvider::Dropbox,
            log::ConnectionProvider::Unknown => ConnectionProvider::Unknown,
        }
    }

    pub(super) fn wire_provider(
        provider: ConnectionProvider,
    ) -> Option<log::ConnectionProvider> {
        match provider {
            ConnectionProvider::Google => Some(log::ConnectionProvider::Google),
            ConnectionProvider::Microsoft =>
                Some(log::ConnectionProvider::Microsoft),
            ConnectionProvider::Dropbox =>
                Some(log::ConnectionProvider::Dropbox),
            ConnectionProvider::Unknown => None,
        }
    }

    /// A grant this version knows.
    pub(crate) fn grant_view(grant: log::Grant) -> Option<Grant> {
        match grant {
            log::Grant::Mail => Some(Grant::Mail),
            log::Grant::Calendar => Some(Grant::Calendar),
            log::Grant::Files => Some(Grant::Files),
            log::Grant::Unknown => None,
        }
    }

    /// The grants of `grants` this version knows.
    pub(super) fn grant_views(grants: &[log::Grant]) -> Vec<Grant> {
        grants
            .iter()
            .filter_map(|grant| grant_view(*grant))
            .collect()
    }

    pub(super) fn wire_grant(grant: Grant) -> log::Grant {
        match grant {
            Grant::Mail => log::Grant::Mail,
            Grant::Calendar => log::Grant::Calendar,
            Grant::Files => log::Grant::Files,
        }
    }

    pub(super) fn state_view(state: &log::ConnectionState) -> ConnectionState {
        match state {
            log::ConnectionState::Connected => ConnectionState::Connected,
            log::ConnectionState::Broken { why } =>
                ConnectionState::Broken { why: why.clone() },
            log::ConnectionState::Disconnected { revoked } =>
                ConnectionState::Disconnected { revoked: *revoked },
            log::ConnectionState::Unknown => ConnectionState::Unknown,
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::blocks::test::{home, started};

    /// A sent flow's cancel is held until a session of its home takes it, or
    /// the home says the flow ended. A flow no session sent has none.
    #[test]
    fn a_sent_flows_cancel_is_held_until_taken() {
        let mut log = started();
        let state = &mut log.state;
        let start = |state: &mut AccountState| {
            let target = ConnectorTarget::Listed {
                key: "tasks".to_owned(),
            };
            let name = "Tasks".to_owned();
            let to = FlowTo::Connector {
                target,
                name,
                token: None,
            };
            state.start_flow(home(), to, None);
            state.connect_flows[&home()].id
        };
        let sent = |state: &mut AccountState| {
            let flow = start(state);
            state.home_flow_sent(home(), flow);
            flow
        };
        let taken = |state: &mut AccountState, only| {
            let mut taken = Vec::new();
            state.send_held_cancels(home(), only, |cancel| {
                taken.push(cancel);
                true
            });
            taken
        };

        start(state);
        assert!(state.dismiss_home_flow(home()).is_empty());
        assert!(taken(state, None).is_empty());

        // Held while no session takes it, and for its own flow alone.
        let flow = sent(state);
        let effects = state.dismiss_home_flow(home());
        let cancel = ToHome::ConnectCancel { flow };
        let [Effect::Session { message, .. }] = &effects[..] else {
            panic!("A cancel");
        };
        assert_eq!(*message, cancel);
        state.send_held_cancels(home(), None, |_| false);
        let other = ConnectFlowId::from_rng(&mut SysRng::new());
        assert!(taken(state, Some(other)).is_empty());
        assert_eq!(taken(state, Some(flow)), [cancel]);
        assert!(taken(state, None).is_empty());

        let flow = sent(state);
        state.dismiss_home_flow(home());
        state.home_flow_ended(home(), flow, ConnectOutcome::Expired);
        assert!(taken(state, None).is_empty());
    }
}
