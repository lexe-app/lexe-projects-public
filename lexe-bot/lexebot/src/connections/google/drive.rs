//! Google Drive as a [`Drive`], over Drive's v3 API. The endpoints it
//! calls, with their reference pages:
//!
//! - `GET /drive/v3/files`, a search or a folder's list, its `q` as <https://developers.google.com/workspace/drive/api/guides/search-files>
//!   says: <https://developers.google.com/workspace/drive/api/reference/rest/v3/files/list>
//! - `GET /drive/v3/files/{id}`, an item, and with `alt=media` a file's
//!   content: <https://developers.google.com/workspace/drive/api/reference/rest/v3/files/get>
//! - `GET /drive/v3/files/{id}/export`, a document's content in a format of <https://developers.google.com/workspace/drive/api/guides/ref-export-formats>,
//!   of at most 10 MB: <https://developers.google.com/workspace/drive/api/reference/rest/v3/files/export>
//! - `POST /upload/drive/v3/files` with `uploadType=resumable`, a new
//!   file's metadata, which answers a session's URL, then one `PUT` of all
//!   its bytes there: <https://developers.google.com/workspace/drive/api/guides/manage-uploads>.
//!   Metadata whose `mimeType` is a Google document's has Drive make one
//!   from the bytes, as the same page says under "Import to Google Docs
//!   types".
//!
//! A search and a list cover what the account owns, what is shared with
//! it, and what it reaches in shared drives (`includeItemsFromAllDrives`
//! and `supportsAllDrives`), but nothing in the trash. The `files` grant's
//! scopes read every file and write only those lexe.bot made.

use std::sync::Arc;

use async_trait::async_trait;
use jiff::Timestamp;
use lexe_bot_core::log::{Connection, Grant};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::GoogleApis;
use crate::connections::{
    ApiError, ConnectionSource, Wrote,
    api::Api,
    drive::{
        Document, Drive, FetchError, Fetched, Item, Kind, PAGE, Page, Purpose,
    },
};

/// A connection's Google Drive.
pub struct GoogleDrive {
    api: Api<GoogleApis>,
}

/// A page of a list.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileList {
    #[serde(default)]
    files: Vec<File>,
    next_page_token: Option<String>,
}

/// A file or a folder, of the fields [`GoogleDrive::FIELDS`] asks for.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    mime_type: String,
    /// Bytes, as a decimal string; none for a folder or a document.
    size: Option<String>,
    modified_time: Option<String>,
    #[serde(default)]
    parents: Vec<String>,
}

impl GoogleDrive {
    /// A file's fields, as each call asks for them.
    const FIELDS: &str = "id,name,mimeType,size,modifiedTime,parents";
    /// Google's own documents' media types begin so.
    const NATIVE: &str = "application/vnd.google-apps.";
    /// The parameters that bring shared drives' items in.
    const ALL_DRIVES: [(&str, &str); 2] = [
        ("includeItemsFromAllDrives", "true"),
        ("supportsAllDrives", "true"),
    ];

    /// `connection`'s Google Drive.
    pub fn new(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        http: reqwest::Client,
    ) -> Result<Self, ApiError> {
        let api = Api::new(source, connection, Grant::Files, http)?;
        Ok(Self { api })
    }

