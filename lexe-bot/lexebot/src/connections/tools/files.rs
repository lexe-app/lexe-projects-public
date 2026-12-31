//! The cloud file tools: the user's files at a provider, through the
//! [`Drive`] of a connection that grants `files`. They find, read and save
//! files, and add new ones; none deletes, moves, renames or shares one.
//!
//! What a provider answers is a stranger's: names and places reach the
//! model framed as untrusted and cut, ids only as printable ASCII, and a
//! file's text only as [`frame::long`] cuts it.

use std::{path::Path, sync::Arc};

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::{Computer, ComputerError, MAX_WRITE},
    tools::{self as agent_tools, Bound, Tool, ToolContext, ToolError, args},
};
use lexe_bot_core::{
    ids::NodeId,
    log::{ConnectionProvider, Gate, Grant, Mode},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{GUIDELINES, Reach, frame, helpers};
use crate::{
    connections::{
        ApiError, Wrote,
        drive::{Document, Drive, FetchError, Item, Kind, PAGE, Page, Purpose},
        dropbox::files::DropboxFiles,
        google::drive::GoogleDrive,
        microsoft::onedrive::OneDrive,
    },
    untrusted,
};

/// The cloud file tools that share `reach`.
pub(super) fn tools(reach: &Arc<Reach>) -> [Arc<dyn Tool>; 5] {
    [
        Arc::new(SearchFiles(reach.clone())),
        Arc::new(ListFolder(reach.clone())),
        Arc::new(ReadFile(reach.clone())),
        Arc::new(SaveFile(reach.clone())),
        Arc::new(UploadFile(reach.clone())),
    ]
}

/// The most bytes of a file that read_cloud_file fetches.
const MAX_READ: u64 = 1 << 20;
/// The most bytes of a file that upload_cloud_file sends.
const MAX_UPLOAD: u64 = 20 << 20;
/// The most characters of a search's words.
const MAX_QUERY: usize = 500;
/// The most bytes of an id, from the model or a provider.
const MAX_ID: usize = 256;
/// The most bytes of a page's token.
const MAX_PAGE: usize = 4096;
/// The most characters of a new file's name.
const MAX_NAME: usize = 255;

struct SearchFiles(Arc<Reach>);
struct ListFolder(Arc<Reach>);
/// Reads a file as text. As with a mail's attachment, the home parses no
/// file: a document's text is the provider's export, and anything else that
/// isn't text is for a program on the computer.
struct ReadFile(Arc<Reach>);
struct SaveFile(Arc<Reach>);
struct UploadFile(Arc<Reach>);

/// A connection's drive, as a call opened it, and the connection's name.
struct Opened {
    name: String,
    provider: ConnectionProvider,
    drive: Box<dyn Drive>,
}

#[derive(Deserialize)]
struct SearchInput {
    account: Option<String>,
    query: String,
    page: Option<String>,
}

#[derive(Deserialize)]
struct ListInput {
    account: Option<String>,
    folder: Option<String>,
    page: Option<String>,
}

#[derive(Deserialize)]
struct ReadInput {
    account: Option<String>,
    id: String,
}

#[derive(Deserialize)]
struct SaveInput {
    account: Option<String>,
    id: String,
    path: String,
}

#[derive(Deserialize)]
struct UploadInput {
    account: Option<String>,
    path: String,
    folder: Option<String>,
    name: Option<String>,
    convert: Option<bool>,
}

impl Reach {
    /// The drive at `account`, if named.
    fn drive(
        &self,
        account: Option<&str>,
        bound: Option<&Value>,
    ) -> Result<Opened, String> {
        let connection =
            self.connection_for_call(Grant::Files, account, bound)?;
        let (name, provider) = (self.name(&connection), connection.provider);
        let (source, http) = (self.source.clone(), self.http.clone());
        let drive = match provider {
            ConnectionProvider::Google =>
                GoogleDrive::new(source, connection, http)
                    .map(|drive| Box::new(drive) as Box<dyn Drive>),
            ConnectionProvider::Dropbox =>
                DropboxFiles::new(source, connection, http)
                    .map(|drive| Box::new(drive) as Box<dyn Drive>),
            ConnectionProvider::Microsoft =>
                OneDrive::new(source, connection, http)
                    .map(|drive| Box::new(drive) as Box<dyn Drive>),
            _ => return Err(helpers::UNREACHED.to_owned()),
        };
        let drive = drive.map_err(|e| e.to_string())?;
        Ok(Opened {
            name,
            provider,
            drive,
        })
    }
}

impl Opened {
    /// The words for `error`, from this drive.
    fn failed(&self) -> impl Fn(ApiError) -> String + '_ {
        helpers::failed(Grant::Files, &self.name)
    }

    /// The item at `id`, which the model gave.
    async fn item(&self, id: &str) -> Result<Item, String> {
        let id = cloud::id(id, "id")?;
        self.drive.item(id).await.map_err(self.failed())
    }

    /// An answer's start: the account, and its drive by name.
    fn answer(&self) -> Value {
        let drive = cloud::drive_name(self.provider);
        json!({ "account": self.name, "drive": drive })
    }
}

