//! The decoder's tests: streams made by hand for each message and each of
//! the module's promises, and sessions recorded from a real Xvnc, the
//! fixtures, for the rest.
//!
//! The fixtures, in `tests/rfb/`, are the server's side of sessions with
//! TigerVNC 1.15's Xvnc, run with a lexe.cloud desktop's flags, recorded by
//! [`record`]. Each has a PNG of the screen it ends on. So that all they
//! show is ours to publish, the desktop has no window manager, a plain
//! background and a cursor of our own, and shows a page of ours in
//! Chromium with a plasma image from ImageMagick.
//!
//! `window_dragged` moves Chromium's window, a 24-bit one. Xvnc sends a
//! move as a CopyRect only for a window drawn straight to the screen, but
//! the X server draws a 32-bit window, as GTK's are, to a pixmap of its own.
//! `progressive.jpg` is a progressive JPEG from ImageMagick.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]

use std::{
    collections::BTreeSet, path::PathBuf, sync::LazyLock, time::Duration,
};

use image::{GrayImage, ImageFormat, RgbImage};
use miniz_oxide::{
    MZFlush,
    deflate::{
        self,
        core::{CompressorOxide, create_comp_flags_from_zip_params},
    },
};
use proptest::prelude::*;
use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};

use super::*;

/// The fixtures, by name, and the kinds of rect each must paint.
const FIXTURES: [(&str, &[&str]); 4] = [
    ("first_frame", &["jpeg", "palette", "fill"]),
    ("typing", &["palette"]),
    ("window_dragged", &["copy_rect"]),
    ("resized", &["desktop_size"]),
];

/// Each fixture's stream and turns, read once for all the tests.
static RECORDINGS: LazyLock<Vec<(Vec<u8>, Vec<usize>)>> = LazyLock::new(|| {
    FIXTURES
        .into_iter()
        .map(|(name, _)| {
            let stream = read_fixture(name);
            let turns = Decoder::turns(&stream);
            (stream, turns)
        })
        .collect()
});

// --- Messages --- //

/// The decoder answers the greeting with the version, the security type
/// None and a shared ClientInit; then sets its pixel format and encodings
/// and asks for the whole screen. Its black, until the server paints it, is
/// no frame.
#[test]
fn greets_and_asks_for_the_whole_screen() {
    let mut decoder = Decoder::new();
    decoder.want_frame();
    assert!(decoder.take_output().is_empty());
    decoder.feed(&greeting(3, 2)).unwrap();

    let mut sent = b"RFB 003.008\n".to_vec();
    sent.extend([1, 1]);
    // SetPixelFormat: 32 bits, depth 24, little-endian true colour, 255 a
    // channel, red at bit 0, green at 8 and blue at 16.
    sent.extend([0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16]);
    sent.extend([0, 0, 0]);
    // SetEncodings: Tight, CopyRect, Raw, JPEG quality 2, DesktopSize and
    // LastRect.
    sent.extend([2, 0, 0, 6]);
    for encoding in [7_i32, 1, 0, -30, -223, -224] {
        sent.extend(encoding.to_be_bytes());
    }
    sent.extend([3, 0, 0, 0, 0, 0, 0, 3, 0, 2]);
    assert_eq!(decoder.take_output(), sent);
    assert_eq!(decoder.take_frame(), None);
}

/// The decoder asks for the next update only once the owner wants a frame
/// and the last update is applied whole; until then, it gives no frame.
#[test]
fn asks_for_an_update_once_wanted_and_the_last_applied() {
    let mut decoder = opened(2, 1);
    decoder.want_frame();
    assert!(decoder.take_output().is_empty());

    let update = update(&[fill(Rect::at(0, 0, 2, 1), [9, 8, 7])]);
    let (head, last) = update.split_at(update.len() - 1);
    decoder.feed(head).unwrap();
    assert_eq!(decoder.take_frame(), None);
    assert!(decoder.take_output().is_empty());
    decoder.feed(last).unwrap();
    assert_eq!(decoder.take_output(), [3, 1, 0, 0, 0, 0, 0, 2, 0, 1]);
    assert_eq!(
        decoder.take_frame().unwrap().pixels,
        [9, 8, 7, 255].repeat(2)
    );

    // Applied whole, but not wanted.
    decoder.feed(&update).unwrap();
    assert!(decoder.take_output().is_empty());
}

