//! Acts on a page as a person's hand would. A click is the mouse's, once the
//! thing is scrolled into view and drawn there, at the first of a few of its
//! points, its middle first, where a click reaches it. A hover moves the mouse
//! to that point, a drag presses there and moves to the other thing's point,
//! and a scroll turns the wheel. Typing is the keyboard's, as its input method
//! types, so the page's own code sees it as typed. A choice from a list is
//! made with the list's keys. A file goes straight into a file field, and into
//! anything else through the file chooser a click on it opens. No script runs
//! in the page.
//!
//! Each act then waits for what it set off: a page it loads, or a tab it
//! opens, as `browser_open` waits, or else for the requests it made to be
//! done and the page to be quiet for `Wait::QUIET`; never longer than
//! `browser_open`'s `Driver::LOAD`.

use std::{borrow::Cow, iter};

use super::*;
use crate::cdp::{
    Command,
    dom::BackendNodeId,
    input::{self, KeyEventKind, MouseEventKind},
};

mod form;
#[cfg(test)]
mod test;

/// An act on the page in a session's tab. A `reference` is `browser_read`'s,
/// as `e12`.
pub enum Act {
    Click {
        reference: String,
    },
    /// Replaces what a field holds with `text`, then presses Enter if
    /// `enter`.
    Type {
        reference: String,
        text: Typed,
        enter: bool,
    },
    /// Chooses the option of a list, a `select`, shown as `option`.
    Choose {
        reference: String,
        option: String,
    },
    /// Puts the file at `path`, whole on the computer, into a file field
    /// without a click, or into the file chooser a click on the thing opens.
    Upload {
        reference: String,
        path: String,
    },
    Press(Key),
    Back,
    Forward,
    /// Loads the page anew.
    Reload,
    /// Turns the mouse's wheel by `dx` and `dy` CSS pixels, at most
    /// [`Act::MAX_SCROLL`] each way: over the thing, if a reference is given,
    /// else over the middle of the tab.
    Scroll {
        reference: Option<String>,
        dx: i32,
        dy: i32,
    },
    /// Moves the mouse onto a thing.
    Hover {
        reference: String,
    },
    /// Drags a thing onto another with the mouse, both showing at once.
    Drag {
        from: String,
        to: String,
    },
    /// Checks a checkbox, radio button or switch, or unchecks one but a
    /// radio button, as `checked` says, with a click if it isn't so already.
    Check {
        reference: String,
        checked: bool,
    },
}

/// What [`Act::Type`] types.
pub enum Typed {
    Text(String),
    /// Typed only where the caller's check lets it ([`Guarded`]).
    Guarded(Guarded),
}

/// A text, as a secret, that goes only into a field whose page and frame
/// the caller's check admits, and only while that field holds the focus.
/// No error of the driver's carries it, and it has no `Debug`.
///
/// The field is marked before the text goes in, and from then on, while the
/// tab lives, reads as a password field in that act's answer and every later
/// one: what it holds, as typed or as the page changed it, never shows as its
/// value, and, if 4 characters or more, shows as `•••` in each name in the
/// field's frame. A tab marks 100 fields at most, past which nothing is
/// typed.
///
/// This hides what the field holds, not wherever the page or the browser
/// moves it. These may still show it: a copy the page makes, in its text or
/// another field; the next page's address, where a form puts its fields; a
/// name in another frame; and, under 4 characters, any name. And the marks
/// are a connection's: one new to a browser that ran on, as after the
/// computer slept or the driver's process restarted, has none, and a browser
/// that restarts and restores its session fills the fields again, as new
/// ones.
pub struct Guarded {
    text: String,
    admit: Box<dyn Admit>,
}

/// The caller's check of where a [`Guarded`] text may go. Each refusal is
/// a sentence for a model.
pub trait Admit: Send + Sync {
    /// Refuses a page whose main frame is at `url`.
    fn page(&self, url: &str) -> Result<(), String>;
    /// Refuses a field whose own frame is at `url`.
    fn field(&self, url: &str) -> Result<(), String>;
}

/// The caller's check of what a press presses, as [`Driver::pressed`] names
/// it, made once its thing is found and before the mouse or the key goes
/// ([`Driver::act_checked`]). A refusal is a sentence for a model, which the
/// act fails with. Its `None` means only that nothing could be named: the
/// act may still press something ([`Driver::pressed`]).
pub type Check<'a> =
    dyn Fn(Option<&Pressed>) -> Result<(), String> + Send + Sync + 'a;

/// What a press would press, as the page names it ([`Driver::pressed`]). A
/// press that names none may still press something.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Pressed {
    /// Its accessibility role, as `button`.
    pub role: String,
    /// Its whole accessible name, with a secret's value hidden as a read
    /// hides it ([`Guarded`]).
    pub name: String,
    /// The host of its frame, where that is another than the host of the
    /// tab's page.
    pub frame_host: Option<String>,
}

/// A field's frame, as the browser's accessibility tree has it now.
struct FieldFrame {
    id: page::FrameId,
    /// Its document's address.
    url: String,
    /// Whether the field holds the page's focus: it is its document's
    /// focus, and its frame the page's focused frame, in an active window.
    focused: bool,
}

/// A key `browser_key` presses, to what has the focus.
#[derive(Copy, Clone, Debug)]
pub struct Key {
    pub name: &'static str,
    stroke: Stroke,
}

/// A key as the keyboard sends it.
#[derive(Copy, Clone, Debug)]
struct Stroke {
    key: &'static str,
    code: &'static str,
    /// Its Windows key code, which Chromium acts on.
    code_number: u32,
    /// What it types, if it types something.
    text: Option<&'static str>,
    modifiers: u32,
    /// The editing commands it runs.
    commands: &'static [&'static str],
}

/// The thing a reference names, as it is now.
struct Thing {
    session: SessionId,
    node: BackendNodeId,
    /// As `browser_read` shows it, as `button "Add to cart"`.
    label: String,
    role: String,
    /// Its element's tag, in capitals.
    tag: String,
    /// Its type, if it is an `input` ([`form::input_type`]).
    input: Option<String>,
    disabled: bool,
    /// Whether one can type into it.
    editable: bool,
    readonly: bool,
    /// Whether it is checked, not unchecked or mixed.
    checked: bool,
    /// Whether it hides what it holds: a password field, or one a
    /// [`Guarded`] text went into.
    hides: bool,
    /// How its session's names show ([`Open::names`]).
    names: Names,
}

/// An option of a list.
struct ListOption {
    name: String,
    disabled: bool,
    /// Whether it is the list's choice.
    selected: bool,
    node: BackendNodeId,
}

/// What an act set off, as [`Wait`] saw it.
struct Waited {
    /// Whether the tab's page went to another document, whose load ended
    /// before the wait did.
    loading: bool,
    /// A tab the act opened.
    opened: Option<TargetId>,
}

/// The wait after an act, for what it set off in the tab of `session` and
/// `target`, whose main frame is `frame` and its document `loader`.
struct Wait<'a> {
    session: &'a SessionId,
    target: &'a TargetId,
    frame: &'a page::FrameId,
    loader: &'a page::LoaderId,
}

/// What a click at a point of a thing would reach.
enum Hit {
    /// The thing, or something in it.
    It,
    /// Something that holds it, so the point is not on it.
    Around,
    /// Something else, which covers it: its nearest node with a name, if
    /// one has.
    Over(Option<Box<AxNode>>),
}

/// A frame of another process, as its tab shows it.
struct Remote {
    /// Its `iframe`, in the tab's document.
    owner: BackendNodeId,
    /// Where its viewport is in the tab's.
    offset: (f64, f64),
    /// Where the tab's viewport begins in its document.
    shown: page::VisualViewport,
}

impl Act {
    /// The farthest a scroll turns the wheel each way, in CSS pixels, as a
    /// person's turn in the live view.
    pub const MAX_SCROLL: i32 = 10_000;
}

impl Key {
    /// The keys `browser_key` presses.
    pub const ALL: [Self; 15] = [
        Self::new("Enter", "Enter", "Enter", 13, Some("\r")),
        Self::new("Escape", "Escape", "Escape", 27, None),
        Self::new("Tab", "Tab", "Tab", 9, None),
        Self {
            name: "Shift+Tab",
            stroke: Stroke {
                modifiers: Stroke::SHIFT,
                ..Self::new("", "Tab", "Tab", 9, None).stroke
            },
        },
        Self::new("ArrowUp", "ArrowUp", "ArrowUp", 38, None),
        Self::new("ArrowDown", "ArrowDown", "ArrowDown", 40, None),
        Self::new("ArrowLeft", "ArrowLeft", "ArrowLeft", 37, None),
        Self::new("ArrowRight", "ArrowRight", "ArrowRight", 39, None),
        Self::new("PageUp", "PageUp", "PageUp", 33, None),
        Self::new("PageDown", "PageDown", "PageDown", 34, None),
        Self::new("Home", "Home", "Home", 36, None),
        Self::new("End", "End", "End", 35, None),
        Self::new("Backspace", "Backspace", "Backspace", 8, None),
        Self::new("Delete", "Delete", "Delete", 46, None),
        Self::new("Space", " ", "Space", 32, Some(" ")),
    ];

