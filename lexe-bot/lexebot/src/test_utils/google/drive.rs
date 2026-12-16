//! The part of Google Drive's API v3 that `lexebot` calls, over files
//! kept in memory per account: `files.list` with the queries it sends,
//! `files.get` with `alt=media`, `files.export`, and `files.create` by its
//! resumable upload, whose bytes come in one `PUT`.

use axum::{
    body::Bytes,
    extract::{Path, RawQuery},
};

use super::*;

/// The scopes that let a call read every file, and those that let it add
/// one.
const READ: &[&str] = &["drive.readonly", "drive"];
const ADD: &[&str] = &["drive.file", "drive"];
/// Google's own documents' media types begin so.
const NATIVE: &str = "application/vnd.google-apps.";

/// An account's Drive.
#[derive(Default)]
pub struct FakeDrive {
    files: Vec<DriveFile>,
}

/// Resumable uploads: each open session, and how the next answers.
#[derive(Default)]
pub(super) struct Uploads {
    /// Each open session's account, by subject, and its file, with no bytes
    /// yet, by the session's id.
    sessions: BTreeMap<String, (String, DriveFile)>,
    /// What the next session's `Location` says, if a test said.
    location: Option<String>,
    /// The folders an upload into is refused, as Drive refuses a grant
    /// that may not write there.
    refused: Vec<String>,
}

/// A file or a folder in a Drive.
#[derive(Clone, Debug)]
pub struct DriveFile {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    /// Its folder's id: `root` for the top one.
    pub parent: String,
    /// A file's bytes, or a Google document's text, which every export
    /// gives.
    pub data: Vec<u8>,
}

impl FakeGoogle {
    /// Puts a file, or a Google document if `mime_type` is one, named
    /// `name` in `account`'s folder `parent`, returning its id.
    pub fn add_drive_file(
        &self,
        account: &GoogleAccount,
        parent: &str,
        name: &str,
        mime_type: &str,
        data: &[u8],
    ) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        let drive = FakeDrive::of(&mut inner, &account.subject);
        drive.add(parent, name, mime_type, data.to_vec())
    }

    /// Has the next upload's session answer `location` as its URL.
    pub fn answer_upload_at(&self, location: &str) {
        let mut inner = self.state.inner.lock().unwrap();
        inner.drive_uploads.location = Some(location.to_owned());
    }

    /// Refuses uploads into `folder`, as Drive does where the grant may
    /// not write.
    pub fn refuse_uploads_into(&self, folder: &str) {
        let mut inner = self.state.inner.lock().unwrap();
        inner.drive_uploads.refused.push(folder.to_owned());
    }

    /// `account`'s files and folders.
    pub fn drive_files(&self, account: &GoogleAccount) -> Vec<DriveFile> {
        let mut inner = self.state.inner.lock().unwrap();
        FakeDrive::of(&mut inner, &account.subject).files.clone()
    }
}

impl FakeDrive {
    fn of<'a>(inner: &'a mut Inner, subject: &str) -> &'a mut Self {
        inner.drives.entry(subject.to_owned()).or_default()
    }

    fn add(
        &mut self,
        parent: &str,
        name: &str,
        mime_type: &str,
        data: Vec<u8>,
    ) -> String {
        let id = new_id();
        self.files.push(DriveFile {
            id: id.clone(),
            name: name.to_owned(),
            mime_type: mime_type.to_owned(),
            parent: parent.to_owned(),
            data,
        });
        id
    }

    fn file(&self, id: &str) -> Result<&DriveFile, Response> {
        let file = self.files.iter().find(|file| file.id == id);
        file.ok_or_else(|| {
            api_error(StatusCode::NOT_FOUND, "notFound", "File not found.")
        })
    }
}

pub(super) fn routes() -> Router<Arc<Fake>> {
    Router::new()
        .route("/google/drive/v3/files", get(list))
        .route("/google/drive/v3/files/{id}", get(file))
        .route("/google/drive/v3/files/{id}/export", get(export))
        .route("/google/upload/drive/v3/files", post(create).put(upload))
}

