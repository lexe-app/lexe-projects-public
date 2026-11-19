//! A home's files: what this device asks goes in the home's session, once
//! open, and fails if the home never answers.

use lexe_bot_core::session::FilesOutcome;

use super::*;
use crate::files::{FileState, FolderState};

/// What `home`'s folder and file show.
fn shown(w: &Watch, home: HomeId) -> (Option<FolderState>, Option<FileState>) {
    let shown = w.homes.iter().find(|h| h.id == home.to_string());
    let files = shown.map(|home| home.files.clone()).unwrap_or_default();
    let folder = files.folder.map(|folder| folder.state);
    (folder, files.file.map(|file| file.state))
}

/// Waits until `received` holds a `list_files`; returns its request.
async fn listing_asked(received: &Mutex<Vec<ToHome>>) -> u64 {
    for _ in 0..500 {
        let asked = received.lock().unwrap().iter().find_map(|m| match m {
            ToHome::ListFiles { request, .. } => Some(*request),
            _ => None,
        });
        if let Some(request) = asked {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("No listing asked");
}

/// A folder asked of a home out of reach goes once its session opens, and
/// wakes nothing. An answer to another request changes nothing. A file the
/// home never answers for fails, as from a home too old to know the
/// request.
#[tokio::test]
async fn asks_once_open_and_fails_unanswered() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let home = cloud.to_string();
    let wakes = platform.servers().wakes;
    let path = "notes".to_owned();
    client.dispatch(Intent::ListFiles {
        home: home.clone(),
        path,
    });
    let loading = |w: &Watch| shown(w, cloud).0 == Some(FolderState::Loading);
    watch.until("loading", loading).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(platform.servers().wakes, wakes);

    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    let request = listing_asked(&received).await;
    let listed = FilesOutcome::Listed {
        path: "notes".to_owned(),
        entries: Vec::new(),
        more: false,
    };
    let stale = FilesOutcome::Failed {
        why: "Not this request's".to_owned(),
    };
    sends.lock().unwrap().extend([
        ToClient::Files {
            request: request + 1,
            outcome: stale,
        },
        ToClient::Files {
            request,
            outcome: listed,
        },
    ]);
    let empty = Some(FolderState::Listed {
        entries: Vec::new(),
        more: false,
    });
    watch.until("listed", |w| shown(w, cloud).0 == empty).await;

    let path = "notes/a.md".to_owned();
    client.dispatch(Intent::ReadFile { home, path });
    let why = "This computer didn't answer. Its lexebot may be too old to \
               show files."
        .to_owned();
    let failed = Some(FileState::Failed { why });
    watch
        .until("unanswered", |w| shown(w, cloud).1 == failed)
        .await;
}
