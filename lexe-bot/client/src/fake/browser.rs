//! "Cloud"'s browser: a tab for each chat whose agent opened one, on a
//! made-up shop's sign-in page, which this device's live views watch and
//! take control of as a real cloud home's do. Its frames are JPEGs made
//! here, of flat blocks of colour. The caret blinks for a few frames after
//! the tab opens or the person acts in it, then the page stays still, so an
//! ask then waits out [`BrowserFrameOutcome::WAIT_SECS`] and is answered
//! `same`. The tab counts what is typed into its fields, and keeps none of
//! it.

use lexe_bot_core::session::{
    BrowserControlOutcome, BrowserControlState, BrowserFrameOutcome,
    BrowserInput, BrowserViewState, KeyAct, PointerAct, PointerButton,
};

use super::*;

/// A chat's tab.
pub(super) struct Tab {
    /// The last frame's number.
    seq: u64,
    page: Page,
    /// The field the caret is in, and how many characters each field
    /// holds, as dots.
    focus: Field,
    typed: [u8; 2],
    caret: bool,
    /// The caret's blinks left before the page stays still.
    blinks: u8,
    pub control: Holder,
    /// A call of the agent's waits for the person to give back control.
    waiting: bool,
    /// The ask waiting for a newer frame: its request and widest picture.
    asked: Option<(u64, u32)>,
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum Page {
    SignIn,
    /// Once the sign-in's button is pressed.
    SignedIn,
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum Field {
    Email,
    Password,
}

/// Who holds a tab's control.
#[derive(Copy, Clone, Eq, PartialEq)]
pub(super) enum Holder {
    ThisDevice,
    Other,
    Nobody,
}

/// A rectangle of the page, in CSS pixels: left, top, width, height.
type Rect = [u32; 4];

impl Ctx {
    /// How long the caret shows, or hides, while it blinks. Tests shorten
    /// it, and [`Ctx::QUIET`], to within their views' answer wait.
    const BLINK: Duration = match cfg!(test) {
        true => Duration::from_millis(100),
        false => Duration::from_millis(800),
    };

    /// How long an ask waits for a change before its answer is `same`.
    const QUIET: Duration = match cfg!(test) {
        true => Duration::from_millis(300),
        false => Duration::from_secs(BrowserFrameOutcome::WAIT_SECS),
    };

    /// Answers this device's ask of `home`'s browser, or takes its input,
    /// as `lexebot` does.
    pub(super) fn answer_browser(
        &self,
        world: &mut World,
        home: HomeId,
        message: ToHome,
    ) {
        let answers = match message {
            ToHome::BrowserFrame {
                request,
                chat,
                after,
                max_width,
            } => {
                let tab = world.home(home).tabs.get_mut(&chat);
                let Some(tab) = tab else {
                    let why = Tab::NONE.to_owned();
                    let outcome = BrowserFrameOutcome::Closed { why };
                    let answer = ToClient::BrowserFrame { request, outcome };
                    return self.send(world, home, answer);
                };
                // A newer ask replaces the one waiting.
                let replaced =
                    tab.asked.take().map(|(asked, _)| tab.same(asked));
                let answer = match after == Some(tab.seq) {
                    true => {
                        tab.asked = Some((request, max_width));
                        self.wait_frame(home, chat, request, tab.blinks > 0);
                        None
                    }
                    false => Some(tab.frame(request, max_width)),
                };
                replaced.into_iter().chain(answer).collect()
            }
            ToHome::BrowserControl {
                request,
                chat,
                take,
            } => {
                let outcome = match world.home(home).tabs.get_mut(&chat) {
                    Some(tab) => {
                        tab.control = match (take, tab.control) {
                            (true, _) => Holder::ThisDevice,
                            (false, Holder::ThisDevice) => Holder::Nobody,
                            (false, held) => held,
                        };
                        BrowserControlOutcome::Done
                    }
                    None => BrowserControlOutcome::Refused {
                        why: Tab::NONE.to_owned(),
                    },
                };
                vec![ToClient::BrowserControl { request, outcome }]
            }
            ToHome::BrowserInput { chat, events } => {
                let tab = world.home(home).tabs.get_mut(&chat);
                let held = |tab: &&mut Tab| tab.control == Holder::ThisDevice;
                let Some(tab) = tab.filter(held) else {
                    return;
                };
                let mut acted = false;
                for event in events.into_iter().take(BrowserInput::MAX_EVENTS) {
                    acted |= tab.act(event);
                }
                if !acted {
                    return;
                }
                tab.caret = true;
                tab.changed().into_iter().collect()
            }
            _ => return,
        };
        for answer in answers {
            self.send(world, home, answer);
        }
    }

    /// Whether this device holds the control of `chat`'s tab on `home`.
    pub(super) fn holds_control(&self, home: HomeId, chat: ChatId) -> bool {
        let mut world = self.lock();
        let tab = world.home(home).tabs.get(&chat);
        tab.is_some_and(|tab| tab.control == Holder::ThisDevice)
    }

    /// Says whether a call waits for the person to give back the control
    /// of `chat`'s tab on `home`, in a new frame.
    pub(super) fn set_waiting(
        &self,
        home: HomeId,
        chat: ChatId,
        waiting: bool,
    ) {
        let mut world = self.lock();
        let Some(tab) = world.home(home).tabs.get_mut(&chat) else {
            return;
        };
        tab.waiting = waiting;
        if let Some(answer) = tab.changed() {
            self.send(&mut world, home, answer);
        }
    }

    /// Answers ask `request` of `chat`'s tab once the caret blinks, if it
    /// is `blinking`, or else `same` once the ask's wait is up, unless a
    /// change answered it first.
    fn wait_frame(
        &self,
        home: HomeId,
        chat: ChatId,
        request: u64,
        blinking: bool,
    ) {
        let wait = match blinking {
            true => Self::BLINK,
            false => Self::QUIET,
        };
        let ctx = self.clone();
        self.platform.spawn(Box::pin(async move {
            ctx.platform.sleep(wait).await;
            let mut world = ctx.lock();
            let tab = world.home(home).tabs.get_mut(&chat);
            let Some(tab) = tab.filter(|tab| {
                tab.asked.is_some_and(|(asked, _)| asked == request)
            }) else {
                return;
            };
            let answer = match tab.blinks.checked_sub(1) {
                Some(blinks) => {
                    tab.caret = !tab.caret;
                    let answer = tab.changed();
                    tab.blinks = blinks;
                    answer
                }
                None => {
                    tab.asked = None;
                    Some(tab.same(request))
                }
            };
            if let Some(answer) = answer {
                ctx.send(&mut world, home, answer);
            }
        }));
    }
}

impl Tab {
    /// Why a chat whose agent opened no page has no view.
    const NONE: &str = "This chat has no page in the browser yet.";
    /// The caret's blinks after the tab opens or the person acts in it.
    const BLINKS: u8 = 6;
    /// The page's viewport, in CSS pixels.
    const VIEWPORT: (u32, u32) = (1280, 800);
    /// The most dots a field shows.
    const MAX_TYPED: u8 = 9;

    const EMAIL: Rect = [480, 284, 320, 48];
    const PASSWORD: Rect = [480, 380, 320, 48];
    const BUTTON: Rect = [480, 468, 320, 56];

    /// A new tab, on the shop's sign-in page.
    pub(super) fn new() -> Self {
        Self {
            seq: 1,
            page: Page::SignIn,
            focus: Field::Email,
            typed: [0; 2],
            caret: true,
            blinks: Self::BLINKS,
            control: Holder::Nobody,
            waiting: false,
            asked: None,
        }
    }

    /// The tab as a frame's answer shows it.
    fn view(&self) -> BrowserViewState {
        let title = match self.page {
            Page::SignIn => "Sign in · Shop",
            Page::SignedIn => "Your account · Shop",
        };
        let control = match self.control {
            Holder::ThisDevice => BrowserControlState::Mine,
            Holder::Other => BrowserControlState::Other,
            Holder::Nobody => BrowserControlState::None,
        };
        BrowserViewState::new(
            Some("shop.example"),
            title,
            control,
            self.waiting,
        )
    }

    /// Ask `request`'s answer with the tab as it is now, in a picture at
    /// most `max_width` wide.
    fn frame(&self, request: u64, max_width: u32) -> ToClient {
        let (width, height) = Self::VIEWPORT;
        let wide = BrowserFrameOutcome::clamp_width(max_width).min(width);
        let high = wide * height / width;
        let color = |x, y| self.color_at(x * width / wide, y * height / high);
        let outcome = BrowserFrameOutcome::Frame {
            seq: self.seq,
            data: helpers::jpeg(wide, high, color),
            width,
            height,
            view: self.view(),
        };
        ToClient::BrowserFrame { request, outcome }
    }

    fn same(&self, request: u64) -> ToClient {
        let view = self.view();
        let outcome = BrowserFrameOutcome::Same { view };
        ToClient::BrowserFrame { request, outcome }
    }

    /// A new frame, which answers the ask waiting, if any, and has the
    /// caret blink again.
    fn changed(&mut self) -> Option<ToClient> {
        self.seq += 1;
        self.blinks = Self::BLINKS;
        let (request, max_width) = self.asked.take()?;
        Some(self.frame(request, max_width))
    }

    /// Takes the person's `event`: whether it changed the page. A press
    /// focuses a field or presses the button, text fills the focused
    /// field, and Backspace, Tab and Enter act as on a page.
    fn act(&mut self, event: BrowserInput) -> bool {
        if self.page != Page::SignIn {
            return false;
        }
        let typed = &mut self.typed[self.focus as usize];
        match event {
            BrowserInput::Pointer {
                act: PointerAct::Down,
                x,
                y,
                button: PointerButton::Left,
                ..
            } => {
                let at = |rect| helpers::inside(rect, x.into(), y.into());
                if at(Self::EMAIL) {
                    self.focus = Field::Email;
                } else if at(Self::PASSWORD) {
                    self.focus = Field::Password;
                } else if at(Self::BUTTON) {
                    self.page = Page::SignedIn;
                } else {
                    return false;
                }
            }
            BrowserInput::Text { text } => {
                let more =
                    u8::try_from(text.chars().count()).unwrap_or(u8::MAX);
                *typed = typed.saturating_add(more).min(Self::MAX_TYPED);
            }
            BrowserInput::Key {
                act: KeyAct::Down,
                key,
                ..
            } => match key.as_str() {
                "Backspace" => *typed = typed.saturating_sub(1),
                "Tab" =>
                    self.focus = match self.focus {
                        Field::Email => Field::Password,
                        Field::Password => Field::Email,
                    },
                "Enter" => self.page = Page::SignedIn,
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// The colour of the page at a point of its viewport.
    fn color_at(&self, x: u32, y: u32) -> [u8; 3] {
        let rects = self.rects();
        let found = rects
            .iter()
            .rev()
            .find(|(rect, _)| helpers::inside(*rect, x.into(), y.into()));
        found.map_or([241, 245, 249], |(_, color)| *color)
    }

    /// The page, as rectangles of a colour, the last on top.
    fn rects(&self) -> Vec<(Rect, [u8; 3])> {
        const INK: [u8; 3] = [15, 23, 42];
        const MUTED: [u8; 3] = [100, 116, 139];
        const WHITE: [u8; 3] = [255, 255, 255];
        const BLUE: [u8; 3] = [37, 99, 235];
        let mut rects = vec![
            ([0, 0, 1280, 64], [30, 41, 59]),
            ([40, 20, 120, 24], [245, 158, 11]),
            ([1000, 26, 64, 12], [148, 163, 184]),
            ([1096, 26, 64, 12], [148, 163, 184]),
        ];
        match self.page {
            Page::SignIn => {
                rects.extend([
                    ([440, 136, 400, 456], WHITE),
                    ([480, 176, 224, 28], INK),
                    ([480, 216, 304, 12], MUTED),
                    ([480, 264, 96, 12], MUTED),
                    ([480, 360, 96, 12], MUTED),
                    (Self::BUTTON, BLUE),
                    ([592, 490, 96, 12], WHITE),
                    ([560, 552, 160, 12], MUTED),
                ]);
                for (field, rect) in [
                    (Field::Email, Self::EMAIL),
                    (Field::Password, Self::PASSWORD),
                ] {
                    let focused = field == self.focus;
                    let color = match focused {
                        true => [219, 234, 254],
                        false => [226, 232, 240],
                    };
                    rects.push((rect, color));
                    let [left, top, ..] = rect;
                    let typed = u32::from(self.typed[field as usize]);
                    let dots = (0..typed)
                        .map(|i| [left + 16 + 32 * i, top + 16, 16, 16]);
                    rects.extend(dots.map(|dot| (dot, INK)));
                    if focused && self.caret {
                        let caret = [left + 16 + 32 * typed, top + 12, 16, 24];
                        rects.push((caret, BLUE));
                    }
                }
            }
            Page::SignedIn => {
                rects.extend([
                    ([0, 64, 1280, 72], [22, 163, 74]),
                    ([40, 92, 360, 16], WHITE),
                    ([40, 176, 280, 28], INK),
                    ([40, 224, 720, 12], MUTED),
                    ([40, 256, 640, 12], MUTED),
                    ([40, 288, 680, 12], MUTED),
                    ([40, 320, 400, 12], MUTED),
                    ([880, 176, 360, 360], WHITE),
                    ([904, 200, 312, 200], [40, 90, 170]),
                    ([904, 424, 120, 20], INK),
                    ([904, 468, 312, 48], BLUE),
                ]);
            }
        }
        rects
    }
}

mod helpers {
    use super::*;

    /// Whether point `x`, `y` is inside `rect`.
    pub(super) fn inside(rect: Rect, x: i64, y: i64) -> bool {
        let [left, top, width, height] = rect.map(i64::from);
        (left..left + width).contains(&x) && (top..top + height).contains(&y)
    }

    /// A baseline JPEG, `width` by `height` pixels, in which each 8 by 8
    /// block is the flat colour `color` gives for the pixel at its middle.
    /// A flat block's only coefficient is its DC, so each block is coded as
    /// its DC's change from the last of its component's, then the end of
    /// the block: by the standard DC table, and an AC table of two codes,
    /// end of block and an unused run of zeros.
    pub(super) fn jpeg(
        width: u32,
        height: u32,
        color: impl Fn(u32, u32) -> [u8; 3],
    ) -> Vec<u8> {
        // Code counts by length, from 1 bit, then the values in code order.
        const DC_COUNTS: [u8; 16] =
            [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
        const DC_VALUES: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        const AC_COUNTS: [u8; 16] =
            [0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        const AC_VALUES: [u8; 2] = [0x00, 0xF0];
        // The end of a block: the AC table's first code.
        const END_OF_BLOCK: (u32, u32) = (0b00, 2);
        // Each coefficient is quantized by 8, so a flat block's DC is its
        // level less 128.
        const QUANTIZER: u8 = 8;

        let side =
            |pixels: u32| u16::try_from(pixels).expect("Small").to_be_bytes();
        let ([w1, w0], [h1, h0]) = (side(width), side(height));
        let mut jpeg = vec![0xFF, 0xD8];
        let mut segment = |marker: u8, data: &[u8]| {
            let len = u16::try_from(data.len() + 2).expect("Small");
            jpeg.extend([0xFF, marker]);
            jpeg.extend(len.to_be_bytes());
            jpeg.extend(data);
        };
        segment(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        segment(0xDB, &[[0].as_slice(), &[QUANTIZER; 64]].concat());
        // 8-bit YCbCr, each component in full and quantized by table 0.
        let frame = [8, h1, h0, w1, w0, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0];
        segment(0xC0, &frame);
        let dc = [[0x00].as_slice(), &DC_COUNTS, &DC_VALUES].concat();
        let ac = [[0x10].as_slice(), &AC_COUNTS, &AC_VALUES].concat();
        segment(0xC4, &[dc, ac].concat());
        // Each component by DC and AC tables 0, over all 64 coefficients.
        segment(0xDA, &[3, 1, 0x00, 2, 0x00, 3, 0x00, 0, 63, 0]);

        let dc_codes = codes(&DC_COUNTS);
        let mut bits = Bits::default();
        let mut last = [0i32; 3];
        for y in (0..height.div_ceil(8)).map(|by| by * 8 + 4) {
            for x in (0..width.div_ceil(8)).map(|bx| bx * 8 + 4) {
                let [r, g, b] = color(x, y).map(i32::from);
                let levels = [
                    (299 * r + 587 * g + 114 * b) / 1000,
                    128 + (-169 * r - 331 * g + 500 * b) / 1000,
                    128 + (500 * r - 419 * g - 81 * b) / 1000,
                ];
                for (last, level) in last.iter_mut().zip(levels) {
                    let dc = level.clamp(0, 255) - 128;
                    let change = dc - *last;
                    *last = dc;
                    // The change's size in bits, then those bits: a
                    // negative one's less one.
                    let size = 32 - change.unsigned_abs().leading_zeros();
                    let (code, len) = dc_codes[size as usize];
                    bits.put(code, len);
                    let value = if change < 0 { change - 1 } else { change };
                    bits.put(value as u32 & ((1 << size) - 1), size);
                    bits.put(END_OF_BLOCK.0, END_OF_BLOCK.1);
                }
            }
        }
        jpeg.extend(bits.finish());
        jpeg.extend([0xFF, 0xD9]);
        jpeg
    }

    /// The canonical Huffman codes of a table of `counts`, by value's index,
    /// each with its length.
    pub(super) fn codes(counts: &[u8; 16]) -> Vec<(u32, u32)> {
        let mut codes = Vec::new();
        let mut code = 0;
        for (len, &count) in (1..).zip(counts) {
            for _ in 0..count {
                codes.push((code, len));
                code += 1;
            }
            code <<= 1;
        }
        codes
    }

    /// A JPEG scan's bits, each 0xFF byte followed by a 0 so it reads as no
    /// marker.
    #[derive(Default)]
    struct Bits {
        bytes: Vec<u8>,
        byte: u32,
        len: u32,
    }

    impl Bits {
        /// Puts the last `len` bits of `value`, the first first.
        fn put(&mut self, value: u32, len: u32) {
            for at in (0..len).rev() {
                self.byte = (self.byte << 1) | ((value >> at) & 1);
                self.len += 1;
                if self.len == 8 {
                    let byte = self.byte as u8;
                    self.bytes.push(byte);
                    if byte == 0xFF {
                        self.bytes.push(0);
                    }
                    (self.byte, self.len) = (0, 0);
                }
            }
        }

        /// The bytes, the last filled out with ones.
        fn finish(mut self) -> Vec<u8> {
            while self.len != 0 {
                self.put(1, 1);
            }
            self.bytes
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::picture::Kind;

    /// A frame passes the check a device's pictures pass, at the narrowest
    /// and widest a device asks for, and fits a frame's bound.
    #[test]
    fn frames_pass_the_pictures_check() {
        let mut tab = Tab::new();
        for max_width in [BrowserFrameOutcome::MIN_WIDTH, 1280, 1600] {
            for page in [Page::SignIn, Page::SignedIn] {
                tab.page = page;
                let ToClient::BrowserFrame {
                    outcome: BrowserFrameOutcome::Frame { data, width, .. },
                    ..
                } = tab.frame(1, max_width)
                else {
                    panic!("A frame");
                };
                assert_eq!(width, 1280);
                assert!(data.len() <= BrowserFrameOutcome::MAX_FRAME_LEN);
                assert_eq!(Kind::Jpeg.check(&data), Ok(()));
            }
        }
    }

    /// The codes of the standard DC table are those T.81 lists.
    #[test]
    fn dc_codes_are_the_standard_ones() {
        let codes =
            helpers::codes(&[0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(codes[0], (0b00, 2));
        assert_eq!(codes[1], (0b010, 3));
        assert_eq!(codes[5], (0b110, 3));
        assert_eq!(codes[6], (0b1110, 4));
        assert_eq!(codes[11], (0b1_1111_1110, 9));
    }
}