/// Raw rects paint their RGBX pixels; CopyRect copies a rect, overlapping
/// its source in any direction.
#[test]
fn paints_raw_and_copy_rects() {
    let mut decoder = opened(3, 3);
    let mut raw = header(Rect::at(0, 0, 2, 2), encoding::RAW);
    raw.extend([1, 1, 1, 0, 2, 2, 2, 0, 3, 3, 3, 0, 4, 4, 4, 0]);
    apply(&mut decoder, &[raw]).unwrap();
    assert_eq!(rows(&decoder), [[1, 2, 0], [3, 4, 0], [0, 0, 0]]);

    // Right, over itself in each row.
    let right = copy_rect(Rect::at(1, 0, 2, 2), 0, 0);
    apply(&mut decoder, &[right]).unwrap();
    assert_eq!(rows(&decoder), [[1, 1, 2], [3, 3, 4], [0, 0, 0]]);

    // Down, over its own bottom row, which must be read before it is written.
    let down = copy_rect(Rect::at(1, 1, 2, 2), 1, 0);
    apply(&mut decoder, &[down]).unwrap();
    assert_eq!(rows(&decoder), [[1, 1, 2], [3, 1, 2], [0, 3, 4]]);

    // Up and left, over its own top row.
    let up = copy_rect(Rect::at(0, 0, 2, 2), 1, 1);
    apply(&mut decoder, &[up]).unwrap();
    assert_eq!(rows(&decoder), [[1, 2, 2], [3, 4, 2], [0, 3, 4]]);
}

/// Tight paints a fill, and pixel data as is or through zlib, unfiltered
/// or by a palette of 2 colours or more, or by the gradient. Each zlib
/// stream keeps its dictionary from rect to rect until a bit resets it.
#[test]
fn paints_tight_rects() {
    let mut decoder = opened(4, 2);
    apply(&mut decoder, &[fill(Rect::at(0, 0, 4, 2), [5, 5, 5])]).unwrap();
    assert_eq!(rows(&decoder), [[5, 5, 5, 5], [5, 5, 5, 5]]);

    // Short data, as is.
    let mut short = tight(Rect::at(0, 0, 2, 1), 0x00);
    short.extend([1, 1, 1, 2, 2, 2]);
    apply(&mut decoder, &[short]).unwrap();
    assert_eq!(rows(&decoder)[0], [1, 2, 5, 5]);

    // Through stream 1, twice, then once more after a reset.
    let mut zlib = compressor();
    for (n, reset) in [(3, false), (4, false), (6, true)] {
        if reset {
            zlib.reset();
        }
        let mut rect = tight(Rect::at(0, 0, 4, 1), 0x10 | u8::from(reset) << 1);
        rect.extend(compressed(&mut zlib, &[n; 12]));
        apply(&mut decoder, &[rect]).unwrap();
        assert_eq!(rows(&decoder)[0], [n; 4]);
    }

    // A palette of 2 colours, a bit a pixel, each row to a whole byte.
    let mut palette = tight(Rect::at(0, 0, 4, 2), 0x40);
    palette.extend([1, 1, 7, 7, 7, 8, 8, 8, 0b1010_0000, 0b0110_1111]);
    apply(&mut decoder, &[palette]).unwrap();
    assert_eq!(rows(&decoder), [[8, 7, 8, 7], [7, 8, 8, 7]]);

    // A palette of 3, a byte a pixel.
    let mut palette = tight(Rect::at(1, 1, 3, 1), 0x40);
    palette.extend([1, 2, 1, 1, 1, 2, 2, 2, 3, 3, 3, 2, 0, 1]);
    apply(&mut decoder, &[palette]).unwrap();
    assert_eq!(rows(&decoder)[1], [7, 3, 1, 2]);

    // The gradient, through stream 2.
    let pixels = [[10, 20, 30], [40, 50, 60], [70, 80, 90], [5, 250, 128]];
    let mut gradient = tight(Rect::at(0, 0, 2, 2), 0x60);
    gradient.push(2);
    gradient.extend(compressed(&mut compressor(), &differences(&pixels, 2)));
    apply(&mut decoder, &[gradient]).unwrap();
    let screen = &decoder.screen.pixels;
    let at = |x: usize, y: usize| &screen[(y * 4 + x) * 4..][..3];
    let drawn = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
    assert_eq!(drawn, pixels.each_ref().map(|p| &p[..]));
}

/// Tight paints a JPEG the size of its rect.
#[test]
fn paints_a_tight_jpeg() {
    let mut decoder = opened(16, 8);
    let colour = [200, 40, 90];
    let mut rect = tight(Rect::at(0, 0, 16, 8), 0x90);
    rect.extend(with_length(&jpeg(16, 8, colour)));
    decoder.feed(&update(&[rect])).unwrap();
    let pixels = decoder.take_frame().unwrap().pixels;
    for pixel in pixels.chunks_exact(4) {
        let near = pixel[..3]
            .iter()
            .zip(colour)
            .all(|(&a, b)| a.abs_diff(b) <= 4);
        assert!(near && pixel[3] == 255, "{pixel:?}");
    }
}

