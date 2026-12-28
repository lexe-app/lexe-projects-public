//! The copies of the cloud home's files that this device keeps: they open
//! while the home sleeps, follow what the home says of them, and go with the
//! account, the files and the computer they were copied from.

use lexe_bot_core::{
    ids::FileHash,
    session::{FileChange, MAX_FILE_CHUNK_LEN, WatchedFile},
};

use super::{
    files::{Disk, bytes, file_names, serving},
    *,
};
use crate::{
    copies::FileCache,
    files::{
        CopyView, FileRangeView, FileState, FileView, FolderState,
        HomeFilesView, Newer,
    },
};

mod saves;

/// A device whose cloud home serves `disk`, and watches its files.
struct Setup {
    client: Client,
    platform: Arc<TestPlatform>,
    watch: Watch,
    disk: Arc<Mutex<Disk>>,
    cloud: HomeId,
}

impl Setup {
    /// One whose home is awake, with `files` on its disk.
    async fn awake(files: &[(&str, &[u8])]) -> Self {
        let (client, platform, watch) = signed_up().await;
        let cloud = *platform.servers().homes.keys().next().unwrap();
        let mut setup = Self {
            client,
            platform,
            watch,
            disk: Arc::default(),
            cloud,
        };
        for (path, data) in files {
            setup.write(path, data);
        }
        setup.wake().await;
        setup
    }

    /// Writes the file at `path` on the home's disk.
    fn write(&self, path: &str, data: &[u8]) {
        let mut disk = self.disk.lock().unwrap();
        disk.files.insert(path.to_owned(), data.to_vec());
    }

    async fn wake(&mut self) {
        let Self {
            client,
            platform,
            watch,
            disk,
            ..
        } = self;
        serving(platform, client, watch, true, disk).await;
    }

    async fn sleep(&mut self) {
        self.platform.servers().lexebots.remove(&self.cloud);
        let online = online(self.cloud);
        self.watch.until("away", |w| !online(w)).await;
    }

    /// Ends the client, and starts another on the same device, whose home is
    /// out of reach.
    async fn restart(&mut self) {
        self.sleep().await;
        // Any client holds the lease until it is dropped.
        self.client = client().0;
        self.client = Client::new(config(), self.platform.clone()).unwrap();
        self.watch = Watch::new(&self.client);
        self.watch.until("ready again", Watch::ready).await;
        self.watch.until("the home", shows(self.cloud)).await;
    }

    fn open(&self, path: &str) {
        self.client.dispatch(Intent::ReadFile {
            home: self.cloud.to_string(),
            path: path.to_owned(),
        });
    }

    fn close(&self) {
        let home = self.cloud.to_string();
        self.client.dispatch(Intent::CloseFile { home });
    }

    fn list(&self, path: &str) {
        self.client.dispatch(Intent::ListFiles {
            home: self.cloud.to_string(),
            path: path.to_owned(),
        });
    }

    /// Waits until the file that shows reads `text`, and what `done` asks of
    /// it holds.
    async fn until_shown(
        &mut self,
        text: &str,
        done: impl Fn(&FileView) -> bool,
    ) -> FileView {
        let shown = |w: &Watch| {
            let file = files(w).file?;
            let reads = matches!(
                &file.state,
                FileState::Text { text: shown, .. } if shown == text
            );
            (reads && done(&file)).then_some(file)
        };
        self.watch
            .until(&format!("{text:?}"), |w| shown(w).is_some())
            .await;
        shown(&self.watch).unwrap()
    }

    async fn until_folder(
        &mut self,
        what: &str,
        done: impl Fn(&[(&str, bool)], Option<CopyView>) -> bool,
    ) {
        let done = |w: &Watch| {
            let Some(folder) = files(w).folder else {
                return false;
            };
            let FolderState::Listed { entries, .. } = &folder.state else {
                return false;
            };
            let entries = entries.iter().map(|e| (e.name.as_str(), e.kept));
            done(&entries.collect::<Vec<_>>(), folder.copy)
        };
        self.watch.until(what, done).await;
    }

