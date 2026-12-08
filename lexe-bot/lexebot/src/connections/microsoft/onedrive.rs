//! A connection's OneDrive as a [`Drive`], by Microsoft Graph's drive API
//! (<https://learn.microsoft.com/en-us/graph/api/resources/onedrive>): the
//! account's own drive (`me/drive`) alone, not SharePoint's sites.
//!
//! An item is named by its id. A page after the first is Graph's
//! `@odata.nextLink`, taken back only under the drive's own URL, so that
//! the model can name no other call with it.
//!
//! The connection writes only to lexe.bot's own folder in the drive, the
//! app folder (`special/approot`), so an upload goes there alone.
//!
//! A file's content comes from its `@microsoft.graph.downloadUrl`, which
//! Graph's `content` redirects to: a short-lived address that needs no
//! token. It is fetched with no token, cookie, proxy or redirect, and at
//! Microsoft only from an HTTPS site on the default port, at public
//! addresses, as `secret_request` reaches a site. It is never logged nor
//! answered.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use jiff::Timestamp;
use lexe_bot_core::log::{Connection, Grant};
use reqwest::{Method, StatusCode, Url};
use serde::{Deserialize, de::IgnoredAny};

use super::{
    Endpoints,
    api::{Graph, Page as Listed},
};
use crate::{
    backend::{Backend, BackendError},
    connections::{
        ApiError, ConnectionSource, Wrote,
        api::Api,
        drive::{
            Document, Drive, FetchError, Fetched, Item, Kind, PAGE, Page,
            Purpose,
        },
    },
    user_secrets::request::PublicOnly,
};

/// A connection's OneDrive.
pub struct OneDrive {
    api: Api<Graph>,
    downloads: Downloads,
}

/// Fetches a file's content from where Graph says it is.
struct Downloads {
    http: reqwest::Client,
    /// A fake's own URL, under which alone its files are; `None` at
    /// Microsoft.
    fake: Option<Url>,
}

/// A file or a folder (`driveItem`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveItem {
    id: String,
    #[serde(default)]
    name: String,
    size: Option<u64>,
    last_modified_date_time: Option<String>,
    folder: Option<IgnoredAny>,
    file: Option<File>,
    /// Neither a file nor a folder, such as a OneNote notebook.
    package: Option<IgnoredAny>,
    parent_reference: Option<ParentReference>,
    #[serde(rename = "@microsoft.graph.downloadUrl")]
    download_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    mime_type: Option<String>,
}

#[derive(Deserialize)]
struct ParentReference {
    /// Percent-encoded, as `/drive/root:/My%20Files`.
    path: Option<String>,
}

impl OneDrive {
    /// The drive's own URL, under which a page after the first must be.
    const DRIVE: [&str; 3] = ["v1.0", "me", "drive"];
    /// What OneDrive takes in no name, besides the slashes, which no tool
    /// takes in a name.
    const NOT_IN_NAMES: [char; 7] = ['"', '*', ':', '<', '>', '?', '|'];

    /// `connection`'s OneDrive.
    pub fn new(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        http: reqwest::Client,
    ) -> Result<Self, ApiError> {
        let base = source.api_base(connection.provider, Grant::Files);
        let downloads = Downloads::new(base.as_deref());
        let api = Api::new(source, connection, Grant::Files, http)?;
        Ok(Self { api, downloads })
    }

    /// The file or folder `id`, with the address of a file's content.
    async fn drive_item(&self, id: &str) -> Result<DriveItem, ApiError> {
        self.api
            .get(&["v1.0", "me", "drive", "items", id], &[])
            .await
    }

    /// The first page of `path`'s items, or the one `page` names.
    async fn page(
        &self,
        path: &[&str],
        page: Option<&str>,
    ) -> Result<Page, ApiError> {
        let listed = match page {
            Some(link) =>
                self.api
                    .get_link_under::<Listed<DriveItem>>(link, &Self::DRIVE)
                    .await?,
            None => {
                let top = PAGE.to_string();
                let query = [("$top", top.as_str())];
                self.api.get::<Listed<DriveItem>>(path, &query).await?
            }
        };
        Ok(Page {
            items: listed.value.into_iter().map(helpers::item).collect(),
            next: listed.next_link,
        })
    }
}

