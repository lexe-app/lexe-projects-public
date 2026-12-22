//! The services whose connectors the agent may offer: each one's official
//! MCP server and the authorization server it must name.
//!
//! An entry names in a comment the page its server's address was taken
//! from, the day its metadata was probed, and what the probe showed. A
//! service is listed only if the probe showed its authorization server, a
//! client document (CIMD) or registration (DCR), and PKCE with S256.

use lexe_bot_core::{
    deploy::Deployment, log::Connector, session::ListedConnector,
};
use reqwest::Url;

use crate::update;

/// A listed service.
pub(crate) struct Listed {
    /// Names it to the agent and the clients.
    pub key: &'static str,
    pub name: &'static str,
    /// Who runs its server.
    pub run_by: &'static str,
    /// What the agent reaches through it, for the clients' card.
    pub what: &'static str,
    /// Its server's address.
    pub server: &'static str,
    /// The authorization server its server must name, as the probe read it.
    pub issuer: &'static str,
    /// Tools that ask whatever the server's annotations say.
    pub always_ask: &'static [&'static str],
    /// Its tools that reach other people, `None` until they are read from
    /// its documentation, while each of its tools that may change something
    /// asks every time.
    pub sends: Option<&'static [&'static str]>,
    /// Where a person makes an API token that its server takes in place of
    /// a sign-in, if its page says it takes one.
    pub token_at: Option<&'static str>,
}

impl Listed {
    /// The listed service named `key`.
    pub(crate) fn find(key: &str) -> Option<&'static Self> {
        LIST.iter().find(|listed| listed.key == key)
    }

    /// The listed service whose server has `server`'s host, whatever the
    /// path or port, and whether or not a deployment offers it.
    pub(crate) fn at(server: &str) -> Option<&'static Self> {
        let server = Url::parse(server).ok()?;
        let host = helpers::host(&server)?;
        LIST.iter().find(|listed| {
            let url = Url::parse(listed.server).expect("A listed URL");
            helpers::host(&url) == Some(host)
        })
    }

    /// The listed service whose rules hold for `connector`'s tools: the one
    /// its key names, else the one [`at`](Self::at) its server, which the
    /// person added by its address.
    pub(crate) fn ruling(connector: &Connector) -> Option<&'static Self> {
        let named = connector.listed.as_deref().and_then(Self::find);
        named.or_else(|| Self::at(&connector.server))
    }

    /// The services that a home whose backend is at `backend_url` offers,
    /// by [`Self::offered`]. A backend of neither deployment, as a test's,
    /// offers what staging does.
    pub(crate) fn all_offered(backend_url: &str) -> Vec<&'static Self> {
        let deployment = update::helpers::deployment(backend_url);
        let deployment = deployment.unwrap_or(Deployment::Staging);
        LIST.iter().filter(|l| l.offered(deployment)).collect()
    }

    /// Whether `deployment` offers it: prod, only once its tools that
    /// reach other people are named.
    pub(crate) fn offered(&self, deployment: Deployment) -> bool {
        deployment != Deployment::Prod || self.sends.is_some()
    }

    /// It as its home tells the clients.
    pub(crate) fn shown(&self) -> ListedConnector {
        let server = Url::parse(self.server).expect("A listed URL");
        ListedConnector {
            key: self.key.to_owned(),
            name: self.name.to_owned(),
            host: server.host_str().unwrap_or_default().to_owned(),
            run_by: self.run_by.to_owned(),
            what: self.what.to_owned(),
            token_at: self.token_at.map(str::to_owned),
        }
    }
}

