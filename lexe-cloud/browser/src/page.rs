//! A page as the model reads it: lines of text from its accessibility tree,
//! one for each thing worth one, indented by depth.
//!
//! - A run of text is a line, with its links in it as `[name](address)`. A
//!   heading is a `#` line, a list's item a `- ` line, and a table's row its
//!   cells between `|`s.
//! - A control, a lone link and a part of the page, such as a form or a
//!   landmark, is `role "name"` with its states, as `checkbox "Remember me"
//!   checked`.
//! - What one can act on is followed by a reference, as `[e3]`, which stays its
//!   own while its document lives (`Refs`).
//! - Ignored nodes and wrappers without a name are folded away. A password
//!   field's value never shows, also once the page makes the field plain, nor
//!   does the value of a field a secret went into (`Refs::hide`), which shows
//!   as `•••` in its frame's names instead (`Names`).
//!
//! A frame's document, of the page's process or of another, is made lines on
//! its own (`FrameText`), which show under its `iframe` (`Text::new`).

use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

use serde::Deserialize;
use serde_json::Value;
use url::Url;

use super::cdp::{
    SessionId,
    accessibility::{AxNode, AxValue},
    dom::BackendNodeId,
    page::LoaderId,
};

/// A frame's document, as the page's text reads it.
pub(crate) struct Frame {
    /// The session of the frame's target, whose nodes these are.
    pub session: SessionId,
    /// Its accessibility tree, root first.
    pub nodes: Vec<AxNode>,
    /// The `iframe` element that holds it, of the frame above; `None` for
    /// the main frame.
    pub owner: Option<(SessionId, BackendNodeId)>,
    /// Its password fields.
    pub passwords: HashSet<BackendNodeId>,
}

/// A page's lines.
pub struct Text {
    lines: Vec<Line>,
}

/// A frame's lines, with a line for each `iframe`, under which
/// [`Text::new`] puts the lines of the frames it holds.
pub(crate) struct FrameText {
    /// The `iframe` element that holds the frame, as [`Frame::owner`].
    owner: Option<(SessionId, BackendNodeId)>,
    lines: Vec<Line>,
}

/// Which of a page's lines are read.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// All of them.
    #[default]
    Full,
    /// What one can act on, under its headings and parts.
    Actions,
}

/// The references of a page's things to act on, and its password fields.
/// A thing keeps its reference while its document lives, and a reference is
/// never used again for another.
#[derive(Default)]
pub(crate) struct Refs {
    /// The main frame's document they are of.
    document: Option<LoaderId>,
    /// The number of the last reference given.
    last: u32,
    by_node: HashMap<(SessionId, BackendNodeId), u32>,
    by_ref: HashMap<u32, (SessionId, BackendNodeId)>,
    /// The fields seen as password fields. A page may make one plain, to
    /// show what was typed, so a field stays one while its document lives.
    passwords: HashSet<(SessionId, BackendNodeId)>,
    /// The fields a secret went into, read as password fields are, but kept
    /// while the tab lives rather than its document ([`Refs::hide`]).
    secrets: HashSet<(SessionId, BackendNodeId)>,
    /// Whether the page changed in a way they don't follow, as by a
    /// person's input, since the page was last read.
    stale: bool,
}

/// The current values of a frame's fields a secret went into, which its
/// names show as `•••`, each where it is at least [`Names::MIN_HIDDEN`]
/// characters long. Every name that a page's lines or an act's answer shows
/// comes through [`Names::name`]. The values are read for this alone: they
/// are kept no longer than the read or the act that read them, and are never
/// logged or answered.
#[derive(Default)]
pub(crate) struct Names {
    /// Longest first, so that a value within another is hidden whole.
    hidden: Vec<String>,
}

struct Line {
    depth: usize,
    text: String,
    kind: LineKind,
}

enum LineKind {
    Heading,
    /// A part of the page, which names what is under it.
    Part,
    /// A thing to act on.
    Action,
    /// A run of text, with its links as actions' lines.
    Text {
        links: Vec<String>,
    },
    /// An `iframe`, by its element, under which [`Text::new`] puts the
    /// frames it holds, as under a part.
    Iframe {
        element: (SessionId, BackendNodeId),
    },
}