#[async_trait]
impl Drive for OneDrive {
    /// Matches names, content and other fields, as Graph's search does.
    async fn search(
        &self,
        query: &str,
        page: Option<&str>,
    ) -> Result<Page, ApiError> {
        // OData quotes a string in single quotes, doubling those inside.
        let search = format!("search(q='{}')", query.replace('\'', "''"));
        self.page(&["v1.0", "me", "drive", "root", &search], page)
            .await
    }

    async fn list(
        &self,
        folder: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page, ApiError> {
        match folder {
            Some(id) => {
                let path = ["v1.0", "me", "drive", "items", id, "children"];
                self.page(&path, page).await
            }
            None => {
                let path = ["v1.0", "me", "drive", "root", "children"];
                self.page(&path, page).await
            }
        }
    }

    async fn item(&self, id: &str) -> Result<Item, ApiError> {
        Ok(helpers::item(self.drive_item(id).await?))
    }

    async fn fetch(
        &self,
        item: &Item,
        _: Purpose,
        max: u64,
    ) -> Result<Fetched, FetchError> {
        let too_large = |size: Option<u64>| size.filter(|size| *size > max);
        if !matches!(item.kind, Kind::File { .. }) {
            return Err(FetchError::Unfetchable);
        }
        if let Some(size) = too_large(item.size) {
            return Err(FetchError::TooLarge { size: Some(size) });
        }

        // Asked for now, as the address lasts an hour at most.
        let found = self.drive_item(&item.id).await?;
        if let Some(size) = too_large(found.size) {
            return Err(FetchError::TooLarge { size: Some(size) });
        }
        let link = found.download_url.ok_or_else(|| {
            ApiError::Refused(
                "OneDrive gave no address to download the file from".to_owned(),
            )
        })?;
        let max = usize::try_from(max).unwrap_or(usize::MAX);
        let data = self.downloads.get(&link, max).await?;
        let data = data.ok_or(FetchError::TooLarge { size: None })?;
        Ok(Fetched { data, export: None })
    }

    async fn upload(
        &self,
        folder: Option<&str>,
        name: &str,
        data: &[u8],
    ) -> Result<Wrote<Item>, ApiError> {
        if folder.is_some() {
            return Err(ApiError::Refused(
                "OneDrive lets lexe.bot add files to its own folder alone, \
                 so nothing was uploaded: leave out `folder`"
                    .to_owned(),
            ));
        }
        if name.contains(Self::NOT_IN_NAMES) {
            return Err(ApiError::Refused(
                "OneDrive takes none of \" * : < > ? | in a file's name, so \
                 nothing was uploaded: give another `name`"
                    .to_owned(),
            ));
        }

        // The app folder's path, then the name: `approot:/{name}:`.
        let name = format!("{name}:");
        let path = [
            "v1.0", "me", "drive", "special", "approot:", &name, "content",
        ];
        // Added alone: a name already there is a conflict, and an error.
        let query = [("@microsoft.graph.conflictBehavior", "fail")];
        let body = ("application/octet-stream", data);
        let wrote = self
            .api
            .write_bytes::<DriveItem>(Method::PUT, &path, &query, &[], body)
            .await?;
        Ok(wrote.map(helpers::item))
    }

    fn app_folder_only(&self) -> bool {
        true
    }
}

impl Downloads {
    const TIMEOUT: Duration = Duration::from_secs(60);

    /// For the Graph API at `base`: Microsoft's own, or a fake's.
    fn new(base: Option<&str>) -> Self {
        let builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(Self::TIMEOUT)
            .user_agent("lexe.bot");
        let fake = base
            .filter(|base| *base != Endpoints::GRAPH)
            .and_then(|base| Url::parse(base).ok());
        let builder = match fake {
            Some(_) => builder,
            None => builder.https_only(true).dns_resolver(Arc::new(PublicOnly)),
        };
        Self {
            http: builder.build().expect("A client builds"),
            fake,
        }
    }