    /// The home says that the file at `path` changed as `change` says.
    fn differs(&self, path: &str, change: FileChange) {
        let path = path.to_owned();
        let message = ToClient::FileDiffers { path, change };
        let servers = self.platform.servers();
        let sends = &servers.lexebots[&self.cloud].sends;
        sends.lock().unwrap().push(message);
    }

    /// What the home received that `pick` takes.
    fn received<T>(&self, pick: impl Fn(&ToHome) -> Option<T>) -> Vec<T> {
        let servers = self.platform.servers();
        let received = servers.lexebots[&self.cloud].received.lock().unwrap();
        received.iter().filter_map(pick).collect()
    }

    /// Waits until the home was told last to watch exactly `files`.
    async fn until_watched(&self, files: &[(&str, &[u8])]) {
        let files = files.iter().map(|(path, data)| WatchedFile {
            path: (*path).to_owned(),
            hash: FileHash::of(data),
        });
        let files = files.collect::<Vec<_>>();
        let watched = |message: &ToHome| match message {
            ToHome::WatchFiles { files } => Some(files.clone()),
            _ => None,
        };
        let told = async || self.received(watched).last() == Some(&files);
        poll_until("the files to watch", told).await;
    }

    /// Waits until the device keeps `n` copies.
    async fn until_kept(&self, n: usize) {
        poll_until(&format!("{n} copies"), async || self.kept().await == n)
            .await;
    }

    async fn kept(&self) -> usize {
        self.platform.native.copy_heads().await.unwrap().len()
    }

    async fn read_range(&self, path: &str, offset: usize) -> FileRangeView {
        let (home, path) = (self.cloud.to_string(), path.to_owned());
        self.client
            .read_file_range(home, path, offset as u64, MAX_FILE_CHUNK_LEN)
            .await
            .unwrap()
    }
}

fn files(w: &Watch) -> HomeFilesView {
    let home = w.homes.first();
    home.map(|home| home.files.clone()).unwrap_or_default()
}

/// Whether the file isn't known to be current.
fn is_copy(file: &FileView) -> bool {
    file.copy.is_some()
}

fn is_current(file: &FileView) -> bool {
    file.copy.is_none() && file.newer.is_none()
}

/// What shows as the home falls asleep stays, saying when it last matched.
/// What was opened opens again while it sleeps, by this client and the next
/// one on this device, and the listing marks it. Once the home is awake, its
/// answer takes the copy's place.
#[tokio::test(start_paused = true)]
async fn opens_copies_while_the_home_sleeps() {
    let mut s =
        Setup::awake(&[("notes/a.md", b"one"), ("notes/b.md", b"b")]).await;
    let opened_at = s.platform.now_ms();
    s.list("notes");
    s.open("notes/a.md");
    s.until_shown("one", is_current).await;
    let marked = [("a.md", true), ("b.md", false)];
    s.until_folder("listed", |entries, copy| {
        entries == marked && copy.is_none()
    })
    .await;
    s.until_watched(&[("notes/a.md", b"one")]).await;

    s.sleep().await;
    let file = s.until_shown("one", is_copy).await;
    let asleep_at = s.platform.now_ms();
    let matched_at = file.copy.unwrap().matched_at;
    assert!((opened_at..=asleep_at).contains(&matched_at));
    s.until_folder("the folder stays", |_, copy| copy.is_some())
        .await;
    // Closed first, or the file that still shows would pass for the one
    // opened again. Its copy loads only once the store has kept when it
    // last matched, which the next client reads.
    s.close();
    s.watch.until("closed", |w| files(w).file.is_none()).await;
    s.open("./notes/a.md");
    assert_eq!(s.until_shown("one", is_copy).await.path, "notes/a.md");

    s.until_kept(2).await;
    s.restart().await;
    s.list("notes");
    s.until_folder("the copy", |entries, copy| {
        entries == marked && copy.is_some()
    })
    .await;
    s.open("notes/a.md");
    let file = s.until_shown("one", is_copy).await;
    assert!(file.copy.unwrap().matched_at >= matched_at);

    s.write("notes/a.md", b"two");
    s.wake().await;
    s.until_shown("two", is_current).await;
}

