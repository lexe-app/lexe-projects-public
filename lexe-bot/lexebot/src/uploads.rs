//! The files a user attaches, put on the home's computer at
//! [`uploads::path`], where the model reads them. Each is fetched from the
//! backend as a sealed blob, opened with the log key, and written there,
//! unless a file of its size is there already, as when a turn runs again.
//! A purge that erases a file removes its folder ([`remove_erased`]).

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    path::Path,
    sync::Arc,
};

use lexe_bot_agent::{
    agent::images::{self, Restricted},
    computer::{Computer, ComputerError, EntryKind},
    uploads,
};
use lexe_bot_core::{
    ids::{BlobHash, ChatId, HomeId, NodeId},
    log::{BlobRef, Part, Payload, Request, model::Model},
    seal::OpenError,
};
use reqwest::StatusCode;

use crate::{
    backend::{BackendError, Backoff},
    home::Home,
    plan,
};

/// Prepares the applied history of this home's chat. The caller must
/// bound each ciphertext before buffering it in `sealed`.
///
/// Even when `is_checked` is true and `unavailable` returns `None`, a
/// device's mark can still be outstanding. The caller must verify that
/// the log accepted the turn's preparation records and caught up through
/// all outstanding marks before opening images and again before sending.
///
/// `authorized` runs under the log read lock. It must use the supplied
/// model without reentering the log and verify the original grant for
/// this route, model, image capability and ancestry through `head`,
/// including revocation since the grant.
///
/// Stop on `None`. Check [`Restricted::is_current`] after every further
/// wait and before each send, including retries.
// TODO(ai): Remove the allowance when restricted turns are wired in.
#[allow(dead_code)]
pub(crate) async fn restricted_images(
    home: &Home,
    chat: ChatId,
    head: NodeId,
    sees: bool,
    sealed: &BTreeMap<BlobHash, Vec<u8>>,
    authorized: impl Fn(&Model) -> bool,
) -> Option<Restricted<impl Fn() -> bool>> {
    let log = &home.log;
    let allowed = move |model: &Model| {
        !home.stopping()
            && log.is_checked()
            && log.halted().is_none()
            && log.unavailable().is_none()
            && model.missing().is_empty()
            && authorized(model)
    };
    let (seq, path, runs) = log.read(|model| {
        let owner = home.config.home;
        let selected = model.chat(&chat)?;
        if selected.home != owner
            || selected.head != Some(head)
            || model.home(&owner)?.retired
            || !allowed(model)
        {
            return None;
        }
        let path = model.path(&chat).into_iter().cloned().collect::<Vec<_>>();
        let runs = plan::runs(model, &path);
        Some((model.seq(), path, runs))
    })?;

    // Even a move away and back advances the log.
    let current =
        move || log.read(|model| model.seq() == seq && allowed(model));
    let open = |hash: &BlobHash, bytes: &[u8]| log.open_blob(hash, bytes);
    images::restricted(&path, head, &runs, sees, sealed, open, current).await
}

