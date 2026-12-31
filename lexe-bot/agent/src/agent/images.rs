//! The images the model is shown: those the messages it reads attach, each
//! checked and fitted to the bounds. Ordinary turns read files on the
//! computer. [Restricted history](restricted) uses only sealed originals.
//!
//! - Only JPEG, PNG, GIF and WebP are shown, and only when both a file's label
//!   and its bytes say one of them. It is sent under the type its bytes show.
//! - An image over 2,048 pixels on its longest edge, over 2.0 MP or over 1 MiB
//!   is scaled to fit and made a JPEG, its alpha laid over white. An image
//!   whose header says it is over 32 MP isn't decoded, nor one that would take
//!   over 128 MB decoded, as a 16-bit RGBA one over 16 MP would.
//! - An image is turned upright as its EXIF orientation says, once scaled. One
//!   that this turns or flips is made a JPEG even within the bounds, so that no
//!   orientation is sent.
//! - A request shows at most 16, of at most 8 MiB in all, whichever messages
//!   they are of. Once an image doesn't fit, no older one is shown, so the
//!   newest are kept.
//! - Sizes are of an image's bytes. A request sends them in base64, a third
//!   larger, so 8 MiB of images is about 10.7 MiB in a request.
//! - An image that isn't shown keeps its line, which says why in a few words,
//!   so an ordinary turn never fails for an image.
//! - Decoding and scaling run off the async threads. The file is only read.
//!
//! [`decode`] is the check of a file's bytes, for any image made from bytes
//! that may be anything.

use std::{
    collections::{BTreeMap, VecDeque, btree_map},
    fmt,
    io::Cursor,
    path::Path,
    sync::Mutex,
};

use image::{
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits,
    Rgb, RgbImage, codecs::jpeg::JpegEncoder, metadata::Orientation,
};
use lexe_bot_core::{
    ids::{BlobHash, NodeId},
    log::{BlobRef, Node},
    seal::OpenError,
};

use crate::{
    agent::{
        compact,
        history::{self, Item},
    },
    computer::{Computer, ComputerError},
    harness::RunOf,
    provider::{Image, Message},
    uploads,
};

/// The most pixels on an image's longest edge, as sent.
const MAX_EDGE: u32 = 2048;
/// The most pixels of an image as sent. Kimi reads about 770 pixels a token
/// with no cap, so this keeps an image under about 2,700 tokens.
const MAX_AREA: u64 = 2_000_000;
/// The most bytes of an image as sent, before base64.
const MAX_SENT: usize = 1 << 20;
/// The largest file read.
const MAX_FILE: u64 = 20 << 20;
/// The most pixels decoded.
pub const MAX_DECODE: u64 = 32_000_000;
/// The most bytes a decode allocates: four a pixel, as 8-bit RGBA takes,
/// for each pixel it may decode.
pub const MAX_DECODE_BYTES: u64 = MAX_DECODE * 4;
/// The most images a request carries.
const PER_REQUEST: usize = 16;
/// The most bytes of the images a request carries, before base64, which
/// makes them about 10.7 MiB.
const REQUEST_BYTES: usize = 8 << 20;
/// The qualities a scaled image's JPEG is tried at, until one fits.
const QUALITIES: [u8; 3] = [85, 70, 50];
/// Pixels a token, for the context's estimate. It is a little under Kimi's
/// rate, so the estimate errs high.
const PIXELS_PER_TOKEN: u64 = 750;
/// The labels of an image that may be shown. `image/jpg` is a common
/// misspelling of JPEG's.
const SHOWN_TYPES: [&str; 5] = [
    "image/gif",
    "image/jpeg",
    "image/jpg",
    "image/png",
    "image/webp",
];

/// An image of a message: the message's node, and the image's place among
/// its attachments.
type Key = (NodeId, usize);

/// What each image of the path came to during a turn, before the bounds, so
/// that the turn reads each file once.
pub(super) type Seen = BTreeMap<Key, Result<Prepared, NotShown>>;

/// How a request shows each image the messages it carries attach. An
/// attachment that isn't labelled an image has no entry.
#[derive(Debug, Default)]
pub(super) struct Shown(BTreeMap<Key, Result<Prepared, NotShown>>);

/// The projected messages own their attachment lists, so each image's
/// node and index still identify the original reference at rendering.
pub struct Restricted<F> {
    items: Vec<Item>,
    shown: Shown,
    current: F,
}

/// Prepares history without memory. The home must supply its log's
/// `open_blob` and a `current` check that fails permanently if the grant
/// for the path through `head` changes. Stop on `None`, including on retry.
pub async fn restricted<F: Fn() -> bool>(
    path: &[Node],
    head: NodeId,
    runs: &BTreeMap<NodeId, RunOf>,
    sees: bool,
    sealed: &BTreeMap<BlobHash, Vec<u8>>,
    open_blob: impl Fn(&BlobHash, &[u8]) -> Result<Vec<u8>, OpenError>,
    current: F,
) -> Option<Restricted<F>> {
    current().then_some(())?;
    let items = history::without_memory(path, head, runs)?;
    let mut shown = Shown::default();
    let mut budget = Budget::default();
    for (node, attachments) in history::attachments(&items).rev() {
        let images = attachments.iter().enumerate();
        let images = images.filter(|(_, blob)| helpers::is_image(blob));
        for (index, blob) in images {
            let outcome = if !sees {
                Err(NotShown::Blind)
            } else if budget.full || budget.bytes == REQUEST_BYTES {
                Err(NotShown::Older)
            } else if !helpers::supported(blob) {
                Err(NotShown::Format)
            } else {
                if blob.size > MAX_FILE || !current() {
                    return None;
                }
                let bytes = sealed.get(&blob.hash)?;
                let data = open_blob(&blob.hash, bytes).ok()?;
                if data.len() as u64 != blob.size {
                    return None;
                }
                let prepared = helpers::prepare_async(data).await.ok()?;
                current().then_some(())?;
                budget.take(prepared)
            };
            shown.0.insert((node, index), outcome);
        }
    }
    current().then_some(Restricted {
        items,
        shown,
        current,
    })
}