/// The list, HEY and TickTick first.
pub(crate) const LIST: &[Listed] = &[
    // https://www.hey.com/ai/, probed 2026-12-20: CIMD and DCR, S256. Its
    // tools that reach other people, as https://www.hey.com/ai/tools/ listed
    // them on 2026-12-21, are its `sends`.
    Listed {
        key: "hey",
        name: "HEY",
        run_by: "37signals",
        what: "mail, calendar and to-dos",
        server: "https://mcp.hey.com/mcp",
        issuer: "https://app.hey.com",
        always_ask: &[],
        sends: Some(&["send_draft"]),
        token_at: None,
    },
    // https://help.ticktick.com/articles/7438129581631995904, probed
    // 2026-12-20: DCR, S256, no refresh tokens. The page says its server
    // takes the API token too.
    Listed {
        key: "ticktick",
        name: "TickTick",
        run_by: "TickTick",
        what: "tasks",
        server: "https://mcp.ticktick.com",
        issuer: "https://ticktick.com/",
        always_ask: &[],
        sends: None,
        token_at: Some(
            "In the web app: Settings > Account & Security > API Token",
        ),
    },
    // https://airtable.com/developers/agents/mcp/getting-started, probed
    // 2026-12-20: CIMD and DCR, S256. Its tools that reach other people, as
    // https://airtable.com/developers/agents/mcp/tools listed them on
    // 2026-12-21, are its `sends`.
    Listed {
        key: "airtable",
        name: "Airtable",
        run_by: "Airtable",
        what: "bases and records",
        server: "https://mcp.airtable.com/mcp",
        issuer: "https://airtable.com/oauth2/v1",
        always_ask: &[],
        sends: Some(&[
            "submit_form",
            "create_automation",
            "update_automation",
            "create_interface",
        ]),
        token_at: None,
    },
    // https://developer.calendly.com/docs/mcp/calendly-mcp-server, probed
    // 2026-12-20: DCR, S256. Its tools that reach other people, as
    // https://developer.calendly.com/docs/mcp/supported-tools listed them on
    // 2026-12-21, are its `sends`.
    Listed {
        key: "calendly",
        name: "Calendly",
        run_by: "Calendly",
        what: "scheduling and meetings",
        server: "https://mcp.calendly.com",
        issuer: "https://calendly.com/",
        always_ask: &[],
        sends: Some(&[
            "meetings-create_invitee",
            "meetings-cancel_event",
            "meetings-create_invitee_no_show",
            "organizations-create_organization_invitation",
            "organizations-revoke_organization_invitation",
            "shares-create_share",
            "scheduling_links-create_single_use_scheduling_link",
        ]),
        token_at: None,
    },
    // https://developer.clickup.com/docs/connect-an-ai-assistant-to-clickups-mcp-server,
    // probed 2026-12-20: CIMD and DCR, S256.
    Listed {
        key: "clickup",
        name: "ClickUp",
        run_by: "ClickUp",
        what: "tasks and docs",
        server: "https://mcp.clickup.com/mcp",
        issuer: "https://mcp.clickup.com",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://developers.cloudflare.com/agents/model-context-protocol/mcp-servers-for-cloudflare/,
    // probed 2026-12-20: CIMD and DCR, S256.
    Listed {
        key: "cloudflare",
        name: "Cloudflare",
        run_by: "Cloudflare",
        what: "domains, sites and their settings",
        server: "https://mcp.cloudflare.com/mcp",
        issuer: "https://mcp.cloudflare.com",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://dev.evernote.com/mcp, probed 2026-12-20: DCR, S256.
    Listed {
        key: "evernote",
        name: "Evernote",
        run_by: "Evernote",
        what: "notes",
        server: "https://mcp.evernote.com/mcp",
        issuer: "https://accounts.evernote.com",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://www.fastmail.com/blog/an-mcp-server-for-fastmail/, probed
    // 2026-12-20: CIMD and DCR, S256.
    Listed {
        key: "fastmail",
        name: "Fastmail",
        run_by: "Fastmail",
        what: "mail, calendar and contacts",
        server: "https://api.fastmail.com/mcp",
        issuer: "https://api.fastmail.com",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://docs.fireflies.ai/getting-started/mcp-configuration, probed
    // 2026-12-20: CIMD and DCR, S256.
    Listed {
        key: "fireflies",
        name: "Fireflies.ai",
        run_by: "Fireflies",
        what: "meeting transcripts",
        server: "https://api.fireflies.ai/mcp",
        issuer: "https://api.fireflies.ai/",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://www.granola.ai/blog/granola-mcp, probed 2026-12-20: CIMD and
    // DCR, S256.
    Listed {
        key: "granola",
        name: "Granola",
        run_by: "Granola",
        what: "meeting notes",
        server: "https://mcp.granola.ai/mcp",
        issuer: "https://mcp-auth.granola.ai",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://linear.app/docs/mcp, probed 2026-12-20: CIMD and DCR, S256.
    Listed {
        key: "linear",
        name: "Linear",
        run_by: "Linear",
        what: "issues and projects",
        server: "https://mcp.linear.app/mcp",
        issuer: "https://mcp.linear.app",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://docs.mercury.com/docs/connecting-mercury-mcp, probed
    // 2026-12-20: CIMD and DCR, S256. Its tools that move money, as
    // https://docs.mercury.com/docs/supported-tools-on-mercury-mcp listed
    // them on 2026-12-21, always ask.
    Listed {
        key: "mercury",
        name: "Mercury",
        run_by: "Mercury",
        what: "bank accounts and transactions",
        server: "https://mcp.mercury.com/mcp",
        issuer: "https://mcp.mercury.com/",
        always_ask: &[
            "requestSendMoney",
            "requestTransferMoney",
            "approveReimbursement",
        ],
        sends: None,
        token_at: None,
    },
    // https://developers.notion.com/guides/mcp/get-started-with-mcp, probed
    // 2026-12-20: CIMD and DCR, S256.
    Listed {
        key: "notion",
        name: "Notion",
        run_by: "Notion",
        what: "pages and databases",
        server: "https://mcp.notion.com/mcp",
        issuer: "https://mcp.notion.com",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://docs.stripe.com/mcp, probed 2026-12-20: DCR, S256. Its tools
    // that move money, as that page listed them on 2026-12-21, always ask:
    // `stripe_api_write` makes refunds among its writes.
    Listed {
        key: "stripe",
        name: "Stripe",
        run_by: "Stripe",
        what: "payments, customers and invoices",
        server: "https://mcp.stripe.com",
        issuer: "https://access.stripe.com/mcp",
        always_ask: &[
            "send_money",
            "transfer_money",
            "convert_currency",
            "stripe_api_write",
        ],
        sends: None,
        token_at: None,
    },
    // https://www.todoist.com/help/todoist/todoist-and-ai/connect-todoist-to-an-ai-assistant-xMSzFfHng,
    // probed 2026-12-20: CIMD and DCR, S256. Its tools that reach other
    // people, which its server's source, https://github.com/Doist/todoist-ai,
    // marked open world on 2026-12-21, are its `sends`.
    Listed {
        key: "todoist",
        name: "Todoist",
        run_by: "Doist",
        what: "tasks and projects",
        server: "https://ai.todoist.net/mcp",
        issuer: "https://todoist.com",
        always_ask: &[],
        sends: Some(&[
            "add-tasks",
            "update-tasks",
            "manage-assignments",
            "add-comments",
            "add-reminders",
            "update-reminders",
            "set-user-status",
            "export-project",
            "add-template",
            "update-template",
        ]),
        token_at: None,
    },
    // https://github.com/atlassian/trello-mcp-server, probed 2026-12-20:
    // CIMD and DCR, S256, at Atlassian's authorization server.
    Listed {
        key: "trello",
        name: "Trello",
        run_by: "Atlassian",
        what: "boards and cards",
        server: "https://mcp.trello.com/v1",
        issuer: "https://auth.atlassian.com/VCeDsk8ZHncYF1g234fKtc4lNipbBhu3",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://docs.wise.com/mcp/wise-mcp, probed 2026-12-20: CIMD alone,
    // S256. That page said on 2026-12-21 that its tools move no money: they
    // read, and make quotes.
    Listed {
        key: "wise",
        name: "Wise",
        run_by: "Wise",
        what: "balances, transfers and quotes",
        server: "https://mcp.wise.com/mcp",
        issuer: "https://mcp.wise.com",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://dev.wix.com/docs/sdk/articles/use-the-wix-mcp/about-the-wix-mcp,
    // probed 2026-12-20: DCR, S256.
    Listed {
        key: "wix",
        name: "Wix",
        run_by: "Wix",
        what: "sites and stores",
        server: "https://mcp.wix.com/mcp",
        issuer: "https://mcp.wix.com",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
    // https://wordpress.com/support/mcp/mcp-server/, probed 2026-12-20:
    // DCR, S256.
    Listed {
        key: "wordpress",
        name: "WordPress.com",
        run_by: "Automattic",
        what: "sites and posts",
        server: "https://public-api.wordpress.com/wpcom/v2/mcp/v1",
        issuer: "https://public-api.wordpress.com",
        always_ask: &[],
        sends: None,
        token_at: None,
    },
];

mod helpers {
    use super::*;

    /// `url`'s host as hosts compare: in lower case, as [`Url`] writes it,
    /// and without a trailing dot.
    pub(super) fn host(url: &Url) -> Option<&str> {
        Some(url.host_str()?.trim_end_matches('.'))
    }
}

#[cfg(test)]
mod test {
    use std::collections::HashSet;

    use lexe_bot_core::log::ConnectorState;
    use lexe_byte_array::ByteArray;

    use super::*;

    /// Each entry's addresses are https, without a query, and its key,
    /// name and server's host are its alone.
    #[test]
    fn the_list_holds() {
        let keys = LIST.iter().map(|listed| listed.key).collect::<Vec<_>>();
        assert_eq!(keys[..2], ["hey", "ticktick"]);
        assert_eq!(keys.iter().collect::<HashSet<_>>().len(), LIST.len());
        let names = LIST.iter().map(|listed| listed.name);
        assert_eq!(names.collect::<HashSet<_>>().len(), LIST.len());

        for listed in LIST {
            let key = listed.key;
            let is_key = |byte: u8| byte.is_ascii_lowercase() || byte == b'-';
            assert!(key.bytes().all(is_key), "{key}");
            assert!(!listed.what.is_empty(), "{key}");
            let ours = |address: &str| {
                let url = Url::parse(address).unwrap();
                url.scheme() == "https" && url.query().is_none()
            };
            assert!(ours(listed.server), "{key}");
            assert!(ours(listed.issuer), "{key}");
            let at = Listed::at(listed.server).map(|at| at.key);
            assert_eq!(at, Some(key), "{key}");
        }
    }

    /// Prod offers a service only once its tools that reach other people
    /// are named.
    #[test]
    fn prod_waits_for_the_sending_tools() {
        let hey = Listed::find("hey").unwrap();
        assert!(Listed::find("nope").is_none());
        let unread = Listed {
            sends: None,
            ..*hey
        };
        assert!(unread.offered(Deployment::Staging));
        assert!(!unread.offered(Deployment::Prod));
        let read = Listed {
            sends: Some(&["send_email"]),
            ..*hey
        };
        assert!(read.offered(Deployment::Prod));

        let prod = Deployment::Prod.origins().backend;
        assert!(Listed::all_offered(prod).iter().all(|l| l.sends.is_some()));
        let staging = Deployment::Staging.origins().backend;
        assert_eq!(Listed::all_offered(staging).len(), LIST.len());
        assert_eq!(Listed::all_offered("http://127.0.0.1:1").len(), LIST.len());
        assert_eq!(hey.shown().host, "mcp.hey.com");
    }

    /// A listed service's rules hold for a connector that its key names, or
    /// whose server has its host, as hosts compare, whatever the path or
    /// port.
    #[test]
    fn a_listed_services_rules_follow_its_host() {
        let connector = |server: &str, listed: Option<&str>| Connector {
            id: ByteArray::from_array([1; 16]),
            home: ByteArray::from_array([2; 16]),
            server: server.to_owned(),
            name: "Mine".to_owned(),
            listed: listed.map(str::to_owned),
            tools: Vec::new(),
            state: ConnectorState::Connected,
            rest: Default::default(),
        };
        let ruling = |server, listed| {
            Listed::ruling(&connector(server, listed)).map(|l| l.key)
        };
        let addresses = [
            "https://mcp.hey.com/mcp",
            "https://mcp.hey.com/mcp/",
            "https://MCP.Hey.COM/other?x=1",
            "https://mcp.hey.com:443/mcp",
            "https://mcp.hey.com:8443/mcp",
            "https://mcp.hey.com./mcp",
        ];
        for address in addresses {
            assert_eq!(ruling(address, None), Some("hey"), "{address}");
        }
        let elsewhere = [
            "https://hey.com/mcp",
            "https://mcp.hey.com.example/mcp",
            "https://xmcp.hey.com/mcp",
            "not an address",
        ];
        for address in elsewhere {
            assert_eq!(ruling(address, None), None, "{address}");
        }
        // A listed service's key names it wherever its server moves.
        assert_eq!(ruling("https://new.hey.example", Some("hey")), Some("hey"));
        assert_eq!(ruling("https://mcp.hey.com", Some("gone")), Some("hey"));
    }
}
