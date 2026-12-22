//! The services whose connectors the agent may offer: each one's official
//! MCP server and the authorization server it must name.
//!
//! An entry names in a comment the page its server's address was taken
//! from, the day its metadata was probed, and what the probe showed. A
//! service is listed only if the probe showed its authorization server, a
//! client document (CIMD) or registration (DCR), and PKCE with S256.

use std::collections::HashSet;

use lexe_bot_core::{
    deploy::Deployment,
    log::{Connector, ConnectorTool},
    session::ListedConnector,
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
    /// Its other tools, which reach no one else, reads included, read from
    /// where `sends` was, and empty while `sends` is `None`. Any tool that
    /// neither names and its server doesn't mark read-only is held to reach
    /// other people ([`Self::may_send`]), as one added later might.
    pub others: &'static [&'static str],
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

    /// Whether its rules hold `tool` to reach other people: `sends` names
    /// it, or, once `sends` is read, it isn't marked read-only and `others`
    /// doesn't name it.
    pub(crate) fn may_send(&self, tool: &ConnectorTool) -> bool {
        let name = tool.name.as_str();
        self.sends.is_some_and(|sends| {
            sends.contains(&name)
                || (!tool.read_only && !self.others.contains(&name))
        })
    }

    /// Whether `tool` asks whatever the user allows under its rules: it may
    /// reach other people ([`Self::may_send`]), the list has it always ask,
    /// or it may change something while `sends` is unread, as any such
    /// might reach other people.
    pub(crate) fn always_asks(&self, tool: &ConnectorTool) -> bool {
        self.may_send(tool)
            || self.always_ask.contains(&tool.name.as_str())
            || (self.sends.is_none() && !tool.read_only)
    }

    /// Warns of each tool that its `sends` or `others` names and `listed`,
    /// the names its server lists, lacks, as a renamed or removed tool
    /// would be. Its rules already hold a renamed tool to reach other
    /// people unless its server marks it read-only.
    pub(crate) fn warn_unlisted<'a>(
        &self,
        listed: impl IntoIterator<Item = &'a str>,
    ) {
        let listed = listed.into_iter().collect::<HashSet<_>>();
        let named = self.sends.unwrap_or_default().iter().chain(self.others);
        let service = self.name;
        for tool in named.filter(|tool| !listed.contains(*tool)) {
            tracing::warn!(
                "{service} lists no tool {tool}, which the catalog names"
            );
        }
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
    // them on 2026-12-21, are its `sends`, and its other tools, as that
    // page listed them on 2026-12-22, its `others`.
    Listed {
        key: "hey",
        name: "HEY",
        run_by: "37signals",
        what: "mail, calendar and to-dos",
        server: "https://mcp.hey.com/mcp",
        issuer: "https://app.hey.com",
        always_ask: &[],
        sends: Some(&["send_draft"]),
        others: &[
            "get_me",
            "get_hey_guide",
            "get_by_url",
            "get_imbox",
            "get_feed",
            "get_paper_trail",
            "get_reply_later",
            "get_set_aside",
            "get_bubble_up",
            "search_mail",
            "get_thread",
            "get_message",
            "list_drafts",
            "get_draft",
            "list_labels",
            "get_screener",
            "list_contacts",
            "get_contact",
            "list_calendars",
            "get_calendar_items",
            "get_day",
            "get_week",
            "create_draft",
            "reply_draft",
            "update_draft",
            "delete_draft",
            "move_to_imbox",
            "move_to_feed",
            "move_to_paper_trail",
            "move_to_reply_later",
            "move_to_set_aside",
            "mark_seen",
            "mark_unseen",
            "schedule_bubble_up",
            "cancel_bubble_up",
            "add_label",
            "remove_label",
            "screen_out_sender",
            "create_todo",
            "update_todo",
            "complete_todo",
            "uncomplete_todo",
            "delete_todo",
        ],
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
        others: &[],
        token_at: Some(
            "In the web app: Settings > Account & Security > API Token",
        ),
    },
    // https://airtable.com/developers/agents/mcp/getting-started, probed
    // 2026-12-20: CIMD and DCR, S256. Its tools that reach other people, as
    // https://airtable.com/developers/agents/mcp/tools listed them on
    // 2026-12-21, are its `sends`, and its other tools, as that page listed
    // them on 2026-12-22, its `others`.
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
        others: &[
            "delete_automation",
            "fetch_automation_input_data",
            "get_automation",
            "get_create_automation_instructions",
            "list_automations",
            "create_base",
            "list_bases",
            "list_permission_sets",
            "search_bases",
            "create_field",
            "update_field",
            "get_form_schema",
            "delete_interface",
            "delete_page",
            "list_records_for_page",
            "get_record_for_page",
            "get_page_layout",
            "describe_page_element",
            "describe_page_type",
            "describe_custom_element",
            "list_pages_for_base",
            "get_custom_element_documentation",
            "create_records_for_table",
            "delete_records_for_table",
            "display_records_for_table",
            "list_records_for_table",
            "revert_action",
            "search_candidate_linked_records",
            "search_records",
            "update_records_for_table",
            "create_table",
            "delete_table",
            "get_table_schema",
            "list_views_for_table",
            "list_tables_for_base",
            "update_table",
            "list_workspaces",
            "list_external_accounts",
        ],
        token_at: None,
    },
    // https://developer.calendly.com/docs/mcp/calendly-mcp-server, probed
    // 2026-12-20: DCR, S256. Its tools that reach other people, as
    // https://developer.calendly.com/docs/mcp/supported-tools listed them on
    // 2026-12-21, are its `sends`, and its other tools, as that page listed
    // them on 2026-12-22, its `others`.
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
        others: &[
            "event_types-create_event_type",
            "event_types-update_event_type",
            "event_types-list_event_types",
            "event_types-get_event_type",
            "event_types-list_event_type_available_times",
            "event_types-list_event_type_availability_schedule",
            "event_types-update_event_type_availability_schedule",
            "locations-list_user_meeting_locations",
            "meetings-list_events",
            "meetings-get_event",
            "meetings-list_event_invitees",
            "meetings-get_event_invitee",
            "availability-list_user_availability_schedules",
            "availability-get_user_availability_schedule",
            "availability-list_user_busy_times",
            "meetings-get_invitee_no_show",
            "meetings-delete_invitee_no_show",
            "routing_forms-list_routing_forms",
            "routing_forms-get_routing_form",
            "routing_forms-list_routing_form_submissions",
            "routing_forms-get_routing_form_submission",
            "users-get_current_user",
            "users-get_user",
            "organizations-get_organization",
            "organizations-list_organization_memberships",
            "organizations-get_organization_membership",
            "organizations-list_organization_invitations",
            "notetaker-list_recaps",
            "notetaker-get_recap",
            "notetaker-get_recap_transcript",
            "contacts-list_contacts",
            "contacts-get_contact",
            "contacts-list_custom_fields",
            "contacts-create_custom_field",
            "contacts-create_contact",
            "contacts-update_contact",
            "contacts-delete_contact",
            "contact_lists-get_contact_lists",
            "contact_lists-create_contact_list",
            "contact_lists-update_contact_list",
            "contact_lists-add_contacts_to_list",
            "contact_lists-remove_contacts_from_list",
            "notes-get_notes",
            "notes-create_note",
            "list_calendly_skills",
            "load_calendly_skill",
        ],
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
        others: &[],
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
        others: &[],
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
        others: &[],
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
        others: &[],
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
        others: &[],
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
        others: &[],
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
        others: &[],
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
        others: &[],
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
        others: &[],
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
        others: &[],
        token_at: None,
    },
    // https://www.todoist.com/help/todoist/todoist-and-ai/connect-todoist-to-an-ai-assistant-xMSzFfHng,
    // probed 2026-12-20: CIMD and DCR, S256. Its tools that reach other
    // people, which its server's source, https://github.com/Doist/todoist-ai,
    // marked open world on 2026-12-21, are its `sends`, and its other tools
    // there on 2026-12-22, its `others`.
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
        others: &[
            "add-filters",
            "add-folders",
            "add-labels",
            "add-projects",
            "add-sections",
            "analyze-project-health",
            "complete-tasks",
            "delete-object",
            "fetch",
            "fetch-object",
            "find-activity",
            "find-comments",
            "find-completed-tasks",
            "find-filters",
            "find-folders",
            "find-labels",
            "find-project-collaborators",
            "find-projects",
            "find-reminders",
            "find-sections",
            "find-tasks",
            "find-tasks-by-date",
            "find-templates",
            "get-overview",
            "get-productivity-stats",
            "get-project-activity-stats",
            "get-project-health",
            "get-user-status",
            "get-workspace-insights",
            "import-into-project",
            "list-workspaces",
            "project-management",
            "project-move",
            "reorder-objects",
            "reschedule-tasks",
            "search",
            "uncomplete-tasks",
            "update-comments",
            "update-filters",
            "update-folders",
            "update-labels",
            "update-projects",
            "update-sections",
            "user-info",
            "view-attachment",
        ],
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
        others: &[],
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
        others: &[],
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
        others: &[],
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
        others: &[],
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
    use lexe_bot_core::log::ConnectorState;
    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::test_utils::Lines;

    /// Each entry's addresses are https, without a query, and its key,
    /// name and server's host are its alone. Its `others` wait for its
    /// `sends`, and the two name each tool once.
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
            let sends = listed.sends.unwrap_or_default();
            assert!(
                listed.sends.is_some() || listed.others.is_empty(),
                "{key}"
            );
            let named = sends.iter().chain(listed.others);
            let named_len = sends.len() + listed.others.len();
            assert_eq!(named.collect::<HashSet<_>>().len(), named_len, "{key}");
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
            others: &[],
            ..*hey
        };
        assert!(unread.offered(Deployment::Staging));
        assert!(!unread.offered(Deployment::Prod));
        let read = Listed {
            sends: Some(&["send_email"]),
            ..*hey
        };
        assert!(read.offered(Deployment::Prod));

        let prod = Listed::all_offered(Deployment::Prod.origins().backend);
        assert!(!prod.is_empty());
        assert!(prod.iter().all(|listed| listed.sends.is_some()));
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

    /// A home warns of each tool that a listed service's `sends` or
    /// `others` names and its server doesn't list.
    #[test]
    fn a_tool_gone_from_a_listing_warns() {
        let hey = Listed::find("hey").unwrap();
        let named = hey.sends.unwrap().iter().chain(hey.others);
        let named = named.copied().collect::<Vec<_>>();
        let (lines, _logging) = Lines::capture();
        hey.warn_unlisted(named.iter().copied().chain(["a_new_tool"]));
        assert_eq!(lines.lines(), Vec::<String>::new());

        let gone = ["send_draft", "mark_seen"];
        hey.warn_unlisted(
            named.into_iter().filter(|tool| !gone.contains(tool)),
        );
        let lines = lines.lines();
        assert_eq!(lines.len(), 2, "{lines:?}");
        for (line, tool) in lines.iter().zip(gone) {
            assert!(line.contains(" WARN "), "{line}");
            let warning =
                format!("HEY lists no tool {tool}, which the catalog names");
            assert!(line.ends_with(&warning), "{line}");
        }
    }
}