    /// The key named `name`, ignoring case.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::ALL
            .into_iter()
            .find(|key| key.name.eq_ignore_ascii_case(name))
    }

    const fn new(
        name: &'static str,
        key: &'static str,
        code: &'static str,
        code_number: u32,
        text: Option<&'static str>,
    ) -> Self {
        Self {
            name,
            stroke: Stroke {
                key,
                code,
                code_number,
                text,
                modifiers: 0,
                commands: &[],
            },
        }
    }

    fn named_stroke(name: &str) -> Stroke {
        Self::named(name).expect("A key of the whitelist").stroke
    }
}

impl Stroke {
    const CONTROL: u32 = 2;
    const SHIFT: u32 = 8;
    /// Selects all of what the focused field holds.
    const SELECT_ALL: Self = Self {
        key: "a",
        code: "KeyA",
        code_number: 65,
        text: None,
        modifiers: Self::CONTROL,
        commands: &["selectAll"],
    };
}

impl Open {
    /// The most options of a list chosen from with its keys.
    const MAX_OPTIONS: usize = 1000;
    /// The most option names a refusal lists.
    const MAX_LISTED: usize = 30;
    /// How long a click on a thing for a file has to open a file chooser.
    const CHOOSER: Duration = Duration::from_secs(2);
    /// How long each event of a press and its release may wait for its
    /// answer.
    const INPUT: Duration = Duration::from_secs(5);
    /// The longest a click waits for its tab to be drawn anew
    /// ([`Self::drawn`]).
    const DRAWN: Duration = Duration::from_millis(300);
    /// The moves a drag makes from its press to its release, so that a
    /// page's code sees the mouse move as a hand moves it.
    const DRAG_MOVES: u32 = 10;
    /// The roles of what one checks and unchecks.
    const CHECKABLE: [&str; 5] = [
        "checkbox",
        "menuitemcheckbox",
        "menuitemradio",
        "radio",
        "switch",
    ];
    /// What a reference whose thing went says.
    const GONE: &str = "That thing is no longer on the page: read the page \
                        again for what is there now.";
    /// What a thing that shows nowhere says.
    const UNSHOWN: &str = "That thing doesn't show on the page now, so it \
                           can't be acted on: read the page again.";

    /// Does `act` in `target`'s tab, `session`'s, then waits for what it set
    /// off, but presses only what `check` lets it, if given
    /// ([`Driver::act_checked`]). In a tab that crashed, only a reload and a
    /// step back, which take it elsewhere, are done.
    pub(super) async fn act(
        &mut self,
        computer: &dyn Machine,
        session: Option<Session>,
        target: &TargetId,
        act: Act,
        check: Option<&Check<'_>>,
    ) -> Result<Outcome, DriverError> {
        let (cdp, max_bytes) = (self.cdp.clone(), self.config.max_read);
        let cdp_session = self.tab(target)?.session.clone();
        let crashed = match Self::unless_crashed(&cdp, &cdp_session) {
            Err(crashed) if !matches!(act, Act::Reload | Act::Back) =>
                return Err(crashed),
            result => result.is_err(),
        };
        let mut taking = self.downloading.take(&cdp).await?;
        let tab = self.tab(target)?;
        let tree = match crashed {
            // Its main frame's id is its target's, and it shows no document.
            true => page::FrameTree {
                frame: page::Frame {
                    id: page::FrameId(target.0.clone()),
                    loader_id: page::LoaderId(String::new()),
                    url: String::new(),
                    mime_type: String::new(),
                },
                child_frames: Vec::new(),
            },
            false => {
                let tree = page::GetFrameTree {};
                let tree = cdp.call(Some(&cdp_session), &tree).await;
                tree.map_err(helpers::failed)?.frame_tree
            }
        };
        let main = &tree.frame;
        let mut events = cdp.events();
        let give_up = Instant::now() + Driver::LOAD;

        let did = match act {
            Act::Press(key) => {
                let pressed = Pressed::of_key(&cdp, tab, &tree, key, max_bytes);
                Self::checked(check, pressed).await?;
                Self::press(&cdp, &cdp_session, key.stroke).await?;
                None
            }
            Act::Back => {
                Self::history(&cdp, &cdp_session, false).await?;
                None
            }
            Act::Forward => {
                Self::history(&cdp, &cdp_session, true).await?;
                None
            }
            Act::Reload => {
                let reload = cdp.call(Some(&cdp_session), &page::Reload {});
                reload.await.map_err(helpers::failed)?;
                None
            }
            Act::Scroll { reference, dx, dy } => {
                let bound = -Act::MAX_SCROLL..=Act::MAX_SCROLL;
                if !bound.contains(&dx) || !bound.contains(&dy) {
                    let max = Act::MAX_SCROLL;
                    let why = format!("A scroll goes {max} pixels at most.");
                    return Err(DriverError::Failed(why));
                }
                let thing = match reference {
                    Some(reference) =>
                        Some(Thing::find(&cdp, tab, main, &reference).await?),
                    None => None,
                };
                Self::scroll(&cdp, tab, thing.as_ref(), (dx, dy)).await?;
                thing.map(|thing| thing.label)
            }
            Act::Hover { reference } => {
                let thing = Thing::find(&cdp, tab, main, &reference).await?;
                let at = Self::point(&cdp, tab, &thing.session, thing.node);
                let moved = Self::left(MouseEventKind::Moved, at.await?, false);
                Self::send_input(&cdp, &tab.session, vec![moved]).await?;
                Some(thing.label)
            }
            Act::Drag { from, to } => {
                let from = Thing::find(&cdp, tab, main, &from).await?;
                // A select-all, then a drag, would copy what it holds to
                // where it shows.
                let hides = "It hides what it holds, so no drag starts on it.";
                from.check(!from.hides, hides)?;
                let to = Thing::find(&cdp, tab, main, &to).await?;
                Self::drag(&cdp, tab, &from, &to).await?;
                Some(from.label)
            }
            Act::Check { reference, checked } => {
                let thing = Thing::find(&cdp, tab, main, &reference).await?;
                Self::set_checked(&cdp, tab, &thing, checked).await?;
                Some(thing.label)
            }
            Act::Click { reference } => {
                let thing = Thing::find(&cdp, tab, main, &reference).await?;
                let disabled = "It is disabled, so a click would do nothing \
                                now.";
                thing.check(!thing.disabled, disabled)?;
                let pressed = Pressed::clicked(&cdp, tab, main, &thing);
                Self::checked(check, pressed).await?;
                Self::click(&cdp, tab, &thing.session, thing.node).await?;
                Some(thing.label)
            }
            Act::Type {
                reference,
                text,
                enter,
            } => {
                let thing = Thing::find(&cdp, tab, main, &reference).await?;
                match &text {
                    Typed::Text(text) =>
                        Self::type_into(&cdp, tab, &thing, text).await?,
                    Typed::Guarded(guarded) =>
                        guarded.type_into(&cdp, tab, main, &thing).await?,
                }
                if enter {
                    // The text may have changed what Enter presses.
                    let pressed =
                        Pressed::entered(&cdp, tab, main, &thing, max_bytes);
                    Self::checked(check, pressed).await?;
                    let enter = Key::named_stroke("Enter");
                    Self::press(&cdp, &tab.session, enter).await?;
                }
                Some(thing.label)
            }
            Act::Choose { reference, option } => {
                let thing = Thing::find(&cdp, tab, main, &reference).await?;
                Self::choose(&cdp, tab, &thing, &option).await?;
                Some(thing.label)
            }
            Act::Upload { reference, path } => {
                let thing = Thing::find(&cdp, tab, main, &reference).await?;
                Self::upload(&cdp, tab, main, &thing, path, check).await?;
                Some(thing.label)
            }
        };

        let wait = Wait {
            session: &cdp_session,
            target,
            frame: &main.id,
            loader: &main.loader_id,
        };
        let waited = wait.run(&mut events, &mut taking, give_up).await;
        let before = &main.loader_id;
        let after = self.after(session, target, before, did, waited, give_up);
        let mut outcome = after.await?;
        outcome.happened.downloads = taking.finish(computer).await;
        Ok(outcome)
    }