/// DesktopSize gives a black screen of the new size, no frame until the
/// server paints it, and the next request asks for all of it.
#[test]
fn resizes_and_asks_for_the_whole_screen_again() {
    let mut decoder = opened(2, 2);
    let resize = header(Rect::at(0, 0, 5, 3), encoding::DESKTOP_SIZE);
    decoder.feed(&update(&[resize])).unwrap();
    assert_eq!(decoder.take_frame(), None);

    decoder.want_frame();
    assert_eq!(decoder.take_output(), [3, 0, 0, 0, 0, 0, 0, 5, 0, 3]);
    let row = fill(Rect::at(0, 1, 5, 1), [2, 2, 2]);
    decoder.feed(&update(&[row])).unwrap();
    let frame = decoder.take_frame().unwrap();
    assert_eq!((frame.width, frame.height), (5, 3));
    let mut pixels = BLACK.repeat(5);
    pixels.extend([2, 2, 2, 255].repeat(5));
    pixels.extend(BLACK.repeat(5));
    assert_eq!(frame.pixels, pixels);
}

/// An update may end early at a LastRect, as Xvnc's do, saying 65535
/// rects.
#[test]
fn ends_an_update_at_its_last_rect() {
    let mut decoder = opened(1, 1);
    let mut update = vec![0, 0, 0xff, 0xff];
    update.extend(fill(Rect::at(0, 0, 1, 1), [6, 6, 6]));
    update.extend(header(Rect::at(0, 0, 0, 0), encoding::LAST_RECT));
    update.push(message::BELL);
    decoder.feed(&update).unwrap();
    assert_eq!(decoder.take_frame().unwrap().pixels, [6, 6, 6, 255]);
    assert!(matches!(decoder.step, Step::Message));
}

/// Bell, SetColourMapEntries and ServerCutText are passed over.
#[test]
fn passes_over_the_other_messages() {
    let mut decoder = opened(1, 1);
    let mut stream = vec![message::BELL, message::SET_COLOUR_MAP_ENTRIES];
    stream.extend([0, 0, 0, 0, 2]);
    stream.extend([0; 12]);
    stream.extend([message::SERVER_CUT_TEXT, 0, 0, 0, 0, 0, 0, 5]);
    stream.extend(b"hello");
    stream.extend(update(&[fill(Rect::at(0, 0, 1, 1), [4, 4, 4])]));
    decoder.feed(&stream).unwrap();
    assert_eq!(decoder.take_frame().unwrap().pixels, [4, 4, 4, 255]);
}

// --- Promises --- //

/// Only RFB 3.8, and only the security type None.
#[test]
fn refuses_another_version_or_security() {
    let refused = |stream: &[u8]| Decoder::new().feed(stream).unwrap_err();
    assert_eq!(refused(b"RFB 003.003\n"), RfbError::Version);

    let mut stream = VERSION.to_vec();
    for (security, result) in
        [([1, 2], [0; 4]), ([0, 0], [0; 4]), ([1, 1], [0, 0, 0, 1])]
    {
        let mut stream = stream.clone();
        stream.extend(security);
        stream.extend(result);
        assert_eq!(refused(&stream), RfbError::Security);
    }
    stream.extend([2, 2, 1, 0, 0, 0, 0]);
    let mut decoder = Decoder::new();
    decoder.feed(&stream).unwrap();
}

/// A screen is 1 to 4096 pixels a side, as the server first gives it and
/// as it resizes it.
#[test]
fn refuses_a_screen_over_4096_pixels_a_side() {
    for (width, height) in [(4097, 1), (1, 4097), (0, 1), (u16::MAX, u16::MAX)]
    {
        let error = Decoder::new().feed(&greeting(width, height)).unwrap_err();
        assert_eq!(error, RfbError::ScreenSize { width, height });
    }
    let mut decoder = Decoder::new();
    decoder.want_frame();
    decoder.feed(&greeting(4096, 4096)).unwrap();

    let resize = header(Rect::at(0, 0, 4096, 4097), encoding::DESKTOP_SIZE);
    let error = decoder.feed(&update(&[resize])).unwrap_err();
    assert_eq!(
        error,
        RfbError::ScreenSize {
            width: 4096,
            height: 4097
        }
    );
}