/// A folder that lists in parts is kept whole, and opens whole from its
/// copy while the home sleeps.
#[tokio::test(start_paused = true)]
async fn keeps_a_folder_listed_in_parts_whole() {
    let names = file_names(2345);
    let paths = names.iter().map(|name| format!("big/{name}"));
    let paths = paths.collect::<Vec<_>>();
    let files = paths.iter().map(|path| (path.as_str(), &b""[..]));
    let mut s = Setup::awake(&files.collect::<Vec<_>>()).await;
    let whole = |entries: &[(&str, bool)]| {
        entries
            .iter()
            .map(|(name, _)| *name)
            .eq(names.iter().map(String::as_str))
    };
    s.list("big");
    s.until_folder("listed", |entries, copy| whole(entries) && copy.is_none())
        .await;

    s.until_kept(1).await;
    s.restart().await;
    s.list("big");
    s.until_folder("the copy", |entries, copy| {
        whole(entries) && copy.is_some()
    })
    .await;
}

/// The home is told of what shows and what is copied. A copied file that it
/// says changed is read again, without counting as opened, and if it shows,
/// says that there is a newer one, which shows once asked for. One whose
/// bytes are the same says nothing, and one that is gone says so, and has no
/// copy.
#[tokio::test(start_paused = true)]
async fn follows_what_the_home_says() {
    let mut s = Setup::awake(&[("a.md", b"one"), ("b.md", b"b")]).await;
    s.open("b.md");
    s.until_shown("b", is_current).await;
    s.open("a.md");
    s.until_shown("one", is_current).await;
    s.until_watched(&[("a.md", b"one"), ("b.md", b"b")]).await;

    let refreshes = |s: &Setup| {
        let read = |message: &ToHome| match message {
            ToHome::ReadFileRange { path, refresh, .. } =>
                Some((path.clone(), *refresh)),
            _ => None,
        };
        s.received(read)
    };
    let refresh = ("a.md".to_owned(), true);
    s.differs("a.md", FileChange::Changed);
    poll_until("read again", async || refreshes(&s) == [refresh.clone()]).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    s.until_shown("one", is_current).await;

    s.write("a.md", b"two");
    s.differs("a.md", FileChange::Changed);
    let changed = |file: &FileView| file.newer == Some(Newer::Changed);
    s.until_shown("one", changed).await;
    s.until_watched(&[("a.md", b"two"), ("b.md", b"b")]).await;
    s.open("a.md");
    s.until_shown("two", is_current).await;

    // Of one that doesn't show, the copy alone is new.
    s.write("b.md", b"b2");
    s.differs("b.md", FileChange::Changed);
    s.until_watched(&[("a.md", b"two"), ("b.md", b"b2")]).await;
    s.until_shown("two", is_current).await;

    s.until_kept(2).await;
    s.differs("a.md", FileChange::Gone);
    let gone = |file: &FileView| file.newer == Some(Newer::Gone);
    s.until_shown("two", gone).await;
    s.until_kept(1).await;

    s.sleep().await;
    s.open("b.md");
    s.until_shown("b2", is_copy).await;
}

/// A file on screen as its home slept stays as it is once the home is awake,
/// and then says what the home does: that it is current, or that there is a
/// newer one.
#[tokio::test(start_paused = true)]
async fn keeps_the_open_file_as_the_home_wakes() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.open("a.md");
    s.until_shown("one", is_current).await;
    s.sleep().await;
    s.until_shown("one", is_copy).await;
    s.wake().await;
    s.until_shown("one", is_current).await;

    s.sleep().await;
    s.write("a.md", b"two");
    s.wake().await;
    s.until_watched(&[("a.md", b"one")]).await;
    s.differs("a.md", FileChange::Changed);
    let changed = |file: &FileView| file.newer == Some(Newer::Changed);
    s.until_shown("one", changed).await;
}