// --- Finding --- //

impl SearchFiles {
    async fn search(&self, input: Value) -> Result<String, String> {
        let input = args::read::<SearchInput>(self, &input)?;
        let query = input.query.trim();
        let count = query.chars().count();
        if count == 0 || count > MAX_QUERY {
            return Err(format!(
                "`query` is the words to find, at most {MAX_QUERY} characters"
            ));
        }
        let page = cloud::page(input.page.as_deref())?;
        let opened = self.0.drive(input.account.as_deref(), None)?;
        let found = opened.drive.search(query, page).await;
        let found = found.map_err(opened.failed())?;
        Ok(cloud::listed(opened.answer(), found).to_string())
    }
}

#[async_trait]
impl Tool for SearchFiles {
    fn name(&self) -> &str {
        "search_cloud_files"
    }

    fn description(&self) -> &str {
        "Search the user's cloud files, at Google Drive, Dropbox or \
         OneDrive, for words in a name or, where the provider indexes it, \
         the content. Returns each item's id, name, kind, size, when it \
         changed and its folder, and `next` while there are more."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "account": helpers::account(),
                "query": {
                    "type": "string",
                    "description": "The words to find.",
                },
                "page": cloud::page_schema(),
            },
            "required": ["query"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Search the user's cloud files")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn ready(&self) {
        self.0.source.ready().await
    }

    async fn run(
        &self,
        input: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.search(input).await.map_err(ToolError::Failed)
    }
}

impl ListFolder {
    async fn list(&self, input: Value) -> Result<String, String> {
        let input = args::read::<ListInput>(self, &input)?;
        let folder = input.folder.as_deref();
        let folder = folder.map(|id| cloud::id(id, "folder")).transpose()?;
        let page = cloud::page(input.page.as_deref())?;
        let opened = self.0.drive(input.account.as_deref(), None)?;
        let listed = opened.drive.list(folder, page).await;
        let listed = listed.map_err(opened.failed())?;
        Ok(cloud::listed(opened.answer(), listed).to_string())
    }
}

#[async_trait]
impl Tool for ListFolder {
    fn name(&self) -> &str {
        "list_cloud_folder"
    }

    fn description(&self) -> &str {
        "List a folder of the user's cloud files, at Google Drive, Dropbox \
         or OneDrive: the top folder if none is given. Returns each item's \
         id, name, kind, size and when it changed, and `next` while there \
         are more."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "account": helpers::account(),
                "folder": {
                    "type": "string",
                    "description": "The folder's id, from a search or a \
                                    list; the top folder if omitted.",
                },
                "page": cloud::page_schema(),
            },
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("List a folder of the user's cloud files")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn ready(&self) {
        self.0.source.ready().await
    }

    async fn run(
        &self,
        input: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.list(input).await.map_err(ToolError::Failed)
    }
}

// --- Reading and saving --- //

impl ReadFile {
    async fn read(&self, input: Value) -> Result<String, String> {
        let input = args::read::<ReadInput>(self, &input)?;
        let opened = self.0.drive(input.account.as_deref(), None)?;
        let item = opened.item(&input.id).await?;
        let mut answer = opened.answer();
        answer["file"] = cloud::item(&item);

        // Only text is read: a document's text export, or a text file.
        let readable = match &item.kind {
            Kind::Folder =>
                return Err(
                    "That is a folder: list it with list_cloud_folder".into()
                ),
            Kind::Document(document) => matches!(
                document,
                Document::Text | Document::Spreadsheet | Document::Presentation
            ),
            Kind::File { media_type } =>
                cloud::is_text(media_type.as_deref(), &item.name),
        };
        let unreadable = "It isn't text, so it can't be read here: save it \
                          with save_cloud_file and open it with a program on \
                          the computer";
        if !readable {
            answer["note"] = json!(unreadable);
            return Ok(answer.to_string());
        }

        let fetched = opened.drive.fetch(&item, Purpose::Read, MAX_READ).await;
        let fetched = fetched.map_err(|error| match error {
            FetchError::TooLarge { .. } => format!(
                "It is more than the {MAX_READ} bytes that read_cloud_file \
                 reads: save it with save_cloud_file and read it on the \
                 computer"
            ),
            error => cloud::unfetched(&opened, error),
        })?;
        match String::from_utf8(fetched.data) {
            Ok(text) if !text.contains('\0') =>
                answer["text"] = frame::long(&text),
            _ => answer["note"] = json!(unreadable),
        }
        if item.kind == Kind::Document(Document::Spreadsheet) {
            answer["note"] = json!(
                "This is its first sheet alone, as CSV: save it with \
                 save_cloud_file for every sheet"
            );
        }
        Ok(answer.to_string())
    }
}

