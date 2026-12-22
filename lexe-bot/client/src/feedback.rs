//! Feedback, as [`Client::send_feedback`](crate::client::Client::send_feedback)
//! sends it: each picture encoded anew, then the whole sealed to the
//! environment's feedback key, for the backend and the fake alike.
//!
//! - No picture goes as it came, so that only its pixels go: none of its
//!   metadata, such as EXIF, which can say where a photo was taken, XMP or a
//!   PNG's text. Each is decoded, turned by its EXIF orientation (a JPEG's last
//!   EXIF segment's, the one its decoder reads), and encoded anew. A PNG that,
//!   encoded anew, is at most [`MAX_SIDE`] pixels on its longer side and
//!   [`MAX_KEPT`] bytes stays a PNG, so that a screenshot's text stays sharp.
//!   Any other picture is made a JPEG of quality [`QUALITY`], shrunk to
//!   [`MAX_SIDE`], its alpha laid over white.
//! - Each is named by its place and what it is sent as, such as
//!   `screenshot-2.jpg`, so that no file's name goes.
//! - Only JPEG, PNG, GIF and WebP pictures are read. One whose header says it
//!   is over [`MAX_DECODE`] pixels isn't decoded, nor one whose decoded pixels
//!   would take over [`MAX_DECODE_BYTES`], as a 16-bit one of fewer pixels may.
//!   The decoder's own buffers are held to [`MAX_DECODE_BYTES`] too.

use std::io::Cursor;