impl Text {
    /// The text of a page whose frames' lines are `frames`, the main
    /// frame's first, each frame's under the `iframe` that holds it.
    pub(crate) fn new(mut frames: Vec<FrameText>) -> Self {
        let mut lines = Vec::new();
        if !frames.is_empty() {
            Self::fill(&mut frames, 0, 0, &mut lines);
        }
        Self { lines }
    }

    /// The lines of `view`, each indented by its depth.
    pub fn view(&self, view: View) -> Vec<String> {
        self.shown(view)
            .into_iter()
            .map(|shown| helpers::indented(shown.depth, shown.text))
            .collect()
    }

    /// The lines of the full view that are new or changed since it was
    /// `before`, by number, and how many fewer lines it has. A line that
    /// moved is neither.
    pub(crate) fn changed(
        &self,
        before: &[String],
    ) -> (Vec<(usize, String)>, usize) {
        let mut left = HashMap::<&str, usize>::new();
        for line in before {
            *left.entry(line).or_default() += 1;
        }
        let lines = self.view(View::Full);
        let fewer = before.len().saturating_sub(lines.len());
        let mut changed = Vec::new();
        for (index, line) in lines.into_iter().enumerate() {
            match left.get_mut(line.as_str()) {
                Some(count) if *count > 0 => *count -= 1,
                _ => changed.push((index + 1, line)),
            }
        }
        (changed, fewer)
    }

    /// The lines of `view` that hold `query`, ignoring case, by number,
    /// each after its number and its place: the parts and headings it is
    /// under.
    pub fn find(&self, view: View, query: &str) -> Vec<(usize, String)> {
        let query = query.to_lowercase();
        // The parts and headings over the line, as (index, depth or level,
        // line).
        let mut parts = Vec::<(usize, usize, &str)>::new();
        let mut headings = Vec::<(usize, usize, &str)>::new();
        let mut found = Vec::new();
        for (index, shown) in self.shown(view).into_iter().enumerate() {
            parts.retain(|(_, depth, _)| *depth < shown.depth);
            if shown.text.to_lowercase().contains(&query) {
                let mut place =
                    parts.iter().chain(&headings).collect::<Vec<_>>();
                place.sort_by_key(|(at, ..)| *at);
                let place = place
                    .into_iter()
                    .map(|(_, _, line)| helpers::label(line))
                    .collect::<Vec<_>>()
                    .join(" > ");
                let number = index + 1;
                let line = match place.is_empty() {
                    true => format!("{number}: {}", shown.text),
                    false => format!("{number} ({place}): {}", shown.text),
                };
                found.push((number, line));
            }
            match shown.kind {
                LineKind::Part => parts.push((index, shown.depth, shown.text)),
                LineKind::Heading => {
                    let level = helpers::level(shown.text);
                    headings.retain(|(_, other, _)| *other < level);
                    headings.push((index, level, shown.text));
                }
                _ => (),
            }
        }
        found
    }

    /// The lines of `view`, unindented.
    fn shown(&self, view: View) -> Vec<Shown<'_>> {
        let shown = self.lines.iter().flat_map(|line| {
            let one = Shown {
                depth: line.depth,
                text: line.text.as_str(),
                kind: &line.kind,
            };
            let links = match (&line.kind, view) {
                (LineKind::Text { links }, View::Actions) => links.as_slice(),
                _ => &[],
            };
            let links = links.iter().map(move |link| Shown {
                depth: line.depth,
                text: link,
                kind: &LineKind::Action,
            });
            let keep = match (&line.kind, view) {
                (_, View::Full) => true,
                (LineKind::Text { .. }, View::Actions) => false,
                (_, View::Actions) => true,
            };
            keep.then_some(one).into_iter().chain(links)
        });
        let mut shown = shown.collect::<Vec<_>>();
        if view == View::Actions {
            helpers::prune_parts(&mut shown);
        }
        shown
    }

    /// Adds frame `index`'s lines to `lines`, `depth` deeper, with the
    /// frames that each of its `iframe`s holds under it.
    fn fill(
        frames: &mut [FrameText],
        index: usize,
        depth: usize,
        lines: &mut Vec<Line>,
    ) {
        // Taken, so that no frame is put in twice.
        for line in std::mem::take(&mut frames[index].lines) {
            let depth = depth + line.depth;
            let LineKind::Iframe { element } = &line.kind else {
                lines.push(Line { depth, ..line });
                continue;
            };
            let held = (0..frames.len())
                .filter(|held| frames[*held].owner.as_ref() == Some(element))
                .collect::<Vec<_>>();
            let at = lines.len();
            lines.push(Line {
                depth,
                text: line.text,
                kind: LineKind::Part,
            });
            for held in held {
                Self::fill(frames, held, depth + 1, lines);
            }
            // An `iframe` with nothing in it.
            if lines.len() == at + 1 {
                lines.pop();
            }
        }
    }
}