    /// Refuses, with its sentence, what `check` refuses of what `pressed`
    /// names, if there is a check; else `pressed` isn't asked.
    async fn checked(
        check: Option<&Check<'_>>,
        pressed: impl Future<Output = Result<Option<Pressed>, DriverError>>,
    ) -> Result<(), DriverError> {
        let Some(check) = check else {
            return Ok(());
        };
        check(pressed.await?.as_ref()).map_err(DriverError::Failed)
    }

    /// What an act in `target`'s tab, whose document was `before`, came to,
    /// once [`Wait`] is done: a tab it opened, which becomes `session`'s, or
    /// the page it went to, or the page's lines that changed.
    async fn after(
        &mut self,
        session: Option<Session>,
        target: &TargetId,
        before: &page::LoaderId,
        did: Option<String>,
        waited: Waited,
        give_up: Instant,
    ) -> Result<Outcome, DriverError> {
        let mut dialogs = self.tab(target)?.take_dialogs();
        let tabs = self.tab_list().await?;
        let opened = waited.opened.and_then(|opened| {
            let tab = tabs.iter().find(|(_, info)| info.target_id == opened);
            tab.map(|(number, _)| (*number, opened))
        });
        if let Some((number, opened)) = opened {
            self.sessions.in_use.insert(session, opened.clone());
            // Before it is attached, whose lifecycle events then come again.
            let mut events = self.cdp.events();
            self.bound(Some(&opened)).await?;
            self.use_tab(&opened).await?;
            let loaded = self.settle_tab(&mut events, &opened, give_up);
            let loading = !loaded.await?;
            let loaded = self.read(&opened, loading).await?;
            dialogs.extend(self.tab(&opened)?.take_dialogs());
            return Ok(Outcome {
                did,
                shown: Shown::Page {
                    loaded,
                    new_tab: Some(number),
                },
                happened: Happened {
                    dialogs,
                    ..Happened::default()
                },
            });
        }

        let last = mem::take(&mut self.tab(target)?.last);
        let loaded = self.read(target, waited.loading).await?;
        let tab = self.tab(target)?;
        dialogs.extend(tab.take_dialogs());
        let shown = match tab.refs.is_of(before) {
            true => {
                let (changed, fewer) = loaded.text.changed(&last);
                Shown::Changed { changed, fewer }
            }
            false => Shown::Page {
                loaded,
                new_tab: None,
            },
        };
        Ok(Outcome {
            did,
            shown,
            happened: Happened {
                dialogs,
                ..Happened::default()
            },
        })
    }

    /// Clicks `node` of `session`'s frame of `tab`, with the mouse, at its
    /// [`Self::point`].
    async fn click(
        cdp: &Arc<Cdp>,
        tab: &Tab,
        session: &SessionId,
        node: BackendNodeId,
    ) -> Result<(), DriverError> {
        let at = Self::point(cdp, tab, session, node).await?;
        let events = vec![
            Self::left(MouseEventKind::Moved, at, false),
            Self::left(MouseEventKind::Pressed, at, true),
            Self::left(MouseEventKind::Released, at, false),
        ];
        Self::send_input(cdp, &tab.session, events).await
    }

    /// The mouse's event of `kind` at `(x, y)` of the tab's viewport, by its
    /// left button: a move holds it if `held`.
    fn left(
        kind: MouseEventKind,
        (x, y): (f64, f64),
        held: bool,
    ) -> input::DispatchMouseEvent {
        let (button, click_count) = match kind {
            MouseEventKind::Pressed | MouseEventKind::Released => ("left", 1),
            _ if held => ("left", 0),
            _ => ("none", 0),
        };
        let pressed = matches!(kind, MouseEventKind::Pressed);
        input::DispatchMouseEvent {
            kind,
            x,
            y,
            button,
            buttons: u32::from(pressed || held),
            click_count,
            modifiers: 0,
            delta_x: None,
            delta_y: None,
        }
    }

    /// Turns the mouse's wheel by `(dx, dy)` CSS pixels, over `thing`, at its
    /// [`Self::point`], or else over the middle of `tab`'s viewport.
    async fn scroll(
        cdp: &Arc<Cdp>,
        tab: &Tab,
        thing: Option<&Thing>,
        (dx, dy): (i32, i32),
    ) -> Result<(), DriverError> {
        let (x, y) = match thing {
            Some(thing) =>
                Self::point(cdp, tab, &thing.session, thing.node).await?,
            None => {
                let metrics = page::GetLayoutMetrics {};
                let metrics = cdp.call(Some(&tab.session), &metrics).await;
                let shown = metrics.map_err(helpers::failed)?;
                let shown = shown.css_layout_viewport;
                (shown.client_width / 2.0, shown.client_height / 2.0)
            }
        };
        let wheel = input::DispatchMouseEvent {
            kind: MouseEventKind::Wheel,
            delta_x: Some(dx.into()),
            delta_y: Some(dy.into()),
            ..Self::left(MouseEventKind::Wheel, (x, y), false)
        };
        Self::send_input(cdp, &tab.session, vec![wheel]).await
    }

    /// Drags `from` onto `to` with the mouse's left button: a press at
    /// `from`'s [`Self::point`], [`Self::DRAG_MOVES`] moves to `to`'s, and a
    /// release there. Finding `to`'s point may scroll the page, so `from`'s
    /// is found again, and the drag is refused if that scrolls it back: the
    /// two don't show at once.
    async fn drag(
        cdp: &Arc<Cdp>,
        tab: &Tab,
        from: &Thing,
        to: &Thing,
    ) -> Result<(), DriverError> {
        let (from_on, to_on) =
            ((&from.session, from.node), (&to.session, to.node));
        Self::point(cdp, tab, from_on.0, from_on.1).await?;
        let end = Self::point(cdp, tab, to_on.0, to_on.1).await?;
        let shown = Self::shown(cdp, tab).await?;
        let start = Self::point(cdp, tab, from_on.0, from_on.1).await?;
        let apart = "It and the thing to drag it onto don't show at once, so \
                     it wasn't dragged: scroll so that both show, then drag.";
        from.check(Self::shown(cdp, tab).await? == shown, apart)?;

        let steps = f64::from(Self::DRAG_MOVES);
        let moves = (1..=Self::DRAG_MOVES).map(|n| {
            let part = f64::from(n) / steps;
            let x = start.0 + (end.0 - start.0) * part;
            let y = start.1 + (end.1 - start.1) * part;
            Self::left(MouseEventKind::Moved, (x, y), true)
        });
        let events = [
            Self::left(MouseEventKind::Moved, start, false),
            Self::left(MouseEventKind::Pressed, start, true),
        ];
        let events = events.into_iter().chain(moves);
        let release = Self::left(MouseEventKind::Released, end, false);
        let events = events.chain([release]).collect();
        Self::send_input(cdp, &tab.session, events).await
    }

    /// Where `tab`'s viewport begins in its document.
    async fn shown(cdp: &Cdp, tab: &Tab) -> Result<(f64, f64), DriverError> {
        let metrics = page::GetLayoutMetrics {};
        let metrics = cdp.call(Some(&tab.session), &metrics).await;
        let shown = metrics.map_err(helpers::failed)?.css_visual_viewport;
        Ok((shown.page_x, shown.page_y))
    }

    /// Checks `thing`, or unchecks it, as `checked` says: with a click,
    /// unless it is so already. Fails unless it is so after.
    async fn set_checked(
        cdp: &Arc<Cdp>,
        tab: &Tab,
        thing: &Thing,
        checked: bool,
    ) -> Result<(), DriverError> {
        let checkable = Self::CHECKABLE.contains(&thing.role.as_str());
        let not = "It can't be checked or unchecked: it isn't a checkbox, a \
                   radio button or a switch.";
        thing.check(checkable, not)?;
        let disabled = "It is disabled, so it can't be checked or unchecked \
                        now.";
        thing.check(!thing.disabled, disabled)?;
        if thing.checked == checked {
            return Ok(());
        }
        let radio = thing.role.ends_with("radio");
        let unradio = "A radio button is unchecked by checking another of \
                       its group.";
        thing.check(checked || !radio, unradio)?;

        Self::click(cdp, tab, &thing.session, thing.node).await?;
        // Unless it went, as with its page.
        let still = match checked {
            true => "It is still unchecked after the click.",
            false => "It is still checked after the click.",
        };
        let now = thing.checked_now(cdp).await;
        thing.check(now.is_none_or(|now| now == checked), still)
    }