#[async_trait]
impl Tool for ReadFile {
    fn name(&self) -> &str {
        "read_cloud_file"
    }

    fn description(&self) -> &str {
        "Read one of the user's cloud files as text: a text file as it is, \
         a Google Doc as Markdown, a Google Sheet's first sheet as CSV, and \
         Google Slides as plain text. Of any other file it gives the kind \
         and size, to save with save_cloud_file instead. It reads files of \
         at most 1 MiB, and a search or a list gives a file's `size` in \
         bytes where the service tells it. Save a larger file to the \
         computer with `save_cloud_file`."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "account": helpers::account(),
                "id": cloud::id_schema(),
            },
            "required": ["id"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Read one of the user's cloud files")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn ready(&self) {
        self.0.source.ready().await
    }

    async fn run(
        &self,
        input: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.read(input).await.map_err(ToolError::Failed)
    }
}

impl SaveFile {
    async fn save(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let failed = |why: String| ToolError::Failed(why);
        let input = args::read::<SaveInput>(self, &input).map_err(failed)?;
        let opened = self
            .0
            .drive(input.account.as_deref(), cx.bound())
            .map_err(failed)?;
        let item = opened.item(&input.id).await.map_err(failed)?;
        let computer = cx.computer().await?;

        // As save_attachment does, and with the same gap: a file made
        // between this check and the write is replaced.
        let shown = &input.path;
        let path = agent_tools::model_path(shown);
        match computer.read(path, Some(0..0)).await {
            Err(ComputerError::NotFound(_)) => (),
            Ok(_) =>
                return Err(failed(format!(
                    "Nothing was saved: {shown} exists already. Save to a \
                     path where nothing is"
                ))),
            Err(error) => return Err(error.into()),
        }
        let fetched = opened.drive.fetch(&item, Purpose::Save, MAX_WRITE).await;
        let fetched = fetched.map_err(|error| match error {
            FetchError::TooLarge { size } => {
                let size = size.map(|size| format!(" ({size} bytes)"));
                let size = size.unwrap_or_default();
                failed(format!(
                    "It is more than the {MAX_WRITE} bytes{size} that \
                     save_cloud_file saves"
                ))
            }
            error => failed(cloud::unfetched(&opened, error)),
        })?;
        computer.write(path, &fetched.data).await?;

        let mut answer = opened.answer();
        answer["saved"] = json!(shown);
        answer["file"] = cloud::item(&item);
        answer["size"] = json!(fetched.data.len());
        if let Some(format) = fetched.export {
            answer["format"] = json!(format);
        }
        Ok(answer.to_string())
    }
}

#[async_trait]
impl Tool for SaveFile {
    fn name(&self) -> &str {
        "save_cloud_file"
    }

    fn description(&self) -> &str {
        "Save one of the user's cloud files to a file on the computer, to \
         open with a program: a file as it is, and a Google Doc, Sheet or \
         Slides as .docx, .xlsx or .pptx, a Drawing as .pdf. It never \
         replaces a file. Returns the path, the format of a Google \
         document, and the size in bytes."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "account": helpers::account(),
                "id": cloud::id_schema(),
                "path": {
                    "type": "string",
                    "description": "Where to save it, a path where nothing \
                                    is (relative or absolute).",
                },
            },
            "required": ["id", "path"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Save one of the user's cloud files to a file")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    /// It writes a file, so it asks as `write` does.
    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        helpers::changes(mode)
    }

    fn needs_computer(&self) -> bool {
        true
    }

    async fn ready(&self) {
        self.0.source.ready().await
    }

