//! The check a picture's bytes pass before a device draws them. A blob may
//! hold anything under the type it declares, as a small file that fills a
//! device's memory once decoded, so a device hands its decoder only a
//! picture of that type within the bounds of where it shows, as its
//! header says. The header is read without decoding, and only in the
//! bounds' first bytes.
//!
//! A card's picture comes from a home, which isn't trusted, and is a JPEG
//! or PNG that the home made small. A message's attachment is a photo or a
//! picture as the user had it, so its bounds are a camera's.

use lexe_bot_core::seal::MAX_BLOB_DATA_LEN;

use crate::view::PictureView;

/// The most pixels on a side of a card's picture: twice what a home makes.
const MAX_SIDE: u32 = 2048;

/// How far into a card's picture its header is looked for.
const MAX_HEADER: usize = 64 << 10;

/// How many of a file's first bytes [`attached_picture_size`] reads.
pub const ATTACHED_HEAD: usize = Bounds::ATTACHED.header;

/// The width and height, as stored, of a file of `media_type` that this
/// device attaches, if it is drawn where an attachment shows. `head` is the
/// file's first [`ATTACHED_HEAD`] bytes, or all of a shorter one, and `len`
/// its length. A UI draws its own file as a picture only if this passes it,
/// as [`Client::attached_picture`] passes another device's.
///
/// [`Client::attached_picture`]: crate::client::Client::attached_picture
pub fn attached_picture_size(
    media_type: &str,
    head: &[u8],
    len: u64,
) -> Option<(u32, u32)> {
    let kind = Kind::attached(media_type)?;
    kind.size_within(head, len, Bounds::ATTACHED).ok()
}

/// A kind of picture a device draws.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Jpeg,
    Png,
    Gif,
    Webp,
}

/// How large a picture a device draws, by where it shows.
#[derive(Copy, Clone, Debug)]
struct Bounds {
    /// The most bytes.
    size: u64,
    /// The most pixels on a side.
    side: u32,
    /// The most pixels.
    pixels: u64,
    /// How far into the bytes the header is looked for.
    header: usize,
    /// Whether one that may be animated is drawn.
    animated: bool,
}

impl Bounds {
    /// A card's picture.
    const CARD: Self = Self {
        size: PictureView::MAX_SIZE,
        side: MAX_SIDE,
        pixels: MAX_SIDE as u64 * MAX_SIDE as u64,
        header: MAX_HEADER,
        animated: false,
    };

    /// A message's attachment: up to a phone camera's photo or panorama,
    /// whose header may follow a large thumbnail. A decoder may hold all
    /// its pixels at once, 256 MiB at the most.
    const ATTACHED: Self = Self {
        size: MAX_BLOB_DATA_LEN as u64,
        side: 16_384,
        pixels: 1 << 26,
        header: 1 << 20,
        animated: true,
    };
}

/// Why a picture's bytes aren't drawn.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Refusal {
    /// They aren't of the kind declared, or are a JPEG other than
    /// baseline, extended or progressive.
    OtherKind,
    /// Their header isn't whole within the bounds' first bytes.
    Unread,
    /// Over the bounds' bytes, pixels on a side, or pixels.
    TooLarge,
    /// One that may be animated, which the bounds refuse.
    Animated,
}

impl Kind {
    /// The kind a card's blob of `media_type` is drawn as, if any.
    pub(crate) fn of(media_type: &str) -> Option<Self> {
        match media_type {
            "image/jpeg" => Some(Self::Jpeg),
            "image/png" => Some(Self::Png),
            _ => None,
        }
    }

    /// The kind an attachment of `media_type` is drawn as, if any.
    pub(crate) fn attached(media_type: &str) -> Option<Self> {
        match media_type {
            "image/apng" => Some(Self::Png),
            "image/gif" => Some(Self::Gif),
            "image/jpg" => Some(Self::Jpeg),
            "image/webp" => Some(Self::Webp),
            _ => Self::of(media_type),
        }
    }