fn drive<T>(
    fake: &Fake,
    headers: &HeaderMap,
    call: String,
    scopes: &[&str],
    f: impl FnOnce(&mut FakeDrive) -> Result<T, Response>,
) -> Result<T, Response> {
    let subject = bearer(fake, headers, call, scopes)?;
    let mut inner = fake.inner.lock().unwrap();
    f(FakeDrive::of(&mut inner, &subject))
}

/// `file` as `files.get` and `files.list` give it.
fn resource(file: &DriveFile) -> Value {
    let mut resource = json!({
        "id": file.id,
        "name": file.name,
        "mimeType": file.mime_type,
        "modifiedTime": "2026-12-01T09:00:00.000Z",
        "parents": [file.parent],
    });
    let is_file = !file.mime_type.starts_with(NATIVE);
    if is_file {
        resource["size"] = json!(file.data.len().to_string());
    }
    resource
}

/// The quoted strings of `q`, unescaped.
fn quoted(q: &str) -> Vec<String> {
    let mut strings = Vec::new();
    let mut chars = q.chars();
    while chars.by_ref().any(|c| c == '\'') {
        let mut string = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => string.extend(chars.next()),
                '\'' => break,
                c => string.push(c),
            }
        }
        strings.push(string);
    }
    strings
}

/// `files.list`, for a search (`name contains` and `fullText contains` the
/// same words) or a folder (`'{id}' in parents`), not trashed.
async fn list(
    State(fake): State<Arc<Fake>>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let query = pairs(query.as_deref())
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let call = "GET /drive/v3/files".to_owned();
    let answer = drive(&fake, &headers, call, READ, |drive| {
        let both = ["includeItemsFromAllDrives", "supportsAllDrives"];
        if both
            .iter()
            .any(|p| query.get(*p).map(String::as_str) != Some("true"))
        {
            let why = "The fake asks for every drive's items";
            return Err(api_error(StatusCode::BAD_REQUEST, "invalid", why));
        }
        let q = query.get("q").map(String::as_str).unwrap_or_default();
        let strings = quoted(q);
        let words = strings
            .first()
            .map(|w| w.to_lowercase())
            .unwrap_or_default();
        let matching =
            drive
                .files
                .iter()
                .filter(|file| match q.contains(" in parents") {
                    true => file.parent == words,
                    false => {
                        let text =
                            String::from_utf8_lossy(&file.data).to_lowercase();
                        file.name.to_lowercase().contains(&words)
                            || text.contains(&words)
                    }
                });
        let matching = matching.collect::<Vec<_>>();
        let size = query
            .get("pageSize")
            .and_then(|s| s.parse().ok())
            .unwrap_or(100);
        let offset = query
            .get("pageToken")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0usize);
        let page = matching.iter().skip(offset).take(size).map(|f| resource(f));
        let mut list = json!({ "files": page.collect::<Vec<_>>() });
        if matching.len() > offset + size {
            list["nextPageToken"] = json!((offset + size).to_string());
        }
        Ok(list)
    });
    match answer {
        Ok(list) => Json(list).into_response(),
        Err(response) => response,
    }
}

/// `files.get`: the metadata, or with `alt=media` the content of a file
/// that isn't a Google document.
async fn file(
    State(fake): State<Arc<Fake>>,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let media =
        pairs(query.as_deref()).contains(&("alt".into(), "media".into()));
    let call = format!("GET /drive/v3/files/{id}");
    let answer = drive(&fake, &headers, call, READ, |drive| {
        let file = drive.file(&id)?;
        if !media {
            return Ok(Json(resource(file)).into_response());
        }
        if file.mime_type.starts_with(NATIVE) {
            let why = "Only files with binary content can be downloaded. Use \
                       Export with Docs Editors files.";
            return Err(api_error(
                StatusCode::FORBIDDEN,
                "fileNotDownloadable",
                why,
            ));
        }
        Ok(file.data.clone().into_response())
    });
    answer.unwrap_or_else(|response| response)
}

