//! Incognito chats, as the fake's homes answer them.

use super::*;
use crate::{
    intent::ModelChoiceWarning,
    live_view::LiveViewEvent,
    view::{ApprovalState, ChatSummary, IncognitoView},
};

/// A chat just started on a home that offers it, open in `ui`.
struct Chat {
    client: Client,
    ui: Ui,
    id: String,
}

impl Chat {
    async fn start() -> Self {
        Self::start_on("Cloud").await
    }

    async fn start_on(home: &str) -> Self {
        let client = client(Scenario::Incognito);
        let mut ui = Ui::new(&client);
        ui.until("homes that offer incognito chats", |m| {
            m.homes.len() == 2 && m.homes.iter().all(|home| home.incognito)
        })
        .await;
        let find = |m: &Mirror| {
            m.homes
                .iter()
                .find(|h| h.name == home)
                .expect("Seeded")
                .clone()
        };
        let home = find(&ui.mirror).id;
        client.dispatch(Intent::SelectHome { home });
        ui.until("the home", |m| find(m).selected).await;
        client.dispatch(Intent::StartIncognito);
        ui.until("the chat", |m| open(m).is_some()).await;
        let id = ui.mirror.chat.as_ref().unwrap().id.clone();
        Self { client, ui, id }
    }

    /// Sends `text`, whose turn the views show as running at once.
    fn send(&mut self, text: &str) {
        let chat = self.id.clone();
        self.client.dispatch(Intent::SetIncognitoDraft {
            chat: chat.clone(),
            text: text.to_owned(),
        });
        self.client.dispatch(Intent::SendIncognito { chat });
        self.ui.drain();
    }

    /// Waits until the turn that was sent ended.
    async fn ended(&mut self) {
        let id = self.id.clone();
        self.ui
            .until("the turn's end", |m| {
                row(m, &id).is_some_and(|row| row.run == RunView::Idle)
            })
            .await;
    }

    async fn ask(&mut self, text: &str) {
        self.send(text);
        self.ended().await;
    }

    fn title(&self) -> &str {
        &row(&self.ui.mirror, &self.id).unwrap().title
    }

    /// The draft's text, and the last turn's notice.
    fn refused(&self) -> (&str, &TurnOutcome) {
        let draft = open(&self.ui.mirror).unwrap().text.as_str();
        let mut blocks = self.ui.mirror.blocks.iter().rev();
        let outcome = blocks.find_map(|block| match &block.content {
            BlockContent::TurnEnd { outcome, .. } => Some(outcome),
            _ => None,
        });
        (draft, outcome.expect("A notice"))
    }
}

fn open(mirror: &Mirror) -> Option<&IncognitoView> {
    mirror.chat.as_ref()?.incognito.as_ref()
}

fn row<'a>(mirror: &'a Mirror, chat: &str) -> Option<&'a ChatSummary> {
    mirror.chats.iter().find(|row| row.id == chat)
}

/// A turn streams, runs a tool and waits for an approval; the answer goes on
/// with it, and then the home titles the chat.
#[tokio::test(start_paused = true)]
async fn asks_then_goes_on_and_titles() {
    for (allow, reply) in [
        (true, "Ask me any time to change it."),
        (false, "write the file."),
    ] {
        let mut chat = Chat::start().await;
        chat.send("What is in my notes?");
        chat.ui
            .until("a streamed reply", |m| {
                has(m, |block| {
                    matches!(
                        block,
                        BlockContent::Assistant {
                            streaming: true,
                            ..
                        }
                    )
                })
            })
            .await;
        let waiting = |m: &Mirror| {
            m.blocks.iter().find_map(|block| match &block.content {
                BlockContent::Approval {
                    state: ApprovalState::Asked { .. },
                    call,
                    ..
                } => Some(call.clone()),
                _ => None,
            })
        };
        chat.ui.until("the call", |m| waiting(m).is_some()).await;
        assert_eq!(chat.title(), "What is in my notes?");

        let call = waiting(&chat.ui.mirror).unwrap();
        chat.client.dispatch(Intent::Approve {
            chat: chat.id.clone(),
            call,
            allow,
        });
        chat.ui
            .until("the reply", |m| has(m, |b| finished_with(b, reply)))
            .await;
        let id = chat.id.clone();
        chat.ui
            .until("the title", |m| {
                row(m, &id).unwrap().title == "Going through the notes"
            })
            .await;
    }
}

