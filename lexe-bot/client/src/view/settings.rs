//! The shared Settings overview, projected from the account's detail views.

use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use super::{
    AccountView, ApprovalMode, ComputerView, ConnectState, ConnectableView,
    ConnectionProvider, ConnectionState, ConnectorStateView, CreditsPlan,
    CreditsView, DeletionState, DepositView, Grant, HomeKind, HomeState,
    HomeView, ModelChoiceView, ModelView, NotKeptReason, RoutineView,
    SandboxView, SendMode, SettingsView,
};
use crate::copies::FileCache;

/// The Settings page for an unlocked account.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SettingsOverview {
    /// Cards in reading order, including device-specific row positions.
    pub cards: Vec<SettingsCard>,
    /// Settings actions that need the person, in the order to show them.
    /// Chats marks Settings while this list or the browser's item is shown.
    pub attention: Vec<SettingsAttention>,
    /// The browser appends this to `attention` while it blocks notifications
    /// the person requested.
    pub blocked_notifications: SettingsAttention,
}

/// One card of the overview.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SettingsCard {
    /// Identifies the card for layout and navigation.
    pub kind: SettingsCardKind,
    /// Heading shared by the web and app.
    pub title: String,
    /// Rows in reading order.
    pub rows: Vec<SettingsRow>,
}

/// The sections of Settings.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum SettingsCardKind {
    /// Defaults and controls for the agent.
    Agent,
    /// What the agent knows about the person.
    You,
    /// Connected accounts and services.
    Connections,
    /// The computers the agent runs on.
    Homes,
    /// Identity, billing and account actions.
    Account,
    /// Preferences and actions specific to this device.
    ThisDevice,
    /// What this device checked of hosts and models.
    Verification,
}

/// A setting, status or action in a card.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SettingsRow {
    /// The row's action and any data the UI needs to render it.
    pub item: SettingsItem,
    /// The row's shared label.
    pub label: String,
    /// One-line text where the client supplies it. The UI renders local
    /// preferences and formats typed amounts in `item`.
    pub value: Option<String>,
}

/// The row's identity, with IDs for detail pages that have several entries.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SettingsItem {
    /// Model picker for the active privacy setting, or the ordinary picker.
    Model {
        /// The effective model ID, including on Last used.
        model: Option<String>,
    },
    /// Effort picker for the effective default model.
    Effort {
        /// The nonempty list of levels the model offers.
        levels: Vec<String>,
    },
    /// Approval mode.
    Approval,
    /// Approval mode for mail and invitations.
    Sending,
    /// Memory switch and notes by home.
    Memory,
    /// Account privacy controls.
    Privacy,
    /// Routines, with bots on devices that show them.
    BotsAndRoutines,
    /// The person's name.
    Name,
    /// Their time zone, with the device's zone resolved by the UI.
    TimeZone {
        /// The configured IANA zone, or the device's zone when absent.
        zone: Option<String>,
    },
    /// A provider account with connected grants.
    Connection {
        /// The home that owns the connection.
        home: String,
        /// The provider connection's ID.
        connection: String,
    },
    /// An installed service connector.
    Connector {
        /// The home that owns the connector.
        home: String,
        /// The connector's ID.
        connector: String,
        /// Known tool count for a service with no shared description.
        tools: Option<u32>,
    },
    /// Choose a home, then a provider or service it offers.
    ConnectService {
        /// Home IDs whose offers can be loaded or are already available.
        homes: Vec<String>,
    },
    /// A home's detail page.
    Home {
        /// The home's ID.
        home: String,
    },
    /// Instructions and link entry to add a machine home.
    AddComputer,
    /// Make or replace the account's recovery code.
    RecoveryCode,
    /// Add, change or remove the account's email.
    Email,
    /// Change the account's password.
    Password,
    /// Show and copy the account number.
    AccountNumber,
    /// Open Credits.
    Credits {
        /// The account's available Credits summary, after the first read.
        balance: Option<SettingsCreditBalance>,
    },
    /// Manage existing shares and learn how to share a file.
    SharedLinks {
        /// Number of links the device can list.
        count: u32,
    },
    /// Lock this device.
    Lock,
    /// Remove the account from this device.
    SignOut,
    /// Open the account deletion flow.
    DeleteAccount,
    /// Appearance, whose current choice comes from the UI.
    Appearance,
    /// The key that sends a message, whose current choice comes from the UI.
    /// Absent on a touch screen, where Enter breaks the line.
    SendWith,
    /// Web only, where the browser supports notifications.
    Notifications,
    /// The file copy limit on this device.
    CopiesOfFiles,
    /// Web only, where the client can keep the account unlocked.
    KeepBrowserUnlocked {
        /// Whether the account is kept unlocked.
        on: bool,
    },
    /// Web only, where the build offers the Mac download.
    MacDownload,
    /// App only, on phones that can send feedback.
    ShareFeedback,
    /// Open the existing verification details.
    Verification,
}