    async fn bind(
        &self,
        input: &Value,
        _: &dyn Computer,
        _: Option<NodeId>,
        _: Option<&str>,
    ) -> Result<Bound, ToolError> {
        let id = self.0.bind_account(Grant::Files, input)?;
        Ok(helpers::bound_account(id, Map::new()).into())
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.save(input, cx).await
    }
}

// --- Adding --- //

impl UploadFile {
    async fn upload(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let failed = |why: String| ToolError::Failed(why);
        let input = args::read::<UploadInput>(self, &input).map_err(failed)?;
        let opened = self
            .0
            .drive(input.account.as_deref(), cx.bound())
            .map_err(failed)?;
        let folder = input.folder.as_deref();
        let folder = folder.map(|id| cloud::id(id, "folder")).transpose();
        let folder = folder.map_err(failed)?;
        let computer = cx.computer().await?;
        let (own, data) = Self::file(computer, &input.path).await?;
        let convert = input.convert.unwrap_or(false);
        // A document's name has no extension, unless one is asked for.
        let default = match Path::new(&own).file_stem() {
            Some(stem) if convert => stem.to_str().unwrap_or(&own),
            _ => &own,
        };
        let name = cloud::name(input.name.as_deref().unwrap_or(default))
            .map_err(failed)?;

        // The file must be as it was when the approval, if any, was asked.
        if let Some(asked) = cx.bound()
            && asked["file"] != helpers::bound(&data)
        {
            let shown = &input.path;
            return Err(failed(format!(
                "{shown} changed after the approval was asked. Ask again."
            )));
        }

        let uploaded = match convert {
            true => opened.drive.convert(folder, name, &own, &data).await,
            false => opened.drive.upload(folder, name, &data).await,
        };
        let uploaded = uploaded.map_err(|e| failed(opened.failed()(e)))?;
        let mut detail = opened.answer();
        detail["name"] = json!(name);
        detail["size"] = json!(data.len());
        if let Wrote::Done(item) = &uploaded
            && cloud::is_id(&item.id)
        {
            detail["id"] = json!(item.id);
        }
        let (done, maybe) = match convert {
            true => ("Created a document", "May have created a document"),
            false => ("Uploaded a file", "May have uploaded a file"),
        };
        helpers::effect(cx, &uploaded, done, maybe, detail);

        let drive = cloud::drive_name(opened.provider);
        let mut answer = opened.answer();
        match uploaded {
            Wrote::Done(item) => {
                answer["uploaded"] = cloud::item(&item);
                let notes = [
                    (!cloud::is_id(&item.id)).then(|| {
                        format!(
                            "{drive} gave no usable id for it: list its \
                             folder with list_cloud_folder to find it"
                        )
                    }),
                    opened.drive.app_folder_only().then(|| {
                        format!(
                            "{drive} lets lexe.bot add files to its own \
                             folder alone, so the file is there, in the \
                             folder it names"
                        )
                    }),
                    opened.drive.same_names().then(|| {
                        format!(
                            "{drive} lets a folder hold two files of one \
                             name, so a file of this name there already is \
                             kept beside the new one"
                        )
                    }),
                ];
                let notes = notes.into_iter().flatten().collect::<Vec<_>>();
                if !notes.is_empty() {
                    answer["note"] = json!(notes.join(". "));
                }
            }
            Wrote::Unread =>
                answer["note"] = json!(
                    "The file was uploaded, but the answer couldn't be read, \
                     so its id is unknown"
                ),
            Wrote::Unanswered =>
                return Err(failed(helpers::unanswered(
                    "the file may have been uploaded",
                    &format!(
                        "list its folder with list_cloud_folder ({drive})"
                    ),
                ))),
        }
        Ok(answer.to_string())
    }

    /// The file at `shown` on `computer`, by its name and bytes.
    async fn file(
        computer: &dyn Computer,
        shown: &str,
    ) -> Result<(String, Vec<u8>), ToolError> {
        let file =
            helpers::regular(computer, shown, ("upload", "uploaded")).await?;
        let too_large = |size: u64| {
            Err(ToolError::Failed(format!(
                "{shown} is {size} bytes, more than the {MAX_UPLOAD} (20 MiB) \
                 that upload_cloud_file sends"
            )))
        };
        if file.size > MAX_UPLOAD {
            return too_large(file.size);
        }
        // The file may have grown since, so the read stops past the bound.
        let read = computer.read(&file.path, Some(0..MAX_UPLOAD + 1)).await?;
        if read.size > MAX_UPLOAD {
            return too_large(read.size);
        }
        Ok((file.name, read.data))
    }
}

