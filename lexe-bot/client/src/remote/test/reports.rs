//! Reports of replies: what the device holds of a reply, and the user's
//! note, sent to lexe.bot.

use super::*;

/// A report sends the reply's text, its model and the note. Only a reply
/// is reported.
#[tokio::test(start_paused = true)]
async fn a_report_sends_the_reply() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (_, user, reply) =
        an_answered_chat(&client, &platform, &mut watch, home).await;

    let note = "Wrong tide".to_owned();
    let sent = client.report_reply(reply.to_string(), note.clone()).await;
    assert_eq!(sent, Ok(()));
    let report = ReportRequest {
        model: ModelId::from("glm-5.3"),
        reply: "Re: Hi".to_owned(),
        note,
    };
    assert_eq!(platform.servers().reports, [report]);

    let sent = client.report_reply(user.to_string(), String::new()).await;
    assert_eq!(
        sent,
        Err(ErrorView::new(ErrorKind::Other, "That isn't a reply"))
    );
    assert_eq!(platform.servers().reports.len(), 1);
}

/// Of a reply over the limit, a report sends the most whole characters
/// within it. The reply's reasoning, which shows apart, isn't sent.
#[tokio::test(start_paused = true)]
async fn a_long_reply_is_cut() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, reply) =
        an_answered_chat(&client, &platform, &mut watch, home).await;

    // "é" takes 2 bytes, across the limit.
    let kept = "a".repeat(ReportRequest::MAX_REPLY_LEN - 1);
    let node = Node {
        id: NodeId::from_rng(&mut SysRng::new()),
        chat,
        parent: Some(reply),
        at: 0,
        re: None,
        payload: Payload::Assistant {
            text: format!("{kept}é, and more"),
            reasoning: Some("Thoughts".to_owned()),
            model: ModelId::from("kimi-k3"),
            usage: None,
        },
        harness: None,
    };
    let long = node.id.to_string();
    let writer = Writer::of(&client);
    writer.write(&mut platform.servers(), home.into(), Body::Node(node));
    let shown = |w: &Watch| w.last_reply() == Some(long.as_str());
    watch.until("the long reply", shown).await;

    let sent = client.report_reply(long.clone(), String::new()).await;
    assert_eq!(sent, Ok(()));
    let report = ReportRequest {
        model: ModelId::from("kimi-k3"),
        reply: kept,
        note: String::new(),
    };
    assert_eq!(platform.servers().reports, [report]);
}

/// lexe.bot's refusal reaches the caller in its words, as past the day's
/// reports; and a locked device sends none.
#[tokio::test(start_paused = true)]
async fn a_refused_report_says_why() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (_, _, reply) =
        an_answered_chat(&client, &platform, &mut watch, home).await;

    let words = "You have sent many reports today. Try again tomorrow.";
    let (status, error) = refused(429, BotErrorKind::RateLimited, words);
    platform.servers().refuse_on = Some(("/v1/report", status, error));
    let sent = client.report_reply(reply.to_string(), String::new()).await;
    assert_eq!(sent, Err(ErrorView::new(ErrorKind::RateLimited, words)));

    let (locked, _) = super::client();
    let sent = locked.report_reply(reply.to_string(), String::new()).await;
    assert_eq!(sent, Err(ErrorView::locked()));
    assert!(platform.servers().reports.is_empty());
}
