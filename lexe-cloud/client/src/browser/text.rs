//! The text the CLI prints for each answer: the driver's lines as it writes
//! them, and sentences, in parentheses, around them.

use std::fmt::Write;

use super::{
    Acted, Evaluated, Happened, InUse, Named, Page, Pong, Read, Saved, Shown,
    Step, StepError, Tab, Tabs,
};

/// The text of `ok`, the answer to `step`.
pub fn answer(
    step: &Step,
    ok: serde_json::Value,
) -> serde_json::Result<String> {
    let text = match step {
        Step::Ping => pong(&serde_json::from_value(ok)?),
        Step::Open { .. }
        | Step::Back
        | Step::Forward
        | Step::Reload
        | Step::Click { .. }
        | Step::Hover { .. }
        | Step::Drag { .. }
        | Step::Check { .. }
        | Step::Fill { .. }
        | Step::Press { .. }
        | Step::Select { .. }
        | Step::Scroll { .. }
        | Step::Switch { .. }
        | Step::NewTab { .. }
        | Step::WaitForLoad { .. } => acted(&serde_json::from_value(ok)?),
        Step::Read(step) => {
            let lines = match (&step.find, &step.within) {
                (Some(_), _) => Lines::Found,
                (None, Some(_)) => Lines::Thing,
                (None, None) => Lines::Page,
            };
            read(&serde_json::from_value(ok)?, lines)
        }
        Step::Tabs | Step::Close { .. } => tabs(&serde_json::from_value(ok)?),
        Step::WaitForText { .. } =>
            read(&serde_json::from_value(ok)?, Lines::Found),
        Step::Page | Step::WaitForSelector { .. } => {
            let tab = serde_json::from_value::<Tab>(ok)?;
            format!("{}\n{}\n", tab.title, tab.url)
        }
        Step::Eval { .. } => evaluated(serde_json::from_value(ok)?),
        // The CLI writes a picture to a file, and says where.
        Step::Screenshot { .. } | Step::Unknown => format!("{ok}\n"),
    };
    Ok(text)
}

/// The title of the page a [`Step::Page`] answered, alone.
pub fn title(ok: serde_json::Value) -> serde_json::Result<String> {
    let tab = serde_json::from_value::<Tab>(ok)?;
    Ok(format!("{}\n", tab.title))
}

/// The address of the page a [`Step::Page`] answered, alone.
pub fn url(ok: serde_json::Value) -> serde_json::Result<String> {
    let tab = serde_json::from_value::<Tab>(ok)?;
    Ok(format!("{}\n", tab.url))
}

/// What a script gave: a string as it is, and anything else as JSON.
pub fn evaluated(evaluated: Evaluated) -> String {
    match evaluated.value {
        serde_json::Value::String(text) => format!("{text}\n"),
        value => format!("{value}\n"),
    }
}

pub fn pong(pong: &Pong) -> String {
    format!("{}\n", pong.version)
}

/// What an act did: the page it went to, or the lines of the page that
/// changed, by number, then what the page did on its own.
pub fn acted(acted: &Acted) -> String {
    let mut text = String::new();
    match &acted.shown {
        Shown::Page {
            page: shown,
            new_tab,
        } => {
            page(&mut text, shown);
            if let Some(number) = new_tab {
                let _ = writeln!(
                    text,
                    "(It opened tab {number}, which is now the session's.)"
                );
            }
        }
        Shown::Changed { lines, more, fewer } => {
            if lines.is_empty() && *fewer == 0 {
                text.push_str("(Nothing on the page changed.)\n");
            }
            for line in lines {
                let _ = writeln!(text, "{}: {}", line.number, line.text);
            }
            if *more > 0 {
                let _ = writeln!(
                    text,
                    "({more} more lines changed: a snapshot reads them.)"
                );
            }
            if *fewer > 0 {
                let _ = writeln!(text, "(The page has {fewer} fewer lines.)");
            }
        }
        Shown::Nothing => (),
    }
    happened(&mut text, &acted.happened);
    text
}

/// Which of a page's lines a read answered, which says how they print.
#[derive(Copy, Clone)]
pub enum Lines {
    /// The page's, after its title and address.
    Page,
    /// Those a find matched, each after its number.
    Found,
    /// A thing's, alone.
    Thing,
}

