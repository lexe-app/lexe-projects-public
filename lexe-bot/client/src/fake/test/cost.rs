//! What a request costs, as a UI sees it while the request runs and after:
//! the "research" request's, its responses at its model's price of 900,000,
//! 15,000 and 2,175,000 USD micro-dollars per million tokens of input,
//! cached input and output, and its searches at 75,000 each.

use super::*;
use crate::{cost::Cost, view::CostView};

/// The "research" request's figure once its home wrote `responses` of its
/// three responses, which cost 11,126.25, 2,241 and 3,315 micro-dollars,
/// and answered `searches` of its two searches.
fn research(responses: usize, searches: u32) -> Cost {
    let pico = [11_126_250_000_u128, 2_241_000_000, 3_315_000_000];
    let pico = pico[..responses].iter().sum::<u128>();
    Cost {
        model_micro: u64::try_from(pico.div_ceil(1_000_000)).unwrap(),
        searches,
        search_micro: 75_000 * u64::from(searches),
    }
}

fn view(credits: &str, searches: u32, search: &str, model: &str) -> CostView {
    CostView {
        credits: credits.to_owned(),
        searches,
        search_credits: search.to_owned(),
        model_credits: model.to_owned(),
    }
}

/// The open chat's running figure.
fn running(mirror: &Mirror) -> Option<&CostView> {
    mirror.chat.as_ref()?.cost.as_ref()
}

/// The figure of the open chat's first request, once that is over.
fn finished(mirror: &Mirror) -> Option<&CostView> {
    mirror.blocks.iter().find_map(|block| match &block.content {
        BlockContent::User { cost, .. } => cost.as_ref(),
        _ => None,
    })
}

/// The costs of the open chat as the client works them out: its first
/// request's, once that is over, and the running one's.
fn costs(client: &Client, ui: &Ui) -> (Option<Cost>, Option<Cost>) {
    let chat = ui.mirror.chat.as_ref().unwrap();
    let chat = chat.id.parse::<ChatId>().unwrap();
    client.inner().read(|state| {
        let state = &state.session.account().unwrap().state;
        let path = state.model.path(&chat);
        let finished = state.request_cost(chat, path[0].id, &path[1..]);
        (finished, state.running_cost(&chat))
    })
}

/// A new chat that `text` starts.
async fn started(text: &str) -> (Client, Ui) {
    let client = client(Scenario::SignedIn);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    client.dispatch(Intent::Send {
        chat: None,
        text: text.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    (client, ui)
}

async fn research_started() -> (Client, Ui) {
    started("Research Lisbon in March").await
}

/// While a request runs, its chat shows what it has cost so far, and its
/// message nothing; once it is over, its message shows what it cost.
#[tokio::test(start_paused = true)]
async fn prices_a_request_to_the_micro_dollar() {
    let (client, mut ui) = research_started().await;

    let so_far = view("89 credits", 1, "75", "14");
    ui.until("searched once", |m| running(m) == Some(&so_far))
        .await;
    assert_eq!(finished(&ui.mirror), None);
    assert_eq!(costs(&client, &ui), (None, Some(research(2, 1))));

    let spent = view("167 credits", 2, "150", "17");
    ui.until("replied", |m| {
        finished(m) == Some(&spent) && running(m).is_none()
    })
    .await;
    assert_eq!(costs(&client, &ui), (Some(research(3, 2)), None));
}

/// A request stopped as it replies keeps its figure: the reply its stop
/// left without usage counts as nothing.
#[tokio::test(start_paused = true)]
async fn a_stopped_request_keeps_its_figure() {
    let (client, mut ui) = research_started().await;

    let so_far = view("164 credits", 2, "150", "14");
    ui.until("searched twice", |m| running(m) == Some(&so_far))
        .await;
    let chat = ui.mirror.chat.as_ref().unwrap().id.clone();
    client.dispatch(Intent::Stop { chat });
    ui.until("stopped", |m| finished(m) == Some(&so_far)).await;
    assert_eq!(costs(&client, &ui), (Some(research(2, 2)), None));
}

/// A request with no search costs its one response: 6,382.5 micro-dollars
/// of "mull"'s long thought and reply.
#[tokio::test(start_paused = true)]
async fn a_reply_alone_costs_its_response() {
    let (client, mut ui) = started("Mull it over").await;

    let spent = view("7 credits", 0, "0", "7");
    ui.until("replied", |m| finished(m) == Some(&spent)).await;
    let cost = Cost {
        model_micro: 6_383,
        searches: 0,
        search_micro: 0,
    };
    assert_eq!(costs(&client, &ui), (Some(cost), None));
}
