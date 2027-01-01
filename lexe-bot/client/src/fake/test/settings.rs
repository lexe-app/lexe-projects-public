use super::*;
use crate::view::{
    ConnectFlowView, ConnectionState as ConnectionStatus, ConnectorStateView,
    HomeKind as ViewHomeKind,
    settings::{
        SettingsAttention, SettingsAttentionTarget, SettingsCardKind,
        SettingsCreditBalance, SettingsItem, SettingsOverview, SettingsRow,
    },
};

async fn snapshot(scenario: Scenario) -> Mirror {
    let client = client(scenario);
    let mut ui = Ui::new(&client);
    ui.until("a complete Settings snapshot", |mirror| {
        mirror
            .settings
            .as_ref()
            .is_some_and(|settings| !settings.loading)
            && !mirror.homes.is_empty()
            && !mirror.models.is_empty()
            && mirror.credits.is_some()
    })
    .await;
    Mirror::snapshot(&client)
}

fn overview(mirror: &Mirror) -> &SettingsOverview {
    mirror.settings.as_ref().unwrap().overview.as_ref().unwrap()
}

fn project(mirror: &Mirror) -> SettingsOverview {
    SettingsOverview::new(
        account(mirror).unwrap(),
        mirror.settings.as_ref().unwrap(),
        &mirror.homes,
        mirror.credits.as_ref(),
        &mirror.models,
        &mirror.routines,
        mirror.bots.is_some(),
    )
}

fn account_mut(mirror: &mut Mirror) -> &mut AccountView {
    let Some(SessionView::Ready { account }) = &mut mirror.session else {
        panic!("Expected an unlocked account");
    };
    account
}

fn cloud(mirror: &mut Mirror) -> &mut HomeView {
    mirror
        .homes
        .iter_mut()
        .find(|home| home.kind == ViewHomeKind::Cloud)
        .unwrap()
}

fn rows(
    overview: &SettingsOverview,
) -> impl Iterator<Item = &SettingsRow> + Clone {
    overview.cards.iter().flat_map(|card| &card.rows)
}

/// The pictured account combines features from the existing fake accounts.
async fn pictured() -> Mirror {
    let mut mirror = snapshot(Scenario::SignedIn).await;
    let mut connectors = snapshot(Scenario::ConnectorsConnected).await;
    let mut files = snapshot(Scenario::FilesConnected).await;
    let privacy = snapshot(Scenario::PrivacyLock).await;
    let shares = snapshot(Scenario::SharedLinks).await;
    mirror.bots = snapshot(Scenario::Bots).await.bots;

    let account = account_mut(&mut mirror);
    account.email = Some("alex@example.com".to_owned());
    account.no_recovery_code = true;
    account.keep_unlocked = Some(false);
    account.sends_feedback = true;
    account.shares = self::account(&shares).unwrap().shares.clone();

    let mut google = cloud(&mut files)
        .connections
        .iter()
        .find(|connection| {
            connection.provider == crate::view::ConnectionProvider::Google
        })
        .unwrap()
        .clone();
    google.address = "alex@example.com".to_owned();
    google.grants = vec![
        crate::view::Grant::Mail,
        crate::view::Grant::Calendar,
        crate::view::Grant::Files,
    ];
    let pictured_home = cloud(&mut mirror);
    pictured_home.connections = vec![google];
    let mut ticktick = cloud(&mut connectors)
        .connectors
        .iter()
        .find(|connector| connector.name == "TickTick")
        .unwrap()
        .clone();
    ticktick.state = ConnectorStateView::Connected;
    pictured_home.connectors = vec![ticktick];
    for home in &mut mirror.homes {
        home.enforces_tee_only = true;
    }
    let settings = mirror.settings.as_mut().unwrap();
    settings.privacy = privacy.settings.unwrap().privacy;
    settings.about.name = Some("Alex".to_owned());
    mirror
}