    /// Where a click on `node` of `session`'s frame lands, in `tab`'s
    /// viewport: once it is scrolled into view and [`Self::drawn`], the
    /// first of its points ([`helpers::points`]) where a click reaches it.
    /// Fails if none does, saying what covers it at the first point
    /// something does, or else that each point would land on what holds it,
    /// or off the page.
    async fn point(
        cdp: &Cdp,
        tab: &Tab,
        session: &SessionId,
        node: BackendNodeId,
    ) -> Result<(f64, f64), DriverError> {
        let unshown = || DriverError::Failed(Self::UNSHOWN.to_owned());
        let on = Some(session);
        let scroll = dom::ScrollIntoViewIfNeeded {
            backend_node_id: node,
        };
        cdp.call(on, &scroll).await.map_err(|_| unshown())?;
        Self::drawn(cdp, tab).await;
        let quads = dom::GetContentQuads {
            backend_node_id: node,
        };
        let quads = cdp.call(on, &quads).await.map_err(|_| unshown())?;
        let metrics = cdp.call(on, &page::GetLayoutMetrics {}).await;
        let metrics = metrics.map_err(|_| unshown())?;
        let points =
            helpers::points(&quads.quads, &metrics.css_layout_viewport);
        if points.is_empty() {
            return Err(unshown());
        }
        let remote = match *session == tab.session {
            true => None,
            false => Some(Remote::of(cdp, tab, session).await?),
        };
        let (dx, dy) = remote.as_ref().map_or((0.0, 0.0), |it| it.offset);

        let (mut around, mut around_owner, mut over) = (None, None, None);
        for (x, y) in points {
            let shown = &metrics.css_visual_viewport;
            let hit = Self::hit(cdp, session, node, (x, y), shown, &mut around);
            // What it reached, and the session of the frame it is in.
            let mut hit = (session, hit.await);
            let in_tab = (x + dx, y + dy);
            // A frame of another process knows nothing of what its tab shows
            // over it, so the tab's own hit test must find the frame's
            // `iframe` at the point too.
            if let (_, Some(Hit::It)) = hit
                && let Some(remote) = &remote
            {
                let (owner, shown) = (remote.owner, &remote.shown);
                let hit_in_tab = Self::hit(
                    cdp,
                    &tab.session,
                    owner,
                    in_tab,
                    shown,
                    &mut around_owner,
                );
                hit = (&tab.session, hit_in_tab.await);
            }
            match hit {
                (_, Some(Hit::It)) => return Ok(in_tab),
                (_, Some(Hit::Around) | None) => (),
                (on, Some(Hit::Over(it))) => {
                    over.get_or_insert((on, it));
                }
            }
        }
        let Some((on, over)) = over else {
            return Err(tab.words.unreached());
        };
        let names = Self::names(cdp, &tab.refs, on).await?;
        let over = over.map_or("something without a name".to_owned(), |it| {
            names.label(&it)
        });
        Err(helpers::refusal(
            "Something else shows where a click on it would land, so it \
             wasn't clicked: over_it says what. Close or act on that first.",
            Named::Over,
            over,
        ))
    }

    /// Waits until the browser has drawn `tab` anew, for [`Self::DRAWN`] at
    /// most. The browser sends a press to the frame that its last drawn
    /// picture shows at the point, so right after a scroll a press may go
    /// where the thing was. The browser takes a picture of a tab only once
    /// it has drawn it anew, so taking one waits for that. Its answer, the
    /// picture whole, is dropped without being decoded. A page's code can
    /// hold up its drawing, so at the bound the click goes on regardless.
    async fn drawn(cdp: &Cdp, tab: &Tab) {
        // The cheapest picture.
        let picture = page::CaptureScreenshot {
            format: "jpeg",
            optimize_for_speed: true,
            quality: 1,
        };
        let drawn = cdp.call(Some(&tab.session), &picture);
        let _ = time::timeout(Self::DRAWN, drawn).await;
    }

    /// What a click at `point` of `session`'s viewport, which begins at
    /// `shown` in its document, would reach is to `node`, or `None` if no
    /// node is there, as off the page. `around` keeps `node`'s ancestors
    /// once a call has fetched them.
    async fn hit(
        cdp: &Cdp,
        session: &SessionId,
        node: BackendNodeId,
        point: (f64, f64),
        shown: &page::VisualViewport,
        around: &mut Option<HashSet<BackendNodeId>>,
    ) -> Option<Hit> {
        let at = dom::GetNodeForLocation::at(point, shown);
        let hit = cdp.call(Some(session), &at).await.ok()?.backend_node_id;
        if hit == node {
            return Some(Hit::It);
        }
        let chain = Self::chain(cdp, session, hit).await;
        if chain.iter().any(|ax| ax.backend_dom_node_id == Some(node)) {
            return Some(Hit::It);
        }
        if around.is_none() {
            let chain = Self::chain(cdp, session, node).await;
            let ancestors = chain.iter().skip(1);
            let ancestors = ancestors.filter_map(|ax| ax.backend_dom_node_id);
            *around = Some(ancestors.collect());
        }
        if around.as_ref().is_some_and(|around| around.contains(&hit)) {
            return Some(Hit::Around);
        }

        let named = chain.into_iter().find(|ax| {
            !ax.ignored
                && ax.name.as_ref().is_some_and(|name| {
                    name.value
                        .as_ref()
                        .and_then(Value::as_str)
                        .is_some_and(|name| !name.trim().is_empty())
                })
        });
        Some(Hit::Over(named.map(Box::new)))
    }

    /// `node`'s accessibility node, then its ancestors, each at most once,
    /// with those the tree ignores.
    async fn chain(
        cdp: &Cdp,
        session: &SessionId,
        node: BackendNodeId,
    ) -> Vec<AxNode> {
        let tree = accessibility::GetPartialAxTree {
            backend_node_id: node,
            fetch_relatives: true,
        };
        let nodes = match cdp.call(Some(session), &tree).await {
            Ok(tree) => tree.nodes,
            Err(_) => Vec::new(),
        };
        let by_id = nodes.iter().map(|ax| (ax.node_id.as_str(), ax));
        let by_id = by_id.collect::<HashMap<_, _>>();
        let mut chain = Vec::new();
        let mut at =
            nodes.iter().find(|ax| ax.backend_dom_node_id == Some(node));
        while let Some(ax) = at
            && chain.len() < nodes.len()
        {
            chain.push(ax.clone());
            at = ax
                .parent_id
                .as_deref()
                .and_then(|id| by_id.get(id).copied());
        }
        chain
    }

    /// Replaces what `thing` holds with `text`, as typed.
    async fn type_into(
        cdp: &Arc<Cdp>,
        tab: &Tab,
        thing: &Thing,
        text: &str,
    ) -> Result<(), DriverError> {
        thing.check_typeable(&tab.words)?;
        Self::click_and_focus(cdp, tab, thing).await?;
        Self::press(cdp, &tab.session, Stroke::SELECT_ALL).await?;
        match text.is_empty() {
            true =>
                Self::press(cdp, &tab.session, Key::named_stroke("Backspace"))
                    .await?,
            false => {
                let insert = input::InsertText {
                    text: text.to_owned(),
                };
                let on = Some(&tab.session);
                cdp.call(on, &insert).await.map_err(helpers::failed)?;
            }
        }
        Ok(())
    }

    /// Clicks `thing`, then focuses it, should the click have moved the
    /// focus elsewhere.
    async fn click_and_focus(
        cdp: &Arc<Cdp>,
        tab: &Tab,
        thing: &Thing,
    ) -> Result<(), DriverError> {
        Self::click(cdp, tab, &thing.session, thing.node).await?;
        let focus = dom::Focus {
            backend_node_id: thing.node,
        };
        let on = Some(&thing.session);
        cdp.call(on, &focus).await.map_err(helpers::failed)?;
        Ok(())
    }

