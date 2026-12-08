//! The browser's downloads, which a page may set off at any time.
//!
//! The browser denies downloads, which cancels those still coming, except
//! while a call holds them ([`Taking`]) or one of a call's is still coming.
//! One task for the connection watches them ([`Downloading::watch`]) and
//! cancels, which removes what of it was saved, each download that:
//! - begins while no call holds them;
//! - is past a call's first [`Downloads::MAX`];
//! - is over [`Downloads::MAX_BYTES`], by the size the site declared or by what
//!   has come;
//! - is still coming [`Downloads::LONGEST`] after it began, which bounds one
//!   that goes on after its call.
//!
//! A small download may be done before its cancel reaches the browser, as
//! over a slow connection. Its file is then a stray, which the next call to
//! end removes, and past [`Downloading::MAX_STRAYS`] of them the browser
//! denies downloads until then.
//!
//! The browser saves each in the Downloads folder named by its id, which no
//! other file has, as a name the site gave would write over a file of that
//! name. The call that waited for one done then names it as the site did,
//! numbered if a file has that name ([`Taking::finish`]).

use std::{future, iter, mem};

use tokio::sync::watch;

use super::*;
use crate::browser::cdp::{RawEvent, browser::DownloadBehavior};

/// The browser's downloads, as one task watches them.
#[derive(Clone)]
pub(super) struct Downloading(Arc<Shared>);

/// A call's hold on the downloads: while it lives, the browser saves those
/// that begin, as the call's, [`Downloads::MAX`] at most.
pub(super) struct Taking {
    shared: Arc<Shared>,
    changed: watch::Receiver<()>,
}

struct Shared {
    /// The Downloads folder, which the browser saves into.
    folder: String,
    watched: Mutex<Watched>,
    /// Ticks as a download of a call begins or ends, and as a call lets go.
    changed: watch::Sender<()>,
    /// Whether the browser was told to save downloads, rather than deny
    /// them. Held while it is told, so that two tellings don't cross.
    allowed: AsyncMutex<bool>,
}

#[derive(Default)]
struct Watched {
    /// The downloads of the call that holds them, by id, if one does.
    call: Option<CallDownloads>,
    /// When each download still coming began, by id.
    coming: HashMap<String, Instant>,
    /// The downloads canceled, by id, until the browser says they ended.
    canceling: HashSet<String>,
    /// The files of downloads done before their cancel reached the browser.
    strays: Vec<String>,
}

#[derive(Default)]
struct CallDownloads {
    kept: Vec<(String, Download)>,
    refused: usize,
}

impl Downloading {
    /// How long a download's address may take to begin its download.
    const BEGIN: Duration = Duration::from_secs(2);
    /// The most strays before the browser denies downloads.
    const MAX_STRAYS: usize = 20;
    /// The most names tried for a download done, its site's then numbered.
    const MAX_NAMES: usize = 20;
    /// The most bytes of a site's name for a file kept, so that a name
    /// numbered stays within a file name's 255.
    const MAX_NAME_BYTES: usize = 200;
    /// Gives the file `$1` the first of the names after it that no file in
    /// its folder has, and prints its new path. A link fails where a file
    /// is, so that none is written over.
    const RENAME: &str = r#"
        from=$1
        shift
        for name; do
            ln -T -- "$from" "${from%/*}/$name" 2>/dev/null || continue
            rm -f -- "$from"
            printf '%s\n' "${from%/*}/$name"
            exit 0
        done
        exit 1
    "#;

    /// Watches the downloads of the browser at `cdp`, which it saves into
    /// `folder`, until the connection ends. The browser denies them until a
    /// call holds them.
    pub(super) async fn watch(
        cdp: &Arc<Cdp>,
        folder: String,
    ) -> Result<Self, CdpError> {
        let shared = Arc::new(Shared {
            folder,
            watched: Mutex::default(),
            changed: watch::channel(()).0,
            // Chromium saves by default, and Brave asks where.
            allowed: AsyncMutex::new(true),
        });
        let events = cdp.events();
        shared.settle(cdp).await?;
        tokio::spawn(Self::run(events, Arc::downgrade(cdp), shared.clone()));
        Ok(Self(shared))
    }

    /// Has the browser save downloads that begin, as the calling call's,
    /// until the hold it answers goes.
    pub(super) async fn take(&self, cdp: &Cdp) -> Result<Taking, DriverError> {
        self.0.watched.lock().unwrap().call = Some(CallDownloads::default());
        let taking = Taking {
            shared: self.0.clone(),
            changed: self.0.changed.subscribe(),
        };
        self.0.settle(cdp).await.map_err(helpers::failed)?;
        Ok(taking)
    }

