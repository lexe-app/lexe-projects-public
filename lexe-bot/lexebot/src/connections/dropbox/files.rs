//! A connection's Dropbox as a [`Drive`], by Dropbox's files API
//! (<https://www.dropbox.com/developers/documentation/http/documentation>).
//! Its calls are POSTs: those of metadata carry JSON to the API's host,
//! and those of a file's content go to the content host, with their
//! argument as JSON in the `Dropbox-API-Arg` header.
//!
//! An item is named by its id (`id:...`), which every call but an upload
//! takes where a path would go. An upload takes a path, which it makes of
//! its folder's, as the folder's metadata gives it, and the new name.

use std::{fmt::Write, sync::Arc};

use async_trait::async_trait;
use jiff::Timestamp;
use lexe_bot_core::log::{Connection, Grant};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Dropbox, api::DropboxApi};
use crate::connections::{
    ApiError, ConnectionSource, Wrote,
    api::Api,
    drive::{
        Document, Drive, FetchError, Fetched, Item, Kind, PAGE, Page, Purpose,
    },
};

/// A connection's Dropbox.
pub struct DropboxFiles {
    /// Calls of metadata, to the API's host.
    api: Api<DropboxApi>,
    /// Calls of a file's content, to the content host.
    content: Api<DropboxApi>,
}

/// A page of a search (`SearchV2Result`).
#[derive(Deserialize)]
struct Found {
    #[serde(default)]
    matches: Vec<Match>,
    #[serde(default)]
    has_more: bool,
    cursor: Option<String>,
}

#[derive(Deserialize)]
struct Match {
    metadata: MetadataV2,
}

/// A union whose one variant so far, `metadata`, holds the item.
#[derive(Deserialize)]
struct MetadataV2 {
    metadata: Option<Metadata>,
}

/// A page of a folder (`ListFolderResult`).
#[derive(Deserialize)]
struct Listing {
    #[serde(default)]
    entries: Vec<Metadata>,
    #[serde(default)]
    has_more: bool,
    cursor: Option<String>,
}

/// A file's or a folder's metadata: `Metadata`, whose `.tag` says which,
/// or an upload's `FileMetadata`, which has none.
#[derive(Deserialize)]
struct Metadata {
    #[serde(rename = ".tag")]
    tag: Option<String>,
    id: String,
    #[serde(default)]
    name: String,
    /// Lower case, which Dropbox matches paths in.
    path_lower: Option<String>,
    path_display: Option<String>,
    /// A file's bytes.
    size: Option<u64>,
    server_modified: Option<String>,
    /// False for a file that only an export fetches, such as a Paper doc.
    is_downloadable: Option<bool>,
}

impl DropboxFiles {
    /// The most of a query that Dropbox takes.
    const MAX_QUERY: usize = 1000;

    /// `connection`'s Dropbox.
    pub fn new(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        http: reqwest::Client,
    ) -> Result<Self, ApiError> {
        let content = Api::at(
            source.clone(),
            connection.clone(),
            Grant::Files,
            http.clone(),
            Dropbox::content_base,
        )?;
        let api = Api::new(source, connection, Grant::Files, http)?;
        Ok(Self { api, content })
    }

    /// `id`'s metadata.
    async fn metadata(&self, id: &str) -> Result<Metadata, ApiError> {
        let path = ["2", "files", "get_metadata"];
        self.api.post(&path, &json!({ "path": id })).await
    }
}

#[async_trait]
impl Drive for DropboxFiles {
    /// Matches names and, on plans that index it, content.
    async fn search(
        &self,
        query: &str,
        page: Option<&str>,
    ) -> Result<Page, ApiError> {
        let found = match page {
            Some(cursor) => {
                let path = ["2", "files", "search", "continue_v2"];
                let body = json!({ "cursor": cursor });
                self.api.post::<Found>(&path, &body).await?
            }
            None => {
                let query = query.chars().take(Self::MAX_QUERY);
                let body = json!({
                    "query": query.collect::<String>(),
                    "options": {
                        "file_status": "active",
                        "max_results": PAGE,
                    },
                });
                let path = ["2", "files", "search_v2"];
                self.api.post::<Found>(&path, &body).await?
            }
        };
        let items = found.matches.into_iter();
        let items = items.filter_map(|m| m.metadata.metadata);
        Ok(helpers::page(items, found.has_more, found.cursor))
    }