/// Every rect lies inside the screen, a CopyRect's source too: a rect whose
/// `x + width` or `y + height` passes `u16::MAX` doesn't wrap back into it.
/// A Tight rect as wide as the screen lies inside it, past the 2048 pixels
/// the specification allows, as TigerVNC sends a fill.
#[test]
fn refuses_a_rect_outside_the_screen() {
    let outside = [
        header(Rect::at(3, 0, 2, 1), encoding::RAW),
        header(Rect::at(u16::MAX, 0, 2, 1), encoding::RAW),
        header(Rect::at(0, u16::MAX, 1, 2), encoding::RAW),
        copy_rect(Rect::at(0, 0, 2, 2), 3, 3),
        copy_rect(Rect::at(3, 3, 2, 2), 0, 0),
        fill(Rect::at(0, 4, 1, 1), [0; 3]),
    ];
    for rect in outside {
        let error = opened(4, 4).feed(&update(&[rect])).unwrap_err();
        assert_eq!(error, RfbError::OutsideScreen);
    }
    let wide = fill(Rect::at(0, 0, 4096, 1), [1; 3]);
    let mut decoder = opened(4096, 1);
    decoder.feed(&update(&[wide])).unwrap();
    assert!(
        decoder
            .screen
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&p| p == [1, 1, 1, 255])
    );
}

/// A zlib stream gives exactly the rect's data from all of its input: no
/// more, no less, and nothing that isn't zlib.
#[test]
fn caps_a_zlib_stream_by_its_rect() {
    let rect = Rect::at(0, 0, 4, 1);
    for data in [&[0; 13][..], &[0; 11], &[0; 4096]] {
        let mut stream = tight(rect, 0x00);
        stream.extend(compressed(&mut compressor(), data));
        let error = opened(4, 1).feed(&update(&[stream])).unwrap_err();
        assert_eq!(error, RfbError::Zlib);
    }
    let mut stream = tight(rect, 0x00);
    stream.extend(with_length(&[0x55; 20]));
    let error = opened(4, 1).feed(&update(&[stream])).unwrap_err();
    assert_eq!(error, RfbError::Zlib);
}

/// A JPEG is exactly its rect's size, and a JPEG.
#[test]
fn caps_a_jpeg_by_its_rect() {
    let colour = [1, 2, 3];
    for (jpeg, rect) in [
        (jpeg(16, 8, colour), Rect::at(0, 0, 8, 8)),
        (jpeg(16, 8, colour), Rect::at(0, 0, 16, 16)),
        (b"not a JPEG".to_vec(), Rect::at(0, 0, 16, 8)),
    ] {
        let mut stream = tight(rect, 0x90);
        stream.extend(with_length(&jpeg));
        let error = opened(16, 16).feed(&update(&[stream])).unwrap_err();
        assert_eq!(error, RfbError::Jpeg);
    }
}

/// A JPEG is sequential, so decoded in one pass, and of 3 components,
/// which give the rect's RGB: a progressive or grey JPEG is refused, though
/// each decodes on its own.
#[test]
fn refuses_a_progressive_or_grey_jpeg() {
    let progressive =
        std::fs::read(fixture_path("progressive", "jpg")).unwrap();
    let mut grey = std::io::Cursor::new(Vec::new());
    GrayImage::from_pixel(16, 8, image::Luma([90]))
        .write_to(&mut grey, ImageFormat::Jpeg)
        .unwrap();
    for jpeg in [progressive, grey.into_inner()] {
        JpegDecoder::new(ZCursor::new(&jpeg)).decode().unwrap();
        let mut stream = tight(Rect::at(0, 0, 16, 8), 0x90);
        stream.extend(with_length(&jpeg));
        let error = opened(16, 8).feed(&update(&[stream])).unwrap_err();
        assert_eq!(error, RfbError::Jpeg);
    }
}

/// A palette's indexes, and Tight's methods and filters, are only those
/// that exist.
#[test]
fn refuses_a_bad_tight_rect() {
    let rect = Rect::at(0, 0, 2, 1);
    let cases: [(&[u8], &str); 3] = [
        (&[0xa0], "an unknown method"),
        (&[0x40, 3], "an unknown filter"),
        (
            &[0x40, 1, 2, 0, 0, 0, 1, 1, 1, 2, 2, 2, 0, 3],
            "a colour beyond its palette",
        ),
    ];
    for (bytes, why) in cases {
        let mut stream = header(rect, encoding::TIGHT);
        stream.extend(bytes);
        let error = opened(2, 1).feed(&update(&[stream])).unwrap_err();
        assert_eq!(error, RfbError::Tight(why));
    }
}