    /// Chooses the option of `thing`, a `select`, shown as `option`: with
    /// a click on it in a list that shows its options, else with the
    /// list's keys, which change its choice as each is pressed.
    async fn choose(
        cdp: &Arc<Cdp>,
        tab: &Tab,
        thing: &Thing,
        option: &str,
    ) -> Result<(), DriverError> {
        thing.check(
            thing.tag == "SELECT",
            "It isn't a list to choose from. A list the page draws itself is \
             chosen from with clicks.",
        )?;
        let disabled = "It is disabled, so nothing can be chosen from it \
                        now.";
        thing.check(!thing.disabled, disabled)?;
        let options = Self::options(cdp, thing).await?;
        let wanted = option.trim();
        let found = options
            .iter()
            .position(|option| option.name.trim() == wanted)
            .or_else(|| {
                options.iter().position(|option| {
                    option.name.trim().eq_ignore_ascii_case(wanted)
                })
            });
        let Some(index) = found else {
            let names = options.iter().take(Self::MAX_LISTED);
            let names = names.map(|option| option.name.as_str());
            let names = names.collect::<Vec<_>>();
            return Err(helpers::refusal(
                "It has no option shown as that: options lists its first.",
                Named::Options,
                names.join("\n"),
            ));
        };
        let chosen = &options[index];
        thing.check(!chosen.disabled, "That option is disabled.")?;

        if thing.role == "listbox" {
            return Self::click(cdp, tab, &thing.session, chosen.node).await;
        }
        let focus = dom::Focus {
            backend_node_id: thing.node,
        };
        cdp.call(Some(&thing.session), &focus)
            .await
            .map_err(helpers::failed)?;
        // The keys skip disabled options.
        let enabled = options.iter().filter(|option| !option.disabled);
        let enabled = enabled.collect::<Vec<_>>();
        thing.check(
            enabled.len() <= Self::MAX_OPTIONS,
            "It has too many options to choose from.",
        )?;
        let place = |at: usize| {
            enabled
                .iter()
                .position(|option| option.node == options[at].node)
        };
        let to = place(index).unwrap_or_default();
        let from = options.iter().position(|option| option.selected);
        let from = from.and_then(place);
        let last = enabled.len().saturating_sub(1);
        // From where it is, or from the first or the last.
        let mut ways = vec![(Some("Home"), to), (Some("End"), last - to)];
        if let Some(from) = from {
            ways.push((None, from.abs_diff(to)));
        }
        let (start, steps) = ways
            .into_iter()
            .min_by_key(|(start, steps)| steps + usize::from(start.is_some()))
            .expect("Three ways");
        let step = match (start, from) {
            (Some("End"), _) => "ArrowUp",
            (None, Some(from)) if from > to => "ArrowUp",
            _ => "ArrowDown",
        };
        let keys = start.into_iter().chain(iter::repeat_n(step, steps));
        for key in keys {
            Self::press(cdp, &tab.session, Key::named_stroke(key)).await?;
        }

        let options = Self::options(cdp, thing).await?;
        let chosen = options.get(index).is_some_and(|option| option.selected);
        thing.check(chosen, "The list didn't take the choice.")
    }

    /// The options of `thing`, a list.
    async fn options(
        cdp: &Cdp,
        thing: &Thing,
    ) -> Result<Vec<ListOption>, DriverError> {
        let query = accessibility::QueryAxTree {
            backend_node_id: thing.node,
            role: "option".to_owned(),
        };
        let tree = cdp.call(Some(&thing.session), &query).await;
        let nodes = tree.map_err(helpers::failed)?.nodes;
        let options = nodes.iter().filter_map(|ax| {
            let flag = |name| {
                ax.properties.iter().any(|property| {
                    property.name == name
                        && property.value.value == Some(Value::Bool(true))
                })
            };
            Some(ListOption {
                name: thing.names.name(ax).into_owned(),
                disabled: flag("disabled"),
                selected: flag("selected"),
                node: ax.backend_dom_node_id?,
            })
        });
        Ok(options.collect())
    }

    /// Puts the file at `path` into `thing`, in `tab` of main frame `main`:
    /// sets a file field's files; else clicks it, if `check` lets it
    /// ([`Self::checked`]), with file choosers caught, then sets the files
    /// of the chooser it opened.
    async fn upload(
        cdp: &Arc<Cdp>,
        tab: &Tab,
        main: &page::Frame,
        thing: &Thing,
        path: String,
        check: Option<&Check<'_>>,
    ) -> Result<(), DriverError> {
        let disabled = "It is disabled, so it takes no file now.";
        thing.check(!thing.disabled, disabled)?;
        let on = Some(&thing.session);
        let set = |backend_node_id| dom::SetFileInputFiles {
            files: vec![path.clone()],
            backend_node_id,
        };
        let not_in = |error| {
            DriverError::Failed(format!("The file didn't go in: {error}"))
        };
        if thing.input.as_deref() == Some("file") {
            let set = cdp.call(on, &set(thing.node)).await;
            return set.map(drop).map_err(not_in);
        }

        Self::checked(check, Pressed::clicked(cdp, tab, main, thing)).await?;
        // A frame of another process sends its own page's events.
        if thing.session != tab.session {
            cdp.call(on, &page::Enable {})
                .await
                .map_err(helpers::failed)?;
        }
        let catch = |enabled| page::SetInterceptFileChooserDialog { enabled };
        cdp.call(on, &catch(true)).await.map_err(helpers::failed)?;
        let mut events = cdp.events();
        let clicked = Self::click(cdp, tab, &thing.session, thing.node).await;
        let chooser = match clicked {
            Ok(()) => {
                let opened = async {
                    while let Some(event) = events.next().await {
                        if event.parse::<inspector::TargetCrashed>(on).is_some()
                        {
                            break;
                        }
                        let parsed = event.parse::<page::FileChooserOpened>(on);
                        if let Some(opened) = parsed {
                            return Some(opened);
                        }
                    }
                    None
                };
                time::timeout(Self::CHOOSER, opened).await.ok().flatten()
            }
            Err(_) => None,
        };
        let node = chooser.as_ref().and_then(|chooser| chooser.backend_node_id);
        let set = match node {
            Some(node) => Some(cdp.call(on, &set(node)).await),
            None => None,
        };
        // Whatever came of it, so that a person's click opens one again.
        let _ = cdp.call(on, &catch(false)).await;

        clicked?;
        let opened = "It opened no file chooser, so no file went in: upload \
                      into a file field, or a button that asks for a file.";
        thing.check(chooser.is_some(), opened)?;
        let asked = "The page asked for a file in a way the browser tools \
                     can't answer.";
        let set = set.ok_or_else(|| DriverError::Failed(asked.to_owned()))?;
        set.map(drop).map_err(not_in)
    }

    /// Presses `stroke`, to what has the focus in `session`'s tab.
    async fn press(
        cdp: &Arc<Cdp>,
        session: &SessionId,
        stroke: Stroke,
    ) -> Result<(), DriverError> {
        let down = input::DispatchKeyEvent {
            kind: match stroke.text {
                Some(_) => KeyEventKind::KeyDown,
                None => KeyEventKind::RawKeyDown,
            },
            key: stroke.key.into(),
            code: stroke.code.into(),
            windows_virtual_key_code: stroke.code_number,
            text: stroke.text.map(Cow::Borrowed),
            modifiers: stroke.modifiers,
            commands: stroke.commands,
        };
        let up = input::DispatchKeyEvent {
            kind: KeyEventKind::KeyUp,
            key: down.key.clone(),
            code: down.code.clone(),
            text: None,
            commands: &[],
            ..down
        };
        Self::send_input(cdp, session, vec![down, up]).await
    }

    /// Sends `events`, as a press and its release, to `session`'s target in
    /// turn. A call dropped midway, as at the user's Stop, would leave the
    /// page with a button or key held, so they go from a task of their own,
    /// which the drop doesn't end. Each waits [`Self::INPUT`] at most for
    /// its answer, and the next goes even if one failed.
    async fn send_input<C>(
        cdp: &Arc<Cdp>,
        session: &SessionId,
        events: Vec<C>,
    ) -> Result<(), DriverError>
    where
        C: Command + Send + Sync + 'static,
        C::Returns: Send,
    {
        let (cdp, session) = (cdp.clone(), session.clone());
        // Not an `LxTask`, which would raise the task's panic here: the call
        // fails with the panic's words, as it always has.
        #[allow(clippy::disallowed_methods)]
        let sending = tokio::spawn(async move {
            let mut sent = Ok(());
            for event in &events {
                let call = cdp.call(Some(&session), event);
                let answer = time::timeout(Self::INPUT, call).await;
                let answer =
                    answer.unwrap_or(Err(CdpError::Timeout(C::METHOD)));
                sent = sent.and(answer.map(drop));
            }
            sent
        });
        let sent = sending.await;
        let sent = sent.map_err(|e| DriverError::Failed(e.to_string()))?;
        sent.map_err(helpers::failed)
    }

    /// Goes to the page before in `session`'s tab, or after if `forward`.
    async fn history(
        cdp: &Cdp,
        session: &SessionId,
        forward: bool,
    ) -> Result<(), DriverError> {
        let on = Some(session);
        let history = cdp.call(on, &page::GetNavigationHistory {}).await;
        let history = history.map_err(helpers::failed)?;
        let at = history.current_index;
        let (to, side) = match forward {
            true => (at.checked_add(1), "after"),
            false => (at.checked_sub(1), "before"),
        };
        let entry = to.and_then(|to| history.entries.get(to));
        let entry = entry.ok_or_else(|| {
            let why = format!("There is no page {side} this one in the tab.");
            DriverError::Failed(why)
        })?;
        let back = page::NavigateToHistoryEntry { entry_id: entry.id };
        cdp.call(on, &back).await.map_err(helpers::failed)?;
        Ok(())
    }