    async fn list(
        &self,
        folder: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page, ApiError> {
        let listing = match page {
            Some(cursor) => {
                let path = ["2", "files", "list_folder", "continue"];
                let body = json!({ "cursor": cursor });
                self.api.post::<Listing>(&path, &body).await?
            }
            None => {
                // The root is the empty path.
                let body =
                    json!({ "path": folder.unwrap_or(""), "limit": PAGE });
                let path = ["2", "files", "list_folder"];
                self.api.post::<Listing>(&path, &body).await?
            }
        };
        let items = listing.entries.into_iter();
        Ok(helpers::page(items, listing.has_more, listing.cursor))
    }

    async fn item(&self, id: &str) -> Result<Item, ApiError> {
        let metadata = self.metadata(id).await?;
        helpers::item(metadata).ok_or_else(|| {
            ApiError::Refused("Dropbox has nothing by that id".to_owned())
        })
    }

    async fn fetch(
        &self,
        item: &Item,
        _: Purpose,
        max: u64,
    ) -> Result<Fetched, FetchError> {
        if !matches!(item.kind, Kind::File { .. }) {
            return Err(FetchError::Unfetchable);
        }
        if let Some(size) = item.size.filter(|size| *size > max) {
            return Err(FetchError::TooLarge { size: Some(size) });
        }
        let arg = helpers::header_json(&json!({ "path": item.id }));
        let headers = [("Dropbox-API-Arg", arg.as_str())];
        let max = usize::try_from(max).unwrap_or(usize::MAX);
        let path = ["2", "files", "download"];
        let data = self
            .content
            .content_up_to(Method::POST, &path, &[], &headers, max)
            .await?
            .ok_or(FetchError::TooLarge { size: None })?;
        Ok(Fetched { data, export: None })
    }

    async fn upload(
        &self,
        folder: Option<&str>,
        name: &str,
        data: &[u8],
    ) -> Result<Wrote<Item>, ApiError> {
        // The root's path is the empty one.
        let at = match folder {
            Some(folder) => {
                let metadata = self.metadata(folder).await?;
                let is_folder = metadata.tag.as_deref() == Some("folder");
                let path = metadata.path_display.or(metadata.path_lower);
                match (is_folder, path) {
                    (true, Some(path)) => path,
                    (false, _) =>
                        return Err(ApiError::Refused(
                            "That id is a file's, not a folder's".to_owned(),
                        )),
                    (true, None) => return Err(ApiError::Refused(
                        "Dropbox gives no path for that folder, so nothing \
                         can be added to it"
                            .to_owned(),
                    )),
                }
            }
            None => String::new(),
        };
        // Added alone: a name already there is a conflict, and an error.
        let arg = helpers::header_json(&json!({
            "path": format!("{at}/{name}"),
            "mode": "add",
            "autorename": false,
        }));
        let headers = [("Dropbox-API-Arg", arg.as_str())];
        let body = ("application/octet-stream", data);
        let path = ["2", "files", "upload"];
        let wrote = self
            .content
            .write_bytes::<Metadata>(Method::POST, &path, &[], &headers, body)
            .await?;
        // An upload answers a file's metadata, untagged.
        Ok(wrote.map(helpers::file))
    }
}

mod helpers {
    use super::*;

    /// A page of `items`, which `cursor` continues if it `has_more`.
    pub(super) fn page(
        items: impl Iterator<Item = Metadata>,
        has_more: bool,
        cursor: Option<String>,
    ) -> Page {
        Page {
            items: items.filter_map(item).collect(),
            next: cursor.filter(|_| has_more),
        }
    }