/// The amount shown on the Credits row.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SettingsCreditBalance {
    /// `Free` or `Plan` when the account has that tier.
    pub tier: Option<String>,
    /// Credits available to chat, rounded as in the Credits summary.
    pub left: u64,
}

/// A Settings warning and the place to act on it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SettingsAttention {
    /// The warning's one-line text.
    pub label: String,
    /// Where a press takes the person.
    pub target: SettingsAttentionTarget,
}

/// Destinations for a Settings warning.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SettingsAttentionTarget {
    /// The flow to make a recovery code.
    RecoveryCode,
    /// The flow to change the undeliverable address.
    Email,
    /// The provider account that needs a fresh sign-in.
    Connection {
        /// The home that owns the connection.
        home: String,
        /// The provider connection's ID.
        connection: String,
    },
    /// The service that needs a fresh sign-in.
    Connector {
        /// The home that owns the connector.
        home: String,
        /// The connector's ID.
        connector: String,
    },
    /// The routine's Cloud key status and available actions.
    RoutineKey {
        /// The routine's ID.
        routine: String,
    },
    /// The home's sandbox instructions.
    HomeSandbox {
        /// The affected home's ID.
        home: String,
    },
    /// The home's update instructions or restart action.
    HomeUpdate {
        /// The affected home's ID.
        home: String,
    },
    /// The browser's notification permission instructions.
    Notifications,
}

impl SettingsOverview {
    pub(crate) fn new(
        account: &AccountView,
        settings: &SettingsView,
        homes: &[HomeView],
        credits: Option<&CreditsView>,
        models: &[ModelView],
        routines: &[RoutineView],
        shows_bots: bool,
    ) -> Self {
        let mut attention = Vec::new();
        if account.no_recovery_code {
            attention.push(SettingsAttention::new(
                "Make a new recovery code",
                SettingsAttentionTarget::RecoveryCode,
            ));
        }
        if account.email_refused && account.email.is_some() {
            attention.push(SettingsAttention::new(
                "Change your email to receive account mail",
                SettingsAttentionTarget::Email,
            ));
        }

        let connections = connections(homes, &mut attention);
        routine_attention(settings, homes, routines, &mut attention);
        home_attention(settings.mode, homes, &mut attention);
        let about = &settings.about;
        let home_rows = homes
            .iter()
            .map(|home| {
                SettingsRow::new(
                    SettingsItem::Home {
                        home: home.id.clone(),
                    },
                    &home.name,
                    Some(home_status(home).to_owned()),
                )
            })
            .chain([SettingsRow::action(
                SettingsItem::AddComputer,
                "Add a computer",
            )])
            .collect();

        use SettingsCardKind::*;
        Self {
            cards: vec![
                Agent.card(agent_rows(
                    settings, homes, credits, models, shows_bots,
                )),
                You.card(vec![
                    SettingsRow::new(
                        SettingsItem::Name,
                        "Name",
                        about.name.clone(),
                    ),
                    SettingsRow::new(
                        SettingsItem::TimeZone {
                            zone: about.tz.clone(),
                        },
                        "Time zone",
                        about.tz.is_none().then(|| "This device".to_owned()),
                    ),
                ]),
                Connections.card(connections),
                Homes.card(home_rows),
                Account.card(account_rows(account, homes, credits)),
                ThisDevice.card(device_rows(account)),
                Verification.card(vec![SettingsRow::action(
                    SettingsItem::Verification,
                    "What this device checked",
                )]),
            ],
            attention,
            blocked_notifications: SettingsAttention::new(
                "Allow notifications in your browser",
                SettingsAttentionTarget::Notifications,
            ),
        }
    }
}

impl SettingsCardKind {
    fn card(self, rows: Vec<SettingsRow>) -> SettingsCard {
        let title = match self {
            Self::Agent => "Agent",
            Self::You => "You",
            Self::Connections => "Connections",
            Self::Homes => "Homes",
            Self::Account => "Account",
            Self::ThisDevice => "This device",
            Self::Verification => "Verification",
        };
        SettingsCard {
            kind: self,
            title: title.to_owned(),
            rows,
        }
    }
}

