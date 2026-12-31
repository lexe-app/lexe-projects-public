//! A tool call's [`ToolTitle`]: what the call does, in words for the user,
//! from its tool and arguments. While a call is being written its input is
//! the start of a JSON object, read by [`partial_args`] as far as it has
//! come, so that the title says what the call acts on as soon as that
//! argument is whole.

use lexe_bot_core::{
    log::{Connection, ConnectionProvider},
    skills, text,
};
use serde_json::{Map, Value};

use crate::view::{ToolStatus, ToolTitle, one_line};

/// The arguments that say what a call of a tool without words of its own
/// acts on, most telling first.
const GIST: [&str; 7] = [
    "command", "pattern", "path", "query", "url", "to", "subject",
];

/// How many of a list's strings a detail names before it says how many more.
const MAX_LISTED: usize = 3;

impl ToolTitle {
    /// The most characters of a [`detail`](Self::detail), with the `…` that
    /// ends one cut. A UI clips it to its width besides.
    pub const MAX_DETAIL_CHARS: usize = 200;

    /// The most of a call's input read while it is being written, in bytes,
    /// so that each piece of it costs no more however long it grows.
    pub const MAX_PARTIAL_BYTES: usize = 4_096;

    /// The title of a call of tool `name`, none until its home says it,
    /// with arguments `input`, a JSON object, at `status`: "working" words
    /// in any status but done, as the status says which. The input is read
    /// whole, except while the call is being written. `files_at` is the
    /// provider of the cloud files of the call's home, if one alone has
    /// them.
    pub(crate) fn of(
        name: Option<&str>,
        input: &str,
        status: ToolStatus,
        files_at: Option<ConnectionProvider>,
    ) -> Self {
        let args = match status {
            ToolStatus::Writing => partial_args(input),
            _ => whole_args(input),
        };
        // A name given twice reads as its last member, as the tool reads it.
        let arg = |key: &str| {
            let found = args.iter().rfind(|(name, _)| name == key);
            found.and_then(|(_, value)| value.as_deref())
        };
        let file_name = || arg("path").and_then(|path| path.rsplit('/').next());
        let has = |key: &str| args.iter().any(|(name, _)| name == key);
        let done = status == ToolStatus::Done;
        let words = |working, finished| if done { finished } else { working };

        let name = name.map(clipped).filter(|name| !name.is_empty());
        let Some(name) = name else {
            return Self {
                action: "Working".to_owned(),
                detail: None,
            };
        };
        if let Some(title) = Self::of_cloud_file(&name, arg, done, files_at) {
            return title;
        }
        // A mail may go to a list of addresses, which `arg` doesn't read.
        let to = match name.as_str() {
            "send_mail" if arg("to").is_none() => listed(input, "to"),
            _ => None,
        };
        let (action, detail) = match name.as_str() {
            // The fake's names for `read` and `write`.
            "read" | "read_file" => (words("Reading", "Read"), arg("path")),
            "write" | "write_file" => (words("Writing", "Wrote"), arg("path")),
            "edit" => (words("Editing", "Edited"), arg("path")),
            "list" => (words("Listing", "Listed"), arg("path")),
            "search" => (
                words("Searching files for", "Searched files for"),
                arg("pattern"),
            ),
            "share_document" => (words("Sharing", "Shared"), file_name()),
            "shell" => (words("Running", "Ran"), arg("command")),
            "web_search" => (
                words("Searching the web for", "Searched the web for"),
                arg("query"),
            ),
            "read_page" => (words("Reading", "Read"), arg("url").map(host)),
            "secret_request" =>
                (words("Calling", "Called"), arg("url").map(host)),
            "browser_open" =>
                (words("Opening", "Opened"), arg("url").map(host)),
            // A blank `find` reads the page, as the tool takes it.
            "browser_read"
                if arg("find")
                    .is_some_and(|find| !clipped(find).is_empty()) =>
                (
                    words("Searching the page for", "Searched the page for"),
                    arg("find"),
                ),
            "browser_read" =>
                (words("Reading the page", "Read the page"), None),
            "browser_click" => (words("Clicking", "Clicked"), arg("element")),
            // What it types is never shown, as it may be a password, nor
            // the name of a secret it types. A secret's call shows the
            // site the home holds it to, not the model's word for the
            // field.
            "browser_type" if has("secret") => (
                words("Typing a secret into", "Typed a secret into"),
                arg("site").and_then(bare_host),
            ),
            "browser_type" =>
                (words("Typing into", "Typed into"), arg("element")),
            "browser_choose" => (words("Choosing", "Chose"), arg("option")),
            "browser_key" => (words("Pressing", "Pressed"), arg("key")),
            "browser_back" => (words("Going back", "Went back"), None),
            "browser_upload" => (words("Uploading", "Uploaded"), file_name()),
            "browser_tabs" if has("switch") =>
                (words("Switching tabs", "Switched tabs"), None),
            "browser_tabs" if has("close") =>
                (words("Closing a tab", "Closed a tab"), None),
            "browser_tabs" => (words("Listing tabs", "Listed tabs"), None),
            "browser_hand_over" =>
                (words("Handing over", "Handed over"), arg("task")),
            "remember" => (words("Remembering:", "Remembered:"), arg("note")),
            "edit_memory"
                if done
                    && arg("new").is_none_or(|new| clipped(new).is_empty()) =>
                ("Forgot:", arg("old")),
            "edit_memory" =>
                (words("Changing its memory", "Changed its memory"), None),
            "change_memory" =>
                (words("Changing a note:", "Changed a note:"), arg("note")),
            "bump_memory" => (words("Bumping a note", "Bumped a note"), None),
            "forget_memory" =>
                (words("Forgetting a note", "Forgot a note"), None),
            "set_about_user" if has("name") && has("time_zone") =>
                (words("Changing your details", "Changed your details"), None),
            // An empty zone goes back to the device's.
            "set_about_user" if has("time_zone") => (
                words("Setting your time zone:", "Set your time zone:"),
                arg("time_zone").map(|tz| match clipped(tz).is_empty() {
                    true => "same as your device",
                    false => tz,
                }),
            ),
            "set_about_user"
                if arg("name").is_some_and(|name| clipped(name).is_empty()) =>
                (words("Clearing your name", "Cleared your name"), None),
            "set_about_user" =>
                (words("Setting your name:", "Set your name:"), arg("name")),
            "list_connections" => (
                words("Checking your connections", "Checked your connections"),
                None,
            ),
            "disconnect_account" =>
                (words("Disconnecting", "Disconnected"), arg("account")),
            "search_mail" => (
                words("Searching your mail", "Searched your mail"),
                arg("text"),
            ),
            "read_mail" => (words("Reading a mail", "Read a mail"), None),
            "save_attachment" => (
                words("Saving an attachment", "Saved an attachment"),
                arg("path"),
            ),
            "draft_mail" =>
                (words("Drafting a mail", "Drafted a mail"), arg("subject")),
            "send_mail" =>
                (words("Emailing", "Emailed"), arg("to").or(to.as_deref())),
            "list_calendars" => (
                words("Checking your calendars", "Checked your calendars"),
                None,
            ),
            "list_events" => (
                words("Checking your calendar", "Checked your calendar"),
                arg("text"),
            ),
            "create_event" =>
                (words("Adding an event", "Added an event"), arg("title")),
            "update_event" =>
                (words("Changing an event", "Changed an event"), arg("title")),
            "delete_event" =>
                (words("Deleting an event", "Deleted an event"), None),
            "create_routine" => (
                words("Setting up a routine", "Set up a routine"),
                arg("bot_name"),
            ),
            "list_routines" => (
                words("Checking your routines", "Checked your routines"),
                None,
            ),
            "delete_routine" =>
                (words("Deleting a routine", "Deleted a routine"), None),
            "end_bot" => (
                words("Making this a chat again", "Made this a chat again"),
                None,
            ),
            "ask_user" => (words("Asking", "Asked"), arg("question")),
            // The name is the model's, so only a built-in skill's shows.
            "read_skill" => (
                words("Reading a skill", "Read a skill"),
                arg("name").filter(|name| skills::NAMES.contains(name)),
            ),
            "show_pictures" =>
                (words("Showing pictures", "Showed pictures"), None),
            "show_products" =>
                (words("Showing products", "Showed products"), None),
            "show_places" => (words("Showing places", "Showed places"), None),
            "show_order" =>
                (words("Showing an order", "Showed an order"), None),
            name => {
                let mut gist = GIST.into_iter().filter_map(arg);
                (name, gist.find(|value| !value.is_empty()))
            }
        };
        Self::new(action.to_owned(), detail)
    }

