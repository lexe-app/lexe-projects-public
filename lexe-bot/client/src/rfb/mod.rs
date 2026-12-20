//! The client's side of RFB, the protocol of a desktop's screen, as a state
//! machine with no socket, clock or task in it. [`Decoder`] takes the
//! server's bytes in any split, keeps the screen they draw, and queues what
//! the client sends back, for its owner to take and write.
//!
//! It speaks only what a lexe.cloud desktop's Xvnc needs: RFB 3.8, the
//! security type None, and the encodings Tight, CopyRect and Raw, with the
//! pseudo-encodings for JPEG quality, DesktopSize and LastRect. With no
//! Cursor pseudo-encoding, the server draws the pointer into the screen.
//! Written from the RFB specification, RFC 6143, and the community's edition
//! of it for Tight, which TigerVNC follows:
//! <https://github.com/rfbproto/rfbproto>.
//!
//! The stream is hostile: a page the agent opened can take over the
//! desktop, and with it the bytes. So, whatever the input, the decoder
//! promises:
//!
//! - no `unsafe`, here or in the zlib and JPEG decoders as the app and the web
//!   build them: miniz_oxide forbids it, and so does zune-jpeg without its SIMD
//!   features, which `image` turns on in any build that has both;
//! - no panic: no indexing, and no arithmetic that can overflow, which the
//!   lints below enforce;
//! - a screen at most [`MAX_SIDE`] pixels a side, and every rect inside it;
//! - a zlib stream's output, and a JPEG's size, capped by the rect it fills;
//! - no room taken for a length alone: what is passed over isn't held, and a
//!   Tight rect's data, at most 4 MiB, is held only as it arrives;
//! - work bounded by the frames the owner wants: an update only against a
//!   request, painting at most [`MAX_UPDATE_SCREENS`] screens, and a JPEG
//!   decoded in one pass.
//!
//! Input that would break one is an [`RfbError`], after which the decoder
//! takes nothing more.

#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]

use std::mem;

use self::tight::Tight;

/// The value a read of the bytes at hand gives, or, if they run out, a
/// return that waits for more.
macro_rules! need {
    ($read:expr) => {
        match $read {
            Some(value) => value,
            None => return Ok(None),
        }
    };
}

pub(crate) mod keysym;
mod tight;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test;

/// The most pixels a side of the screen may have.
const MAX_SIDE: u16 = 4096;

/// The most an update may paint, in screens the size of the largest it
/// shows, a DesktopSize counting its new screen. Each of the fixtures'
/// updates paints at most one.
const MAX_UPDATE_SCREENS: u64 = 2;

/// The protocol's version, with which each side greets the other.
const VERSION: &[u8; 12] = b"RFB 003.008\n";

/// The security type None.
const SECURITY_NONE: u8 = 1;

/// The pixel format asked for: 32 bits, depth 24, little-endian true colour
/// with red in the lowest byte, so that a Raw pixel's bytes are RGBX.
const PIXEL_FORMAT: [u8; 16] = [
    32, 24, 0, 1, // Bits per pixel, depth, big-endian, true colour
    0, 255, 0, 255, 0, 255, // Red, green and blue maximums
    0, 8, 16, // Red, green and blue shifts
    0, 0, 0, // Padding
];

/// The encodings asked for, the preferred first.
const ENCODINGS: [i32; 6] = [
    encoding::TIGHT,
    encoding::COPY_RECT,
    encoding::RAW,
    encoding::JPEG_QUALITY,
    encoding::DESKTOP_SIZE,
    encoding::LAST_RECT,
];

/// An opaque black pixel, as a screen starts.
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// The client's side of an RFB stream: see the module's doc.
pub(crate) struct Decoder {
    step: Step,
    /// The bytes fed that a step waits to read whole.
    input: Vec<u8>,
    /// What the client sends next, for the owner to take.
    output: Vec<u8>,
    /// The screen: none, 0 by 0, until the server gives its size.
    screen: Screen,
    tight: Tight,
    /// Whether the owner wants a frame, which the next request asks for.
    wanted: bool,
    /// Whether an update was asked for that isn't yet applied whole.
    asked: bool,
    /// Whether the next request asks for the whole screen: the first does,
    /// as does the first after a resize, which leaves the screen black.
    whole: bool,
    /// The kinds of rect painted, which the fixtures' tests check.
    #[cfg(test)]
    seen: std::collections::BTreeSet<&'static str>,
}