    /// The page of the files that `q` finds, the one `page` names if any.
    async fn files(
        &self,
        q: &str,
        order: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page, ApiError> {
        let fields = format!("nextPageToken,files({})", Self::FIELDS);
        let size = PAGE.to_string();
        let mut query = vec![
            ("q", q),
            ("fields", fields.as_str()),
            ("pageSize", size.as_str()),
        ];
        query.extend(Self::ALL_DRIVES);
        query.extend(order.map(|order| ("orderBy", order)));
        query.extend(page.map(|page| ("pageToken", page)));
        let list = self
            .api
            .get::<FileList>(&["drive", "v3", "files"], &query)
            .await?;
        Ok(Page {
            items: list.files.into_iter().map(helpers::item).collect(),
            next: list.next_page_token,
        })
    }

    /// The content at `path` with `query`, of at most `max` bytes.
    async fn content(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
        max: u64,
    ) -> Result<Vec<u8>, FetchError> {
        let max = usize::try_from(max).unwrap_or(usize::MAX);
        let get = Method::GET;
        let data = self.api.content_up_to(get, path, query, &[], max).await?;
        data.ok_or(FetchError::TooLarge { size: None })
    }

    /// Adds `data`, a file of `media_type`, to `folder`, the top folder if
    /// `None`, as `metadata` describes what it becomes.
    async fn create(
        &self,
        folder: Option<&str>,
        mut metadata: Value,
        media_type: &str,
        data: &[u8],
    ) -> Result<Wrote<Item>, ApiError> {
        if let Some(folder) = folder {
            metadata["parents"] = json!([folder]);
        }
        let query = [
            ("uploadType", "resumable"),
            ("fields", Self::FIELDS),
            Self::ALL_DRIVES[1],
        ];
        let length = data.len().to_string();
        let headers = [
            ("X-Upload-Content-Length", length.as_str()),
            ("X-Upload-Content-Type", media_type),
        ];
        let path = ["upload", "drive", "v3", "files"];
        let session = self.api.session(&path, &query, &headers, &metadata);
        let session = session.await.map_err(|e| match (e, folder) {
            // The `files` grant writes only where lexe.bot made the file.
            (ApiError::Refused(why), Some(_)) => ApiError::Refused(format!(
                "Google Drive refused to add the file to that folder \
                 ({why}). lexe.bot may add files only to folders it made \
                 itself: leave out `folder` to add it at the top of the \
                 drive"
            )),
            (e, _) => e,
        })?;
        let wrote = self.api.finish::<File>(session, (media_type, data));
        Ok(wrote.await?.map(helpers::item))
    }
}

#[async_trait]
impl Drive for GoogleDrive {
    /// Matches the name, and the content and description as Drive indexes
    /// them, by relevance: Drive sorts no search of the content otherwise.
    async fn search(
        &self,
        query: &str,
        page: Option<&str>,
    ) -> Result<Page, ApiError> {
        let text = helpers::quoted(query);
        let q = format!(
            "(name contains {text} or fullText contains {text}) and trashed \
             = false"
        );
        self.files(&q, None, page).await
    }

    async fn list(
        &self,
        folder: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page, ApiError> {
        let folder = helpers::quoted(folder.unwrap_or("root"));
        let q = format!("{folder} in parents and trashed = false");
        self.files(&q, Some("folder,name"), page).await
    }

    async fn item(&self, id: &str) -> Result<Item, ApiError> {
        // Drive's ids are of letters, digits, `-` and `_`, so any other is
        // no file's, and goes into no path.
        let drive_id = |b: u8| b.is_ascii_alphanumeric() || b"-_".contains(&b);
        if id.is_empty() || !id.bytes().all(drive_id) {
            let why = "Google Drive has no file of that id";
            return Err(ApiError::Refused(why.to_owned()));
        }
        let mut query = vec![("fields", Self::FIELDS)];
        query.push(Self::ALL_DRIVES[1]);
        let file = self.api.get(&["drive", "v3", "files", id], &query).await?;
        Ok(helpers::item(file))
    }

    async fn fetch(
        &self,
        item: &Item,
        purpose: Purpose,
        max: u64,
    ) -> Result<Fetched, FetchError> {
        let id = item.id.as_str();
        match &item.kind {
            Kind::Folder => Err(FetchError::Unfetchable),
            Kind::File { .. } => {
                if let Some(size) = item.size.filter(|size| *size > max) {
                    return Err(FetchError::TooLarge { size: Some(size) });
                }
                let query = [("alt", "media"), Self::ALL_DRIVES[1]];
                let path = ["drive", "v3", "files", id];
                let data = self.content(&path, &query, max).await?;
                Ok(Fetched { data, export: None })
            }
            Kind::Document(document) => {
                let (media_type, extension) =
                    helpers::export(*document, purpose)
                        .ok_or(FetchError::Unfetchable)?;
                let query = [("mimeType", media_type)];
                let path = ["drive", "v3", "files", id, "export"];
                let data = self.content(&path, &query, max).await?;
                let export = Some(extension);
                Ok(Fetched { data, export })
            }
        }
    }

    async fn upload(
        &self,
        folder: Option<&str>,
        name: &str,
        data: &[u8],
    ) -> Result<Wrote<Item>, ApiError> {
        let metadata = json!({ "name": name });
        let media_type = "application/octet-stream";
        self.create(folder, metadata, media_type, data).await
    }

    async fn convert(
        &self,
        folder: Option<&str>,
        name: &str,
        file: &str,
        data: &[u8],
    ) -> Result<Wrote<Item>, ApiError> {
        let (kind, media_type) = helpers::import(file).ok_or_else(|| {
            ApiError::Refused(
                "Google Drive makes a Doc from a docx, odt, rtf, html, md or \
                 txt file, a Sheet from an xlsx, ods, csv or tsv file, and \
                 Slides from a pptx or odp file, by its extension, so \
                 nothing was uploaded"
                    .to_owned(),
            )
        })?;
        let mime_type = format!("{}{kind}", Self::NATIVE);
        let metadata = json!({ "name": name, "mimeType": mime_type });
        self.create(folder, metadata, media_type, data).await
    }

    /// Drive keeps files by id, so a folder may hold two of one name.
    fn same_names(&self) -> bool {
        true
    }
}

mod helpers {
    use super::*;