    /// The title of a call of cloud file tool `tool`, if it is one, which
    /// names the drive of the provider its `account` names, else of
    /// `files_at`.
    fn of_cloud_file<'a>(
        tool: &str,
        arg: impl Fn(&str) -> Option<&'a str>,
        done: bool,
        files_at: Option<ConnectionProvider>,
    ) -> Option<Self> {
        let (working, finished, detail) = match tool {
            "search_cloud_files" => ("Searching", "Searched", arg("query")),
            "list_cloud_folder" => ("Looking in", "Looked in", None),
            "read_cloud_file" => ("Reading from", "Read from", None),
            "save_cloud_file" => ("Saving from", "Saved from", arg("path")),
            "upload_cloud_file" => {
                let file = arg("name").or_else(|| arg("path"));
                ("Uploading to", "Uploaded to", file)
            }
            _ => return None,
        };
        let named = arg("account").and_then(|a| Connection::parse_name(a).1);
        let drive = named.or(files_at).and_then(ConnectionProvider::drive);
        let drive = drive.unwrap_or("your cloud files");
        let verb = if done { finished } else { working };
        Some(Self::new(format!("{verb} {drive}"), detail))
    }

    /// A title of `action`, with `detail` as [`clipped`] shows it, if that
    /// isn't empty.
    fn new(action: String, detail: Option<&str>) -> Self {
        let detail = detail.map(clipped).filter(|detail| !detail.is_empty());
        Self { action, detail }
    }
}

/// `text` as a title shows it: on one line, without direction marks or
/// zero-width spaces, cut to [`ToolTitle::MAX_DETAIL_CHARS`] characters.
pub(crate) fn clipped(text: &str) -> String {
    // `one_line` keeps the direction marks and zero-width spaces for a
    // chat's title, which right-to-left text may need, but they could make
    // a path or a command read as other than it is.
    let line = one_line(&text.replace(text::misleads, ""), &[]);
    let max = ToolTitle::MAX_DETAIL_CHARS;
    match line.char_indices().nth(max) {
        Some(_) => {
            let (end, _) = line.char_indices().nth(max - 1).expect("Longer");
            format!("{}…", &line[..end])
        }
        None => line,
    }
}

/// The host of `url`, with its port if it gives one, as written, if `url` is
/// an `http` or `https` address whose host is [`plausible`]. Otherwise `url`
/// itself.
fn host(url: &str) -> &str {
    let url = url.trim();
    let Some((scheme, rest)) = url.split_once("://") else {
        return url;
    };
    let web = ["http", "https"]
        .iter()
        .any(|s| scheme.eq_ignore_ascii_case(s));
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if web && plausible(host) { host } else { url }
}

