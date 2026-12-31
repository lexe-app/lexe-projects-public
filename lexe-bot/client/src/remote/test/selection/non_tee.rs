//! Choices outside a TEE through the signed outbox and log replay.

use lexe_bot_core::{
    api::ModelsResponse,
    enclave::{EnclaveCheck, Enclaves},
};

use super::*;
use crate::{
    intent::{ModelChoiceWarning, PrivacyChangeView},
    view::{
        ModelChoiceOption, ModelSelectionTarget, PrivacyLevelView, PrivacyView,
    },
};

const BAY: &str = "bay";
const LOCKED: &str = "This account sends chats to TEE models only. This chat's model or route is outside a TEE.";
const CONFIRM: &str =
    "Confirm this switch before choosing a model outside a TEE.";

impl Choice {
    async fn direct(unlocked: bool) -> Self {
        let (client, platform, mut watch) = signed_up_with_credit().await;
        let writer = Writer::of(&client);
        let home = HomeId::from_rng(&mut SysRng::new());
        writer.write(
            &mut platform.servers(),
            Writer::device(),
            Body::Home(Home {
                home,
                home_kind: HomeKind::Machine.into(),
                name: "Laptop".to_owned(),
                pk: *writer.agent.derive_home_key(&home).public_key(),
                retired: false,
                rest: Map::new(),
            }),
        );
        let chat = a_chat(&client, &platform, &mut watch, home).await;
        watch
            .until("the server model list", |w| !w.models.is_empty())
            .await;
        let mut fixture = Self {
            client,
            platform,
            watch,
            writer,
            home,
            chat,
        };
        fixture.home_write(fixture.chat_record(
            "Original",
            Some(TARGET),
            None,
            None,
        ));
        fixture.home_write(Body::Head {
            chat,
            head: None,
            re: None,
        });
        if unlocked {
            fixture.privacy(PrivacyChange::TeeOnly(false));
        }
        fixture.await_log().await;
        fixture.route(Some(EnclaveCheck::Direct), true, true);
        fixture.catalog(json!([
            { "id": TARGET, "name": "GLM" },
            { "id": BAY, "name": "Bay", "level": "zdr" },
        ]));
        fixture.open_choice_chat().await;
        fixture
    }

    fn route(
        &self,
        models: Option<EnclaveCheck>,
        selects: bool,
        enforces: bool,
    ) {
        let mut status =
            serde_json::to_value(&FakeLexebot::greeting()[0]).unwrap();
        status["selects_model"] = selects.into();
        status["enforces_tee_only"] = enforces.into();
        status["enclaves"] = json!(models.map(|models| Enclaves {
            models,
            search: None
        }));
        self.client.inner().update_account(|account| {
            account.state.set_home_state(
                self.home,
                HomeState::Online {
                    computer: crate::view::ComputerView::Absent,
                },
            );
            account.state.on_message(
                self.home,
                serde_json::from_value(status).unwrap(),
                0,
            );
        });
    }

    fn catalog(&self, models: Value) {
        let response: ModelsResponse = serde_json::from_value(json!({
            "models": models, "default": TARGET,
        }))
        .unwrap();
        self.client
            .inner()
            .update_account(|account| account.state.set_models(response));
    }

    async fn open_choice_chat(&mut self) {
        self.client.dispatch(Intent::OpenChat {
            chat: Some(self.chat.to_string()),
        });
        let chat = self.chat.to_string();
        self.watch
            .until("the open chat", |w| {
                w.chat.as_ref().is_some_and(|c| c.id == chat)
            })
            .await;
    }

    fn option(&self, model: &str) -> ModelChoiceOption {
        self.client.inner().read(|state| {
            state
                .session
                .account()
                .unwrap()
                .state
                .chat_view()
                .unwrap()
                .model_choices
                .into_iter()
                .find(|option| option.model == model)
                .unwrap()
        })
    }

    fn choose(&self, model: &str, seen: &str, warning: ModelChoiceWarning) {
        self.client.dispatch(Intent::ChooseModel {
            chat: self.chat.to_string(),
            model: model.to_owned(),
            seen: seen.to_owned(),
            warning,
        });
    }