    /// Cancels each download that may not come, as the events say, and
    /// tells the browser whether to save downloads as that changes.
    async fn run(mut events: Events, cdp: Weak<Cdp>, shared: Arc<Shared>) {
        let mut changed = shared.changed.subscribe();
        loop {
            let first = shared
                .watched
                .lock()
                .unwrap()
                .coming
                .values()
                .min()
                .copied();
            let late = async {
                match first {
                    Some(began) =>
                        time::sleep_until(began + Downloads::LONGEST).await,
                    None => future::pending().await,
                }
            };
            let cancel = tokio::select! {
                event = events.next() => match event {
                    Some(event) => Vec::from_iter(shared.see(&event)),
                    None => return,
                },
                () = late => shared.late(),
                // As a call lets go of the downloads, among other changes.
                _ = changed.changed() => Vec::new(),
            };

            let Some(cdp) = cdp.upgrade() else {
                return;
            };
            for guid in cancel {
                let cancel = browser::CancelDownload { guid };
                let _ = cdp.call(None, &cancel).await;
            }
            let _ = shared.settle(&cdp).await;
        }
    }

    /// Removes the files at `paths`.
    async fn remove(computer: &dyn Computer, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let argv = ["rm", "-f", "--"].map(str::to_owned).into_iter();
        let exec = Exec {
            argv: argv.chain(paths).collect(),
            timeout: Some(Duration::from_secs(10)),
            ..Exec::default()
        };
        if let Ok(removing) = computer.exec(exec).await {
            removing.output().await;
        }
    }

    /// The names to try for a file the site named `name`, in turn: its
    /// last part, without control characters or leading dots, then the
    /// same numbered before its extension, as `report (1).pdf`.
    fn names(name: &str) -> Vec<String> {
        let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
        let name = name.chars().filter(|c| !c.is_control());
        let name = name.collect::<String>();
        let mut name = name.trim().trim_start_matches('.').trim_start();
        if let Some((end, _)) = name
            .char_indices()
            .find(|(at, c)| at + c.len_utf8() > Self::MAX_NAME_BYTES)
        {
            name = &name[..end];
        }
        if name.is_empty() {
            name = "download";
        }
        let (stem, extension) = match name.rfind('.') {
            Some(dot) if dot > 0 => name.split_at(dot),
            _ => (name, ""),
        };
        let numbered = (1..Self::MAX_NAMES)
            .map(|number| format!("{stem} ({number}){extension}"));
        iter::once(name.to_owned()).chain(numbered).collect()
    }
}

impl Shared {
    /// Tells the browser to save downloads or to deny them, as
    /// [`Watched::allows`] says, if it was told otherwise.
    async fn settle(&self, cdp: &Cdp) -> Result<(), CdpError> {
        let mut allowed = self.allowed.lock().await;
        let allows = self.watched.lock().unwrap().allows();
        if allows == *allowed {
            return Ok(());
        }
        let folder = self.folder.clone();
        let (behavior, download_path) = match allows {
            true => (DownloadBehavior::AllowAndName, Some(folder)),
            false => (DownloadBehavior::Deny, None),
        };
        let set = browser::SetDownloadBehavior {
            behavior,
            download_path,
            events_enabled: true,
        };
        cdp.call(None, &set).await?;
        *allowed = allows;
        Ok(())
    }

    /// Takes in `event`, if it is of a download. Answers the download to
    /// cancel, if one.
    fn see(&self, event: &RawEvent) -> Option<String> {
        if let Some(begins) = event.parse::<browser::DownloadWillBegin>(None) {
            return self.begin(begins);
        }
        let progress = event.parse::<browser::DownloadProgress>(None)?;
        self.progress(progress)
    }

    /// Lets the download that begins come, as the holding call's, unless
    /// none holds them or it has had its [`Downloads::MAX`]. Answers it if
    /// not, to cancel.
    fn begin(&self, begins: browser::DownloadWillBegin) -> Option<String> {
        let mut watched = self.watched.lock().unwrap();
        let guid = begins.guid;
        match &mut watched.call {
            Some(call) if call.kept.len() < Downloads::MAX => {
                let download = Download {
                    name: begins.suggested_filename,
                    path: format!("{}/{guid}", self.folder),
                    saved: Saved::Coming,
                };
                call.kept.push((guid.clone(), download));
            }
            Some(call) => {
                call.refused += 1;
                return watched.cancel(guid);
            }
            None => return watched.cancel(guid),
        }
        watched.coming.insert(guid, Instant::now());
        self.changed.send_replace(());
        None
    }