/// A length from the stream takes no room of its own: what is passed over
/// isn't held, and a rect's data is held only as it arrives.
#[test]
fn holds_nothing_for_a_length_alone() {
    let mut decoder = opened(1, 1);
    decoder
        .feed(&[message::SERVER_CUT_TEXT, 0, 0, 0, 0xff, 0xff, 0xff, 0xff])
        .unwrap();
    for _ in 0..64 {
        decoder.feed(&[b'a'; 16 * 1024]).unwrap();
        assert_eq!(decoder.input.capacity(), 0);
    }

    // Tight's longest length, 4 MiB, with 10 bytes of it.
    let mut decoder = opened(16, 16);
    let mut stream = update(&[tight(Rect::at(0, 0, 16, 16), 0x90)]);
    stream.extend([0xff, 0xff, 0xff]);
    stream.extend([0; 10]);
    decoder.feed(&stream).unwrap();
    assert!(
        decoder.input.capacity() < 1024,
        "{}",
        decoder.input.capacity()
    );
}

/// The server sends an update only against a request: an update unasked
/// is refused, as is a second against one request.
#[test]
fn refuses_an_update_unasked() {
    let fill = update(&[fill(Rect::at(0, 0, 1, 1), [1; 3])]);
    let mut decoder = Decoder::new();
    decoder.feed(&greeting(1, 1)).unwrap();
    assert_eq!(decoder.feed(&fill).unwrap_err(), RfbError::Unasked);

    let mut decoder = opened(1, 1);
    decoder.feed(&fill).unwrap();
    assert_eq!(decoder.feed(&fill).unwrap_err(), RfbError::Unasked);
}

/// An update paints at most 2 screens the size of the largest it shows: a
/// DesktopSize counts its new screen, and makes it the largest.
#[test]
fn refuses_an_update_past_2_screens() {
    let whole = |side| fill(Rect::at(0, 0, side, side), [1; 3]);
    let pixel = fill(Rect::at(0, 0, 1, 1), [1; 3]);
    opened(2, 2).feed(&update(&[whole(2), whole(2)])).unwrap();
    let past = update(&[whole(2), whole(2), pixel.clone()]);
    assert_eq!(opened(2, 2).feed(&past).unwrap_err(), RfbError::Overdrawn);

    let resize = header(Rect::at(0, 0, 4, 4), encoding::DESKTOP_SIZE);
    opened(1, 1)
        .feed(&update(&[resize.clone(), whole(4)]))
        .unwrap();
    let past = update(&[resize, whole(4), pixel]);
    assert_eq!(opened(1, 1).feed(&past).unwrap_err(), RfbError::Overdrawn);
}

/// An error closes the stream for good: the decoder takes nothing more.
#[test]
fn takes_nothing_after_an_error() {
    let mut decoder = opened(1, 1);
    assert_eq!(decoder.feed(&[9]).unwrap_err(), RfbError::Message(9));
    let fill = update(&[fill(Rect::at(0, 0, 1, 1), [1; 3])]);
    assert_eq!(decoder.feed(&fill).unwrap_err(), RfbError::Message(9));
    decoder.want_frame();
    assert!(decoder.take_output().is_empty());
}

/// The pointer and keys are sent once the screen is known, the pointer at
/// the nearest point inside it, and not after an error.
#[test]
fn sends_input_once_the_screen_is_known() {
    let mut decoder = Decoder::new();
    decoder.pointer(1, 1, 1);
    decoder.key(0xff0d, true);
    decoder.feed(VERSION).unwrap();
    decoder.pointer(1, 1, 1);
    assert_eq!(decoder.take_output(), VERSION);

    let mut decoder = opened(3, 2);
    decoder.pointer(1, 0, 0b101);
    decoder.pointer(9, 9, 0);
    decoder.key(0x0100_20ac, true);
    decoder.key(0xff0d, false);
    let mut sent = vec![5, 0b101, 0, 1, 0, 0];
    sent.extend([5, 0, 0, 2, 0, 1]);
    sent.extend([4, 1, 0, 0, 1, 0, 0x20, 0xac]);
    sent.extend([4, 0, 0, 0, 0, 0, 0xff, 0x0d]);
    assert_eq!(decoder.take_output(), sent);

    decoder.feed(&[9]).unwrap_err();
    decoder.pointer(1, 1, 1);
    decoder.key(0xff0d, true);
    assert!(decoder.take_output().is_empty());
}

// --- Keysyms --- //

