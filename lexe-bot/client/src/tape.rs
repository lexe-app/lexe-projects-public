//! The demo's tapes: a chat of a real account, recorded for the fake's
//! `demo` scenario to play as it happened. A tape is files of one framing:
//! the chat's, with what the client was told of the chat, and for each step
//! a skip can land on, a part of each desktop connection's stream and one of
//! the browser's pictures.
//!
//! A file is a header, then records, each at a time on the tape's clock,
//! which never goes back. Numbers are big-endian:
//!
//! ```text
//! header:  b"LBDT"  major: u16  minor: u16  file: u8
//! record:  at_ms: u32  kind: u8  len: u32  payload: [u8; len]
//! ```
//!
//! The first record is the file's [`Index`], which says what the file holds.
//! A reader refuses another major, and reads a newer minor as its own,
//! passing over each record of a kind it doesn't know.
//!
//! Of the log's records and a home's messages, a tape holds only the kinds a
//! chat's turns are made of, so that it carries nothing else of the account
//! it was recorded on. Its writer and its reader both refuse any other.
//!
//! The reader is the player's, with `fake`, and the writer the recorder's,
//! with `tape`.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used
)]

use lexe_bot_core::{
    log::{Body, RecordRef, Request},
    session::{BrowserViewState, ToClient},
};
use serde::{Deserialize, Serialize};

/// The framing's version. Another major's tape is refused, and a newer
/// minor's reads as this one.
pub const MAJOR: u16 = 1;
pub const MINOR: u16 = 0;

/// A tape file's first bytes.
const MAGIC: [u8; 4] = *b"LBDT";

/// A tape file's first record, which says what the file holds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Index {
    Chat(ChatIndex),
    Desktop(DesktopIndex),
    Pictures(PicturesIndex),
}

/// A chat file's index: the story, and its steps' parts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ChatIndex {
    /// The story's name in addresses, as `weather`.
    pub slug: String,
    pub title: String,
    /// How long the recording ran.
    pub recorded_ms: u32,
    /// How long the tape plays, its waits cut.
    pub played_ms: u32,
    pub desktop: DesktopFormat,
    /// Each step's parts, from the first.
    pub steps: Vec<StepParts>,
}

/// What the desktop's stream was asked for, which its player decodes: RFB's
/// pixel format, as SetPixelFormat sends it, and the encodings, as
/// SetEncodings does.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DesktopFormat {
    pub pixel_format: [u8; 16],
    pub encodings: Vec<i32>,
}

/// The files of a step's parts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StepParts {
    /// Each desktop connection's stream during the step, from the first
    /// connection's. Each step opens one, so step `n` has `n`.
    pub desktop: Vec<String>,
    /// The browser's pictures during the step, if it took any.
    pub pictures: Option<String>,
}

/// A desktop part's index: whose stream it holds, and when, each from 1.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DesktopIndex {
    pub connection: u8,
    pub step: u8,
}

/// A pictures part's index: its step, from 1.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PicturesIndex {
    pub step: u8,
}

/// A record after the index, at `at_ms` on the tape's clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub at_ms: u32,
    pub record: Record,
}

/// What a tape records after its index.
#[derive(Clone, Debug, PartialEq)]
pub enum Record {
    /// In a chat file: one of the chat's records in the log.
    Body(TapedBody),
    /// In a chat file: a message from the chat's home.
    Message(ToClient),
    /// In a chat file: a step starts.
    Step(Step),
    /// In a chat file: a span of the recording, starting here, that plays
    /// shorter than it ran.
    Cut(Cut),
    /// In a desktop part: more of the stream, as one message from the
    /// desktop's host carried it.
    Rfb(Vec<u8>),
    /// In a pictures part: a picture of the browser's tab.
    Picture(Picture),
}

/// One of the log's records, as a tape keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TapedBody {
    pub role: Role,
    /// The record's own reference, which later records name in their `re`.
    pub id: RecordRef,
    pub body: Body,
}

/// Who wrote one of the log's records.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The chat's home.
    Home,
    /// A device of the account.
    Device,
}

/// A step's start.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// From 1.
    pub index: u8,
}