impl SettingsRow {
    fn new(item: SettingsItem, label: &str, value: Option<String>) -> Self {
        Self {
            item,
            label: label.to_owned(),
            value,
        }
    }

    fn action(item: SettingsItem, label: &str) -> Self {
        Self::new(item, label, None)
    }

    fn with_value(item: SettingsItem, label: &str, value: &str) -> Self {
        Self::new(item, label, Some(value.to_owned()))
    }
}

impl SettingsAttention {
    fn new(label: &str, target: SettingsAttentionTarget) -> Self {
        Self {
            label: label.to_owned(),
            target,
        }
    }
}

fn agent_rows(
    settings: &SettingsView,
    homes: &[HomeView],
    credits: Option<&CreditsView>,
    models: &[ModelView],
    shows_bots: bool,
) -> Vec<SettingsRow> {
    use SettingsItem::*;
    let privacy = settings.privacy.as_ref().filter(|_| {
        !homes.is_empty() && homes.iter().all(|home| home.enforces_tee_only)
    });
    let unlocked = privacy.filter(|prefs| !prefs.in_force.tee_only);
    let unlocked_choice = unlocked.map(|prefs| &prefs.unlocked_model);
    let (fixed, picked) = match unlocked_choice {
        Some(ModelChoiceView::Fixed { model }) => (true, Some(model.as_str())),
        Some(ModelChoiceView::LastUsed { model }) =>
            (false, Some(model.as_str())),
        Some(ModelChoiceView::Unset) => (false, None),
        None => (settings.model_fixed, settings.model.as_deref()),
    };
    let free = credits.is_some_and(|credits| credits.free.is_some())
        || models.iter().any(|model| model.with_plan.is_some());
    let effective = picked
        .filter(|_| unlocked.is_some() && !free)
        .or(settings.new_chat_model.as_deref());
    let model = effective.and_then(|id| models.iter().find(|m| m.id == id));
    let model_name = |id| model.map_or(id, |model| model.name.as_str());
    let value = match (fixed, effective) {
        (true, Some(id)) => model_name(id).to_owned(),
        (true, None) => "Default".to_owned(),
        (false, Some(id)) => {
            let name = model_name(id);
            format!("Last used · {name}")
        }
        (false, None) => "Last used".to_owned(),
    };
    let mut rows = vec![SettingsRow::new(
        Model {
            model: effective.map(str::to_owned),
        },
        "Model for new chats",
        Some(value),
    )];
    if let Some(model) = model.filter(|model| !model.efforts.is_empty()) {
        let effort = settings
            .effort
            .as_ref()
            .filter(|e| model.efforts.contains(e));
        let value = match (settings.effort_fixed, effort) {
            (true, Some(effort)) => capitalize(effort),
            (true, None) => "Default".to_owned(),
            (false, Some(effort)) => {
                let effort = capitalize(effort);
                format!("Last used · {effort}")
            }
            (false, _) => "Last used".to_owned(),
        };
        rows.push(SettingsRow::new(
            Effort {
                levels: model.efforts.clone(),
            },
            "Effort for new chats",
            Some(value),
        ));
    }
    let choice = |ask| if ask { "Ask me first" } else { "Go ahead" };
    rows.extend([
        SettingsRow::with_value(
            Approval,
            "Before it changes things",
            choice(settings.mode == ApprovalMode::Ask),
        ),
        SettingsRow::with_value(
            Sending,
            "Send mail and invites",
            choice(settings.send.mode == SendMode::Ask),
        ),
        SettingsRow::with_value(
            Memory,
            "Memory",
            if settings.memory { "On" } else { "Off" },
        ),
    ]);
    if let Some(privacy) = privacy {
        rows.push(SettingsRow::with_value(
            Privacy,
            "Privacy",
            if privacy.in_force.tee_only {
                "TEE models only"
            } else {
                "Other models allowed"
            },
        ));
    }
    rows.push(SettingsRow::action(
        BotsAndRoutines,
        if shows_bots {
            "Bots and routines"
        } else {
            "Routines"
        },
    ));
    rows
}