/// A key goes as X's keysym: a character as its own, a named key as X11's
/// keysymdef.h names it, left or right by its code, and a Mac's Command as
/// Super. A key without one here goes as nothing.
#[test]
fn sends_a_key_as_its_keysym() {
    let cases = [
        ("a", "KeyA", Some(0x61)),
        ("A", "KeyA", Some(0x41)),
        (" ", "Space", Some(0x20)),
        ("\u{e9}", "", Some(0xe9)),
        ("\u{20ac}", "", Some(0x0100_20ac)),
        ("Enter", "NumpadEnter", Some(0xff0d)),
        ("Backspace", "Backspace", Some(0xff08)),
        ("ArrowLeft", "ArrowLeft", Some(0xff51)),
        ("Escape", "Escape", Some(0xff1b)),
        ("Delete", "Delete", Some(0xffff)),
        ("Shift", "ShiftLeft", Some(0xffe1)),
        ("Shift", "ShiftRight", Some(0xffe2)),
        ("Control", "ControlRight", Some(0xffe4)),
        ("Alt", "AltLeft", Some(0xffe9)),
        ("Meta", "MetaLeft", Some(0xffeb)),
        ("Meta", "MetaRight", Some(0xffec)),
        ("AltGraph", "AltRight", Some(0xfe03)),
        ("F1", "F1", Some(0xffbe)),
        ("F12", "F12", Some(0xffc9)),
        ("F24", "F24", Some(0xffd5)),
        ("F25", "F25", None),
        ("F0", "", None),
        ("Dead", "Quote", None),
        ("Unidentified", "", None),
    ];
    for (key, code, keysym) in cases {
        assert_eq!(keysym::of_key(key, code), keysym, "{key} {code}");
    }
}

/// Text goes a keysym a character: Latin-1 as its code point, any other as
/// its code point plus 0x01000000, a line break as Return, and any other
/// control character as nothing.
#[test]
fn types_text_a_keysym_a_character() {
    let text = "a\u{a0}\u{e9}\u{20ac}\u{1f600}\n\r\t\u{7}\u{85}";
    let keysyms = text.chars().map(keysym::of_char).collect::<Vec<_>>();
    let expected = [
        Some(0x61),
        Some(0xa0),
        Some(0xe9),
        Some(0x0100_20ac),
        Some(0x0101_f600),
        Some(0xff0d),
        Some(0xff0d),
        Some(0xff09),
        None,
        None,
    ];
    assert_eq!(keysyms, expected);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    /// No stream panics the decoder, whatever follows a greeting, fed in
    /// any split.
    #[test]
    fn no_stream_panics_it(
        bytes in prop::collection::vec(any::<u8>(), 0..4096),
        cut in any::<prop::sample::Index>(),
    ) {
        let mut decoder = opened(64, 64);
        decoder.want_frame();
        let (head, tail) = bytes.split_at(cut.index(bytes.len() + 1));
        let _ = decoder.feed(head).and_then(|()| decoder.feed(tail));
        let _ = decoder.take_frame();
    }
}

proptest! {
    // Each case decodes a whole fixture.
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Nor does a fixture with bytes changed, or cut short.
    #[test]
    fn no_changed_fixture_panics_it(
        fixture in 0..FIXTURES.len(),
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8),
        cut in any::<prop::sample::Index>(),
    ) {
        let (stream, turns) = &RECORDINGS[fixture];
        let mut stream = stream.clone();
        for (at, byte) in changes {
            let at = at.index(stream.len());
            stream[at] = byte;
        }
        stream.truncate(cut.index(stream.len() + 1));
        let _ = decode(&stream, turns, usize::MAX);
    }
}

// --- Fixtures --- //

/// Each fixture, fed a byte at a time, gives the same screen, output and
/// outcome as fed whole.
#[test]
fn a_fixture_fed_a_byte_at_a_time_decodes_as_whole() {
    for ((name, _), (stream, turns)) in FIXTURES.into_iter().zip(&*RECORDINGS) {
        let (whole, whole_sent, whole_outcome) =
            decode(stream, turns, usize::MAX);
        let (bytewise, sent, outcome) = decode(stream, turns, 1);
        assert_eq!(outcome, whole_outcome, "{name}");
        assert!(sent == whole_sent, "{name}");
        let size = |d: &Decoder| (d.screen.width, d.screen.height);
        assert_eq!(size(&bytewise), size(&whole), "{name}");
        assert!(bytewise.screen.pixels == whole.screen.pixels, "{name}");
    }
}