    async fn refused(&mut self, why: &str) {
        self.watch
            .until(why, |w| w.errors.iter().any(|e| e.message == why))
            .await;
        assert!(self.client.inner().read(|s| {
            s.session.account().unwrap().state.outbox.iter().all(|r| {
                !matches!(
                    r.record.body,
                    Body::Request {
                        request: Request::SelectModel { .. },
                        ..
                    }
                )
            })
        }));
    }

    fn prefs(&self) -> PrivacyView {
        self.client.inner().read(|s| {
            s.session
                .account()
                .unwrap()
                .state
                .settings_view()
                .privacy
                .unwrap()
        })
    }

    fn set_pref(&self, change: PrivacyChangeView) {
        self.client.dispatch(Intent::SetPrivacy {
            seen: self.prefs().seen,
            change,
        });
    }

    async fn outcome(
        &mut self,
        target: ModelSelectionTarget,
        outcome: ModelSelectionOutcome,
    ) {
        self.watch
            .until("the choice outcome", |w| {
                w.chat
                    .as_ref()
                    .and_then(|c| c.model_selection.as_ref())
                    .is_some_and(|c| {
                        c.model == BAY
                            && c.target == target
                            && c.outcome == outcome
                    })
            })
            .await;
    }

    fn pair(&self, re: RecordRef) -> [Body; 2] {
        let mut chat = self.chat_record("Original", Some(BAY), None, None);
        let Body::Chat { level, .. } = &mut chat else {
            unreachable!()
        };
        *level = Some(PrivacyLevel::Unchecked);
        [
            chat,
            Body::Ack {
                re,
                outcome: Outcome::Done,
                cut: false,
            },
        ]
    }

    fn assert_level(watch: &Watch, chat: ChatId) -> bool {
        let id = chat.to_string();
        watch.chat.as_ref().is_some_and(|view| {
            view.id == id
                && view.level == Some(PrivacyLevelView::Unchecked)
                && view.recorded_model.as_deref() == Some(BAY)
        }) && watch.chats.iter().any(|summary| {
            summary.id == id
                && summary.level == Some(PrivacyLevelView::Unchecked)
        })
    }

    async fn restart(&mut self) {
        let client = Client::new(config(), self.platform.clone()).unwrap();
        let watch = Watch::new(&client);
        self.watch = watch;
        self.client = client;
        self.watch
            .until("restored log", |w| {
                w.chats.iter().any(|c| c.id == self.chat.to_string())
            })
            .await;
        self.open_choice_chat().await;
    }
}

#[tokio::test(start_paused = true)]
async fn confirmed_switch_raises_both_views_on_both_devices_and_replays() {
    let mut f = Choice::direct(true).await;
    let option = f.option(BAY);
    assert_eq!(option.level, Some(PrivacyLevelView::Unchecked));
    assert!(option.warns);
    f.choose(
        BAY,
        option.seen.as_deref().unwrap(),
        ModelChoiceWarning::Confirmed,
    );
    let (re, intent) = f.wait_for_choice().await;
    assert_eq!(intent.target, ModelTarget::ZdrConfirmed(BAY.into()));
    let target = ModelSelectionTarget::ZdrConfirmed;
    f.outcome(target, ModelSelectionOutcome::Pending).await;
    f.writer
        .write_all(&mut f.platform.servers(), f.home.into(), f.pair(re));
    f.outcome(target, ModelSelectionOutcome::Done).await;
    f.watch
        .until("recorded exposure in both views", |w| {
            Choice::assert_level(w, f.chat)
        })
        .await;
    f.restart().await;
    f.outcome(target, ModelSelectionOutcome::Done).await;
    f.watch
        .until("disk replay exposure", |w| Choice::assert_level(w, f.chat))
        .await;

    let (second, mut watch) =
        sign_in_elsewhere(&f.platform, f.writer.account).await;
    watch
        .until("the second device's log", |w| {
            w.chats.iter().any(|c| c.id == f.chat.to_string())
        })
        .await;
    second.dispatch(Intent::OpenChat {
        chat: Some(f.chat.to_string()),
    });
    watch
        .until("the second device's exposure", |w| {
            Choice::assert_level(w, f.chat)
        })
        .await;
    assert!(watch.chat.unwrap().model_selection.is_none());
}