/// Puts each of `attachments` at its path on the home's computer; or says
/// why one couldn't be, in the user's words, naming it. A home without a
/// computer refuses the first.
pub async fn place(home: &Home, attachments: &[BlobRef]) -> Result<(), String> {
    if let Some(first) = attachments.first()
        && !home.place.has_computer()
    {
        let name = uploads::name(first.name.as_deref());
        return Err(format!(
            "Couldn't open {name}: without a computer, lexe.bot can't open \
             attachments. Send your message without it, or start the plan \
             to give your agent a computer."
        ));
    }
    for attachment in attachments {
        place_one(home, attachment).await.map_err(|why| {
            let name = uploads::name(attachment.name.as_deref());
            format!("Couldn't put {name} on the computer. {why}")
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

/// Removes the folder of each file that a purge erases ([`uploads::folder`],
/// which its hash alone names), as purges come, but a folder that a file
/// the model still refers to shares. It tries again the folders it held
/// back each time the log changes, and those of a pass that failed after a
/// wait. The device purges some seconds after the delete that stops a
/// chat's turn, so a file that the turn was still putting there rarely
/// lands after its folder is removed; one that does stays until the next
/// start. Runs once the log is checked, for as long as the home.
pub async fn remove_erased(home: Arc<Home>) {
    if home.log.checked().await.is_err() {
        return;
    }
    let mut changes = home.log.subscribe();
    let mut backoff = Backoff::new();
    // The files whose folders are still to remove, and whether the pass at
    // them failed.
    let mut owed = BTreeSet::new();
    let mut failed = false;
    loop {
        tokio::select! {
            erased = home.log.erased() => owed.extend(erased),
            () = backoff.wait(), if failed => (),
            Ok(()) = changes.changed(), if !failed && !owed.is_empty() => (),
            _ = home.log.ended() => return,
        }
        changes.mark_unchanged();
        match remove_folders(&home, &owed).await {
            Ok(held) => {
                owed = held;
                failed = false;
            }
            Err(error) => {
                tracing::warn!("Failed to remove erased files");
                tracing::debug!("Failed to remove erased files: {error}");
                failed = true;
            }
        }
    }
}

/// Removes the folders of `erased` that the computer has, but those that a
/// file the model still refers to shares, and returns the files of those.
async fn remove_folders(
    home: &Home,
    erased: &BTreeSet<BlobHash>,
) -> Result<BTreeSet<BlobHash>, ComputerError> {
    let computer = &*home.computer;
    computer.ready().await?;
    let placed = match computer.list(Path::new(uploads::DIR)).await {
        Ok(placed) => placed,
        Err(ComputerError::NotFound(_)) => return Ok(BTreeSet::new()),
        Err(error) => return Err(error),
    };
    let placed = placed
        .into_iter()
        .map(|entry| format!("{}/{}", uploads::DIR, entry.name))
        .collect::<BTreeSet<_>>();
    let referred = home
        .log
        .read(|model| helpers::referred(model, &home.config.home));
    let (held, unreferred) = erased
        .iter()
        .map(|hash| (*hash, uploads::folder(hash)))
        .filter(|(_, folder)| placed.contains(folder))
        .partition::<Vec<_>, _>(|(_, folder)| referred.contains(folder));
    let folders = unreferred.into_iter().map(|(_, folder)| folder);
    for folder in folders.collect::<BTreeSet<_>>() {
        match computer.remove(Path::new(&folder), true).await {
            Ok(()) | Err(ComputerError::NotFound(_)) => (),
            Err(error) => return Err(error),
        }
    }
    Ok(held.into_iter().map(|(hash, _)| hash).collect())
}

mod helpers {
    use super::*;

    /// The folders of the files that the model still refers to: in a node
    /// that a chat not deleted reaches, or in a request pending at `home`.
    pub(super) fn referred(model: &Model, home: &HomeId) -> BTreeSet<String> {
        // Each chat's nodes, its head, and their ancestors, whatever chat
        // they are of.
        let mut next = model
            .chats()
            .flat_map(|chat| chat.nodes.iter().chain(&chat.head))
            .copied()
            .collect::<Vec<_>>();
        let mut reached = BTreeSet::new();
        let mut files = Vec::new();
        while let Some(id) = next.pop() {
            let Some(entry) = model.node(&id) else {
                continue;
            };
            if !reached.insert(id) {
                continue;
            }
            next.extend(entry.node.parent);
            match &entry.node.payload {
                Payload::User { attachments, .. } => files.extend(attachments),
                Payload::ToolResult { output, .. } =>
                    files.extend(output.iter().filter_map(|part| match part {
                        Part::Blob { blob } => Some(blob),
                        _ => None,
                    })),
                _ => (),
            }
        }
        for pending in model.pending(home) {
            if let Request::NewChat { attachments, .. }
            | Request::Send { attachments, .. }
            | Request::Edit { attachments, .. } = &pending.request
            {
                files.extend(attachments);
            }
        }
        files
            .iter()
            .map(|file| uploads::folder(&file.hash))
            .collect()
    }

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
            } => "The file's upload didn't finish, or the account was reset \
                  after the file was sent, so lexe.bot's server doesn't have \
                  the file"
                .to_owned(),
            BackendError::Api {
                status: StatusCode::TOO_MANY_REQUESTS,
                ..
            } => "The account has reached its download limit for now. Try \
                  again later"
                .to_owned(),
            _ => format!(
                "The file couldn't be downloaded from lexe.bot's server. \
                 Error: {error}"
            ),
        }
    }

    /// Why the blob, as fetched, doesn't open, after `error`.
    pub(super) fn unopened(error: OpenError) -> String {
        match error {
            OpenError::WrongHash =>
                "The file that lexe.bot's server sent doesn't match the \
                 attached file"
                    .to_owned(),
            _ => format!(
                "The file doesn't open with your account's key. Error: {error}"
            ),
        }
    }

    /// Why the computer didn't take the file, after `error`.
    pub(super) fn unwritten(error: ComputerError) -> String {
        match error {
            ComputerError::Unavailable =>
                "The computer is unavailable".to_owned(),
            _ => format!(
                "The computer refused to save the file. Reason: {error}"
            ),
        }
    }
}
