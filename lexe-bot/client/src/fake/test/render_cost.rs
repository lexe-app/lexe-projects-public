//! What each update costs the core as the render-cost scenes play, by the
//! wall clock between the updates of the open chat's blocks, the fake's
//! waits skipped. They measure, so they are ignored; run them by hand, in
//! release: `cargo test --release -p lexe-bot-client --features fake --lib
//! render_cost -- --ignored --nocapture --test-threads 1`.

use std::time::{Duration as Wall, Instant};

use super::*;
use crate::{files::FileState, view::OutputPart};

/// Sends `text` to `chat`, or to a new chat.
fn send(client: &Client, chat: Option<String>, text: &str) {
    client.dispatch(Intent::Send {
        chat,
        text: text.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
}

/// Whether `blocks` hold a finished reply whose text holds `end`.
fn ended(blocks: &[Block], end: &str) -> bool {
    blocks
        .iter()
        .any(|block| finished_with(&block.content, end))
}

/// The client of a fake whose cloud home is awake, with a chat open that
/// `render-cost:control` began: its id and home.
async fn chat_open() -> (Client, String, String) {
    let client = client(Scenario::ConnectionsNone);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    client.dispatch(Intent::Focus { chat: None });
    send(&client, None, "render-cost:control");
    ui.until("control", |m| {
        has(m, |b| finished_with(b, "End of control:"))
    })
    .await;
    let chat = ui.mirror.chat.clone().expect("Open");
    (client, chat.id, chat.home)
}

/// The wall time between the updates of the open chat's blocks, from `act`
/// until one carries a finished reply that holds `end`, each with what
/// `seen` sees of its blocks.
async fn time_blocks<T>(
    client: &Client,
    act: impl FnOnce(),
    end: &str,
    seen: impl Fn(&[Block]) -> T,
) -> Vec<(Wall, T)> {
    let mut updates = client.subscribe();
    // Its first views, all at once.
    let waker = task::Waker::noop();
    let mut cx = task::Context::from_waker(waker);
    while let task::Poll::Ready(Some(_)) = updates.poll_next_unpin(&mut cx) {}

    let mut timed = Vec::new();
    let mut last = Instant::now();
    act();
    loop {
        let next = timeout(Duration::from_secs(24 * 60 * 60), updates.next());
        let update = next.await.expect("An update").expect("The client lives");
        let Update::Blocks { blocks, .. } = update else {
            continue;
        };
        let now = Instant::now();
        timed.push((now - last, seen(&blocks)));
        last = now;
        if ended(&blocks, end) {
            return timed;
        }
    }
}

fn ms(wall: Wall) -> f64 {
    wall.as_secs_f64() * 1_000.0
}

/// The median, 90th percentile, most and sum of `walls`, in ms.
fn spread(walls: &[Wall]) -> String {
    let mut sorted = walls.to_vec();
    sorted.sort();
    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q) as usize];
    let sum = walls.iter().sum::<Wall>();
    format!(
        "n {} median {:.3} p90 {:.3} max {:.3} sum {:.1}",
        walls.len(),
        ms(at(0.5)),
        ms(at(0.9)),
        ms(at(1.0)),
        ms(sum)
    )
}

/// The bytes of the running call's output in `blocks`, if one is there.
fn output_bytes(blocks: &[Block]) -> Option<usize> {
    blocks.iter().find_map(|block| match &block.content {
        BlockContent::ToolCall {
            status: ToolStatus::Running,
            output,
            ..
        } => Some(
            output
                .iter()
                .map(|part| match part {
                    OutputPart::Text { text } => text.len(),
                    OutputPart::File { .. } => 0,
                })
                .sum(),
        ),
        _ => None,
    })
}

/// Whether `blocks` hold a reply being streamed.
fn streaming(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| {
        matches!(
            block.content,
            BlockContent::Assistant {
                streaming: true,
                ..
            }
        )
    })
}

/// A command's output, as each read of it arrives: the core's time for a
/// read, by how much output came before it.
#[tokio::test(start_paused = true)]
#[ignore = "Measures; run by hand in release"]
async fn core_cost_of_live_output() {
    for size in ["100k", "1m", "5m"] {
        let (client, chat, _) = chat_open().await;
        let name = format!("output-{size}");
        let timed = time_blocks(
            &client,
            || send(&client, Some(chat), &format!("render-cost:{name}")),
            &format!("End of {name}:"),
            output_bytes,
        )
        .await;
        let reads = timed
            .iter()
            .filter_map(|(wall, bytes)| Some((*wall, (*bytes)?)))
            .collect::<Vec<_>>();
        let walls = reads.iter().map(|(wall, _)| *wall).collect::<Vec<_>>();
        println!("{name}: reads: {}", spread(&walls));
        // By tenths of the output.
        for tenth in 1..=10 {
            let from = (tenth - 1) * reads.len() / 10;
            let to = tenth * reads.len() / 10;
            let Some(&(_, bytes)) = reads.get(to.saturating_sub(1)) else {
                continue;
            };
            let walls = reads[from..to]
                .iter()
                .map(|(wall, _)| *wall)
                .collect::<Vec<_>>();
            if walls.is_empty() {
                continue;
            }
            println!("  to {:>5} KB: {}", bytes / 1_000, spread(&walls));
        }
        let rest = timed.iter().filter(|(_, bytes)| bytes.is_none());
        let rest = rest.map(|(wall, _)| *wall).collect::<Vec<_>>();
        println!("  other updates: {}", spread(&rest));
    }
}