/// A span of the recording that plays shorter than it ran.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    pub recorded_ms: u32,
    pub played_ms: u32,
}

/// A picture of the browser's tab, as a `browser_frame` answer carries it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Picture {
    pub head: PictureHead,
    pub jpeg: Vec<u8>,
}

/// What a `browser_frame` answer says of its picture.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PictureHead {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub view: BrowserViewState,
}

/// Why a tape file can't be read or written.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum TapeError {
    #[error("Not a tape")]
    NotATape,
    #[error("A tape of major version {0}, which this reader can't read")]
    Major(u16),
    #[error("A tape cut off")]
    CutOff,
    #[error("A record at {0} ms, earlier than the last")]
    Backwards(u32),
    #[error("A record of kind {0} in a file that doesn't hold it")]
    Misplaced(u8),
    #[error("A {0} of a kind a tape doesn't hold")]
    NotTaped(&'static str),
    #[error("A record of kind {kind} whose JSON fails: {why}")]
    Json { kind: u8, why: String },
    #[error("A record over 4 GiB")]
    TooLong,
}

/// What a file holds, as its header says.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum FileKind {
    Chat = 1,
    Desktop = 2,
    Pictures = 3,
}

impl Index {
    /// The record kind of an index, which only a file's first record is.
    const KIND: u8 = 0;
}

impl Record {
    const BODY: u8 = 1;
    const MESSAGE: u8 = 2;
    const STEP: u8 = 3;
    const CUT: u8 = 4;
    const RFB: u8 = 5;
    const PICTURE: u8 = 6;

    /// Whether a tape holds `body`: only the kinds of the log's records
    /// that a chat's turns are made of.
    pub(crate) fn takes_body(body: &Body) -> bool {
        if matches!(
            body,
            Body::Request {
                request: Request::StopShare { .. },
                ..
            }
        ) {
            return false;
        }
        matches!(
            body,
            Body::Request { .. }
                | Body::Chat { .. }
                | Body::Node(_)
                | Body::Head { .. }
                | Body::Ack { .. }
        )
    }

    /// Whether a tape holds `message`: only the kinds of a home's messages
    /// that a chat's turns are made of.
    pub(crate) fn takes_message(message: &ToClient) -> bool {
        matches!(
            message,
            ToClient::Delta { .. } | ToClient::Item { .. } | ToClient::Run(_)
        )
    }

    /// The record's kind in the framing, and the file that holds it.
    fn kind(&self) -> (u8, FileKind) {
        match self {
            Self::Body(_) => (Self::BODY, FileKind::Chat),
            Self::Message(_) => (Self::MESSAGE, FileKind::Chat),
            Self::Step(_) => (Self::STEP, FileKind::Chat),
            Self::Cut(_) => (Self::CUT, FileKind::Chat),
            Self::Rfb(_) => (Self::RFB, FileKind::Desktop),
            Self::Picture(_) => (Self::PICTURE, FileKind::Pictures),
        }
    }

    /// Fails unless the record is one a tape holds in `file`.
    fn check(&self, file: FileKind) -> Result<(), TapeError> {
        let (kind, holder) = self.kind();
        if holder != file {
            return Err(TapeError::Misplaced(kind));
        }
        match self {
            Self::Body(taped) if !Self::takes_body(&taped.body) =>
                Err(TapeError::NotTaped("log record")),
            Self::Message(message) if !Self::takes_message(message) =>
                Err(TapeError::NotTaped("home's message")),
            _ => Ok(()),
        }
    }
}

/// The recorder's writer.
#[cfg(any(test, feature = "tape"))]
pub mod write {
    use std::borrow::Cow;

    use super::*;

    /// Writes a tape file: its header and index, then each record in time.
    pub struct Writer {
        bytes: Vec<u8>,
        file: FileKind,
        /// The last record's time.
        at_ms: u32,
    }

    impl Writer {
        /// A file of `index`'s.
        pub fn new(index: &Index) -> Result<Self, TapeError> {
            let file = index.file();
            let header = [
                &MAGIC[..],
                &MAJOR.to_be_bytes()[..],
                &MINOR.to_be_bytes()[..],
                &[file as u8][..],
            ]
            .concat();
            let mut writer = Self {
                bytes: header,
                file,
                at_ms: 0,
            };
            writer.frame(0, Index::KIND, &index.payload()?)?;
            Ok(writer)
        }