use image::{
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits,
    Rgb, RgbImage,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use lexe_bot_core::{
    api::FeedbackQuery,
    feedback::{Feedback, FeedbackChat, FeedbackPicture, SealError},
    version::Software,
};
use lexe_crypto::{hpke, rng::SysRng};

use crate::{
    platform::{self, Platform},
    view::{ErrorKind, ErrorView},
};

/// The most pixels on a picture's longer side, as sent.
const MAX_SIDE: u32 = 2560;
/// The most bytes of a picture sent as a PNG.
const MAX_KEPT: usize = 1 << 20;
/// The quality of a picture made a JPEG.
const QUALITY: u8 = 85;
/// The most pixels decoded.
const MAX_DECODE: u64 = 32_000_000;
/// The most bytes of decoded pixels, and of a decoder's own buffers: four a
/// pixel, as 8-bit RGBA takes, for each pixel it may decode.
const MAX_DECODE_BYTES: u64 = MAX_DECODE * 4;

/// What a person sends, as they wrote it, before its pictures are encoded.
pub(crate) struct Draft {
    text: String,
    /// Each picture's file, in the order added.
    pictures: Vec<Vec<u8>>,
    chat: Option<FeedbackChat>,
}

/// A sealed feedback, and what it holds as the backend hears it.
pub(crate) struct Sealed {
    pub query: FeedbackQuery,
    pub data: Vec<u8>,
}

impl Draft {
    /// A draft of `text` and `pictures`, each a picture's file, with `chat`
    /// if they included it, within [`Feedback`]'s limits. Refused with
    /// neither text nor picture.
    pub(crate) fn new(
        text: String,
        pictures: Vec<Vec<u8>>,
        chat: Option<FeedbackChat>,
    ) -> Result<Self, ErrorView> {
        if text.chars().count() > Feedback::MAX_CHARS {
            let msg = "What you wrote is over 10,000 characters.";
            return Err(ErrorView::new(ErrorKind::Other, msg));
        }
        if pictures.len() > Feedback::MAX_PICTURES {
            let msg = "You can add up to 20 screenshots.";
            return Err(ErrorView::new(ErrorKind::TooLarge, msg));
        }
        if text.trim().is_empty() && pictures.is_empty() {
            let msg = "Write something or add a screenshot.";
            return Err(ErrorView::new(ErrorKind::Other, msg));
        }
        Ok(Self {
            text,
            pictures,
            chat,
        })
    }

    /// It as feedback from `software`, sealed to `key`, which prod lacks
    /// until its key pair is made. Each picture is encoded where it holds up
    /// no task, letting the platform's other work run between them, as the
    /// web's renders where they are encoded.
    pub(crate) async fn seal(
        self,
        platform: &dyn Platform,
        software: Software,
        key: Option<hpke::PublicKey>,
    ) -> Result<Sealed, ErrorView> {
        let key = key.ok_or_else(|| {
            let msg = "Sending feedback isn't ready yet. Write to \
                       support@lexe.bot instead.";
            ErrorView::new(ErrorKind::Other, msg)
        })?;

        let mut pictures = Vec::with_capacity(self.pictures.len());
        for (place, data) in (1..).zip(self.pictures) {
            let encoded =
                platform::blocking(platform, move || encode(&data, place))
                    .await;
            pictures.push(encoded.ok_or_else(not_sent)??);
            platform.yield_now().await;
        }

        let query = FeedbackQuery {
            pictures: u32::try_from(pictures.len()).expect("At most 20"),
            chat: self.chat.is_some(),
        };
        let feedback = Feedback {
            text: self.text,
            software,
            chat: self.chat,
            pictures,
        };
        let seal = move || feedback.seal(&mut SysRng::new(), &key);
        match platform::blocking(platform, seal).await {
            Some(Ok(data)) => Ok(Sealed { query, data }),
            Some(Err(SealError::TooLong(_))) => Err(too_large(query)),
            Some(Err(SealError::Key)) | None => Err(not_sent()),
        }
    }
}

/// A failure to send that nothing explains better.
pub(crate) fn not_sent() -> ErrorView {
    let msg = "Couldn't send. Nothing was lost; try again.";
    ErrorView::new(ErrorKind::Network, msg)
}

/// A feedback too large to send, sealed, saying what to leave out of what
/// `query` says it holds. Its text alone always fits.
pub(crate) fn too_large(query: FeedbackQuery) -> ErrorView {
    let msg = match (query.pictures > 0, query.chat) {
        (true, true) =>
            "This is too large to send. Remove some screenshots, \
                         or leave the chat out.",
        (false, true) =>
            "This chat is too large to send. Leave it out and \
                          say what happened.",
        (_, false) => "This is too large to send. Remove some screenshots.",
    };
    ErrorView::new(ErrorKind::TooLarge, msg)
}

/// Picture file `data`, the draft's `place`th from 1, encoded anew from its
/// pixels, as the rules above say. Refused by its place if it isn't a
/// picture that is read.
fn encode(data: &[u8], place: u32) -> Result<FeedbackPicture, ErrorView> {
    let unread = || {
        let msg = format!(
            "Couldn't read screenshot {place} as a picture. Remove it and try \
             again."
        );
        ErrorView::new(ErrorKind::Other, msg)
    };
    let too_many_pixels = || {
        let msg = format!(
            "Screenshot {place} is too large to send. Remove it and try again."
        );
        ErrorView::new(ErrorKind::TooLarge, msg)
    };
    let format = match image::guess_format(data) {
        Ok(
            format @ (ImageFormat::Gif
            | ImageFormat::Jpeg
            | ImageFormat::Png
            | ImageFormat::WebP),
        ) => format,
        _ => return Err(unread()),
    };
    let reader = || ImageReader::with_format(Cursor::new(data), format);

    // The size its header gives, before anything is decoded.
    let mut header = reader();
    header.no_limits();
    let (width, height) = header.into_dimensions().map_err(|_| unread())?;
    if u64::from(width) * u64::from(height) > MAX_DECODE {
        return Err(too_many_pixels());
    }

    let decoded = {
        let mut reader = reader();
        reader.limits(helpers::limits());
        let mut decoder = reader.into_decoder().map_err(|_| unread())?;
        // `from_decoder` allocates the whole picture without the limits.
        if decoder.total_bytes() > MAX_DECODE_BYTES {
            return Err(too_many_pixels());
        }
        let orientation = decoder.orientation().map_err(|_| unread())?;
        let mut decoded =
            DynamicImage::from_decoder(decoder).map_err(|e| match e {
                ImageError::Limits(_) => too_many_pixels(),
                _ => unread(),
            })?;
        decoded.apply_orientation(orientation);
        decoded
    };

    // A PNG stays one, its text sharp, if it is small enough as one.
    let (width, height) = (decoded.width(), decoded.height());
    if format == ImageFormat::Png && width.max(height) <= MAX_SIDE {
        let mut png = Vec::new();
        decoded
            .write_with_encoder(PngEncoder::new(&mut png))
            .map_err(|_| unread())?;
        if png.len() <= MAX_KEPT {
            return Ok(FeedbackPicture {
                name: format!("screenshot-{place}.png"),
                media_type: "image/png".to_owned(),
                data: png,
            });
        }
    }

    let (fit_width, fit_height) = helpers::fit(width, height);
    let fitted = match (fit_width, fit_height) == (width, height) {
        true => decoded,
        false => decoded.thumbnail_exact(fit_width, fit_height),
    };
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
        .encode_image(&helpers::flatten(fitted))
        .map_err(|_| unread())?;
    Ok(FeedbackPicture {
        name: format!("screenshot-{place}.jpg"),
        media_type: "image/jpeg".to_owned(),
        data: jpeg,
    })
}

mod helpers {
    use super::*;

    /// What a decoder may allocate for its own buffers: [`MAX_DECODE_BYTES`].
    pub(super) fn limits() -> Limits {
        let mut limits = Limits::default();
        limits.max_alloc = Some(MAX_DECODE_BYTES);
        limits
    }

    /// The size `width` by `height` shrinks to, its longer side at most
    /// [`MAX_SIDE`], keeping its shape.
    pub(super) fn fit(width: u32, height: u32) -> (u32, u32) {
        let longer = width.max(height);
        if longer <= MAX_SIDE {
            return (width, height);
        }
        let scaled = |side: u32| {
            let side =
                u64::from(side) * u64::from(MAX_SIDE) / u64::from(longer);
            u32::try_from(side).expect("At most MAX_SIDE").max(1)
        };
        (scaled(width), scaled(height))
    }

    /// `image` without its alpha, laid over white.
    pub(super) fn flatten(image: DynamicImage) -> RgbImage {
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test {
    use image::{
        ExtendedColorType, ImageEncoder, Rgba, RgbaImage,
        codecs::{jpeg::JpegDecoder, webp::WebPEncoder},
    };
    use lexe_bot_core::{
        feedback::MAX_SEALED_LEN,
        ids::{ChatId, ModelId},
    };
    use lexe_byte_array::ByteArray;
    use tokio::runtime::Handle;

    use super::*;
    use crate::platform::native::NativePlatform;

    /// A PNG of `width` by `height`, each pixel `pixel(x, y)`.
    fn png(width: u32, height: u32, pixel: fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let image = RgbaImage::from_fn(width, height, |x, y| Rgba(pixel(x, y)));
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&image, width, height, ExtendedColorType::Rgba8)
            .unwrap();
        png
    }

    fn gray(_: u32, _: u32) -> [u8; 4] {
        [90, 90, 90, 255]
    }

    /// Noise, which barely compresses.
    fn noise(x: u32, y: u32) -> [u8; 4] {
        let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503))
            .wrapping_mul(2_246_822_519);
        let [r, g, b, _] = n.to_le_bytes();
        [r, g, b, 255]
    }

    fn size(picture: &FeedbackPicture) -> (u32, u32) {
        let image = image::load_from_memory(&picture.data).unwrap();
        (image.width(), image.height())
    }

    /// The pixels of picture file `data`.
    fn pixels(data: &[u8]) -> RgbaImage {
        image::load_from_memory(data).unwrap().into_rgba8()
    }

    /// Whether `data` holds `bytes`.
    fn holds(data: &[u8], bytes: &[u8]) -> bool {
        data.windows(bytes.len()).any(|w| w == bytes)
    }

    fn chat() -> FeedbackChat {
        FeedbackChat {
            id: ChatId::from_array([4; 16]),
            title: "Plan a trip".to_owned(),
            model: Some(ModelId("lexe/fast".to_owned())),
            export: "# Plan a trip".to_owned(),
        }
    }

    /// EXIF that says a picture is turned a quarter clockwise and was taken
    /// in the north.
    fn exif() -> Vec<u8> {
        // A little-endian TIFF header; its first IFD, of two entries: the
        // orientation (0x112), one short, 6, and where the GPS IFD is
        // (0x8825), one long; then the GPS IFD, of one entry: the latitude's
        // reference (1), two ASCII bytes, "N".
        let entry = |tag: u16, kind: u16, count: u32, value: [u8; 4]| {
            let (tag, kind) = (tag.to_le_bytes(), kind.to_le_bytes());
            [&tag[..], &kind, &count.to_le_bytes(), &value].concat()
        };
        let gps_ifd = 8_u32 + 2 + 2 * 12 + 4;
        [
            &b"II*\0"[..],
            &8_u32.to_le_bytes(),
            &2_u16.to_le_bytes(),
            &entry(0x112, 3, 1, [6, 0, 0, 0]),
            &entry(0x8825, 4, 1, gps_ifd.to_le_bytes()),
            &0_u32.to_le_bytes(),
            &1_u16.to_le_bytes(),
            &entry(1, 2, 2, *b"N\0\0\0"),
            &0_u32.to_le_bytes(),
        ]
        .concat()
    }

    /// An XMP packet, which can name a place as EXIF does.
    const XMP: &[u8] = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF><rdf:\
                         Description photoshop:City=\"Lisbon\"/></rdf:RDF>\
                         </x:xmpmeta>";

    /// A JPEG of `width` by `height` with [`exif`].
    fn photo(width: u32, height: u32) -> Vec<u8> {
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new(&mut jpeg);
        encoder.set_exif_metadata(exif()).unwrap();
        RgbImage::new(width, height)
            .write_with_encoder(encoder)
            .unwrap();
        jpeg
    }

    /// A PNG chunk of `kind` holding `data`.
    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let crc = {
            let mut crc = !0_u32;
            for &byte in kind.iter().chain(data) {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
                }
            }
            !crc
        };
        let len = u32::try_from(data.len()).unwrap();
        [&len.to_be_bytes()[..], kind, data, &crc.to_be_bytes()].concat()
    }

    /// PNG `png` with `before` after its header and `after` after its pixels.
    fn png_with(png: &[u8], before: &[u8], after: &[u8]) -> Vec<u8> {
        // The signature and IHDR, then IDAT, then the 12 bytes of IEND.
        let (head, rest) = png.split_at(8 + 4 + 4 + 13 + 4);
        let (pixels, end) = rest.split_at(rest.len() - 12);
        [head, before, pixels, after, end].concat()
    }

    #[test]
    fn keeps_a_small_png_a_png() {
        let data = png(MAX_SIDE, 900, gray);
        let sent = encode(&data, 1).unwrap();
        assert_eq!(sent.name, "screenshot-1.png");
        assert_eq!(sent.media_type, "image/png");
        assert_eq!(pixels(&sent.data), pixels(&data));
    }

    #[test]
    fn shrinks_a_large_picture_to_a_jpeg() {
        let sent = encode(&png(2 * MAX_SIDE, 1001, gray), 2).unwrap();
        assert_eq!(sent.name, "screenshot-2.jpg");
        assert_eq!(sent.media_type, "image/jpeg");
        assert_eq!(size(&sent), (MAX_SIDE, 500));

        let tall = encode(&png(10, 3000, gray), 1).unwrap();
        assert_eq!(tall.name, "screenshot-1.jpg");
        assert_eq!(size(&tall), (8, MAX_SIDE));
    }

    #[test]
    fn makes_a_heavy_png_a_jpeg() {
        let data = png(1000, 400, noise);
        assert!(data.len() > MAX_KEPT);
        let sent = encode(&data, 1).unwrap();
        assert_eq!(sent.name, "screenshot-1.jpg");
        assert_eq!(size(&sent), (1000, 400));
    }

    /// A JPEG, a GIF or a WebP is made a JPEG, however small.
    #[test]
    fn makes_any_other_picture_a_jpeg() {
        let image =
            DynamicImage::from(RgbImage::from_pixel(30, 10, Rgb([90; 3])));
        for format in [ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP] {
            let mut data = Cursor::new(Vec::new());
            image.write_to(&mut data, format).unwrap();
            let sent = encode(data.get_ref(), 3).unwrap();
            assert_eq!(sent.name, "screenshot-3.jpg", "{format:?}");
            assert_eq!(sent.media_type, "image/jpeg");
            assert_eq!(size(&sent), (30, 10));
        }
    }

    /// A photo's EXIF orientation is applied before it is shrunk.
    #[test]
    fn turns_a_photo_upright() {
        let sent = encode(&photo(3000, 10), 1).unwrap();
        assert_eq!(size(&sent), (8, MAX_SIDE));
    }

    /// A photo's EXIF, which can say where it was taken, is never sent,
    /// however small the photo: it is made a JPEG with none, upright.
    #[test]
    fn sends_no_exif() {
        let data = photo(30, 10);
        assert!(holds(&data, &exif()));
        let sent = encode(&data, 1).unwrap();
        assert_eq!(sent.name, "screenshot-1.jpg");
        assert_eq!(size(&sent), (10, 30));
        let mut decoder = JpegDecoder::new(Cursor::new(&sent.data)).unwrap();
        assert_eq!(decoder.exif_metadata().unwrap(), None);
        assert!(!holds(&sent.data, b"Exif"));
        assert!(!holds(&sent.data, &exif()));
    }

    /// A PNG's EXIF after its pixels, which its decoder doesn't read, its
    /// XMP and its text all stay behind, though it stays a PNG.
    #[test]
    fn sends_none_of_a_pngs_chunks() {
        let data = png(30, 10, gray);
        let text = b"Comment\0Taken at home";
        let mut xmp = b"XML:com.adobe.xmp\0\0\0\0\0".to_vec();
        xmp.extend_from_slice(XMP);
        let cases = [
            (png_with(&data, &[], &chunk(b"eXIf", &exif())), exif()),
            (png_with(&data, &chunk(b"iTXt", &xmp), &[]), XMP.to_vec()),
            (png_with(&data, &chunk(b"tEXt", text), &[]), text.to_vec()),
        ];
        for (data, metadata) in cases {
            assert!(holds(&data, &metadata));
            let sent = encode(&data, 1).unwrap();
            assert_eq!(sent.name, "screenshot-1.png");
            assert_eq!(pixels(&sent.data), pixels(&png(30, 10, gray)));
            for kind in [b"eXIf", b"iTXt", b"tEXt", b"zTXt"] {
                assert!(!holds(&sent.data, kind));
            }
            assert!(!holds(&sent.data, &metadata));
        }
    }

    /// A WebP's EXIF stays behind, its orientation applied.
    #[test]
    fn sends_no_exif_of_a_webp() {
        let mut data = Vec::new();
        let mut encoder = WebPEncoder::new_lossless(&mut data);
        encoder.set_exif_metadata(exif()).unwrap();
        RgbaImage::from_fn(30, 10, |x, y| Rgba(gray(x, y)))
            .write_with_encoder(encoder)
            .unwrap();
        assert!(holds(&data, b"EXIF") && holds(&data, &exif()));
        let sent = encode(&data, 1).unwrap();
        assert_eq!(size(&sent), (10, 30));
        assert!(!holds(&sent.data, b"Exif"));
        assert!(!holds(&sent.data, &exif()));
    }

    /// A JPEG's XMP, in its APP1 segment, stays behind.
    #[test]
    fn sends_no_xmp_of_a_jpeg() {
        let mut jpeg = Vec::new();
        JpegEncoder::new(&mut jpeg)
            .encode_image(&RgbImage::new(30, 10))
            .unwrap();
        let app1 = [&b"http://ns.adobe.com/xap/1.0/\0"[..], XMP].concat();
        let len = u16::try_from(app1.len() + 2).unwrap().to_be_bytes();
        let data =
            [&jpeg[..2], &[0xFF, 0xE1], &len, &app1, &jpeg[2..]].concat();
        let sent = encode(&data, 1).unwrap();
        assert_eq!(size(&sent), (30, 10));
        assert!(!holds(&sent.data, b"ns.adobe.com"));
        assert!(!holds(&sent.data, XMP));
    }

    /// A JPEG with two EXIF segments, as macOS's `sips` adds its own after
    /// a camera's, is turned by the last, the only one its decoder reads:
    /// here none, so the first's quarter turn isn't applied. Neither is sent.
    #[test]
    fn turns_a_jpeg_by_its_last_exif() {
        let photo = photo(30, 10);
        // A second EXIF segment, a TIFF header and an empty IFD, after the
        // first.
        let tiff = [&b"II*\0"[..], &8_u32.to_le_bytes(), &[0; 6]].concat();
        let app1 = [&b"Exif\0\0"[..], &tiff].concat();
        let len = u16::try_from(app1.len() + 2).unwrap().to_be_bytes();
        // Past the first APP1 segment: its marker, then its length, which
        // counts itself.
        let at = photo.windows(2).position(|w| w == [0xFF, 0xE1]).unwrap();
        let first_len = u16::from_be_bytes([photo[at + 2], photo[at + 3]]);
        let end = at + 2 + usize::from(first_len);
        let data =
            [&photo[..end], &[0xFF, 0xE1], &len, &app1, &photo[end..]].concat();
        assert!(holds(&data, &exif()));

        let mut decoder = JpegDecoder::new(Cursor::new(&data)).unwrap();
        assert_eq!(decoder.exif_metadata().unwrap(), Some(tiff));
        let sent = encode(&data, 1).unwrap();
        assert_eq!(size(&sent), (30, 10));
        assert!(!holds(&sent.data, b"Exif"));
        assert!(!holds(&sent.data, &exif()));
    }

    #[test]
    fn lays_alpha_over_white() {
        let sent = encode(&png(3000, 10, |_, _| [0; 4]), 1).unwrap();
        let pixel = pixels(&sent.data).get_pixel(5, 2).0;
        assert!(pixel[..3].iter().all(|c| *c > 245), "{pixel:?}");
    }

    #[test]
    fn refuses_what_it_cant_read() {
        let unread = |place: u32| {
            format!(
                "Couldn't read screenshot {place} as a picture. Remove it and \
                 try again."
            )
        };
        let err = encode(b"Notes", 1).unwrap_err();
        assert_eq!(err.message, unread(1));

        let cut = &png(10, 10, gray)[..20];
        let err = encode(cut, 2).unwrap_err();
        assert_eq!(err.message, unread(2));

        // A JPEG whose frame says it is 8,000 pixels square, which isn't
        // decoded.
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
            .encode_image(&RgbImage::new(8, 8))
            .unwrap();
        let frame = jpeg.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        jpeg[frame + 5..frame + 9].copy_from_slice(&[0x1F, 0x40, 0x1F, 0x40]);
        let err = encode(&jpeg, 3).unwrap_err();
        let msg = "Screenshot 3 is too large to send. Remove it and try again.";
        assert_eq!(
            (err.kind, err.message.as_str()),
            (ErrorKind::TooLarge, msg)
        );
    }

    #[test]
    fn refuses_a_picture_too_heavy_to_decode() {
        // A 16-bit RGBA PNG whose header says 5,600 pixels square: few
        // enough pixels, but eight bytes each. Its one pixel of data would
        // fail to decode, so only the check before decoding refuses it.
        let side = 5600_u32;
        assert!(u64::from(side * side) <= MAX_DECODE);
        assert!(u64::from(side * side) * 8 > MAX_DECODE_BYTES);
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&[0; 8], 1, 1, ExtendedColorType::Rgba16)
            .unwrap();
        let header = [
            &side.to_be_bytes()[..],
            &side.to_be_bytes(),
            // 16 bits, RGBA, then the usual compression, filter and
            // interlace.
            &[16, 6, 0, 0, 0],
        ]
        .concat();
        let png =
            [&png[..8], &chunk(b"IHDR", &header), &png[8 + 25..]].concat();

        let err = encode(&png, 4).unwrap_err();
        let msg = "Screenshot 4 is too large to send. Remove it and try again.";
        assert_eq!(
            (err.kind, err.message.as_str()),
            (ErrorKind::TooLarge, msg)
        );
    }

    #[test]
    fn drafts_within_limits() {
        let text = |n: usize| "é".repeat(n);
        let pictures = |n: usize| vec![Vec::new(); n];
        assert!(Draft::new(text(10_000), Vec::new(), None).is_ok());
        assert!(Draft::new(String::new(), pictures(20), None).is_ok());

        let err = Draft::new(text(10_001), Vec::new(), None).err().unwrap();
        assert_eq!(err.message, "What you wrote is over 10,000 characters.");
        let err = Draft::new(String::new(), pictures(21), None).err().unwrap();
        assert_eq!(err.kind, ErrorKind::TooLarge);
        let err = Draft::new(" \n".to_owned(), Vec::new(), Some(chat()));
        let msg = "Write something or add a screenshot.";
        assert_eq!(err.err().unwrap().message, msg);
    }

    #[tokio::test]
    async fn seals_to_the_key() {
        let platform = NativePlatform::new(Handle::current());
        let key = hpke::KeyPair::from_seed(&[3; 32]);
        let small = png(10, 10, noise);
        let pictures = vec![small.clone(), png(5000, 10, gray)];
        let draft = Draft::new("It froze".to_owned(), pictures, Some(chat()));
        let software = Software::this_build(Software::WEB, "web");
        let sealed = draft
            .unwrap()
            .seal(&platform, software.clone(), Some(*key.public_key()))
            .await
            .unwrap();
        let query = FeedbackQuery {
            pictures: 2,
            chat: true,
        };
        assert_eq!(sealed.query, query);

        let feedback = Feedback::open(&key, &sealed.data).unwrap();
        assert_eq!(feedback.text, "It froze");
        assert_eq!(feedback.software, software);
        assert_eq!(feedback.chat, Some(chat()));
        let [first, second] = &feedback.pictures[..] else {
            panic!("Two pictures");
        };
        assert_eq!(first.name, "screenshot-1.png");
        assert_eq!(pixels(&first.data), pixels(&small));
        assert_eq!(second.name, "screenshot-2.jpg");
        assert_eq!(size(second), (MAX_SIDE, 5));
    }

    #[tokio::test]
    async fn refuses_without_a_key_or_room() {
        let platform = NativePlatform::new(Handle::current());
        let software = Software::this_build(Software::WEB, "web");
        let draft = || Draft::new("Hi".to_owned(), Vec::new(), None).unwrap();
        let err = draft()
            .seal(&platform, software.clone(), None)
            .await
            .err()
            .unwrap();
        let msg = "Sending feedback isn't ready yet. Write to support@lexe.bot \
                   instead.";
        assert_eq!(err.message, msg);

        // Too large, it says what to leave out of what it holds.
        let key = *hpke::KeyPair::from_seed(&[3; 32]).public_key();
        let mut chat = chat();
        chat.export = "a".repeat(MAX_SEALED_LEN);
        for pictures in [Vec::new(), vec![png(10, 10, gray)]] {
            let query = FeedbackQuery {
                pictures: u32::try_from(pictures.len()).unwrap(),
                chat: true,
            };
            let draft =
                Draft::new("Hi".to_owned(), pictures, Some(chat.clone()));
            let err = draft
                .unwrap()
                .seal(&platform, software.clone(), Some(key))
                .await
                .err()
                .unwrap();
            assert_eq!(err, too_large(query));
        }
        let words = |pictures, chat| {
            too_large(FeedbackQuery { pictures, chat }).message
        };
        assert_eq!(
            words(3, false),
            "This is too large to send. Remove some screenshots."
        );
        assert_eq!(
            words(0, true),
            "This chat is too large to send. Leave it out and say what \
             happened."
        );
        assert_eq!(
            words(3, true),
            "This is too large to send. Remove some screenshots, or leave the \
             chat out."
        );
    }
}