/// A chat of `n` messages: the core's time to read them, to open the chat
/// again, and for each piece of an answer streamed then, also with a file
/// of 2 MiB open.
#[tokio::test(start_paused = true)]
#[ignore = "Measures; run by hand in release"]
async fn core_cost_of_a_long_chat() {
    for n in [0, 200, 1_000, 5_000] {
        let (client, chat, home) = chat_open().await;
        let name = format!("chat-{n}");
        let timed = time_blocks(
            &client,
            || {
                send(
                    &client,
                    Some(chat.clone()),
                    &format!("render-cost:{name}"),
                )
            },
            &format!("End of {name}:"),
            |blocks| blocks.len(),
        )
        .await;
        let most = timed
            .iter()
            .map(|(wall, _)| *wall)
            .max()
            .unwrap_or_default();
        let blocks = timed.iter().map(|(_, n)| *n).max().unwrap_or_default();
        println!("{name}: read, {blocks} blocks: most {:.1} ms", ms(most));

        // Opened again, a few times.
        let mut opens = Vec::new();
        for _ in 0..5 {
            client.dispatch(Intent::OpenChat { chat: None });
            let start = Instant::now();
            client.dispatch(Intent::OpenChat {
                chat: Some(chat.clone()),
            });
            opens.push(start.elapsed());
        }
        println!("  opened: {}", spread(&opens));

        let answer = "render-cost:answer-1k:streamed";
        let pieces = |client: &Client| {
            let client = client.clone();
            let chat = chat.clone();
            async move {
                let timed = time_blocks(
                    &client,
                    || send(&client, Some(chat), answer),
                    "End of answer-1k:",
                    streaming,
                )
                .await;
                let walls = timed.iter().filter(|(_, streaming)| *streaming);
                walls.map(|(wall, _)| *wall).collect::<Vec<_>>()
            }
        };
        println!("  pieces: {}", spread(&pieces(&client).await));

        // With a file of 2 MiB open on the chat's home.
        let mut ui = Ui::new(&client);
        send(&client, Some(chat.clone()), "render-cost:files");
        ui.until("files", |m| has(m, |b| finished_with(b, "End of files:")))
            .await;
        client.dispatch(Intent::ReadFile {
            home: home.clone(),
            path: "render-cost/lines.txt".to_owned(),
        });
        ui.until("the file", |m| {
            m.homes.iter().any(|h| {
                h.files.file.as_ref().is_some_and(|file| {
                    matches!(file.state, FileState::Text { .. })
                })
            })
        })
        .await;
        drop(ui);
        println!("  pieces, a file open: {}", spread(&pieces(&client).await));
    }
}

/// `n` chats: the core's time to read them, to unlock the account, and for
/// each piece of an answer streamed then.
#[tokio::test(start_paused = true)]
#[ignore = "Measures; run by hand in release"]
async fn core_cost_of_many_chats() {
    for n in [0, 500, 5_000] {
        let (client, chat, _) = chat_open().await;
        let name = format!("chats-{n}");
        let timed = time_blocks(
            &client,
            || {
                send(
                    &client,
                    Some(chat.clone()),
                    &format!("render-cost:{name}"),
                )
            },
            &format!("End of {name}:"),
            |_| (),
        )
        .await;
        let most = timed
            .iter()
            .map(|(wall, _)| *wall)
            .max()
            .unwrap_or_default();
        println!("{name}: read: most {:.1} ms", ms(most));

        let timed = time_blocks(
            &client,
            || {
                send(
                    &client,
                    Some(chat.clone()),
                    "render-cost:answer-1k:streamed",
                )
            },
            "End of answer-1k:",
            streaming,
        )
        .await;
        let walls = timed.iter().filter(|(_, streaming)| *streaming);
        let walls = walls.map(|(wall, _)| *wall).collect::<Vec<_>>();
        println!("  pieces: {}", spread(&walls));

        // Locked, then unlocked: the account read from the whole log.
        let mut ui = Ui::new(&client);
        client.dispatch(Intent::Lock);
        ui.until("locked", |m| {
            matches!(m.session, Some(SessionView::Locked { .. }))
        })
        .await;
        let start = Instant::now();
        client.dispatch(Intent::Unlock {
            password: Secret::new("password"),
        });
        ui.until("unlocked", ready).await;
        println!("  unlocked in {:.1} ms", ms(start.elapsed()));
    }
}
