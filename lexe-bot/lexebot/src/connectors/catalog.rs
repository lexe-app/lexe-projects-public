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

    /// What the home can say about sending in a tool record.
    pub(crate) fn tool_sends(&self, tool: &ConnectorTool) -> Option<bool> {
        self.sends.map(|_| self.may_send(tool))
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
    // 2026-12-20: DCR, S256, no refresh tokens. The server also takes an
    // API token. Tool list from the same page on 2026-12-23.
    Listed {
        key: "ticktick",
        name: "TickTick",
        run_by: "TickTick",
        what: "tasks",
        server: "https://mcp.ticktick.com",
        issuer: "https://ticktick.com/",
        always_ask: &[],
        sends: Some(&[
            "add_comment",
            "move_task",
            "assign_task",
            "unassign_task",
        ]),
        others: &[
            "search_task",
            "get_task_by_id",
            "list_undone_tasks_by_time_query",
            "list_undone_tasks_by_date",
            "list_completed_tasks_by_date",
            "filter_tasks",
            "list_projects",
            "create_project",
            "update_project",
            "get_project_by_id",
            "get_project_with_undone_tasks",
            "get_task_in_project",
            "list_columns",
            "create_column",
            "update_column",
            "list_project_groups",
            "create_project_group",
            "update_project_group",
            "delete_project_group",
            "create_task",
            "batch_add_tasks",
            "complete_task",
            "complete_checklist_item",
            "complete_tasks_in_project",
            "update_task",
            "batch_update_tasks",
            "delete_task",
            "get_comment",
            "delete_comment",
            "list_project_members",
            "list_tags",
            "create_tag",
            "rename_tag",
            "update_tag",
            "delete_tag",
            "list_habits",
            "list_habit_sections",
            "create_habit",
            "update_habit",
            "get_habit",
            "get_habit_checkins",
            "upsert_habit_checkins",
            "get_focuses_by_time",
            "get_focus",
            "create_focus",
            "update_focus",
            "delete_focus",
            "list_calendar_accounts",
            "list_calendars",
            "query_calendar_events",
            "list_countdowns",
        ],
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
    // Tools from https://developer.clickup.com/docs/mcp-tools on 2026-12-23.
    // A Doc's visibility sets its audience. Brain can book meetings.
    Listed {
        key: "clickup",
        name: "ClickUp",
        run_by: "ClickUp",
        what: "tasks and docs",
        server: "https://mcp.clickup.com/mcp",
        issuer: "https://mcp.clickup.com",
        always_ask: &["clickup_ask_brain"],
        sends: Some(&[
            "clickup_create_task",
            "clickup_update_task",
            "clickup_merge_tasks",
            "clickup_move_task",
            "clickup_add_task_to_list",
            "clickup_remove_task_from_list",
            "clickup_create_document",
            "clickup_attach_task_file",
            "clickup_request_attachment_upload",
            "clickup_create_comment",
            "clickup_create_task_comment",
            "clickup_update_comment",
            "clickup_send_chat_message",
            "clickup_update_chat_message",
            "clickup_react_to_chat_message",
            "clickup_ask_brain",
            "clickup_execute_operator",
        ]),
        others: &[
            "clickup_get_task",
            "clickup_delete_task",
            "clickup_filter_tasks",
            "clickup_add_task_dependency",
            "clickup_remove_task_dependency",
            "clickup_add_task_link",
            "clickup_remove_task_link",
            "clickup_create_space_tag",
            "clickup_add_tag_to_task",
            "clickup_remove_tag_from_task",
            "clickup_get_custom_fields",
            "clickup_start_time_tracking",
            "clickup_stop_time_tracking",
            "clickup_add_time_entry",
            "clickup_get_current_time_entry",
            "clickup_get_time_entries",
            "clickup_get_task_time_in_status",
            "clickup_get_bulk_tasks_time_in_status",
            "clickup_download_task_attachment",
            "clickup_get_task_comments",
            "clickup_get_threaded_comments",
            "clickup_delete_comment",
            "clickup_list_document_pages",
            "clickup_get_document_pages",
            "clickup_create_document_page",
            "clickup_update_document_page",
            "clickup_list_document_page_attachments",
            "clickup_download_document_page_attachment",
            "clickup_get_chat_channels",
            "clickup_get_chat_channel_messages",
            "clickup_get_chat_message_replies",
            "clickup_get_list",
            "clickup_create_list",
            "clickup_create_list_in_folder",
            "clickup_update_list",
            "clickup_get_folder",
            "clickup_create_folder",
            "clickup_update_folder",
            "clickup_create_reminder",
            "clickup_update_reminder",
            "clickup_search_reminders",
            "clickup_get_workspace_hierarchy",
            "clickup_get_workspace_members",
            "clickup_find_member_by_name",
            "clickup_resolve_assignees",
            "clickup_get_user",
            "clickup_search",
            "clickup_get_brain_response",
            "clickup_get_brain_controls",
            "clickup_prepare_brain_upload",
            "clickup_get_brain_upload_part",
            "clickup_complete_brain_upload",
            "clickup_get_brain_upload",
            "clickup_cancel_brain_upload",
            "clickup_get_operators",
            "clickup_get_schema",
        ],
        token_at: None,
    },
    // https://developers.cloudflare.com/agents/model-context-protocol/mcp-servers-for-cloudflare/,
    // probed 2026-12-20: CIMD and DCR, S256. Default Code Mode tools from
    // the same page on 2026-12-23. `execute` can call the entire API,
    // including paid domain registration.
    Listed {
        key: "cloudflare",
        name: "Cloudflare",
        run_by: "Cloudflare",
        what: "domains, sites and their settings",
        server: "https://mcp.cloudflare.com/mcp",
        issuer: "https://mcp.cloudflare.com",
        always_ask: &["execute"],
        sends: Some(&["execute", "submit_feedback"]),
        others: &["search", "docs", "whoami"],
        token_at: None,
    },
    // https://dev.evernote.com/mcp, probed 2026-12-20: DCR, S256.
    // Tools from https://dev.evernote.com/mcp/tools on 2026-12-23.
    Listed {
        key: "evernote",
        name: "Evernote",
        run_by: "Evernote",
        what: "notes",
        server: "https://mcp.evernote.com/mcp",
        issuer: "https://accounts.evernote.com",
        always_ask: &[],
        sends: Some(&[
            "move_notes",
            "move_notebook",
            "create_space",
            "create_task",
            "update_task",
        ]),
        others: &[
            "create_note",
            "get_note",
            "edit_note",
            "delete_note",
            "restore_note",
            "update_note_tags",
            "search_notes",
            "semantic_search",
            "search_tasks",
            "search_assigned_tasks",
            "search_notebooks",
            "create_notebook",
            "rename_notebook",
            "search_spaces",
            "get_space",
            "search_tags",
            "create_tag",
            "edit_tag",
            "get_task",
            "delete_task",
            "get_attachment",
            "start_attachment_upload",
            "finalize_attachment",
        ],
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
    // Tools from https://docs.fireflies.ai/mcp-tools/overview on 2026-12-23.
    // Fred can book meetings on a new request or a reply.
    Listed {
        key: "fireflies",
        name: "Fireflies.ai",
        run_by: "Fireflies",
        what: "meeting transcripts",
        server: "https://api.fireflies.ai/mcp",
        issuer: "https://api.fireflies.ai/",
        always_ask: &["fred_session_create", "fred_session_interact"],
        sends: Some(&[
            "fireflies_share_meeting",
            "fireflies_revoke_meeting_access",
            "fireflies_update_meeting_privacy",
            "fireflies_move_meeting",
            "fireflies_create_soundbite",
            "fred_session_create",
            "fred_session_interact",
        ]),
        others: &[
            "fireflies_search",
            "fireflies_get_transcripts",
            "fireflies_get_transcript",
            "fireflies_fetch",
            "fireflies_get_summary",
            "fireflies_get_active_meetings",
            "fireflies_get_analytics",
            "fireflies_update_meeting_title",
            "fireflies_list_channels",
            "fireflies_get_channel",
            "fireflies_get_soundbites",
            "fireflies_create_upload_url",
            "fireflies_confirm_upload",
            "fireflies_create_meeting_from_transcript",
            "fireflies_add_transcript_part",
            "fireflies_get_transcript_parts",
            "fireflies_get_user",
            "fireflies_get_usergroups",
            "fireflies_get_user_contacts",
            "fireflies_get_rule_executions",
            "fireflies_open_app",
            "fireflies_show_meeting",
            "fred_session_search",
            "fred_session_events",
            "fred_session_gather",
            "fred_session_attachments",
            "fred_session_nest",
            "get_context_manifest",
            "get_quest_state",
        ],
        token_at: None,
    },
    // https://www.granola.ai/blog/granola-mcp, probed 2026-12-20: CIMD and
    // DCR, S256. Tools from
    // https://docs.granola.ai/help-center/sharing/integrations/mcp
    // on 2026-12-23.
    Listed {
        key: "granola",
        name: "Granola",
        run_by: "Granola",
        what: "meeting notes",
        server: "https://mcp.granola.ai/mcp",
        issuer: "https://mcp-auth.granola.ai",
        always_ask: &[],
        sends: Some(&[
            "add_note_to_folder",
            "remove_note_from_folder",
            "share_meeting",
            "confirm_share_meeting",
            "give_feedback",
        ]),
        others: &[
            "search_meetings",
            "search_transcripts",
            "get_meetings",
            "get_meeting_transcript",
            "get_meeting_attachment",
            "list_meeting_folders",
            "list_templates",
            "create_folder",
            "update_folder",
            "update_meeting_title",
            "update_private_notes",
            "update_summary",
            "generate_summary",
            "create_meeting_note_from_transcript",
            "get_agent_brief",
            "get_account_info",
            "switch_workspace",
            "sign_out",
        ],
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
    // 2026-12-20: CIMD and DCR, S256. Tools from
    // https://docs.mercury.com/docs/supported-tools-on-mercury-mcp
    // on 2026-12-23. Payment and transfer requests and reimbursement
    // approvals can lead to payouts after approval in Mercury.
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
        sends: Some(&[
            "requestSendMoney",
            "requestTransferMoney",
            "createRecipient",
            "cancelApprovalRequest",
            "updateBudget",
            "archiveBudget",
            "createReimbursement",
            "updateReimbursement",
            "cancelReimbursement",
            "approveReimbursement",
            "denyReimbursement",
            "markReimbursementPaid",
            "createSpendRequest",
            "updateSpendRequest",
            "cancelSpendRequest",
            "denySpendRequest",
        ]),
        others: &[
            "getCurrentDate",
            "getAccount",
            "getAccountCards",
            "getAccountStatements",
            "getTransaction",
            "getAccounts",
            "getCashflowSummary",
            "listCategories",
            "listCredit",
            "getCreditAccountStatements",
            "getOrganization",
            "getRecipient",
            "getRecipients",
            "getRecipientInvite",
            "listRecipientInvites",
            "listTransactions",
            "getTreasury",
            "getTreasuryTransactions",
            "getInvest",
            "getInvestActivity",
            "getCard",
            "listCards",
            "listMerchants",
            "getUser",
            "getUsers",
            "getWebhook",
            "getWebhooks",
            "getTransactionById",
            "listSendMoneyApprovalRequests",
            "getSendMoneyApprovalRequest",
            "listTransferMoneyApprovalRequests",
            "getTransferMoneyApprovalRequest",
            "listApprovalRequests",
            "getApprovalRequest",
            "listTasks",
            "getTask",
            "getSafeRequest",
            "getSafeRequests",
            "listRecipientsAttachments",
            "getCustomer",
            "listCustomers",
            "listProducts",
            "getInvoice",
            "listInvoices",
            "listInvoiceAttachments",
            "getInvoiceAttachment",
            "listInvoicePayments",
            "listBudgets",
            "getBudget",
            "getBudgetMembers",
            "getBudgetExpenditures",
            "listReceipts",
            "getReceipt",
            "listReimbursements",
            "getReimbursement",
            "listSpendRequests",
            "getSpendRequest",
            "getBooksInstances",
            "getBooksSourceAccounts",
            "getBooksIntegrations",
            "getBooksTransactions",
            "getBooksTransaction",
            "getBooksLedgers",
            "getBooksLedger",
            "getBooksLedgerBalances",
            "getBooksLineEntries",
            "listBooksJournalEntries",
            "retrieveBooksJournalEntry",
            "getBooksTagGroups",
            "getBooksTags",
            "getBooksCategorizationRules",
            "getBooksProfitAndLoss",
            "getBooksBalanceSheet",
            "getBooksCashFlow",
            "getBooksCloses",
            "getBooksBills",
            "getBooksBill",
            "getBooksInvoices",
            "getBooksInvoice",
            "getBooksPayrollRuns",
            "getBooksPayrollRun",
            "createCategory",
            "editCategory",
            "updateTransaction",
            "createBudget",
            "assignTransactionToBudget",
            "createReceiptUploadUrl",
            "matchReceipt",
            "createAttachmentUploadUrl",
            "attachUploadToTransaction",
            "categorizeBooksTransactions",
            "createBooksCategorizationRule",
            "deleteBooksCategorizationRule",
            "createBooksTagGroup",
            "updateBooksTagGroup",
            "createBooksTag",
            "updateBooksTag",
            "bulkCreateBooksJournalEntries",
            "bulkUpdateBooksJournalEntries",
            "bulkDeleteBooksJournalEntries",
            "createBooksLedgers",
            "updateBooksLedgers",
            "deleteBooksLedgers",
            "setBooksLedgerOpeningBalances",
            "createBooksBill",
            "updateBooksBill",
            "createBooksInvoice",
            "updateBooksInvoice",
            "createBooksPaymentApplications",
            "deleteBooksPaymentApplications",
            "matchBooksPayrollPayment",
            "createBooksClose",
            "undoBooksClose",
        ],
        token_at: None,
    },
    // https://developers.notion.com/guides/mcp/get-started-with-mcp, probed
    // 2026-12-20: CIMD and DCR, S256. Tools from
    // https://developers.notion.com/guides/mcp/tools-faqs on 2026-12-23.
    // A page's Person property can notify someone or grant access.
    // Custom Agents can book calendar time on a request or a follow-up.
    Listed {
        key: "notion",
        name: "Notion",
        run_by: "Notion",
        what: "pages and databases",
        server: "https://mcp.notion.com/mcp",
        issuer: "https://mcp.notion.com",
        always_ask: &[
            "notion-calendar-create-events",
            "notion-calendar-update-events",
            "notion-spawn-session",
            "notion-send-message-to-session",
        ],
        sends: Some(&[
            "notion-create-pages",
            "notion-update-page",
            "notion-move-pages",
            "notion-create-comment",
            "notion-update-comment",
            "notion-create-suggested-edit",
            "notion-resolve-suggested-edit",
            "notion-set-comment-reaction",
            "notion-calendar-create-events",
            "notion-calendar-update-events",
            "notion-calendar-cancel-events",
            "notion-spawn-session",
            "notion-send-message-to-session",
        ]),
        others: &[
            "notion-ai-search",
            "notion-calendar-list-calendar-resources",
            "notion-calendar-list-calendars",
            "notion-calendar-list-contacts",
            "notion-calendar-list-coworkers-events",
            "notion-calendar-list-events",
            "notion-connector-search",
            "notion-convert-page-to-skill",
            "notion-create-attachment",
            "notion-create-database",
            "notion-create-file-upload",
            "notion-create-folder",
            "notion-create-view",
            "notion-delete-comment",
            "notion-delete-databases",
            "notion-delete-pages",
            "notion-download-attachment",
            "notion-download-skill",
            "notion-duplicate-page",
            "notion-fetch",
            "notion-get-async-task",
            "notion-get-comments",
            "notion-get-enabled-skills",
            "notion-get-file-content",
            "notion-get-file-download-urls",
            "notion-get-groups",
            "notion-get-self",
            "notion-get-session-status",
            "notion-get-suggested-edit",
            "notion-get-teams",
            "notion-get-tool-access",
            "notion-get-users",
            "notion-get-version-changes",
            "notion-list-page-backlinks",
            "notion-list-pages",
            "notion-list-session-events",
            "notion-memory-search",
            "notion-query-data-sources",
            "notion-query-meeting-notes",
            "notion-query-sessions",
            "notion-read-session-event",
            "notion-restore-pages",
            "notion-restore-version",
            "notion-search",
            "notion-search-agents",
            "notion-search-sessions",
            "notion-set-discussion-resolved",
            "notion-stop-session",
            "notion-update-data-source",
            "notion-update-enabled-skills",
            "notion-update-folder",
            "notion-update-view",
            "notion-upload-skill",
            "notion-view-version",
            "notion-wait-session",
        ],
        token_at: None,
    },
    // https://docs.stripe.com/mcp, probed 2026-12-20: DCR, S256.
    // Tools from the same page on 2026-12-23. `stripe_api_write` can
    // issue refunds.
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
        sends: Some(&[
            "stripe_api_write",
            "send_money",
            "setup_recipient",
            "send_stripe_feedback",
        ]),
        others: &[
            "stripe_api_search",
            "stripe_api_details",
            "stripe_api_read",
            "get_stripe_account_info",
            "atlas_company_formation",
            "stripe_analytics",
            "stripe_directory_search",
            "get_balance_summary",
            "convert_currency",
            "transfer_money",
            "search_stripe_documentation",
            "stripe_implementation_planner",
        ],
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
    // CIMD and DCR, S256, at Atlassian's authorization server. Tools from
    // the repository's README and skills/trello-use/SKILL.md on 2026-12-23.
    // A move across boards carries comments and attachments with it.
    // TODO(ai): Recheck if Trello limits moves to one board or adds
    // comment or membership writes.
    Listed {
        key: "trello",
        name: "Trello",
        run_by: "Atlassian",
        what: "boards and cards",
        server: "https://mcp.trello.com/v1",
        issuer: "https://auth.atlassian.com/VCeDsk8ZHncYF1g234fKtc4lNipbBhu3",
        always_ask: &[],
        sends: Some(&["trelloWriteCard", "trelloWriteList"]),
        others: &[
            "trelloReadMember",
            "trelloReadBoard",
            "trelloReadList",
            "trelloReadCard",
            "trelloReadChecklist",
            "trelloReadInbox",
            "trelloReadPlanner",
            "trelloSearch",
            "trelloWriteBoard",
            "trelloWriteChecklist",
            "trelloWriteInbox",
            "trelloWritePlanner",
        ],
        token_at: None,
    },
    // https://docs.wise.com/mcp/wise-mcp, probed 2026-12-20: CIMD alone,
    // S256. The tools listed there on 2026-12-23 only read data or make
    // quotes. A quote cannot start a transfer.
    Listed {
        key: "wise",
        name: "Wise",
        run_by: "Wise",
        what: "balances, transfers and quotes",
        server: "https://mcp.wise.com/mcp",
        issuer: "https://mcp.wise.com",
        always_ask: &[],
        sends: Some(&[]),
        others: &[
            "wise_list_profiles",
            "wise_get_profile",
            "wise_list_available_tools",
            "wise_list_permissions",
            "wise_get_exchange_rate",
            "wise_create_quote",
            "wise_get_existing_quote",
            "wise_list_multi_currency_accounts",
            "wise_list_available_balance_currencies",
            "wise_list_topup_currencies",
            "wise_get_recipient",
            "wise_list_recipients",
            "wise_list_activities",
            "wise_get_transfer_delivery_estimate",
            "wise_list_transfer_payments",
        ],
        token_at: None,
    },
    // https://dev.wix.com/docs/sdk/articles/use-the-wix-mcp/about-the-wix-mcp,
    // probed 2026-12-20: DCR, S256.
    // https://github.com/wix/wix-mcp#available-tools lists the account-level
    // tools as of 2026-12-28.
    Listed {
        key: "wix",
        name: "Wix",
        run_by: "Wix",
        what: "sites and stores",
        server: "https://mcp.wix.com/mcp",
        issuer: "https://mcp.wix.com",
        always_ask: &["CallWixSiteAPI", "ManageWixSite"],
        sends: Some(&["CallWixSiteAPI", "ManageWixSite", "SupportAndFeedback"]),
        others: &[
            "ListWixSites",
            "ReadFullDocsArticle",
            "ReadFullDocsMethodSchema",
            "SearchBuildAppsDocumentation",
            "SearchWixHeadlessDocumentation",
            "SearchWixRESTDocumentation",
            "SearchWixSDKDocumentation",
            "SearchWixWDSDocumentation",
            "WixBusinessFlowsDocumentation",
        ],
        token_at: None,
    },
    // https://wordpress.com/support/mcp/mcp-server/, probed 2026-12-20:
    // DCR, S256. The page lists four tools for custom clients as of
    // 2026-12-23. `execute` runs any available ability, including
    // destructive operations.
    Listed {
        key: "wordpress",
        name: "WordPress.com",
        run_by: "Automattic",
        what: "sites and posts",
        server: "https://public-api.wordpress.com/wpcom/v2/mcp/v1",
        issuer: "https://public-api.wordpress.com",
        always_ask: &["execute"],
        sends: Some(&["execute"]),
        others: &["search", "describe", "docs"],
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
        assert!(prod.iter().any(|listed| listed.key == "wix"));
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