#[tokio::test(start_paused = true)]
async fn pictured_cards_and_rows_in_order() {
    use SettingsCardKind::*;
    let page = project(&pictured().await);
    let expected = [
        (
            Agent,
            &[
                "Model for new chats",
                "Effort for new chats",
                "Before it changes things",
                "Send mail and invites",
                "Memory",
                "Privacy",
                "Bots and routines",
            ][..],
        ),
        (You, &["Name", "Time zone"]),
        (
            Connections,
            &["alex@example.com", "TickTick", "Connect a service"],
        ),
        (Homes, &["Cloud", "Work laptop", "Add a computer"]),
        (
            Account,
            &[
                "Recovery code",
                "Email",
                "Password",
                "Account number",
                "Credits",
                "Shared links",
                "Lock",
                "Sign out",
                "Delete account",
            ],
        ),
        (
            ThisDevice,
            &[
                "Appearance",
                "Send with",
                "Notifications",
                "Copies of files",
                "Keep this browser unlocked",
                "Get lexe.bot for Mac",
                "Share feedback",
            ],
        ),
        (Verification, &["What this device checked"]),
    ];
    let order = page
        .cards
        .iter()
        .map(|card| {
            let labels = card
                .rows
                .iter()
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>();
            (card.kind, labels)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        order,
        expected.map(|(kind, labels)| (kind, labels.to_vec()))
    );
    let web = rows(&page)
        .filter(|row| !matches!(row.item, SettingsItem::ShareFeedback));
    assert_eq!(web.count(), 31);
    let app = rows(&page).filter(|row| {
        !matches!(
            row.item,
            SettingsItem::Notifications
                | SettingsItem::KeepBrowserUnlocked { .. }
                | SettingsItem::MacDownload
        )
    });
    let phone = app
        .clone()
        .filter(|row| !matches!(row.item, SettingsItem::SendWith));
    assert_eq!(phone.count(), 28);
    let desktop =
        app.filter(|row| !matches!(row.item, SettingsItem::ShareFeedback));
    assert_eq!(desktop.count(), 28);

    for (label, value) in [
        ("Before it changes things", "Go ahead"),
        ("Send mail and invites", "Ask me first"),
        ("Cloud", "Asleep"),
        ("Work laptop", "Not paired"),
        ("alex@example.com", "Mail, calendar, Drive"),
        ("TickTick", "Tasks"),
    ] {
        let row = rows(&page).find(|row| row.label == label).unwrap();
        assert_eq!(row.value.as_deref(), Some(value), "{label}");
    }
    assert!(matches!(
        page.attention.as_slice(),
        [SettingsAttention {
            target: SettingsAttentionTarget::RecoveryCode,
            ..
        }]
    ));
    assert_eq!(
        page.blocked_notifications.target,
        SettingsAttentionTarget::Notifications,
    );
}

#[tokio::test(start_paused = true)]
async fn gates_remove_only_their_rows() {
    let mut mirror = pictured().await;
    let mut expected = project(&mirror);
    let mut remove = |mirror: &Mirror, label: &str| {
        for card in &mut expected.cards {
            card.rows.retain(|row| row.label != label);
        }
        assert_eq!(project(mirror).cards, expected.cards, "{label}");
    };
    mirror.homes[0].enforces_tee_only = false;
    remove(&mirror, "Privacy");
    mirror.homes[0].enforces_tee_only = true;
    mirror.settings.as_mut().unwrap().privacy = None;
    remove(&mirror, "Privacy");

    let settings = mirror.settings.as_ref().unwrap();
    let model = settings.new_chat_model.as_ref().unwrap();
    mirror
        .models
        .iter_mut()
        .find(|m| &m.id == model)
        .unwrap()
        .efforts
        .clear();
    remove(&mirror, "Effort for new chats");

    mirror.homes[0].shares_files = true;
    let account = account_mut(&mut mirror);
    let shares = std::mem::take(&mut account.shares);
    assert!(
        rows(&project(&mirror)).any(|row| matches!(
            row.item,
            SettingsItem::SharedLinks { count: 0 }
        ))
    );
    account_mut(&mut mirror).shares = shares;
    for home in &mut mirror.homes {
        home.shares_files = false;
    }
    assert!(
        rows(&project(&mirror)).any(|row| matches!(
            row.item,
            SettingsItem::SharedLinks { count: 2 }
        ))
    );
    account_mut(&mut mirror).shares.clear();
    remove(&mirror, "Shared links");

    for home in &mut mirror.homes {
        home.connect.can = Some(crate::view::ConnectableView::Unavailable {
            why: "The home can't connect services".to_owned(),
        });
        home.connect.listed = None;
    }
    remove(&mirror, "Connect a service");

    account_mut(&mut mirror).keep_unlocked = None;
    remove(&mirror, "Keep this browser unlocked");
    account_mut(&mut mirror).sends_feedback = false;
    remove(&mirror, "Share feedback");
}

#[tokio::test(start_paused = true)]
async fn shows_zero_one_or_two_homes() {
    let mut mirror = snapshot(Scenario::SignedIn).await;
    assert_eq!(overview(&mirror), &project(&mirror));
    for expected in [2, 1, 0] {
        let page = project(&mirror);
        let card = page
            .cards
            .iter()
            .find(|card| card.kind == SettingsCardKind::Homes)
            .unwrap();
        assert_eq!(card.rows.len(), expected + 1);
        assert!(matches!(
            card.rows.last().unwrap().item,
            SettingsItem::AddComputer
        ));
        mirror.homes.pop();
    }
}

#[tokio::test(start_paused = true)]
async fn credits_follow_the_shared_summary() {
    for (scenario, tier, left) in [
        (Scenario::SignedIn, "Plan", 15_345),
        (Scenario::FreeDayLeft, "Free", 62),
    ] {
        let mirror = snapshot(scenario).await;
        assert!(rows(overview(&mirror)).any(|row| {
            row.item
                == SettingsItem::Credits {
                    balance: Some(SettingsCreditBalance {
                        tier: Some(tier.to_owned()),
                        left,
                    }),
                }
        }));
    }
}

#[tokio::test(start_paused = true)]
async fn effort_follows_the_unlocked_model_except_on_free() {
    let mut mirror = pictured().await;
    let settings = mirror.settings.as_mut().unwrap();
    let default = settings.new_chat_model.clone();
    let privacy = settings.privacy.as_mut().unwrap();
    privacy.in_force.tee_only = false;
    let model = script::EFFORTLESS_MODEL.to_owned();
    privacy.unlocked_model = crate::view::ModelChoiceView::Fixed {
        model: model.clone(),
    };

    let page = project(&mirror);
    assert!(rows(&page).any(|row| row.item
        == SettingsItem::Model {
            model: Some(model.clone()),
        }));
    assert!(
        !rows(&page).any(|row| matches!(row.item, SettingsItem::Effort { .. }))
    );

    mirror.credits = snapshot(Scenario::FreeDayLeft).await.credits;
    let page = project(&mirror);
    assert!(rows(&page).any(|row| row.item
        == SettingsItem::Model {
            model: default.clone(),
        }));
    assert!(
        rows(&page).any(|row| matches!(row.item, SettingsItem::Effort { .. }))
    );
}

#[tokio::test(start_paused = true)]
async fn connection_kinds_and_sign_in_targets() {
    let mut mirror = pictured().await;
    let home = cloud(&mut mirror);
    let mut microsoft = home.connections[0].clone();
    microsoft.provider = crate::view::ConnectionProvider::Microsoft;
    microsoft.address = "work@example.com".to_owned();
    microsoft.id = "work".to_owned();
    microsoft.state = ConnectionStatus::Broken {
        why: "Sign in again".to_owned(),
    };
    let mut dropbox = microsoft.clone();
    dropbox.provider = crate::view::ConnectionProvider::Dropbox;
    dropbox.address = "files@example.com".to_owned();
    dropbox.id = "files".to_owned();
    dropbox.grants = vec![crate::view::Grant::Files];
    dropbox.state = ConnectionStatus::Connected;
    home.connections.extend([microsoft, dropbox]);
    home.connectors[0].state = ConnectorStateView::SignIn {
        why: "Token expired".to_owned(),
    };
    let id = home.id.clone();
    let connector = home.connectors[0].id.clone();
    account_mut(&mut mirror).email_refused = true;

    let page = project(&mirror);
    assert_eq!(
        page.attention
            .into_iter()
            .map(|warning| warning.target)
            .collect::<Vec<_>>(),
        [
            SettingsAttentionTarget::RecoveryCode,
            SettingsAttentionTarget::Email,
            SettingsAttentionTarget::Connection {
                home: id.clone(),
                connection: "work".to_owned()
            },
            SettingsAttentionTarget::Connector {
                home: id,
                connector
            },
        ],
    );
    let page = project(&mirror);
    let labels = |label| {
        rows(&page)
            .find(|row| row.label == label)
            .unwrap()
            .value
            .as_deref()
    };
    assert_eq!(labels("work@example.com"), Some("Mail, calendar, OneDrive"));
    assert_eq!(labels("files@example.com"), Some("Files"));

    let account = account_mut(&mut mirror);
    account.no_recovery_code = false;
    account.email_refused = false;
    let home = cloud(&mut mirror);
    home.connections[1].state = ConnectionStatus::Connected;
    home.connectors[0].state = ConnectorStateView::Connected;
    assert!(project(&mirror).attention.is_empty());
}

#[tokio::test(start_paused = true)]
async fn routines_label_follows_the_bot_capability() {
    for (scenario, label) in [
        (Scenario::SignedIn, "Routines"),
        (Scenario::Bots, "Bots and routines"),
    ] {
        let mirror = snapshot(scenario).await;
        let row = rows(overview(&mirror))
            .find(|row| matches!(row.item, SettingsItem::BotsAndRoutines))
            .unwrap();
        assert_eq!(row.label, label);
    }
}

#[tokio::test(start_paused = true)]
async fn key_attention_comes_and_goes_with_the_cloud_routine() {
    let (client, mut ui) = started(Scenario::DepositFailed).await;
    assert!(overview(&ui.mirror).attention.is_empty());
    let home = cloud(&mut ui.mirror).id.clone();
    client.dispatch(Intent::SaveRoutine {
        id: None,
        home,
        schedule: ScheduleView::At { at: 0 },
        prompt: "Water the plants".to_owned(),
        name: None,
        posts: Some(RoutineChatView::Fresh),
        enabled: true,
        auto: false,
    });
    let target = |mirror: &Mirror| {
        overview(mirror).attention.iter().find_map(|warning| {
            match &warning.target {
                SettingsAttentionTarget::RoutineKey { routine } =>
                    Some(routine.clone()),
                _ => None,
            }
        })
    };
    ui.until("the key warning and its routine", |mirror| {
        target(mirror).is_some_and(|id| {
            mirror.routines.iter().any(|routine| routine.id == id)
        })
    })
    .await;
    let id = target(&ui.mirror).unwrap();
    let mut renamed = Mirror::snapshot(&client);
    cloud(&mut renamed).name = "Studio Cloud".to_owned();
    assert!(project(&renamed).attention.iter().any(|warning| {
        warning.target
            == SettingsAttentionTarget::RoutineKey {
                routine: id.clone(),
            }
            && warning.label == "Check Studio Cloud's key for your routines"
    }));
    let routine = ui
        .mirror
        .routines
        .iter()
        .find(|routine| routine.id == id)
        .unwrap();
    client.dispatch(Intent::SaveRoutine {
        id: Some(id),
        home: routine.home.clone(),
        schedule: routine.schedule.clone(),
        prompt: routine.prompt.clone(),
        name: routine.name.clone(),
        posts: None,
        enabled: false,
        auto: routine.auto,
    });
    ui.until("the key warning clears", |mirror| {
        mirror
            .routines
            .first()
            .is_some_and(|routine| !routine.enabled)
            && overview(mirror).attention.is_empty()
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn home_actions_need_an_actionable_cause() {
    let mut mirror = snapshot(Scenario::SandboxOff).await;
    let home = mirror
        .homes
        .iter_mut()
        .find(|home| home.kind == ViewHomeKind::Machine)
        .unwrap();
    let id = home.id.clone();
    assert!(matches!(home.sandbox, Some(SandboxView::Off { .. })));
    home.connect.can = Some(crate::view::ConnectableView::Ready {
        providers: Vec::new(),
    });
    home.connect.listed = None;
    home.connect.flow = Some(ConnectFlowView {
        connector: Some("TickTick".to_owned()),
        provider: crate::view::ConnectionProvider::Unknown,
        grants: Vec::new(),
        pasted: false,
        state: ConnectState::Failed {
            error: ErrorView::new(
                ErrorKind::Other,
                "Update the computer to connect services",
            ),
        },
    });
    let page = project(&mirror);
    assert_eq!(
        page.attention
            .into_iter()
            .map(|warning| warning.target)
            .collect::<Vec<_>>(),
        [
            SettingsAttentionTarget::HomeSandbox { home: id.clone() },
            SettingsAttentionTarget::HomeUpdate { home: id },
        ],
    );
    mirror.settings.as_mut().unwrap().mode = ApprovalMode::Ask;
    let home = mirror
        .homes
        .iter_mut()
        .find(|home| home.kind == ViewHomeKind::Machine)
        .unwrap();
    home.connect.listed = Some(Vec::new());
    assert!(project(&mirror).attention.is_empty());
}

#[tokio::test(start_paused = true)]
async fn cached_memory_remains_readable_while_editing_needs_pairing() {
    let (client, mut ui) = started(Scenario::SignedIn).await;
    let laptop = ui
        .mirror
        .homes
        .iter()
        .find(|home| home.name == "Work laptop")
        .unwrap();
    assert!(matches!(laptop.state, HomeState::Unpaired { .. }));
    assert!(!laptop.memory.entries.is_empty());
    assert!(!laptop.memory.can_edit);
    let cloud = cloud(&mut ui.mirror);
    assert!(matches!(cloud.state, HomeState::Asleep));
    assert!(cloud.memory.can_edit);
    let laptop = pair_laptop(&client, &mut ui).await;
    let memory = &ui
        .mirror
        .homes
        .iter()
        .find(|home| home.id == laptop)
        .unwrap()
        .memory;
    assert!(memory.can_edit);
    assert!(!memory.entries.is_empty());
}