/// Each fixture paints the kinds of rect it was recorded for, and ends on
/// the screen of its PNG.
#[test]
fn a_fixture_draws_its_png() {
    for ((name, kinds), (stream, turns)) in
        FIXTURES.into_iter().zip(&*RECORDINGS)
    {
        let (decoder, _, outcome) = decode(stream, turns, usize::MAX);
        outcome.unwrap_or_else(|error| panic!("{name}: {error}"));
        let screen = &decoder.screen;
        let png = image::open(fixture_path(name, "png")).unwrap().to_rgb8();
        let size = (u32::from(screen.width), u32::from(screen.height));
        assert_eq!((png.width(), png.height()), size, "{name}");
        assert!(rgb_of(&screen.pixels) == png.as_raw()[..], "{name}");

        let seen = decoder.seen.union(&decoder.tight.seen);
        let seen = seen.copied().collect::<BTreeSet<_>>();
        for kind in kinds {
            assert!(seen.contains(kind), "{name} paints no {kind}: {seen:?}");
        }
    }
}

/// Writes each fixture's PNG, of the screen it ends on, to look at before
/// it is kept.
#[test]
#[ignore = "writes the fixtures' PNGs"]
fn write_fixture_pngs() {
    for ((name, _), (stream, turns)) in FIXTURES.into_iter().zip(&*RECORDINGS) {
        let (decoder, _, outcome) = decode(stream, turns, usize::MAX);
        outcome.unwrap();
        let screen = &decoder.screen;
        let (width, height) = (screen.width.into(), screen.height.into());
        let png =
            RgbImage::from_raw(width, height, rgb_of(&screen.pixels)).unwrap();
        png.save_with_format(fixture_path(name, "png"), ImageFormat::Png)
            .unwrap();
    }
}

/// Records the server's side of a session with the Xvnc at
/// `RFB_RECORD_ADDR` into `tests/rfb/<RFB_RECORD_NAME>.rfb`, asking for a
/// frame every 100 ms for `RFB_RECORD_SECS` seconds, until the end of the
/// update then under way.
#[tokio::test]
#[ignore = "records a fixture from a running Xvnc"]
async fn record() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let var = |name| std::env::var(name).unwrap();
    let secs = var("RFB_RECORD_SECS").parse().unwrap();
    let mut socket = tokio::net::TcpStream::connect(var("RFB_RECORD_ADDR"))
        .await
        .unwrap();
    let mut decoder = Decoder::new();
    let mut recorded = Vec::new();
    let mut read = vec![0; 1 << 16];
    let mut looks = tokio::time::interval(Duration::from_millis(100));
    let end = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        let between =
            matches!(decoder.step, Step::Message) && decoder.input.is_empty();
        if between && tokio::time::Instant::now() >= end {
            break;
        }
        tokio::select! {
            _ = looks.tick() => decoder.want_frame(),
            n = socket.read(&mut read) => {
                let n = n.unwrap();
                assert!(n > 0, "The server closed the stream");
                recorded.extend_from_slice(&read[..n]);
                decoder.feed(&read[..n]).unwrap();
            }
        }
        socket.write_all(&decoder.take_output()).await.unwrap();
    }
    std::fs::write(fixture_path(&var("RFB_RECORD_NAME"), "rfb"), recorded)
        .unwrap();
}

// --- Helpers --- //

