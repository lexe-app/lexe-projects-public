//! The files attached to messages: sealed and uploaded as blobs, refused
//! when too large or past the account's storage, and downloaded again.

use lexe_bot_core::seal::MAX_BLOB_DATA_LEN;

use super::*;
use crate::{
    keys::Keys,
    view::{AttachmentView, ErrorKind},
};

/// The keys of the account `client` has unlocked.
fn keys(client: &Client) -> Arc<Keys> {
    let keys = client.inner().read(|state| {
        state.session.account().map(|account| account.keys.clone())
    });
    keys.expect("An unlocked account")
}

/// An attached file is sealed under the log key and uploaded: the server
/// holds a blob named by its hash that opens to the file. Its download
/// opens what the upload sealed. A file without a type is untyped bytes.
#[tokio::test(start_paused = true)]
async fn uploads_and_downloads() {
    let (client, platform, _watch) = signed_up().await;
    let data = b"Notes for the weekly report".to_vec();
    let attached = client
        .attach(
            "notes.txt".to_owned(),
            "text/plain".to_owned(),
            data.clone(),
        )
        .await
        .unwrap();
    assert_eq!(
        attached,
        AttachmentView {
            hash: attached.hash.clone(),
            name: Some("notes.txt".to_owned()),
            media_type: "text/plain".to_owned(),
            size: data.len() as u64,
        },
    );

    let hash = attached.hash.parse::<BlobHash>().unwrap();
    let sealed = platform
        .servers()
        .blobs
        .iter()
        .find_map(|((_, of), blob)| (*of == hash).then(|| blob.clone()))
        .expect("The server has it");
    assert_ne!(sealed, data);
    let opened = keys(&client).log.open_blob(&hash, &sealed).unwrap();
    assert_eq!(opened, data);
    assert_eq!(client.download(attached.hash).await.unwrap(), data);

    let untyped = client
        .attach("blob".to_owned(), String::new(), vec![1, 2, 3])
        .await
        .unwrap();
    assert_eq!(untyped.media_type, "application/octet-stream");
}

/// A file over the limit fails at once, by name, and asks nothing of the
/// server; one past the account's storage fails as the server says, and
/// offers the plan to an account without one.
#[tokio::test(start_paused = true)]
async fn refuses_too_large_and_a_full_storage() {
    let (client, platform, mut watch) = signed_up().await;
    let requests = platform.servers().requests;
    let too_large = client
        .attach(
            "report.zip".to_owned(),
            "application/zip".to_owned(),
            vec![0; MAX_BLOB_DATA_LEN + 1],
        )
        .await
        .unwrap_err();
    assert_eq!(
        too_large,
        ErrorView::new(ErrorKind::TooLarge, "report.zip is over 33 MB."),
    );
    assert_eq!(platform.servers().requests, requests);

    platform.servers().blob_quota = Some(1024);
    watch.until("the credit", |w| w.credits.is_some()).await;
    assert!(watch.credits.as_ref().unwrap().plan.is_none());
    let full = client
        .attach("big.bin".to_owned(), String::new(), vec![0; 2048])
        .await
        .unwrap_err();
    let words = "This account has no room for more files. Start the plan \
                 for more room, or remove this file.";
    assert_eq!(full, ErrorView::new(ErrorKind::StorageFull, words));
    assert!(platform.servers().blobs.is_empty());
}

/// A file attached while signed out, or downloaded, fails at once.
#[tokio::test(start_paused = true)]
async fn refuses_without_an_unlocked_account() {
    let (client, _platform) = client();
    let locked = ErrorView::new(
        ErrorKind::Other,
        "The account is locked or signed out.",
    );
    let attached = client
        .attach("notes.txt".to_owned(), String::new(), vec![1])
        .await;
    assert_eq!(attached.unwrap_err(), locked);
    let hash = BlobHash::from_array([1; 32]).to_string();
    assert_eq!(client.download(hash).await.unwrap_err(), locked);
}