        /// Adds `entry`, unless the file doesn't hold its record, or its
        /// time is earlier than the last.
        pub fn push(&mut self, entry: &Entry) -> Result<(), TapeError> {
            let Entry { at_ms, record } = entry;
            record.check(self.file)?;
            if *at_ms < self.at_ms {
                return Err(TapeError::Backwards(*at_ms));
            }
            self.frame(*at_ms, record.kind().0, &record.payload()?)
        }

        /// The file's bytes.
        pub fn finish(self) -> Vec<u8> {
            self.bytes
        }

        fn frame(
            &mut self,
            at_ms: u32,
            kind: u8,
            payload: &[u8],
        ) -> Result<(), TapeError> {
            let len =
                u32::try_from(payload.len()).map_err(|_| TapeError::TooLong)?;
            self.bytes.extend_from_slice(&at_ms.to_be_bytes());
            self.bytes.push(kind);
            self.bytes.extend_from_slice(&len.to_be_bytes());
            self.bytes.extend_from_slice(payload);
            self.at_ms = at_ms;
            Ok(())
        }
    }

    impl Index {
        fn file(&self) -> FileKind {
            match self {
                Self::Chat(_) => FileKind::Chat,
                Self::Desktop(_) => FileKind::Desktop,
                Self::Pictures(_) => FileKind::Pictures,
            }
        }

        fn payload(&self) -> Result<Vec<u8>, TapeError> {
            match self {
                Self::Chat(index) => json(Self::KIND, index),
                Self::Desktop(index) => json(Self::KIND, index),
                Self::Pictures(index) => json(Self::KIND, index),
            }
        }
    }

    impl Record {
        pub(super) fn payload(&self) -> Result<Cow<'_, [u8]>, TapeError> {
            let kind = self.kind().0;
            let payload = match self {
                Self::Body(taped) => json(kind, taped)?,
                Self::Message(message) => json(kind, message)?,
                Self::Step(step) => json(kind, step)?,
                Self::Cut(cut) => json(kind, cut)?,
                Self::Rfb(bytes) => return Ok(Cow::Borrowed(bytes.as_slice())),
                // The head's length, the head's JSON, then the JPEG.
                Self::Picture(Picture { head, jpeg }) => {
                    let head = json(kind, head)?;
                    let len = u32::try_from(head.len())
                        .map_err(|_| TapeError::TooLong)?
                        .to_be_bytes();
                    [&len[..], &head[..], &jpeg[..]].concat()
                }
            };
            Ok(Cow::Owned(payload))
        }
    }

    /// `value` as the JSON payload of a record of `kind`.
    fn json(kind: u8, value: &impl Serialize) -> Result<Vec<u8>, TapeError> {
        serde_json::to_vec(value).map_err(|e| TapeError::Json {
            kind,
            why: e.to_string(),
        })
    }
}

/// The player's reader.
#[cfg(any(test, feature = "fake"))]
pub mod read {
    use super::*;