    /// The content at `link`, a file's download address, of at most `max`
    /// bytes: `None` for more, which is left unread.
    async fn get(
        &self,
        link: &str,
        max: usize,
    ) -> Result<Option<Vec<u8>>, ApiError> {
        let refused = |why: &str| ApiError::Refused(why.to_owned());
        let later = |why: &str| ApiError::Later(why.to_owned());
        let url = self.checked(link).ok_or_else(|| {
            refused("OneDrive's download address isn't one lexe.bot fetches")
        })?;

        // No error carries the address, which is the file's for an hour.
        let response = self.http.get(url).send().await.map_err(|e| {
            let e = e.without_url();
            match PublicOnly::refused(&e) {
                true => refused(
                    "OneDrive's download address isn't on the public \
                     internet",
                ),
                false if e.is_timeout() => later(
                    "OneDrive's download didn't answer in time; try again \
                     later",
                ),
                false => later("Couldn't reach OneDrive's download"),
            }
        })?;
        let status = response.status();
        if status.is_redirection() {
            return Err(refused(
                "OneDrive's download redirected, which lexe.bot doesn't \
                 follow",
            ));
        }
        if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
            return Err(later(
                "OneDrive's download is failing for now; try again later",
            ));
        }
        if !status.is_success() {
            let why = format!("OneDrive's download answered {status}");
            return Err(ApiError::Refused(why));
        }
        match Backend::body(response, max).await {
            Ok(data) => Ok(Some(data)),
            Err(BackendError::TooLong { .. }) => Ok(None),
            Err(_) =>
                Err(later("OneDrive's download was cut off; try again later")),
        }
    }

    /// `link` parsed, if lexe.bot fetches from it: under a fake's own URL,
    /// or at Microsoft, an HTTPS site, by its name, on the default port,
    /// without a user. A name's addresses are checked as it connects.
    fn checked(&self, link: &str) -> Option<Url> {
        let url = Url::parse(link).ok()?;
        let fetched = match &self.fake {
            Some(fake) => url
                .as_str()
                .strip_prefix(fake.as_str())
                .is_some_and(|rest| rest.starts_with('/')),
            None =>
                url.scheme() == "https"
                    && url.domain().is_some()
                    && url.port().is_none()
                    && url.username().is_empty()
                    && url.password().is_none(),
        };
        fetched.then_some(url)
    }
}

mod helpers {
    use super::*;

    /// `found` as an item.
    pub(super) fn item(found: DriveItem) -> Item {
        let kind = match (&found.folder, &found.package) {
            (Some(_), _) => Kind::Folder,
            (None, Some(_)) => Kind::Document(Document::Other),
            (None, None) => Kind::File {
                media_type: found.file.and_then(|file| file.mime_type),
            },
        };
        let size = found.size.filter(|_| matches!(kind, Kind::File { .. }));
        let modified = found.last_modified_date_time.as_deref();
        let parent = found.parent_reference.and_then(|parent| parent.path);
        Item {
            id: found.id,
            name: found.name,
            kind,
            size,
            modified: modified.and_then(|at| at.parse::<Timestamp>().ok()),
            place: parent.as_deref().map(place),
        }
    }

    /// The folder's path that `parent`, a parent's path, gives, such as
    /// `/My Files`: what follows its first `:`, percent-decoded.
    fn place(parent: &str) -> String {
        let (_, path) = parent.split_once(':').unwrap_or(("", parent));
        match decoded(path) {
            path if path.is_empty() => "/".to_owned(),
            path => path,
        }
    }

    /// `text` with each `%XX` decoded, read as UTF-8, any bad sequence
    /// replaced.
    fn decoded(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut decoded = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while let Some(&byte) = bytes.get(at) {
            let hex = bytes
                .get(at + 1..at + 3)
                .filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
            match (byte, hex) {
                (b'%', Some(byte)) => {
                    decoded.push(byte);
                    at += 3;
                }
                (byte, _) => {
                    decoded.push(byte);
                    at += 1;
                }
            }
        }
        String::from_utf8_lossy(&decoded).into_owned()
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
        connections::microsoft::Microsoft,
        test_utils::{
            connections::FakeConnections,
            microsoft::{FakeMicrosoft, MicrosoftAccount, onedrive::Download},
        },
    };