/// A card's pictures come with it, and download from the client's memory.
#[tokio::test(start_paused = true)]
async fn shows_pictures() {
    let mut chat = Chat::start().await;
    chat.ask("Show me some pictures").await;
    let blocks = chat.ui.mirror.blocks.iter();
    let pictures = blocks
        .filter_map(|block| match &block.content {
            BlockContent::Pictures { pictures, .. } => Some(pictures.clone()),
            _ => None,
        })
        .flatten()
        .collect::<Vec<_>>();
    assert_eq!(pictures.len(), 3);
    for picture in pictures {
        let data = chat.client.picture(picture.file).await.unwrap();
        assert!(data.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}

/// A message that its home refuses comes back into the draft, under a notice
/// that says why.
#[tokio::test(start_paused = true)]
async fn refuses() {
    for (text, why) in [
        ("This is too large", "This incognito chat is too large"),
        ("This is unsupported", "This home doesn't offer"),
        ("There is no credit", "out of credit"),
    ] {
        let mut chat = Chat::start().await;
        chat.ask(text).await;
        let (draft, outcome) = chat.refused();
        assert_eq!(draft, text);
        let message = match outcome {
            TurnOutcome::NoCredit { message } => message,
            TurnOutcome::Failed { message } => message,
            outcome => panic!("{outcome:?}"),
        };
        assert!(message.contains(why), "{message}");
        let no_credit = matches!(outcome, TurnOutcome::NoCredit { .. });
        assert_eq!(no_credit, text.contains("credit"));
    }
}

/// A turn whose home's session ends keeps what it got, and the next message
/// goes to the session after.
#[tokio::test(start_paused = true)]
async fn outlives_a_lost_session() {
    let mut chat = Chat::start().await;
    chat.ask("Please disconnect").await;
    let (draft, outcome) = chat.refused();
    assert_eq!(draft, "");
    assert!(matches!(
        outcome,
        TurnOutcome::Failed { message } if message.contains("interrupted")
    ));
    assert!(has(&chat.ui.mirror, |b| {
        matches!(b, BlockContent::Assistant { .. })
    }));
    chat.send("quick");
    let quick = |b: &BlockContent| finished_with(b, "quick answer");
    chat.ui.until("a reply", |m| has(m, quick)).await;
}

/// Stop ends a turn partway, and the chat takes another message.
#[tokio::test(start_paused = true)]
async fn stops() {
    let mut chat = Chat::start().await;
    chat.send("A long one");
    chat.ui
        .until("a streamed reply", |m| {
            has(m, |b| matches!(b, BlockContent::Assistant { .. }))
        })
        .await;
    chat.client.dispatch(Intent::Stop {
        chat: chat.id.clone(),
    });
    chat.ended().await;
    assert!(matches!(chat.refused().1, TurnOutcome::Stopped));
    chat.ask("quick").await;
    assert!(has(&chat.ui.mirror, |b| finished_with(b, "quick answer")));
}

/// A turn that browses offers its tab's live view while it goes, and the view
/// closes with it, whether it is done, stopped or its chat ends.
#[tokio::test(start_paused = true)]
async fn shows_its_browser() {
    let offers = |m: &Mirror| {
        let header = m.chat.as_ref().is_some_and(|chat| chat.browser);
        let calls = |b: &BlockContent| match b {
            BlockContent::ToolCall { watch, .. } => *watch,
            _ => false,
        };
        (header, has(m, calls))
    };
    for end in ["done", "stop", "end"] {
        let mut chat = Chat::start().await;
        let Chat { client, id, .. } = &chat;
        let (client, id) = (client.clone(), id.clone());
        let refused = client.live_view(&id, 640).err().expect("No run");
        assert!(refused.message.contains("isn't open"), "{refused:?}");

        chat.send("Browse the shop");
        chat.ui
            .until("the offer", |m| offers(m) == (true, true))
            .await;
        let view = client.live_view(&id, 640).expect("A run's browser");
        let LiveViewEvent::Frame { view: tab, .. } = view.next().await else {
            panic!("A frame");
        };
        assert_eq!(tab.host.as_deref(), Some("shop.example"));

        match end {
            "stop" => client.dispatch(Intent::Stop { chat: id.clone() }),
            "end" => client.dispatch(Intent::EndIncognito { chat: id.clone() }),
            _ => (),
        }
        let closed = async {
            loop {
                if let LiveViewEvent::Closed { why } = view.next().await {
                    break why;
                }
            }
        };
        let why = timeout(Duration::from_secs(600), closed).await;
        assert!(why.expect("Closed").contains("as its run ended"));
        if end == "end" {
            chat.ui.until("no chat", |m| m.chat.is_none()).await;
            continue;
        }
        chat.ended().await;
        assert_eq!(offers(&chat.ui.mirror), (false, false));
        let replied =
            |b: &BlockContent| finished_with(b, script::BROWSED_REPLY);
        assert_eq!(has(&chat.ui.mirror, replied), end == "done");
    }
}

/// A model outside a TEE is confirmed before a message goes to it.
#[tokio::test(start_paused = true)]
async fn confirms_a_model_outside_a_tee() {
    let mut chat = Chat::start_on("Work laptop").await;
    let choose = |model: &str, seen: &str| Intent::ChooseModel {
        chat: chat.id.clone(),
        model: model.to_owned(),
        seen: seen.to_owned(),
        warning: ModelChoiceWarning::Confirmed,
    };

    // The laptop asks its provider directly, even for the default model.
    let confirm = |m: &Mirror| open(m).unwrap().confirm.clone();
    let asked = confirm(&chat.ui.mirror).expect("A warning");
    chat.client.dispatch(choose(&asked.model, &asked.seen));
    chat.ui.until("no warning", |m| confirm(m).is_none()).await;

    let choices = &chat.ui.mirror.chat.as_ref().unwrap().model_choices;
    let bay = choices.iter().find(|c| c.model == script::BAY).unwrap();
    assert!(bay.warns);
    chat.client
        .dispatch(choose(&bay.model, bay.seen.as_ref().unwrap()));
    chat.ask("quick").await;
    assert!(has(&chat.ui.mirror, |b| finished_with(b, "quick answer")));
}

/// No other scenario's homes offer incognito chats.
#[tokio::test(start_paused = true)]
async fn offers_none_elsewhere() {
    let client = client(Scenario::PrivacyModelChoice);
    let mut ui = Ui::new(&client);
    ui.until("the homes", |m| {
        m.homes
            .iter()
            .any(|h| matches!(h.state, HomeState::Online { .. }))
    })
    .await;
    assert!(ui.mirror.homes.iter().all(|home| !home.incognito));
}
