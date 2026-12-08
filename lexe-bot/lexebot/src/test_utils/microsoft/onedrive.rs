//! The fake's OneDrive: each account's drive, kept in memory, and the calls
//! on it that `lexebot` makes, each from its page of Graph's documentation:
//! `driveitem-search`, `driveitem-list-children`, `driveitem-get` and
//! `driveitem-put-content`; and the address that a file's
//! `@microsoft.graph.downloadUrl` gives, which takes no token. A page's
//! `$skiptoken` is the fake's own.

use axum::{
    Extension,
    body::Bytes,
    extract::{DefaultBodyLimit, Path},
    http::HeaderMap,
    routing::put,
};

use super::*;

/// The folder OneDrive gives lexe.bot, named after the app.
const APP_FOLDER: &str = "/Apps/lexe.bot";
/// When each item was changed: the fake keeps no times.
const MODIFIED: &str = "2026-12-01T09:00:00Z";
/// The most an upload's request takes.
const MAX_REQUEST: usize = 24 << 20;

/// Every account's drive, and how the downloads answer.
#[derive(Default)]
pub(super) struct Drives {
    /// Each account's files and folders, by key, each after its folder.
    items: BTreeMap<String, Vec<DriveItem>>,
    download: Download,
    /// The size every file states, if the test says, in place of its own.
    stated_size: Option<u64>,
    /// Whether each download so far came with an `Authorization` header.
    downloads: Vec<bool>,
}

/// A file or a folder.
struct DriveItem {
    id: String,
    /// From the top, as `/Trips/Lisbon.txt`.
    path: String,
    media_type: String,
    /// A file's bytes; `None` for a folder.
    data: Option<Vec<u8>>,
}

/// How the fake's downloads answer.
#[derive(Clone, Default)]
pub enum Download {
    /// With the file's bytes.
    #[default]
    Content,
    /// With a redirect to another address.
    Redirect,
    /// Never: each file gives this as its address instead.
    At(String),
}

impl FakeMicrosoft {
    /// Adds a file of `media_type` holding `data` to `account`'s drive at
    /// `path`, `/name` or `/folder/name`, with its folder: its id.
    pub fn add_drive_file(
        &self,
        account: &MicrosoftAccount,
        path: &str,
        media_type: &str,
        data: &[u8],
    ) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        let items = inner.drives.items.entry(account.key()).or_default();
        let (folder, _) = path.rsplit_once('/').unwrap_or(("", path));
        add_folders(items, folder);
        add(items, path, media_type, Some(data.to_vec()))
    }

    /// `account`'s drive: each item's path, and a file's bytes.
    pub fn drive_files(
        &self,
        account: &MicrosoftAccount,
    ) -> Vec<(String, Option<Vec<u8>>)> {
        let inner = self.state.inner.lock().unwrap();
        let items = inner.drives.items.get(&account.key()).into_iter();
        let items = items.flatten();
        items
            .map(|item| (item.path.clone(), item.data.clone()))
            .collect()
    }

    /// Has the downloads answer as `download` says, from now on.
    pub fn answer_downloads(&self, download: Download) {
        self.state.inner.lock().unwrap().drives.download = download;
    }

    /// Has every file state `size` as its size.
    pub fn state_sizes(&self, size: u64) {
        self.state.inner.lock().unwrap().drives.stated_size = Some(size);
    }

    /// Whether each download so far came with an `Authorization` header.
    pub fn downloads(&self) -> Vec<bool> {
        self.state.inner.lock().unwrap().drives.downloads.clone()
    }
}

pub(super) fn routes() -> Router<Arc<Fake>> {
    let drive = "/microsoft/v1.0/me/drive";
    let limit = DefaultBodyLimit::max(MAX_REQUEST);
    Router::new()
        .route(&format!("{drive}/root/{{call}}"), get(root))
        .route(&format!("{drive}/items/{{id}}"), get(item))
        .route(&format!("{drive}/items/{{id}}/children"), get(children))
        .route(
            &format!("{drive}/special/approot:/{{name}}/content"),
            put(upload).layer(limit),
        )
}