/// A copy of the screen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Frame {
    pub width: u16,
    pub height: u16,
    /// RGBA8, row by row.
    pub pixels: Vec<u8>,
}

/// Why the decoder took no more of a stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum RfbError {
    #[error("The server speaks another version of RFB")]
    Version,
    #[error("The server asks for security other than None")]
    Security,
    #[error("A screen of {width} by {height} pixels")]
    ScreenSize { width: u16, height: u16 },
    #[error("A rect outside the screen")]
    OutsideScreen,
    #[error("An update painting over {} screens", MAX_UPDATE_SCREENS)]
    Overdrawn,
    #[error("A server message of type {0}")]
    Message(u8),
    #[error("An update the client didn't ask for")]
    Unasked,
    #[error("A rect of encoding {0}")]
    Encoding(i32),
    #[error("A Tight rect with {0}")]
    Tight(&'static str),
    #[error("A zlib stream that doesn't fill its rect exactly")]
    Zlib,
    #[error("A JPEG that doesn't fill its rect exactly")]
    Jpeg,
}

/// What the decoder reads next.
#[derive(Clone, Copy, Debug)]
enum Step {
    Version,
    Security,
    SecurityResult,
    ServerInit,
    /// A message, by its type.
    Message,
    /// The next rect of an update, `left` of them with it.
    Rect {
        left: u16,
        work: Work,
    },
    /// Row `row` of a Raw rect, `left` rects of the update with it.
    Raw {
        rect: Rect,
        row: u16,
        left: u16,
        work: Work,
    },
    /// Bytes passed over unread, then a message.
    Skip {
        bytes: u64,
    },
    Failed(RfbError),
}

/// A rect of the screen, in pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Rect {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
}

/// What an update has painted, a rect counted whole from its header on.
#[derive(Clone, Copy, Debug)]
struct Work {
    /// The pixels painted, a DesktopSize counting its new screen's.
    pixels: u64,
    /// The pixels of the largest screen the update shows.
    screen: u64,
}

/// The screen as the server drew it.
#[derive(Default)]
struct Screen {
    width: u16,
    height: u16,
    /// RGBA8, row by row.
    pixels: Vec<u8>,
    /// Whether it changed since a frame was last taken. A new screen's black
    /// is no change: the server paints it next.
    changed: bool,
}

/// Where a rect inside the screen lies in its pixels: its rows, and the
/// bytes of each row it covers.
#[derive(Clone, Copy)]
struct Place {
    top: usize,
    rows: usize,
    left: usize,
    right: usize,
}

/// The bytes at hand, read from the front. A read that runs out gives
/// `None`, and the step that made it waits for more.
#[derive(Clone, Copy)]
struct Cursor<'a> {
    rest: &'a [u8],
}

impl Decoder {
    pub(crate) fn new() -> Self {
        Self {
            step: Step::Version,
            input: Vec::new(),
            output: Vec::new(),
            screen: Screen::default(),
            tight: Tight::new(),
            wanted: false,
            asked: false,
            whole: true,
            #[cfg(test)]
            seen: Default::default(),
        }
    }

    /// Takes the stream's next bytes. Fed in any split, a stream gives the
    /// same screen, output and error, if the owner wants frames at the same
    /// points of it.
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Result<(), RfbError> {
        if let Step::Failed(error) = self.step {
            return Err(error);
        }

        // With nothing held, the bytes are read where they lie, and only
        // those a step waits on are held.
        let read = if self.input.is_empty() {
            self.read(bytes).map(|taken| {
                let rest = bytes.get(taken..).unwrap_or_default();
                self.input.extend_from_slice(rest);
            })
        } else {
            let mut input = mem::take(&mut self.input);
            input.extend_from_slice(bytes);
            self.read(&input).map(|taken| {
                input.drain(..taken.min(input.len()));
                self.input = input;
            })
        };
        read.inspect_err(|error| self.step = Step::Failed(*error))
    }

    /// What the client sends next, taken for the owner to write.
    pub(crate) fn take_output(&mut self) -> Vec<u8> {
        mem::take(&mut self.output)
    }

    /// The owner wants a frame: the decoder asks for the next update once
    /// the last is applied whole.
    pub(crate) fn want_frame(&mut self) {
        self.wanted = true;
        self.ask();
    }