    /// Reads a tape file's records after its index, in order. After an
    /// error it reads nothing more.
    pub struct Reader<'a> {
        rest: &'a [u8],
        file: FileKind,
        /// The last record's time.
        at_ms: u32,
    }

    impl<'a> Reader<'a> {
        /// Opens the file of `bytes`: its index, and a reader of the records
        /// after it.
        pub fn open(bytes: &'a [u8]) -> Result<(Index, Self), TapeError> {
            let (magic, rest) = bytes
                .split_at_checked(MAGIC.len())
                .ok_or(TapeError::NotATape)?;
            if magic != MAGIC {
                return Err(TapeError::NotATape);
            }
            let (major, rest) = split_u16(rest).ok_or(TapeError::CutOff)?;
            if major != MAJOR {
                return Err(TapeError::Major(major));
            }
            // A newer minor reads as this one.
            let (_minor, rest) = split_u16(rest).ok_or(TapeError::CutOff)?;
            let (&file, rest) = rest.split_first().ok_or(TapeError::CutOff)?;
            let file = FileKind::from_byte(file).ok_or(TapeError::NotATape)?;

            let mut reader = Self {
                rest,
                file,
                at_ms: 0,
            };
            let (_, kind, payload) =
                reader.frame()?.ok_or(TapeError::CutOff)?;
            if kind != Index::KIND {
                return Err(TapeError::Misplaced(kind));
            }
            Ok((Index::read(file, payload)?, reader))
        }

        /// The next entry, or `None` at the end.
        fn entry(&mut self) -> Result<Option<Entry>, TapeError> {
            while let Some((at_ms, kind, payload)) = self.frame()? {
                if let Some(record) = Record::read(kind, payload, self.file)? {
                    return Ok(Some(Entry { at_ms, record }));
                }
            }
            Ok(None)
        }

        /// The next record's time, kind and payload, or `None` at the end.
        fn frame(&mut self) -> Result<Option<(u32, u8, &'a [u8])>, TapeError> {
            if self.rest.is_empty() {
                return Ok(None);
            }
            let (at_ms, rest) =
                split_u32(self.rest).ok_or(TapeError::CutOff)?;
            let (&kind, rest) = rest.split_first().ok_or(TapeError::CutOff)?;
            let (len, rest) = split_u32(rest).ok_or(TapeError::CutOff)?;
            let len = usize::try_from(len).map_err(|_| TapeError::CutOff)?;
            let (payload, rest) =
                rest.split_at_checked(len).ok_or(TapeError::CutOff)?;
            if at_ms < self.at_ms {
                return Err(TapeError::Backwards(at_ms));
            }
            self.rest = rest;
            self.at_ms = at_ms;
            Ok(Some((at_ms, kind, payload)))
        }
    }

    impl Iterator for Reader<'_> {
        type Item = Result<Entry, TapeError>;

        fn next(&mut self) -> Option<Self::Item> {
            let entry = self.entry();
            if entry.is_err() {
                self.rest = &[];
            }
            entry.transpose()
        }
    }

    impl FileKind {
        fn from_byte(byte: u8) -> Option<Self> {
            match byte {
                1 => Some(Self::Chat),
                2 => Some(Self::Desktop),
                3 => Some(Self::Pictures),
                _ => None,
            }
        }
    }

    impl Index {
        fn read(file: FileKind, payload: &[u8]) -> Result<Self, TapeError> {
            let kind = Self::KIND;
            Ok(match file {
                FileKind::Chat => Self::Chat(parse(kind, payload)?),
                FileKind::Desktop => Self::Desktop(parse(kind, payload)?),
                FileKind::Pictures => Self::Pictures(parse(kind, payload)?),
            })
        }
    }

    impl Record {
        /// The record of `kind` in `payload`, in a file of `file`'s, or
        /// `None` for a kind this reader doesn't know.
        fn read(
            kind: u8,
            payload: &[u8],
            file: FileKind,
        ) -> Result<Option<Self>, TapeError> {
            let record = match kind {
                Self::BODY => Self::Body(parse(kind, payload)?),
                Self::MESSAGE => Self::Message(parse(kind, payload)?),
                Self::STEP => Self::Step(parse(kind, payload)?),
                Self::CUT => Self::Cut(parse(kind, payload)?),
                Self::RFB => Self::Rfb(payload.to_vec()),
                Self::PICTURE => {
                    let (len, rest) =
                        split_u32(payload).ok_or(TapeError::CutOff)?;
                    let len =
                        usize::try_from(len).map_err(|_| TapeError::CutOff)?;
                    let (head, jpeg) =
                        rest.split_at_checked(len).ok_or(TapeError::CutOff)?;
                    let head = parse(kind, head)?;
                    let jpeg = jpeg.to_vec();
                    Self::Picture(Picture { head, jpeg })
                }
                Index::KIND => return Err(TapeError::Misplaced(kind)),
                _ => return Ok(None),
            };
            record.check(file)?;
            Ok(Some(record))
        }
    }

    /// The JSON payload of a record of `kind`.
    fn parse<T: for<'de> Deserialize<'de>>(
        kind: u8,
        payload: &[u8],
    ) -> Result<T, TapeError> {
        serde_json::from_slice(payload).map_err(|e| TapeError::Json {
            kind,
            why: e.to_string(),
        })
    }

    fn split_u16(bytes: &[u8]) -> Option<(u16, &[u8])> {
        let (head, rest) = bytes.split_first_chunk()?;
        Some((u16::from_be_bytes(*head), rest))
    }

    fn split_u32(bytes: &[u8]) -> Option<(u32, &[u8])> {
        let (head, rest) = bytes.split_first_chunk()?;
        Some((u32::from_be_bytes(*head), rest))
    }
}