impl Rect {
    fn at(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// The server's side through ServerInit, for a screen of `width` by
/// `height`, in Xvnc's own pixel format.
fn greeting(width: u16, height: u16) -> Vec<u8> {
    let mut stream = VERSION.to_vec();
    stream.extend([1, SECURITY_NONE, 0, 0, 0, 0]);
    stream.extend(width.to_be_bytes());
    stream.extend(height.to_be_bytes());
    stream.extend([32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
    stream.extend(4_u32.to_be_bytes());
    stream.extend(b"desk");
    stream
}

/// A decoder that read the greeting of a `width` by `height` screen and
/// asked for all of it, with its output and first frame taken.
fn opened(width: u16, height: u16) -> Decoder {
    let mut decoder = Decoder::new();
    decoder.want_frame();
    decoder.feed(&greeting(width, height)).unwrap();
    decoder.take_output();
    decoder.take_frame();
    decoder
}

/// Wants a frame, so the decoder asks for an update after the one under
/// way, then feeds an update of `rects`.
fn apply(decoder: &mut Decoder, rects: &[Vec<u8>]) -> Result<(), RfbError> {
    decoder.want_frame();
    decoder.feed(&update(rects))
}

/// An update of `rects`.
fn update(rects: &[Vec<u8>]) -> Vec<u8> {
    let mut update = vec![message::FRAMEBUFFER_UPDATE, 0];
    update.extend((rects.len() as u16).to_be_bytes());
    update.extend(rects.concat());
    update
}

fn header(rect: Rect, encoding: i32) -> Vec<u8> {
    [rect.x, rect.y, rect.width, rect.height]
        .iter()
        .flat_map(|n| n.to_be_bytes())
        .chain(encoding.to_be_bytes())
        .collect()
}

fn copy_rect(to: Rect, x: u16, y: u16) -> Vec<u8> {
    let mut rect = header(to, encoding::COPY_RECT);
    rect.extend(x.to_be_bytes());
    rect.extend(y.to_be_bytes());
    rect
}

/// A Tight rect's header and compression-control byte.
fn tight(rect: Rect, control: u8) -> Vec<u8> {
    let mut stream = header(rect, encoding::TIGHT);
    stream.push(control);
    stream
}

fn fill(rect: Rect, [r, g, b]: [u8; 3]) -> Vec<u8> {
    let mut stream = tight(rect, 0x80);
    stream.extend([r, g, b]);
    stream
}

/// `data` after its length in Tight's compact form.
fn with_length(data: &[u8]) -> Vec<u8> {
    let len = data.len();
    let mut stream = vec![(len & 0x7f) as u8];
    if len > 0x7f {
        stream[0] |= 0x80;
        stream.push((len >> 7 & 0x7f) as u8);
        if len > 0x3fff {
            stream[1] |= 0x80;
            stream.push((len >> 14) as u8);
        }
    }
    stream.extend(data);
    stream
}

/// A zlib stream at the default level.
fn compressor() -> CompressorOxide {
    CompressorOxide::new(create_comp_flags_from_zip_params(6, 15, 0))
}

/// `data` through `zlib`, flushed as Tight's server does, after its length.
fn compressed(zlib: &mut CompressorOxide, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0; data.len() + 64];
    let result = deflate::stream::deflate(zlib, data, &mut out, MZFlush::Sync);
    assert_eq!(result.bytes_consumed, data.len());
    out.truncate(result.bytes_written);
    with_length(&out)
}

/// The gradient filter's differences for `pixels`, of rows `width` wide.
fn differences(pixels: &[[u8; 3]], width: usize) -> Vec<u8> {
    let value =
        |x: usize, y: usize, c: usize| i16::from(pixels[y * width + x][c]);
    let mut out = Vec::new();
    for (i, pixel) in pixels.iter().enumerate() {
        let (x, y) = (i % width, i / width);
        for (c, &v) in pixel.iter().enumerate() {
            let left = x.checked_sub(1).map_or(0, |x| value(x, y, c));
            let up = y.checked_sub(1).map_or(0, |y| value(x, y, c));
            let up_left = match (x.checked_sub(1), y.checked_sub(1)) {
                (Some(x), Some(y)) => value(x, y, c),
                _ => 0,
            };
            let predicted = (left + up - up_left).clamp(0, 255) as u8;
            out.push(v.wrapping_sub(predicted));
        }
    }
    out
}

/// A JPEG of `width` by `height` pixels, all `colour`.
fn jpeg(width: u32, height: u32, colour: [u8; 3]) -> Vec<u8> {
    let image = RgbImage::from_pixel(width, height, image::Rgb(colour));
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image.write_to(&mut jpeg, ImageFormat::Jpeg).unwrap();
    jpeg.into_inner()
}

/// The screen's rows, each pixel's red.
fn rows(decoder: &Decoder) -> Vec<Vec<u8>> {
    let width = usize::from(decoder.screen.width) * 4;
    let rows = decoder.screen.pixels.chunks_exact(width);
    rows.map(|row| row.chunks_exact(4).map(|p| p[0]).collect())
        .collect()
}

/// The screen's pixels without their alpha.
fn rgb_of(pixels: &[u8]) -> Vec<u8> {
    pixels
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect()
}

/// Feeds `stream` to a decoder turn by turn, wanting a frame before each,
/// in pieces of `piece` bytes: the decoder, all it sent, and the outcome.
fn decode(
    stream: &[u8],
    turns: &[usize],
    piece: usize,
) -> (Decoder, Vec<u8>, Result<(), RfbError>) {
    let len = stream.len();
    let starts = [0].into_iter().chain(turns.iter().copied());
    let ends = turns.iter().copied().chain([len]);
    let mut decoder = Decoder::new();
    let mut sent = Vec::new();
    let outcome = starts.zip(ends).try_for_each(|(start, end)| {
        let turn = &stream[start.min(len)..end.min(len)];
        decoder.want_frame();
        turn.chunks(piece.max(1)).try_for_each(|piece| {
            let fed = decoder.feed(piece);
            sent.extend(decoder.take_output());
            fed
        })
    });
    (decoder, sent, outcome)
}

fn fixture_path(name: &str, extension: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/rfb");
    dir.join(format!("{name}.{extension}"))
}

fn read_fixture(name: &str) -> Vec<u8> {
    std::fs::read(fixture_path(name, "rfb")).unwrap()
}