    /// A copy of the screen, if it changed since the last one taken and no
    /// update is half applied.
    pub(crate) fn take_frame(&mut self) -> Option<Frame> {
        let applying =
            matches!(self.step, Step::Rect { .. } | Step::Raw { .. });
        if !self.screen.changed || applying {
            return None;
        }
        self.screen.changed = false;
        Some(Frame {
            width: self.screen.width,
            height: self.screen.height,
            pixels: self.screen.pixels.clone(),
        })
    }

    /// The pointer moves to `x`, `y`, or its buttons change to `buttons`, a
    /// bit each from the left button's lowest. Sent once the screen is known,
    /// at the nearest point inside it.
    pub(crate) fn pointer(&mut self, x: u16, y: u16, buttons: u8) {
        if !self.open() {
            return;
        }
        let x = x.min(self.screen.width.saturating_sub(1));
        let y = y.min(self.screen.height.saturating_sub(1));
        let [x0, x1] = x.to_be_bytes();
        let [y0, y1] = y.to_be_bytes();
        // PointerEvent.
        self.output.extend_from_slice(&[5, buttons, x0, x1, y0, y1]);
    }

    /// The key whose X keysym is `keysym` goes down or up. Sent once the
    /// screen is known.
    pub(crate) fn key(&mut self, keysym: u32, down: bool) {
        if !self.open() {
            return;
        }
        let [k0, k1, k2, k3] = keysym.to_be_bytes();
        // KeyEvent.
        let event = [4, u8::from(down), 0, 0, k0, k1, k2, k3];
        self.output.extend_from_slice(&event);
    }

    /// Where a recording of a server's side of a stream turns: the end of
    /// each message that the client answers, as a decoder that always wants
    /// a frame sends something. Replayed a run at a time, each after the
    /// client's answer to the last, it plays as it was recorded.
    #[cfg(any(test, feature = "fake"))]
    pub(crate) fn turns(stream: &[u8]) -> Vec<usize> {
        let mut decoder = Self::new();
        let mut turns = Vec::new();
        let mut answered = false;
        for (at, byte) in stream.iter().enumerate() {
            decoder.want_frame();
            if decoder.feed(std::slice::from_ref(byte)).is_err() {
                break;
            }
            answered |= !decoder.take_output().is_empty();
            // This decoder answers ServerInit before it passes over the
            // desktop's name, but noVNC reads the name first, so a run ends
            // only with the message it answers.
            if answered && !matches!(decoder.step, Step::Skip { .. }) {
                turns.push(at.saturating_add(1));
                answered = false;
            }
        }
        turns
    }

    /// Takes steps while `input` holds all that each reads: how many bytes
    /// they took.
    fn read(&mut self, input: &[u8]) -> Result<usize, RfbError> {
        let mut at = Cursor { rest: input };
        loop {
            let mut next = at;
            match self.step(&mut next)? {
                Some(()) => at = next,
                None => return Ok(input.len().saturating_sub(at.rest.len())),
            }
        }
    }

    /// Takes the next step if `c` holds all it reads, or `None` to wait for
    /// more. A step reads all it needs before it changes anything.
    fn step(&mut self, c: &mut Cursor<'_>) -> Result<Option<()>, RfbError> {
        match self.step {
            Step::Version => {
                if need!(c.array::<12>()) != *VERSION {
                    return Err(RfbError::Version);
                }
                self.output.extend_from_slice(VERSION);
                self.step = Step::Security;
            }
            Step::Security => {
                // No type at all: the server refused, with a reason unread.
                let count = need!(c.u8());
                if count == 0 {
                    return Err(RfbError::Security);
                }
                let types = need!(c.take(usize::from(count)));
                if !types.contains(&SECURITY_NONE) {
                    return Err(RfbError::Security);
                }
                self.output.push(SECURITY_NONE);
                self.step = Step::SecurityResult;
            }
            Step::SecurityResult => {
                if need!(c.array::<4>()) != [0; 4] {
                    return Err(RfbError::Security);
                }
                // ClientInit, shared.
                self.output.push(1);
                self.step = Step::ServerInit;
            }
            Step::ServerInit => {
                // The screen's size, its pixel format, then its name's length.
                let [w0, w1, h0, h1, init @ ..] = need!(c.array::<24>());
                let [.., n0, n1, n2, n3] = init;
                let width = u16::from_be_bytes([w0, w1]);
                let height = u16::from_be_bytes([h0, h1]);
                self.screen = Screen::new(width, height)?;
                self.send_pixel_format();
                self.send_encodings();
                self.step =
                    skip(u64::from(u32::from_be_bytes([n0, n1, n2, n3])));
                self.ask();
            }
            Step::Message => need!(self.message(c)?),
            Step::Rect { left, work } => need!(self.rect(c, left, work)?),
            Step::Raw {
                rect,
                row,
                left,
                work,
            } => {
                let y = rect.y.saturating_add(row);
                let line = Rect {
                    y,
                    height: 1,
                    ..rect
                };
                let place = self.screen.place(line)?;
                let bytes = need!(c.take(row_bytes(rect.width)));
                let pixels = bytes.as_chunks::<4>().0;
                self.screen.paint(
                    place,
                    pixels.iter().map(|&[r, g, b, _]| [r, g, b, 255]),
                );
                match row.saturating_add(1) {
                    row if row < rect.height =>
                        self.step = Step::Raw {
                            rect,
                            row,
                            left,
                            work,
                        },
                    _ => self.painted(left, work),
                }
            }
            Step::Skip { bytes } => {
                let at_hand = c.rest.len();
                if at_hand == 0 {
                    return Ok(None);
                }
                let passed = usize::try_from(bytes)
                    .map_or(at_hand, |bytes| bytes.min(at_hand));
                c.rest = c.rest.get(passed..).unwrap_or_default();
                self.step = skip(bytes.saturating_sub(passed as u64));
            }
            Step::Failed(error) => return Err(error),
        }
        Ok(Some(()))
    }