impl FrameText {
    /// What a frame too large to read shows.
    const TOO_LARGE: &str = "This frame is too large to read.";
    /// What a frame that couldn't be read shows.
    const UNREAD: &str = "This frame could not be read.";

    /// `frame`'s lines, of a page at `url`, with references from `refs`,
    /// which keeps the frame's password fields.
    pub(crate) fn new(frame: &Frame, url: &str, refs: &mut Refs) -> Self {
        let session = &frame.session;
        let passwords = frame.passwords.iter().map(|id| (session.clone(), *id));
        refs.passwords.extend(passwords);
        let secrets = refs.secrets_of(session).collect::<HashSet<_>>();
        let names = Names::new(frame.nodes.iter().filter(|node| {
            node.backend_dom_node_id
                .is_some_and(|id| secrets.contains(&id))
        }));
        let nodes = frame.nodes.iter();
        let nodes = nodes.map(|node| (node.node_id.as_str(), node)).collect();
        let origin = Url::parse(url)
            .ok()
            .map(|url| url.origin().ascii_serialization());
        let mut walk = Walk {
            frame,
            nodes,
            names,
            origin,
            refs,
            lines: Vec::new(),
            nesting: 0,
        };
        if let Some(root) = frame.nodes.first() {
            let mut run = Run::new(0, "");
            walk.node(root, &mut run);
            walk.flush(&mut run);
        }
        Self {
            owner: frame.owner.clone(),
            lines: walk.lines,
        }
    }

    /// The line of a frame too large to read, held by `owner`.
    pub(crate) fn too_large(owner: (SessionId, BackendNodeId)) -> Self {
        Self::noted(owner, Self::TOO_LARGE)
    }

    /// The line of a frame that couldn't be read, held by `owner`.
    pub(crate) fn unread(owner: (SessionId, BackendNodeId)) -> Self {
        Self::noted(owner, Self::UNREAD)
    }

    /// A frame held by `owner`, as a line that says `note`.
    fn noted(owner: (SessionId, BackendNodeId), note: &str) -> Self {
        let line = Line {
            depth: 0,
            text: note.to_owned(),
            kind: LineKind::Text { links: Vec::new() },
        };
        Self {
            owner: Some(owner),
            lines: vec![line],
        }
    }
}

/// A line of a view.
struct Shown<'a> {
    depth: usize,
    text: &'a str,
    kind: &'a LineKind,
}

impl Refs {
    /// What a stale reference says.
    const STALE: &str = "That reference is of a page that has changed: read \
                         the page again for its references now.";
    /// The most fields a secret went into that a tab keeps hidden.
    pub(crate) const MAX_SECRETS: usize = 100;
    /// What a secret says that would go into a field past
    /// [`Self::MAX_SECRETS`].
    pub(crate) const TOO_MANY: &str = "This tab hides as many fields that \
                                       secrets went into as it can, so \
                                       the secret wasn't typed: close the \
                                       tab with browser_tabs, then open \
                                       the page anew.";

    /// Forgets the references unless they are of `document`, the main
    /// frame's.
    pub(crate) fn keep_for(&mut self, document: &LoaderId) {
        self.stale = false;
        if !self.is_of(document) {
            self.document = Some(document.clone());
            self.by_node.clear();
            self.by_ref.clear();
            self.passwords.clear();
        }
    }