#[tokio::test(start_paused = true)]
async fn warning_off_and_checked_tee_choose_distinct_targets() {
    let f = Choice::direct(true).await;
    f.privacy(PrivacyChange::WarnOnSwitch(false));
    f.await_log().await;
    let option = f.option(BAY);
    assert!(!option.warns);
    f.choose(
        BAY,
        option.seen.as_deref().unwrap(),
        ModelChoiceWarning::None,
    );
    let (re, intent) = f.wait_for_choice().await;
    assert_eq!(intent.target, ModelTarget::ZdrWarningOff(BAY.into()));
    f.writer
        .write_all(&mut f.platform.servers(), f.home.into(), f.pair(re));
    f.await_log().await;

    f.route(Some(EnclaveCheck::Checking), true, true);
    let option = f.option(TARGET);
    assert_eq!(option.level, Some(PrivacyLevelView::Tee));
    f.choose(
        TARGET,
        option.seen.as_deref().unwrap(),
        ModelChoiceWarning::None,
    );
    let (re, intent) = f.wait_for_choice().await;
    assert_eq!(intent.target, ModelTarget::Tee(TARGET.into()));
    f.answer(re, true);
    f.await_log().await;
    assert_eq!(f.recorded_model(), Some(TARGET.into()));
    let log = f.writer.read(&f.platform.servers());
    assert_eq!(
        log.chat(&f.chat).unwrap().level,
        Some(PrivacyLevel::Unchecked)
    );
}

#[tokio::test(start_paused = true)]
async fn queued_lock_restricts_immediately_and_queued_unlock_cannot_grant() {
    for start_unlocked in [false, true] {
        let mut f = Choice::direct(start_unlocked).await;
        let seen = f.option(BAY).seen.unwrap_or_default();
        f.platform.servers().refuse_appends = true;
        f.set_pref(PrivacyChangeView::TeeOnly {
            value: start_unlocked,
        });
        let prefs = f.prefs();
        assert_eq!(prefs.asked.tee_only, start_unlocked);
        assert!(prefs.in_force.tee_only);
        assert_eq!(f.option(BAY).unavailable.as_deref(), Some(LOCKED));
        f.choose(BAY, &seen, ModelChoiceWarning::Confirmed);
        f.refused(LOCKED).await;
    }
}

#[tokio::test(start_paused = true)]
async fn warning_requires_confirmation_for_the_same_model_and_context() {
    let mut f = Choice::direct(true).await;
    let seen = f.option(BAY).seen.unwrap();
    f.choose(BAY, &seen, ModelChoiceWarning::None);
    f.refused(CONFIRM).await;

    f.home_write(Body::Head {
        chat: f.chat,
        head: None,
        re: None,
    });
    f.await_log().await;
    assert_ne!(f.option(BAY).seen.as_deref(), Some(seen.as_str()));
    f.choose(BAY, &seen, ModelChoiceWarning::Confirmed);
    f.refused("The chat changed. Choose a model again.").await;
}

