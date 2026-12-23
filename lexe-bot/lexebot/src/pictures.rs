//! The pictures the agent shows the user, by `show_pictures` and with the
//! products of `show_products`: a [`Keeper`] fetches each as `read_page`
//! fetches a page ([`Fetcher`]), cleans it in this process, and keeps it as
//! a blob of the log, which the user's devices download and open. So a
//! device loads nothing from the site, and nothing of a file as fetched
//! reaches one: a picture is decoded and made anew, upright, at most
//! [`Cleaned::MAX_EDGE`] pixels on its longest edge and
//! [`Cleaned::MAX_BYTES`], a JPEG, or a PNG if it has transparency.
//!
//! What a site or the computer sends may be anything, so each step is
//! bounded: the fetch by [`MAX_FETCH`], the decode by the check that the
//! model's images pass ([`images::decode`]), and each step by a time. One
//! picture is cleaned at a time, so that the decodes' memory is bounded,
//! and what each freed goes back to the system after it.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use futures_util::{
    FutureExt,
    future::{self, BoxFuture, Shared},
};
use image::{
    DynamicImage, ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use lexe_bot_agent::{
    agent::images::{self, Decoded, Undecoded},
    computer::{Computer, ComputerError},
    tools::{Tool, ToolContext, ToolError, args},
};
use lexe_bot_core::{
    api::BotErrorKind,
    ids::BlobHash,
    log::{BlobRef, Gate, Mode},
    pictures::{NotShown, Pictures, Shown},
};
use lexe_sha256::sha256;
use reqwest::Url;
use serde_json::{Map, Value, json};
use tokio::{sync::Semaphore, time::Instant};

use crate::{
    backend::{Backend, BackendError},
    log::HomeLog,
    memory,
    web::{Fetch, Fetcher, Fetching, Unanswered},
};

#[cfg(test)]
pub(crate) mod test;

/// The most of a picture fetched, in bytes.
pub const MAX_FETCH: usize = 8 << 20;

/// `show_pictures`, which keeps its pictures with `keeper`.
pub fn tool(keeper: Arc<Keeper>) -> Arc<dyn Tool> {
    Arc::new(ShowPictures { keeper })
}

/// Shows the user pictures from the web.
pub(crate) struct ShowPictures {
    keeper: Arc<Keeper>,
}

/// Keeps pictures from the web as blobs of a log, for the tools that show
/// them, which share one, so that one picture is cleaned at a time.
pub struct Keeper {
    log: Arc<HomeLog>,
    backend: Arc<Backend>,
    fetcher: Fetcher,
    /// Held while a picture is cleaned, so that one is at a time: a decode
    /// may take over 100 MB.
    cleaning: Arc<Semaphore>,
    /// The pictures kept or being kept, newest last, by the SHA-256 of
    /// their files as fetched: sealing is randomized, so the same file
    /// kept again would be another blob. Locked only to look one up or to
    /// add one.
    memo: Mutex<VecDeque<(sha256::Hash, Keeping)>>,
}

/// The keeping of a picture, which each call showing its file awaits.
type Keeping = Shared<BoxFuture<'static, Result<Kept, Unshown>>>;

/// A picture kept as a blob.
#[derive(Copy, Clone, Debug)]
struct Kept {
    hash: BlobHash,
    format: Format,
    size: u64,
}

/// A picture cleaned: its file, made anew.
#[derive(Debug)]
pub(crate) struct Cleaned {
    pub data: Vec<u8>,
    pub format: Format,
}

/// The formats a picture is made in.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Format {
    Jpeg,
    /// For a picture with transparency, which JPEG can't hold.
    Png,
}