    /// The [`Names`] of `session`'s frames, by what its fields that `refs`
    /// marks hold now, failing if one that isn't gone can't be read, so that
    /// no name shows its value.
    async fn names(
        cdp: &Cdp,
        refs: &Refs,
        session: &SessionId,
    ) -> Result<Names, DriverError> {
        let mut fields = Vec::new();
        for node in refs.secrets_of(session) {
            let tree = accessibility::GetPartialAxTree {
                backend_node_id: node,
                fetch_relatives: false,
            };
            let tree = match cdp.call(Some(session), &tree).await {
                Ok(tree) => tree,
                // The browser has no such node: a field gone holds nothing.
                Err(CdpError::Refused { .. }) => continue,
                Err(error) => return Err(helpers::failed(error)),
            };
            let nodes = tree.nodes.into_iter();
            fields.extend(
                nodes.filter(|ax| ax.backend_dom_node_id == Some(node)),
            );
        }
        Ok(Names::new(&fields))
    }

    /// What `act` would press in `target`'s tab ([`Driver::pressed`]).
    pub(super) async fn pressed(
        &mut self,
        target: &TargetId,
        act: &Act,
    ) -> Result<Option<Pressed>, DriverError> {
        let (cdp, max_bytes) = (self.cdp.clone(), self.config.max_read);
        let tab = self.tab(target)?;
        Self::unless_crashed(&cdp, &tab.session)?;
        let tree = cdp.call(Some(&tab.session), &page::GetFrameTree {}).await;
        let tree = tree.map_err(helpers::failed)?.frame_tree;
        Pressed::of_act(&cdp, tab, &tree, act, max_bytes).await
    }

    /// The element that holds the page's focus in `tab`, whose frame tree
    /// is `tree`, by its session and node, unless its document does: found
    /// in the trees of the tab's frames, as a read finds them, of
    /// `max_bytes` in all at most. A frame too large for what is left, or
    /// that went, is left out.
    ///
    /// A frame's element that holds the focus passes it to its frame, whose
    /// tree comes later, so the search goes on: a browser may mark both
    /// that element and its document's root.
    async fn focused(
        cdp: &Cdp,
        tab: &Tab,
        tree: &page::FrameTree,
        max_bytes: usize,
    ) -> Result<Option<(SessionId, BackendNodeId)>, DriverError> {
        let others = Self::frames_of(tab, tree).into_iter();
        let others = others.map(|(session, id, _)| (session, id));
        let frames = iter::once((tab.session.clone(), None)).chain(others);
        let mut left = max_bytes;
        for (session, id) in frames.take(Self::MAX_FRAMES) {
            let nodes = match Self::tree(cdp, &session, id, left).await {
                Ok((tree, bytes)) => {
                    left -= bytes;
                    tree.nodes
                }
                Err(CdpError::Refused { .. } | CdpError::TooLarge(_)) =>
                    continue,
                Err(error) => return Err(helpers::failed(error)),
            };
            // The root of the frame whose document holds the page's focus
            // holds it too.
            let Some((root, nodes)) = nodes.split_first() else {
                continue;
            };
            if !is_focused(root) {
                continue;
            }
            let node = nodes.iter().find(|ax| is_focused(ax));
            let Some(node) = node.and_then(|ax| ax.backend_dom_node_id) else {
                return Ok(None);
            };
            if !Self::is_frame(cdp, &session, node).await? {
                return Ok(Some((session, node)));
            }
        }
        Ok(None)
    }

    /// Whether element `node` of `session`'s holds a frame: an `iframe` or
    /// a `frame`, whatever role it takes.
    async fn is_frame(
        cdp: &Cdp,
        session: &SessionId,
        node: BackendNodeId,
    ) -> Result<bool, DriverError> {
        let gone = || DriverError::Failed(Self::GONE.to_owned());
        let describe = dom::DescribeNode {
            backend_node_id: node,
        };
        let described = cdp.call(Some(session), &describe).await;
        let name = described.map_err(|_| gone())?.node.node_name;
        let frames = ["IFRAME", "FRAME"];
        Ok(frames.iter().any(|frame| name.eq_ignore_ascii_case(frame)))
    }

    /// Element `node`'s accessibility node in `session`.
    async fn ax_node(
        cdp: &Cdp,
        session: &SessionId,
        node: BackendNodeId,
    ) -> Result<AxNode, DriverError> {
        let gone = || DriverError::Failed(Self::GONE.to_owned());
        let tree = accessibility::GetPartialAxTree {
            backend_node_id: node,
            fetch_relatives: false,
        };
        let tree = cdp.call(Some(session), &tree).await.map_err(|_| gone())?;
        let mut nodes = tree.nodes.into_iter();
        let ax = nodes.find(|ax| ax.backend_dom_node_id == Some(node));
        ax.ok_or_else(gone)
    }

    /// Element `node`'s accessibility node in `session`, and the root of
    /// its document, which names its frame.
    async fn rooted(
        cdp: &Cdp,
        session: &SessionId,
        node: BackendNodeId,
    ) -> Result<(AxNode, AxNode), DriverError> {
        let gone = || DriverError::Failed(Self::GONE.to_owned());
        let tree = accessibility::GetPartialAxTree {
            backend_node_id: node,
            fetch_relatives: true,
        };
        let nodes = cdp.call(Some(session), &tree).await.map_err(|_| gone())?;
        let nodes = nodes.nodes;
        let ax = nodes.iter().find(|ax| ax.backend_dom_node_id == Some(node));
        let ax = ax.ok_or_else(gone)?;
        // Up from it to the root, each node at most once.
        let mut root = ax;
        for _ in 0..nodes.len() {
            if root.frame_id.is_some() {
                return Ok((ax.clone(), root.clone()));
            }
            let parent = root.parent_id.as_ref().and_then(|parent| {
                nodes.iter().find(|ax| ax.node_id == *parent)
            });
            root = parent.ok_or_else(gone)?;
        }
        Err(gone())
    }
}

impl Pressed {
    /// What `act` would press in `tab`, whose frame tree is `tree`
    /// ([`Driver::pressed`]), its trees read to `max_bytes` at most.
    async fn of_act(
        cdp: &Cdp,
        tab: &Tab,
        tree: &page::FrameTree,
        act: &Act,
        max_bytes: usize,
    ) -> Result<Option<Self>, DriverError> {
        let main = &tree.frame;
        match act {
            Act::Click { reference } => {
                let thing = Thing::find(cdp, tab, main, reference).await?;
                Self::clicked(cdp, tab, main, &thing).await
            }
            Act::Press(key) =>
                Self::of_key(cdp, tab, tree, *key, max_bytes).await,
            Act::Type {
                reference,
                enter: true,
                ..
            } => {
                let thing = Thing::find(cdp, tab, main, reference).await?;
                Self::entered(cdp, tab, main, &thing, max_bytes).await
            }
            _ => Ok(None),
        }
    }

    /// Element `node` of `session`'s, in `tab`, whose main frame is `main`.
    async fn of(
        cdp: &Cdp,
        tab: &Tab,
        main: &page::Frame,
        session: &SessionId,
        node: BackendNodeId,
    ) -> Result<Self, DriverError> {
        let names = Open::names(cdp, &tab.refs, session).await?;
        let (ax, root) = Open::rooted(cdp, session, node).await?;
        Ok(Self::new(&ax, &root, &names, main))
    }

    /// What a click on `thing` presses: the thing.
    async fn clicked(
        cdp: &Cdp,
        tab: &Tab,
        main: &page::Frame,
        thing: &Thing,
    ) -> Result<Option<Self>, DriverError> {
        let pressed = Self::of(cdp, tab, main, &thing.session, thing.node);
        pressed.await.map(Some)
    }

