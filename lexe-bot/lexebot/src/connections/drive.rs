//! A drive, as the agent's cloud file tools see one at any provider: its
//! files and folders, each by the provider's own id.

use async_trait::async_trait;
use jiff::Timestamp;

use super::{ApiError, Wrote};

/// The most items a page holds, as the tools ask every provider.
pub const PAGE: usize = 25;

/// A connection's drive, at its provider. What it answers is the
/// provider's, which the tools bound and clean before the model sees it. A
/// write's error means nothing happened; else [`Wrote`] says what did.
#[async_trait]
pub trait Drive: Send + Sync {
    /// The files and folders whose name or content matches `query`, as the
    /// provider's own search finds them: the first page, or the one that
    /// `page`, a [`Page::next`], names.
    async fn search(
        &self,
        query: &str,
        page: Option<&str>,
    ) -> Result<Page, ApiError>;

    /// What `folder` holds, the drive's top folder if `None`: the first
    /// page, or the one that `page` names.
    async fn list(
        &self,
        folder: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page, ApiError>;

    /// The file or folder `id`.
    async fn item(&self, id: &str) -> Result<Item, ApiError>;

    /// `item`'s content for `purpose`, of at most `max` bytes: a file's
    /// own, or a document's export. One that the provider says is larger
    /// is refused before it is fetched.
    async fn fetch(
        &self,
        item: &Item,
        purpose: Purpose,
        max: u64,
    ) -> Result<Fetched, FetchError>;

    /// Adds a file `name` holding `data` to `folder`, the top folder if
    /// `None`. It never replaces a file: a name already there is refused,
    /// unless [`Drive::same_names`].
    async fn upload(
        &self,
        folder: Option<&str>,
        name: &str,
        data: &[u8],
    ) -> Result<Wrote<Item>, ApiError>;

    /// Has the provider make a document of its own, named `name`, in
    /// `folder`, from `data`, the content of a file named `file`, whose
    /// extension says its format. As with an upload, it never replaces one.
    /// Refused where the provider keeps no documents of its own, or makes
    /// none from that format.
    async fn convert(
        &self,
        folder: Option<&str>,
        name: &str,
        file: &str,
        data: &[u8],
    ) -> Result<Wrote<Item>, ApiError> {
        let _ = (folder, name, file, data);
        Err(ApiError::Refused(
            "Only Google Drive turns a file into a document of its own, so \
             nothing was uploaded: leave out `convert` to add the file as it \
             is"
            .to_owned(),
        ))
    }

    /// Whether a folder may hold two files of one name, so that an upload
    /// of a name already there adds a second.
    fn same_names(&self) -> bool {
        false
    }

    /// Whether an upload goes to lexe.bot's own folder alone, so that one
    /// to another `folder` is refused.
    fn app_folder_only(&self) -> bool {
        false
    }
}

/// A page of a search's or a folder's items.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Page {
    pub items: Vec<Item>,
    /// What names the next page, if there is one.
    pub next: Option<String>,
}

/// A file or a folder, as its provider describes it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// In bytes. `None` for a folder, and for a document, which has no
    /// bytes of its own.
    pub size: Option<u64>,
    pub modified: Option<Timestamp>,
    /// Where it is: its folder's path, or, at a provider without paths,
    /// its folder's id.
    pub place: Option<String>,
}

/// What an item is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Kind {
    Folder,
    /// A file of its own bytes, of `media_type` if the provider says.
    File {
        media_type: Option<String>,
    },
    /// A document the provider keeps in a form of its own, which only its
    /// exports fetch.
    Document(Document),
}

/// A document's kind, which decides its exports.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Document {
    Text,
    Spreadsheet,
    Presentation,
    Drawing,
    /// One that has no export as a file, such as a form.
    Other,
}

/// What an item's content is fetched for.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Purpose {
    /// To read as text, which a document's text export gives.
    Read,
    /// To save as a file, which a document's export in an office format
    /// gives.
    Save,
}

/// An item's content.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fetched {
    pub data: Vec<u8>,
    /// The format a document was exported as, by its file extension, such
    /// as `docx`.
    pub export: Option<&'static str>,
}

/// Why an item's content wasn't fetched.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FetchError {
    Api(ApiError),
    /// It is larger than the most asked for: `size` bytes, as the provider
    /// said before the fetch, or `None` for an export cut off at the most.
    TooLarge {
        size: Option<u64>,
    },
    /// The provider gives no content of it for the purpose: a folder, or a
    /// document without such an export.
    Unfetchable,
}

impl From<ApiError> for FetchError {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl Document {
    /// What the model calls it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Text => "document",
            Self::Spreadsheet => "spreadsheet",
            Self::Presentation => "presentation",
            Self::Drawing => "drawing",
            Self::Other => "document of another kind",
        }
    }
}
