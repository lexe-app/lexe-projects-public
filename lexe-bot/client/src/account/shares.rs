//! Shared copies and publication from this device.

use std::{cmp::Reverse, collections::BTreeSet};

use lexe_bot_core::{
    ids::{AccountNumber, ChatId, HomeId, NodeId},
    log::{Request, StopShare},
    session::{ShareOutcome, ToHome},
    share::{ShareId, ShareRecord},
};
use lexe_crypto::rng::SysRng;
use secrecy::ExposeSecret;

use super::{AccountState, helpers};
use crate::{
    client::Effect,
    intent::Secret,
    view::{ErrorKind, ErrorView, FileShareView, ShareSourceView, ShareView},
};

pub(super) struct FileShare {
    path: String,
    state: FileShareState,
}

enum FileShareState {
    Waiting(NodeId),
    Published(ShareId),
    Failed(String),
}

const UNCONFIRMED: &str =
    "Couldn't confirm the share. Check Shared links before trying again.";
const STOP_OFFLINE_NOTICE: &str = "This link stays live until the computer \
    that shared it is back and stops sharing.";

impl AccountState {
    pub(crate) fn share_views(&self) -> Vec<ShareView> {
        if self.first_sync {
            return Vec::new();
        }
        let stopping = self
            .pending_share_stops()
            .map(|(home, stop)| (home, &stop.id, stop.revision))
            .collect::<BTreeSet<_>>();
        let mut copies = self.model.shares().collect::<Vec<_>>();
        copies.sort_by_key(|copy| (Reverse(copy.published_at), &copy.id));
        copies
            .into_iter()
            .map(|copy| {
                let stopping =
                    stopping.contains(&(copy.home, &copy.id, copy.revision));
                let offline =
                    !self.heard(&copy.home) || self.halted(&copy.home);
                let stop_notice =
                    offline.then(|| STOP_OFFLINE_NOTICE.to_owned());
                let source = copy.source.map(|source| ShareSourceView {
                    chat: source.chat.to_string(),
                    call: source.call.to_string(),
                });
                ShareView {
                    id: Secret::new(copy.id.as_str()),
                    home: copy.home.to_string(),
                    link: Secret::new(copy.link().to_url().expose_secret()),
                    file_name: copy.file_name.clone(),
                    published_at: copy.published_at,
                    revision: copy.revision,
                    source,
                    snapshot_chat: self
                        .snapshot_sources
                        .get(&copy.id)
                        .map(ToString::to_string),
                    stopping,
                    stop_notice,
                }
            })
            .collect()
    }

    fn pending_share_stops(
        &self,
    ) -> impl Iterator<Item = (HomeId, &StopShare)> {
        self.unanswered().filter_map(|asked| match asked.request {
            Request::StopShare {
                intent: Some(intent),
            } if asked.re.writer == self.device.writer
                && asked.chat.is_none() =>
                Some((asked.home, intent)),
            _ => None,
        })
    }

    pub(crate) fn stop_share(
        &self,
        id: &Secret,
        revision: u64,
    ) -> Result<(HomeId, Request), ErrorView> {
        let unavailable = || {
            ErrorView::new(ErrorKind::Other, "This shared link has changed.")
        };
        let id = id.expose().parse().map_err(|_| unavailable())?;
        let copy = self
            .model
            .share(&id)
            .filter(|copy| copy.revision == revision)
            .ok_or_else(unavailable)?;
        let home = self.known_home(&copy.home.to_string())?;
        let stopping = self.pending_share_stops().any(|(target, stop)| {
            target == home && stop.id == id && stop.revision == revision
        });
        if stopping {
            return Err(ErrorView::new(
                ErrorKind::Other,
                "This link is already stopping.",
            ));
        }
        let intent = Some(StopShare { id, revision });
        Ok((home, Request::StopShare { intent }))
    }

    pub(super) fn can_share_files(&self, home: &HomeId) -> bool {
        self.heard(home)
            && !self.halted(home)
            && self.shares_files.contains(home)
    }

    pub(super) fn can_share_snapshots(&self, home: &HomeId) -> bool {
        self.heard(home)
            && !self.halted(home)
            && self.shares_snapshots.contains(home)
    }

    pub(crate) fn review_snapshot(
        &mut self,
        chat: &str,
        through: &str,
        account: AccountNumber,
        email: Option<&str>,
    ) -> Result<(), ErrorView> {
        let chat = self.held_chat(chat)?;
        self.refuse_unpaired(&chat.home)?;
        if self.open != Some(chat.id) || !self.can_share_snapshots(&chat.home) {
            return Err(ErrorView::new(
                ErrorKind::Other,
                "Snapshot sharing is unavailable in this chat.",
            ));
        }
        let through = helpers::parse_id(through)?;
        let review = self
            .snapshot(chat.id, chat.home, through, account, email)
            .ok_or_else(|| {
                ErrorView::new(
                    ErrorKind::Other,
                    "This message is no longer available to share.",
                )
            })?;
        self.snapshot_review = Some(review);
        Ok(())
    }