    /// `metadata` as an item; `None` for a deleted one.
    pub(super) fn item(metadata: Metadata) -> Option<Item> {
        match metadata.tag.as_deref() {
            Some("folder") => Some(Item {
                kind: Kind::Folder,
                size: None,
                modified: None,
                ..file(metadata)
            }),
            Some("file") => Some(file(metadata)),
            _ => None,
        }
    }

    /// `metadata` as a file's.
    pub(super) fn file(metadata: Metadata) -> Item {
        let kind = match metadata.is_downloadable {
            Some(false) => Kind::Document(Document::Other),
            _ => Kind::File { media_type: None },
        };
        let place = metadata.path_display.as_deref().map(|path| {
            let (folder, _) = path.rsplit_once('/').unwrap_or(("", path));
            match folder.is_empty() {
                true => "/".to_owned(),
                false => folder.to_owned(),
            }
        });
        let modified = metadata.server_modified.as_deref();
        Item {
            id: metadata.id,
            name: metadata.name,
            kind,
            size: metadata.size,
            modified: modified.and_then(|at| at.parse::<Timestamp>().ok()),
            place,
        }
    }

    /// `value` as JSON of printable ASCII alone, as Dropbox takes it in a
    /// header: 0x7F and every non-ASCII character escaped as `\uXXXX`, by
    /// UTF-16 code unit. JSON holds them only in its strings, where the
    /// escapes mean the same.
    pub(super) fn header_json(value: &Value) -> String {
        let json = value.to_string();
        let mut ascii = String::with_capacity(json.len());
        for c in json.chars() {
            if c.is_ascii() && c != '\x7f' {
                ascii.push(c);
                continue;
            }
            for unit in c.encode_utf16(&mut [0; 2]) {
                let _ = write!(ascii, "\\u{unit:04x}");
            }
        }
        ascii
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
    use crate::test_utils::{
        connections::FakeConnections,
        dropbox::{DropboxAccount, FakeDropbox},
    };

    /// Ada's Dropbox, at a fake, her connection granting files.
    async fn ada() -> (FakeDropbox, DropboxAccount, DropboxFiles) {
        let dropbox = FakeDropbox::start().await;
        let ada = DropboxAccount::new("dbid:ada", "ada@example.com");
        let token = dropbox.access_token(&ada, Dropbox::FILES);
        let api = format!("{}/dropbox", dropbox.url);
        let connections = Arc::new(FakeConnections::new(&api));
        let connection = Connection {
            id: ConnectionId::from_array([1; 16]),
            home: HomeId::from_array([1; 16]),
            provider: ConnectionProvider::Dropbox,
            address: ada.email.clone(),
            grants: vec![Grant::Files],
            state: ConnectionState::Connected,
        };
        connections.add(connection.clone(), Ok(token));
        let http = reqwest::Client::new();
        let files = DropboxFiles::new(connections, connection, http).unwrap();
        (dropbox, ada, files)
    }

    fn names(page: &Page) -> Vec<&str> {
        page.items.iter().map(|item| item.name.as_str()).collect()
    }

    /// A folder lists what it holds a page at a time, and a search finds
    /// by name.
    #[tokio::test]
    async fn a_list_and_a_search_go_by_pages() {
        let (dropbox, ada, files) = ada().await;
        for n in 0..PAGE + 2 {
            let path = format!("/Invoices/Invoice {n}.pdf");
            dropbox.add_file(&ada, &path, b"%PDF");
        }
        dropbox.add_file(&ada, "/Notes/Lunch.txt", b"Lunch, 12 EUR");

        let top = files.list(None, None).await.unwrap();
        assert_eq!(names(&top), ["Invoices", "Notes"]);
        assert!(top.items.iter().all(|item| item.kind == Kind::Folder));
        assert_eq!(top.next, None);

        let invoices = top.items[0].id.as_str();
        let first = files.list(Some(invoices), None).await.unwrap();
        assert_eq!(first.items.len(), PAGE);
        let second = files.list(None, first.next.as_deref()).await.unwrap();
        assert_eq!(second.items.len(), 2);
        assert_eq!(second.next, None);

        let found = files.search("lunch", None).await.unwrap();
        assert_eq!(names(&found), ["Lunch.txt"]);
        assert_eq!(found.items[0].place.as_deref(), Some("/Notes"));
        assert_eq!(found.items[0].size, Some(13));
    }

    /// A file comes as it is, up to the most: one that Dropbox says is
    /// larger is refused before any fetch, one whose size lies is cut off,
    /// and one that only an export fetches is refused.
    #[tokio::test]
    async fn a_file_is_fetched_within_the_most() {
        let (dropbox, ada, files) = ada().await;
        let id = dropbox.add_file(&ada, "/Café.txt", b"au lait");
        let item = files.item(&id).await.unwrap();
        assert_eq!(item.name, "Café.txt");
        let fetched = files.fetch(&item, Purpose::Read, 7).await.unwrap();
        assert_eq!(fetched.data, b"au lait");
        assert_eq!(fetched.export, None);

        let calls = dropbox.calls().len();
        let refused = files.fetch(&item, Purpose::Save, 6).await.unwrap_err();
        assert_eq!(refused, FetchError::TooLarge { size: Some(7) });
        assert_eq!(dropbox.calls().len(), calls, "Nothing was fetched");

        let lying = Item {
            size: Some(1),
            ..item
        };
        let cut = files.fetch(&lying, Purpose::Save, 6).await.unwrap_err();
        assert_eq!(cut, FetchError::TooLarge { size: None });

        let paper = dropbox.add_export_only(&ada, "/Plan.paper");
        let paper = files.item(&paper).await.unwrap();
        let error = files.fetch(&paper, Purpose::Read, 1 << 20).await;
        assert_eq!(error.unwrap_err(), FetchError::Unfetchable);
    }

    /// An upload only adds, at the top or into a folder by its id, and a
    /// name already there is refused, leaving that file as it was.
    #[tokio::test]
    async fn an_upload_only_adds() {
        let (dropbox, ada, files) = ada().await;
        dropbox.add_file(&ada, "/Notes/Old.txt", b"old");
        let notes = files.list(None, None).await.unwrap().items[0].id.clone();

        let wrote = files.upload(None, "Résumé.txt", b"cv").await;
        let Wrote::Done(item) = wrote.unwrap() else {
            panic!("Unread")
        };
        assert_eq!(item.name, "Résumé.txt");
        assert_eq!(item.place.as_deref(), Some("/"));

        let wrote = files.upload(Some(&notes), "New.txt", b"new").await;
        let Wrote::Done(item) = wrote.unwrap() else {
            panic!("Unread")
        };
        assert_eq!(item.place.as_deref(), Some("/Notes"));

        let conflict = files.upload(Some(&notes), "old.TXT", b"again").await;
        let conflict = conflict.unwrap_err().to_string();
        assert!(conflict.contains("already there"), "{conflict}");
        let entries = dropbox.entries(&ada);
        let old = entries.iter().find(|e| e.path == "/Notes/Old.txt");
        let old = old.unwrap();
        assert_eq!(old.data.as_deref(), Some(&b"old"[..]));

        let into_file = files.upload(Some(&old.id), "In.txt", b"x").await;
        let into_file = into_file.unwrap_err().to_string();
        assert!(into_file.contains("not a folder"), "{into_file}");
    }

    /// A header's JSON is ASCII, and the same JSON.
    #[test]
    fn header_json_escapes() {
        let value = json!({ "path": "/Ünï\u{7f}/😀 \"a\"\\b" });
        let ascii = helpers::header_json(&value);
        assert!(ascii.bytes().all(|b| (0x20..0x7f).contains(&b)), "{ascii}");
        assert_eq!(serde_json::from_str::<Value>(&ascii).unwrap(), value);
        assert!(ascii.contains(r"\ud83d\ude00"), "{ascii}");
    }
}