#[cfg(test)]
mod test {
    #![allow(
        clippy::arithmetic_side_effects,
        clippy::indexing_slicing,
        clippy::unwrap_used
    )]

    use lexe_bot_core::{
        ids::{ChatId, NodeId, WriterId},
        log::Outcome,
        session::{BrowserControlState, DeltaField, Run, RunState},
    };
    use lexe_byte_array::ByteArray;

    use super::{read::Reader, write::Writer, *};

    fn chat() -> ChatId {
        ChatId::from_array([1; 16])
    }

    fn chat_index() -> Index {
        Index::Chat(ChatIndex {
            slug: "weather".to_owned(),
            title: "Rain in Seattle".to_owned(),
            recorded_ms: 90_000,
            played_ms: 60_000,
            desktop: DesktopFormat {
                pixel_format: [
                    32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0,
                ],
                encodings: vec![7, 1, 0, -30, -223, -224],
            },
            steps: vec![StepParts {
                desktop: vec!["c1s1-0a1b.tape".to_owned()],
                pictures: None,
            }],
        })
    }

    fn ack() -> Record {
        let re = RecordRef {
            writer: WriterId::from_array([2; 16]),
            n: 4,
        };
        Record::Body(TapedBody {
            role: Role::Home,
            id: RecordRef { n: 9, ..re },
            body: Body::Ack {
                re,
                outcome: Outcome::Done,
                cut: false,
            },
        })
    }

    fn delta(text: &str) -> Record {
        Record::Message(ToClient::Delta {
            chat: chat(),
            item: NodeId::from_array([3; 16]),
            field: DeltaField::Text,
            text: text.to_owned(),
        })
    }

    fn run(state: RunState) -> Record {
        Record::Message(ToClient::Run(Run {
            chat: chat(),
            state,
            error: None,
        }))
    }

    fn picture() -> Record {
        Record::Picture(Picture {
            head: PictureHead {
                seq: 5,
                width: 1280,
                height: 800,
                view: BrowserViewState {
                    host: Some("weather.gov".to_owned()),
                    title: "Seattle, WA".to_owned(),
                    control: BrowserControlState::None,
                    waiting: false,
                },
            },
            jpeg: vec![0xff, 0xd8, 0xff, 0xd9],
        })
    }

    fn entry(at_ms: u32, record: Record) -> Entry {
        Entry { at_ms, record }
    }

    /// `index`'s file holding `entries`.
    fn write(index: &Index, entries: &[Entry]) -> Vec<u8> {
        let mut writer = Writer::new(index).unwrap();
        for entry in entries {
            writer.push(entry).unwrap();
        }
        writer.finish()
    }

    /// The index and entries of the file of `bytes`.
    fn read(bytes: &[u8]) -> Result<(Index, Vec<Entry>), TapeError> {
        let (index, reader) = Reader::open(bytes)?;
        Ok((index, reader.collect::<Result<Vec<_>, _>>()?))
    }

    /// A record's frame, made by hand to pass the writer's checks.
    fn frame(at_ms: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
        let len = payload.len() as u32;
        [
            &at_ms.to_be_bytes()[..],
            &[kind][..],
            &len.to_be_bytes()[..],
            payload,
        ]
        .concat()
    }

    #[test]
    fn reads_back_what_it_wrote() {
        let cut = Cut {
            recorded_ms: 30_000,
            played_ms: 2_000,
        };
        let entries = vec![
            entry(0, Record::Step(Step { index: 1 })),
            entry(10, run(RunState::Thinking)),
            entry(250, delta("It will ")),
            entry(250, delta("rain.")),
            entry(900, Record::Cut(cut)),
            entry(2_900, ack()),
        ];
        let bytes = write(&chat_index(), &entries);
        assert_eq!(read(&bytes).unwrap(), (chat_index(), entries));

        let index = Index::Desktop(DesktopIndex {
            connection: 1,
            step: 1,
        });
        let entries = vec![
            entry(5, Record::Rfb(b"RFB 003.008\n".to_vec())),
            entry(40, Record::Rfb(vec![0; 70_000])),
        ];
        let bytes = write(&index, &entries);
        assert_eq!(read(&bytes).unwrap(), (index, entries));

        let index = Index::Pictures(PicturesIndex { step: 1 });
        let entries = vec![entry(300, picture())];
        let bytes = write(&index, &entries);
        assert_eq!(read(&bytes).unwrap(), (index, entries));
    }

    #[test]
    fn passes_over_a_kind_it_doesnt_know() {
        let idle = run(RunState::Idle);
        let mut bytes = write(&chat_index(), &[entry(10, delta("Hi"))]);
        bytes.extend(frame(20, 99, b"from a newer minor"));
        bytes.extend(frame(30, Record::MESSAGE, &idle.payload().unwrap()));

        let (_, entries) = read(&bytes).unwrap();
        assert_eq!(entries, [entry(10, delta("Hi")), entry(30, idle)]);
    }

    #[test]
    fn refuses_another_major_and_reads_a_newer_minor() {
        let bytes = write(&chat_index(), &[entry(10, delta("Hi"))]);

        let mut major = bytes.clone();
        major[4..6].copy_from_slice(&2u16.to_be_bytes());
        assert_eq!(read(&major).unwrap_err(), TapeError::Major(2));

        let mut minor = bytes.clone();
        minor[6..8].copy_from_slice(&7u16.to_be_bytes());
        assert_eq!(read(&minor).unwrap(), read(&bytes).unwrap());

        assert_eq!(read(b"RFB 003.008\n").unwrap_err(), TapeError::NotATape);
    }

    #[test]
    fn errs_on_a_file_cut_off() {
        let bytes = write(&chat_index(), &[entry(10, delta("Hi"))]);
        // Cut off where the index ends, the file is whole but empty.
        let index_end = write(&chat_index(), &[]).len();
        for len in (MAGIC.len()..bytes.len()).filter(|len| *len != index_end) {
            let cut_off = read(&bytes[..len]).unwrap_err();
            assert_eq!(cut_off, TapeError::CutOff, "{len}");
        }
    }

    #[test]
    fn refuses_time_that_goes_back() {
        let mut writer = Writer::new(&chat_index()).unwrap();
        writer.push(&entry(20, run(RunState::Thinking))).unwrap();
        let back = writer.push(&entry(10, delta("Late")));
        assert_eq!(back.unwrap_err(), TapeError::Backwards(10));

        // A reader refuses it too, in a file the writer didn't make.
        let mut bytes = writer.finish();
        let idle = run(RunState::Idle);
        bytes.extend(frame(10, Record::MESSAGE, &idle.payload().unwrap()));
        assert_eq!(read(&bytes).unwrap_err(), TapeError::Backwards(10));
    }

    #[test]
    fn holds_only_a_chats_turns() {
        let marked_read = Record::Body(TapedBody {
            role: Role::Device,
            id: RecordRef {
                writer: WriterId::from_array([5; 16]),
                n: 1,
            },
            body: Body::Read {
                chat: chat(),
                seen: 3,
            },
        });
        let pairing = Record::Message(ToClient::PairRequired);
        let mut writer = Writer::new(&chat_index()).unwrap();
        for record in [&marked_read, &pairing] {
            let refused = writer.push(&entry(10, record.clone()));
            assert!(matches!(refused, Err(TapeError::NotTaped(_))));
        }
        let rfb = writer.push(&entry(10, Record::Rfb(vec![0])));
        assert_eq!(rfb.unwrap_err(), TapeError::Misplaced(Record::RFB));

        // A reader refuses them too, in a file the writer didn't make.
        let mut bytes = writer.finish();
        let payload = marked_read.payload().unwrap();
        bytes.extend(frame(20, Record::BODY, &payload));
        assert!(matches!(read(&bytes), Err(TapeError::NotTaped(_))));
    }
}