#[async_trait]
impl Tool for UploadFile {
    fn name(&self) -> &str {
        "upload_cloud_file"
    }

    fn description(&self) -> &str {
        "Upload a file on the computer to the user's cloud files, at Google \
         Drive, Dropbox or OneDrive, as a new file of at most 20 MiB. Only \
         at Dropbox can the file go into a folder you name. At Google Drive \
         it goes to the top folder, and at OneDrive to lexe.bot's own \
         folder: a `folder` given there is refused. It never replaces a \
         file: where the folder has one of that name already, Dropbox and \
         OneDrive refuse and Google Drive keeps both. With `convert`, Google \
         Drive makes a Google Doc, Sheet or Slides of it, which the user can \
         edit there. Returns the new file's id, name and folder."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "account": helpers::account(),
                "path": {
                    "type": "string",
                    "description": "The file to upload (relative or \
                                    absolute).",
                },
                "folder": {
                    "type": "string",
                    "description": "Dropbox only: the `id` of a folder, from \
                                    a search or a list. The top folder if \
                                    omitted.",
                },
                "name": {
                    "type": "string",
                    "description": "The new file's name; the file's own if \
                                    omitted.",
                },
                "convert": {
                    "type": "boolean",
                    "description": "Google Drive alone: true to make a \
                                    Google Doc from a docx, odt, rtf, html, \
                                    md or txt file, a Google Sheet from an \
                                    xlsx, ods, csv or tsv file, or Google \
                                    Slides from a pptx or odp file. False \
                                    if omitted, which keeps the file as it \
                                    is.",
                },
            },
            "required": ["path"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Upload a file to the user's cloud files")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    /// It adds a file to the user's, so it asks as `write` does; its
    /// approval is bound to the file's size and SHA-256.
    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        helpers::changes(mode)
    }

    fn needs_computer(&self) -> bool {
        true
    }

    async fn ready(&self) {
        self.0.source.ready().await
    }

    async fn bind(
        &self,
        input: &Value,
        computer: &dyn Computer,
        _: Option<NodeId>,
        _: Option<&str>,
    ) -> Result<Bound, ToolError> {
        let id = self.0.bind_account(Grant::Files, input)?;
        let input = args::read::<UploadInput>(self, input)
            .map_err(ToolError::Failed)?;
        computer.ready().await?;
        let (_, data) = Self::file(computer, &input.path).await?;
        let details =
            Map::from_iter([("file".to_owned(), helpers::bound(&data))]);
        Ok(helpers::bound_account(id, details).into())
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.upload(input, cx).await
    }
}

mod cloud {
    use super::*;

    /// The media types of text, besides `text/*`.
    const TEXT_TYPES: &[&str] = &[
        "application/json",
        "application/xml",
        "application/javascript",
        "application/x-yaml",
        "application/yaml",
        "application/toml",
        "application/x-sh",
        "application/sql",
    ];
    /// The extensions of text files, for a provider that gives no media
    /// type, or a generic one.
    const TEXT_EXTENSIONS: &[&str] = &[
        "txt", "md", "markdown", "csv", "tsv", "json", "xml", "yaml", "yml",
        "toml", "ini", "log", "html", "htm", "css", "js", "ts", "py", "rs",
        "sh", "sql", "tex", "srt", "vtt", "ics", "vcf",
    ];