    /// Notes how far a download got. Answers it, to cancel, if it is over
    /// [`Downloads::MAX_BYTES`], or one not let come, such as one begun
    /// before this connection.
    fn progress(&self, progress: browser::DownloadProgress) -> Option<String> {
        let mut watched = self.watched.lock().unwrap();
        let guid = progress.guid;
        let ended = progress.state != "inProgress";
        if watched.canceling.contains(&guid) {
            if progress.state == "completed" {
                let path = progress.file_path;
                let path =
                    path.unwrap_or_else(|| format!("{}/{guid}", self.folder));
                watched.strays.push(path);
            }
            if ended {
                watched.canceling.remove(&guid);
            }
            return None;
        }
        if !watched.coming.contains_key(&guid) {
            return if ended { None } else { watched.cancel(guid) };
        }

        let bytes = progress.total_bytes.max(progress.received_bytes);
        let saved = match progress.state.as_str() {
            "completed" => Saved::Done {
                bytes: progress.received_bytes as u64,
            },
            "canceled" => Saved::Canceled,
            _ if bytes > Downloads::MAX_BYTES as f64 => Saved::TooLarge,
            _ => return None,
        };
        watched.coming.remove(&guid);
        let call = watched.call.as_mut().into_iter();
        let mut kept = call.flat_map(|call| &mut call.kept);
        if let Some((_, download)) = kept.find(|(kept, _)| *kept == guid) {
            download.saved = saved;
            if let Some(path) = progress.file_path {
                download.path = path;
            }
        }
        self.changed.send_replace(());
        match saved {
            Saved::TooLarge => watched.cancel(guid),
            _ => None,
        }
    }

    /// Forgets the downloads still coming [`Downloads::LONGEST`] after
    /// they began, and answers them, to cancel.
    fn late(&self) -> Vec<String> {
        let mut watched = self.watched.lock().unwrap();
        let now = Instant::now();
        let late = watched
            .coming
            .extract_if(|_, began| now >= *began + Downloads::LONGEST);
        let late = late.map(|(guid, _)| guid).collect::<Vec<_>>();
        watched.canceling.extend(late.iter().cloned());
        late
    }
}

impl Watched {
    /// Whether the browser may save downloads: while a call holds them or
    /// one of a call's is still coming, unless the strays are too many.
    fn allows(&self) -> bool {
        let wanted = self.call.is_some() || !self.coming.is_empty();
        wanted && self.strays.len() < Downloading::MAX_STRAYS
    }

    /// Notes the download of id `guid` as canceled, and answers it, to
    /// cancel.
    fn cancel(&mut self, guid: String) -> Option<String> {
        self.canceling.insert(guid.clone());
        Some(guid)
    }
}

impl Taking {
    /// Whether a download of the call has begun.
    pub(super) fn begun(&self) -> bool {
        let watched = self.shared.watched.lock().unwrap();
        watched
            .call
            .as_ref()
            .is_some_and(|call| !call.kept.is_empty())
    }

    /// Whether each download of the call is done or canceled.
    pub(super) fn done(&self) -> bool {
        let watched = self.shared.watched.lock().unwrap();
        let mut kept = watched.call.iter().flat_map(|call| &call.kept);
        kept.all(|(_, download)| download.saved != Saved::Coming)
    }

    /// Waits for a download of the call to begin or end.
    pub(super) async fn changed(&mut self) {
        // Its sender lives as long as `self.shared`.
        let _ = self.changed.changed().await;
    }

    /// Waits for the download an address set off to begin and be done, as
    /// after `browser_open` went to it, until `give_up` at most.
    pub(super) async fn wait(&mut self, give_up: Instant) {
        let begin = Instant::now() + Downloading::BEGIN;
        loop {
            let begun = self.begun();
            if begun && self.done() {
                return;
            }
            let deadline = if begun { give_up } else { begin.min(give_up) };
            if time::timeout_at(deadline, self.changed()).await.is_err() {
                return;
            }
        }
    }

    /// Ends the hold, removes the strays, and answers the call's
    /// downloads. Each done is named as its site named it, or that name
    /// numbered, where no file is; it keeps the browser's name if none of
    /// them is free.
    pub(super) async fn finish(self, computer: &dyn Computer) -> Downloads {
        let (call, strays) = {
            let mut watched = self.shared.watched.lock().unwrap();
            (watched.call.take(), mem::take(&mut watched.strays))
        };
        Downloading::remove(computer, strays).await;
        let call = call.unwrap_or_default();
        let mut kept = Vec::new();
        for (_, mut download) in call.kept {
            if let Saved::Done { .. } = download.saved {
                let names = Downloading::names(&download.name);
                let mut args = vec![download.path.as_str()];
                args.extend(names.iter().map(String::as_str));
                let renamed =
                    helpers::path(computer, Downloading::RENAME, &args).await;
                if let Some(renamed) = renamed {
                    download.path = renamed;
                }
            }
            kept.push(download);
        }
        Downloads {
            kept,
            refused: call.refused,
        }
    }
}

impl Drop for Taking {
    fn drop(&mut self) {
        self.shared.watched.lock().unwrap().call = None;
        self.shared.changed.send_replace(());
    }
}
