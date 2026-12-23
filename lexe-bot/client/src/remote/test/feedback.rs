//! Feedback: sealed on the device to the environment's feedback key, and
//! sent to lexe.bot with what it holds said in the clear.

use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

use super::*;
use crate::feedback;

/// A screenshot of 2 by 2 gray pixels.
fn screenshot() -> Vec<u8> {
    let mut data = Vec::new();
    PngEncoder::new(&mut data)
        .write_image(&[90; 16], 2, 2, ExtendedColorType::Rgba8)
        .unwrap();
    data
}

/// The account offers feedback in each environment, as each has a key to
/// seal it to.
#[tokio::test(start_paused = true)]
async fn feedback_is_offered_where_it_can_be_sent() {
    let (_, _, watch) = signed_up().await;
    let Some(SessionView::Ready { account }) = &watch.session else {
        panic!("Signed up");
    };
    assert!(account.sends_feedback);

    let sends = |environment| {
        let (client, _) = client_with(Config {
            environment,
            ..config()
        });
        client.inner().read(|state| state.sends_feedback)
    };
    assert!(sends(Environment::Staging));
    assert!(sends(Environment::Prod));
}

/// A feedback goes sealed, with its counts in the query, and with the
/// chat in view if asked.
#[tokio::test(start_paused = true)]
async fn a_feedback_is_sealed_and_sent() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) =
        an_answered_chat(&client, &platform, &mut watch, home).await;

    let text = "The tide table says three.";
    let pictures = vec![screenshot()];
    let chat = Some(chat.to_string());
    let sent = client.send_feedback(text.to_owned(), pictures, chat).await;
    assert_eq!(sent, Ok(()));
    let sent = client
        .send_feedback(text.to_owned(), Vec::new(), None)
        .await;
    assert_eq!(sent, Ok(()));

    let servers = platform.servers();
    let queries = servers.feedback.iter().map(|(query, _)| query.as_str());
    let queries = queries.collect::<Vec<_>>();
    assert_eq!(queries, ["pictures=1&chat=true", "pictures=0&chat=false"]);
    for (_, sealed) in &servers.feedback {
        assert!(!sealed.windows(text.len()).any(|w| w == text.as_bytes()));
    }
}

/// lexe.bot's refusal past the day's feedback reaches the caller in its
/// words; its refusal of one too large says what to leave out; a server
/// from before feedback, and any other failure, say to try again; and a
/// locked device sends none.
#[tokio::test(start_paused = true)]
async fn a_refused_feedback_says_why() {
    let (client, platform, _watch) = signed_up().await;
    let send = || client.send_feedback("Hi".to_owned(), Vec::new(), None);

    let words = "You have sent a lot of feedback today. Try again tomorrow.";
    let (status, error) = refused(429, BotErrorKind::RateLimited, words);
    platform.servers().refuse_on = Some(("/v1/feedback", status, error));
    assert_eq!(
        send().await,
        Err(ErrorView::new(ErrorKind::RateLimited, words))
    );

    // Too large, it says what to leave out.
    let (status, error) = refused(413, BotErrorKind::TooLong, "Too long");
    platform.servers().refuse_on = Some(("/v1/feedback", status, error));
    let sent = client
        .send_feedback("Hi".to_owned(), vec![screenshot()], None)
        .await;
    let msg = "This is too large to send. Remove some screenshots.";
    assert_eq!(sent, Err(ErrorView::new(ErrorKind::TooLarge, msg)));

    let (status, error) = refused(404, BotErrorKind::NotFound, "Not found");
    platform.servers().refuse_on = Some(("/v1/feedback", status, error));
    assert_eq!(send().await, Err(feedback::not_sent()));

    let (locked, _) = super::client();
    let sent = locked
        .send_feedback("Hi".to_owned(), Vec::new(), None)
        .await;
    assert_eq!(sent, Err(ErrorView::locked()));
    assert!(platform.servers().feedback.is_empty());
}