    pub(crate) fn select_snapshot_message(
        &mut self,
        review: &str,
        message: &str,
        included: bool,
    ) {
        if let Some(draft) = &mut self.snapshot_review
            && review.parse::<NodeId>().ok() == Some(draft.id)
        {
            draft.select(message, included);
        }
    }

    pub(crate) fn share_snapshot(&mut self, review: &str) -> Option<Effect> {
        let id = review.parse().ok()?;
        let draft = self
            .snapshot_review
            .as_ref()
            .filter(|draft| draft.id == id)?;
        let (chat, home) = (draft.chat, draft.home);
        let available = self.open == Some(chat)
            && self.model.chat(&chat).is_some()
            && self.can_share_snapshots(&home)
            && self.refuse_unpaired(&home).is_ok();
        let draft = self.snapshot_review.as_mut()?;
        let document = draft.start()?;
        if !available {
            draft.finish(Err(
                "Snapshot sharing is unavailable in this chat.".to_owned()
            ));
            return None;
        }
        Some(Effect::PublishSnapshot {
            chat,
            home,
            review: id,
            document,
        })
    }

    pub(crate) fn snapshot_finished(
        &mut self,
        review: NodeId,
        result: Result<ShareId, String>,
    ) {
        if let Some(draft) = &mut self.snapshot_review
            && draft.id == review
        {
            draft.finish(result);
        }
    }

    pub(crate) fn close_snapshot(&mut self, review: &str) {
        if self.snapshot_review.as_ref().is_some_and(|draft| {
            review.parse::<NodeId>().ok() == Some(draft.id)
        }) {
            self.snapshot_review = None;
        }
    }

    pub(crate) fn close_chat_snapshot(&mut self, chat: ChatId) {
        if self
            .snapshot_review
            .as_ref()
            .is_some_and(|draft| draft.chat == chat)
        {
            self.snapshot_review = None;
        }
    }

    pub(crate) fn share_file(
        &mut self,
        home: HomeId,
        path: String,
    ) -> Result<Effect, ErrorView> {
        self.refuse_unpaired(&home)?;
        if !self.can_share_files(&home) {
            return Err(ErrorView::new(
                ErrorKind::Other,
                "File sharing is unavailable on this home.",
            ));
        }
        if matches!(
            self.file_share_view(&home),
            Some(FileShareView::Sharing { .. })
        ) {
            return Err(ErrorView::new(
                ErrorKind::Other,
                "A file share is already under way.",
            ));
        }
        let request = NodeId::from_rng(&mut SysRng::new());
        self.file_shares.insert(
            home,
            FileShare {
                path: path.clone(),
                state: FileShareState::Waiting(request),
            },
        );
        let message = ToHome::ShareFile { request, path };
        Ok(Effect::Session { home, message })
    }

    pub(crate) fn file_share_waiting(
        &self,
        home: HomeId,
        request: NodeId,
    ) -> bool {
        self.file_shares
            .get(&home)
            .is_some_and(|share| share.waiting_for(request))
    }

    pub(crate) fn file_share_finished(
        &mut self,
        home: HomeId,
        request: NodeId,
        outcome: ShareOutcome,
    ) {
        if let Some(share) = self.file_shares.get_mut(&home)
            && share.waiting_for(request)
        {
            share.state = match outcome {
                ShareOutcome::Done { id } => FileShareState::Published(id),
                ShareOutcome::Failed { why } => FileShareState::Failed(why),
                ShareOutcome::Unknown =>
                    FileShareState::Failed(UNCONFIRMED.to_owned()),
            };
        }
    }

    pub(super) fn file_shares_session_ended(&mut self, home: HomeId) {
        self.shares_files.remove(&home);
        if let Some(share) = self.file_shares.get_mut(&home)
            && matches!(share.state, FileShareState::Waiting(_))
        {
            share.state = FileShareState::Failed(UNCONFIRMED.to_owned());
        }
    }

    pub(super) fn file_share_view(
        &self,
        home: &HomeId,
    ) -> Option<FileShareView> {
        let share = self.file_shares.get(home)?;
        let path = share.path.clone();
        let view = match &share.state {
            FileShareState::Published(id)
                if self
                    .model
                    .share(id)
                    .is_some_and(|copy| copy.home == *home) =>
                FileShareView::Shared {
                    path,
                    id: Secret::new(id.as_str()),
                },
            FileShareState::Published(id)
                if self.model.share_stopped(
                    id,
                    *home,
                    ShareRecord::FIRST_REVISION,
                ) =>
                FileShareView::Failed {
                    path,
                    why: "This link has been stopped.".to_owned(),
                },
            FileShareState::Waiting(_) | FileShareState::Published(_) =>
                FileShareView::Sharing { path },
            FileShareState::Failed(why) => FileShareView::Failed {
                path,
                why: why.clone(),
            },
        };
        Some(view)
    }
}