impl<F: Fn() -> bool> Restricted<F> {
    /// The caller must check again after waits and right before each send.
    pub fn is_current(&self) -> bool {
        (self.current)()
    }

    /// Messages under a fresh system prompt without memory.
    pub fn messages(&self, system: String) -> Option<Vec<Message>> {
        self.is_current()
            .then(|| history::messages(&self.items, system, &self.shown, None))
    }

    /// The message asking for a summary of the same projection.
    pub fn summary(&self) -> Option<Message> {
        self.is_current()
            .then(|| compact::request(&self.items, &self.shown, None).0)
    }
}

/// An image as a request sends it, and its size in pixels.
#[derive(Clone, Debug)]
pub(super) struct Prepared {
    pub image: Image,
    pub width: u32,
    pub height: u32,
}

/// Bytes that [`decode`]d.
pub struct Decoded {
    /// The format its bytes show.
    pub format: ImageFormat,
    /// The image as its bytes store it.
    pub image: DynamicImage,
    /// How its EXIF orientation says to turn [`Self::image`] upright. A
    /// quarter turn copies the image, so turn it once it is scaled.
    pub orientation: Orientation,
}

/// Why bytes don't [`decode`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Undecoded {
    /// They aren't a GIF, JPEG, PNG or WebP image.
    NotImage,
    /// The image's header says it is over [`MAX_DECODE`] pixels.
    TooManyPixels,
    /// Its pixels would take over [`MAX_DECODE_BYTES`] decoded, as a 16-bit
    /// RGBA image's over 16 MP would.
    TooMuchMemory,
    Damaged,
}

/// `data` decoded, with the format its bytes show and its EXIF orientation,
/// whatever its label says: a GIF, JPEG, PNG or WebP image whose header
/// says it is at most [`MAX_DECODE`] pixels, decoded within
/// [`MAX_DECODE_BYTES`]. A decode that would take more is refused before
/// its pixels' buffer is allocated. An animation decodes to its first
/// frame.
pub fn decode(data: &[u8]) -> Result<Decoded, Undecoded> {
    let format = match image::guess_format(data) {
        Ok(
            format @ (ImageFormat::Gif
            | ImageFormat::Jpeg
            | ImageFormat::Png
            | ImageFormat::WebP),
        ) => format,
        _ => return Err(Undecoded::NotImage),
    };
    let reader = || ImageReader::with_format(Cursor::new(data), format);

    // The size its header gives, before anything is decoded.
    let mut header = reader();
    header.no_limits();
    let dimensions = header.into_dimensions();
    let (width, height) = dimensions.map_err(|_| Undecoded::Damaged)?;
    if u64::from(width) * u64::from(height) > MAX_DECODE {
        return Err(Undecoded::TooManyPixels);
    }

    // Within the limits, as `ImageReader::decode` keeps them.
    let failed = |e| match e {
        ImageError::Limits(_) => Undecoded::TooMuchMemory,
        _ => Undecoded::Damaged,
    };
    let mut limits = helpers::limits();
    let mut reader = reader();
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().map_err(failed)?;
    limits.reserve(decoder.total_bytes()).map_err(failed)?;
    decoder.set_limits(limits).map_err(failed)?;

    let orientation =
        decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let image = DynamicImage::from_decoder(decoder).map_err(failed)?;
    Ok(Decoded {
        format,
        image,
        orientation,
    })
}

/// Why an image isn't shown, as its line says.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(super) enum NotShown {
    /// The model doesn't see images.
    Blind,
    /// Its label is of an image of another format.
    Format,
    Gone,
    /// Its size isn't the attachment's.
    Changed,
    Unreadable,
    /// Over [`MAX_FILE`].
    TooBig,
    /// Its bytes aren't an image of a format that is shown.
    NotImage,
    /// Over [`MAX_DECODE`] pixels.
    TooManyPixels,
    /// Over [`MAX_DECODE_BYTES`] decoded.
    TooMuchMemory,
    Damaged,
    /// Its JPEG is over [`MAX_SENT`] at every quality.
    TooDetailed,
    /// A newer image didn't fit the request's bounds.
    Older,
}

/// The images prepared for requests, by the blob each came from, kept in
/// memory so that a chat's next turns don't read and decode them again. It
/// holds no more than a request carries, and drops the least recently used
/// first.
#[derive(Default)]
pub(super) struct Store(Mutex<VecDeque<(BlobHash, Prepared)>>);

/// What a request has carried of images, newest first.
#[derive(Default)]
struct Budget {
    count: usize,
    bytes: usize,
    /// It is at its count, or an image didn't fit, so no older one is
    /// shown.
    full: bool,
}

impl Shown {
    /// Why the `index`th attachment of message `node` isn't shown, if it is
    /// an image that isn't.
    pub(super) fn not_shown(
        &self,
        node: NodeId,
        index: usize,
    ) -> Option<NotShown> {
        self.0.get(&(node, index))?.as_ref().err().copied()
    }

    /// The images message `node` shows, in order.
    pub(super) fn images(&self, node: NodeId) -> Vec<Image> {
        self.shown(node)
            .map(|prepared| prepared.image.clone())
            .collect()
    }

    /// The tokens of the images message `node` shows, estimated.
    pub(super) fn tokens(&self, node: NodeId) -> u64 {
        self.shown(node).map(Prepared::tokens).sum()
    }

