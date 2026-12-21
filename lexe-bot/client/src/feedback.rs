//! Feedback, as [`Client::send_feedback`](crate::client::Client::send_feedback)
//! sends it: each picture shrunk, then the whole sealed to the environment's
//! feedback key, for the backend and the fake alike.
//!
//! - A picture over [`MAX_SIDE`] pixels on its longer side is shrunk to it, and
//!   one over [`MAX_KEPT`] bytes, shrunk or not, is made a JPEG of quality
//!   [`QUALITY`], its alpha laid over white and its EXIF orientation applied.
//!   Any other is sent as it is.
//! - Only JPEG, PNG, GIF and WebP pictures are read. One whose header says it
//!   is over [`MAX_DECODE`] pixels isn't decoded, nor one that would take over
//!   [`MAX_DECODE_BYTES`] decoded.

use std::{io::Cursor, path::Path};

use image::{
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits,
    Rgb, RgbImage, codecs::jpeg::JpegEncoder,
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
/// The most bytes of a picture sent as it is.
const MAX_KEPT: usize = 1 << 20;
/// The quality of a picture made a JPEG.
const QUALITY: u8 = 85;
/// The most pixels decoded.
const MAX_DECODE: u64 = 32_000_000;
/// The most bytes a decode allocates: four a pixel, as 8-bit RGBA takes,
/// for each pixel it may decode.
const MAX_DECODE_BYTES: u64 = MAX_DECODE * 4;

/// What a person sends, as they wrote it, before its pictures are shrunk.
pub(crate) struct Draft {
    text: String,
    pictures: Vec<FeedbackPicture>,
    chat: Option<FeedbackChat>,
}

/// A sealed feedback, and what it holds as the backend hears it.
pub(crate) struct Sealed {
    pub query: FeedbackQuery,
    pub data: Vec<u8>,
}

impl Draft {
    /// A draft of `text` and `pictures`, with `chat` if they included it,
    /// within [`Feedback`]'s limits. Refused with neither text nor picture.
    pub(crate) fn new(
        text: String,
        pictures: Vec<FeedbackPicture>,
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
    /// until its key pair is made. Each picture is shrunk where it holds up
    /// no task, letting the platform's other work run between them, as the
    /// web's renders where they are shrunk.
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
        for picture in self.pictures {
            let shrunk =
                platform::blocking(platform, move || shrink(picture)).await;
            pictures.push(shrunk.ok_or_else(not_sent)??);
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
            Some(Err(SealError::TooLong(_))) => Err(too_large()),
            Some(Err(SealError::Key)) | None => Err(not_sent()),
        }
    }
}

/// A failure to send that nothing explains better.
pub(crate) fn not_sent() -> ErrorView {
    let msg = "Couldn't send. Nothing was lost; try again.";
    ErrorView::new(ErrorKind::Network, msg)
}

/// A feedback too large to send, sealed.
pub(crate) fn too_large() -> ErrorView {
    let msg = "Too large to send. Remove a few screenshots.";
    ErrorView::new(ErrorKind::TooLarge, msg)
}

/// `picture` as it is sent: shrunk or made a JPEG, if the rules above say
/// so. Refused by its name if it isn't a picture that is read.
fn shrink(picture: FeedbackPicture) -> Result<FeedbackPicture, ErrorView> {
    let FeedbackPicture { name, data, .. } = picture;
    let unread = || {
        let msg = format!(
            "Couldn't read {name} as a picture. Remove it and try again."
        );
        ErrorView::new(ErrorKind::Other, msg)
    };
    let too_many_pixels = || {
        let msg =
            format!("{name} is too large to send. Remove it and try again.");
        ErrorView::new(ErrorKind::TooLarge, msg)
    };
    let format = match image::guess_format(&data) {
        Ok(
            format @ (ImageFormat::Gif
            | ImageFormat::Jpeg
            | ImageFormat::Png
            | ImageFormat::WebP),
        ) => format,
        _ => return Err(unread()),
    };
    let reader = || ImageReader::with_format(Cursor::new(&data), format);

    // The size its header gives, before anything is decoded.
    let mut header = reader();
    header.no_limits();
    let (width, height) = header.into_dimensions().map_err(|_| unread())?;
    if u64::from(width) * u64::from(height) > MAX_DECODE {
        return Err(too_many_pixels());
    }
    if width.max(height) <= MAX_SIDE && data.len() <= MAX_KEPT {
        let media_type = format.to_mime_type().to_owned();
        return Ok(FeedbackPicture {
            name,
            media_type,
            data,
        });
    }

    let decoded = {
        let mut reader = reader();
        reader.limits(helpers::limits());
        let mut decoder = reader.into_decoder().map_err(|_| unread())?;
        let orientation = decoder.orientation().map_err(|_| unread())?;
        let mut decoded =
            DynamicImage::from_decoder(decoder).map_err(|e| match e {
                ImageError::Limits(_) => too_many_pixels(),
                _ => unread(),
            })?;
        decoded.apply_orientation(orientation);
        decoded
    };
    let (fit_width, fit_height) =
        helpers::fit(decoded.width(), decoded.height());
    let fitted =
        match (fit_width, fit_height) == (decoded.width(), decoded.height()) {
            true => decoded,
            false => decoded.thumbnail_exact(fit_width, fit_height),
        };
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
        .encode_image(&helpers::flatten(fitted))
        .map_err(|_| unread())?;
    let name = Path::new(&name).with_extension("jpg");
    Ok(FeedbackPicture {
        name: name.to_string_lossy().into_owned(),
        media_type: "image/jpeg".to_owned(),
        data: jpeg,
    })
}

mod helpers {
    use super::*;

    /// What a decode may allocate: [`MAX_DECODE_BYTES`].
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
        codecs::png::PngEncoder,
    };
    use lexe_bot_core::{
        feedback::MAX_SEALED_LEN,
        ids::{ChatId, ModelId},
    };
    use lexe_byte_array::ByteArray;
    use tokio::runtime::Handle;

    use super::*;
    use crate::platform::native::NativePlatform;

    fn picture(name: &str, data: Vec<u8>) -> FeedbackPicture {
        FeedbackPicture {
            name: name.to_owned(),
            media_type: "image/jpeg".to_owned(),
            data,
        }
    }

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

    fn chat() -> FeedbackChat {
        FeedbackChat {
            id: ChatId::from_array([4; 16]),
            title: "Plan a trip".to_owned(),
            model: Some(ModelId("lexe/fast".to_owned())),
            export: "# Plan a trip".to_owned(),
        }
    }

    #[test]
    fn sends_a_small_picture_as_it_is() {
        // Labelled a JPEG, sent as the PNG it is.
        let data = png(MAX_SIDE, 900, gray);
        let sent = shrink(picture("shot.png", data.clone())).unwrap();
        let media_type = "image/png".to_owned();
        let name = "shot.png".to_owned();
        let expected = FeedbackPicture {
            name,
            media_type,
            data,
        };
        assert_eq!(sent, expected);
    }

    #[test]
    fn shrinks_a_large_picture_to_a_jpeg() {
        let data = png(2 * MAX_SIDE, 1001, gray);
        let sent = shrink(picture("wide shot.png", data)).unwrap();
        assert_eq!(sent.name, "wide shot.jpg");
        assert_eq!(sent.media_type, "image/jpeg");
        assert_eq!(size(&sent), (MAX_SIDE, 500));

        let tall = shrink(picture("tall", png(10, 3000, gray))).unwrap();
        assert_eq!(tall.name, "tall.jpg");
        assert_eq!(size(&tall), (8, MAX_SIDE));
    }

    #[test]
    fn makes_a_heavy_picture_a_jpeg() {
        let data = png(1000, 400, noise);
        assert!(data.len() > MAX_KEPT);
        let sent = shrink(picture("noise.png", data)).unwrap();
        assert_eq!(sent.name, "noise.jpg");
        assert_eq!(size(&sent), (1000, 400));
    }

    /// A photo's EXIF orientation is applied before it is shrunk, as the
    /// JPEG it becomes carries no EXIF.
    #[test]
    fn turns_a_photo_upright() {
        // A little-endian TIFF header, then an IFD of one entry: the
        // orientation (0x112), one short, 6: turned a quarter clockwise.
        let exif = [
            &b"II*\0"[..],
            &8_u32.to_le_bytes(),
            &1_u16.to_le_bytes(),
            &0x112_u16.to_le_bytes(),
            &3_u16.to_le_bytes(),
            &1_u32.to_le_bytes(),
            &[6, 0, 0, 0],
            &0_u32.to_le_bytes(),
        ]
        .concat();
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new(&mut jpeg);
        encoder.set_exif_metadata(exif).unwrap();
        RgbImage::new(3000, 10).write_with_encoder(encoder).unwrap();

        let sent = shrink(picture("photo.jpg", jpeg)).unwrap();
        assert_eq!(size(&sent), (8, MAX_SIDE));
    }

    #[test]
    fn lays_alpha_over_white() {
        let sent = shrink(picture("clear.png", png(3000, 10, |_, _| [0; 4])));
        let image = image::load_from_memory(&sent.unwrap().data).unwrap();
        let pixel = image.to_rgb8().get_pixel(5, 2).0;
        assert!(pixel.iter().all(|c| *c > 245), "{pixel:?}");
    }

    #[test]
    fn refuses_what_it_cant_read() {
        let unread = |name: &str| {
            format!(
                "Couldn't read {name} as a picture. Remove it and try again."
            )
        };
        let err = shrink(picture("notes.txt", b"Notes".to_vec())).unwrap_err();
        assert_eq!(err.message, unread("notes.txt"));

        let cut = png(10, 10, gray)[..20].to_vec();
        let err = shrink(picture("cut.png", cut)).unwrap_err();
        assert_eq!(err.message, unread("cut.png"));

        // A JPEG whose frame says it is 8,000 pixels square, which isn't
        // decoded.
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
            .encode_image(&RgbImage::new(8, 8))
            .unwrap();
        let frame = jpeg.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        jpeg[frame + 5..frame + 9].copy_from_slice(&[0x1F, 0x40, 0x1F, 0x40]);
        let err = shrink(picture("huge.jpg", jpeg)).unwrap_err();
        let msg = "huge.jpg is too large to send. Remove it and try again.";
        assert_eq!(
            (err.kind, err.message.as_str()),
            (ErrorKind::TooLarge, msg)
        );
    }

    #[test]
    fn drafts_within_limits() {
        let text = |n: usize| "é".repeat(n);
        let pictures = |n: usize| vec![picture("a.png", Vec::new()); n];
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
        let pictures = vec![
            picture("small.png", small.clone()),
            picture("wide.png", png(5000, 10, gray)),
        ];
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
        assert_eq!((first.name.as_str(), &first.data), ("small.png", &small));
        assert_eq!(second.name, "wide.jpg");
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

        let mut chat = chat();
        chat.export = "a".repeat(MAX_SEALED_LEN);
        let draft =
            Draft::new("Hi".to_owned(), Vec::new(), Some(chat)).unwrap();
        let key = *hpke::KeyPair::from_seed(&[3; 32]).public_key();
        let err = draft
            .seal(&platform, software, Some(key))
            .await
            .err()
            .unwrap();
        assert_eq!(err, too_large());
    }
}