/// A page's `lines`; where to read on from; and what the page did on its
/// own.
pub fn read(read: &Read, lines: Lines) -> String {
    let mut text = String::new();
    if let Lines::Page = lines {
        let (title, url) = (&read.page.title, &read.page.url);
        let _ = writeln!(text, "{title}\n{url}\n");
    }
    if read.page.loading {
        text.push_str("(The page is still loading: read it again for more.)\n");
    }
    if read.lines.is_empty() {
        let _ = match read.total {
            0 => writeln!(text, "(The page shows no text.)"),
            total => writeln!(text, "(None of the page's {total} lines.)"),
        };
    }
    for line in &read.lines {
        let _ = match lines {
            Lines::Found => writeln!(text, "{}: {}", line.number, line.text),
            Lines::Page | Lines::Thing => writeln!(text, "{}", line.text),
        };
    }
    if let (Some(next), Some(first), Some(last)) =
        (read.next, read.lines.first(), read.lines.last())
    {
        let (first, last, total) = (first.number, last.number, read.total);
        let _ = writeln!(
            text,
            "(Lines {first} to {last} of {total}: read on with --from \
             {next}.)"
        );
    }
    happened(&mut text, &read.happened);
    text
}

/// The browser's tabs, each with its number, title and address, and whose
/// it is.
pub fn tabs(tabs: &Tabs) -> String {
    let mut text = String::new();
    for tab in &tabs.tabs {
        let (number, title, url) = (tab.number, &tab.title, &tab.url);
        let whose = match tab.in_use {
            Some(InUse::Here) => " (this session's)",
            Some(InUse::Elsewhere) => " (another session's)",
            None => "",
        };
        let _ = writeln!(text, "{number}: {title} - {url}{whose}");
    }
    text
}

/// Why a step failed, then the page's words it was refused over.
pub fn error(error: &StepError) -> String {
    let mut text = error.msg.clone();
    if let Some(words) = &error.words {
        let named = match words.named {
            Named::Over => "Over it",
            Named::Options => "Options",
            Named::Thing => "The thing",
            Named::Other => "Its words",
        };
        let _ = write!(text, "\n{named}:\n{}", words.text);
    }
    text
}

/// A page's title and address.
fn page(text: &mut String, page: &Page) {
    let _ = writeln!(text, "{}\n{}", page.title, page.url);
    if page.loading {
        text.push_str("(It was still loading: a snapshot reads what came.)\n");
    }
}

