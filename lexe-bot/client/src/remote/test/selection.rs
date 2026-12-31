//! TEE choices through the remote client, its signed outbox and a fake home.

use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::Effort,
    log::{Privacy, PrivacyChange},
};

use super::*;
use crate::view::ModelSelectionOutcome;

mod non_tee;

/// The model requested by the choice control.
const TARGET: &str = "glm-5.3";
/// The fake home's words when its acceptance path is closed.
const REFUSAL: &str = "Cloud's software is too old for this request";

/// A chat and its home in the remote client's fake account.
struct Choice {
    client: Client,
    platform: Arc<TestPlatform>,
    watch: Watch,
    writer: Writer,
    home: HomeId,
    chat: ChatId,
}

impl Choice {
    /// Opens a chat with a real history and an effective privacy revision.
    async fn open(capable: bool) -> Self {
        Self::from_status(Some(capable)).await
    }

    /// Opens a chat against the given capability, absent from older homes.
    async fn from_status(capability: Option<bool>) -> Self {
        let (client, platform, mut watch) = signed_up_with_credit().await;
        let home = cloud_home(&platform).await;
        let chat = a_chat(&client, &platform, &mut watch, home).await;
        let writer = Writer::of(&client);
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
            Some("kimi-k3.1-pro"),
            None,
            None,
        ));
        fixture.home_write(Body::Head {
            chat,
            head: None,
            re: None,
        });
        fixture.privacy(PrivacyChange::WarnOnSwitch(false));
        let mut greeting = FakeLexebot::greeting();
        let mut status = serde_json::to_value(&greeting[0]).unwrap();
        let fields = status.as_object_mut().unwrap();
        match capability {
            Some(value) => fields.insert("selects_model".into(), value.into()),
            None => fields.remove("selects_model"),
        };
        greeting[0] = serde_json::from_value(status).unwrap();
        lexebot_greets(&fixture.platform, &fixture.client, home, greeting);
        fixture.watch.until("the home online", online(home)).await;
        fixture.await_log().await;
        fixture.client.dispatch(Intent::OpenChat {
            chat: Some(chat.to_string()),
        });
        fixture
            .watch
            .until("the choice view", |w| {
                w.chat.as_ref().is_some_and(|view| {
                    view.title == "Original"
                        && view.model_selection_seen.is_some()
                            == capability.unwrap_or_default()
                })
            })
            .await;
        fixture
    }

    /// A record for this chat, as either an unrelated edit or a choice.
    fn chat_record(
        &self,
        title: &str,
        model: Option<&str>,
        effort: Option<Effort>,
        re: Option<RecordRef>,
    ) -> Body {
        Body::Chat {
            chat: self.chat,
            home: self.home,
            title: title.to_owned(),
            model: model.map(ModelId::from),
            effort,
            level: Some(PrivacyLevel::Tee),
            re,
        }
    }

    /// The actual model from the log, independent of catalog fallbacks.
    fn recorded_model(&self) -> Option<ModelId> {
        self.writer
            .read(&self.platform.servers())
            .chat(&self.chat)
            .unwrap()
            .model
            .clone()
    }

    /// Writes an ordinary home record.
    fn home_write(&self, body: Body) {
        self.writer
            .write(&mut self.platform.servers(), self.home.into(), body);
    }

    /// An effective edit by a second device.
    fn privacy(&self, change: PrivacyChange) {
        let mut servers = self.platform.servers();
        let before = self
            .writer
            .read(&servers)
            .selection_context(&self.chat)
            .unwrap();
        self.writer.write(
            &mut servers,
            Writer::device(),
            Body::Privacy(Privacy::V1 {
                after: before.privacy,
                change,
            }),
        );
    }

    /// The model-choice snapshot shown to the user.
    fn seen(&self) -> String {
        self.watch
            .chat
            .as_ref()
            .unwrap()
            .model_selection_seen
            .clone()
            .unwrap_or_default()
    }

    /// The intent that the open chat's choice control dispatches.
    fn pick(&self, seen: String) -> Intent {
        Intent::SelectModel {
            chat: self.chat.to_string(),
            model: TARGET.to_owned(),
            seen,
        }
    }

    /// Presses the choice control, then waits for the real outbox to append.
    async fn press(&self) -> (RecordRef, ModelSelection) {
        self.client.dispatch(self.pick(self.seen()));
        self.wait_for_choice().await
    }

    async fn wait_for_choice(&self) -> (RecordRef, ModelSelection) {
        let mut found = None;
        poll_until("the signed choice in the log", async || {
            let servers = self.platform.servers();
            let model = self.writer.read(&servers);
            found = model.pending(&self.home).find_map(|p| {
                let Request::SelectModel {
                    intent: Some(intent),
                } = &p.request
                else {
                    return None;
                };
                let entry =
                    &servers.logs[&self.writer.account][p.seq as usize - 1];
                let signed =
                    self.writer.log_key.open_record(&entry.data.0).unwrap();
                assert!(signed.device().is_some());
                // This checks the original signed JSON, including tags,
                // null/absent fields and duplicate keys.
                assert_eq!(model.selection_candidate(&p.re), Some(intent));
                Some((p.re, intent.clone()))
            });
            found.is_some()
        })
        .await;
        found.unwrap()
    }

    /// Answers as the home does, with a pair at consecutive writer counts
    /// when capable and the candidate still holds, otherwise a failed ack.
    fn answer(&self, re: RecordRef, capable: bool) {
        let mut servers = self.platform.servers();
        let log = self.writer.read(&servers);
        let mut records = Vec::new();
        let outcome = if capable
            && let Some(ModelSelection {
                target: ModelTarget::Tee(model),
                ..
            }) = log.selection_candidate(&re)
        {
            let chat = log.chat(&self.chat).unwrap();
            records.push(self.chat_record(
                &chat.title,
                Some(&model.0),
                chat.effort.clone(),
                None,
            ));
            Outcome::Done
        } else {
            let message = if capable { "The chat changed" } else { REFUSAL };
            Outcome::Failed {
                message: message.to_owned(),
            }
        };
        records.push(Body::Ack {
            re,
            outcome,
            cut: false,
        });
        self.writer
            .write_all(&mut servers, self.home.into(), records);
    }

    /// Waits for the client to have replayed through the current log end.
    async fn await_log(&self) {
        let seq = self.writer.read(&self.platform.servers()).seq();
        poll_until("the current log end on the device", async || {
            self.client.inner().read(|state| {
                state
                    .session
                    .account()
                    .is_some_and(|a| a.state.model.seq() >= seq)
            })
        })
        .await;
    }

    /// Waits for the UI to see the target's outcome.
    async fn shows(&mut self, outcome: ModelSelectionOutcome) {
        self.watch
            .until("the choice outcome", |w| {
                w.chat
                    .as_ref()
                    .and_then(|c| c.model_selection.as_ref())
                    .is_some_and(|pick| {
                        pick.model == TARGET && pick.outcome == outcome
                    })
            })
            .await;
    }
}