    /// Reads a message, by its type.
    fn message(&mut self, c: &mut Cursor<'_>) -> Result<Option<()>, RfbError> {
        match need!(c.u8()) {
            message::FRAMEBUFFER_UPDATE if !self.asked =>
                return Err(RfbError::Unasked),
            message::FRAMEBUFFER_UPDATE => {
                let [_, n0, n1] = need!(c.array::<3>());
                match u16::from_be_bytes([n0, n1]) {
                    0 => self.updated(),
                    left => {
                        let work = Work::new(&self.screen);
                        self.step = Step::Rect { left, work };
                    }
                }
            }
            message::SET_COLOUR_MAP_ENTRIES => {
                // Six bytes a colour.
                let [_, _, _, n0, n1] = need!(c.array::<5>());
                let colours = u64::from(u16::from_be_bytes([n0, n1]));
                self.step = skip(colours.saturating_mul(6));
            }
            message::BELL => (),
            message::SERVER_CUT_TEXT => {
                let [_, _, _, l0, l1, l2, l3] = need!(c.array::<7>());
                let bytes = u32::from_be_bytes([l0, l1, l2, l3]);
                self.step = skip(u64::from(bytes));
            }
            kind => return Err(RfbError::Message(kind)),
        }
        Ok(Some(()))
    }

    /// Reads the next rect of an update, `left` of them with it and `work`
    /// done before it, and paints it.
    fn rect(
        &mut self,
        c: &mut Cursor<'_>,
        left: u16,
        work: Work,
    ) -> Result<Option<()>, RfbError> {
        let [x0, x1, y0, y1, w0, w1, h0, h1, e0, e1, e2, e3] =
            need!(c.array::<12>());
        let rect = Rect {
            x: u16::from_be_bytes([x0, x1]),
            y: u16::from_be_bytes([y0, y1]),
            width: u16::from_be_bytes([w0, w1]),
            height: u16::from_be_bytes([h0, h1]),
        };
        let encoding = i32::from_be_bytes([e0, e1, e2, e3]);
        let work = work.paint(rect, encoding == encoding::DESKTOP_SIZE)?;
        match encoding {
            encoding::RAW => {
                self.screen.place(rect)?;
                #[cfg(test)]
                self.seen.insert("raw");
                match rect.width == 0 || rect.height == 0 {
                    true => self.painted(left, work),
                    false =>
                        self.step = Step::Raw {
                            rect,
                            row: 0,
                            left,
                            work,
                        },
                }
            }
            encoding::COPY_RECT => {
                let [x0, x1, y0, y1] = need!(c.array::<4>());
                let x = u16::from_be_bytes([x0, x1]);
                let y = u16::from_be_bytes([y0, y1]);
                let from = self.screen.place(Rect { x, y, ..rect })?;
                let to = self.screen.place(rect)?;
                self.screen.copy(from, to)?;
                #[cfg(test)]
                self.seen.insert("copy_rect");
                self.painted(left, work);
            }
            encoding::TIGHT => {
                need!(self.tight.rect(c, rect, &mut self.screen)?);
                self.painted(left, work);
            }
            encoding::DESKTOP_SIZE => {
                self.screen = Screen::new(rect.width, rect.height)?;
                self.whole = true;
                #[cfg(test)]
                self.seen.insert("desktop_size");
                self.painted(left, work);
            }
            encoding::LAST_RECT => {
                #[cfg(test)]
                self.seen.insert("last_rect");
                self.step = Step::Message;
                self.updated();
            }
            encoding => return Err(RfbError::Encoding(encoding)),
        }
        Ok(Some(()))
    }