    /// Ada's OneDrive, at a fake, her account having granted `scopes`.
    async fn ada_granting(
        scopes: &[&str],
    ) -> (FakeMicrosoft, MicrosoftAccount, OneDrive) {
        let microsoft = FakeMicrosoft::start().await;
        let ada = MicrosoftAccount::personal("ada", "ada@example.com");
        microsoft.grant(&ada, scopes);
        let token = microsoft.access_token(&ada);
        let api = format!("{}/microsoft", microsoft.url);
        let connections = Arc::new(FakeConnections::new(&api));
        let connection = Connection {
            id: ConnectionId::from_array([1; 16]),
            home: HomeId::from_array([1; 16]),
            provider: ConnectionProvider::Microsoft,
            address: ada.address.clone(),
            grants: vec![Grant::Files],
            state: ConnectionState::Connected,
        };
        connections.add(connection.clone(), Ok(token));
        let http = reqwest::Client::new();
        let drive = OneDrive::new(connections, connection, http).unwrap();
        (microsoft, ada, drive)
    }

    async fn ada() -> (FakeMicrosoft, MicrosoftAccount, OneDrive) {
        ada_granting(Microsoft::FILES).await
    }

    fn names(page: &Page) -> Vec<&str> {
        page.items.iter().map(|item| item.name.as_str()).collect()
    }

    /// The words of `error`, a refusal.
    fn refused(error: FetchError) -> String {
        match error {
            FetchError::Api(ApiError::Refused(why)) => why,
            error => panic!("Not a refusal: {error:?}"),
        }
    }

    /// A folder lists what it holds a page at a time, each item with its
    /// folder's path, and a search finds by name or content, a quote and
    /// all.
    #[tokio::test]
    async fn a_list_and_a_search_go_by_pages() {
        let (microsoft, ada, drive) = ada().await;
        for n in 0..30 {
            let path = format!("/My Notes/Note {n:02}.txt");
            microsoft.add_drive_file(&ada, &path, "text/plain", b"x");
        }
        let plan = b"Lisbon, 3 nights";
        microsoft.add_drive_file(&ada, "/Trip's plan.txt", "text/plain", plan);

        let top = drive.list(None, None).await.unwrap();
        assert_eq!(names(&top), ["My Notes", "Trip's plan.txt"]);
        assert_eq!(top.items[0].kind, Kind::Folder);
        assert_eq!(top.items[1].place.as_deref(), Some("/"));
        let notes = Some(top.items[0].id.as_str());
        let first = drive.list(notes, None).await.unwrap();
        assert_eq!(first.items.len(), PAGE);
        assert_eq!(first.items[0].place.as_deref(), Some("/My Notes"));
        let rest = drive.list(notes, first.next.as_deref()).await.unwrap();
        assert_eq!(rest.items.len(), 30 - PAGE);
        assert_eq!(rest.next, None);

        for words in ["trip's", "lisbon"] {
            let found = drive.search(words, None).await.unwrap();
            assert_eq!(names(&found), ["Trip's plan.txt"], "{words}");
        }
    }

    /// A page the model gives back is followed only under the drive's own
    /// URL, so it names no other call.
    #[tokio::test]
    async fn a_page_names_no_other_call() {
        let (microsoft, _, drive) = ada().await;
        let base = format!("{}/microsoft/v1.0/me", microsoft.url);
        let pages = [
            format!("{base}/messages"),
            format!("{base}/drivers"),
            "https://elsewhere.example/v1.0/me/drive/root/children".to_owned(),
        ];
        for page in pages {
            let why = drive.list(None, Some(&page)).await.unwrap_err();
            assert!(why.to_string().contains("no such page"), "{why}");
        }
        assert!(microsoft.calls().is_empty(), "A page was followed");
    }

    /// A file's content comes from its download address, without a token,
    /// and is read up to the most whatever size the file states.
    #[tokio::test]
    async fn a_download_takes_no_token_and_is_bounded() {
        let (microsoft, ada, drive) = ada().await;
        let text = b"Lisbon, 3 nights";
        let id =
            microsoft.add_drive_file(&ada, "/Plan.txt", "text/plain", text);
        let item = drive.item(&id).await.unwrap();
        let fetched = drive.fetch(&item, Purpose::Read, 100).await.unwrap();
        assert_eq!(fetched.data, text);
        assert_eq!(microsoft.downloads(), [false], "A token went along");

        microsoft.state_sizes(1);
        let item = drive.item(&id).await.unwrap();
        let cut = drive.fetch(&item, Purpose::Read, 4).await;
        assert_eq!(cut, Err(FetchError::TooLarge { size: None }));
    }

