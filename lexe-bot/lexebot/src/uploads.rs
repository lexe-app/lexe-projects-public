//! The files a user attaches, put on the home's computer at
//! [`uploads::path`], where the model reads them. Each is fetched from the
//! backend as a sealed blob, opened with the log key, and written there,
//! unless a file of its size is there already, as when a turn runs again.

use std::{ffi::OsStr, path::Path};

use lexe_bot_agent::{
    computer::{Computer, ComputerError, EntryKind},
    uploads,
};
use lexe_bot_core::{log::BlobRef, seal::OpenError};
use reqwest::StatusCode;

use crate::{backend::BackendError, home::Home};

/// Puts each of `attachments` at its path on the home's computer; or says
/// why one couldn't be, in the user's words, naming it.
pub async fn place(home: &Home, attachments: &[BlobRef]) -> Result<(), String> {
    for attachment in attachments {
        place_one(home, attachment).await.map_err(|why| {
            let name = uploads::name(attachment.name.as_deref());
            format!("Couldn't put {name} on the computer: {why}")
        })?;
    }
    Ok(())
}

/// Puts `attachment` at its path, unless a file of its size is there; or
/// says why it couldn't.
async fn place_one(home: &Home, attachment: &BlobRef) -> Result<(), String> {
    let path = uploads::path(attachment);
    let path = Path::new(&path);
    let computer = &*home.computer;
    computer.ready().await.map_err(helpers::unwritten)?;
    if helpers::placed(computer, path, attachment.size).await {
        return Ok(());
    }
    let hash = &attachment.hash;
    let sealed = home.backend.blob(hash, attachment.size).await;
    let sealed = sealed.map_err(helpers::unfetched)?;
    let data = home.log.open_blob(hash, &sealed);
    let data = data.map_err(helpers::unopened)?;
    computer
        .write(path, &data)
        .await
        .map_err(helpers::unwritten)
}

mod helpers {
    use super::*;

    /// Whether a file of `size` bytes is at `path`.
    pub(super) async fn placed(
        computer: &dyn Computer,
        path: &Path,
        size: u64,
    ) -> bool {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        let Ok(entries) = computer.list(dir).await else {
            return false;
        };
        entries.iter().any(|entry| {
            entry.kind == EntryKind::File
                && entry.size == size
                && OsStr::new(&entry.name) == name
        })
    }

    /// Why the blob couldn't be fetched, after `error`.
    pub(super) fn unfetched(error: BackendError) -> String {
        match &error {
            BackendError::Api {
                status: StatusCode::NOT_FOUND,
                ..
            } => "it isn't on the server, as its upload didn't finish or the \
                  account was reset since it was sent"
                .to_owned(),
            BackendError::Api {
                status: StatusCode::TOO_MANY_REQUESTS,
                ..
            } => "the account has read as much as it may for now. Try again \
                  later"
                .to_owned(),
            _ => format!("it couldn't be fetched from the server: {error}"),
        }
    }

    /// Why the blob, as fetched, doesn't open, after `error`.
    pub(super) fn unopened(error: OpenError) -> String {
        match error {
            OpenError::WrongHash =>
                "what the server sent doesn't match its hash".to_owned(),
            _ => format!("it doesn't open with the account's key: {error}"),
        }
    }

    /// Why the computer didn't take the file, after `error`.
    pub(super) fn unwritten(error: ComputerError) -> String {
        match error {
            ComputerError::Unavailable =>
                "the computer is unavailable".to_owned(),
            _ => format!("the computer refused to write it: {error}"),
        }
    }
}