/// Why a picture isn't shown, in a few words for the model.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum Unshown {
    #[error("curl couldn't run on the computer: {0}")]
    NoCurl(String),
    #[error("the computer is unavailable")]
    Unavailable,
    #[error("it took longer than {} seconds", Keeper::FETCH_SECS)]
    FetchTimedOut,
    #[error("it couldn't be fetched: {0}")]
    Unfetched(String),
    #[error("{}", Unanswered::refused(*.0))]
    Refused(u16),
    #[error("it is over {} MiB", MAX_FETCH >> 20)]
    TooLarge,
    #[error("it isn't a JPEG, PNG, GIF or WebP picture")]
    NotImage,
    #[error("it is over {} megapixels", images::MAX_DECODE / 1_000_000)]
    TooManyPixels,
    #[error(
        "it takes over {} MB to decode, as a 16-bit picture over 16 \
         megapixels may",
        images::MAX_DECODE_BYTES / 1_000_000
    )]
    TooMuchMemory,
    #[error("it couldn't be decoded")]
    Damaged,
    #[error("it is over {} KiB even made smaller", Cleaned::MAX_BYTES >> 10)]
    TooDetailed,
    #[error("it took longer than {} seconds to prepare", Keeper::CLEAN_SECS)]
    CleanTimedOut,
    #[error("the account's storage is full")]
    StorageFull,
    #[error("it took longer than {} seconds to store", Keeper::UPLOAD_SECS)]
    UploadTimedOut,
    #[error("it couldn't be kept: {0}")]
    Unkept(String),
}

impl Keeper {
    /// How long a call's fetches may take in all, side by side.
    const FETCH_SECS: u64 = 20;
    /// How long a picture fetched may take to be cleaned, its wait for its
    /// turn included.
    const CLEAN_SECS: u64 = 10;
    /// How long a picture cleaned may take to be uploaded.
    const UPLOAD_SECS: u64 = 10;
    /// How many kept pictures it remembers.
    const MAX_KEPT: usize = 64;
    const ACCEPT: &str = "image/jpeg,image/png,image/webp,image/gif,\
                          image/*;q=0.8,*/*;q=0.5";

    /// A keeper of pictures that `fetcher` fetches, as blobs of `log`,
    /// uploaded to `backend`.
    pub fn new(
        log: Arc<HomeLog>,
        backend: Arc<Backend>,
        fetcher: Fetcher,
    ) -> Arc<Self> {
        Arc::new(Self {
            log,
            backend,
            fetcher,
            cleaning: Arc::new(Semaphore::new(1)),
            memo: Mutex::default(),
        })
    }

    /// Whether curl fetches on the computer, so that a call that shows a
    /// picture needs the computer and runs a program there.
    pub(crate) fn on_computer(&self) -> bool {
        self.fetcher.on_computer()
    }

