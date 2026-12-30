//! Publish an approved copy of a file, then deliver its secret reader link
//! to a device. Both services must be present for the model to have the tool.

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
    ids::{BlobHash, ChatId, NodeId},
    log::{Gate, Mode},
    share::{self, Document, Metadata, ShareId, ShareKey, ShareLink},
    text,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::{Crng, SysRng};
use lexe_sha256::sha256;
use serde::Deserialize;
use serde_json::{Value, json};

const NAME: &str = "share_document";
const WARNING: &str = "Anyone with the link can read the shared copy.";
const SHARED: &str = "The copy was shared and the person has the link.";
const NOT_SHARED: &str = "The copy was not shared.";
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

/// Storage scoped to the originating home. Reservations bind an operation
/// to its ciphertext length and digest, allocate an independent reader ID
/// and expire if left unpublished. Exact retries reuse the receipt. Changed
/// inputs or revoked operations must fail.
#[async_trait]
pub(crate) trait ShareStore: Send + Sync {
    async fn reserve(
        &self,
        operation: NodeId,
        len: usize,
        hash: BlobHash,
    ) -> Result<ShareId, NotPublished>;

    /// Stage this operation's bytes. They must stay unreadable to the public.
    async fn upload(
        &self,
        operation: NodeId,
        sealed: &[u8],
    ) -> Result<(), NotPublished>;

    /// Atomically publish the staged copy after rechecking its reservation.
    /// Return success only once the link is live.
    async fn publish(&self, operation: NodeId) -> Result<(), PublishError>;
}

/// The operation has left no public copy.
pub(crate) struct NotPublished;

#[cfg_attr(not(test), allow(dead_code))] // TODO(ai): Remove when the store is wired.
pub(crate) enum PublishError {
    NotPublished,
    /// The reply was ambiguous even after checking the operation receipt.
    Unknown,
}

/// Sends the link privately to the authorized device for this chat. Success
/// means the device received it. A delivery must never write a tool result.
#[async_trait]
pub(crate) trait ShareDelivery: Send + Sync {
    async fn deliver(
        &self,
        chat: ChatId,
        link: ShareLink,
    ) -> Result<(), DeliveryFailed>;
}

pub(crate) struct DeliveryFailed;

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
        let dotted = path.components().any(|c| c == Component::ParentDir);
        let misleads = input
            .path
            .chars()
            .any(|c| c.is_control() || text::misleads(c));
        if !anchored || dotted || misleads || path.file_name().is_none() {
            return Err(failed(INVALID_PATH));
        }
        Ok(input)
    }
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
        let computer = cx.computer().await.map_err(|_| failed(UNREADABLE))?;
        let link = publish_file(
            computer,
            Path::new(input.path),
            &*self.store,
            &mut SysRng::new(),
        )
        .await?;
        self.delivery.deliver(chat, link).await.map_err(|_| {
            failed("The copy was shared, but the link could not be delivered.")
        })?;
        Ok(SHARED.to_owned())
    }
}

/// Share a file the caller has approval to publish. The computer applies the
/// same file fence it applies to the agent's own reads.
pub(crate) async fn publish_file(
    computer: &dyn Computer,
    path: &Path,
    store: &dyn ShareStore,
    rng: &mut impl Crng,
) -> Result<ShareLink, ToolError> {
    let doc = read_file(computer, path).await?;
    let key = ShareKey::from_rng(rng);
    let sealed = share::seal(rng, &key, &doc)
        .map_err(|_| too_large(doc.data.len() as u64))?;
    let operation = NodeId::from_rng(rng);
    let hash = BlobHash::from_array(sha256::digest(&sealed).to_array());
    let id = store
        .reserve(operation, sealed.len(), hash)
        .await
        .map_err(|_| failed(NOT_SHARED))?;
    store
        .upload(operation, &sealed)
        .await
        .map_err(|_| failed(NOT_SHARED))?;
    store.publish(operation).await.map_err(|err| match err {
        PublishError::NotPublished => failed(NOT_SHARED),
        PublishError::Unknown =>
            failed("Could not confirm whether the copy was shared."),
    })?;
    Ok(ShareLink { id, key })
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