    /// Reads `node` of `session`'s frames as a password field from now on,
    /// while the tab lives, as a secret is about to go into it. Fails, for
    /// a model to read, if the tab hides [`Self::MAX_SECRETS`] fields
    /// already.
    ///
    /// The mark outlives the field's document, which Back may bring back
    /// whole, with the secret in the field. A stale mark can only hide too
    /// much: it hides whatever node later has the same session and node id,
    /// if one does, and a mark only ever hides.
    pub(crate) fn hide(
        &mut self,
        session: &SessionId,
        node: BackendNodeId,
    ) -> Result<(), String> {
        let key = (session.clone(), node);
        if !self.secrets.contains(&key)
            && self.secrets.len() >= Self::MAX_SECRETS
        {
            return Err(Self::TOO_MANY.to_owned());
        }
        self.secrets.insert(key);
        Ok(())
    }

    /// The fields of `session`'s frames that a secret went into, but for
    /// password fields, whose values are never read.
    pub(crate) fn secrets_of(
        &self,
        session: &SessionId,
    ) -> impl Iterator<Item = BackendNodeId> {
        let of = self.secrets.iter().filter(move |key| {
            key.0 == *session && !self.passwords.contains(*key)
        });
        of.map(|(_, node)| *node)
    }

    /// Whether `node` of `session`'s frames reads as a password field.
    pub(crate) fn hides(
        &self,
        session: &SessionId,
        node: BackendNodeId,
    ) -> bool {
        let key = (session.clone(), node);
        self.passwords.contains(&key) || self.secrets.contains(&key)
    }

    /// Whether they are of `document`, the main frame's.
    pub(crate) fn is_of(&self, document: &LoaderId) -> bool {
        self.document.as_ref() == Some(document)
    }

    /// Makes them stale until the page is read again.
    pub(crate) fn stale(&mut self) {
        self.stale = true;
    }

    /// The node `reference`, as `e3`, is of, while the main frame's
    /// document is still `document`.
    pub(crate) fn node(
        &self,
        document: &LoaderId,
        reference: &str,
    ) -> Result<&(SessionId, BackendNodeId), String> {
        if self.stale || !self.is_of(document) {
            return Err(Self::STALE.to_owned());
        }
        reference
            .strip_prefix('e')
            .and_then(|number| number.parse().ok())
            .and_then(|number| self.by_ref.get(&number))
            .ok_or_else(|| Self::STALE.to_owned())
    }

    /// `node`'s reference, as `[e3]`.
    fn of(&mut self, session: &SessionId, node: BackendNodeId) -> String {
        let key = (session.clone(), node);
        let number = match self.by_node.get(&key) {
            Some(number) => *number,
            None => {
                self.last += 1;
                self.by_ref.insert(self.last, key.clone());
                self.by_node.insert(key, self.last);
                self.last
            }
        };
        format!("[e{number}]")
    }
}

impl Names {
    /// The shortest value hidden in names: a shorter one would blank
    /// ordinary words.
    pub(crate) const MIN_HIDDEN: usize = 4;
    /// What a hidden value shows as.
    const HIDDEN: &str = "\u{2022}\u{2022}\u{2022}";

    /// Hides the current values of `fields`, fields a secret went into.
    pub(crate) fn new<'a>(
        fields: impl IntoIterator<Item = &'a AxNode>,
    ) -> Self {
        let values = fields
            .into_iter()
            .map(|field| helpers::string(&field.value));
        let values =
            values.filter(|value| value.chars().count() >= Self::MIN_HIDDEN);
        let mut hidden = values.map(str::to_owned).collect::<Vec<_>>();
        hidden.sort_by_key(|value| Reverse(value.len()));
        Self { hidden }
    }

    /// `node`'s name, with each hidden value in it shown as `•••`.
    pub(crate) fn name<'a>(&self, node: &'a AxNode) -> Cow<'a, str> {
        let mut name = Cow::Borrowed(helpers::string(&node.name));
        for value in &self.hidden {
            if name.contains(value.as_str()) {
                name = Cow::Owned(name.replace(value.as_str(), Self::HIDDEN));
            }
        }
        name
    }

    /// `node` as its line names it, as `button "Add to cart"`.
    pub(crate) fn label(&self, node: &AxNode) -> String {
        let role = helpers::string(&node.role);
        match self.name(node).trim() {
            "" => role.to_owned(),
            name => {
                let name = helpers::quoted(name, Walk::MAX_NAME);
                format!("{role} {name}")
            }
        }
    }
}