    /// What `key` presses in `tab`, whose frame tree is `tree`: for Enter or
    /// Space, the element that holds the page's focus, but for Enter in a
    /// field that submits its form, that form's default button
    /// ([`Self::submitted`]). `None` for another key, or where no element
    /// is found to hold the focus, which is no sign that the key does
    /// nothing ([`Driver::pressed`]).
    async fn of_key(
        cdp: &Cdp,
        tab: &Tab,
        tree: &page::FrameTree,
        key: Key,
        max_bytes: usize,
    ) -> Result<Option<Self>, DriverError> {
        if !["Enter", "Space"].contains(&key.name) {
            return Ok(None);
        }
        let main = &tree.frame;
        let focused = Open::focused(cdp, tab, tree, max_bytes).await?;
        let Some((session, node)) = focused else {
            return Ok(None);
        };
        if key.name == "Enter" {
            let gone = || DriverError::Failed(Open::GONE.to_owned());
            let describe = dom::DescribeNode {
                backend_node_id: node,
            };
            let described = cdp.call(Some(&session), &describe).await;
            let described = described.map_err(|_| gone())?.node;
            let kind =
                form::input_type(&described.node_name, &described.attributes);
            if kind.is_some_and(|kind| form::submits(&kind)) {
                return Self::submitted(
                    cdp, tab, main, &session, node, max_bytes,
                )
                .await;
            }
        }
        Self::of(cdp, tab, main, &session, node).await.map(Some)
    }

    /// What Enter in `thing`, once typed into, presses: if it is a field
    /// that submits its form ([`form::submits`]), the form's default button
    /// ([`Self::submitted`]). `None` otherwise, which is no sign that Enter
    /// does nothing ([`Driver::pressed`]).
    async fn entered(
        cdp: &Cdp,
        tab: &Tab,
        main: &page::Frame,
        thing: &Thing,
        max_bytes: usize,
    ) -> Result<Option<Self>, DriverError> {
        match thing.input.as_deref().is_some_and(form::submits) {
            true => {
                let (session, node) = (&thing.session, thing.node);
                Self::submitted(cdp, tab, main, session, node, max_bytes).await
            }
            false => Ok(None),
        }
    }

    /// The default button of the form of `field`, an `input` of
    /// `session`'s, if it has one ([`form::default_button`]), from its
    /// document's DOM, of `max_bytes` at most.
    async fn submitted(
        cdp: &Cdp,
        tab: &Tab,
        main: &page::Frame,
        session: &SessionId,
        field: BackendNodeId,
        max_bytes: usize,
    ) -> Result<Option<Self>, DriverError> {
        let (_, root) = Open::rooted(cdp, session, field).await?;
        let document = root.backend_dom_node_id;
        let document = document
            .ok_or_else(|| DriverError::Failed(Open::GONE.to_owned()))?;
        let failed = |error| match error {
            CdpError::TooLarge(_) => tab.words.too_large(),
            error => helpers::failed(error),
        };
        // A DOM of too many nodes is built whole before any bound refuses
        // it ([`Open::MAX_NODES`]).
        if Open::too_many_nodes(cdp, session).await.map_err(failed)? {
            return Err(tab.words.too_large());
        }
        let describe = dom::DescribeTree {
            backend_node_id: document,
            depth: -1,
            pierce: true,
        };
        let tree = cdp.call_within(Some(session), &describe, max_bytes).await;
        let (tree, _) = tree.map_err(failed)?;
        let button =
            form::default_button(&tree.node, field).map_err(|error| {
                let method = dom::DescribeTree::METHOD;
                helpers::failed(CdpError::Unreadable { method, error })
            })?;
        let Some(button) = button else {
            return Ok(None);
        };
        let names = Open::names(cdp, &tab.refs, session).await?;
        // A button that shows nowhere, as one the page hides, is a node of
        // no parent here, so the frame is taken from the field.
        let ax = Open::ax_node(cdp, session, button).await?;
        Ok(Some(Self::new(&ax, &root, &names, main)))
    }

    /// `ax`, of the document whose root is `root`, with its name as `names`
    /// shows it, in a tab whose main frame is `main`.
    fn new(
        ax: &AxNode,
        root: &AxNode,
        names: &Names,
        main: &page::Frame,
    ) -> Self {
        let host = |url: &str| {
            let url = Url::parse(url).ok()?;
            url.host_str().map(str::to_owned)
        };
        let frame_host = host(url_of(root));
        Self {
            role: role(ax).to_owned(),
            name: names.name(ax).into_owned(),
            frame_host: frame_host
                .filter(|frame| host(&main.url).as_ref() != Some(frame)),
        }
    }
}

impl Thing {
    /// The thing `reference` names in `tab`, whose main frame is `main`.
    async fn find(
        cdp: &Cdp,
        tab: &Tab,
        main: &page::Frame,
        reference: &str,
    ) -> Result<Self, DriverError> {
        let gone = || DriverError::Failed(Open::GONE.to_owned());
        let found = tab.refs.node(&main.loader_id, reference);
        let (session, node) = found.map_err(DriverError::Failed)?.clone();
        let names = Open::names(cdp, &tab.refs, &session).await?;
        let ax = Open::ax_node(cdp, &session, node).await?;
        let describe = dom::DescribeNode {
            backend_node_id: node,
        };
        let described = cdp.call(Some(&session), &describe).await;
        let described = described.map_err(|_| gone())?.node;

        let flag = |name| property(&ax, name) == Some(&Value::Bool(true));
        Ok(Self {
            label: names.label(&ax),
            role: role(&ax).to_owned(),
            input: form::input_type(
                &described.node_name,
                &described.attributes,
            ),
            tag: described.node_name,
            disabled: flag("disabled"),
            editable: property(&ax, "editable").is_some_and(|value| {
                value.as_str().is_some_and(|editable| !editable.is_empty())
            }),
            readonly: flag("readonly"),
            checked: Self::is_checked(&ax),
            hides: tab.refs.hides(&session, node)
                || helpers::is_password(&described.attributes),
            session,
            node,
            names,
        })
    }

    /// Whether `ax` is checked, not unchecked or mixed.
    fn is_checked(ax: &AxNode) -> bool {
        let checked = ax.properties.iter().find(|p| p.name == "checked");
        let checked = checked.and_then(|p| p.value.value.as_ref());
        checked.and_then(Value::as_str) == Some("true")
    }

    /// Whether it is checked now, unless it went.
    async fn checked_now(&self, cdp: &Cdp) -> Option<bool> {
        let tree = accessibility::GetPartialAxTree {
            backend_node_id: self.node,
            fetch_relatives: false,
        };
        let tree = cdp.call(Some(&self.session), &tree).await.ok()?;
        let mut nodes = tree.nodes.iter();
        let ax = nodes.find(|ax| ax.backend_dom_node_id == Some(self.node))?;
        Some(Self::is_checked(ax))
    }

    /// Fails, naming the thing, unless one can type into it.
    fn check_typeable(&self, words: &Words) -> Result<(), DriverError> {
        self.check(self.tag != "SELECT", &words.a_list())?;
        self.check(self.editable, "It can't be typed into.")?;
        let disabled = "It is disabled, so it can't be typed into now.";
        self.check(!self.disabled, disabled)?;
        self.check(!self.readonly, "It is read-only.")
    }

    /// Fails with `why`, naming the thing, unless `ok`.
    fn check(&self, ok: bool, why: &str) -> Result<(), DriverError> {
        match ok {
            true => Ok(()),
            false => {
                let label = self.label.clone();
                Err(helpers::refusal(why, Named::Thing, label))
            }
        }
    }
}

impl Guarded {
    /// What a field that lost the focus before the text went in says.
    const MOVED: &str = "The page moved the cursor: nothing was typed.";

    /// `text`, to type only where `admit` lets it.
    pub fn new(text: String, admit: impl Admit + 'static) -> Self {
        let admit = Box::new(admit);
        Self { text, admit }
    }

    /// Replaces what `thing` holds with the text, in one insertion, if
    /// the check admits the tab's page, whose main frame is `main`, and
    /// the thing's own frame; and if, once focused and again after the
    /// select-all, the thing holds the focus and the check still admits
    /// both, as they are then.
    ///
    /// The text goes on the thing's own session. A thing in a frame of a
    /// process of its own has a session of its own, where the browser
    /// drops the text if that frame lost the focus by then. Any other
    /// thing's is the tab's, which gives it to whichever frame holds the
    /// focus.
    ///
    /// The thing is marked in the tab's references before the text goes
    /// in ([`Refs::hide`]), so that it reads hidden even if the insertion
    /// fails half-way, and nothing goes in if it can't be.
    async fn type_into(
        &self,
        cdp: &Arc<Cdp>,
        tab: &mut Tab,
        main: &page::Frame,
        thing: &Thing,
    ) -> Result<(), DriverError> {
        thing.check_typeable(&tab.words)?;
        let frame = self.frame_of(cdp, main, thing).await?;

        Open::click_and_focus(cdp, tab, thing).await?;
        self.still_focused(cdp, tab, thing, &frame).await?;
        Open::press(cdp, &tab.session, Stroke::SELECT_ALL).await?;
        self.still_focused(cdp, tab, thing, &frame).await?;
        if !tab.refs.hide(&thing.session, thing.node) {
            return Err(tab.words.too_many_secrets());
        }
        let insert = input::InsertText {
            text: self.text.clone(),
        };
        cdp.call(Some(&thing.session), &insert).await.map_err(|_| {
            let why = "The browser failed as the secret went in: read the \
                       page to see whether the field holds it.";
            DriverError::Failed(why.to_owned())
        })?;
        Ok(())
    }