    fn shown(&self, node: NodeId) -> impl Iterator<Item = &Prepared> {
        let images = self.0.range((node, 0)..=(node, usize::MAX));
        images.filter_map(|(_, outcome)| outcome.as_ref().ok())
    }
}

#[cfg(test)]
impl FromIterator<(Key, Result<Prepared, NotShown>)> for Shown {
    fn from_iter<I>(outcomes: I) -> Self
    where
        I: IntoIterator<Item = (Key, Result<Prepared, NotShown>)>,
    {
        Self(outcomes.into_iter().collect())
    }
}

impl Prepared {
    /// The tokens it takes, estimated from its size as sent.
    fn tokens(&self) -> u64 {
        let pixels = u64::from(self.width) * u64::from(self.height);
        pixels.div_ceil(PIXELS_PER_TOKEN)
    }
}

impl From<Undecoded> for NotShown {
    fn from(undecoded: Undecoded) -> Self {
        match undecoded {
            Undecoded::NotImage => Self::NotImage,
            Undecoded::TooManyPixels => Self::TooManyPixels,
            Undecoded::TooMuchMemory => Self::TooMuchMemory,
            Undecoded::Damaged => Self::Damaged,
        }
    }
}

impl NotShown {
    /// Why an image whose file couldn't be read isn't shown.
    fn unread(e: ComputerError) -> Self {
        match e {
            ComputerError::NotFound(_) => Self::Gone,
            _ => Self::Unreadable,
        }
    }
}

impl fmt::Display for NotShown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Blind => "this model can't see images",
            Self::Format => "only JPEG, PNG, GIF and WebP images are shown",
            Self::Gone => "the file is gone",
            Self::Changed => "the file has changed since it was attached",
            Self::Unreadable => "the file couldn't be read",
            Self::TooBig => "the file is over 20 MiB",
            Self::NotImage => "its bytes aren't a JPEG, PNG, GIF or WebP image",
            Self::TooManyPixels => "it is over 32 megapixels",
            Self::TooMuchMemory =>
                "it takes over 128 MB to decode, as a 16-bit image over 16 \
                 megapixels may",
            Self::Damaged => "it couldn't be decoded",
            Self::TooDetailed => "it is over 1 MiB even made smaller",
            Self::Older => "only the chat's newest images are shown",
        })
    }
}

impl Store {
    /// How a request shows the images of the messages in `items`, to a model
    /// that `sees` images or not. Each comes from `seen`, else the store or
    /// its file on `computer`, and goes in `seen`.
    pub(super) async fn show(
        &self,
        computer: &dyn Computer,
        items: &[Item],
        sees: bool,
        seen: &mut Seen,
    ) -> Shown {
        let mut shown = BTreeMap::new();
        let mut budget = Budget::default();
        for (node, attachments) in history::attachments(items).rev() {
            let images = attachments.iter().enumerate();
            let images = images.filter(|(_, blob)| helpers::is_image(blob));
            for (index, blob) in images {
                let key = (node, index);
                let outcome = if !sees {
                    Err(NotShown::Blind)
                } else if budget.full {
                    Err(NotShown::Older)
                } else {
                    if let btree_map::Entry::Vacant(entry) = seen.entry(key) {
                        entry.insert(self.prepare(computer, blob).await);
                    }
                    let prepared = seen[&key].clone();
                    prepared.and_then(|prepared| budget.take(prepared))
                };
                shown.insert(key, outcome);
            }
        }
        Shown(shown)
    }

    /// `blob`'s image as a request sends it, from its file on `computer`, or
    /// why it isn't shown.
    async fn prepare(
        &self,
        computer: &dyn Computer,
        blob: &BlobRef,
    ) -> Result<Prepared, NotShown> {
        if !helpers::supported(blob) {
            return Err(NotShown::Format);
        }
        let path = uploads::path(blob);
        let path = Path::new(&path);
        // The file's size, without its bytes.
        let probe = computer.read(path, Some(0..0)).await;
        let size = probe.map_err(NotShown::unread)?.size;
        if size != blob.size {
            return Err(NotShown::Changed);
        }
        if size > MAX_FILE {
            return Err(NotShown::TooBig);
        }
        if let Some(prepared) = self.get(&blob.hash) {
            return Ok(prepared);
        }

        // The file may have grown since, so read at most a byte past the cap.
        let read = computer.read(path, Some(0..MAX_FILE + 1)).await;
        let read = read.map_err(NotShown::unread)?;
        if read.data.len() as u64 > MAX_FILE {
            return Err(NotShown::TooBig);
        }
        if read.size != blob.size {
            return Err(NotShown::Changed);
        }
        let prepared = helpers::prepare_async(read.data).await?;
        self.put(blob.hash, prepared.clone());
        Ok(prepared)
    }

    /// The image prepared from blob `hash`, if kept, which is now the most
    /// recently used.
    fn get(&self, hash: &BlobHash) -> Option<Prepared> {
        let mut kept = self.0.lock().unwrap();
        let at = kept.iter().position(|(kept, _)| kept == hash)?;
        let entry = kept.remove(at)?;
        let prepared = entry.1.clone();
        kept.push_back(entry);
        Some(prepared)
    }

    /// Keeps `prepared`, from blob `hash`, dropping the least recently used
    /// until the store is within a request's bounds.
    fn put(&self, hash: BlobHash, prepared: Prepared) {
        let mut kept = self.0.lock().unwrap();
        kept.retain(|(kept, _)| *kept != hash);
        kept.push_back((hash, prepared));
        let bytes = |kept: &VecDeque<(BlobHash, Prepared)>| {
            kept.iter()
                .map(|(_, kept)| kept.image.data.len())
                .sum::<usize>()
        };
        while kept.len() > PER_REQUEST || bytes(&kept) > REQUEST_BYTES {
            kept.pop_front();
        }
    }
}