fn connections(
    homes: &[HomeView],
    attention: &mut Vec<SettingsAttention>,
) -> Vec<SettingsRow> {
    let mut rows = Vec::new();
    let mut connect_homes = Vec::new();
    for home in homes.iter().filter(|home| !removing(home)) {
        for connection in &home.connections {
            if matches!(connection.state, ConnectionState::Disconnected { .. })
            {
                continue;
            }
            if matches!(connection.state, ConnectionState::Broken { .. }) {
                let address = &connection.address;
                attention.push(SettingsAttention::new(
                    &format!("Sign in again to {address}"),
                    SettingsAttentionTarget::Connection {
                        home: home.id.clone(),
                        connection: connection.id.clone(),
                    },
                ));
            }
            rows.push(SettingsRow::new(
                SettingsItem::Connection {
                    home: home.id.clone(),
                    connection: connection.id.clone(),
                },
                &connection.address,
                grants_line(connection.provider, &connection.grants),
            ));
        }
        for connector in &home.connectors {
            if matches!(connector.state, ConnectorStateView::Removed { .. }) {
                continue;
            }
            if matches!(connector.state, ConnectorStateView::SignIn { .. })
                && !connector.removing
            {
                let name = &connector.name;
                attention.push(SettingsAttention::new(
                    &format!("Sign in again to {name}"),
                    SettingsAttentionTarget::Connector {
                        home: home.id.clone(),
                        connector: connector.id.clone(),
                    },
                ));
            }
            let value = connector
                .service
                .as_ref()
                .map(|service| capitalize(&service.what));
            let tools = value.is_none().then_some(connector.tools.len() as u32);
            rows.push(SettingsRow::new(
                SettingsItem::Connector {
                    home: home.id.clone(),
                    connector: connector.id.clone(),
                    tools,
                },
                &connector.name,
                value,
            ));
        }
        if can_offer_connection(home) {
            connect_homes.push(home.id.clone());
        }
    }
    if !connect_homes.is_empty() {
        rows.push(SettingsRow::action(
            SettingsItem::ConnectService {
                homes: connect_homes,
            },
            "Connect a service",
        ));
    }
    rows
}

fn can_offer_connection(home: &HomeView) -> bool {
    if matches!(
        home.state,
        HomeState::Halted { .. } | HomeState::Unpaired { .. }
    ) {
        return false;
    }
    match &home.connect.can {
        Some(ConnectableView::Ready { providers }) =>
            !providers.is_empty() || home.connect.listed.is_some(),
        Some(ConnectableView::Unavailable { .. }) => false,
        None => home.kind == HomeKind::Cloud,
    }
}

fn grants_line(
    provider: ConnectionProvider,
    grants: &[Grant],
) -> Option<String> {
    let files = match provider {
        ConnectionProvider::Google => "Drive",
        ConnectionProvider::Microsoft => "OneDrive",
        _ => "Files",
    };
    let parts = [
        (Grant::Mail, "mail"),
        (Grant::Calendar, "calendar"),
        (Grant::Files, files),
    ]
    .into_iter()
    .filter_map(|(grant, word)| grants.contains(&grant).then_some(word))
    .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| capitalize(&parts.join(", ")))
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    first.to_uppercase().chain(chars).collect()
}

fn removing(home: &HomeView) -> bool {
    matches!(
        home.deletion
            .as_ref()
            .and_then(|deletion| deletion.state.as_ref()),
        Some(DeletionState::Asked | DeletionState::Working)
    )
}

fn home_status(home: &HomeView) -> &str {
    if removing(home) {
        return "Removing";
    }
    match &home.state {
        HomeState::Asleep => "Asleep",
        HomeState::NoComputer { .. } => "No computer",
        HomeState::Waking { .. } => "Waking",
        HomeState::Offline => "Offline",
        HomeState::Connecting => "Connecting",
        HomeState::Unreachable { .. } => "Can't reach",
        HomeState::Unpaired { .. } => "Not paired",
        HomeState::Online {
            computer: ComputerView::Starting,
        } => "Starting",
        HomeState::Online {
            computer: ComputerView::Failed,
        } => "Computer failed",
        HomeState::Online { .. } => "Online",
        HomeState::Halted { halt } => &halt.title,
        HomeState::Failed { .. } => "Failed",
    }
}