/// The signed choice uses all three references shown at the press, and
/// Done survives reopening from the server log.
#[tokio::test(start_paused = true)]
async fn model_choice_confirms_exactly_and_replays() {
    let mut f = Choice::open(true).await;
    let expected = f
        .writer
        .read(&f.platform.servers())
        .selection_context(&f.chat)
        .unwrap();
    let (re, intent) = f.press().await;
    assert_eq!(intent.target, ModelTarget::Tee(TARGET.into()));
    assert_eq!(intent.selection, expected.selection);
    assert_eq!(intent.history, expected.history);
    assert!(intent.history.is_some());
    assert_eq!(intent.privacy, expected.privacy);
    assert!(intent.privacy.is_some());
    f.shows(ModelSelectionOutcome::Pending).await;
    f.answer(re, true);
    f.shows(ModelSelectionOutcome::Done).await;
    assert_eq!(f.recorded_model(), Some(TARGET.into()));

    drop(f.watch);
    drop(f.client);
    f.platform.clear_log().await.unwrap();
    let client = Client::new(config(), f.platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("the restarted device", Watch::ready).await;
    watch
        .until("the replayed chat", |w| {
            w.chats.iter().any(|c| c.id == f.chat.to_string())
        })
        .await;
    client.dispatch(Intent::OpenChat {
        chat: Some(f.chat.to_string()),
    });
    watch
        .until("the replayed Done", |w| {
            w.chat
                .as_ref()
                .and_then(|c| c.model_selection.as_ref())
                .is_some_and(|c| {
                    c.model == TARGET
                        && c.outcome == ModelSelectionOutcome::Done
                })
        })
        .await;
}

/// A closed writer refuses with its own words and leaves the model alone.
#[tokio::test(start_paused = true)]
async fn model_choice_refusal_keeps_the_model() {
    let mut f = Choice::open(true).await;
    let before = f.recorded_model();
    let (re, _) = f.press().await;
    f.answer(re, false);
    f.shows(ModelSelectionOutcome::Refused {
        message: REFUSAL.to_owned(),
    })
    .await;
    assert_eq!(f.recorded_model(), before);
}

/// A same-model Chat alone and another request's Done prove nothing about
/// the choice this device made.
#[tokio::test(start_paused = true)]
async fn model_choice_needs_its_own_matching_answer() {
    let mut f = Choice::open(true).await;
    let (re, intent) = f.press().await;
    let other = f.writer.write(
        &mut f.platform.servers(),
        Writer::device(),
        Body::Request {
            home: f.home,
            chat: Some(f.chat),
            request: Request::SelectModel {
                intent: Some(intent),
            },
            run: None,
            trial: None,
        },
    );
    f.home_write(f.chat_record("Original", Some(TARGET), None, None));
    f.await_log().await;
    f.shows(ModelSelectionOutcome::Pending).await;
    assert_ne!(re, other);
    f.home_write(Body::Ack {
        re: other,
        outcome: Outcome::Done,
        cut: false,
    });
    f.shows(ModelSelectionOutcome::Changed).await;
    assert_eq!(f.recorded_model(), Some(TARGET.into()));
}

/// The captured chat revision covers title and effort, and the other two
/// references cover new history and effective privacy edits.
#[tokio::test(start_paused = true)]
async fn model_choices_overtaken_before_the_refusal() {
    let mut f = Choice::open(true).await;
    for change in 0..4 {
        let (re, _) = f.press().await;
        f.shows(ModelSelectionOutcome::Pending).await;
        let before = f.recorded_model();
        let name = before.as_ref().map(|id| id.0.as_str());
        match change {
            0 => f.home_write(f.chat_record("Renamed", name, None, None)),
            1 => f.home_write(f.chat_record(
                "Renamed",
                name,
                Some(Effort("high".to_owned())),
                None,
            )),
            2 => f.home_write(Body::Node(Node {
                id: NodeId::from_array([0xaa; 16]),
                chat: f.chat,
                parent: None,
                at: 0,
                re: None,
                harness: None,
                payload: Payload::User {
                    text: "New history".to_owned(),
                    attachments: Vec::new(),
                    author: f.home.into(),
                    from: None,
                    tz: None,
                },
            })),
            3 => f.privacy(PrivacyChange::TeeOnly(false)),
            _ => unreachable!(),
        }
        f.shows(ModelSelectionOutcome::Changed).await;
        f.answer(re, true);
        f.await_log().await;
        f.shows(ModelSelectionOutcome::Changed).await;
        assert_eq!(f.recorded_model(), before);
    }
}

/// A later revision invalidates a confirmation even if it preserves the
/// chosen model.
#[tokio::test(start_paused = true)]
async fn model_choice_done_expires_with_its_revision() {
    let mut f = Choice::open(true).await;
    let (re, _) = f.press().await;
    f.answer(re, true);
    f.shows(ModelSelectionOutcome::Done).await;
    f.home_write(f.chat_record("Renamed", Some(TARGET), None, None));
    f.shows(ModelSelectionOutcome::Changed).await;
}

/// Purging the request removes the target from the live view as on replay.
#[tokio::test(start_paused = true)]
async fn model_choice_forgets_a_purged_request() {
    let mut f = Choice::open(true).await;
    let (re, _) = f.press().await;
    let seq = f
        .writer
        .read(&f.platform.servers())
        .pending(&f.home)
        .find(|p| p.re == re)
        .unwrap()
        .seq;
    f.answer(re, true);
    f.shows(ModelSelectionOutcome::Done).await;
    f.writer.write(
        &mut f.platform.servers(),
        Writer::device(),
        Body::Purge {
            seqs: vec![(seq, 1)],
            blobs: Vec::new(),
        },
    );
    f.watch
        .until("the erased choice", |w| {
            w.chat.as_ref().is_some_and(|c| c.model_selection.is_none())
        })
        .await;
}

/// An absent or false flag prevents numbering a choice on the device.
#[tokio::test(start_paused = true)]
async fn model_choice_needs_a_home_that_advertises_it() {
    for flag in [None, Some(false)] {
        let mut f = Choice::from_status(flag).await;
        let seq = f.writer.read(&f.platform.servers()).seq();
        assert!(f.seen().is_empty());
        f.client.dispatch(f.pick(String::new()));
        f.watch
            .until("the unsupported home", |w| {
                w.errors.iter().any(|e| {
                    e.message == "This home doesn't take model choices."
                })
            })
            .await;
        assert_eq!(f.writer.read(&f.platform.servers()).seq(), seq);
        assert!(f.client.inner().read(|s| {
            s.session.account().unwrap().state.outbox.is_empty()
        }));
    }
}

/// A second press sees an unanswered request immediately in the outbox.
#[tokio::test(start_paused = true)]
async fn model_choice_two_presses_write_once() {
    let mut f = Choice::open(true).await;
    let intent = f.pick(f.seen());
    let seq = f.writer.read(&f.platform.servers()).seq();
    f.client.dispatch(intent.clone());
    f.client.dispatch(intent);
    f.watch
        .until("the duplicate press refused", |w| {
            w.errors.iter().any(|e| {
                e.message == "This chat already has a model choice waiting."
            })
        })
        .await;
    f.shows(ModelSelectionOutcome::Pending).await;
    poll_until("the one choice in the log", async || {
        f.writer.read(&f.platform.servers()).seq() > seq
    })
    .await;
    assert_eq!(
        f.writer
            .read(&f.platform.servers())
            .pending(&f.home)
            .count(),
        1
    );
    assert_eq!(f.writer.read(&f.platform.servers()).seq(), seq + 1);
}

/// A new log revision after drawing the control invalidates the press.
#[tokio::test(start_paused = true)]
async fn model_choice_declines_a_stale_snapshot() {
    let mut f = Choice::open(true).await;
    let before = f.seen();
    f.home_write(f.chat_record("Renamed", None, None, None));
    f.watch
        .until("the renamed chat", |w| {
            w.chat.as_ref().is_some_and(|c| c.title == "Renamed")
        })
        .await;
    assert_ne!(f.seen(), before);
    f.client.dispatch(f.pick(before));
    f.watch
        .until("the stale press refused", |w| {
            w.errors
                .iter()
                .any(|e| e.message == "The chat changed. Choose a model again.")
        })
        .await;
    assert_eq!(
        f.writer
            .read(&f.platform.servers())
            .pending(&f.home)
            .count(),
        0
    );
}