/// A walk through a frame's document, which writes its lines.
struct Walk<'a> {
    frame: &'a Frame,
    /// Its nodes, by id.
    nodes: HashMap<&'a str, &'a AxNode>,
    names: Names,
    /// The page's origin, as `https://example.com`, whose addresses are
    /// shown by their path.
    origin: Option<String>,
    refs: &'a mut Refs,
    lines: Vec<Line>,
    /// How deep the walk is.
    nesting: usize,
}

/// A line being gathered: a run of text, and the links in it.
struct Run {
    depth: usize,
    /// What starts its line, as `- ` for a list's item.
    prefix: String,
    text: String,
    links: Vec<String>,
    /// Whether the run's only piece is one link, whose line it is.
    lone_link: Option<String>,
    pieces: usize,
    /// Whether it is a list's item.
    item: bool,
    /// Whether it has a table's cells, so that it is their row's line.
    row: bool,
}

impl Walk<'_> {
    /// How many characters of a name, a value or an address show.
    const MAX_NAME: usize = 300;
    const MAX_VALUE: usize = 100;
    const MAX_URL: usize = 200;
    /// The longest line of text; a longer run is cut into lines this long.
    const MAX_LINE: usize = 500;
    /// The deepest node written. A page can nest its elements without end,
    /// and each level is a call of [`Walk::node`].
    const MAX_NESTING: usize = 100;

    /// Writes `node` of `frame`, and what is under it, at `run`'s depth.
    fn node(&mut self, node: &AxNode, run: &mut Run) {
        if node.ignored {
            return self.children(node, run);
        }
        let role = helpers::string(&node.role);
        let raw_name = self.names.name(node);
        let name = raw_name.trim();
        let depth = run.depth;
        match role {
            "InlineTextBox" | "ListMarker" | "MenuListPopup" => (),
            "StaticText" => run.push_text(&raw_name),
            "LineBreak" if run.row => run.push_space(),
            "LineBreak" => self.flush(run),
            // Nothing to say of it.
            "link" if name.is_empty() => (),
            "link" => {
                let (inline, line) = self.link(node, name);
                run.push_link(inline, line);
            }
            "heading" => {
                self.flush(run);
                let level = helpers::number(node, "level").unwrap_or(2);
                let level = level.clamp(1, 6) as usize;
                let mut heading = Run::new(depth, &"#".repeat(level));
                heading.prefix.push(' ');
                self.children(node, &mut heading);
                if heading.pieces == 0 {
                    heading.push_text(name);
                }
                self.flush_as(&mut heading, Some(LineKind::Heading));
            }
            "Iframe" => self.iframe(node, name, run),
            role if helpers::is_cell(role) => {
                run.push_cell();
                self.children(node, run);
            }
            role if helpers::is_control(role) => {
                self.flush(run);
                let line = self.role_line(node, role, name);
                self.push(depth, line, LineKind::Action);
            }
            "image" if !name.is_empty() => {
                self.flush(run);
                let name = helpers::quoted(name, Self::MAX_NAME);
                let line = format!("image {name}");
                let links = Vec::new();
                self.push(depth, line, LineKind::Text { links });
            }
            role if helpers::is_part(role, name) => {
                self.flush(run);
                let line = self.role_line(node, role, name);
                let at = self.lines.len();
                self.push(depth, line, LineKind::Part);
                let mut inner = Run::new(depth + 1, "");
                self.children(node, &mut inner);
                self.flush(&mut inner);
                // A part with nothing in it.
                if self.lines.len() == at + 1 {
                    self.lines.pop();
                }
            }
            // A block in a row, as in a cell, is folded away below.
            role if helpers::is_block(role) && !run.row => {
                self.flush(run);
                // A list in a list's item is under it.
                let depth = match role == "list" && run.item {
                    true => depth + 1,
                    false => depth,
                };
                // An item's first block starts with the item's `- `.
                let mut block = match role {
                    "listitem" => Run::new(depth, "- "),
                    _ => Run::new(depth, &std::mem::take(&mut run.prefix)),
                };
                block.item = role == "listitem";
                self.children(node, &mut block);
                self.flush(&mut block);
            }
            // Text's formatting, folded away.
            role if helpers::is_inline(role) => self.children(node, run),
            // A wrapper, folded away.
            _ => {
                run.push_space();
                self.children(node, run);
                run.push_space();
            }
        }
    }

    /// Writes the nodes under `node`, unless they are too deep to.
    fn children(&mut self, node: &AxNode, run: &mut Run) {
        if self.nesting == Self::MAX_NESTING {
            return;
        }
        self.nesting += 1;
        let children = node
            .child_ids
            .iter()
            .filter_map(|id| self.nodes.get(id.as_str()));
        for child in children.copied().collect::<Vec<_>>() {
            self.node(child, run);
        }
        self.nesting -= 1;
    }

    /// Writes the line of `node`, an `iframe`, under which [`Text::new`]
    /// puts the frames it holds.
    fn iframe(&mut self, node: &AxNode, name: &str, run: &mut Run) {
        let Some(element) = node.backend_dom_node_id else {
            return;
        };
        self.flush(run);
        let line = match name {
            "" => "frame".to_owned(),
            name => format!("frame {}", helpers::quoted(name, Self::MAX_NAME)),
        };
        let element = (self.frame.session.clone(), element);
        self.push(run.depth, line, LineKind::Iframe { element });
    }

    /// A link's text in a run, and its line of its own.
    fn link(&mut self, node: &AxNode, name: &str) -> (String, String) {
        let name = helpers::cut(name, Self::MAX_NAME);
        let url = self.url(node);
        let reference = self.reference(node);
        let inline =
            format!("[{name}]({}){reference}", url.as_deref().unwrap_or(""));
        let line = self.role_line(node, "link", &name);
        (inline, line)
    }

    /// `node`'s line: `role "name"`, its states and its reference.
    fn role_line(&mut self, node: &AxNode, role: &str, name: &str) -> String {
        let mut line = role.to_owned();
        if !name.is_empty() {
            let name = helpers::quoted(name, Self::MAX_NAME);
            line.push_str(&format!(" {name}"));
        }
        for state in self.states(node, role) {
            line.push(' ');
            line.push_str(&state);
        }
        if helpers::is_control(role) || role == "link" {
            line.push(' ');
            line.push_str(&self.reference(node));
        }
        line
    }

    /// The states of `node` that matter, its value and its address.
    fn states(&self, node: &AxNode, role: &str) -> Vec<String> {
        let mut states = Vec::new();
        for state in ["checked", "pressed"] {
            match helpers::property(node, state).and_then(Value::as_str) {
                Some("true") => states.push(state.to_owned()),
                Some("mixed") => states.push(format!("{state}=mixed")),
                _ => (),
            }
        }
        let flags = ["selected", "disabled", "required", "focused"];
        for flag in flags {
            if helpers::property(node, flag) == Some(&Value::Bool(true)) {
                states.push(flag.to_owned());
            }
        }
        match helpers::property(node, "expanded") {
            Some(Value::Bool(true)) => states.push("expanded".to_owned()),
            Some(Value::Bool(false)) => states.push("collapsed".to_owned()),
            _ => (),
        }
        if helpers::property(node, "invalid")
            .and_then(Value::as_str)
            .is_some_and(|invalid| invalid != "false")
        {
            states.push("invalid".to_owned());
        }

        let value = helpers::string(&node.value);
        let session = &self.frame.session;
        let hidden = |id| self.refs.hides(session, id);
        let password = node.backend_dom_node_id.is_some_and(hidden)
            // As Chromium shows a password's value, should the field's
            // type be unknown.
            || (!value.is_empty() && value.chars().all(|c| c == '\u{2022}'));
        if password {
            states.push("password".to_owned());
        } else if helpers::is_field(role) && !value.is_empty() {
            let value = helpers::quoted(value, Self::MAX_VALUE);
            states.push(format!("value={value}"));
        }
        if role == "link"
            && let Some(url) = self.url(node)
        {
            states.push(url);
        }
        states
    }

    /// `node`'s address, by its path if it is of the page's origin, if it
    /// is http or https.
    fn url(&self, node: &AxNode) -> Option<String> {
        let url = helpers::property(node, "url")?.as_str()?;
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return None;
        }
        let short = self
            .origin
            .as_deref()
            .and_then(|origin| url.strip_prefix(origin))
            .filter(|path| path.starts_with('/'))
            .unwrap_or(url);
        Some(helpers::cut(short, Self::MAX_URL))
    }

    /// `node`'s reference, as `[e3]`.
    fn reference(&mut self, node: &AxNode) -> String {
        match node.backend_dom_node_id {
            Some(id) => self.refs.of(&self.frame.session, id),
            None => String::new(),
        }
    }

    /// Ends `run`'s line, if it has one.
    fn flush(&mut self, run: &mut Run) {
        self.flush_as(run, None);
    }

    /// Ends `run`'s line, as a line of `kind`, or of text or of its lone
    /// link.
    fn flush_as(&mut self, run: &mut Run, kind: Option<LineKind>) {
        let text = std::mem::take(&mut run.text);
        let links = std::mem::take(&mut run.links);
        let lone_link = run.lone_link.take();
        let pieces = std::mem::replace(&mut run.pieces, 0);
        run.row = false;
        let text = helpers::collapse(&text);
        if pieces == 0 || text.is_empty() || text == "|" {
            return;
        }
        let prefix = std::mem::take(&mut run.prefix);
        let depth = run.depth;
        if let (Some(line), None) = (lone_link, &kind) {
            return self.push(
                depth,
                format!("{prefix}{line}"),
                LineKind::Action,
            );
        }
        let kind = kind.unwrap_or(LineKind::Text { links });
        // A long run is cut into lines, at spaces where it can be.
        let text = format!("{prefix}{text}");
        let mut rest = text.as_str();
        while rest.len() > Self::MAX_LINE {
            let mut end = Self::MAX_LINE;
            while !rest.is_char_boundary(end) {
                end -= 1;
            }
            let end = rest[..end]
                .rfind(' ')
                .filter(|space| *space > 0)
                .unwrap_or(end);
            let line = rest[..end].trim_end().to_owned();
            rest = rest[end..].trim_start();
            let links = Vec::new();
            self.push(depth, line, LineKind::Text { links });
        }
        self.push(depth, rest.to_owned(), kind);
    }

    fn push(&mut self, depth: usize, text: String, kind: LineKind) {
        self.lines.push(Line { depth, text, kind });
    }
}

