//! The check a picture's bytes pass before a device draws them. A home's
//! messages are untrusted, and a picture's blob may hold anything under
//! the type it declares, so a device hands its decoder only a JPEG or PNG
//! of that type, of at most [`MAX_SIDE`] pixels a side and not animated,
//! as its header says. The header is read without decoding, and only in
//! the first [`MAX_HEADER`] bytes.

use crate::view::PictureView;

/// The most pixels on a side of a picture a device draws: twice what a
/// home makes.
const MAX_SIDE: u32 = 2048;

/// How far into a picture's bytes its header is looked for.
const MAX_HEADER: usize = 64 << 10;

/// A kind of picture a device draws.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Jpeg,
    Png,
}

/// Why a picture's bytes aren't drawn.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Refusal {
    /// They aren't of the kind declared, or are a JPEG other than
    /// baseline, extended or progressive.
    OtherKind,
    /// Their header isn't whole in the first [`MAX_HEADER`] bytes.
    Unread,
    /// Over [`PictureView::MAX_SIZE`] bytes, or [`MAX_SIDE`] pixels on a
    /// side.
    TooLarge,
    /// A PNG that declares an animation.
    Animated,
}

impl Kind {
    /// The kind a blob of `media_type` is drawn as, if any.
    pub(crate) fn of(media_type: &str) -> Option<Self> {
        match media_type {
            "image/jpeg" => Some(Self::Jpeg),
            "image/png" => Some(Self::Png),
            _ => None,
        }
    }

    /// Checks `data`, a picture declared of this kind, by its header.
    pub(crate) fn check(self, data: &[u8]) -> Result<(), Refusal> {
        if data.len() as u64 > PictureView::MAX_SIZE {
            return Err(Refusal::TooLarge);
        }
        let header = &data[..data.len().min(MAX_HEADER)];
        let (width, height) = match self {
            Self::Jpeg => helpers::jpeg_size(header)?,
            Self::Png => helpers::png_size(header)?,
        };
        if width == 0 || height == 0 {
            return Err(Refusal::Unread);
        }
        if width.max(height) > MAX_SIDE {
            return Err(Refusal::TooLarge);
        }
        Ok(())
    }
}

mod helpers {
    use super::*;

    /// A JPEG's width and height, from its frame's header. Before it, after
    /// the JPEG's start, may come only tables, a restart interval, app data
    /// and comments.
    pub(super) fn jpeg_size(header: &[u8]) -> Result<(u32, u32), Refusal> {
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
                    return Ok((width.into(), height.into()));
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

    /// A PNG's width and height, from its header chunk, which comes first.
    /// No chunk before its picture data may declare an animation.
    pub(super) fn png_size(header: &[u8]) -> Result<(u32, u32), Refusal> {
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
        loop {
            at = usize::try_from(len)
                .ok()
                .and_then(|len| at.checked_add(12)?.checked_add(len))
                .ok_or(Refusal::Unread)?;
            let (next, kind) = chunk(at).ok_or(Refusal::Unread)?;
            match kind {
                b"IDAT" => return Ok((width, height)),
                b"acTL" => return Err(Refusal::Animated),
                b"IEND" => return Err(Refusal::Unread),
                _ => len = next,
            }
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
        for (kind, data, whole) in
            [(Kind::Png, &png, idat + 4), (Kind::Jpeg, &jpeg, sof + 9)]
        {
            assert_eq!(kind.check(&data[..whole]), Ok(()));
            let magic = match kind {
                Kind::Jpeg => 3,
                Kind::Png => 8,
            };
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
        ];
        for (kind, header) in headers {
            for at in 0..header.len() {
                for value in [0x00, 0x01, 0x7F, 0x80, 0xD9, 0xFE, 0xFF] {
                    let mut data = header.clone();
                    data[at] = value;
                    let _ = kind.check(&data);
                    let _ = kind.check(&data[..at]);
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
        for start in [&[0xFF, 0xD8, 0xFF][..], b"\x89PNG\r\n\x1a\n"] {
            let data = [start, &noise].concat();
            let _ = Kind::Jpeg.check(&data);
            let _ = Kind::Png.check(&data);
        }
    }
}