    /// `file`, as the tools see it.
    pub(super) fn item(file: File) -> Item {
        let kind = match file.mime_type.strip_prefix(GoogleDrive::NATIVE) {
            Some("folder") => Kind::Folder,
            Some("document") => Kind::Document(Document::Text),
            Some("spreadsheet") => Kind::Document(Document::Spreadsheet),
            Some("presentation") => Kind::Document(Document::Presentation),
            Some("drawing") => Kind::Document(Document::Drawing),
            Some(_) => Kind::Document(Document::Other),
            None => Kind::File {
                media_type: Some(file.mime_type).filter(|t| !t.is_empty()),
            },
        };
        let size = match kind {
            Kind::File { .. } => file.size.and_then(|size| size.parse().ok()),
            _ => None,
        };
        let modified = file.modified_time.as_deref();
        Item {
            id: file.id,
            name: file.name,
            kind,
            size,
            modified: modified.and_then(|at| at.parse::<Timestamp>().ok()),
            place: file.parents.into_iter().next(),
        }
    }

    /// The media type and extension of `document`'s export for `purpose`,
    /// if Drive has one: text to read, and an office format to save.
    pub(super) fn export(
        document: Document,
        purpose: Purpose,
    ) -> Option<(&'static str, &'static str)> {
        Some(match (document, purpose) {
            (Document::Text, Purpose::Read) => ("text/markdown", "md"),
            // A sheet's first tab alone: Drive exports no other as CSV.
            (Document::Spreadsheet, Purpose::Read) => ("text/csv", "csv"),
            (Document::Presentation, Purpose::Read) => ("text/plain", "txt"),
            (Document::Text, Purpose::Save) => (
                "application/vnd.openxmlformats-officedocument.\
                 wordprocessingml.document",
                "docx",
            ),
            (Document::Spreadsheet, Purpose::Save) => (
                "application/vnd.openxmlformats-officedocument.spreadsheetml.\
                 sheet",
                "xlsx",
            ),
            (Document::Presentation, Purpose::Save) => (
                "application/vnd.openxmlformats-officedocument.\
                 presentationml.presentation",
                "pptx",
            ),
            (Document::Drawing, Purpose::Save) => ("application/pdf", "pdf"),
            (Document::Drawing | Document::Other, _) => return None,
        })
    }

    /// The kind of Google document that Drive makes from `file`, by its
    /// extension, and the file's media type.
    pub(super) fn import(file: &str) -> Option<(&'static str, &'static str)> {
        let (_, extension) = file.rsplit_once('.')?;
        Some(match extension.to_ascii_lowercase().as_str() {
            "docx" => (
                "document",
                "application/vnd.openxmlformats-officedocument.\
                 wordprocessingml.document",
            ),
            "odt" => ("document", "application/vnd.oasis.opendocument.text"),
            "rtf" => ("document", "application/rtf"),
            "html" | "htm" => ("document", "text/html"),
            "md" | "markdown" => ("document", "text/markdown"),
            "txt" => ("document", "text/plain"),
            "xlsx" => (
                "spreadsheet",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.\
                 sheet",
            ),
            "ods" => (
                "spreadsheet",
                "application/vnd.oasis.opendocument.spreadsheet",
            ),
            "csv" => ("spreadsheet", "text/csv"),
            "tsv" => ("spreadsheet", "text/tab-separated-values"),
            "pptx" => (
                "presentation",
                "application/vnd.openxmlformats-officedocument.\
                 presentationml.presentation",
            ),
            "odp" => (
                "presentation",
                "application/vnd.oasis.opendocument.presentation",
            ),
            _ => return None,
        })
    }

    /// `text` as a quoted string of Drive's `q`, in which a quote and a
    /// backslash are escaped, so that none of it is an operator.
    pub(super) fn quoted(text: &str) -> String {
        let escaped = text.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{escaped}'")
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::{ConnectionId, HomeId},
        log::{ConnectionProvider, ConnectionState},
    };
    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::{
        connections::google::Google,
        test_utils::{
            connections::FakeConnections,
            google::{FakeGoogle, GoogleAccount},
        },
    };