impl FileShare {
    fn waiting_for(&self, request: NodeId) -> bool {
        match self.state {
            FileShareState::Waiting(waiting) => waiting == request,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use lexe_bot_core::{log::Body, share::ShareKey};

    use super::*;
    use crate::{
        blocks::test::{Log, asks, home, keys, other_device},
        view::{ComputerView, HomeState, SyncState},
    };

    fn copy() -> ShareRecord {
        ShareRecord {
            home: home(),
            id: "a228a7768efa4aa18966ea119e7c4f76".parse().unwrap(),
            key: ShareKey::from_rng(&mut SysRng::new()),
            file_name: "notes.md".to_owned(),
            published_at: 1,
            revision: ShareRecord::FIRST_REVISION,
            source: None,
        }
    }

    #[test]
    fn a_stop_is_pending_in_the_outbox_and_on_replay_until_revoked() {
        let mut log = Log::new();
        log.state.set_sync(SyncState::Live);
        let copy = copy();
        let id = copy.id.clone();
        let revision = copy.revision;
        log.write(home().into(), Body::Share(copy));

        let view = log.state.share_views().pop().unwrap();
        assert!(!view.stopping);
        assert_eq!(view.stop_notice.as_deref(), Some(STOP_OFFLINE_NOTICE));
        let (_, stop) = log.state.stop_share(&view.id, revision).unwrap();
        let body = asks(None, stop);
        log.write(other_device(), body.clone());
        assert!(!log.state.share_views()[0].stopping);

        let record = log.state.write(2, body, &keys()).unwrap();
        let view = log.state.share_views().pop().unwrap();
        assert!(view.stopping);
        assert_eq!(view.stop_notice.as_deref(), Some(STOP_OFFLINE_NOTICE));
        assert!(log.state.stop_share(&view.id, revision).is_err());
        log.append(record);

        let mut reloaded = log.reload();
        reloaded.set_sync(SyncState::Live);
        assert!(reloaded.share_views()[0].stopping);
        log.write(
            home().into(),
            Body::ShareStopped {
                home: home(),
                id,
                revision,
            },
        );
        assert!(log.state.share_views().is_empty());
    }

    #[test]
    fn a_reachable_home_has_no_stop_notice() {
        let mut log = Log::new();
        log.state.set_sync(SyncState::Live);
        let home = home();
        log.state.home_states.insert(
            home,
            HomeState::Online {
                computer: ComputerView::Ready,
            },
        );
        log.write(home.into(), Body::Share(copy()));

        let view = log.state.share_views().pop().unwrap();
        assert!(!view.stopping);
        assert_eq!(view.stop_notice, None);

        let (_, stop) = log.state.stop_share(&view.id, view.revision).unwrap();
        log.state.write(2, asks(None, stop), &keys()).unwrap();
        let view = log.state.share_views().pop().unwrap();
        assert!(view.stopping);
        assert_eq!(view.stop_notice, None);
    }

    #[test]
    fn files_uses_the_replayed_record_and_does_not_retry_a_lost_session() {
        let mut log = Log::new();
        let home = home();
        log.state.home_states.insert(
            home,
            HomeState::Online {
                computer: ComputerView::Ready,
            },
        );
        log.state.shares_files.insert(home);
        let start = |state: &mut AccountState, path: &str| {
            let effect = state.share_file(home, path.to_owned()).unwrap();
            let Effect::Session {
                message: ToHome::ShareFile { request, .. },
                ..
            } = effect
            else {
                panic!("Expected a live Files request");
            };
            request
        };

        let request = start(&mut log.state, "first.md");
        log.state.file_shares_session_ended(home);
        assert!(!log.state.file_share_waiting(home, request));
        assert_eq!(
            log.state.file_share_view(&home),
            Some(FileShareView::Failed {
                path: "first.md".to_owned(),
                why: UNCONFIRMED.to_owned(),
            })
        );
        assert!(log.state.share_file(home, "notes.md".to_owned()).is_err());

        log.state.shares_files.insert(home);
        let next = start(&mut log.state, "notes.md");
        let copy = copy();
        let id = copy.id.clone();
        log.state.file_share_finished(
            home,
            request,
            ShareOutcome::Done { id: id.clone() },
        );
        assert!(log.state.file_share_waiting(home, next));
        log.state.file_share_finished(
            home,
            next,
            ShareOutcome::Done { id: id.clone() },
        );
        assert_eq!(
            log.state.file_share_view(&home),
            Some(FileShareView::Sharing {
                path: "notes.md".to_owned()
            })
        );
        log.write(home.into(), Body::Share(copy));
        assert_eq!(
            log.state.file_share_view(&home),
            Some(FileShareView::Shared {
                path: "notes.md".to_owned(),
                id: Secret::new(id.as_str()),
            })
        );
    }
}