    /// Its media type, as a home names it.
    pub(crate) fn media_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }

    /// Checks `data`, a card's picture declared of this kind, by its
    /// header.
    pub(crate) fn check(self, data: &[u8]) -> Result<(), Refusal> {
        let len = data.len() as u64;
        self.size_within(data, len, Bounds::CARD).map(drop)
    }

    /// Checks `data`, an attachment declared of this kind, by its header.
    pub(crate) fn check_attached(self, data: &[u8]) -> Result<(), Refusal> {
        let len = data.len() as u64;
        self.size_within(data, len, Bounds::ATTACHED).map(drop)
    }

    /// The width and height of a picture of this kind within `bounds`, by
    /// its header in `head`, its first bytes, and its length, `len`.
    fn size_within(
        self,
        head: &[u8],
        len: u64,
        bounds: Bounds,
    ) -> Result<(u32, u32), Refusal> {
        if len > bounds.size {
            return Err(Refusal::TooLarge);
        }
        let header = &head[..head.len().min(bounds.header).min(len as usize)];
        let (width, height, animated) = match self {
            Self::Jpeg => helpers::jpeg_size(header)?,
            Self::Png => helpers::png_size(header)?,
            Self::Gif => helpers::gif_size(header)?,
            Self::Webp => helpers::webp_size(header, len)?,
        };
        if width == 0 || height == 0 {
            return Err(Refusal::Unread);
        }
        let pixels = u64::from(width) * u64::from(height);
        if width.max(height) > bounds.side || pixels > bounds.pixels {
            return Err(Refusal::TooLarge);
        }
        if animated && !bounds.animated {
            return Err(Refusal::Animated);
        }
        Ok((width, height))
    }
}

mod helpers {
    use super::*;

    /// A JPEG's width and height, from its frame's header, and that it
    /// isn't animated. Before the frame, after the JPEG's start, may come
    /// only tables, a restart interval, app data and comments.
    pub(super) fn jpeg_size(
        header: &[u8],
    ) -> Result<(u32, u32, bool), Refusal> {
        if !header.starts_with(&[0xFF, 0xD8, 0xFF]) {
            return Err(Refusal::OtherKind);
        }
        let mut at = 2;
        loop {
            // A marker is 0xFF, any more 0xFF as fill, then its code, and
            // each here is followed by a length that counts itself.
            if header.get(at) != Some(&0xFF) {
                return Err(Refusal::Unread);
            }
            while header.get(at) == Some(&0xFF) {
                at += 1;
            }
            let code = *header.get(at).ok_or(Refusal::Unread)?;
            let len = be16(header, at + 1).ok_or(Refusal::Unread)?;
            match code {
                // A baseline, extended or progressive frame: its precision,
                // height and width.
                0xC0..=0xC2 => {
                    let height = be16(header, at + 4).ok_or(Refusal::Unread)?;
                    let width = be16(header, at + 6).ok_or(Refusal::Unread)?;
                    return Ok((width.into(), height.into(), false));
                }
                0xC4 | 0xCC | 0xDB | 0xDD | 0xE0..=0xEF | 0xFE => {
                    if len < 2 {
                        return Err(Refusal::Unread);
                    }
                    at += 1 + usize::from(len);
                }
                // Another kind of frame, or none before a scan or the end.
                _ => return Err(Refusal::OtherKind),
            }
        }
    }

    /// A PNG's width and height, from its header chunk, which comes first,
    /// and whether a chunk before its picture data declares an animation.
    pub(super) fn png_size(header: &[u8]) -> Result<(u32, u32, bool), Refusal> {
        const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
        if !header.starts_with(SIGNATURE) {
            return Err(Refusal::OtherKind);
        }
        // A chunk is its data's length, its type, its data and a CRC.
        let chunk = |at: usize| {
            let (len, kind) = header.get(at..)?.get(..8)?.split_at(4);
            Some((u32::from_be_bytes(len.try_into().ok()?), kind))
        };
        let mut at = SIGNATURE.len();
        let (mut len, kind) = chunk(at).ok_or(Refusal::Unread)?;
        if kind != b"IHDR" || len != 13 {
            return Err(Refusal::Unread);
        }
        let width = be32(header, at + 8).ok_or(Refusal::Unread)?;
        let height = be32(header, at + 12).ok_or(Refusal::Unread)?;
        let mut animated = false;
        loop {
            at = usize::try_from(len)
                .ok()
                .and_then(|len| at.checked_add(12)?.checked_add(len))
                .ok_or(Refusal::Unread)?;
            let (next, kind) = chunk(at).ok_or(Refusal::Unread)?;
            match kind {
                b"IDAT" => return Ok((width, height, animated)),
                b"acTL" => animated = true,
                b"IEND" => return Err(Refusal::Unread),
                _ => (),
            }
            len = next;
        }
    }