    /// Refuses `thing` unless the check admits the tab's page, whose main
    /// frame is `main`, and the thing's own frame, at their addresses as
    /// the browser has them; answers the thing's frame.
    async fn frame_of(
        &self,
        cdp: &Cdp,
        main: &page::Frame,
        thing: &Thing,
    ) -> Result<page::FrameId, DriverError> {
        self.admit.page(&main.url).map_err(DriverError::Failed)?;
        let frame = FieldFrame::read(cdp, thing).await?;
        let tree = cdp.call(Some(&thing.session), &page::GetFrameTree {});
        let tree = tree.await.map_err(helpers::failed)?.frame_tree;
        let mut frames = vec![&tree];
        while let Some(at) = frames.pop() {
            if at.frame.id == frame.id {
                let field = self.admit.field(&at.frame.url);
                field.map_err(DriverError::Failed)?;
                return Ok(frame.id);
            }
            frames.extend(&at.child_frames);
        }
        Err(DriverError::Failed(Open::GONE.to_owned()))
    }

    /// Fails unless `thing` holds the page's focus, in `frame`, and the
    /// check still admits the frame's address and the tab's page, at the
    /// address its main frame has now.
    async fn still_focused(
        &self,
        cdp: &Cdp,
        tab: &Tab,
        thing: &Thing,
        frame: &page::FrameId,
    ) -> Result<(), DriverError> {
        let moved = || DriverError::Failed(Self::MOVED.to_owned());
        let now = FieldFrame::read(cdp, thing).await.map_err(|_| moved())?;
        // The page as the browser has it now, as the field's node may
        // outlive the page it was checked on.
        let tree = cdp.call(Some(&tab.session), &page::GetFrameTree {});
        let main = tree.await.map_err(|_| moved())?.frame_tree.frame;
        let held = now.focused
            && now.id == *frame
            && self.admit.field(&now.url).is_ok()
            && self.admit.page(&main.url).is_ok();
        held.then_some(()).ok_or_else(moved)
    }
}

impl FieldFrame {
    /// The frame of `thing`, a field: the root of the document it is in.
    async fn read(cdp: &Cdp, thing: &Thing) -> Result<Self, DriverError> {
        let gone = || DriverError::Failed(Open::GONE.to_owned());
        let rooted = Open::rooted(cdp, &thing.session, thing.node);
        let (field, root) = rooted.await?;
        Ok(Self {
            id: root.frame_id.clone().ok_or_else(gone)?,
            url: url_of(&root).to_owned(),
            focused: is_focused(&field) && is_focused(&root),
        })
    }
}

impl Remote {
    /// `session`'s frame, a frame of another process of `tab`.
    async fn of(
        cdp: &Cdp,
        tab: &Tab,
        session: &SessionId,
    ) -> Result<Self, DriverError> {
        let unshown = || DriverError::Failed(Open::UNSHOWN.to_owned());
        let target = tab.frames.lock().unwrap().get(session).cloned();
        let target = target.ok_or_else(unshown)?;
        let on = Some(&tab.session);
        // Its main frame's id is its target's.
        let owner = dom::GetFrameOwner {
            frame_id: page::FrameId(target.0),
        };
        let owner = cdp.call(on, &owner).await.map_err(|_| unshown())?;
        let owner = owner.backend_node_id;
        let model = dom::GetBoxModel {
            backend_node_id: owner,
        };
        let model = cdp.call(on, &model).await.map_err(|_| unshown())?;
        // Its viewport is at its `iframe`'s content box.
        let &[x, y, ..] = model.model.content.as_slice() else {
            return Err(unshown());
        };
        let metrics = cdp.call(on, &page::GetLayoutMetrics {}).await;
        let shown = metrics.map_err(|_| unshown())?.css_visual_viewport;
        Ok(Self {
            owner,
            offset: (x, y),
            shown,
        })
    }
}

impl Wait<'_> {
    /// How long a page must be quiet after an act: no request begun or
    /// done, and no navigation.
    const QUIET: Duration = Duration::from_millis(500);
    /// How long requests an act made may take to be done.
    const REQUESTS: Duration = Duration::from_secs(5);
    /// The most requests followed.
    const MAX_REQUESTS: usize = 1000;

    /// Waits for what an act set off, and for the downloads it set off
    /// that `taking` holds, until `give_up` at most, or until the tab
    /// crashes.
    async fn run(
        &self,
        events: &mut Events,
        taking: &mut Taking,
        give_up: Instant,
    ) -> Waited {
        let start = Instant::now();
        let requests_end = (start + Self::REQUESTS).min(give_up);
        let mut requests = HashSet::<String>::new();
        let (mut last, mut navigating) = (start, false);
        let waited = |loading| Waited {
            loading,
            opened: None,
        };
        loop {
            let now = Instant::now();
            let requests_done = requests.is_empty() || now >= requests_end;
            let settled = !navigating && taking.done() && requests_done;
            if settled && now >= last + Self::QUIET {
                return waited(false);
            }
            let wake = match settled {
                true => last + Self::QUIET,
                false if !requests_done => requests_end,
                false => give_up,
            };
            let event = tokio::select! {
                event = events.next() => event,
                () = taking.changed() => {
                    last = Instant::now();
                    continue;
                }
                () = time::sleep_until(wake.min(give_up)) => {
                    if Instant::now() >= give_up {
                        return waited(navigating);
                    }
                    continue;
                }
            };
            let Some(event) = event else {
                return waited(false);
            };

            if let Some(created) = event.parse::<target::TargetCreated>(None) {
                let info = created.target_info;
                if info.kind == "page"
                    && info.opener_id.as_ref() == Some(self.target)
                {
                    return Waited {
                        opened: Some(info.target_id),
                        ..waited(false)
                    };
                }
                continue;
            }
            let on = Some(self.session);
            if event.parse::<inspector::TargetCrashed>(on).is_some() {
                return waited(false);
            }
            if let Some(step) = event.parse::<page::LifecycleEvent>(on) {
                let new = step.name == "init"
                    && step.frame_id == *self.frame
                    && step.loader_id != *self.loader;
                if new {
                    let loaded = Open::settle(
                        events,
                        self.session,
                        &step.loader_id,
                        give_up,
                    )
                    .await;
                    return waited(!loaded);
                }
            } else if let Some(started) =
                event.parse::<page::FrameStartedLoading>(on)
            {
                navigating |= started.frame_id == *self.frame;
            } else if let Some(stopped) =
                event.parse::<page::FrameStoppedLoading>(on)
            {
                if stopped.frame_id == *self.frame {
                    (navigating, last) = (false, Instant::now());
                }
            } else if let Some(sent) =
                event.parse::<network::RequestWillBeSent>(on)
            {
                if requests.len() < Self::MAX_REQUESTS {
                    requests.insert(sent.request_id);
                }
                last = Instant::now();
            } else if let Some(done) =
                event.parse::<network::LoadingFinished>(on)
            {
                requests.remove(&done.request_id);
                last = Instant::now();
            } else if let Some(failed) =
                event.parse::<network::LoadingFailed>(on)
            {
                requests.remove(&failed.request_id);
                last = Instant::now();
            }
        }
    }
}

/// Property `name` of `ax`, as its `focused` state or a document's `url`.
fn property<'a>(ax: &'a AxNode, name: &str) -> Option<&'a Value> {
    let found = ax.properties.iter().find(|p| p.name == name);
    found.and_then(|property| property.value.value.as_ref())
}

/// Whether `ax` holds the focus: an element its document's, a document's
/// root the page's, in an active window.
fn is_focused(ax: &AxNode) -> bool {
    property(ax, "focused") == Some(&Value::Bool(true))
}

/// `ax`'s role, as `button`.
fn role(ax: &AxNode) -> &str {
    let role = ax.role.as_ref().and_then(|role| role.value.as_ref());
    role.and_then(Value::as_str).unwrap_or_default()
}

/// The address of the document whose root is `root`.
fn url_of(root: &AxNode) -> &str {
    property(root, "url")
        .and_then(Value::as_str)
        .unwrap_or_default()
}