    /// An update's rect is painted, of `left` with it, and `work` done with
    /// it.
    fn painted(&mut self, left: u16, work: Work) {
        match left.saturating_sub(1) {
            0 => {
                self.step = Step::Message;
                self.updated();
            }
            left => self.step = Step::Rect { left, work },
        }
    }

    /// An update is applied whole.
    fn updated(&mut self) {
        self.asked = false;
        self.ask();
    }

    /// Asks for an update, if the owner wants a frame, none is on its way,
    /// and the stream is open.
    fn ask(&mut self) {
        if !self.wanted || self.asked || !self.open() {
            return;
        }
        let incremental = !mem::replace(&mut self.whole, false);
        let [w0, w1] = self.screen.width.to_be_bytes();
        let [h0, h1] = self.screen.height.to_be_bytes();
        let request = [3, u8::from(incremental), 0, 0, 0, 0, w0, w1, h0, h1];
        self.output.extend_from_slice(&request);
        self.wanted = false;
        self.asked = true;
    }

    /// Whether the client may send more than the handshake: the server has
    /// said the screen's size, and the stream hasn't failed.
    fn open(&self) -> bool {
        let failed = matches!(self.step, Step::Failed(_));
        self.screen.width != 0 && !failed
    }

    fn send_pixel_format(&mut self) {
        self.output.extend_from_slice(&[0, 0, 0, 0]);
        self.output.extend_from_slice(&PIXEL_FORMAT);
    }

    fn send_encodings(&mut self) {
        let count = ENCODINGS.len() as u16;
        self.output.extend_from_slice(&[2, 0]);
        self.output.extend_from_slice(&count.to_be_bytes());
        for encoding in ENCODINGS {
            self.output.extend_from_slice(&encoding.to_be_bytes());
        }
    }
}

impl Work {
    /// The work of an update to `screen`, before it paints.
    fn new(screen: &Screen) -> Self {
        Self {
            pixels: 0,
            screen: area(screen.width, screen.height),
        }
    }

    /// The work with `rect` painted, or a resize to it, unless that takes
    /// the update past [`MAX_UPDATE_SCREENS`].
    fn paint(self, rect: Rect, resize: bool) -> Result<Self, RfbError> {
        let pixels = area(rect.width, rect.height);
        let screen = match resize {
            true => self.screen.max(pixels),
            false => self.screen,
        };
        let pixels = self.pixels.saturating_add(pixels);
        match pixels <= screen.saturating_mul(MAX_UPDATE_SCREENS) {
            true => Ok(Self { pixels, screen }),
            false => Err(RfbError::Overdrawn),
        }
    }
}

impl Screen {
    /// A black screen of `width` by `height` pixels.
    fn new(width: u16, height: u16) -> Result<Self, RfbError> {
        let sides = 1..=MAX_SIDE;
        if !sides.contains(&width) || !sides.contains(&height) {
            return Err(RfbError::ScreenSize { width, height });
        }
        let area = usize::from(width).saturating_mul(usize::from(height));
        Ok(Self {
            width,
            height,
            pixels: BLACK.repeat(area),
            changed: false,
        })
    }

    /// Where `rect` lies in the pixels, if inside the screen.
    fn place(&self, rect: Rect) -> Result<Place, RfbError> {
        let right = rect.x.checked_add(rect.width);
        let bottom = rect.y.checked_add(rect.height);
        match (right, bottom) {
            (Some(right), Some(bottom))
                if right <= self.width && bottom <= self.height =>
                Ok(Place {
                    top: usize::from(rect.y),
                    rows: usize::from(rect.height),
                    left: row_bytes(rect.x),
                    right: row_bytes(right),
                }),
            _ => Err(RfbError::OutsideScreen),
        }
    }

