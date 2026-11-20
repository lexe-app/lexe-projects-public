//! "Cloud"'s files: a small tree on its computer, which its sessions list and
//! read a moment after they are asked, as a real cloud home's do. "Work
//! laptop", a machine home, refuses, as a real one does.

use lexe_bot_core::session::{
    FileEntry, FileKind, FileOutcome, FilesOutcome, MAX_FILE_LEN,
};

use super::*;

/// A file of the tree, or a folder or link with something odd about it.
enum Content {
    Text(&'static str),
    Bytes(&'static [u8]),
    /// Too large to send: this many bytes.
    Large(u64),
    /// A folder the agent may not open.
    Denied,
    /// A folder with nothing in it.
    Empty,
    /// A folder whose listing sends only the files under it here, and says
    /// there are more.
    Partial,
    /// A link, which a client doesn't open.
    Link,
}

/// The tree, by path from the agent's working directory.
const TREE: &[(&str, Content)] = &[
    ("companies/acme/brief.md", Content::Text(BRIEF)),
    ("companies/acme/log.md", Content::Text(LOG)),
    ("companies/acme/open-questions.md", Content::Text(QUESTIONS)),
    ("data.csv", Content::Text(DATA)),
    ("logo.png", Content::Bytes(LOGO)),
    ("notes/daily", Content::Partial),
    ("notes/daily/2026-11-17.md", Content::Text(DAY)),
    ("notes/daily/2026-11-18.md", Content::Text(DAY)),
    ("notes/drafts", Content::Empty),
    ("notes/latest", Content::Link),
    ("notes/summary.md", Content::Text(script::SUMMARY)),
    ("private", Content::Denied),
    ("recording.wav", Content::Large(3_481_600)),
];

const BRIEF: &str = "\
# Acme Robotics

Acme builds picking robots for mid-sized warehouses. They raised a $40M
Series B in March and are expanding into Europe.

## Key people

| Name | Role | Last contact |
|---|---|---|
| Dana Whitfield | CEO | 12 November |
| Raj Patel | Head of operations | 3 November |
| Lena Brandt | Procurement | Not yet |

## What they need

- A payments provider for 9 new countries by Q2
- Payouts to contractors in local currency
- One contract, not one per country

## Next steps

1. Send Raj the pricing sheet
2. Ask Dana for an introduction to Lena
3. Draft a proposal once the open questions are answered
";

const QUESTIONS: &str = "\
# Open questions

- [ ] Which 9 countries, and in what order?
- [ ] Do contractors invoice Acme, or does Acme pay on a schedule?
- [x] Is there a budget for this year? Yes: from January.
";

const LOG: &str = "\
# Log

## 14 November

Raj replied: pricing first, then a call with procurement.

## 12 November

Intro call with Dana. Expansion is the priority for next year.
";

const DAY: &str = "\
# Notes

Calls in the morning, then the pricing sheet for Raj.
";

const DATA: &str = "\
country,contractors,currency
Germany,42,EUR
France,31,EUR
Poland,18,PLN
Sweden,9,SEK
";

/// A PNG's first bytes, which aren't UTF-8.
const LOGO: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
    0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x40,
    0x08, 0x06, 0x00, 0x00, 0x00, 0xaa, 0x69, 0x71, 0xde,
];

impl Ctx {
    /// Answers `message`, a `list_files` or a `read_file` of this device's
    /// session with `home`, a moment later.
    pub(super) fn answer_files(&self, home: HomeId, message: ToHome) {
        let ctx = self.clone();
        self.platform.spawn(Box::pin(async move {
            ctx.platform.sleep(Self::LATENCY).await;
            let mut world = ctx.lock();
            let machine = world.home(home).kind == HomeKind::Machine;
            let refused = "Files aren't available on this computer yet.";
            let answer = match message {
                ToHome::ListFiles { request, path } => ToClient::Files {
                    request,
                    outcome: match machine {
                        true => FilesOutcome::Failed {
                            why: refused.to_owned(),
                        },
                        false => list(&path),
                    },
                },
                ToHome::ReadFile { request, path } => ToClient::File {
                    request,
                    outcome: match machine {
                        true => FileOutcome::Failed {
                            why: refused.to_owned(),
                        },
                        false => read(&path),
                    },
                },
                _ => return,
            };
            ctx.send(&mut world, home, answer);
        }));
    }
}

/// The folder at `path`: folders first, then by name.
fn list(path: &str) -> FilesOutcome {
    let path = resolve(path);
    let failed = |why: &str| FilesOutcome::Failed {
        why: why.to_owned(),
    };
    let here = content(&path);
    if matches!(here, Some(Content::Denied)) {
        return failed("The computer doesn't let the agent open this folder.");
    }
    let prefix = match path.is_empty() {
        true => String::new(),
        false => format!("{path}/"),
    };
    let mut entries = Vec::<FileEntry>::new();
    for (file, content) in TREE {
        let Some(rest) = file.strip_prefix(&prefix) else {
            continue;
        };
        let (name, kind, size) = match (rest.split_once('/'), content) {
            (Some(_), _)
            | (None, Content::Denied | Content::Empty | Content::Partial) =>
                (dir_name(rest), FileKind::Dir, None),
            (None, Content::Link) => (rest, FileKind::Other, None),
            (None, Content::Text(text)) =>
                (rest, FileKind::File, Some(text.len() as u64)),
            (None, Content::Bytes(data)) =>
                (rest, FileKind::File, Some(data.len() as u64)),
            (None, Content::Large(size)) => (rest, FileKind::File, Some(*size)),
        };
        if !entries.iter().any(|entry| entry.name == name) {
            let name = name.to_owned();
            entries.push(FileEntry { name, kind, size });
        }
    }
    if entries.is_empty() && !matches!(here, Some(Content::Empty)) {
        return failed("No such folder.");
    }
    entries.sort_by_key(|entry| {
        (entry.kind != FileKind::Dir, entry.name.to_lowercase())
    });
    FilesOutcome::Listed {
        path,
        entries,
        more: matches!(here, Some(Content::Partial)),
    }
}

/// The file at `path`.
fn read(path: &str) -> FileOutcome {
    let path = resolve(path);
    let failed = |why: &str| FileOutcome::Failed {
        why: why.to_owned(),
    };
    let read = |data: &[u8]| FileOutcome::Read {
        path: path.clone(),
        size: data.len() as u64,
        data: data.to_vec(),
    };
    match content(&path) {
        Some(Content::Text(text)) => read(text.as_bytes()),
        Some(Content::Bytes(data)) => read(data),
        Some(Content::Large(size)) => FileOutcome::TooLarge {
            size: *size,
            limit: MAX_FILE_LEN,
        },
        Some(
            Content::Denied | Content::Empty | Content::Partial | Content::Link,
        ) => failed("Couldn't read this file."),
        None if TREE.iter().any(|(file, _)| file.starts_with(&path)) =>
            failed("Couldn't read this file."),
        None => failed("No such file."),
    }
}

/// What the tree holds at `path`, if a file or a folder of note.
fn content(path: &str) -> Option<&'static Content> {
    TREE.iter()
        .find(|(file, _)| *file == path)
        .map(|(_, content)| content)
}

/// The first part of `rest`.
fn dir_name(rest: &str) -> &str {
    rest.split('/').next().unwrap_or(rest)
}

/// `path` as the agent's tools resolve it, in the tree's terms: `~/` and
/// `./` dropped, and no trailing `/`.
fn resolve(path: &str) -> String {
    let path = path.strip_prefix('@').unwrap_or(path);
    let (home, path) = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => (true, rest),
        _ => (false, path),
    };
    let absolute = !home && path.starts_with('/');
    let parts = path.split('/').filter(|part| !matches!(*part, "" | "."));
    let relative = parts.collect::<Vec<_>>().join("/");
    match absolute {
        true => format!("/{relative}"),
        false => relative,
    }
}