    /// Shows `pictures`, each a place in its call, from 1, and an address,
    /// side by side: what the model reads of them, with a blob for each
    /// shown, in order. A keeper that fetches on the computer waits for
    /// `computer` first, and fails if the computer is unavailable to any
    /// fetch.
    pub(crate) async fn show_all<'a, 'c>(
        &self,
        computer: impl Future<Output = Result<&'c dyn Computer, ToolError>>,
        pictures: impl IntoIterator<Item = (usize, &'a str)>,
    ) -> Result<(Shown, Vec<BlobRef>), ToolError> {
        let fetching = &self.fetcher.ready(computer).await?;
        let deadline = Instant::now() + Duration::from_secs(Self::FETCH_SECS);
        let shown = pictures.into_iter().map(|(n, url)| async move {
            (n, self.show(fetching, url, n, deadline).await)
        });
        let shown = future::join_all(shown).await;
        if shown
            .iter()
            .any(|(_, shown)| *shown == Err(Unshown::Unavailable))
        {
            return Err(ComputerError::Unavailable.into());
        }

        let mut said = Shown::default();
        let mut blobs = Vec::new();
        for (n, shown) in shown {
            match shown {
                Ok(blob) => {
                    said.shown.push(n);
                    blobs.push(blob);
                }
                Err(why) => said.not_shown.push(NotShown {
                    picture: n,
                    why: why.to_string(),
                }),
            }
        }
        Ok((said, blobs))
    }

    /// Fetches the picture at `url`, its call's `n`th, by `deadline`, then
    /// cleans and keeps it: its blob.
    async fn show(
        &self,
        fetching: &Fetching<'_>,
        url: &str,
        n: usize,
        deadline: Instant,
    ) -> Result<BlobRef, Unshown> {
        let url =
            Url::parse(url).map_err(|e| Unshown::Unfetched(e.to_string()))?;
        let fetch = helpers::fetch(fetching, &url);
        let data = tokio::time::timeout_at(deadline, fetch)
            .await
            .unwrap_or(Err(Unshown::FetchTimedOut))?;
        let kept = self.keep(data).await?;
        Ok(kept.blob(n))
    }

    /// Cleans and keeps `data`, a picture as fetched, unless it is kept or
    /// being kept already.
    async fn keep(&self, data: Vec<u8>) -> Result<Kept, Unshown> {
        let fetched = sha256::digest(&data);
        let keeping = {
            let mut memo = self.memo.lock().unwrap();
            let at = memo.iter().position(|(seen, _)| *seen == fetched);
            let keeping = match at.and_then(|at| memo.remove(at)) {
                Some((_, keeping)) => keeping,
                None => self.keeping(data),
            };
            memo.push_back((fetched, keeping.clone()));
            if memo.len() > Self::MAX_KEPT {
                memo.pop_front();
            }
            keeping
        };

        let kept = keeping.clone().await;
        // One that couldn't be kept is tried again when next shown.
        if kept.is_err() {
            let mut memo = self.memo.lock().unwrap();
            memo.retain(|(_, other)| !other.ptr_eq(&keeping));
        }
        kept
    }

    /// `data`, a picture as fetched, cleaned in its turn, sealed and
    /// uploaded, each step within its bound.
    fn keeping(&self, data: Vec<u8>) -> Keeping {
        let log = self.log.clone();
        let backend = self.backend.clone();
        let cleaning = self.cleaning.clone();
        async move {
            let clean = helpers::clean(cleaning, data);
            let clean_bound = Duration::from_secs(Self::CLEAN_SECS);
            let cleaned = tokio::time::timeout(clean_bound, clean)
                .await
                .unwrap_or(Err(Unshown::CleanTimedOut))?;
            let sealed = log
                .seal_blob(&cleaned.data)
                .map_err(|e| Unshown::Unkept(e.to_string()))?;
            let upload = backend.put_blob(&sealed);
            let upload_bound = Duration::from_secs(Self::UPLOAD_SECS);
            tokio::time::timeout(upload_bound, upload)
                .await
                .map_err(|_| Unshown::UploadTimedOut)?
                .map_err(Unshown::unkept)?;
            Ok(Kept {
                hash: sealed.hash,
                format: cleaned.format,
                size: cleaned.data.len() as u64,
            })
        }
        .boxed()
        .shared()
    }
}

impl ShowPictures {
    const DESCRIPTION: &str = "Show the user pictures, by their http or \
        https addresses: 1 to 6, each with a caption that says what it is, \
        and a link to its page if it has one. The user sees, in a row, those \
        that could be fetched; you don't see them. The result says which \
        were shown, by their places from 1, and why any weren't.";
    const GUIDELINES: &[&str] = &[
        "Show pictures with show_pictures when seeing a thing helps the user \
         choose it or recognise it; products to compare go on show_products' \
         cards. Take a picture's address only from a page read in this chat \
         (read_page's `picture`), never from memory.",
        "You don't see the pictures you show, so say nothing of how one \
         looks beyond what its page says, and speak only of those the \
         result says were shown.",
    ];
}

#[async_trait]
impl Tool for ShowPictures {
    fn name(&self) -> &str {
        Pictures::TOOL
    }

    fn description(&self) -> &str {
        Self::DESCRIPTION
    }