impl Budget {
    /// Takes `prepared` if it fits in what is left. Once one doesn't, none
    /// does.
    fn take(&mut self, prepared: Prepared) -> Result<Prepared, NotShown> {
        let bytes = self.bytes + prepared.image.data.len();
        if self.full || bytes > REQUEST_BYTES {
            self.full = true;
            return Err(NotShown::Older);
        }
        (self.count, self.bytes) = (self.count + 1, bytes);
        self.full = self.count == PER_REQUEST;
        Ok(prepared)
    }
}

mod helpers {
    use super::*;

    /// Whether `blob` is labelled an image, of any format.
    pub(super) fn is_image(blob: &BlobRef) -> bool {
        let kind = blob.media_type.get(..6);
        kind.is_some_and(|kind| kind.eq_ignore_ascii_case("image/"))
    }

    pub(super) fn supported(blob: &BlobRef) -> bool {
        SHOWN_TYPES
            .iter()
            .any(|shown| blob.media_type.eq_ignore_ascii_case(shown))
    }

    pub(super) async fn prepare_async(
        data: Vec<u8>,
    ) -> Result<Prepared, NotShown> {
        tokio::task::spawn_blocking(move || prepare(data))
            .await
            .unwrap_or(Err(NotShown::Damaged))
    }

    /// `data`, a file's bytes, as a request sends it: as it is if it is
    /// upright and within the bounds, else scaled to fit them, turned
    /// upright and made a JPEG.
    pub(super) fn prepare(data: Vec<u8>) -> Result<Prepared, NotShown> {
        // Decoded even when sent as it is, so that a damaged file isn't sent.
        let Decoded {
            format,
            image: decoded,
            orientation,
        } = decode(&data)?;
        let (width, height) = (decoded.width(), decoded.height());
        let (fit_width, fit_height) = fit(width, height);
        let fits = (fit_width, fit_height) == (width, height)
            && data.len() <= MAX_SENT;
        if fits && orientation == Orientation::NoTransforms {
            let media_type = format.to_mime_type();
            let image = Image {
                media_type,
                data: data.into(),
            };
            return Ok(Prepared {
                image,
                width,
                height,
            });
        }
        let mut fitted = decoded.thumbnail_exact(fit_width, fit_height);
        fitted.apply_orientation(orientation);
        let rgb = flatten(fitted);
        for quality in QUALITIES {
            let mut jpeg = Vec::new();
            JpegEncoder::new_with_quality(&mut jpeg, quality)
                .encode_image(&rgb)
                .map_err(|_| NotShown::Damaged)?;
            if jpeg.len() <= MAX_SENT {
                let image = Image {
                    media_type: "image/jpeg",
                    data: jpeg.into(),
                };
                return Ok(Prepared {
                    image,
                    width: rgb.width(),
                    height: rgb.height(),
                });
            }
        }
        Err(NotShown::TooDetailed)
    }

    /// What a decode may allocate: [`MAX_DECODE_BYTES`].
    pub(super) fn limits() -> Limits {
        let mut limits = Limits::default();
        limits.max_alloc = Some(MAX_DECODE_BYTES);
        limits
    }

    /// The size `width` by `height` scales to within the bounds of edge and
    /// area, keeping its shape.
    pub(super) fn fit(width: u32, height: u32) -> (u32, u32) {
        let (w, h) = (f64::from(width), f64::from(height));
        let by_edge = f64::from(MAX_EDGE) / w.max(h);
        let by_area = (MAX_AREA as f64 / (w * h)).sqrt();
        let scale = by_edge.min(by_area).min(1.0);
        let scaled = |side: f64| ((side * scale).floor() as u32).max(1);
        (scaled(w), scaled(h))
    }

    /// `image` without its alpha, laid over white.
    fn flatten(image: DynamicImage) -> RgbImage {
        if !image.color().has_alpha() {
            return image.into_rgb8();
        }
        let rgba = image.into_rgba8();
        RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
            let [r, g, b, a] = rgba.get_pixel(x, y).0;
            let (alpha, clear) = (u16::from(a), u16::from(255 - a));
            // The two weights sum to 255, so this is at most 255.
            let over =
                |c: u8| ((u16::from(c) * alpha + 255 * clear) / 255) as u8;
            Rgb([over(r), over(g), over(b)])
        })
    }
}

#[cfg(test)]
mod test {
    use std::{array, cell::Cell, ops::Range, sync::Arc};

    use image::{Rgba, RgbaImage, codecs::png::PngEncoder};
    use lexe_bot_core::{
        ids::{ChatId, WriterId},
        keys::AgentSecret,
        log::{MAX_ATTACHMENTS, Payload},
        seal::LogKey,
        session::ComputerState,
    };
    use lexe_byte_array::ByteArray;
    use lexe_crypto::rng::FastRng;
    use secrecy::Secret;
    use serde_json::Map;

    use super::*;
    use crate::test_utils::{self, MemoryComputer};

    /// A PNG's bits a channel and color type, as its header gives them.
    type Kind = (u8, u8);

    const GREY: Kind = (8, 0);
    const RGBA16: Kind = (16, 6);

    /// A PNG of `width` by `height`: of noise if `noisy`, else of one color.
    fn png(width: u32, height: u32, noisy: bool) -> Vec<u8> {
        // xorshift32, whose noise doesn't compress.
        let mut state = 0x9e37_79b9_u32;
        let image = RgbImage::from_fn(width, height, |_, _| {
            if !noisy {
                return Rgb([200, 100, 50]);
            }
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let [r, g, b, _] = state.to_le_bytes();
            Rgb([r, g, b])
        });
        encode(image.into())
    }