    const FOLDER: &str = "application/vnd.google-apps.folder";
    const DOC: &str = "application/vnd.google-apps.document";
    const DRAWING: &str = "application/vnd.google-apps.drawing";

    /// Ada's Drive, at a fake Google, her connection granting files.
    async fn ada() -> (FakeGoogle, GoogleAccount, GoogleDrive) {
        let google = FakeGoogle::start().await;
        let ada = GoogleAccount::new("100", "ada@example.com");
        google.grant(&ada, Google::FILES);
        let api = format!("{}/google", google.url);
        let connections = Arc::new(FakeConnections::new(&api));
        let connection = Connection {
            id: ConnectionId::from_array([1; 16]),
            home: HomeId::from_array([1; 16]),
            provider: ConnectionProvider::Google,
            address: ada.address.clone(),
            grants: vec![Grant::Files],
            state: ConnectionState::Connected,
        };
        connections.add(connection.clone(), Ok(google.access_token(&ada)));
        let http = reqwest::Client::new();
        let drive = GoogleDrive::new(connections, connection, http).unwrap();
        (google, ada, drive)
    }

    fn names(page: &Page) -> Vec<&str> {
        page.items.iter().map(|item| item.name.as_str()).collect()
    }

    /// A search finds by name and by content, a page at a time, and a
    /// folder lists what it holds.
    #[tokio::test]
    async fn a_search_and_a_list_go_by_pages() {
        let (google, ada, drive) = ada().await;
        let taxes = google.add_drive_file(&ada, "root", "Taxes", FOLDER, b"");
        let lunch = b"Lunch, 12 EUR";
        google.add_drive_file(&ada, &taxes, "Receipt.txt", "text/plain", lunch);
        for n in 0..PAGE + 2 {
            let name = format!("Invoice {n}.pdf");
            google.add_drive_file(&ada, "root", &name, "application/pdf", b"");
        }

        let found = drive.search("LUNCH", None).await.unwrap();
        assert_eq!(names(&found), ["Receipt.txt"]);
        let receipt = &found.items[0];
        assert_eq!(receipt.size, Some(13));
        assert_eq!(receipt.place.as_deref(), Some(taxes.as_str()));
        let media_type = Some("text/plain".to_owned());
        assert_eq!(receipt.kind, Kind::File { media_type });

        let first = drive.search("invoice", None).await.unwrap();
        assert_eq!(first.items.len(), PAGE);
        let second = drive.search("invoice", first.next.as_deref()).await;
        let second = second.unwrap();
        assert_eq!(second.items.len(), 2);
        assert_eq!(second.next, None);

        let top = drive.list(None, None).await.unwrap();
        assert_eq!(top.items.len(), PAGE);
        assert!(top.next.is_some());
        let folder = drive.list(Some(&taxes), None).await.unwrap();
        assert_eq!(names(&folder), ["Receipt.txt"]);
    }

    /// A file is fetched whole, and one that Drive says is larger than
    /// asked is refused before it is fetched. A document is exported, as
    /// text to read and as an office file to save, and cut off at the most
    /// asked for; a drawing has no text. An id that is no Drive's is
    /// refused unsent.
    #[tokio::test]
    async fn content_is_fetched_within_its_bound() {
        let (google, ada, drive) = ada().await;
        let milk = b"Remember the milk";
        let file =
            google.add_drive_file(&ada, "root", "a.txt", "text/plain", milk);
        let plan = b"# Plan\n\nShip it";
        let doc = google.add_drive_file(&ada, "root", "Plan", DOC, plan);
        let sketch =
            google.add_drive_file(&ada, "root", "Sketch", DRAWING, b"");

        let item = drive.item(&file).await.unwrap();
        let fetched = drive.fetch(&item, Purpose::Read, 100).await.unwrap();
        let whole = Fetched {
            data: milk.to_vec(),
            export: None,
        };
        assert_eq!(fetched, whole);
        let calls = google.calls().len();
        let refused = drive.fetch(&item, Purpose::Save, 5).await;
        let too_large = FetchError::TooLarge { size: Some(17) };
        assert_eq!(refused.unwrap_err(), too_large);
        assert_eq!(google.calls().len(), calls);

        let item = drive.item(&doc).await.unwrap();
        assert_eq!(item.kind, Kind::Document(Document::Text));
        assert_eq!(item.size, None);
        let read = drive.fetch(&item, Purpose::Read, 100).await.unwrap();
        assert_eq!(
            (read.data.as_slice(), read.export),
            (&plan[..], Some("md"))
        );
        let saved = drive.fetch(&item, Purpose::Save, 100).await.unwrap();
        assert_eq!(saved.export, Some("docx"));
        let cut = drive.fetch(&item, Purpose::Read, 4).await.unwrap_err();
        assert_eq!(cut, FetchError::TooLarge { size: None });

        let item = drive.item(&sketch).await.unwrap();
        let error = drive.fetch(&item, Purpose::Read, 100).await.unwrap_err();
        assert_eq!(error, FetchError::Unfetchable);

        let calls = google.calls().len();
        for id in ["", "..", "a/b", "a b"] {
            let error = drive.item(id).await.unwrap_err();
            assert!(matches!(error, ApiError::Refused(_)), "{error:?}");
        }
        assert_eq!(google.calls().len(), calls);
    }

