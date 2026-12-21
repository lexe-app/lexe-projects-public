//! What changed: [`Client::subscribe`](crate::client::Client::subscribe)
//! streams [`Update`]s. Each holds the whole new value of what it names, so a
//! UI applies one by replacing its copy. Only [`Update::Blocks`] is partial,
//! leaving out the blocks that didn't change.
//!
//! A new subscriber first gets an update of each view, which together give
//! the state as it is. `composer`, `unsent`, `password_changed` and `error`
//! are events, each sent once.

use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::view::{
    AttachmentView, Block, BotsView, ChatSummary, ChatView, CreditHistoryView,
    CreditsView, ErrorView, HomeView, ModelView, RoutineView, SearchView,
    SessionView, SettingsView,
};

/// A change to a view model, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // Few, and short-lived
pub enum Update {
    Session {
        session: SessionView,
    },
    /// Every chat, newest first.
    Chats {
        chats: Vec<ChatSummary>,
    },
    /// The open chat, or none.
    Chat {
        chat: Option<ChatView>,
    },
    /// The open chat's blocks: always after a `chat` update that opens
    /// another chat, and whenever any change.
    Blocks {
        /// The open chat's id.
        chat: String,
        /// Every block's key, in order, if the keys changed. A block whose
        /// key is missing is removed.
        keys: Option<Vec<String>>,
        /// The blocks that are new or changed, whole.
        blocks: Vec<Block>,
    },
    /// Every home, retired ones left out.
    Homes {
        homes: Vec<HomeView>,
    },
    /// None until the account is read.
    Credits {
        credits: Option<CreditsView>,
    },
    /// Null until `open_credits`.
    CreditHistory {
        history: Option<CreditHistoryView>,
    },
    /// The models a user may choose; none until they are read.
    Models {
        models: Vec<ModelView>,
    },
    /// None until the account is unlocked.
    Settings {
        settings: Option<SettingsView>,
    },
    /// Every routine not deleted.
    Routines {
        routines: Vec<RoutineView>,
    },
    /// What a UI offers for bots' ghosts; none until the account is
    /// unlocked, and in a client that shows no bots
    /// ([`Config::bots`](crate::config::Config::bots)).
    Bots {
        bots: Option<BotsView>,
    },
    /// The search of the chats: `off` until a `search` asks for one.
    Search {
        search: SearchView,
    },
    /// Sets the composer's text and files, as a rewind does.
    Composer {
        /// The chat whose composer it is.
        chat: String,
        text: String,
        attachments: Vec<AttachmentView>,
    },
    /// The text and files of a send the client refused, for the composer
    /// it came from, which takes them only while empty.
    Unsent {
        /// The chat it was sent to; none for a new chat.
        chat: Option<String>,
        text: String,
        attachments: Vec<AttachmentView>,
    },
    /// How a `change_password` ended: `None` if it changed.
    PasswordChanged {
        error: Option<ErrorView>,
    },
    /// Something failed that no view shows, for a moment's notice.
    Error {
        error: ErrorView,
    },
}