/// `files.export`: a Google document's text, as any media type asked.
async fn export(
    State(fake): State<Arc<Fake>>,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let query = pairs(query.as_deref());
    let call = format!("GET /drive/v3/files/{id}/export");
    let answer = drive(&fake, &headers, call, READ, |drive| {
        let file = drive.file(&id)?;
        let asked = query.iter().find(|(name, _)| name == "mimeType");
        let Some((_, media_type)) = asked else {
            let why = "Required parameter: mimeType";
            return Err(api_error(StatusCode::BAD_REQUEST, "required", why));
        };
        if !file.mime_type.starts_with(NATIVE) {
            let why = "Export only supports Docs Editors files.";
            return Err(api_error(
                StatusCode::FORBIDDEN,
                "fileNotExportable",
                why,
            ));
        }
        let headers = [(header::CONTENT_TYPE, media_type.clone())];
        Ok((headers, file.data.clone()).into_response())
    });
    answer.unwrap_or_else(|response| response)
}

/// `files.create`'s resumable upload, opened: the new file's metadata, for
/// a session's URL in `Location`, which its bytes are then PUT to.
async fn create(
    State(fake): State<Arc<Fake>>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let query = pairs(query.as_deref());
    let call = "POST /upload/drive/v3/files".to_owned();
    let subject = match bearer(&fake, &headers, call, ADD) {
        Ok(subject) => subject,
        Err(response) => return response,
    };
    let bad = |why: &str| api_error(StatusCode::BAD_REQUEST, "badRequest", why);
    if !query.contains(&("uploadType".into(), "resumable".into())) {
        return bad("The fake takes resumable uploads alone");
    }
    let Ok(metadata) = serde_json::from_slice::<Value>(&body) else {
        return bad("Bad metadata");
    };
    let name = metadata["name"].as_str().unwrap_or("Untitled").to_owned();
    let parent = metadata["parents"][0].as_str().unwrap_or("root");
    let parent = parent.to_owned();
    // A Google document is made from a file of a type that the session names.
    let given = headers.get("X-Upload-Content-Type");
    let given = given.and_then(|value| value.to_str().ok());
    let unknown = "application/octet-stream";
    let mime_type = match metadata["mimeType"].as_str() {
        Some(_) if given.is_none_or(|given| given == unknown) =>
            return bad("The fake converts a file of a known type alone"),
        Some(native) => native,
        None => given.unwrap_or(unknown),
    };
    let mime_type = mime_type.to_owned();

    let mut inner = fake.inner.lock().unwrap();
    let drive = FakeDrive::of(&mut inner, &subject);
    if parent != "root"
        && let Err(response) = drive.file(&parent)
    {
        return response;
    }
    if inner.drive_uploads.refused.contains(&parent) {
        let why = "The user does not have sufficient permissions for this \
                   file.";
        let reason = "insufficientFilePermissions";
        return api_error(StatusCode::FORBIDDEN, reason, why);
    }
    let id = new_id();
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    let host = host.unwrap_or_default();
    let own = format!(
        "http://{host}/google/upload/drive/v3/files\
         ?uploadType=resumable&upload_id={id}"
    );
    let location = inner.drive_uploads.location.take().unwrap_or(own);
    let file = DriveFile {
        id: new_id(),
        name,
        mime_type,
        parent,
        data: Vec::new(),
    };
    inner.drive_uploads.sessions.insert(id, (subject, file));
    (StatusCode::OK, [(header::LOCATION, location)]).into_response()
}

/// A resumable upload's bytes, all at once: the file, made. The session's
/// URL is its authority, so a call that bears a token is refused.
async fn upload(
    State(fake): State<Arc<Fake>>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let query = pairs(query.as_deref());
    let mut inner = fake.inner.lock().unwrap();
    inner.calls.push("PUT /upload/drive/v3/files".to_owned());
    if headers.contains_key(header::AUTHORIZATION) {
        let why = "The fake takes no token with a session's bytes";
        return api_error(StatusCode::BAD_REQUEST, "badRequest", why);
    }
    let id = query.into_iter().find(|(key, _)| key == "upload_id");
    let session =
        id.and_then(|(_, id)| inner.drive_uploads.sessions.remove(&id));
    let Some((subject, mut file)) = session else {
        let why = "Upload session not found.";
        return api_error(StatusCode::NOT_FOUND, "notFound", why);
    };
    file.data = body.to_vec();
    let made = resource(&file);
    FakeDrive::of(&mut inner, &subject).files.push(file);
    Json(made).into_response()
}