    fn encode(image: DynamicImage) -> Vec<u8> {
        let mut png = Vec::new();
        image.write_with_encoder(PngEncoder::new(&mut png)).unwrap();
        png
    }

    /// 40 by 20, dark in its top left quarter.
    fn photo() -> RgbImage {
        RgbImage::from_fn(40, 20, |x, y| {
            if x < 20 && y < 10 {
                Rgb([0; 3])
            } else {
                Rgb([255; 3])
            }
        })
    }

    /// Whether each corner of `image` is dark, clockwise from its top left.
    fn dark_corners(image: &DynamicImage) -> [bool; 4] {
        let luma = image.to_luma8();
        let (right, bottom) = (luma.width() - 3, luma.height() - 3);
        [(2, 2), (right, 2), (right, bottom), (2, bottom)]
            .map(|(x, y)| luma.get_pixel(x, y).0[0] < 128)
    }

    fn chunk(kind: &[u8], data: &[u8]) -> Vec<u8> {
        let len = u32::try_from(data.len()).unwrap().to_be_bytes();
        let crc = crc32(&[kind, data].concat()).to_be_bytes();
        [&len[..], kind, data, &crc].concat()
    }

    /// A PNG whose header says it is `width` by `height`, of `kind`, and
    /// whose pixels no decoder can read.
    fn canvas(width: u32, height: u32, kind: Kind) -> Vec<u8> {
        let (width, height) = (width.to_be_bytes(), height.to_be_bytes());
        let (depth, color) = kind;
        // Not interlaced.
        let header = [&width[..], &height, &[depth, color, 0, 0, 0]].concat();
        [
            &b"\x89PNG\r\n\x1a\n"[..],
            &chunk(b"IHDR", &header),
            &chunk(b"IDAT", b"Not deflated"),
            &chunk(b"IEND", &[]),
        ]
        .concat()
    }

    /// PNG's CRC-32.
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                let mask = 0u32.wrapping_sub(crc & 1);
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    fn hash(first: u8) -> BlobHash {
        BlobHash::from_array([first; 32])
    }

    /// Puts `data` on `computer` as an attachment named `name`, labelled
    /// `media_type`, whose hash starts with `first`.
    async fn attach(
        computer: &MemoryComputer,
        first: u8,
        name: &str,
        media_type: &str,
        data: &[u8],
    ) -> BlobRef {
        let blob = BlobRef {
            hash: hash(first),
            name: Some(name.to_owned()),
            media_type: media_type.to_owned(),
            size: u64::try_from(data.len()).unwrap(),
            rest: Map::new(),
        };
        let path = uploads::path(&blob);
        computer.write(Path::new(&path), data).await.unwrap();
        blob
    }

    /// A message of node `byte…byte` that attaches `attachments`.
    fn message(byte: u8, attachments: Vec<BlobRef>) -> Item {
        let payload = Payload::User {
            text: "Look".to_owned(),
            attachments,
            author: WriterId::from_array([1; 16]),
            from: None,
            tz: None,
        };
        Item {
            id: NodeId::from_array([byte; 16]),
            at: 0,
            payload,
            entry: None,
            run_of: None,
        }
    }

    fn fork(key: &LogKey, data: &[u8]) -> (Vec<Node>, BlobRef, Vec<u8>) {
        let sealed = key.seal_blob(&mut FastRng::new(), data).unwrap();
        let blob = BlobRef {
            hash: sealed.hash,
            name: Some("cat.png".to_owned()),
            media_type: "image/png".to_owned(),
            size: data.len() as u64,
            rest: Map::new(),
        };
        let root = Node {
            id: NodeId::from_array([1; 16]),
            chat: ChatId::from_array([1; 16]),
            at: 0,
            parent: None,
            re: None,
            harness: None,
            payload: message(1, vec![blob.clone()]).payload,
        };
        let summary = Node {
            id: NodeId::from_array([2; 16]),
            parent: Some(root.id),
            payload: Payload::Summary {
                text: "Hidden".to_owned(),
            },
            ..root.clone()
        };
        let child = Node {
            id: NodeId::from_array([3; 16]),
            chat: ChatId::from_array([2; 16]),
            parent: Some(summary.id),
            payload: message(3, Vec::new()).payload,
            ..root.clone()
        };
        (vec![root, summary, child], blob, sealed.data)
    }

    #[tokio::test]
    async fn restricted_renderers_ignore_a_same_size_replacement() {
        let key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
        let original = png(1, 1, false);
        let other = RgbImage::from_pixel(1, 1, Rgb([50, 100, 200]));
        let replacement = encode(other.into());
        assert_eq!(replacement.len(), original.len());
        assert_ne!(replacement, original);
        let (path, blob, bytes) = fork(&key, &original);
        let sealed = BTreeMap::from([(blob.hash, bytes)]);
        let runs = BTreeMap::new();
        let head = path[2].id;
        let open = |hash: &BlobHash, data: &[u8]| key.open_blob(hash, data);

        let computer = MemoryComputer::new(ComputerState::Ready);
        let file = uploads::path(&blob);
        computer
            .write(Path::new(&file), &replacement)
            .await
            .unwrap();
        let store = Store::default();
        let root = history::items(&path[..1], &runs).unwrap();
        for warm in [false, true] {
            if warm {
                let shown =
                    store.show(&computer, &root, true, &mut Seen::new()).await;
                let images = shown.images(path[0].id);
                assert_eq!(&*images[0].data, &replacement[..]);
            }
            let view =
                restricted(&path, head, &runs, true, &sealed, open, || true)
                    .await
                    .unwrap();
            let messages = view.messages("Fresh".to_owned()).unwrap();
            let [Message::System { .. }, first, Message::User { images, .. }] =
                messages.as_slice()
            else {
                panic!("Expected the two visible messages");
            };
            assert!(images.is_empty());
            let summary = view.summary().unwrap();
            for message in [first, &summary] {
                let Message::User { text, images } = message else {
                    panic!("Expected user content");
                };
                assert!(!text.contains("Hidden"));
                assert_eq!(images.len(), 1);
                assert_eq!(images[0].media_type, "image/png");
                assert_eq!(&*images[0].data, &original[..]);
            }

            // A retry without the original must stop even with a warm store.
            let missing = BTreeMap::new();
            assert!(
                restricted(&path, head, &runs, true, &missing, open, || true)
                    .await
                    .is_none()
            );
            let cached = store.get(&blob.hash);
            assert_eq!(
                cached.as_ref().map(|p| &*p.image.data),
                warm.then_some(replacement.as_slice())
            );
        }
    }