/// The download addresses, which take no token, so not under Graph's.
pub(super) fn downloads() -> Router<Arc<Fake>> {
    Router::new().route("/microsoft/download/{id}", get(download))
}

/// `driveitem-search` of the drive, `search(q='...')`, whose words match
/// a name or a text file's content in any case; or
/// `driveitem-list-children` of the top folder, `children`.
async fn root(
    State(fake): State<Arc<Fake>>,
    caller: Extension<Caller>,
    Path(call): Path<String>,
) -> Answer {
    if call == "children" {
        return listed(&fake, &caller, |item| folder(&item.path).is_empty());
    }
    let query = call
        .strip_prefix("search(q='")
        .and_then(|query| query.strip_suffix("')"))
        .ok_or_else(|| {
            let why = "Invalid request";
            graph_error(StatusCode::BAD_REQUEST, "invalidRequest", why)
        })?;
    let query = query.replace("''", "'").to_lowercase();
    listed(&fake, &caller, |item| {
        let text = item.data.as_deref().map(String::from_utf8_lossy);
        let name = item.path.rsplit('/').next().unwrap_or_default();
        name.to_lowercase().contains(&query)
            || text.is_some_and(|text| text.to_lowercase().contains(&query))
    })
}

/// `driveitem-list-children` of folder `id`.
async fn children(
    State(fake): State<Arc<Fake>>,
    caller: Extension<Caller>,
    Path(id): Path<String>,
) -> Answer {
    let path = {
        let inner = fake.inner.lock().unwrap();
        let found = found(&inner.drives, &caller.key, &id)?;
        if found.data.is_some() {
            let why = "Item is not a folder";
            return Err(graph_error(
                StatusCode::BAD_REQUEST,
                "invalidRequest",
                why,
            ));
        }
        found.path.clone()
    };
    listed(&fake, &caller, |item| folder(&item.path) == path)
}

/// `driveitem-get` of `id`, with a file's download address.
async fn item(
    State(fake): State<Arc<Fake>>,
    caller: Extension<Caller>,
    Path(id): Path<String>,
) -> Answer {
    let inner = fake.inner.lock().unwrap();
    let found = found(&inner.drives, &caller.key, &id)?;
    Ok(Json(shown(&fake, &inner.drives, found)).into_response())
}

/// `driveitem-put-content` of a new file `{name}:` in the app folder, which
/// the first upload makes. A name already there is replaced, unless the
/// call's `@microsoft.graph.conflictBehavior` is `fail`.
async fn upload(
    State(fake): State<Arc<Fake>>,
    caller: Extension<Caller>,
    Path(name): Path<String>,
    body: Bytes,
) -> Answer {
    let name = name.strip_suffix(':').ok_or_else(|| {
        let why = "Invalid request";
        graph_error(StatusCode::BAD_REQUEST, "invalidRequest", why)
    })?;
    let fail = caller.call.param("@microsoft.graph.conflictBehavior");
    let path = format!("{APP_FOLDER}/{name}");
    let mut inner = fake.inner.lock().unwrap();
    let items = inner.drives.items.entry(caller.key.clone()).or_default();
    if let Some(at) = items.iter().position(|item| item.path == path) {
        if fail == Some("fail") {
            let why = "Name already exists";
            let status = StatusCode::CONFLICT;
            return Err(graph_error(status, "nameAlreadyExists", why));
        }
        items.remove(at);
    }
    add_folders(items, APP_FOLDER);
    let media_type = "application/octet-stream";
    let id = add(items, &path, media_type, Some(body.to_vec()));
    let found = found(&inner.drives, &caller.key, &id)?;
    let shown = shown(&fake, &inner.drives, found);
    Ok((StatusCode::CREATED, Json(shown)).into_response())
}