    fn schema(&self) -> Value {
        let max_caption = Pictures::MAX_CAPTION_CHARS;
        json!({
            "type": "object",
            "properties": {
                "pictures": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": Pictures::MAX_PICTURES,
                    "items": {
                        "type": "object",
                        "properties": {
                            "url": {
                                "type": "string",
                                "format": "uri",
                                "description": "The picture's http or https \
                                                address, from a page read \
                                                in this chat.",
                            },
                            "caption": {
                                "type": "string",
                                "maxLength": max_caption,
                                "description": "What it shows, in a few \
                                                words.",
                            },
                            "link": {
                                "type": "string",
                                "format": "uri",
                                "description": "The http or https page it \
                                                is from, which a tap on it \
                                                opens.",
                            },
                        },
                        "required": ["url"],
                    },
                },
            },
            "required": ["pictures"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Show the user pictures from the web")
    }

    fn guidelines(&self) -> &[&str] {
        Self::GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn needs_computer(&self) -> bool {
        self.keeper.on_computer()
    }

    fn runs_programs(&self) -> bool {
        self.keeper.on_computer()
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let pictures = Pictures::from_value(input.clone()).map_err(|why| {
            ToolError::Failed(args::refusal(self, &input, why))
        })?;
        let pictures = pictures.0.iter().zip(1..);
        let pictures = pictures.map(|(picture, n)| (n, picture.url.as_str()));
        let (shown, blobs) =
            self.keeper.show_all(cx.computer(), pictures).await?;
        let said = serde_json::to_string(&shown).expect("Serializes");
        if blobs.is_empty() {
            return Err(ToolError::Failed(said));
        }
        for blob in blobs {
            cx.give(blob);
        }
        Ok(said)
    }
}

impl Kept {
    /// Its blob, as the call's `n`th picture.
    fn blob(&self, n: usize) -> BlobRef {
        let (extension, media_type) = match self.format {
            Format::Jpeg => ("jpg", "image/jpeg"),
            Format::Png => ("png", "image/png"),
        };
        BlobRef {
            hash: self.hash,
            name: Some(format!("picture-{n}.{extension}")),
            media_type: media_type.to_owned(),
            size: self.size,
            rest: Map::new(),
        }
    }
}

impl Cleaned {
    /// The most pixels on a picture's longest edge.
    pub const MAX_EDGE: u32 = 1024;
    /// The most bytes of a picture.
    pub const MAX_BYTES: usize = 512 << 10;
    /// The least pixels on a picture's longest edge that it is made smaller
    /// to, to fit in [`Self::MAX_BYTES`].
    const MIN_EDGE: u32 = 128;
    const QUALITY: u8 = 85;

    /// `data`, a picture's bytes as fetched, made anew: decoded, of a
    /// format by its bytes alone, turned upright, and encoded within the
    /// bounds, made smaller until it fits; or why it can't be.
    pub fn clean(data: &[u8]) -> Result<Self, Unshown> {
        let Decoded {
            image: decoded,
            orientation,
            ..
        } = images::decode(data)?;
        if decoded.width() == 0 || decoded.height() == 0 {
            return Err(Unshown::Damaged);
        }
        let mut fitted = helpers::fit(&decoded, Self::MAX_EDGE);
        drop(decoded);
        fitted.apply_orientation(orientation);
        let format = match helpers::transparent(&fitted) {
            true => Format::Png,
            false => Format::Jpeg,
        };
        let mut edge = Self::MAX_EDGE;
        while edge >= Self::MIN_EDGE {
            let data = Self::encode(&helpers::fit(&fitted, edge), format)?;
            if data.len() <= Self::MAX_BYTES {
                return Ok(Self { data, format });
            }
            edge = edge * 3 / 4;
        }
        Err(Unshown::TooDetailed)
    }

    /// `image` in `format`: a JPEG without alpha, a PNG of 8-bit RGBA.
    fn encode(
        image: &DynamicImage,
        format: Format,
    ) -> Result<Vec<u8>, Unshown> {
        let mut data = Vec::new();
        let encoded = match format {
            Format::Jpeg => {
                let rgb = image.to_rgb8();
                JpegEncoder::new_with_quality(&mut data, Self::QUALITY)
                    .encode_image(&rgb)
            }
            Format::Png => {
                let rgba = image.to_rgba8();
                let (width, height) = rgba.dimensions();
                let color = image::ExtendedColorType::Rgba8;
                PngEncoder::new(&mut data)
                    .write_image(&rgba, width, height, color)
            }
        };
        encoded.map_err(|_| Unshown::Damaged)?;
        Ok(data)
    }
}

impl From<Undecoded> for Unshown {
    fn from(undecoded: Undecoded) -> Self {
        match undecoded {
            Undecoded::NotImage => Self::NotImage,
            Undecoded::TooManyPixels => Self::TooManyPixels,
            Undecoded::TooMuchMemory => Self::TooMuchMemory,
            Undecoded::Damaged => Self::Damaged,
        }
    }
}

impl Unshown {
    /// Why a picture's upload failed.
    fn unkept(error: BackendError) -> Self {
        match error.kind() {
            Some(BotErrorKind::QuotaExceeded) => Self::StorageFull,
            _ => Self::Unkept(error.to_string()),
        }
    }
}

mod helpers {
    use super::*;

    /// The picture at `url`, fetched as `fetching` does, of at most
    /// [`MAX_FETCH`] bytes, whatever its type; or why it isn't.
    pub(super) async fn fetch(
        fetching: &Fetching<'_>,
        url: &Url,
    ) -> Result<Vec<u8>, Unshown> {
        let fetch = Fetch {
            accept: Keeper::ACCEPT,
            max_bytes: MAX_FETCH,
            max_secs: Keeper::FETCH_SECS,
        };
        let fetched = match fetching.get(url, &fetch).await {
            Ok(fetched) => fetched,
            Err(ComputerError::Unavailable) =>
                return Err(Unshown::Unavailable),
            Err(e) => return Err(Unshown::NoCurl(e.to_string())),
        };
        fetched.answered().map_err(|why| match why {
            Unanswered::TimedOut => Unshown::FetchTimedOut,
            Unanswered::Failed(error) => Unshown::Unfetched(error),
            Unanswered::NoFacts =>
                Unshown::Unfetched("curl didn't say what it fetched".to_owned()),
            Unanswered::Refused(code) => Unshown::Refused(code),
        })?;
        if fetched.cut {
            return Err(Unshown::TooLarge);
        }
        Ok(fetched.body)
    }

    /// `data`, a picture as fetched, cleaned on a blocking thread once
    /// `cleaning`'s one permit is free, then dropped, and what the clean
    /// freed given back to the system. The clean holds the permit until it
    /// ends, even if nothing awaits it any more.
    pub(super) async fn clean(
        cleaning: Arc<Semaphore>,
        data: Vec<u8>,
    ) -> Result<Cleaned, Unshown> {
        let turn = cleaning.acquire_owned().await.expect("Never closed");
        let clean = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            let cleaned = Cleaned::clean(&data);
            drop(data);
            memory::trim();
            cleaned
        });
        clean.await.unwrap_or(Err(Unshown::Damaged))
    }

    /// Whether any pixel of `image` is less than opaque.
    pub(super) fn transparent(image: &DynamicImage) -> bool {
        image.color().has_alpha()
            && image.to_rgba8().pixels().any(|pixel| pixel.0[3] < u8::MAX)
    }

    /// `image`, made smaller if it must be to be at most `edge` pixels on
    /// its longest edge, keeping its shape.
    pub(super) fn fit(image: &DynamicImage, edge: u32) -> DynamicImage {
        match image.width().max(image.height()) > edge {
            true => image.thumbnail(edge, edge),
            false => image.clone(),
        }
    }
}