    #[tokio::test]
    async fn restricted_images_skip_an_older_blob_at_exactly_eight_mib() {
        // A private ancillary chunk before IEND fills the PNG to 1 MiB.
        let mut data = png(1, 1, false);
        let padding = MAX_SENT - data.len() - 12;
        let end = data.split_off(data.len() - 12);
        data.extend(chunk(b"paDd", &vec![0; padding]));
        data.extend(end);
        assert_eq!(data.len(), MAX_SENT);

        let key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
        let (mut path, blob, bytes) = fork(&key, &data);
        let sealed = BTreeMap::from([(blob.hash, bytes)]);
        let runs = BTreeMap::new();
        let head = path[2].id;
        let open = |hash: &BlobHash, data: &[u8]| key.open_blob(hash, data);
        let missing = BlobRef {
            hash: hash(9),
            ..blob.clone()
        };
        path[0].payload = message(1, vec![missing]).payload;
        let count = REQUEST_BYTES / MAX_SENT;
        assert_eq!(count * data.len(), REQUEST_BYTES);
        path[2].payload = message(3, vec![blob.clone(); count]).payload;
        let view = restricted(&path, head, &runs, true, &sealed, open, || true)
            .await
            .unwrap();
        let messages = view.messages("Fresh".to_owned()).unwrap();
        let Message::User { text, images } = &messages[1] else {
            panic!("Expected the older message");
        };
        assert!(images.is_empty());
        assert!(text.contains(&NotShown::Older.to_string()));
        let summary = view.summary().unwrap();
        for message in [&messages[2], &summary] {
            let Message::User { images, .. } = message else {
                panic!("Expected the newer images");
            };
            assert_eq!(images.len(), count);
            assert!(images.iter().all(|image| *image.data == *data));
        }

        // One fewer image leaves room for the missing original.
        path[2].payload = message(3, vec![blob; count - 1]).payload;
        assert!(
            restricted(&path, head, &runs, true, &sealed, open, || true)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn restricted_images_refuse_oversized_files_before_opening() {
        let key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
        let (mut path, mut blob, bytes) = fork(&key, &png(1, 1, false));
        // A small stand-in makes the lookup succeed without a large buffer.
        let sealed = BTreeMap::from([(blob.hash, bytes)]);
        blob.size = MAX_FILE + 1;
        path[0].payload = message(1, vec![blob]).payload;
        let denied = restricted(
            &path,
            path[2].id,
            &BTreeMap::new(),
            true,
            &sealed,
            |_, _| panic!("Opened an oversized image"),
            || true,
        )
        .await;
        assert!(denied.is_none());
    }

    #[tokio::test]
    async fn restricted_images_require_the_exact_original() {
        let key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
        let data = png(1, 1, false);
        let (mut path, blob, bytes) = fork(&key, &data);
        let head = path[2].id;
        let runs = BTreeMap::new();
        let open = |hash: &BlobHash, data: &[u8]| key.open_blob(hash, data);
        let other = key
            .seal_blob(&mut FastRng::new(), &png(1, 1, true))
            .unwrap();
        let mut corrupt = bytes.clone();
        corrupt[0] ^= 1;
        let refused = async |path: &[Node], hash, data| {
            let sealed = BTreeMap::from([(hash, data)]);
            restricted(path, head, &runs, true, &sealed, open, || true)
                .await
                .is_none()
        };
        assert!(refused(&path, blob.hash, other.data).await);
        assert!(refused(&path, blob.hash, corrupt).await);
        assert!(refused(&path[..2], blob.hash, bytes.clone()).await);

        let Payload::User { attachments, .. } = &mut path[0].payload else {
            unreachable!();
        };
        attachments[0].size += 1;
        assert!(refused(&path, blob.hash, bytes).await);

        let (path, blob, bytes) = fork(&key, b"damaged");
        assert!(refused(&path, blob.hash, bytes).await);
    }

    #[tokio::test]
    async fn restricted_images_stop_on_revocation() {
        let key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
        let (path, blob, bytes) = fork(&key, &png(1, 1, false));
        let sealed = BTreeMap::from([(blob.hash, bytes)]);
        let head = path[2].id;
        let runs = BTreeMap::new();
        let allowed = Cell::new(true);
        let current = || allowed.get();
        let revoke = |hash: &BlobHash, data: &[u8]| {
            let result = key.open_blob(hash, data);
            allowed.set(false);
            result
        };
        assert!(
            restricted(&path, head, &runs, true, &sealed, revoke, current)
                .await
                .is_none()
        );

        // A separate grant expires after preparation, before either render.
        let allowed = Cell::new(true);
        let current = || allowed.get();
        let open = |hash: &BlobHash, data: &[u8]| key.open_blob(hash, data);
        let view = restricted(&path, head, &runs, true, &sealed, open, current)
            .await
            .unwrap();
        allowed.set(false);
        assert!(!view.is_current());
        assert!(view.messages("Fresh".to_owned()).is_none());
        assert!(view.summary().is_none());
        let denied = restricted(
            &path,
            head,
            &runs,
            true,
            &sealed,
            |_, _| panic!("Reopened after revocation"),
            current,
        );
        assert!(denied.await.is_none());
    }

    /// Why each image of `item` isn't shown, or `None` if it is.
    fn outcomes(shown: &Shown, item: &Item) -> Vec<Option<NotShown>> {
        let node = item.id;
        let images = shown.0.range((node, 0)..=(node, usize::MAX));
        images
            .map(|(_, outcome)| outcome.as_ref().err().copied())
            .collect()
    }

    /// Each file that can't be shown says why in words, and one labelled
    /// an image of another format is sent as the format its bytes show.
    #[tokio::test]
    async fn files_that_cant_be_shown_say_why() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        let store = Store::default();
        let small = png(4, 2, false);

        let labelled = attach(&computer, 1, "a.jpg", "image/jpeg", &small);
        let prepared = store.prepare(&computer, &labelled.await).await.unwrap();
        assert_eq!(prepared.image.media_type, "image/png");
        assert_eq!(&*prepared.image.data, &small[..]);
        assert_eq!((prepared.width, prepared.height), (4, 2));

        let gone = BlobRef {
            hash: hash(3),
            ..attach(&computer, 2, "a.png", "image/png", &small).await
        };
        let changed = attach(&computer, 4, "a.png", "image/png", &small);
        let mut changed = changed.await;
        changed.size += 1;
        let big = vec![0; usize::try_from(MAX_FILE).unwrap() + 1];
        let damaged = [&b"\x89PNG\r\n\x1a\n"[..], b"Not a header"].concat();
        let cases = [
            (
                attach(&computer, 5, "a.heic", "image/heic", &small).await,
                "only JPEG, PNG, GIF and WebP images are shown",
            ),
            (gone, "the file is gone"),
            (changed, "the file has changed since it was attached"),
            (
                attach(&computer, 6, "a.png", "image/png", &big).await,
                "the file is over 20 MiB",
            ),
            (
                attach(&computer, 7, "a.png", "image/png", b"Not a picture")
                    .await,
                "its bytes aren't a JPEG, PNG, GIF or WebP image",
            ),
            (
                attach(&computer, 8, "a.png", "image/png", &damaged).await,
                "it couldn't be decoded",
            ),
        ];
        for (blob, words) in cases {
            let why = store.prepare(&computer, &blob).await.unwrap_err();
            assert_eq!(why.to_string(), words);
        }
    }

    /// A file that grows past the cap after its size is checked is read
    /// only to a byte past the cap, and isn't shown.
    #[tokio::test]
    async fn a_file_that_grows_is_read_only_to_the_cap() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        let small = png(4, 2, false);
        let blob = attach(&computer, 1, "a.png", "image/png", &small).await;
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let asked = ranges.clone();
        let grown = usize::try_from(MAX_FILE).unwrap() + 2;
        computer.on_read(move |range, data| {
            let mut asked = asked.lock().unwrap();
            // It grows once its size has been read.
            if !asked.is_empty() {
                data.resize(grown, 0);
            }
            asked.push(range.cloned());
        });

        let store = Store::default();
        let why = store.prepare(&computer, &blob).await.unwrap_err();
        assert_eq!(why.to_string(), "the file is over 20 MiB");
        let ranges = ranges.lock().unwrap().clone();
        let capped = |range: &Option<Range<u64>>| {
            range
                .as_ref()
                .is_some_and(|range| range.end <= MAX_FILE + 1)
        };
        assert_eq!(ranges.len(), 2);
        assert!(ranges.iter().all(capped));
    }

