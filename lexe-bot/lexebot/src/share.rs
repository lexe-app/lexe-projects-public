//! Publish an approved copy and deliver its link in the sealed account log.

use std::{
    path::{Component, Path},
    sync::Arc,
};

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::{self, Computer, EntryKind},
    tools::{Bound, Tool, ToolContext, ToolError},
};
use lexe_bot_core::{
    ids::{BlobHash, ChatId, HomeId, NodeId, WriterId},
    log::{Body, Gate, Mode, Outcome, Payload, RecordRef, StopShare},
    share::{
        self, Document, Metadata, ShareCall, ShareId, ShareKey, ShareLink,
        ShareRecord,
    },
    text,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::{Crng, SysRng};
use lexe_sha256::sha256;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    home::Home,
    hub::{ClientId, Hub},
    log::{AppendError, HomeLog},
    plan::Answers,
};

const NAME: &str = "share_document";
const WARNING: &str = "Anyone with the link can read the shared copy.";
const SHARED: &str = "The copy was shared and the person has the link.";
const NOT_SHARED: &str = "The copy was not shared.";
const UNCONFIRMED: &str = "Could not confirm whether the copy was shared.";
const UNREADABLE: &str = "The copy was not shared. The file could not be read.";
const INVALID_PATH: &str = "Give one file's absolute or ~/ path, without \
    parent traversal or hidden control characters.";

pub(crate) fn tool(
    store: Option<Arc<dyn ShareStore>>,
    delivery: Option<Arc<dyn ShareDelivery>>,
) -> Option<Arc<dyn Tool>> {
    Some(Arc::new(ShareDocument {
        store: store?,
        delivery: delivery?,
    }))
}

/// Storage scoped to the originating home. A reservation binds a fresh
/// reader ID to the operation, epoch, revision, ciphertext length and digest.
/// Only exact retries may reuse it. Stale or revoked operations cannot write.
#[async_trait]
pub(crate) trait ShareStore: Send + Sync {
    async fn reserve(
        &self,
        operation: Operation,
        len: usize,
        hash: BlobHash,
    ) -> Result<ShareId, NotPublished>;

    /// Stage this operation's bytes. They must stay unreadable to the public.
    async fn upload(
        &self,
        operation: Operation,
        sealed: &[u8],
    ) -> Result<(), NotPublished>;

    /// Atomically publish the staged copy after rechecking its reservation.
    /// Return the committed publication time once the link is live.
    async fn publish(&self, operation: Operation) -> Result<u64, PublishError>;

    /// Resolve an ambiguous publication by its operation. Success attests to
    /// that reservation's live copy and returns its original publication time.
    /// A definite failure fences delayed publication of the same operation.
    async fn reconcile(
        &self,
        operation: Operation,
    ) -> Result<u64, PublishError>;