/// With the copies off, the store is empty and stays so, on the next client
/// too, and what shows still stays as its home sleeps. The setting outlives
/// a sign-out.
#[tokio::test(start_paused = true)]
async fn keeps_nothing_when_off() {
    let mut s = Setup::awake(&[("a.md", b"one"), ("b.md", b"b")]).await;
    let cache = |w: &Watch| match &w.session {
        Some(SessionView::Ready { account }) => Some(account.file_cache),
        _ => None,
    };
    assert_eq!(cache(&s.watch), Some(FileCache::Mb100));
    s.list("");
    s.open("a.md");
    s.until_shown("one", is_current).await;
    s.until_kept(2).await;

    let off = |w: &Watch| cache(w) == Some(FileCache::Off);
    let size = FileCache::Off;
    s.client.dispatch(Intent::SetFileCache { size });
    s.watch.until("off", off).await;
    s.until_kept(0).await;
    s.open("b.md");
    s.until_shown("b", is_current).await;
    s.until_watched(&[("b.md", b"b")]).await;
    s.sleep().await;
    s.until_shown("b", is_copy).await;
    assert_eq!(s.kept().await, 0);

    s.restart().await;
    s.watch.until("still off", off).await;
    s.client.dispatch(Intent::SignOut);
    s.watch.until("signed out", signed_out(true)).await;
    let cache = s.platform.native.load(Ctx::FILE_CACHE.to_owned()).await;
    assert_eq!(cache.unwrap(), Some(br#""off""#.to_vec()));
}

/// Nothing is left in the store by a sign-out, the account's deletion, its
/// reset elsewhere or the reset of a device that can't read it.
#[tokio::test(start_paused = true)]
async fn leaves_no_copies_behind() {
    let copied = async || {
        let mut s = Setup::awake(&[("a.md", b"one")]).await;
        s.open("a.md");
        s.until_shown("one", is_current).await;
        s.until_kept(1).await;
        s
    };

    let mut s = copied().await;
    s.client.dispatch(Intent::SignOut);
    s.watch.until("signed out", signed_out(true)).await;
    assert_eq!(s.kept().await, 0);

    let mut s = copied().await;
    s.client.dispatch(Intent::DeleteAccount {
        password: Secret::new(PASSWORD),
    });
    let deleted = forgotten(ErrorView::account_deleted_here(&[]));
    s.watch.until("deleted", deleted).await;
    assert_eq!(s.kept().await, 0);

    let mut s = copied().await;
    for (_, socket) in &mut s.platform.servers().relays {
        let _ = socket.try_send(reset_close(1_795_000_000));
    }
    let reset = forgotten(ErrorView::account_reset(Some(1_795_000_000)));
    s.watch.until("reset", reset).await;
    assert_eq!(s.kept().await, 0);

    let mut s = copied().await;
    let account = Some(b"{\"a later\":\"layout\"}".to_vec());
    s.client = client().0;
    let native = &s.platform.native;
    native.store("account".to_owned(), account).await.unwrap();
    s.client = Client::new(config(), s.platform.clone()).unwrap();
    s.watch = Watch::new(&s.client);
    s.watch.until("unreadable", unreadable).await;
    s.client.dispatch(Intent::ResetDevice);
    s.watch.until("signed out", signed_out(true)).await;
    assert_eq!(s.kept().await, 0);
}

/// Once the client reads that the cloud home's computer was deleted, the
/// copies of its files go, and the file that shows is gone.
#[tokio::test(start_paused = true)]
async fn drops_a_deleted_computers_copies() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.list("");
    s.open("a.md");
    s.until_shown("one", is_current).await;
    s.until_kept(2).await;
    s.sleep().await;
    let now = s.platform.now_ms() / 1000;
    s.platform.servers().delete_desktop(now);
    let gone = |file: &FileView| file.newer == Some(Newer::Gone);
    s.until_shown("one", gone).await;
    s.until_kept(0).await;
}

/// A copy that another account's key sealed, or that is garbage or missing,
/// is as none, and goes.
#[tokio::test(start_paused = true)]
async fn reads_no_copy_but_its_own() {
    let mut s = Setup::awake(&[("a.md", b"one"), ("b.md", b"b")]).await;
    for (path, text) in [("a.md", "one"), ("b.md", "b")] {
        s.open(path);
        s.until_shown(text, is_current).await;
    }
    s.until_kept(2).await;

    // One of another account, and one's own with a body that doesn't open.
    let other = Setup::awake(&[("c.md", b"c")]).await;
    other.open("c.md");
    other.until_kept(1).await;
    let native = &s.platform.native;
    let (id, head) =
        other.platform.native.copy_heads().await.unwrap().remove(0);
    let body = other.platform.native.copy_body(id).await.unwrap();
    let mut copies = vec![SealedCopy { id, head, body }];
    for (id, head) in native.copy_heads().await.unwrap() {
        let body = Some(b"garbage".to_vec());
        copies.push(SealedCopy { id, head, body });
    }
    native.store_copies(copies).await.unwrap();
    assert_eq!(s.kept().await, 3);

    s.restart().await;
    s.until_kept(2).await;
    s.open("a.md");
    s.until_kept(1).await;
    let loading = |w: &Watch| {
        files(w).file.is_some_and(|f| f.state == FileState::Loading)
    };
    s.watch.until("loading", loading).await;
    s.wake().await;
    s.until_shown("one", is_current).await;
    s.until_kept(2).await;
}

/// A picture too large to send whole is read from the home once, by ranges,
/// for both its copy and the page, and by the page from the copy while the
/// home sleeps.
#[tokio::test(start_paused = true)]
async fn downloads_a_large_picture_once() {
    let chunk = MAX_FILE_CHUNK_LEN as usize;
    let picture = bytes(2 * chunk + 1000);
    let mut s = Setup::awake(&[("picture.png", &picture)]).await;
    let large = |copied: bool| {
        move |w: &Watch| {
            files(w).file.is_some_and(|file| {
                matches!(file.state, FileState::TooLarge { .. })
                    && is_copy(&file) == copied
            })
        }
    };
    let read = async |s: &Setup| {
        let mut read = Vec::new();
        for offset in [0, chunk, 2 * chunk] {
            let range = s.read_range("picture.png", offset).await;
            assert_eq!(range.size, picture.len() as u64);
            read.extend(range.data);
        }
        assert!(read == picture);
    };
    let ranges = |s: &Setup| {
        let offset = |message: &ToHome| match message {
            ToHome::ReadFileRange { offset, .. } => Some(*offset as usize),
            _ => None,
        };
        s.received(offset)
    };

    s.open("picture.png");
    s.watch.until("large", large(false)).await;
    read(&s).await;
    s.until_watched(&[("picture.png", &picture)]).await;
    // Opened again, it is still as the home has it.
    s.close();
    s.watch.until("closed", |w| files(w).file.is_none()).await;
    s.open("picture.png");
    s.watch.until("large again", large(false)).await;
    read(&s).await;
    assert_eq!(ranges(&s), [0, chunk, 2 * chunk]);

    s.until_kept(1).await;
    s.restart().await;
    s.open("picture.png");
    s.watch.until("the copy", large(true)).await;
    read(&s).await;
}

/// The session receives one personal open and one background transfer per
/// change. The same bytes reach both the page and the device's cache.
#[tokio::test(start_paused = true)]
async fn a_chat_page_follows_the_watched_copy() {
    let path = "deck.html";
    let mut s = Setup::awake(&[(path, b"one")]).await;
    let (chat, ..) =
        an_answered_chat(&s.client, &s.platform, &mut s.watch, s.cloud).await;
    s.client.dispatch(Intent::OpenPage {
        home: s.cloud.to_string(),
        path: path.into(),
    });
    s.until_shown("one", is_current).await;
    s.until_watched(&[(path, b"one")]).await;
    s.write(path, b"two");
    s.differs(path, FileChange::Changed);
    s.until_shown("two", is_current).await;
    s.until_watched(&[(path, b"two")]).await;
    // The turn acknowledgement in the log is the only signal for this edit.
    s.write(path, b"three");
    let writer = Writer::of(&s.client);
    {
        let mut servers = s.platform.servers();
        let body = Body::Request {
            home: s.cloud,
            chat: Some(chat),
            request: Request::Send {
                text: "Change it".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            },
            run: None,
            trial: None,
        };
        writer.write(&mut servers, Writer::device(), body);
        writer.answer(&mut servers, s.cloud);
    }
    s.until_shown("three", is_current).await;
    s.until_watched(&[(path, b"three")]).await;
    let personal = s.received(|message| match message {
        ToHome::ReadFile { .. } => Some(true),
        ToHome::ReadFileRange { refresh, .. } => Some(!refresh),
        _ => None,
    });
    assert_eq!(personal, [true, false, false]);
    s.restart().await;
    s.open(path);
    s.until_shown("three", is_copy).await;
}