    /// Paints the rect at `place` with `pixels`, row by row.
    fn paint(&mut self, place: Place, pixels: impl Iterator<Item = [u8; 4]>) {
        let rows = self.rows(place);
        for (to, pixel) in rows.flat_map(|row| row.iter_mut()).zip(pixels) {
            *to = pixel;
        }
        self.changed = true;
    }

    fn fill(&mut self, place: Place, pixel: [u8; 4]) {
        for row in self.rows(place) {
            row.fill(pixel);
        }
        self.changed = true;
    }

    /// Copies the rect at `from` to the rect of its size at `to`.
    fn copy(&mut self, from: Place, to: Place) -> Result<(), RfbError> {
        let stride = row_bytes(self.width);
        let len = to.right.saturating_sub(to.left);
        // Copying down the screen goes from the bottom row up, so that no
        // row is written before it is read.
        let upward = from.top < to.top;
        for n in 0..to.rows {
            let row = match upward {
                true => to.rows.saturating_sub(n).saturating_sub(1),
                false => n,
            };
            let at = |top: usize, left| {
                top.saturating_add(row)
                    .saturating_mul(stride)
                    .saturating_add(left)
            };
            let (src, dst) = (at(from.top, from.left), at(to.top, to.left));
            let end = src.max(dst).saturating_add(len);
            if end > self.pixels.len() {
                return Err(RfbError::OutsideScreen);
            }
            self.pixels.copy_within(src..src.saturating_add(len), dst);
        }
        self.changed = true;
        Ok(())
    }

    /// The rows of the rect at `place`, as pixels.
    fn rows(&mut self, place: Place) -> impl Iterator<Item = &mut [[u8; 4]]> {
        // A screen 0 pixels wide has no rows, nor a stride of 0.
        let stride = row_bytes(self.width).max(1);
        self.pixels
            .chunks_exact_mut(stride)
            .skip(place.top)
            .take(place.rows)
            .filter_map(move |row| row.get_mut(place.left..place.right))
            .map(|row| row.as_chunks_mut::<4>().0)
    }
}

impl<'a> Cursor<'a> {
    fn u8(&mut self) -> Option<u8> {
        let (&byte, rest) = self.rest.split_first()?;
        self.rest = rest;
        Some(byte)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (array, rest) = self.rest.split_first_chunk::<N>()?;
        self.rest = rest;
        Some(*array)
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.rest.split_at_checked(len)?;
        self.rest = rest;
        Some(bytes)
    }

    /// A length in Tight's compact form: 7 bits in each of the first two
    /// bytes, while its top bit says another follows, and 8 in the third.
    fn compact_length(&mut self) -> Option<usize> {
        let mut length = 0;
        for shift in [0, 7, 14] {
            let byte = self.u8()?;
            let bits = match shift {
                14 => byte,
                _ => byte & 0x7f,
            };
            length |= usize::from(bits) << shift;
            if shift == 14 || byte & 0x80 == 0 {
                break;
            }
        }
        Some(length)
    }
}

/// The step that passes over `bytes` bytes, then reads a message.
fn skip(bytes: u64) -> Step {
    match bytes {
        0 => Step::Message,
        bytes => Step::Skip { bytes },
    }
}

/// The pixels of a rect `width` by `height`.
fn area(width: u16, height: u16) -> u64 {
    u64::from(width).saturating_mul(u64::from(height))
}

/// The bytes of `pixels` RGBA8 pixels: as `pixels` is a `u16`, this never
/// saturates.
fn row_bytes(pixels: u16) -> usize {
    usize::from(pixels).saturating_mul(4)
}

mod encoding {
    pub(super) const RAW: i32 = 0;
    pub(super) const COPY_RECT: i32 = 1;
    pub(super) const TIGHT: i32 = 7;
    /// JPEG quality 2 of 0 to 9, as the web's view asks: a moving screen
    /// sends far less than at higher qualities, and the server sends a part
    /// that stops changing again near-lossless.
    pub(super) const JPEG_QUALITY: i32 = -30;
    pub(super) const DESKTOP_SIZE: i32 = -223;
    pub(super) const LAST_RECT: i32 = -224;
}

mod message {
    pub(super) const FRAMEBUFFER_UPDATE: u8 = 0;
    pub(super) const SET_COLOUR_MAP_ENTRIES: u8 = 1;
    pub(super) const BELL: u8 = 2;
    pub(super) const SERVER_CUT_TEXT: u8 = 3;
}