    /// End this copy and fence any late writes. An already stopped copy
    /// of this home and revision counts as success.
    async fn revoke(
        &self,
        id: &ShareId,
        revision: Revision,
    ) -> Result<(), RevokeFailed>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Operation {
    pub id: NodeId,
    pub revision: Revision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Revision {
    pub epoch: u32,
    pub number: u64,
}

/// A reservation or upload failed. Neither step makes a copy public.
pub(crate) struct NotPublished;

#[cfg_attr(not(test), allow(dead_code))] // TODO(ai): Remove when the store is wired.
pub(crate) enum PublishError {
    /// This operation has no public copy and cannot publish later.
    NotPublished,
    /// The operation might have reached the store.
    Unknown,
}

pub(crate) struct RevokeFailed;

/// Delivers a link by confirming its sealed record in the account log.
#[async_trait]
pub(crate) trait ShareDelivery: Send + Sync {
    fn can_deliver(&self) -> bool;

    fn epoch(&self) -> u32;

    fn approved_call(&self, chat: ChatId) -> Option<ShareCall>;

    async fn deliver(
        &self,
        published: Published,
        source: Option<ShareCall>,
    ) -> Result<(), DeliveryFailed>;
}

pub(crate) enum DeliveryFailed {
    Refused,
    Unconfirmed,
}

pub(crate) struct LogDelivery {
    pub home: HomeId,
    pub hub: Arc<Hub>,
    pub log: Arc<HomeLog>,
    pub receiver: Option<ClientId>,
}

#[async_trait]
impl ShareDelivery for LogDelivery {
    fn can_deliver(&self) -> bool {
        self.hub.has_share_receiver(self.receiver)
            && self.log.is_checked()
            && self.log.halted().is_none()
            && self.log.unavailable().is_none()
    }

    fn epoch(&self) -> u32 {
        self.log.epoch()
    }

    fn approved_call(&self, chat: ChatId) -> Option<ShareCall> {
        self.log.read(|model| {
            let shown = model.chat(&chat)?;
            if shown.home != self.home {
                return None;
            }
            let approval = &model.node(&shown.head?)?.node;
            let Payload::Approval {
                call, allow: true, ..
            } = &approval.payload
            else {
                return None;
            };
            let tool = &model.node(call)?.node;
            match &tool.payload {
                Payload::ToolCall { name, .. }
                    if name == NAME && tool.chat == chat =>
                    Some(ShareCall { chat, call: *call }),
                _ => None,
            }
        })
    }

    async fn deliver(
        &self,
        published: Published,
        source: Option<ShareCall>,
    ) -> Result<(), DeliveryFailed> {
        let Published {
            link,
            file_name,
            at,
            revision,
        } = published;
        let share = ShareRecord {
            home: self.home,
            id: link.id,
            key: link.key,
            file_name,
            published_at: at,
            revision: revision.number,
            source,
        };
        match self.log.append(vec![Body::Share(share)]).await {
            Ok(_) => Ok(()),
            Err(AppendError::TooLong(_) | AppendError::Rejected(_)) =>
                Err(DeliveryFailed::Refused),
            Err(_) => Err(DeliveryFailed::Unconfirmed),
        }
    }
}

/// Revokes only the current copy on its creator, then records the stop.
pub(crate) async fn stop(
    home: &Home,
    re: RecordRef,
    intent: Option<StopShare>,
) -> Option<Answers> {
    let creator = home.id();
    let refuse = |why| Some(Answers::refused([re], why));
    let Some(StopShare { id, revision }) = intent else {
        return refuse(home.too_old());
    };
    if re.writer == WriterId::from(creator) {
        return refuse("Ask to stop sharing from a signed-in device.");
    }

    let (live, stopped) = home.log.read(|model| {
        let live = model.share(&id).is_some_and(|share| {
            (share.home, share.revision) == (creator, revision)
        });
        (live, model.share_stopped(&id, creator, revision))
    });
    let ack = Body::Ack {
        re,
        outcome: Outcome::Done,
        cut: false,
    };
    if stopped {
        return Some(Answers::done(re, vec![ack]));
    }
    if !live {
        return refuse("This copy or revision was not shared by this home.");
    }
    let Some(store) = &home.share_store else {
        return refuse(
            "This home cannot stop sharing now. The link may still be live.",
        );
    };
    let stamp = Revision {
        epoch: home.log.epoch(),
        number: revision,
    };
    store.revoke(&id, stamp).await.ok()?;
    let stopped = Body::ShareStopped {
        home: creator,
        id,
        revision,
    };
    Some(Answers::done(re, vec![stopped, ack]))
}

#[derive(Debug)]
pub(crate) struct Published {
    pub link: ShareLink,
    file_name: String,
    at: u64,
    revision: Revision,
}

struct ShareDocument {
    store: Arc<dyn ShareStore>,
    delivery: Arc<dyn ShareDelivery>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input<'a> {
    path: &'a str,
}

impl<'a> Input<'a> {
    fn read(input: &'a Value) -> Result<Self, ToolError> {
        let input =
            Self::deserialize(input).map_err(|_| failed(INVALID_PATH))?;
        let path = Path::new(input.path);
        let anchored = path.is_absolute() || computer::in_home(path).is_some();
        if !anchored || !valid_path(input.path) {
            return Err(failed(INVALID_PATH));
        }
        Ok(input)
    }
}

pub(crate) fn valid_path(path: &str) -> bool {
    let named = Path::new(path);
    named.file_name().is_some()
        && !named.components().any(|c| c == Component::ParentDir)
        && !path.chars().any(|c| c.is_control() || text::misleads(c))
}

#[async_trait]
impl Tool for ShareDocument {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "Share a copy of one file on this computer with anyone who has the \
         link. The user must approve every share and receives the link privately."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "The file's absolute or ~/ path."
                }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        Some(Gate::Approval)
    }

    fn needs_computer(&self) -> bool {
        true
    }

    // Let a started publication finish and deliver its result if a turn stops.
    fn cancellable(&self) -> bool {
        false
    }

    async fn bind(
        &self,
        input: &Value,
        _: &dyn Computer,
        _: Option<NodeId>,
        _: Option<&str>,
    ) -> Result<Bound, ToolError> {
        let input = Input::read(input)?;
        let path = input.path;
        let name = Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| failed(INVALID_PATH))?;
        Ok(Bound {
            value: json!(path),
            preview: Some(format!(
                "Share this file\n{WARNING}\nFile {name:?}\nPath {path:?}",
            )),
        })
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input = Input::read(&input)?;
        if cx.bound().and_then(Value::as_str) != Some(input.path) {
            return Err(failed("The copy needs the user's approval."));
        }
        let chat = cx.chat_id().ok_or_else(|| failed(NOT_SHARED))?;
        let source = self
            .delivery
            .approved_call(chat)
            .ok_or_else(|| failed(NOT_SHARED))?;
        let computer = cx.computer().await.map_err(|_| failed(UNREADABLE))?;
        share_file(
            computer,
            Path::new(input.path),
            &*self.store,
            &*self.delivery,
            Some(source),
            &mut SysRng::new(),
        )
        .await?;
        Ok(SHARED.to_owned())
    }
}