impl Run {
    fn new(depth: usize, prefix: &str) -> Self {
        Self {
            depth,
            prefix: prefix.to_owned(),
            text: String::new(),
            links: Vec::new(),
            lone_link: None,
            pieces: 0,
            item: false,
            row: false,
        }
    }

    fn push_text(&mut self, text: &str) {
        if !text.trim().is_empty() {
            self.lone_link = None;
            self.pieces += 1;
        }
        self.text.push_str(text);
    }

    fn push_link(&mut self, inline: String, line: String) {
        self.lone_link = (self.pieces == 0).then(|| line.clone());
        self.pieces += 1;
        self.text.push_str(&inline);
        self.links.push(line);
    }

    /// A boundary between elements: a space, unless the text has one.
    fn push_space(&mut self) {
        if !self.text.ends_with(char::is_whitespace) && !self.text.is_empty() {
            self.text.push(' ');
        }
    }

    fn push_cell(&mut self) {
        self.lone_link = None;
        self.row = true;
        self.text.push_str(" | ");
    }
}

mod helpers {
    use super::*;

    /// An AX value as a string; empty if it is none.
    pub(super) fn string(value: &Option<AxValue>) -> &str {
        value
            .as_ref()
            .and_then(|value| value.value.as_ref())
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    /// The value of `node`'s property `name`.
    pub(super) fn property<'a>(
        node: &'a AxNode,
        name: &str,
    ) -> Option<&'a Value> {
        let property = node.properties.iter().find(|p| p.name == name)?;
        property.value.value.as_ref()
    }

    pub(super) fn number(node: &AxNode, name: &str) -> Option<u64> {
        property(node, name)?.as_u64()
    }

    /// A role whose node is one cell of a table's row.
    pub(super) fn is_cell(role: &str) -> bool {
        matches!(
            role,
            "cell"
                | "gridcell"
                | "columnheader"
                | "rowheader"
                | "LayoutTableCell"
        )
    }

    /// A role one acts on, whose name says what is under it.
    pub(super) fn is_control(role: &str) -> bool {
        matches!(
            role,
            "button"
                | "checkbox"
                | "combobox"
                | "DisclosureTriangle"
                | "menuitem"
                | "menuitemcheckbox"
                | "menuitemradio"
                | "MenuListOption"
                | "option"
                | "PopUpButton"
                | "radio"
                | "searchbox"
                | "slider"
                | "spinbutton"
                | "switch"
                | "tab"
                | "textbox"
                | "ToggleButton"
                | "treeitem"
        )
    }

    /// A role that formats text in a run, without a break.
    pub(super) fn is_inline(role: &str) -> bool {
        matches!(
            role,
            "Abbr"
                | "code"
                | "deletion"
                | "emphasis"
                | "insertion"
                | "mark"
                | "strong"
                | "subscript"
                | "superscript"
                | "time"
        )
    }

    /// A role whose value is what was typed or chosen in it.
    pub(super) fn is_field(role: &str) -> bool {
        matches!(
            role,
            "combobox" | "searchbox" | "slider" | "spinbutton" | "textbox"
        )
    }

    /// A role that names a part of the page: a landmark, a form or another
    /// group of things. A group without a name is a wrapper.
    pub(super) fn is_part(role: &str, name: &str) -> bool {
        match role {
            "group" => !name.is_empty(),
            _ => matches!(
                role,
                "alertdialog"
                    | "application"
                    | "banner"
                    | "complementary"
                    | "contentinfo"
                    | "dialog"
                    | "feed"
                    | "form"
                    | "grid"
                    | "listbox"
                    | "main"
                    | "menu"
                    | "menubar"
                    | "navigation"
                    | "radiogroup"
                    | "region"
                    | "search"
                    | "tablist"
                    | "tabpanel"
                    | "toolbar"
                    | "tree"
            ),
        }
    }

    /// A role whose text starts a line of its own.
    pub(super) fn is_block(role: &str) -> bool {
        matches!(
            role,
            "alert"
                | "article"
                | "blockquote"
                | "caption"
                | "definition"
                | "DescriptionList"
                | "Figcaption"
                | "figure"
                | "LayoutTable"
                | "LayoutTableRow"
                | "list"
                | "listitem"
                | "log"
                | "note"
                | "paragraph"
                | "Pre"
                | "row"
                | "rowgroup"
                | "sectionfooter"
                | "sectionheader"
                | "status"
                | "table"
                | "term"
                | "tooltip"
        )
    }

    /// `text` with each run of whitespace one space, trimmed.
    pub(super) fn collapse(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The first `max` characters of `text`, and `…` if there were more.
    pub(super) fn cut(text: &str, max: usize) -> String {
        match text.char_indices().nth(max) {
            Some((end, _)) => format!("{}…", &text[..end]),
            None => text.to_owned(),
        }
    }

    /// `text`, cut to `max` characters, in quotes, with its own quotes and
    /// backslashes escaped, so that it ends where the quotes do.
    pub(super) fn quoted(text: &str, max: usize) -> String {
        let text = cut(text, max).replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{text}\"")
    }

    pub(super) fn indented(depth: usize, text: &str) -> String {
        format!("{:width$}{text}", "", width = 2 * depth)
    }

    /// A heading's level, by its `#`s.
    pub(super) fn level(heading: &str) -> usize {
        heading.chars().take_while(|c| *c == '#').count()
    }

    /// A part's or a heading's line, short, for a place.
    pub(super) fn label(line: &str) -> String {
        cut(line.trim_start_matches('#').trim(), 40)
    }

    /// Drops the parts that have nothing under them.
    pub(super) fn prune_parts(shown: &mut Vec<Shown<'_>>) {
        let mut kept = Vec::with_capacity(shown.len());
        // From the end, so that each part knows whether a line is under it.
        let mut next_depth = None::<usize>;
        for line in shown.drain(..).rev() {
            let empty = matches!(line.kind, LineKind::Part)
                && next_depth.is_none_or(|next| next <= line.depth);
            if !empty {
                next_depth = Some(line.depth);
                kept.push(line);
            }
        }
        kept.reverse();
        *shown = kept;
    }
}

#[cfg(test)]
mod test;