    /// An image whose header gives more than 32 MP isn't decoded, nor one
    /// that would take over 128 MB decoded, as 16-bit RGBA over 16 MP
    /// would: the same pixels under a header within both are, and fail.
    #[test]
    fn a_huge_canvas_is_refused_before_it_is_decoded() {
        let cases = [
            ((8000, 5000, GREY), NotShown::TooManyPixels),
            ((4000, 4000, GREY), NotShown::Damaged),
            ((4001, 4000, RGBA16), NotShown::TooMuchMemory),
            ((4000, 4000, RGBA16), NotShown::Damaged),
        ];
        for ((width, height, kind), why) in cases {
            let refused = helpers::prepare(canvas(width, height, kind));
            assert_eq!(refused.unwrap_err(), why, "{width} by {height}");
        }
    }

    /// An image within the bounds is sent as it is; one over them is scaled
    /// to fit, keeping its shape, and made a JPEG, its alpha laid over
    /// white.
    #[test]
    fn images_are_fitted_to_the_bounds() {
        assert_eq!(helpers::fit(1024, 768), (1024, 768));
        assert_eq!(helpers::fit(2100, 300), (2048, 292));
        assert_eq!(helpers::fit(1500, 1500), (1414, 1414));
        assert_eq!(helpers::fit(4096, 3072), (1632, 1224));

        let small = png(1024, 768, false);
        let prepared = helpers::prepare(small.clone()).unwrap();
        assert_eq!(prepared.image.media_type, "image/png");
        assert_eq!(&*prepared.image.data, &small[..]);

        // Over an edge, and clear.
        let clear = RgbaImage::from_pixel(2100, 300, Rgba([0, 0, 0, 0]));
        let prepared = helpers::prepare(encode(clear.into())).unwrap();
        assert_eq!(prepared.image.media_type, "image/jpeg");
        assert_eq!((prepared.width, prepared.height), (2048, 292));
        let sent = image::load_from_memory(&prepared.image.data).unwrap();
        let sent = sent.into_rgb8();
        assert_eq!(sent.dimensions(), (2048, 292));
        assert!(sent.pixels().all(|pixel| pixel.0.iter().all(|c| *c > 250)));

        // Within the edges, but over 1 MiB.
        let noise = png(700, 700, true);
        assert!(noise.len() > MAX_SENT);
        let prepared = helpers::prepare(noise).unwrap();
        assert_eq!(prepared.image.media_type, "image/jpeg");
        assert_eq!((prepared.width, prepared.height), (700, 700));
        assert!(prepared.image.data.len() <= MAX_SENT);
        assert_eq!(prepared.tokens(), 654);
    }