/// A file's content at its download address, noting whether a token came.
async fn download(
    State(fake): State<Arc<Fake>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let mut inner = fake.inner.lock().unwrap();
    let authorized = headers.contains_key(header::AUTHORIZATION);
    inner.drives.downloads.push(authorized);
    if let Download::Redirect = inner.drives.download {
        let location = [(header::LOCATION, "https://elsewhere.example/file")];
        return (StatusCode::FOUND, location).into_response();
    }
    let mut items = inner.drives.items.values().flatten();
    match items
        .find(|item| item.id == id)
        .and_then(|item| item.data.clone())
    {
        Some(data) => data.into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A page of the items of `caller`'s drive that `keep` takes, as the
/// call's `$top` and `$skiptoken` say, and the next page's link.
fn listed(
    fake: &Fake,
    caller: &Caller,
    keep: impl Fn(&DriveItem) -> bool,
) -> Answer {
    let call = &caller.call;
    let number = |name| call.param(name).and_then(|n| n.parse::<usize>().ok());
    let top = number("$top").unwrap_or(PAGE).min(MAX_PAGE);
    let skip = number("$skiptoken").unwrap_or(0);
    let inner = fake.inner.lock().unwrap();
    let items = inner.drives.items.get(&caller.key).into_iter().flatten();
    let kept = items.filter(|item| keep(item)).collect::<Vec<_>>();
    let page = kept.iter().skip(skip).take(top);
    let value = page.map(|item| shown(fake, &inner.drives, item));
    let mut answer = json!({ "value": value.collect::<Vec<_>>() });
    if skip + top < kept.len() {
        let (base, path, next) = (&fake.base, &call.path, skip + top);
        let query = format!("$top={top}&$skiptoken={next}");
        answer["@odata.nextLink"] =
            json!(format!("{base}/v1.0/me/{path}?{query}"));
    }
    Ok(Json(answer).into_response())
}

/// `id` in `key`'s drive, or Graph's 404.
fn found<'a>(
    drives: &'a Drives,
    key: &str,
    id: &str,
) -> Result<&'a DriveItem, Response> {
    let mut items = drives.items.get(key).into_iter().flatten();
    items.find(|item| item.id == id).ok_or_else(|| {
        let why = "Item does not exist";
        graph_error(StatusCode::NOT_FOUND, "itemNotFound", why)
    })
}

/// `item` as Graph shows a `driveItem`, a file with its download address.
fn shown(fake: &Fake, drives: &Drives, item: &DriveItem) -> Value {
    let name = item.path.rsplit('/').next().unwrap_or_default();
    // Percent-encoded, as Graph gives it.
    let parent = folder(&item.path).replace('%', "%25").replace(' ', "%20");
    let mut shown = json!({
        "id": item.id,
        "name": name,
        "lastModifiedDateTime": MODIFIED,
        "parentReference": { "path": format!("/drive/root:{parent}") },
    });
    match &item.data {
        None => shown["folder"] = json!({}),
        Some(data) => {
            let size = drives.stated_size.unwrap_or(data.len() as u64);
            let link = match &drives.download {
                Download::At(link) => link.clone(),
                _ => format!("{}/download/{}", fake.base, item.id),
            };
            shown["file"] = json!({ "mimeType": item.media_type });
            shown["size"] = json!(size);
            shown["@microsoft.graph.downloadUrl"] = json!(link);
        }
    }
    shown
}

/// The path of the folder that holds `path`: `""` for the top one.
fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Adds the folder `path`, `""` for the top one, with those above it, where
/// missing.
fn add_folders(items: &mut Vec<DriveItem>, path: &str) {
    if path.is_empty() || items.iter().any(|item| item.path == path) {
        return;
    }
    add_folders(items, folder(path));
    add(items, path, "", None);
}

/// Adds the item at `path`: its id.
fn add(
    items: &mut Vec<DriveItem>,
    path: &str,
    media_type: &str,
    data: Option<Vec<u8>>,
) -> String {
    let id = format!("ADA0FEED!{}", 100 + items.len());
    items.push(DriveItem {
        id: id.clone(),
        path: path.to_owned(),
        media_type: media_type.to_owned(),
        data,
    });
    id
}