    /// The drive's name, as the user knows it.
    pub(super) fn drive_name(provider: ConnectionProvider) -> &'static str {
        provider.drive().unwrap_or("cloud files")
    }

    /// `id`, the model's `field`, if it is an id: printable ASCII.
    pub(super) fn id<'a>(id: &'a str, field: &str) -> Result<&'a str, String> {
        let id = id.trim();
        match is_id(id) {
            true => Ok(id),
            false => Err(format!(
                "`{field}` is an id from search_cloud_files or \
                 list_cloud_folder"
            )),
        }
    }

    pub(super) fn is_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= MAX_ID
            && id.bytes().all(|b| b.is_ascii_graphic())
    }

    /// `page`, the `next` of a call before, if it is one.
    pub(super) fn page(page: Option<&str>) -> Result<Option<&str>, String> {
        let Some(page) = page.map(str::trim) else {
            return Ok(None);
        };
        let is_page = !page.is_empty()
            && page.len() <= MAX_PAGE
            && page.bytes().all(|b| b.is_ascii_graphic());
        match is_page {
            true => Ok(Some(page)),
            false => Err("`page` is the `next` of the call before".into()),
        }
    }

    /// `name`, a new file's, if the providers take it as a name alone.
    pub(super) fn name(name: &str) -> Result<&str, String> {
        let name = name.trim();
        let count = name.chars().count();
        let bad = |c: char| matches!(c, '/' | '\\') || is_hidden(c);
        if count == 0 || count > MAX_NAME || name == "." || name == ".." {
            return Err(format!(
                "`name` is a file's name, of 1 to {MAX_NAME} characters"
            ));
        }
        if name.chars().any(bad) {
            return Err("`name` is a name alone: no slash, and no control or \
                 direction characters"
                .into());
        }
        Ok(name)
    }

    /// Whether `c` changes how text shows without showing itself: a
    /// control character, or one that sets the direction of text.
    fn is_hidden(c: char) -> bool {
        c.is_control()
            || matches!(
                c,
                '\u{061c}'
                    | '\u{200e}'
                    | '\u{200f}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{2066}'..='\u{2069}'
            )
    }

    /// `text`, a provider's, without what [`is_hidden`] finds, and framed.
    fn framed(text: &str) -> Value {
        let text = text.chars().filter(|c| !is_hidden(*c));
        untrusted::short(&text.collect::<String>())
    }

    /// `answer` with `page`'s items, and where the next page is.
    pub(super) fn listed(mut answer: Value, page: Page) -> Value {
        // An item whose id isn't one couldn't be named again, so it is left
        // out.
        // A provider that answers more than a page is cut to one.
        let items = page.items.iter().filter(|item| is_id(&item.id));
        let items = items.take(PAGE).map(item).collect::<Vec<_>>();
        answer["items"] = json!(items);
        if let Some(next) = page.next.filter(|next| {
            next.len() <= MAX_PAGE && next.bytes().all(|b| b.is_ascii_graphic())
        }) {
            answer["next"] = json!(next);
        }
        answer
    }

    /// What the model sees of `item`.
    pub(super) fn item(item: &Item) -> Value {
        let kind = match &item.kind {
            Kind::Folder => "folder",
            Kind::File { .. } => "file",
            Kind::Document(document) => document.word(),
        };
        let mut shown = json!({
            "name": framed(&item.name),
            "kind": kind,
        });
        // An id that isn't one couldn't be named again, so it is left out.
        if is_id(&item.id) {
            shown["id"] = json!(item.id);
        }
        if let Kind::File {
            media_type: Some(media_type),
        } = &item.kind
        {
            shown["type"] = framed(media_type);
        }
        if let Some(size) = item.size {
            shown["size"] = json!(size);
        }
        if let Some(modified) = item.modified {
            shown["modified"] = json!(modified.to_string());
        }
        if let Some(place) = &item.place {
            shown["folder"] = framed(place);
        }
        shown
    }

    /// Whether a file of `media_type`, if known, named `name`, is text.
    pub(super) fn is_text(media_type: Option<&str>, name: &str) -> bool {
        let media_type = media_type.map(|t| {
            let t = t.split(';').next().unwrap_or(t);
            t.trim().to_ascii_lowercase()
        });
        match media_type.as_deref() {
            Some(t) if t.starts_with("text/") || TEXT_TYPES.contains(&t) =>
                true,
            None | Some("application/octet-stream") => {
                let extension = name.rsplit_once('.').map(|(_, e)| e);
                let extension = extension.map(str::to_ascii_lowercase);
                extension.is_some_and(|e| TEXT_EXTENSIONS.contains(&&*e))
            }
            Some(_) => false,
        }
    }

    /// The words for a fetch from `opened` that failed for `error`, other
    /// than its size.
    pub(super) fn unfetched(opened: &Opened, error: FetchError) -> String {
        match error {
            FetchError::Api(error) => opened.failed()(error),
            FetchError::Unfetchable =>
                "Its provider gives no copy of it that can be read or saved"
                    .to_owned(),
            FetchError::TooLarge { .. } => "It is too large".to_owned(),
        }
    }

    pub(super) fn id_schema() -> Value {
        json!({
            "type": "string",
            "description": "The file's id, from search_cloud_files or \
                            list_cloud_folder.",
        })
    }

    pub(super) fn page_schema() -> Value {
        json!({
            "type": "string",
            "description": "The `next` of the call before, for the page after \
                            it.",
        })
    }
}

#[cfg(test)]
mod test;