pub(crate) async fn share_file(
    computer: &dyn Computer,
    path: &Path,
    store: &dyn ShareStore,
    delivery: &dyn ShareDelivery,
    source: Option<ShareCall>,
    rng: &mut impl Crng,
) -> Result<ShareId, ToolError> {
    if !delivery.can_deliver() {
        return Err(failed(NOT_SHARED));
    }
    let published =
        publish_file(computer, path, store, delivery.epoch(), rng, || {
            delivery.can_deliver()
        })
        .await?;
    let id = published.link.id.clone();
    let revision = published.revision;
    match delivery.deliver(published, source).await {
        Ok(()) => Ok(id),
        Err(DeliveryFailed::Refused)
            if store.revoke(&id, revision).await.is_ok() =>
            Err(failed(NOT_SHARED)),
        Err(_) => Err(failed(UNCONFIRMED)),
    }
}

/// Share a file the caller has approval to publish. The computer applies the
/// same file fence it applies to the agent's own reads.
pub(crate) async fn publish_file(
    computer: &dyn Computer,
    path: &Path,
    store: &dyn ShareStore,
    epoch: u32,
    rng: &mut impl Crng,
    can_deliver: impl FnOnce() -> bool + Send,
) -> Result<Published, ToolError> {
    let doc = read_file(computer, path).await?;
    let key = ShareKey::from_rng(rng);
    let sealed = share::seal(rng, &key, &doc)
        .map_err(|_| too_large(doc.data.len() as u64))?;
    let revision = Revision {
        epoch,
        number: ShareRecord::FIRST_REVISION,
    };
    let operation = Operation {
        id: NodeId::from_rng(rng),
        revision,
    };
    let hash = BlobHash::from_array(sha256::digest(&sealed).to_array());
    let id = store
        .reserve(operation, sealed.len(), hash)
        .await
        .map_err(|_| failed(NOT_SHARED))?;
    store
        .upload(operation, &sealed)
        .await
        .map_err(|_| failed(NOT_SHARED))?;
    if !can_deliver() {
        return Err(failed(NOT_SHARED));
    }
    let published = match store.publish(operation).await {
        Err(PublishError::Unknown) => store.reconcile(operation).await,
        outcome => outcome,
    };
    let at = published.map_err(|err| match err {
        PublishError::NotPublished => failed(NOT_SHARED),
        PublishError::Unknown => failed(UNCONFIRMED),
    })?;
    Ok(Published {
        link: ShareLink { id, key },
        file_name: doc.metadata.file_name,
        at,
        revision,
    })
}

async fn read_file(
    computer: &dyn Computer,
    path: &Path,
) -> Result<Document, ToolError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| failed(INVALID_PATH))?;
    let metadata = Metadata {
        file_name: name.to_owned(),
        title: name.to_owned(),
        media_type: media_type(path).to_owned(),
    };

    let stat = computer.stat(path).await.map_err(|_| failed(UNREADABLE))?;
    if stat.kind != EntryKind::File {
        return Err(failed(UNREADABLE));
    }
    let limit = metadata
        .max_data_len()
        .ok_or_else(|| too_large(stat.size))? as u64;
    if stat.size > limit {
        return Err(too_large(stat.size));
    }

    let read = computer
        .read(path, Some(0..stat.size + 1))
        .await
        .map_err(|_| failed(UNREADABLE))?;
    if read.size > limit {
        return Err(too_large(read.size));
    }
    let after = computer.stat(path).await.map_err(|_| failed(UNREADABLE))?;
    if after.size > limit {
        return Err(too_large(after.size));
    }
    if read.size != stat.size
        || read.data.len() as u64 != stat.size
        || after != stat
    {
        return Err(failed(
            "The copy was not shared. The file changed while it was read.",
        ));
    }
    Ok(Document {
        metadata,
        data: read.data,
    })
}

fn media_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "avif" => "image/avif",
        "csv" => "text/csv",
        "gif" => "image/gif",
        "htm" | "html" => "text/html",
        "jpeg" | "jpg" => "image/jpeg",
        "json" => "application/json",
        "md" | "markdown" => "text/markdown",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "txt" => "text/plain",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

fn too_large(size: u64) -> ToolError {
    ToolError::Failed(format!(
        "The copy was not shared. The file is too large ({size} bytes)."
    ))
}

fn failed(message: &str) -> ToolError {
    ToolError::Failed(message.to_owned())
}