/// The dialogs the page opened, as each was answered, and its downloads.
fn happened(text: &mut String, happened: &Happened) {
    for dialog in &happened.dialogs {
        let answered = match (dialog.kind.as_str(), dialog.accepted) {
            ("alert", _) => "closed",
            (_, true) => "accepted",
            (_, false) => "dismissed",
        };
        let (kind, message) = (&dialog.kind, &dialog.message);
        let _ = writeln!(text, "(A {kind} dialog, {answered}: {message})");
    }
    if happened.more_dialogs > 0 {
        let more = happened.more_dialogs;
        let _ = writeln!(text, "({more} more dialogs, answered the same way.)");
    }
    for download in &happened.downloads {
        let (name, path) = (&download.name, &download.path);
        let _ = match download.saved {
            Saved::Done { bytes } =>
                writeln!(text, "(Downloaded {path}: {bytes} bytes.)"),
            Saved::Coming { minutes } => writeln!(
                text,
                "(Downloading {name} to {path}: it goes on, and is \
                 canceled if still coming {minutes} minutes after it \
                 began.)"
            ),
            Saved::Canceled =>
                writeln!(text, "(The download of {name} was canceled.)"),
            Saved::TooLarge { bytes } => writeln!(
                text,
                "(The download of {name} was canceled: it was over {bytes} \
                 bytes.)"
            ),
        };
    }
    if happened.refused_downloads > 0 {
        let refused = happened.refused_downloads;
        let _ = writeln!(
            text,
            "({refused} more downloads the page began were canceled.)"
        );
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::browser::{Dialog, Download, ErrorKind, Line, Words};

    fn line(number: usize, text: &str) -> Line {
        Line {
            number,
            text: text.to_owned(),
        }
    }

    fn shop() -> Page {
        Page {
            url: "https://shop.example.com/".to_owned(),
            title: "Shop".to_owned(),
            loading: false,
        }
    }

    #[test]
    fn acts_print_the_page_or_its_changes() {
        let went = Acted {
            did: None,
            shown: Shown::Page {
                page: shop(),
                new_tab: Some(2),
            },
            happened: Happened::default(),
        };
        assert_eq!(
            acted(&went),
            "Shop\nhttps://shop.example.com/\n(It opened tab 2, which is \
             now the session's.)\n"
        );

        let changed = Acted {
            did: Some("button \"Add\"".to_owned()),
            shown: Shown::Changed {
                lines: vec![line(8, "Cart: 1 item")],
                more: 3,
                fewer: 1,
            },
            happened: Happened {
                dialogs: vec![Dialog {
                    kind: "confirm".to_owned(),
                    message: "Sure?".to_owned(),
                    accepted: true,
                }],
                more_dialogs: 0,
                downloads: vec![Download {
                    name: "a.pdf".to_owned(),
                    path: "/home/agent/Downloads/a.pdf".to_owned(),
                    saved: Saved::Done { bytes: 12 },
                }],
                refused_downloads: 0,
            },
        };
        assert_eq!(
            acted(&changed),
            "8: Cart: 1 item\n(3 more lines changed: a snapshot reads \
             them.)\n(The page has 1 fewer lines.)\n(A confirm dialog, \
             accepted: Sure?)\n(Downloaded /home/agent/Downloads/a.pdf: 12 \
             bytes.)\n"
        );

        let unchanged = Acted {
            did: None,
            shown: Shown::Changed {
                lines: Vec::new(),
                more: 0,
                fewer: 0,
            },
            happened: Happened::default(),
        };
        assert_eq!(acted(&unchanged), "(Nothing on the page changed.)\n");
    }

    #[test]
    fn reads_print_lines_and_where_to_read_on() {
        let first = Read {
            page: shop(),
            lines: vec![line(1, "# Shop"), line(2, "  button \"Add\" [e3]")],
            total: 5,
            next: Some(3),
            happened: Happened::default(),
        };
        assert_eq!(
            read(&first, Lines::Page),
            "Shop\nhttps://shop.example.com/\n\n# Shop\n  button \"Add\" \
             [e3]\n(Lines 1 to 2 of 5: read on with --from 3.)\n"
        );
        assert_eq!(
            read(&first, Lines::Thing),
            "# Shop\n  button \"Add\" [e3]\n(Lines 1 to 2 of 5: read on \
             with --from 3.)\n"
        );
        let found = Read {
            lines: vec![line(4, "Cart: empty")],
            next: None,
            ..first.clone()
        };
        assert_eq!(read(&found, Lines::Found), "4: Cart: empty\n");
        let none = Read {
            lines: Vec::new(),
            ..found.clone()
        };
        assert_eq!(
            read(&none, Lines::Found),
            "(None of the page's 5 lines.)\n"
        );
        let empty = Read { total: 0, ..none };
        assert_eq!(read(&empty, Lines::Thing), "(The page shows no text.)\n");
    }

    #[test]
    fn a_page_prints_its_title_and_address() {
        let tab = serde_json::json!({
            "number": 2,
            "title": "Shop",
            "url": "https://shop.example.com/",
            "in_use": "here",
        });
        let page = answer(&Step::Page, tab.clone()).unwrap();
        assert_eq!(page, "Shop\nhttps://shop.example.com/\n");
        assert_eq!(title(tab.clone()).unwrap(), "Shop\n");
        assert_eq!(url(tab).unwrap(), "https://shop.example.com/\n");
    }

    #[test]
    fn errors_print_the_words_refused_over() {
        let refused = StepError {
            words: Some(Words {
                named: Named::Options,
                text: "Small\nLarge".to_owned(),
            }),
            ..StepError::new(ErrorKind::Refused, "No such option")
        };
        assert_eq!(error(&refused), "No such option\nOptions:\nSmall\nLarge");
    }
}