    /// An upload adds a new file of its bytes, and a second of one name
    /// adds another beside it, as Drive keeps files by id.
    #[tokio::test]
    async fn an_upload_adds_a_file() {
        let (google, ada, drive) = ada().await;
        let out = google.add_drive_file(&ada, "root", "Out", FOLDER, b"");
        let data = b"a,b\r\n--1,2\r\n";
        for _ in 0..2 {
            let wrote = drive.upload(Some(&out), "t.csv", data).await.unwrap();
            let Wrote::Done(item) = wrote else {
                panic!("Not done: {wrote:?}")
            };
            assert_eq!(item.name, "t.csv");
            assert_eq!(item.place.as_deref(), Some(out.as_str()));
        }
        let files = google.drive_files(&ada);
        let added = files.iter().filter(|file| file.name == "t.csv");
        let added = added.collect::<Vec<_>>();
        assert_eq!(added.len(), 2);
        assert!(added.iter().all(|file| file.data == data));
        assert!(added.iter().all(|file| file.parent == out));
        assert!(drive.same_names());
    }

    /// A file is made into the Google document its extension calls for, and
    /// one of any other format is refused before any call.
    #[tokio::test]
    async fn a_conversion_makes_a_document() {
        let (google, ada, drive) = ada().await;
        let cases = [
            ("plan.md", Document::Text),
            ("Plan.DOCX", Document::Text),
            ("costs.csv", Document::Spreadsheet),
            ("talk.pptx", Document::Presentation),
        ];
        for (file, document) in cases {
            let wrote = drive.convert(None, "Trip", file, b"hi").await;
            let Wrote::Done(item) = wrote.unwrap() else {
                panic!("Not done: {file}")
            };
            assert_eq!(item.name, "Trip");
            assert_eq!(item.kind, Kind::Document(document), "{file}");
        }
        assert_eq!(google.drive_files(&ada).len(), cases.len());

        let calls = google.calls().len();
        for file in ["photo.jpg", "notes", "docx"] {
            let e = drive.convert(None, "Trip", file, b"hi").await.unwrap_err();
            assert!(e.to_string().contains("by its extension"), "{e}");
        }
        assert_eq!(google.calls().len(), calls);
    }

    /// An upload's session URL must be Drive's own upload URL or under it,
    /// as it carries its own authority: elsewhere, nothing is sent there.
    /// A folder the grant may not write to is refused in plain words.
    #[tokio::test]
    async fn an_upload_goes_only_to_drives_own_session() {
        let (google, ada, drive) = ada().await;
        let elsewhere = [
            "https://evil.example/upload/drive/v3/files?upload_id=1",
            "http://user@127.0.0.1:1/google/upload/drive/v3/files",
        ];
        for location in elsewhere {
            google.answer_upload_at(location);
            let e = drive.upload(None, "t.txt", b"hi").await.unwrap_err();
            assert!(e.to_string().contains("nothing was sent"), "{e}");
        }
        let puts = google.calls().into_iter().filter(|c| c.starts_with("PUT"));
        assert_eq!(puts.count(), 0);
        assert!(google.drive_files(&ada).is_empty());

        let theirs = google.add_drive_file(&ada, "root", "Theirs", FOLDER, b"");
        google.refuse_uploads_into(&theirs);
        let e = drive
            .upload(Some(&theirs), "t.txt", b"hi")
            .await
            .unwrap_err();
        let e = e.to_string();
        assert!(e.contains("refused to add the file to that folder"), "{e}");
        assert!(e.contains("leave out `folder`"), "{e}");
    }
}