fn account_rows(
    account: &AccountView,
    homes: &[HomeView],
    credits: Option<&CreditsView>,
) -> Vec<SettingsRow> {
    use SettingsItem::*;
    let balance = credits.and_then(|credits| {
        let summary = credits.summary.as_ref()?;
        let tier = match summary.plan {
            _ if credits.free.is_some() => Some("Free"),
            CreditsPlan::NoPlan
            | CreditsPlan::Unknown
            | CreditsPlan::Ended { .. } => None,
            CreditsPlan::Free => Some("Free"),
            _ => Some("Plan"),
        };
        Some(SettingsCreditBalance {
            tier: tier.map(str::to_owned),
            left: summary.left,
        })
    });
    let mut rows = vec![
        SettingsRow::action(RecoveryCode, "Recovery code"),
        SettingsRow::with_value(
            Email,
            "Email",
            account.email.as_deref().unwrap_or("None"),
        ),
        SettingsRow::action(Password, "Password"),
        SettingsRow::with_value(
            AccountNumber,
            "Account number",
            &account.number,
        ),
        SettingsRow::action(Credits { balance }, "Credits"),
    ];
    if !account.shares.is_empty()
        || homes
            .iter()
            .any(|home| home.shares_files || home.shares_snapshots)
    {
        rows.push(SettingsRow::action(
            SharedLinks {
                count: account.shares.len() as u32,
            },
            "Shared links",
        ));
    }
    rows.extend([
        SettingsRow::action(Lock, "Lock"),
        SettingsRow::action(SignOut, "Sign out"),
        SettingsRow::action(DeleteAccount, "Delete account"),
    ]);
    rows
}

fn device_rows(account: &AccountView) -> Vec<SettingsRow> {
    use SettingsItem::*;
    let size = match account.file_cache {
        FileCache::Off => "None",
        FileCache::Mb100 => "100 MB",
        FileCache::Mb500 => "500 MB",
        FileCache::Gb1 => "1 GB",
    };
    let mut rows = vec![
        SettingsRow::action(Appearance, "Appearance"),
        SettingsRow::action(SendWith, "Send with"),
        SettingsRow::action(Notifications, "Notifications"),
        SettingsRow::with_value(CopiesOfFiles, "Copies of files", size),
    ];
    if let Some(on) = account.keep_unlocked {
        rows.push(SettingsRow::action(
            KeepBrowserUnlocked { on },
            "Keep this browser unlocked",
        ));
    }
    rows.push(SettingsRow::action(MacDownload, "Get lexe.bot for Mac"));
    if account.sends_feedback {
        rows.push(SettingsRow::action(ShareFeedback, "Share feedback"));
    }
    rows
}

fn routine_attention(
    settings: &SettingsView,
    homes: &[HomeView],
    routines: &[RoutineView],
    attention: &mut Vec<SettingsAttention>,
) {
    let DepositView::NotKept { reason } = &settings.deposit else {
        return;
    };
    let Some(cloud) = homes
        .iter()
        .find(|home| home.kind == HomeKind::Cloud && !removing(home))
    else {
        return;
    };
    if matches!(
        cloud.state,
        HomeState::NoComputer { .. } | HomeState::Halted { .. }
    ) {
        return;
    }
    let routine = routines.iter().find(|routine| {
        routine.home == cloud.id
            && routine.enabled
            && !routine.done
            && (!matches!(reason, NotKeptReason::Waiting)
                || routine.waits_for_device)
    });
    if let Some(routine) = routine {
        let name = &cloud.name;
        let label = match reason {
            NotKeptReason::NeverOpened =>
                format!("Wake {name} for your routines"),
            NotKeptReason::Failed { .. } =>
                format!("Check {name}'s key for your routines"),
            NotKeptReason::Waiting =>
                format!("Connect to {name} for your routines"),
        };
        attention.push(SettingsAttention::new(
            &label,
            SettingsAttentionTarget::RoutineKey {
                routine: routine.id.clone(),
            },
        ));
    }
}

fn home_attention(
    mode: ApprovalMode,
    homes: &[HomeView],
    attention: &mut Vec<SettingsAttention>,
) {
    for home in homes.iter().filter(|home| !removing(home)) {
        let name = &home.name;
        if mode == ApprovalMode::Auto
            && !matches!(home.state, HomeState::Halted { .. })
            && matches!(&home.sandbox, Some(SandboxView::Off { asks, .. }) if !asks.is_empty())
        {
            attention.push(SettingsAttention::new(
                &format!("Check the sandbox on {name}"),
                SettingsAttentionTarget::HomeSandbox {
                    home: home.id.clone(),
                },
            ));
        }
        if home.kind == HomeKind::Machine
            && matches!(home.connect.can, Some(ConnectableView::Ready { .. }))
            && home.connect.listed.is_none()
            && home.connect.flow.as_ref().is_some_and(|flow| {
                flow.connector.is_some()
                    && matches!(flow.state, ConnectState::Failed { .. })
            })
        {
            attention.push(SettingsAttention::new(
                &format!("Update {name} to connect services"),
                SettingsAttentionTarget::HomeUpdate {
                    home: home.id.clone(),
                },
            ));
        }
    }
}