    /// A download that redirects, or whose address is elsewhere than the
    /// fake, is refused, in words that don't give the address.
    #[tokio::test]
    async fn a_download_goes_nowhere_else() {
        let (microsoft, ada, drive) = ada().await;
        let id =
            microsoft.add_drive_file(&ada, "/Plan.txt", "text/plain", b"x");
        let item = drive.item(&id).await.unwrap();

        microsoft.answer_downloads(Download::Redirect);
        let why = drive.fetch(&item, Purpose::Read, 100).await.unwrap_err();
        assert!(refused(why).contains("redirected"));

        let elsewhere = "http://127.0.0.1:1/file";
        microsoft.answer_downloads(Download::At(elsewhere.to_owned()));
        let why = drive.fetch(&item, Purpose::Read, 100).await.unwrap_err();
        let why = refused(why);
        assert!(why.contains("isn't one lexe.bot fetches"), "{why}");
        assert!(!why.contains("127.0.0.1"), "{why}");
        assert_eq!(microsoft.downloads(), [false], "Fetched elsewhere");
    }

    /// At Microsoft, a download reaches an HTTPS site by its name, on the
    /// default port, without a user, and at public addresses alone, which
    /// are checked as it connects.
    #[tokio::test]
    async fn at_microsoft_a_download_reaches_public_sites_alone() {
        let downloads = Downloads::new(Some(Endpoints::GRAPH));
        let unfetched = [
            "http://files.example/a",
            "https://files.example:8443/a",
            "https://ada@files.example/a",
            "https://127.0.0.1/a",
            "https://10.0.0.1/a",
            "https://[::1]/a",
        ];
        for link in unfetched {
            assert!(downloads.checked(link).is_none(), "{link}");
        }
        let link = "https://public.am3.files.1drv.com/y4mOne";
        assert!(downloads.checked(link).is_some());

        let why = downloads.get("https://localhost/a", 10).await.unwrap_err();
        let not_public = "OneDrive's download address isn't on the public \
                          internet";
        assert_eq!(why.to_string(), not_public);
    }

    /// An upload goes to lexe.bot's own folder alone, never over a file
    /// there; one to another folder, or by a name OneDrive refuses, is
    /// refused before any call.
    #[tokio::test]
    async fn an_upload_goes_to_the_app_folder_alone() {
        let (microsoft, ada, drive) = ada().await;
        let item = match drive.upload(None, "Résumé.txt", b"cv").await {
            Ok(Wrote::Done(item)) => item,
            uploaded => panic!("Not uploaded: {uploaded:?}"),
        };
        assert_eq!(item.name, "Résumé.txt");
        assert_eq!(item.place.as_deref(), Some("/Apps/lexe.bot"));
        let put = microsoft.calls().into_iter().last().unwrap();
        let conflict = put.param("@microsoft.graph.conflictBehavior");
        assert_eq!(conflict, Some("fail"));

        let again = drive.upload(None, "Résumé.txt", b"new").await;
        let again = again.unwrap_err().to_string();
        assert!(again.contains("already there"), "{again}");
        let calls = microsoft.calls().len();
        let elsewhere = drive.upload(Some(&item.id), "cv.txt", b"cv").await;
        let elsewhere = elsewhere.unwrap_err().to_string();
        assert!(elsewhere.contains("leave out `folder`"), "{elsewhere}");
        let colon = drive.upload(None, "cv: 2026.txt", b"cv").await;
        let colon = colon.unwrap_err().to_string();
        assert!(colon.contains("give another `name`"), "{colon}");
        assert_eq!(microsoft.calls().len(), calls, "A call was made");

        let cv = ("/Apps/lexe.bot/Résumé.txt".to_owned(), Some(b"cv".to_vec()));
        let files = microsoft.drive_files(&ada);
        assert_eq!(files.iter().filter(|file| file.1.is_some()).count(), 1);
        assert!(files.contains(&cv), "{files:?}");
    }

    /// An account that granted no files, as an organisation that approved
    /// less may have, is said to need connecting again.
    #[tokio::test]
    async fn a_token_without_files_is_refused_in_words() {
        let (_microsoft, _, drive) = ada_granting(&["Mail.ReadWrite"]).await;
        let why = drive.list(None, None).await.unwrap_err().to_string();
        assert!(why.contains("doesn't grant its files"), "{why}");
    }
}
