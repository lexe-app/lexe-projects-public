//! The cloud file tools over the fakes of Google, Dropbox and Microsoft,
//! each run alone. What holds of every provider is tested over each.

use std::{path::Path, sync::Arc};

use lexe_bot_agent::{
    computer::Computer,
    test_utils::{MemoryComputer, RecordingSink},
    tools::{Tool, ToolContext, ToolError},
};
use lexe_bot_core::{
    ids::{ConnectionId, HomeId, NodeId},
    log::{Connection, ConnectionProvider, ConnectionState, Grant},
    session::ComputerState,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::SysRng;
use serde_json::{Value, json};

use super::MAX_READ;
use crate::{
    connections::tools::tools,
    test_utils::{
        connections::FakeConnections,
        dropbox::{DropboxAccount, FakeDropbox},
        google::{FakeGoogle, GoogleAccount},
        microsoft::{FakeMicrosoft, MicrosoftAccount},
    },
};

/// The scopes of the `files` grant, at each provider.
const DRIVE: &[&str] = &[
    "https://www.googleapis.com/auth/drive.readonly",
    "https://www.googleapis.com/auth/drive.file",
];
const DROPBOX: &[&str] = &[
    "account_info.read",
    "files.metadata.read",
    "files.content.read",
    "files.content.write",
];
const ONEDRIVE: &[&str] = &["Files.Read", "Files.ReadWrite.AppFolder"];
const FOLDER: &str = "application/vnd.google-apps.folder";
const DOC: &str = "application/vnd.google-apps.document";
const SHEET: &str = "application/vnd.google-apps.spreadsheet";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0 a tram";
const PROVIDERS: [ConnectionProvider; 3] = [
    ConnectionProvider::Google,
    ConnectionProvider::Dropbox,
    ConnectionProvider::Microsoft,
];

/// A fake provider with Ada's account there, connected, and the tools.
struct World {
    fake: Fake,
    tools: Vec<Arc<dyn Tool>>,
}

enum Fake {
    Google(FakeGoogle, GoogleAccount),
    Dropbox(FakeDropbox, DropboxAccount),
    Microsoft(FakeMicrosoft, MicrosoftAccount),
}

impl World {
    /// Ada's account at `provider`, its connection granting `grants`.
    async fn ada_at(provider: ConnectionProvider, grants: &[Grant]) -> Self {
        let (fake, api, token) = match provider {
            ConnectionProvider::Google => {
                let google = FakeGoogle::start().await;
                let ada = GoogleAccount::new("100", "ada@example.com");
                google.grant(&ada, DRIVE);
                let token = google.access_token(&ada);
                let api = format!("{}/google", google.url);
                (Fake::Google(google, ada), api, token)
            }
            ConnectionProvider::Dropbox => {
                let dropbox = FakeDropbox::start().await;
                let ada = DropboxAccount::new("dbid:ada", "ada@example.com");
                let token = dropbox.access_token(&ada, DROPBOX);
                let api = format!("{}/dropbox", dropbox.url);
                (Fake::Dropbox(dropbox, ada), api, token)
            }
            ConnectionProvider::Microsoft => {
                let microsoft = FakeMicrosoft::start().await;
                let ada = MicrosoftAccount::personal("ada", "ada@example.com");
                microsoft.grant(&ada, ONEDRIVE);
                let token = microsoft.access_token(&ada);
                let api = format!("{}/microsoft", microsoft.url);
                (Fake::Microsoft(microsoft, ada), api, token)
            }
            provider => panic!("No fake of {provider:?}"),
        };
        let connections = Arc::new(FakeConnections::new(&api));
        let connection = Connection {
            id: ConnectionId::from_rng(&mut SysRng::new()),
            home: HomeId::from_array([1; 16]),
            provider,
            address: "ada@example.com".to_owned(),
            grants: grants.to_vec(),
            state: ConnectionState::Connected,
        };
        connections.add(connection, Ok(token));
        let tools = tools(connections);
        Self { fake, tools }
    }

    /// Adds a file of `media_type` at `path`, `/name` or `/folder/name`,
    /// with its folder, returning its id.
    fn add(&self, path: &str, media_type: &str, data: &[u8]) -> String {
        match &self.fake {
            Fake::Google(google, ada) => {
                let path = path.trim_start_matches('/');
                let (folder, name) =
                    path.rsplit_once('/').unwrap_or(("", path));
                let parent = match folder {
                    "" => "root".to_owned(),
                    folder => {
                        let files = google.drive_files(ada);
                        let found =
                            files.iter().find(|file| file.name == folder);
                        match found {
                            Some(found) => found.id.clone(),
                            None => google.add_drive_file(
                                ada, "root", folder, FOLDER, b"",
                            ),
                        }
                    }
                };
                google.add_drive_file(ada, &parent, name, media_type, data)
            }
            Fake::Dropbox(dropbox, ada) => dropbox.add_file(ada, path, data),
            Fake::Microsoft(microsoft, ada) =>
                microsoft.add_drive_file(ada, path, media_type, data),
        }
    }

    /// Each call to the provider so far.
    fn calls(&self) -> Vec<String> {
        match &self.fake {
            Fake::Google(google, _) => google.calls(),
            Fake::Dropbox(dropbox, _) => dropbox.calls(),
            Fake::Microsoft(microsoft, _) => microsoft
                .calls()
                .into_iter()
                .map(|call| format!("{} {}", call.method, call.path))
                .collect(),
        }
    }

    /// Runs tool `name` alone, with `input`: its result's JSON, or why it
    /// failed.
    async fn run(&self, name: &str, input: Value) -> Result<Value, String> {
        let computer = MemoryComputer::new(ComputerState::Ready);
        self.run_on(&computer, name, input).await
    }

    /// As [`Self::run`], on `computer`.
    async fn run_on(
        &self,
        computer: &MemoryComputer,
        name: &str,
        input: Value,
    ) -> Result<Value, String> {
        self.run_recording(computer, name, input).await.0
    }

    /// As [`Self::run_on`], with the detail of each effect it records.
    async fn run_recording(
        &self,
        computer: &MemoryComputer,
        name: &str,
        input: Value,
    ) -> (Result<Value, String>, Vec<Value>) {
        let tool = self.tools.iter().find(|tool| tool.name() == name);
        let mut sink = RecordingSink::default();
        let item = NodeId::from_array([1; 16]);
        let mut cx = ToolContext::new(computer, &mut sink, item);
        let result = match tool.unwrap().run(input, &mut cx).await {
            Ok(output) => Ok(serde_json::from_str(&output).unwrap()),
            Err(ToolError::Failed(why)) => Err(why),
            Err(error) => panic!("{error}"),
        };
        let details = cx.effects().iter().map(|(_, detail)| detail.clone());
        (result, details.collect())
    }
}

/// The names of a page's items, as framed.
fn names(page: &Value) -> Vec<&str> {
    let items = page["items"].as_array().unwrap().iter();
    items
        .map(|item| item["name"]["untrusted"].as_str().unwrap())
        .collect()
}

/// A file is found, its folder listed, and it is read as text or saved to
/// the computer, never over a file there; one that isn't text is for
/// saving alone.
#[tokio::test]
async fn files_are_found_listed_read_and_saved() {
    for provider in PROVIDERS {
        let world = World::ada_at(provider, &[Grant::Files]).await;
        let text = "Lisbon, 3 nights";
        let lisbon =
            world.add("/Trips/Lisbon.txt", "text/plain", text.as_bytes());
        let tram = world.add("/Trips/Tram.jpg", "image/jpeg", JPEG);

        let input = json!({ "query": "Lisbon" });
        let found = world.run("search_cloud_files", input).await.unwrap();
        assert_eq!(found["account"], "ada@example.com");
        assert_eq!(names(&found), ["Lisbon.txt"]);
        assert_eq!(found["items"][0]["id"], json!(lisbon));

        let top = world.run("list_cloud_folder", json!({})).await.unwrap();
        assert_eq!(names(&top), ["Trips"]);
        assert_eq!(top["items"][0]["kind"], "folder");
        let trips = json!({ "folder": top["items"][0]["id"] });
        let listed = world.run("list_cloud_folder", trips).await.unwrap();
        assert_eq!(names(&listed), ["Lisbon.txt", "Tram.jpg"]);

        let read = world.run("read_cloud_file", json!({ "id": lisbon })).await;
        assert_eq!(read.unwrap()["text"], json!({ "untrusted": text }));
        let read = world.run("read_cloud_file", json!({ "id": tram })).await;
        let read = read.unwrap();
        assert_eq!(read.get("text"), None);
        let note = read["note"].as_str().unwrap();
        assert!(note.contains("save it with save_cloud_file"), "{note}");

        let computer = MemoryComputer::new(ComputerState::Ready);
        let input = json!({ "id": tram, "path": "pics/tram.jpg" });
        let save = |input| world.run_on(&computer, "save_cloud_file", input);
        let saved = save(input.clone()).await.unwrap();
        assert_eq!(saved["saved"], "pics/tram.jpg");
        assert_eq!(saved["size"], JPEG.len());
        assert_eq!(computer.file("pics/tram.jpg").unwrap(), JPEG);
        let again = save(input).await.unwrap_err();
        assert!(again.contains("exists already"), "{again}");
    }
}

/// A Google document is read as its text export and saved as an office
/// file. A sheet is read as its first sheet alone, which the answer says.
#[tokio::test]
async fn a_google_document_goes_by_its_exports() {
    let world =
        World::ada_at(ConnectionProvider::Google, &[Grant::Files]).await;
    let doc = world.add("/Plan", DOC, b"# Plan");
    let sheet = world.add("/Budget", SHEET, b"a,b");

    let read = world.run("read_cloud_file", json!({ "id": doc })).await;
    let read = read.unwrap();
    assert_eq!(read["file"]["kind"], "document");
    assert_eq!(read["text"], json!({ "untrusted": "# Plan" }));
    let read = world.run("read_cloud_file", json!({ "id": sheet })).await;
    let read = read.unwrap();
    assert_eq!(read["text"], json!({ "untrusted": "a,b" }));
    let note = read["note"].as_str().unwrap();
    assert!(note.contains("first sheet alone"), "{note}");

    let computer = MemoryComputer::new(ComputerState::Ready);
    let input = json!({ "id": doc, "path": "plan.docx" });
    let saved = world.run_on(&computer, "save_cloud_file", input).await;
    assert_eq!(saved.unwrap()["format"], "docx");
    assert_eq!(computer.file("plan.docx").unwrap(), b"# Plan");
}

/// A file larger than read_cloud_file reads is refused before its content
/// is fetched, as the provider states its size. A document, which states
/// none, is cut off at the most.
#[tokio::test]
async fn a_read_is_bounded() {
    let large = vec![b'a'; usize::try_from(MAX_READ).unwrap() + 1];
    let too_large = "more than the 1048576 bytes that read_cloud_file reads";
    for provider in PROVIDERS {
        let world = World::ada_at(provider, &[Grant::Files]).await;
        let id = world.add("/Large.txt", "text/plain", &large);
        let before = world.calls().len();
        let why = world.run("read_cloud_file", json!({ "id": id })).await;
        let why = why.unwrap_err();
        assert!(why.contains(too_large), "{why}");
        assert_eq!(world.calls().len(), before + 1, "The item's alone");
    }

    let world =
        World::ada_at(ConnectionProvider::Google, &[Grant::Files]).await;
    let doc = world.add("/Long", DOC, &large);
    let why = world.run("read_cloud_file", json!({ "id": doc })).await;
    let why = why.unwrap_err();
    assert!(why.contains(too_large), "{why}");
}

/// An upload adds a new file and never replaces one: Dropbox refuses a
/// name already there, and Google Drive keeps both, saying so.
#[tokio::test]
async fn an_upload_adds_a_file() {
    let computer = MemoryComputer::new(ComputerState::Ready);
    computer.write(Path::new("cv.txt"), b"cv").await.unwrap();
    for provider in PROVIDERS {
        let world = World::ada_at(provider, &[Grant::Files]).await;
        let input = json!({ "path": "cv.txt", "name": "Résumé.txt" });
        let upload =
            |input| world.run_on(&computer, "upload_cloud_file", input);
        let uploaded = upload(input.clone()).await.unwrap();
        let name = &uploaded["uploaded"]["name"];
        assert_eq!(name, &json!({ "untrusted": "Résumé.txt" }));
        let again = upload(input).await;
        match provider {
            ConnectionProvider::Google => {
                let again = again.unwrap();
                let note = again["note"].as_str().unwrap();
                assert!(note.contains("two files of one name"), "{note}");
            }
            _ => {
                let why = again.unwrap_err();
                assert!(why.contains("already there"), "{why}");
            }
        }
    }
}

/// An upload that converts makes a Google document, named as the file but for
/// its extension; a format that Drive makes none from adds nothing, as does a
/// provider that keeps no documents.
#[tokio::test]
async fn a_converted_upload_adds_a_document() {
    let computer = MemoryComputer::new(ComputerState::Ready);
    for file in ["Trip plan.md", "photo.jpg"] {
        computer.write(Path::new(file), b"# Trip").await.unwrap();
    }
    for provider in PROVIDERS {
        let world = World::ada_at(provider, &[Grant::Files]).await;
        let convert = |path: &str| {
            let input = json!({ "path": path, "convert": true });
            world.run_recording(&computer, "upload_cloud_file", input)
        };
        let (made, effects) = convert("Trip plan.md").await;
        if provider != ConnectionProvider::Google {
            let why = made.unwrap_err();
            assert!(why.contains("leave out `convert`"), "{why}");
            assert!(effects.is_empty());
            continue;
        }
        let made = made.unwrap();
        let name = &made["uploaded"]["name"];
        assert_eq!(name, &json!({ "untrusted": "Trip plan" }));
        assert_eq!(made["uploaded"]["kind"], "document");
        assert_eq!(effects.len(), 1);

        let (refused, effects) = convert("photo.jpg").await;
        let why = refused.unwrap_err();
        assert!(why.contains("by its extension"), "{why}");
        assert!(effects.is_empty());
    }
}

/// An upload whose answer gives an id that isn't one, too long or with a
/// direction mark in it, still says the file was uploaded, but shows no
/// id, and says to list its folder for it; its effect records none.
#[tokio::test]
async fn an_upload_answered_with_no_usable_id_shows_none() {
    let computer = MemoryComputer::new(ComputerState::Ready);
    computer.write(Path::new("cv.txt"), b"cv").await.unwrap();
    let dropbox = ConnectionProvider::Dropbox;
    let world = World::ada_at(dropbox, &[Grant::Files]).await;
    let Fake::Dropbox(fake, _) = &world.fake else {
        unreachable!()
    };
    let ids = ["a".repeat(500_000), "id:ab\u{202e}cd".to_owned()];
    for (i, id) in ids.iter().enumerate() {
        fake.answer_upload_id(id);
        let input = json!({ "path": "cv.txt", "name": format!("cv{i}.txt") });
        let (uploaded, details) = world
            .run_recording(&computer, "upload_cloud_file", input)
            .await;
        let uploaded = uploaded.unwrap();
        let name = &uploaded["uploaded"]["name"];
        assert_eq!(name, &json!({ "untrusted": format!("cv{i}.txt") }));
        assert_eq!(uploaded["uploaded"].get("id"), None, "{i}");
        let note = uploaded["note"].as_str().unwrap();
        assert!(note.contains("no usable id"), "{note}");
        assert!(note.contains("list_cloud_folder"), "{note}");
        assert_eq!(details.len(), 1);
        assert_eq!(details[0].get("id"), None, "{i}");
    }
}

/// Google Drive's refusal of a folder that the grant may not write into
/// says so, and that the top of the drive is open.
#[tokio::test]
async fn a_folder_drive_refuses_is_said_so() {
    let world =
        World::ada_at(ConnectionProvider::Google, &[Grant::Files]).await;
    let Fake::Google(google, ada) = &world.fake else {
        unreachable!()
    };
    let taxes = google.add_drive_file(ada, "root", "Taxes", FOLDER, b"");
    google.refuse_uploads_into(&taxes);
    let computer = MemoryComputer::new(ComputerState::Ready);
    computer.write(Path::new("cv.txt"), b"cv").await.unwrap();

    let input = json!({ "path": "cv.txt", "folder": taxes });
    let why = world.run_on(&computer, "upload_cloud_file", input).await;
    let why = why.unwrap_err();
    assert!(
        why.contains("refused to add the file to that folder"),
        "{why}"
    );
    assert!(why.contains("leave out `folder`"), "{why}");
    let added = google.drive_files(ada).into_iter();
    assert!(added.filter(|file| file.name == "cv.txt").count() == 0);
}

/// What a provider names reaches the model cleaned and cut: a name loses
/// its control and direction characters, and a huge one is cut.
#[tokio::test]
async fn a_providers_names_are_cleaned_and_cut() {
    let world =
        World::ada_at(ConnectionProvider::Dropbox, &[Grant::Files]).await;
    world.add("/Bad\u{7}\u{202e}gpj.exe", "", b"x");
    world.add(&format!("/{}.txt", "n".repeat(5000)), "", b"x");

    let top = world.run("list_cloud_folder", json!({})).await.unwrap();
    let items = top["items"].as_array().unwrap();
    assert_eq!(items[0]["name"], json!({ "untrusted": "Badgpj.exe" }));
    let huge = items[1]["name"].to_string();
    assert!(huge.len() < 1000, "{huge}");
}

/// The tools reach only a connection that grants files.
#[tokio::test]
async fn mail_alone_reaches_no_files() {
    let world = World::ada_at(ConnectionProvider::Google, &[Grant::Mail]).await;
    let input = json!({ "query": "Lisbon" });
    let why = world.run("search_cloud_files", input).await.unwrap_err();
    assert!(why.contains("offer_connection"), "{why}");
}