#[tokio::test(start_paused = true)]
async fn refuses_a_choice_during_a_turn_or_while_another_choice_waits() {
    let mut f = Choice::direct(true).await;
    let seen = f.option(BAY).seen.unwrap();
    let turn = f.writer.write(
        &mut f.platform.servers(),
        Writer::device(),
        Body::Request {
            home: f.home,
            chat: Some(f.chat),
            request: Request::Send {
                text: "A question".into(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            },
            run: None,
            trial: None,
        },
    );
    f.await_log().await;
    let busy = "Wait for this chat's turn or Stop to finish.";
    assert_eq!(f.option(BAY).unavailable.as_deref(), Some(busy));
    f.choose(BAY, &seen, ModelChoiceWarning::Confirmed);
    f.refused(busy).await;

    f.home_write(Body::Ack {
        re: turn,
        outcome: Outcome::Done,
        cut: false,
    });
    f.await_log().await;
    let seen = f.option(BAY).seen.unwrap();
    f.choose(BAY, &seen, ModelChoiceWarning::Confirmed);
    f.wait_for_choice().await;
    f.outcome(
        ModelSelectionTarget::ZdrConfirmed,
        ModelSelectionOutcome::Pending,
    )
    .await;
    let pending = "This chat already has a model choice waiting.";
    assert_eq!(f.option(BAY).unavailable.as_deref(), Some(pending));
    f.choose(BAY, &seen, ModelChoiceWarning::Confirmed);
    f.refused(pending).await;
}

#[tokio::test(start_paused = true)]
async fn direct_choice_requires_a_known_route_unique_listing_and_enforcement() {
    let mut f = Choice::direct(true).await;
    let seen = f.option(BAY).seen.unwrap();
    for (route, enforces, why) in [
        (
            Some(EnclaveCheck::Unknown),
            true,
            "This home hasn't reported how it reaches its models.",
        ),
        (
            None,
            true,
            "This home hasn't reported how it reaches its models.",
        ),
        (
            Some(EnclaveCheck::Checking),
            true,
            "Choose a model that runs in an enclave.",
        ),
        (
            Some(EnclaveCheck::Direct),
            false,
            "This home can't switch to that model outside a TEE.",
        ),
    ] {
        f.route(route, true, enforces);
        assert_eq!(f.option(BAY).unavailable.as_deref(), Some(why));
        f.choose(BAY, &seen, ModelChoiceWarning::Confirmed);
        f.refused(why).await;
    }
    f.route(Some(EnclaveCheck::Direct), false, true);
    f.choose(BAY, &seen, ModelChoiceWarning::Confirmed);
    f.refused("This home doesn't take model choices.").await;
    f.route(Some(EnclaveCheck::Direct), true, true);
    f.catalog(json!([
        { "id": BAY, "name": "Bay", "level": "zdr" },
        { "id": BAY, "name": "Bay again", "level": "zdr" },
    ]));
    f.choose(BAY, &seen, ModelChoiceWarning::Confirmed);
    f.refused("That model isn't available on this home.").await;
}

#[tokio::test(start_paused = true)]
async fn suppresses_warning_after_the_pair_and_keeps_it_in_force_until_accepted()
 {
    let mut f = Choice::direct(true).await;
    f.choose(
        BAY,
        &f.option(BAY).seen.unwrap(),
        ModelChoiceWarning::ConfirmedAndSuppress,
    );
    let (re, intent) = f.wait_for_choice().await;
    let target = ModelSelectionTarget::ZdrConfirmed;
    f.outcome(target, ModelSelectionOutcome::Pending).await;
    assert!(
        f.prefs().asked.warn_on_switch && f.prefs().in_force.warn_on_switch
    );

    let [chat, ack] = f.pair(re);
    f.home_write(chat);
    f.await_log().await;
    assert!(
        f.prefs().asked.warn_on_switch && f.prefs().in_force.warn_on_switch
    );
    assert_eq!(f.option(BAY).seen, None);
    f.platform.servers().refuse_appends = true;
    f.home_write(ack);
    f.outcome(target, ModelSelectionOutcome::Done).await;
    assert!(
        !f.prefs().asked.warn_on_switch && f.prefs().in_force.warn_on_switch
    );
    let next = f.option(BAY);
    assert!(next.warns);
    f.choose(BAY, &next.seen.unwrap(), ModelChoiceWarning::None);
    f.refused(CONFIRM).await;
    assert!(
        f.writer
            .read(&f.platform.servers())
            .privacy()
            .warn_on_switch
    );

    f.platform.servers().refuse_appends = false;
    f.watch
        .until("the accepted warning edit hides the switch", |w| {
            w.chat.as_ref().is_some_and(|c| {
                c.model_selection.is_none()
                    && c.level == Some(PrivacyLevelView::Unchecked)
            }) && w
                .settings
                .as_ref()
                .and_then(|s| s.privacy.as_ref())
                .is_some_and(|p| {
                    !p.asked.warn_on_switch && !p.in_force.warn_on_switch
                })
        })
        .await;
    let log = f.writer.read(&f.platform.servers());
    assert!(!log.privacy().warn_on_switch);
    assert_ne!(log.privacy().revision, intent.privacy);
    f.restart().await;
    assert!(f.watch.chat.unwrap().model_selection.is_none());
}

#[tokio::test(start_paused = true)]
async fn refusal_or_displacement_drops_suppression_and_replays_the_outcome() {
    for displace in [false, true] {
        let mut f = Choice::direct(true).await;
        f.choose(
            BAY,
            &f.option(BAY).seen.unwrap(),
            ModelChoiceWarning::ConfirmedAndSuppress,
        );
        let (re, _) = f.wait_for_choice().await;
        let message = "That model isn't available on this home.".to_owned();
        if displace {
            f.home_write(Body::Head {
                chat: f.chat,
                head: None,
                re: None,
            });
        }
        f.home_write(Body::Ack {
            re,
            outcome: Outcome::Failed {
                message: message.clone(),
            },
            cut: false,
        });
        let target = ModelSelectionTarget::ZdrConfirmed;
        let outcome = if displace {
            ModelSelectionOutcome::Changed
        } else {
            ModelSelectionOutcome::Refused { message }
        };
        f.outcome(target, outcome.clone()).await;
        assert!(
            f.prefs().asked.warn_on_switch && f.prefs().in_force.warn_on_switch
        );
        assert_eq!(f.recorded_model(), Some(TARGET.into()));
        f.restart().await;
        f.outcome(target, outcome).await;
        assert!(f.prefs().in_force.warn_on_switch);
    }
}

#[tokio::test(start_paused = true)]
async fn restart_before_the_pair_preserves_the_switch_but_drops_suppression() {
    let mut f = Choice::direct(true).await;
    f.choose(
        BAY,
        &f.option(BAY).seen.unwrap(),
        ModelChoiceWarning::ConfirmedAndSuppress,
    );
    let (re, intent) = f.wait_for_choice().await;
    let target = ModelSelectionTarget::ZdrConfirmed;
    f.outcome(target, ModelSelectionOutcome::Pending).await;
    f.restart().await;
    f.outcome(target, ModelSelectionOutcome::Pending).await;
    f.writer
        .write_all(&mut f.platform.servers(), f.home.into(), f.pair(re));
    f.outcome(target, ModelSelectionOutcome::Done).await;
    let log = f.writer.read(&f.platform.servers());
    assert!(log.privacy().warn_on_switch);
    assert_eq!(log.privacy().revision, intent.privacy);
    assert!(
        f.prefs().asked.warn_on_switch && f.prefs().in_force.warn_on_switch
    );
}

#[tokio::test(start_paused = true)]
async fn a_queued_privacy_edit_takes_precedence_over_warning_suppression() {
    let mut f = Choice::direct(true).await;
    f.choose(
        BAY,
        &f.option(BAY).seen.unwrap(),
        ModelChoiceWarning::ConfirmedAndSuppress,
    );
    let (re, _) = f.wait_for_choice().await;
    f.platform.servers().refuse_appends = true;
    f.set_pref(PrivacyChangeView::NonTeeMemory { value: true });
    assert!(f.prefs().asked.non_tee_memory);
    assert!(!f.prefs().in_force.non_tee_memory_allowed);
    f.writer
        .write_all(&mut f.platform.servers(), f.home.into(), f.pair(re));
    f.outcome(
        ModelSelectionTarget::ZdrConfirmed,
        ModelSelectionOutcome::Done,
    )
    .await;
    assert!(f.prefs().asked.warn_on_switch);
    f.platform.servers().refuse_appends = false;
    poll_until("the competing edit in force", async || {
        f.prefs().in_force.non_tee_memory_allowed
    })
    .await;
    assert!(f.prefs().in_force.warn_on_switch);
}