    /// A GIF's width and height, from its logical screen, which comes
    /// first. Its frames follow, so it may be animated.
    pub(super) fn gif_size(header: &[u8]) -> Result<(u32, u32, bool), Refusal> {
        if !header.starts_with(b"GIF87a") && !header.starts_with(b"GIF89a") {
            return Err(Refusal::OtherKind);
        }
        let screen = header.get(6..13).ok_or(Refusal::Unread)?;
        let width = le16(screen, 0).ok_or(Refusal::Unread)?;
        let height = le16(screen, 2).ok_or(Refusal::Unread)?;
        Ok((width.into(), height.into(), true))
    }

    /// A WebP's width and height, from its first chunk: a lossy or lossless
    /// picture's own header, or the extended format's canvas, whose flags
    /// say whether it is animated.
    pub(super) fn webp_size(
        header: &[u8],
        len: u64,
    ) -> Result<(u32, u32, bool), Refusal> {
        if !header.starts_with(b"RIFF") {
            return Err(Refusal::OtherKind);
        }
        match header.get(8..12) {
            Some(b"WEBP") => (),
            Some(_) => return Err(Refusal::OtherKind),
            None => return Err(Refusal::Unread),
        }
        // The prefix needn't hold the whole file. RIFF may end before
        // the file does, but must contain the first chunk and its padding.
        let riff = le32(header, 4).ok_or(Refusal::Unread)?;
        let riff_end = 8 + u64::from(riff);
        let size = le32(header, 16).ok_or(Refusal::Unread)?;
        let chunk_end = 20 + u64::from(size).next_multiple_of(2);
        if riff_end > len || chunk_end > riff_end {
            return Err(Refusal::Unread);
        }
        match header.get(12..16).ok_or(Refusal::Unread)? {
            // A key frame's tag, its start code, then 14-bit sides.
            b"VP8 " if size >= 10 => {
                match header.get(23..26) {
                    Some([0x9D, 0x01, 0x2A]) => (),
                    Some(_) => return Err(Refusal::OtherKind),
                    None => return Err(Refusal::Unread),
                }
                let side = |at| {
                    let side = le16(header, at).ok_or(Refusal::Unread)?;
                    Ok(u32::from(side & 0x3FFF))
                };
                Ok((side(26)?, side(28)?, false))
            }
            // A signature, then each side less one in 14 bits.
            b"VP8L" if size >= 5 => {
                match header.get(20) {
                    Some(0x2F) => (),
                    Some(_) => return Err(Refusal::OtherKind),
                    None => return Err(Refusal::Unread),
                }
                let bits = le32(header, 21).ok_or(Refusal::Unread)?;
                Ok(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1, false))
            }
            // Flags, three reserved bytes, then each side less one in 24
            // bits.
            b"VP8X" => {
                // The canvas needs a following image chunk. Allow at
                // least a chunk header and a padded VP8L header.
                if size != 10 || riff_end < chunk_end + 8 + 6 {
                    return Err(Refusal::Unread);
                }
                let flags = *header.get(20).ok_or(Refusal::Unread)?;
                let width = le24(header, 24).ok_or(Refusal::Unread)?;
                let height = le24(header, 27).ok_or(Refusal::Unread)?;
                Ok((width + 1, height + 1, flags & 0x02 != 0))
            }
            _ => Err(Refusal::OtherKind),
        }
    }

    /// The big-endian `u16` at `at`, if `data` holds it.
    fn be16(data: &[u8], at: usize) -> Option<u16> {
        let bytes = data.get(at..)?.get(..2)?;
        Some(u16::from_be_bytes(bytes.try_into().ok()?))
    }

    /// The big-endian `u32` at `at`, if `data` holds it.
    fn be32(data: &[u8], at: usize) -> Option<u32> {
        let bytes = data.get(at..)?.get(..4)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    }

    /// The little-endian `u16` at `at`, if `data` holds it.
    fn le16(data: &[u8], at: usize) -> Option<u16> {
        let bytes = data.get(at..)?.get(..2)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    }

    /// The little-endian 24-bit number at `at`, if `data` holds it.
    fn le24(data: &[u8], at: usize) -> Option<u32> {
        let [a, b, c] = data.get(at..)?.get(..3)?.try_into().ok()?;
        Some(u32::from_le_bytes([a, b, c, 0]))
    }

    /// The little-endian `u32` at `at`, if `data` holds it.
    fn le32(data: &[u8], at: usize) -> Option<u32> {
        let bytes = data.get(at..)?.get(..4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// A PNG of `width` by `height` with `chunks` before its data, whose
    /// CRCs, which the check doesn't read, are zero.
    fn png_file(
        width: u32,
        height: u32,
        chunks: &[(&[u8; 4], &[u8])],
    ) -> Vec<u8> {
        let header = [
            &width.to_be_bytes()[..],
            &height.to_be_bytes(),
            &[8, 6, 0, 0, 0],
        ]
        .concat();
        let data = [0x78, 0x01, 1, 0, 0, 0xFF, 0xFF, 0, 0, 0, 1];
        let all = [(b"IHDR", &header[..])]
            .into_iter()
            .chain(chunks.iter().copied())
            .chain([(b"IDAT", &data[..]), (b"IEND", &[][..])]);
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, data) in all {
            let len = u32::try_from(data.len()).unwrap();
            png.extend([&len.to_be_bytes()[..], kind, data, &[0; 4]].concat());
        }
        png
    }

    /// A JPEG's start, its `segments`, each a marker's code and its data,
    /// then a scan's start and the end.
    fn jpeg_file(segments: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut jpeg = vec![0xFF, 0xD8];
        let scan = (0xDA, vec![1, 1, 0, 0, 63, 0]);
        for (code, data) in segments.iter().chain([&scan]) {
            let len = u16::try_from(data.len() + 2).unwrap();
            jpeg.extend(
                [&[0xFF, *code][..], &len.to_be_bytes(), &data[..]].concat(),
            );
        }
        jpeg.extend([0x00, 0xFF, 0xD9]);
        jpeg
    }

    /// A frame of `code`, of `width` by `height`, of three components.
    fn frame(code: u8, width: u16, height: u16) -> (u8, Vec<u8>) {
        let [h, w] = [height, width].map(u16::to_be_bytes);
        let components = [1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1];
        (code, [&[8][..], &h, &w, &[3], &components].concat())
    }

    /// A JFIF JPEG's app data and a quantization table, then `frame`.
    fn baseline(frame: (u8, Vec<u8>)) -> Vec<u8> {
        let jfif = (0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0".to_vec());
        let table = (0xDB, [&[0][..], &[1; 64]].concat());
        jpeg_file(&[jfif, table, frame])
    }

    /// A single pixel on a GIF's logical screen of `width` by `height`.
    fn gif_file(width: u16, height: u16) -> Vec<u8> {
        let [width, height] = [width, height].map(u16::to_le_bytes);
        let screen = [0x80, 0, 0, 0, 0, 0, 255, 255, 255];
        let pixel = [0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0];
        [&b"GIF89a"[..], &width, &height, &screen, &pixel, b";"].concat()
    }

    /// A WebP of one chunk of `kind`, holding `data`.
    fn webp_file(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let len = u32::try_from(data.len()).unwrap();
        let riff = (len + 12).to_le_bytes();
        let len = len.to_le_bytes();
        [&b"RIFF"[..], &riff, b"WEBP", kind, &len, data].concat()
    }

    /// A lossy WebP's key frame of `width` by `height`.
    fn vp8(width: u16, height: u16) -> Vec<u8> {
        let [width, height] = [width, height].map(u16::to_le_bytes);
        let start = [0x30, 0x01, 0x00, 0x9D, 0x01, 0x2A];
        webp_file(b"VP8 ", &[&start[..], &width, &height, &[0; 4]].concat())
    }

    /// A lossless WebP of `width` by `height`.
    fn vp8l(width: u32, height: u32) -> Vec<u8> {
        let sides = ((width - 1) | ((height - 1) << 14)).to_le_bytes();
        webp_file(b"VP8L", &[&[0x2F][..], &sides, &[0; 5]].concat())
    }

    /// An extended WebP's canvas of `width` by `height`, with `flags`.
    fn vp8x(flags: u8, width: u32, height: u32) -> Vec<u8> {
        let side = |n: u32| (n - 1).to_le_bytes()[..3].to_vec();
        let data = [&[flags, 0, 0, 0][..], &side(width), &side(height)];
        let mut file = webp_file(b"VP8X", &data.concat());
        file.extend_from_slice(&vp8l(width, height)[12..]);
        let riff = u32::try_from(file.len() - 8).unwrap();
        file[4..8].copy_from_slice(&riff.to_le_bytes());
        file
    }

    /// Bytes that begin as a JPEG or a PNG does, of at most 2048 pixels on
    /// a side, are drawn, whatever chunks or segments come first.
    #[test]
    fn a_picture_within_the_bounds_is_drawn() {
        let text = (b"tEXt", &b"Comment\0Hi"[..]);
        for (width, height) in [(1, 1), (96, 96), (2048, 2048), (2048, 1)] {
            assert_eq!(Kind::Png.check(&png_file(width, height, &[])), Ok(()));
            assert_eq!(
                Kind::Png.check(&png_file(width, height, &[text])),
                Ok(())
            );
        }
        for code in [0xC0, 0xC1, 0xC2] {
            for (width, height) in [(1, 1), (1024, 768), (2048, 2048)] {
                let jpeg = baseline(frame(code, width, height));
                assert_eq!(Kind::Jpeg.check(&jpeg), Ok(()));
            }
        }
        // Fill bytes may come before a marker.
        let jpeg = jpeg_file(&[frame(0xC0, 10, 10)]);
        let filled = [&[0xFF, 0xD8, 0xFF, 0xFF][..], &jpeg[2..]].concat();
        assert_eq!(Kind::Jpeg.check(&filled), Ok(()));
    }

    /// Bytes not of the kind their blob declares aren't drawn, nor is a
    /// JPEG that isn't baseline, extended or progressive.
    #[test]
    fn bytes_of_another_kind_arent_drawn() {
        let jpeg = baseline(frame(0xC0, 10, 10));
        let png = png_file(10, 10, &[]);
        let webp = b"RIFF\x24\0\0\0WEBPVP8 ".to_vec();
        let gif = b"GIF89a\x0a\0\x0a\0\0\0\0;".to_vec();
        for data in [&png, &webp, &gif, &Vec::new()] {
            assert_eq!(Kind::Jpeg.check(data), Err(Refusal::OtherKind));
        }
        for data in [&jpeg, &webp, &gif, &Vec::new()] {
            assert_eq!(Kind::Png.check(data), Err(Refusal::OtherKind));
        }

        // Lossless, hierarchical and arithmetic-coded JPEGs, and a scan or
        // the end with no frame before it.
        let hierarchical = (0xDE, vec![8, 0, 10, 0, 10, 1, 1, 0x11, 0]);
        let ended = [&[0xFF, 0xD8, 0xFF, 0xD9][..], &jpeg[2..]].concat();
        for data in [
            jpeg_file(&[frame(0xC3, 10, 10)]),
            jpeg_file(&[hierarchical, frame(0xC0, 10, 10)]),
            jpeg_file(&[frame(0xC9, 10, 10)]),
            jpeg_file(&[]),
            ended,
        ] {
            assert_eq!(Kind::Jpeg.check(&data), Err(Refusal::OtherKind));
        }
        assert_eq!(Kind::of("image/jpeg"), Some(Kind::Jpeg));
        assert_eq!(Kind::of("image/png"), Some(Kind::Png));
        for media_type in ["image/webp", "image/svg+xml", "image/gif", ""] {
            assert_eq!(Kind::of(media_type), None);
        }
    }

    /// A picture over 2048 pixels on a side, as its header says however
    /// few its bytes, isn't drawn, nor are bytes over 1 MiB.
    #[test]
    fn a_picture_over_the_bounds_isnt_drawn() {
        for (width, height) in [(30_000, 30_000), (2049, 1), (1, 2049)] {
            let png = png_file(width, height, &[]);
            assert_eq!(Kind::Png.check(&png), Err(Refusal::TooLarge));
            let [width, height] = [width, height].map(|n| n as u16);
            let jpeg = baseline(frame(0xC2, width, height));
            assert_eq!(Kind::Jpeg.check(&jpeg), Err(Refusal::TooLarge));
        }
        let mut large = png_file(10, 10, &[]);
        large.resize(PictureView::MAX_SIZE as usize + 1, 0);
        assert_eq!(Kind::Png.check(&large), Err(Refusal::TooLarge));
    }

    /// A PNG that declares an animation before its data isn't drawn.
    #[test]
    fn an_animated_png_isnt_drawn() {
        let animation = (b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0][..]);
        let text = (b"tEXt", &b"Comment\0Hi"[..]);
        for chunks in [&[animation][..], &[text, animation]] {
            let png = png_file(10, 10, chunks);
            assert_eq!(Kind::Png.check(&png), Err(Refusal::Animated));
        }
    }

    /// A header cut short, or not whole in the first 64 KiB, isn't read,
    /// nor is one that says no pixels or isn't well formed.
    #[test]
    fn a_header_cut_short_or_past_the_bound_isnt_read() {
        // Each start of a PNG to its data's type, and of a JPEG to its
        // frame's width.
        let png = png_file(10, 10, &[(b"tEXt", &b"Comment\0Hi"[..])]);
        let idat = png.windows(4).position(|w| w == b"IDAT").unwrap();
        let jpeg = baseline(frame(0xC0, 10, 10));
        let sof = jpeg.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        for (kind, data, magic, whole) in [
            (Kind::Png, &png, 8, idat + 4),
            (Kind::Jpeg, &jpeg, 3, sof + 9),
        ] {
            assert_eq!(kind.check(&data[..whole]), Ok(()));
            for len in magic..whole {
                let cut = &data[..len];
                assert_eq!(kind.check(cut), Err(Refusal::Unread), "{len}");
            }
        }

        // A frame or picture data that begins past the first 64 KiB, after
        // app data or a chunk that is all there, and the same just within.
        let app = |len: usize| (0xE1, vec![0; len]);
        let within = jpeg_file(&[app(65_000), frame(0xC0, 10, 10)]);
        let past = jpeg_file(&[app(65_000), app(1_000), frame(0xC0, 10, 10)]);
        assert_eq!(Kind::Jpeg.check(&within), Ok(()));
        assert_eq!(Kind::Jpeg.check(&past), Err(Refusal::Unread));
        let big = vec![0; 70_000];
        let past = png_file(10, 10, &[(b"tEXt", &big)]);
        assert_eq!(Kind::Png.check(&past), Err(Refusal::Unread));

        // No pixels; no picture data; a header chunk of another length or
        // not first; a length past the end, or that a word can't hold; and
        // a segment's length that doesn't count itself.
        let mut no_data = png_file(10, 10, &[]);
        let at = no_data.windows(4).position(|w| w == b"IDAT").unwrap();
        no_data[at..at + 4].copy_from_slice(b"tEXt");
        let mut long_header = png_file(10, 10, &[]);
        long_header[11] = 14;
        let first = (b"tEXt", &b"Comment\0Hi"[..]);
        let mut not_first = png_file(10, 10, &[first]);
        not_first.drain(8..33);
        let mut huge_chunk = png_file(10, 10, &[first]);
        huge_chunk[33..37].copy_from_slice(&u32::MAX.to_be_bytes());
        for data in [
            png_file(0, 10, &[]),
            png_file(10, 0, &[]),
            no_data,
            long_header,
            not_first,
            huge_chunk,
        ] {
            assert_eq!(Kind::Png.check(&data), Err(Refusal::Unread));
        }
        let mut short = baseline(frame(0xC0, 10, 10));
        short[5] = 1;
        for data in [baseline(frame(0xC0, 0, 10)), short] {
            assert_eq!(Kind::Jpeg.check(&data), Err(Refusal::Unread));
        }
    }

    /// An attachment is drawn as a JPEG, PNG, GIF or WebP up to a camera's
    /// bounds, which a card's picture may not reach, animated or not.
    #[test]
    fn an_attachment_within_a_cameras_bounds_is_drawn() {
        let animation = (b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0][..]);
        let mut large = baseline(frame(0xC2, 4000, 3000));
        large.resize(5 << 20, 0);
        let attached = [
            (Kind::Jpeg, large),
            (Kind::Png, png_file(16_384, 1, &[])),
            (Kind::Png, png_file(10, 10, &[animation])),
            (Kind::Gif, gif_file(640, 480)),
            (Kind::Webp, vp8(16_383, 4_096)),
            (Kind::Webp, vp8l(4_096, 16_384)),
            (Kind::Webp, vp8x(0x02, 16_384, 4_096)),
        ];
        for (kind, data) in attached {
            assert_eq!(kind.check_attached(&data), Ok(()), "{kind:?}");
            assert_ne!(kind.check(&data), Ok(()), "{kind:?}");
        }

        // A frame after app data past a card's 64 KiB, as a camera's
        // thumbnail may put it.
        let app = |len: usize| (0xE1, vec![0; len]);
        let jpeg = jpeg_file(&[app(65_000), app(65_000), frame(0xC0, 10, 10)]);
        assert_eq!(Kind::Jpeg.check_attached(&jpeg), Ok(()));
        assert_eq!(Kind::Jpeg.check(&jpeg), Err(Refusal::Unread));

        for (media_type, kind) in [
            ("image/jpeg", Kind::Jpeg),
            ("image/jpg", Kind::Jpeg),
            ("image/png", Kind::Png),
            ("image/gif", Kind::Gif),
            ("image/webp", Kind::Webp),
        ] {
            assert_eq!(Kind::attached(media_type), Some(kind));
        }
        for media_type in ["image/heic", "image/svg+xml", "image/avif", ""] {
            assert_eq!(Kind::attached(media_type), None);
        }
    }

    /// An attachment over a camera's bounds, or whose bytes aren't a GIF or
    /// WebP as declared, or whose header is cut short, isn't drawn.
    #[test]
    fn an_attachment_past_the_bounds_or_cut_short_isnt_drawn() {
        let mut huge = gif_file(10, 10);
        huge.resize(MAX_BLOB_DATA_LEN + 1, 0);
        for (kind, data, refusal) in [
            (Kind::Png, png_file(16_385, 1, &[]), Refusal::TooLarge),
            (Kind::Webp, vp8x(0, 1, 16_385), Refusal::TooLarge),
            (Kind::Webp, vp8x(0, 8_193, 8_192), Refusal::TooLarge),
            (Kind::Gif, huge, Refusal::TooLarge),
            (Kind::Gif, png_file(10, 10, &[]), Refusal::OtherKind),
            (
                Kind::Gif,
                b"GIF90a\x0a\0\x0a\0".to_vec(),
                Refusal::OtherKind,
            ),
            (Kind::Webp, gif_file(10, 10), Refusal::OtherKind),
            (Kind::Webp, webp_file(b"VP8?", &[0; 10]), Refusal::OtherKind),
            (Kind::Gif, gif_file(0, 10), Refusal::Unread),
            (Kind::Webp, vp8(10, 0), Refusal::Unread),
        ] {
            assert_eq!(kind.check_attached(&data), Err(refusal), "{kind:?}");
        }
        let mut riff = vp8(10, 10);
        riff[8..12].copy_from_slice(b"AVI ");
        let mut no_start = vp8(10, 10);
        no_start[23] = 0;
        let mut no_signature = vp8l(10, 10);
        no_signature[20] = 0;
        for data in [riff, no_start, no_signature] {
            let refused = Kind::Webp.check_attached(&data);
            assert_eq!(refused, Err(Refusal::OtherKind));
        }
    }

    #[test]
    fn a_picture_prefix_and_a_whole_attachment_use_the_same_bounds() {
        for (mime, data, header, minimum) in [
            ("image/gif", gif_file(10, 10), 13, 13),
            ("image/webp", vp8(10, 10), 30, 30),
            ("image/webp", vp8l(10, 10), 25, 25),
            ("image/webp", vp8x(0, 10, 10), 30, 44),
        ] {
            let kind = Kind::attached(mime).unwrap();
            let size = |head, len| attached_picture_size(mime, head, len);
            let len = data.len() as u64;
            assert_eq!(size(&data[..header], len), Some((10, 10)));
            assert_eq!(size(&data[..header - 1], len), None);
            assert_eq!(size(&data[..header], minimum as u64 - 1), None);
            assert_eq!(kind.check_attached(&data), Ok(()));
            for end in 0..minimum {
                let cut = &data[..end];
                assert_eq!(size(cut, end as u64), None);
                assert!(kind.check_attached(cut).is_err());
            }
        }
    }

    #[test]
    fn webp_chunks_fit_in_riff_and_riff_fits_in_the_file() {
        let check = |file: &[u8], prefix: usize, expected: bool| {
            let size = attached_picture_size(
                "image/webp",
                &file[..prefix],
                file.len() as u64,
            );
            assert_eq!(size, expected.then_some((10, 10)));
            assert_eq!(Kind::Webp.check_attached(file).is_ok(), expected);
        };
        for (mut file, prefix, short_riff) in [
            (vp8(10, 10), 30, 25_u32),
            (vp8l(10, 10), 25, 21),
            (vp8x(0, 10, 10), 30, 22),
        ] {
            let end = file.len();
            check(&file[..end - 1], prefix, false);
            file.extend([0; 4]);
            check(&file, prefix, true);
            // The dimensions must fit inside the first chunk.
            let mut short = file.clone();
            let size = u32::try_from(prefix - 20 - 1).unwrap();
            short[16..20].copy_from_slice(&size.to_le_bytes());
            check(&short, prefix, false);

            // Trailing bytes cannot complete a chunk or the image after VP8X.
            file[4..8].copy_from_slice(&short_riff.to_le_bytes());
            check(&file, prefix, false);
        }

        let mut lossless = vp8l(10, 10);
        // A five-byte chunk takes six bytes with its pad.
        lossless[16..20].copy_from_slice(&5_u32.to_le_bytes());
        lossless[4..8].copy_from_slice(&17_u32.to_le_bytes());
        check(&lossless, 25, false);
        lossless[4..8].copy_from_slice(&18_u32.to_le_bytes());
        check(&lossless, 25, true);
    }

    #[test]
    fn an_apng_is_an_attachment_only() {
        let animation = (b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0][..]);
        let png = png_file(10, 10, &[animation]);
        let mime = "image/apng";
        let kind = Kind::attached(mime).unwrap();
        assert_eq!(kind, Kind::Png);
        assert_eq!(Kind::of(mime), None);
        assert_eq!(kind.check(&png), Err(Refusal::Animated));
        assert_eq!(kind.check_attached(&png), Ok(()));
        assert_eq!(
            attached_picture_size(mime, &png, png.len() as u64),
            Some((10, 10))
        );
        let gif = gif_file(10, 10);
        assert_eq!(kind.check_attached(&gif), Err(Refusal::OtherKind));
        assert_eq!(attached_picture_size(mime, &gif, gif.len() as u64), None);
    }

    /// A UI's own file is read by its head and length: the sides its
    /// header gives, if it is drawn, as the check of all its bytes says.
    #[test]
    fn a_files_size_is_read_from_its_head_and_length() {
        let mut large = baseline(frame(0xC0, 4000, 3000));
        large.resize(5 << 20, 0);
        let len = large.len() as u64;
        let head = &large[..ATTACHED_HEAD];
        for media_type in ["image/jpeg", "image/jpg"] {
            let size = attached_picture_size(media_type, head, len);
            assert_eq!(size, Some((4000, 3000)), "{media_type}");
        }
        let gif = gif_file(640, 480);
        let size = attached_picture_size("image/gif", &gif, gif.len() as u64);
        assert_eq!(size, Some((640, 480)));

        let over = MAX_BLOB_DATA_LEN as u64 + 1;
        assert_eq!(attached_picture_size("image/jpeg", head, over), None);
        assert_eq!(attached_picture_size("image/png", head, len), None);
        assert_eq!(attached_picture_size("image/heic", head, len), None);
        // A head cut before the header isn't read.
        let cut = attached_picture_size("image/jpeg", &large[..4], len);
        assert_eq!(cut, None);
    }

    /// No bytes make the check panic: each byte of a header set to each
    /// of a few values, and noise.
    #[test]
    fn no_bytes_make_it_panic() {
        let headers = [
            (
                Kind::Png,
                png_file(10, 10, &[(b"tEXt", &b"Comment\0Hi"[..])]),
            ),
            (Kind::Jpeg, baseline(frame(0xC2, 10, 10))),
            (Kind::Gif, gif_file(10, 10)),
            (Kind::Webp, vp8(10, 10)),
            (Kind::Webp, vp8l(10, 10)),
            (Kind::Webp, vp8x(0x02, 10, 10)),
        ];
        let check = |kind: Kind, data: &[u8]| {
            let _ = kind.check(data);
            let _ = kind.check_attached(data);
        };
        for (kind, header) in headers {
            for at in 0..header.len() {
                for value in [0x00, 0x01, 0x7F, 0x80, 0xD9, 0xFE, 0xFF] {
                    let mut data = header.clone();
                    data[at] = value;
                    check(kind, &data);
                    check(kind, &data[..at]);
                }
            }
        }
        // xorshift32.
        let mut state = 0x9e37_79b9_u32;
        let noise = (0..1 << 16).map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        });
        let noise = noise.collect::<Vec<_>>();
        for (kind, start) in [
            (Kind::Jpeg, &[0xFF, 0xD8, 0xFF][..]),
            (Kind::Png, b"\x89PNG\r\n\x1a\n"),
            (Kind::Gif, b"GIF89a"),
            (Kind::Webp, b"RIFF\0\0\0\0WEBPVP8 "),
            (Kind::Webp, b"RIFF\0\0\0\0WEBPVP8L"),
            (Kind::Webp, b"RIFF\0\0\0\0WEBPVP8X"),
        ] {
            check(kind, &[start, &noise].concat());
        }
    }
}