/// `text` if it is a host alone, with its port if it gives one, and
/// [`plausible`]: without a path, a query, a user name or a space.
fn bare_host(text: &str) -> Option<&str> {
    let more = |c: char| c.is_whitespace() || "/?#\\@".contains(c);
    (!text.contains(more) && plausible(text)).then_some(text)
}

/// Whether `host`, with its port if it gives one, is plausible: not empty,
/// and an IPv6 address's brackets closed.
fn plausible(host: &str) -> bool {
    match host.strip_prefix('[') {
        Some(ipv6) =>
            ipv6.ends_with(']')
                || ipv6.rsplit_once("]:").is_some_and(|(_, port)| {
                    !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
                }),
        None => !host.is_empty(),
    }
}

/// The members of `input`, a JSON object, by name, each with its value if
/// that is a string: none unless it is one. Of a name given twice, the last.
fn whole_args(input: &str) -> Vec<(String, Option<String>)> {
    let Ok(args) = serde_json::from_str::<Map<String, Value>>(input) else {
        return Vec::new();
    };
    args.into_iter()
        .map(|(name, value)| match value {
            Value::String(value) => (name, Some(value)),
            _ => (name, None),
        })
        .collect()
}

/// The strings of the list in member `name` of `input`, a JSON object: the
/// first few, then how many more. None unless it is a list of strings.
fn listed(input: &str, name: &str) -> Option<String> {
    let args = serde_json::from_str::<Map<String, Value>>(input).ok()?;
    let list = args.get(name)?.as_array()?;
    let list = list.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?;
    let first = list[..list.len().min(MAX_LISTED)].join(", ");
    match list.len().saturating_sub(MAX_LISTED) {
        0 => Some(first),
        more => Some(format!("{first} and {more} more")),
    }
}

/// The members of `input`, the start of a JSON object, by name, in order,
/// each with its value if that is a string: those whose value has come
/// whole, up to the first that hasn't, to where it stops being such an
/// object, or to the end of its first [`ToolTitle::MAX_PARTIAL_BYTES`]
/// bytes. Escapes are decoded, and members inside members passed over.
fn partial_args(input: &str) -> Vec<(String, Option<String>)> {
    let end = input.len().min(ToolTitle::MAX_PARTIAL_BYTES);
    let mut reader = Reader {
        bytes: &input.as_bytes()[..end],
        at: 0,
    };
    let mut args = Vec::new();
    // It reads until the input ends, or isn't an object's.
    let _ = reader.members(&mut args);
    args
}