    /// A photo is sent upright as each EXIF orientation says: its dark
    /// quarter goes to the corner, and its sides swap for the four that
    /// turn it a quarter. One that is turned or flipped is made anew, with
    /// no orientation, though it is within the bounds; an upright one is
    /// sent as it is.
    #[test]
    fn photos_are_sent_upright() {
        let corners = [0, 1, 2, 3, 0, 1, 2, 3];
        for (orientation, corner) in (1..=8).zip(corners) {
            let file = test_utils::oriented_jpeg(&photo(), orientation);
            let prepared = helpers::prepare(file.clone()).unwrap();
            let as_is = *prepared.image.data == *file;
            assert_eq!(as_is, orientation == 1, "{orientation}");

            let sent = decode(&prepared.image.data).unwrap();
            assert_eq!(sent.orientation, Orientation::NoTransforms);
            let size = if orientation <= 4 { (40, 20) } else { (20, 40) };
            let image = &sent.image;
            assert_eq!((image.width(), image.height()), size, "{orientation}");
            assert_eq!(
                (prepared.width, prepared.height),
                size,
                "{orientation}"
            );
            let dark = array::from_fn(|i| i == corner);
            assert_eq!(dark_corners(image), dark, "{orientation}");
        }
    }

    /// A request shows the newest images, 16 or 8 MiB in all, whichever
    /// messages they are of, after which no older one is shown. A model that
    /// doesn't see images reads no file.
    #[tokio::test]
    async fn the_newest_images_are_kept() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        let small = png(4, 2, false);
        let mut items = Vec::new();
        let mut first = 0;
        // Messages of 2, 8 and as many images as a message carries, the
        // oldest first.
        for (byte, count) in [(1, 2), (2, 8), (3, MAX_ATTACHMENTS)] {
            let mut attachments = Vec::new();
            for _ in 0..count {
                first += 1;
                let blob =
                    attach(&computer, first, "a.png", "image/png", &small);
                attachments.push(blob.await);
            }
            items.push(message(byte, attachments));
        }
        let store = Store::default();
        let mut seen = Seen::new();
        let shown = store.show(&computer, &items, true, &mut seen).await;
        let older = Some(NotShown::Older);
        assert_eq!(outcomes(&shown, &items[0]), [older; 2]);
        // The middle message shows what the newest leaves of the request's.
        let mut second = vec![None; PER_REQUEST - MAX_ATTACHMENTS];
        second.resize(8, older);
        assert_eq!(outcomes(&shown, &items[1]), second);
        assert_eq!(outcomes(&shown, &items[2]), [None; MAX_ATTACHMENTS]);
        assert_eq!(seen.len(), PER_REQUEST);

        // A turn keeps what it saw, though the file is gone since.
        let newest = &items[2];
        let Payload::User { attachments, .. } = &newest.payload else {
            unreachable!("A message");
        };
        let path = uploads::path(&attachments[0]);
        computer.remove(Path::new(&path), false).await.unwrap();
        let again = store.show(&computer, &items, true, &mut seen).await;
        assert_eq!(outcomes(&again, newest), [None; MAX_ATTACHMENTS]);
        let fresh = store.show(&computer, &items, true, &mut Seen::new()).await;
        let mut now = vec![Some(NotShown::Gone)];
        now.resize(MAX_ATTACHMENTS, None);
        assert_eq!(outcomes(&fresh, newest), now);

        let mut unseen = Seen::new();
        let blind = store.show(&computer, &items, false, &mut unseen).await;
        assert_eq!(
            outcomes(&blind, newest),
            [Some(NotShown::Blind); MAX_ATTACHMENTS]
        );
        assert!(unseen.is_empty());

        // By bytes: as many as fit in 8 MiB.
        let noise = png(512, 512, true);
        let fit = REQUEST_BYTES / noise.len();
        let mut items = Vec::new();
        for (byte, count) in [(4, 3), (5, 8)] {
            let mut attachments = Vec::new();
            for _ in 0..count {
                first += 1;
                let blob =
                    attach(&computer, first, "n.png", "image/png", &noise);
                attachments.push(blob.await);
            }
            items.push(message(byte, attachments));
        }
        let shown = store.show(&computer, &items, true, &mut Seen::new()).await;
        let all = items.iter().flat_map(|item| outcomes(&shown, item));
        let all = all.collect::<Vec<_>>();
        assert_eq!(all.iter().filter(|why| why.is_none()).count(), fit);
        assert_eq!(all[fit - 8], older);
    }

    /// The store holds no more than a request carries, and drops the least
    /// recently used first.
    #[test]
    fn the_store_keeps_what_a_request_carries() {
        let store = Store::default();
        let prepared = |len| Prepared {
            image: Image {
                media_type: "image/png",
                data: vec![0; len].into(),
            },
            width: 1,
            height: 1,
        };
        for first in 0..=16 {
            store.put(hash(first), prepared(1));
        }
        assert!(store.get(&hash(0)).is_none());
        assert!(store.get(&hash(1)).is_some());

        for first in 20..29 {
            store.put(hash(first), prepared(MAX_SENT));
        }
        let kept = store.0.lock().unwrap();
        let kept = kept.iter().map(|(hash, _)| *hash).collect::<Vec<_>>();
        assert_eq!(kept, (21..29).map(hash).collect::<Vec<_>>());
    }
}