/// Reads the start of a JSON text: each read is none where it ends, or
/// where it isn't what the read expects.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    /// An object's members into `args`, each with its value if that is a
    /// string.
    fn members(
        &mut self,
        args: &mut Vec<(String, Option<String>)>,
    ) -> Option<()> {
        self.expect(b'{')?;
        if self.peek()? == b'}' {
            return Some(());
        }
        loop {
            let name = self.string()?;
            self.expect(b':')?;
            let value = match self.peek()? {
                b'"' => Some(self.string()?),
                _ => {
                    self.skip_value()?;
                    None
                }
            };
            args.push((name, value));
            match self.next()? {
                b',' => (),
                b'}' => return Some(()),
                _ => return None,
            }
        }
    }

    /// The next byte past white space, which is passed over.
    fn peek(&mut self) -> Option<u8> {
        while self.bytes.get(self.at)?.is_ascii_whitespace() {
            self.at += 1;
        }
        self.bytes.get(self.at).copied()
    }

    /// The next byte past white space, taken.
    fn next(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.at += 1;
        Some(byte)
    }

    /// Takes `byte`, which must be next past white space.
    fn expect(&mut self, byte: u8) -> Option<()> {
        (self.next()? == byte).then_some(())
    }

    /// A string, decoded, whose opening quote is next past white space.
    fn string(&mut self) -> Option<String> {
        self.expect(b'"')?;
        let mut text = Vec::new();
        loop {
            let rest = self.bytes.get(self.at..)?;
            let run = rest.iter().position(|&b| b == b'"' || b == b'\\')?;
            text.extend_from_slice(&rest[..run]);
            self.at += run + 1;
            if rest[run] == b'"' {
                // A closed string is whole, so it ends on a char's end.
                return String::from_utf8(text).ok();
            }
            let c = self.escaped()?;
            text.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }

    /// The char of the escape after a backslash.
    fn escaped(&mut self) -> Option<char> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(match byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => return self.unicode(),
            _ => return None,
        })
    }

    /// The char of a `\u` escape, whose four hex digits are next. A
    /// surrogate pair's two escapes make one char, and a lone surrogate is
    /// U+FFFD.
    fn unicode(&mut self) -> Option<char> {
        let unit = self.hex()?;
        if !(0xD800..0xDC00).contains(&unit) {
            return Some(char::from_u32(unit).unwrap_or('\u{FFFD}'));
        }
        let after = self.at;
        if *self.bytes.get(self.at)? == b'\\'
            && *self.bytes.get(self.at + 1)? == b'u'
        {
            self.at += 2;
            let low = self.hex()?;
            if (0xDC00..0xE000).contains(&low) {
                let c = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
                return char::from_u32(c);
            }
        }
        // The escape after it, if any, is read on its own.
        self.at = after;
        Some('\u{FFFD}')
    }

    /// The four hex digits next, as a number.
    fn hex(&mut self) -> Option<u32> {
        let digits = self.bytes.get(self.at..self.at + 4)?;
        if !digits.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        self.at += 4;
        let digits = std::str::from_utf8(digits).ok()?;
        u32::from_str_radix(digits, 16).ok()
    }

    /// Passes over a value that isn't a string: an object or an array with
    /// all it holds, or a number, `true`, `false` or `null`.
    fn skip_value(&mut self) -> Option<()> {
        if let b'{' | b'[' = self.peek()? {
            let mut depth = 0_usize;
            loop {
                match *self.bytes.get(self.at)? {
                    b'"' => {
                        self.string()?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => depth -= 1,
                    _ => (),
                }
                self.at += 1;
                if depth == 0 {
                    return Some(());
                }
            }
        }
        let rest = &self.bytes[self.at..];
        let scalar = |b: &u8| b.is_ascii_alphanumeric() || b"+-.".contains(b);
        let len = rest.iter().take_while(|b| scalar(b)).count();
        self.at += len;
        // A scalar is whole only once what follows it has come.
        (len > 0 && len < rest.len()).then_some(())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test {
    use proptest::{collection::btree_map, prelude::*};

    use super::*;

    /// Each tool's words, working and done, and the argument its detail
    /// shows, `-` for none, as `name argument: working | done`.
    const WORDS: &str = "
    read path: Reading | Read
    read_file path: Reading | Read
    write path: Writing | Wrote
    write_file path: Writing | Wrote
    edit path: Editing | Edited
    list path: Listing | Listed
    search pattern: Searching files for | Searched files for
    share_document path: Sharing | Shared
    shell command: Running | Ran
    web_search query: Searching the web for | Searched the web for
    browser_open url: Opening | Opened
    browser_read find: Searching the page for | Searched the page for
    browser_click element: Clicking | Clicked
    browser_type element: Typing into | Typed into
    browser_choose option: Choosing | Chose
    browser_key key: Pressing | Pressed
    browser_back -: Going back | Went back
    browser_upload path: Uploading | Uploaded
    remember note: Remembering: | Remembered:
    edit_memory -: Changing its memory | Changed its memory
    change_memory note: Changing a note: | Changed a note:
    bump_memory -: Bumping a note | Bumped a note
    forget_memory -: Forgetting a note | Forgot a note
    set_about_user name: Setting your name: | Set your name:
    set_about_user time_zone: Setting your time zone: | Set your time zone:
    list_connections -: Checking your connections | Checked your connections
    disconnect_account account: Disconnecting | Disconnected
    search_mail text: Searching your mail | Searched your mail
    read_mail -: Reading a mail | Read a mail
    save_attachment path: Saving an attachment | Saved an attachment
    draft_mail subject: Drafting a mail | Drafted a mail
    send_mail to: Emailing | Emailed
    list_calendars -: Checking your calendars | Checked your calendars
    list_events text: Checking your calendar | Checked your calendar
    create_event title: Adding an event | Added an event
    update_event title: Changing an event | Changed an event
    delete_event -: Deleting an event | Deleted an event
    create_routine bot_name: Setting up a routine | Set up a routine
    list_routines -: Checking your routines | Checked your routines
    delete_routine -: Deleting a routine | Deleted a routine
    end_bot -: Making this a chat again | Made this a chat again
    ask_user question: Asking | Asked
    show_pictures -: Showing pictures | Showed pictures
    show_products -: Showing products | Showed products
    show_places -: Showing places | Showed places
    show_order -: Showing an order | Showed an order
    ";

    /// The action and detail of a call of `name` with `input` at `status`.
    fn shown(
        name: &str,
        input: &str,
        status: ToolStatus,
    ) -> (String, Option<String>) {
        let ToolTitle { action, detail } =
            ToolTitle::of(Some(name), input, status, None);
        (action, detail)
    }

    /// Each tool's words, working in any status but done, with the argument
    /// that says what the call acts on.
    #[test]
    fn a_title_says_what_a_call_does() {
        let working = [
            ToolStatus::Writing,
            ToolStatus::Waiting,
            ToolStatus::Denied,
            ToolStatus::Running,
            ToolStatus::Failed,
        ];
        for line in WORDS.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (head, words) = line.split_once(": ").unwrap();
            let (name, arg) = head.split_once(' ').unwrap();
            let (working_words, done_words) = words.split_once(" | ").unwrap();
            let mut input = serde_json::json!({ "new": "b", "id": "x" });
            if arg != "-" {
                input[arg] = "a\n b".into();
            }
            let input = input.to_string();
            let detail = (arg != "-").then(|| "a b".to_owned());
            for status in working {
                let expected = (working_words.to_owned(), detail.clone());
                assert_eq!(shown(name, &input, status), expected, "{name}");
            }
            let expected = (done_words.to_owned(), detail);
            assert_eq!(shown(name, &input, ToolStatus::Done), expected);
        }
    }

    #[test]
    fn a_share_names_the_file_without_its_folders() {
        let input = r#"{"path":"~/notes/summary.md"}"#;
        let shared = ("Shared".to_owned(), Some("summary.md".to_owned()));
        assert_eq!(shown("share_document", input, ToolStatus::Done), shared);
    }

    /// An act in the browser shows the model's words for what it acts on,
    /// without the marks that would make them read as other words, and
    /// never what it types, nor a secret's name. An upload shows its file's
    /// name, and a call of `browser_tabs` what it does with the tabs.
    #[test]
    fn a_browser_title_shows_what_it_acts_on() {
        let done = ToolStatus::Done;
        let input = r#"{"ref":"e3","element":"\u202egnp.exe","text":"pw"}"#;
        let typed = ("Typed into".to_owned(), Some("gnp.exe".to_owned()));
        assert_eq!(shown("browser_type", input, done), typed);
        let input = r#"{"ref":"e3","text":"hunter2","enter":true}"#;
        let typed = ("Typed into".to_owned(), None);
        assert_eq!(shown("browser_type", input, done), typed);
        for status in [ToolStatus::Writing, ToolStatus::Running] {
            let (action, detail) = shown("browser_type", input, status);
            assert_eq!((action.as_str(), detail), ("Typing into", None));
        }

        // A secret's call shows its site, never its field nor its name;
        // a site that is no host alone, nothing.
        let input = r#"{"ref":"e3","element":"Password","secret":"shop-pw",
            "site":"accounts.shop.example"}"#;
        let site = Some("accounts.shop.example".to_owned());
        let typed = ("Typed a secret into".to_owned(), site.clone());
        assert_eq!(shown("browser_type", input, done), typed);
        let (action, detail) =
            shown("browser_type", input, ToolStatus::Running);
        assert_eq!((action.as_str(), detail), ("Typing a secret into", site));
        let sites = ["", "a.example/x", "me@a.example", "a.example b", "[::1"];
        for site in sites {
            let input = serde_json::json!({
                "element": "Password", "secret": "pw", "site": site,
            });
            let typed = ("Typed a secret into".to_owned(), None);
            let title = shown("browser_type", &input.to_string(), done);
            assert_eq!(title, typed, "{site}");
        }
        let input = r#"{"element":"Password","secret":"pw"}"#;
        let typed = ("Typed a secret into".to_owned(), None);
        assert_eq!(shown("browser_type", input, done), typed);

        let input = r#"{"ref":"e4","path":"~/photos/quokka.jpg"}"#;
        let uploaded = ("Uploaded".to_owned(), Some("quokka.jpg".to_owned()));
        assert_eq!(shown("browser_upload", input, done), uploaded);

        let tabs = [
            ("{}", "Listing tabs", "Listed tabs"),
            (r#"{"switch":2}"#, "Switching tabs", "Switched tabs"),
            (r#"{"close":2}"#, "Closing a tab", "Closed a tab"),
        ];
        for (input, working, finished) in tabs {
            let running = shown("browser_tabs", input, ToolStatus::Running);
            assert_eq!(running, (working.to_owned(), None));
            let listed = shown("browser_tabs", input, done);
            assert_eq!(listed, (finished.to_owned(), None));
        }

        let input = r#"{"task":"Sign in to example.com"}"#;
        let task = Some("Sign in to example.com".to_owned());
        let handing = shown("browser_hand_over", input, ToolStatus::Running);
        assert_eq!(handing, ("Handing over".to_owned(), task.clone()));
        let handed = shown("browser_hand_over", input, done);
        assert_eq!(handed, ("Handed over".to_owned(), task));
    }

    /// A cloud file call names the drive of the provider its account names,
    /// else of the home's files where one provider alone has them, else
    /// none. An upload shows its file's new name, else the file it uploads.
    #[test]
    fn a_cloud_file_title_names_its_drive() {
        let title = |name: &str, input: Value, status, files_at| {
            let input = input.to_string();
            let title = ToolTitle::of(Some(name), &input, status, files_at);
            (title.action, title.detail)
        };
        let (running, done) = (ToolStatus::Running, ToolStatus::Done);
        let dropbox = Some(ConnectionProvider::Dropbox);

        // Each tool's words, working and done, at Dropbox.
        let words = [
            ("search_cloud_files", "Searching", "Searched", "query"),
            ("list_cloud_folder", "Looking in", "Looked in", "-"),
            ("read_cloud_file", "Reading from", "Read from", "-"),
            ("save_cloud_file", "Saving from", "Saved from", "path"),
            ("upload_cloud_file", "Uploading to", "Uploaded to", "name"),
        ];
        for (name, working, finished, arg) in words {
            let input = serde_json::json!({ "id": "f1", arg: "a\n b" });
            let detail = (arg != "-").then(|| "a b".to_owned());
            for (status, verb) in [(running, working), (done, finished)] {
                let action = format!("{verb} Dropbox");
                let shown = title(name, input.clone(), status, dropbox);
                assert_eq!(shown, (action, detail.clone()), "{name}");
            }
        }

        let account =
            |a: &str| serde_json::json!({ "account": a, "query": "tax" });
        let named = account("ada@example.com (Google)");
        let searched = title("search_cloud_files", named, done, dropbox);
        assert_eq!(searched.0, "Searched Google Drive");
        let named = account("ada@example.com (Microsoft)");
        let searched = title("search_cloud_files", named, done, dropbox);
        assert_eq!(searched.0, "Searched OneDrive");
        // An address alone names no provider.
        let named = account("ada@example.com");
        let searched = title("search_cloud_files", named, done, dropbox);
        assert_eq!(searched.0, "Searched Dropbox");
        let searched = title("search_cloud_files", account(""), done, None);
        assert_eq!(searched.0, "Searched your cloud files");

        let path = serde_json::json!({ "path": "out/report.pdf" });
        let uploaded = title("upload_cloud_file", path, done, dropbox);
        assert_eq!(uploaded.1.as_deref(), Some("out/report.pdf"));
    }

    /// A skill read shows the skill's name only as a built-in skill's is
    /// written: not another name, nor one with a direction mark in it.
    #[test]
    fn a_skill_read_shows_only_a_known_name() {
        let read = |name: &str, status| {
            let input = serde_json::json!({ "name": name }).to_string();
            shown("read_skill", &input, status)
        };
        let shopping = Some("shopping".to_owned());
        let reading = ("Reading a skill".to_owned(), shopping.clone());
        assert_eq!(read("shopping", ToolStatus::Running), reading);
        let input = r#"{"name":"shopping""#;
        assert_eq!(shown("read_skill", input, ToolStatus::Writing), reading);
        let done = ToolStatus::Done;
        assert_eq!(
            read("shopping", done),
            ("Read a skill".to_owned(), shopping)
        );

        let others =
            ["cooking", "Shopping", " shopping", "", "shop\u{202E}ping"];
        for name in others {
            let none = ("Read a skill".to_owned(), None);
            assert_eq!(read(name, done), none, "{name:?}");
        }
    }

    /// A page read or opened, or a site called with a secret, shows its
    /// host, or its address unless it has one; a read of the browser's page
    /// without words to find, that it reads; a `set_about_user` that clears
    /// a field, or sets both, that it does; an `edit_memory` that leaves
    /// nothing new, what it forgot.
    #[test]
    fn a_title_reads_some_arguments_closer() {
        let done = ToolStatus::Done;
        let read = |url: &str| {
            let input = serde_json::json!({ "url": url }).to_string();
            shown("read_page", &input, done)
        };
        let host = |host: &str| ("Read".to_owned(), Some(host.to_owned()));
        assert_eq!(
            read("https://me@Example.com:8080/a?b#c"),
            host("Example.com:8080")
        );
        let input = r#"{"url":"https://me@Example.com/a"}"#;
        let opened = ("Opened".to_owned(), Some("Example.com".to_owned()));
        assert_eq!(shown("browser_open", input, done), opened);
        let input = r#"{"secret":"stripe-key",
            "url":"https://api.stripe.com/v1/charges?key={{secret}}"}"#;
        let called = ("Called".to_owned(), Some("api.stripe.com".to_owned()));
        assert_eq!(shown("secret_request", input, done), called);
        let given = r#"{"url":"javascript://example.com/%0Aalert(1)"}"#;
        let (_, detail) = shown("browser_open", given, done);
        assert_eq!(
            detail.as_deref(),
            Some("javascript://example.com/%0Aalert(1)")
        );
        let page = ("Read the page".to_owned(), None);
        for input in [r#"{"from":3}"#, r#"{"find":" \n "}"#] {
            assert_eq!(shown("browser_read", input, done), page, "{input}");
        }
        assert_eq!(read(" http://a.b\\c"), host("a.b"));
        assert_eq!(
            read("https://good.example@evil.example/"),
            host("evil.example")
        );
        assert_eq!(read("HTTPS://[::1]:8080/a"), host("[::1]:8080"));
        assert_eq!(read("Http://[::1]"), host("[::1]"));
        // Any other address, or a host that can't be one, reads as given.
        let given = [
            "example.com/a",
            "https:///a",
            "1http://a.b",
            "ftp://example.com/a",
            "javascript://example.com/%0Aalert(1)",
            "http://[not-ipv6/path",
            "http://[::1]:/a",
            "http://[::1]:8o/a",
        ];
        for url in given {
            assert_eq!(read(url), host(url), "{url}");
        }

        let about = |input: &str| shown("set_about_user", input, done);
        let set = |action: &str, detail: Option<&str>| {
            (action.to_owned(), detail.map(str::to_owned))
        };
        let device = set("Set your time zone:", Some("same as your device"));
        assert_eq!(about(r#"{"time_zone":" "}"#), device);
        assert_eq!(about(r#"{"name":""}"#), set("Cleared your name", None));
        let both = set("Changed your details", None);
        assert_eq!(about(r#"{"name":"Robert","time_zone":""}"#), both);
        let input = r#"{"name":""}"#;
        let (action, _) = shown("set_about_user", input, ToolStatus::Running);
        assert_eq!(action, "Clearing your name");

        let forgot = ("Forgot:".to_owned(), Some("Likes tea".to_owned()));
        for new in [r#","new":" ""#, ""] {
            let input = format!(r#"{{"old":"Likes tea"{new}}}"#);
            assert_eq!(shown("edit_memory", &input, done), forgot);
            let (action, _) = shown("edit_memory", &input, ToolStatus::Failed);
            assert_eq!(action, "Changing its memory");
        }
    }

    /// A mail names whom it went to: an address, or a list's first few
    /// addresses, then how many more.
    #[test]
    fn a_mail_names_whom_it_went_to() {
        let sent = |to: Value| {
            let input = serde_json::json!({ "to": to, "subject": "Hi" });
            shown("send_mail", &input.to_string(), ToolStatus::Done)
        };
        let emailed =
            |to: Option<&str>| ("Emailed".to_owned(), to.map(str::to_owned));
        let two = serde_json::json!(["a@x.io", "b@x.io"]);
        assert_eq!(sent(two), emailed(Some("a@x.io, b@x.io")));
        let four = serde_json::json!(["a@x.io", "b@x.io", "c@x.io", "d@x.io"]);
        let named = "a@x.io, b@x.io, c@x.io and 1 more";
        assert_eq!(sent(four), emailed(Some(named)));
        assert_eq!(sent(serde_json::json!([])), emailed(None));
        assert_eq!(sent(serde_json::json!(["a@x.io", 1])), emailed(None));
    }

    /// A tool without words of its own shows its name as it is, and the most
    /// telling of its arguments; a call whose tool isn't said yet, that it
    /// works. Input that isn't a JSON object has no arguments.
    #[test]
    fn a_title_of_any_tool() {
        let done = ToolStatus::Done;
        let top_up = |input| shown("top_up", input, done);
        let gist = r#"{"to":"","path":"a","command":"go","url":"u"}"#;
        assert_eq!(top_up(gist), ("top_up".to_owned(), Some("go".to_owned())));
        assert_eq!(top_up(r#"{"to":"","path":"a"}"#).1.as_deref(), Some("a"));
        assert_eq!(top_up(r#"{"amount":5,"to":""}"#).1, None);
        assert_eq!(shown("shell", "ls", done), ("Ran".to_owned(), None));
        assert_eq!(shown("shell", "[]", done), ("Ran".to_owned(), None));

        let working = ToolTitle {
            action: "Working".to_owned(),
            detail: None,
        };
        let input = r#"{"path":"a"}"#;
        assert_eq!(
            ToolTitle::of(None, input, ToolStatus::Writing, None),
            working
        );
        assert_eq!(ToolTitle::of(Some("\u{202E}"), "{}", done, None), working);
    }

    /// A detail is plain text on one line, its control characters and the
    /// bidi controls that reorder text dropped, and cut past its bound; so
    /// is a name a title shows as it is.
    #[test]
    fn a_detail_is_one_line_of_plain_text() {
        let input = r#"{"command":"  echo a\n\tb \u202ereversed\u0007 "}"#;
        let shown = ToolTitle::of(Some("shell"), input, ToolStatus::Done, None);
        assert_eq!(shown.detail.as_deref(), Some("echo a b reversed"));

        let long = "語".repeat(ToolTitle::MAX_DETAIL_CHARS + 1);
        let input = serde_json::json!({ "command": long }).to_string();
        let detail =
            ToolTitle::of(Some("shell"), &input, ToolStatus::Done, None)
                .detail
                .unwrap();
        assert_eq!(detail.chars().count(), ToolTitle::MAX_DETAIL_CHARS);
        assert!(detail.ends_with("語…"));
        let exact = "語".repeat(ToolTitle::MAX_DETAIL_CHARS);
        assert_eq!(clipped(&exact), exact);

        let name = "do\u{2066}_this\u{200F}\nnow";
        let shown = ToolTitle::of(Some(name), "{}", ToolStatus::Done, None);
        assert_eq!(shown.action, "do_this now");
    }

    /// A detail drops the direction marks and zero-width spaces that could
    /// make it read as other than it is, but keeps the joiners that scripts
    /// and emoji need.
    #[test]
    fn a_detail_drops_unseen_marks() {
        let detail = |path: &str| {
            let input = serde_json::json!({ "path": path }).to_string();
            ToolTitle::of(Some("read"), &input, ToolStatus::Done, None).detail
        };
        for mark in [
            '\u{061C}', '\u{200B}', '\u{200E}', '\u{200F}', '\u{2060}',
            '\u{FEFF}',
        ] {
            let path = format!("notes/{mark}a{mark}.md");
            assert_eq!(
                detail(&path).as_deref(),
                Some("notes/a.md"),
                "{mark:?}"
            );
        }
        let joined = "می\u{200C}خواهم 👩\u{200D}🌾.md";
        assert_eq!(detail(joined).as_deref(), Some(joined));
    }

    /// While a call is being written, its detail shows as soon as its
    /// argument is whole, and before the rest of its input has come.
    #[test]
    fn a_detail_shows_once_its_argument_is_whole() {
        let input = r#"{"path": "packing \"list\"é.md", "content": "Socks\n"#;
        let detail = |cut: usize| {
            let shown = ToolTitle::of(
                Some("write"),
                &input[..cut],
                ToolStatus::Writing,
                None,
            );
            assert_eq!(shown.action, "Writing");
            shown.detail
        };
        let closed = input.find(".md\"").unwrap() + 4;
        let cuts = input.char_indices().map(|(at, _)| at);
        for cut in cuts.chain([input.len()]) {
            let expected = (cut >= closed).then_some("packing \"list\"é.md");
            assert_eq!(detail(cut).as_deref(), expected, "Cut at {cut}");
        }
    }

    /// While a call is being written, its input is read no further than its
    /// bound; once it is finished, whole.
    #[test]
    fn a_call_being_written_is_read_to_a_bound() {
        let max = ToolTitle::MAX_PARTIAL_BYTES;
        let at = |pad: usize| {
            let content = "x".repeat(pad);
            format!(r#"{{"content":"{content}","path":"a.md"}}"#)
        };
        let fits = at(max - r#"{"content":"","path":"a.md"}"#.len());
        let past = at(max);
        let detail = |input: &str, status| {
            ToolTitle::of(Some("write"), input, status, None).detail
        };
        let written = detail(&fits, ToolStatus::Writing);
        assert_eq!(written.as_deref(), Some("a.md"));
        assert_eq!(detail(&past, ToolStatus::Writing), None);
        assert_eq!(detail(&past, ToolStatus::Done).as_deref(), Some("a.md"));

        // Members inside members pass, and scalars once they end.
        let input = concat!(
            r#" { "n" : -1.5e3 , "a" : [ {"path":"x]}"} , [] ], "#,
            r#""t": true, "path" : "b" }"#,
        );
        let member = |name: &str, value: Option<&str>| {
            (name.to_owned(), value.map(str::to_owned))
        };
        let args = [
            member("n", None),
            member("a", None),
            member("t", None),
            member("path", Some("b")),
        ];
        assert_eq!(partial_args(input), args);
        assert_eq!(partial_args(r#"{"n":12"#), []);
        assert_eq!(partial_args(r#"{"path":"a","n":1"#).len(), 1);
    }

    /// A name given twice reads as its last member, as the tool reads it,
    /// from the moment that member is whole.
    #[test]
    fn a_name_given_twice_reads_as_its_last() {
        let detail = |input: &str, status| {
            ToolTitle::of(Some("write"), input, status, None).detail
        };
        let input = r#"{"path":"old.md","path":"new.md","content":"#;
        let second = input.find("new.md").unwrap();
        let writing = ToolStatus::Writing;
        assert_eq!(
            detail(&input[..second], writing).as_deref(),
            Some("old.md")
        );
        assert_eq!(detail(input, writing).as_deref(), Some("new.md"));
        let done = r#"{"path":"old.md","path":"new.md"}"#;
        assert_eq!(detail(done, ToolStatus::Done).as_deref(), Some("new.md"));
        let not_text = r#"{"path":"a.md","path":1}"#;
        assert_eq!(detail(not_text, writing), None);
        assert_eq!(detail(not_text, ToolStatus::Done), None);
    }

    /// Escapes decode as JSON's do, with a lone surrogate as U+FFFD; a bad
    /// escape ends the reading.
    #[test]
    fn escapes_decode() {
        let read = |value: &str| {
            let args = partial_args(&format!(r#"{{"a":"{value}"}}"#));
            args.into_iter().next().and_then(|(_, value)| value)
        };
        assert_eq!(
            read(r#"😀\/\b\f\n\r\t"#).as_deref(),
            Some("😀/\u{8}\u{c}\n\r\t")
        );
        assert_eq!(read(r#"\ud83dx"#).as_deref(), Some("\u{FFFD}x"));
        assert_eq!(read(r#"\ud83d\u0041"#).as_deref(), Some("\u{FFFD}A"));
        assert_eq!(read(r#"\ud83d"#).as_deref(), Some("\u{FFFD}"));
        assert_eq!(read(r#"\ude00"#).as_deref(), Some("\u{FFFD}"));
        assert_eq!(read(r#"\x"#), None);
        assert_eq!(read(r#"\u+123"#), None);
    }

    /// A JSON value: a string, a scalar, or a few of them nested.
    fn value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            any::<String>().prop_map(Value::String),
            any::<i64>().prop_map(Value::from),
            any::<f64>()
                .prop_filter("finite", |n| n.is_finite())
                .prop_map(Value::from),
            any::<bool>().prop_map(Value::Bool),
            Just(Value::Null),
        ];
        leaf.prop_recursive(3, 16, 4, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..4)
                    .prop_map(Value::Array),
                btree_map(any::<String>(), inner, 0..4)
                    .prop_map(|map| Value::Object(map.into_iter().collect())),
            ]
        })
    }

    /// A member's name: often one of a few, so that some are given twice.
    fn name() -> impl Strategy<Value = String> {
        prop_oneof![any::<String>(), "[ab]"]
    }

    proptest! {
        /// However a call's input is cut, its members read so far are those
        /// before the cut, each as JSON decodes it, from the moment its value
        /// has come whole; and so all of them, as far as the bound. A name
        /// given twice reads as its last member, as the whole reading has it.
        #[test]
        fn partial_reading_follows_whole_reading(
            members in prop::collection::vec((name(), value()), 0..6),
            spaced in any::<bool>(),
        ) {
            // The object, which a `Value` can't hold with a name given twice,
            // written compactly, or spaced with its values pretty.
            let write = |value: &Value| match spaced {
                true => serde_json::to_string_pretty(value).unwrap(),
                false => serde_json::to_string(value).unwrap(),
            };
            let (open, colon, comma, close) = match spaced {
                true => ("{\n  ", " : ", " ,\n  ", "\n}"),
                false => ("{", ":", ",", "}"),
            };
            let written = members
                .iter()
                .map(|(name, value)| {
                    let name = serde_json::to_string(name).unwrap();
                    format!("{name}{colon}{}", write(value))
                })
                .collect::<Vec<_>>();
            let input = format!("{open}{}{close}", written.join(comma));
            let expected = members
                .iter()
                .map(|(name, value)| {
                    (name.clone(), value.as_str().map(str::to_owned))
                })
                .collect::<Vec<_>>();
            // Where each member is read whole, when written compactly: after
            // its value, or after the byte past a scalar.
            let mut ends = Vec::new();
            let mut at = open.len();
            for ((_, value), member) in members.iter().zip(&written) {
                at += member.len();
                let scalar = !matches!(
                    value,
                    Value::String(_) | Value::Array(_) | Value::Object(_)
                );
                ends.push(at + usize::from(scalar));
                at += comma.len();
            }

            let mut read = Vec::new();
            for (cut, _) in input.char_indices().chain([(input.len(), ' ')]) {
                let now = partial_args(&input[..cut]);
                prop_assert!(now.starts_with(&read), "Cut at {}", cut);
                prop_assert!(expected.starts_with(&now), "Cut at {}", cut);
                read = now;
                if !spaced && cut <= ToolTitle::MAX_PARTIAL_BYTES {
                    let whole = ends.iter().filter(|end| **end <= cut).count();
                    prop_assert_eq!(read.len(), whole, "Cut at {}", cut);
                }
            }
            if input.len() <= ToolTitle::MAX_PARTIAL_BYTES {
                prop_assert_eq!(&read, &expected);
                let whole = whole_args(&input);
                for (name, _) in &members {
                    let last = |args: &[(String, Option<String>)]| {
                        args.iter().rfind(|(n, _)| n == name).cloned()
                    };
                    prop_assert_eq!(last(&read), last(&whole), "{:?}", name);
                }
            }
        }

        /// Any text reads without a panic, in each status.
        #[test]
        fn any_text_reads(
            name in prop::option::of(any::<String>()),
            input in any::<String>(),
            bytes in prop::collection::vec(any::<u8>(), 0..64),
        ) {
            let bytes = String::from_utf8_lossy(&bytes);
            let input = format!("{{\"a\":\"{input}{bytes}");
            for status in [ToolStatus::Writing, ToolStatus::Done] {
                let _ = ToolTitle::of(name.as_deref(), &input, status, None);
                let _ = ToolTitle::of(name.as_deref(), &input[1..], status, None);
            }
        }
    }
}
