//! The cleaner, on pictures made here, and `show_pictures` over a fake curl
//! on a [`MemoryComputer`] and the fake backend.

use std::io::Cursor;

use axum::{Router, http::header, routing::get};
use image::{
    Delay, Frame, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage,
    codecs::gif::GifEncoder,
};
use lexe_bot_agent::{
    computer::{Exec, ExitStatus},
    test_utils::{self, ExecOutput, MemoryComputer, RecordingSink},
};
use lexe_bot_core::{
    ids::{ChatId, NodeId, WriterId},
    keys::HomeKey,
    log::Part,
    seal::LogKey,
    session::ComputerState,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::SysRng;
use tokio::net::TcpListener;

use super::*;
use crate::{
    browser::private::Folders,
    log::{Gate, Reader},
    start::Limits,
    test_utils::{Account, backend::FakeBackend},
    user_secrets::Reach,
    web::host::HostFetcher,
};

const JPEG: &[u8] = b"\xff\xd8\xff";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// A picture of `width` by `height`: of noise if `noisy`, else of `color`.
pub(crate) fn picture(
    width: u32,
    height: u32,
    noisy: bool,
    color: [u8; 4],
) -> DynamicImage {
    // xorshift32, whose noise doesn't compress.
    let mut state = 0x9e37_79b9_u32;
    let image = RgbaImage::from_fn(width, height, |_, _| {
        if !noisy {
            return Rgba(color);
        }
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let [r, g, b, _] = state.to_le_bytes();
        Rgba([r, g, b, color[3]])
    });
    image.into()
}

/// `image`'s file in `format`, without alpha for a JPEG.
pub(crate) fn file(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let image = match format {
        ImageFormat::Jpeg => DynamicImage::from(image.to_rgb8()),
        _ => image.clone(),
    };
    let mut data = Cursor::new(Vec::new());
    image.write_to(&mut data, format).unwrap();
    data.into_inner()
}

/// `png` with a chunk of `kind` holding `data` before its end.
fn with_chunk(png: &[u8], kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut crc = flate2::Crc::new();
    crc.update(kind);
    crc.update(data);
    let len = u32::try_from(data.len()).unwrap().to_be_bytes();
    let chunk = [&len[..], kind, data, &crc.sum().to_be_bytes()].concat();
    // IEND, the last chunk, takes 12 bytes.
    let (body, end) = png.split_at(png.len() - 12);
    [body, &chunk, end].concat()
}

fn decoded(cleaned: &Cleaned) -> DynamicImage {
    image::load_from_memory(&cleaned.data).unwrap()
}

/// A GIF, JPEG, PNG or WebP picture is made anew: a JPEG of its size, as
/// none has transparency, of its colors.
#[test]
fn each_format_is_made_anew() {
    let image = picture(40, 30, false, [200, 100, 50, 255]);
    for format in [
        ImageFormat::Gif,
        ImageFormat::Jpeg,
        ImageFormat::Png,
        ImageFormat::WebP,
    ] {
        let data = file(&image, format);
        let cleaned = Cleaned::clean(&data).unwrap();
        assert_eq!(cleaned.format, Format::Jpeg, "{format:?}");
        assert!(cleaned.data.starts_with(JPEG), "{format:?}");
        let read = decoded(&cleaned).to_rgb8();
        assert_eq!(read.dimensions(), (40, 30), "{format:?}");
        let [r, g, b] = read.get_pixel(20, 15).0;
        assert!(
            r.abs_diff(200) < 8 && g.abs_diff(100) < 8 && b.abs_diff(50) < 8
        );
    }
}

/// A photo is made anew upright, as its EXIF orientation says.
#[test]
fn a_photo_is_made_upright() {
    // 40 by 20, dark on its left half.
    let photo = RgbImage::from_fn(40, 20, |x, _| {
        if x < 20 { Rgb([0; 3]) } else { Rgb([255; 3]) }
    });
    // Turned a quarter clockwise, its left half is on top.
    let jpeg = test_utils::oriented_jpeg(&photo, 6);
    let read = decoded(&Cleaned::clean(&jpeg).unwrap()).to_luma8();
    assert_eq!(read.dimensions(), (20, 40));
    assert!(read.get_pixel(10, 5).0[0] < 128);
    assert!(read.get_pixel(10, 34).0[0] > 128);
}

/// Nothing of a file but its pixels is kept: here, a PNG's text chunk.
#[test]
fn nothing_but_the_pixels_is_kept() {
    let secret = b"Comment\0Taken at 1 Secret Lane";
    for alpha in [255, 128] {
        let png =
            file(&picture(16, 16, false, [9, 9, 9, alpha]), ImageFormat::Png);
        let png = with_chunk(&png, b"tEXt", secret);
        assert!(png.windows(6).any(|w| w == b"Secret"));
        let cleaned = Cleaned::clean(&png).unwrap();
        assert!(!cleaned.data.windows(6).any(|w| w == b"Secret"));
    }
}

/// A picture with transparency stays a PNG, with its alpha; one whose
/// alpha is all opaque is a JPEG.
#[test]
fn a_transparent_picture_stays_a_png() {
    let clear =
        file(&picture(20, 10, false, [0, 0, 255, 100]), ImageFormat::Png);
    let cleaned = Cleaned::clean(&clear).unwrap();
    assert_eq!(cleaned.format, Format::Png);
    assert!(cleaned.data.starts_with(PNG));
    assert_eq!(
        decoded(&cleaned).to_rgba8().get_pixel(5, 5).0,
        [0, 0, 255, 100]
    );

    let opaque =
        file(&picture(20, 10, false, [0, 0, 255, 255]), ImageFormat::Png);
    assert_eq!(Cleaned::clean(&opaque).unwrap().format, Format::Jpeg);
}

/// An animation is its first frame.
#[test]
fn an_animation_is_its_first_frame() {
    let frame = |color| {
        let image = RgbaImage::from_pixel(24, 24, Rgba(color));
        Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1))
    };
    let mut gif = Vec::new();
    GifEncoder::new(&mut gif)
        .encode_frames([frame([255, 0, 0, 255]), frame([0, 0, 255, 255])])
        .unwrap();
    let cleaned = Cleaned::clean(&gif).unwrap();
    let [r, _, b] = decoded(&cleaned).to_rgb8().get_pixel(12, 12).0;
    assert!(r > 200 && b < 50, "{r} {b}");
}

/// A large picture is made smaller to fit both bounds: noise hardly
/// compresses, so 1024 pixels of it is over 512 KiB. A small one keeps
/// its size.
#[test]
fn a_picture_fits_the_bounds() {
    let noise =
        file(&picture(1100, 825, true, [0, 0, 0, 255]), ImageFormat::Png);
    let cleaned = Cleaned::clean(&noise).unwrap();
    let read = decoded(&cleaned);
    let edge = read.width().max(read.height());
    assert!(edge < Cleaned::MAX_EDGE, "{edge}");
    assert!(cleaned.data.len() <= Cleaned::MAX_BYTES);
    assert_eq!(read.width() * 3, read.height() * 4);

    let wide =
        file(&picture(3000, 10, false, [1, 2, 3, 255]), ImageFormat::Png);
    let read = decoded(&Cleaned::clean(&wide).unwrap());
    assert_eq!(read.width(), Cleaned::MAX_EDGE);

    let small =
        file(&picture(300, 200, true, [0, 0, 0, 255]), ImageFormat::Png);
    let read = decoded(&Cleaned::clean(&small).unwrap());
    assert_eq!((read.width(), read.height()), (300, 200));
}

/// Bytes that aren't a picture of the four formats, a picture cut short,
/// and ones whose headers claim more pixels than are decoded, or than fit
/// the memory a decode may take, aren't cleaned, and nothing panics.
#[test]
fn what_isnt_a_picture_says_why() {
    let png = file(&picture(64, 64, true, [0, 0, 0, 255]), ImageFormat::Png);
    // An RGBA PNG whose header says it is `side` pixels square, of `depth`
    // bits a channel, with no pixels to read.
    let header = file(&picture(1, 1, false, [0, 0, 0, 255]), ImageFormat::Png);
    let claiming = |side: u32, depth: u8| {
        let mut png = header.clone();
        let side = side.to_be_bytes();
        png[16..25].copy_from_slice(&[&side[..], &side, &[depth]].concat());
        let mut crc = flate2::Crc::new();
        crc.update(&png[12..29]);
        png[29..33].copy_from_slice(&crc.sum().to_be_bytes());
        png
    };
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec();
    let cases = [
        (b"<html><body>Hi</body></html>".to_vec(), Unshown::NotImage),
        (svg, Unshown::NotImage),
        (Vec::new(), Unshown::NotImage),
        (png[..png.len() / 2].to_vec(), Unshown::Damaged),
        (PNG.to_vec(), Unshown::Damaged),
        (claiming(10_000, 8), Unshown::TooManyPixels),
        // 134 MB decoded.
        (claiming(4096, 16), Unshown::TooMuchMemory),
    ];
    for (data, why) in cases {
        assert_eq!(Cleaned::clean(&data).unwrap_err(), why);
    }
}

/// A home's log on the fake backend, whose blobs a device opens with
/// [`World::key`].
pub(crate) struct World {
    pub fake: FakeBackend,
    pub keeper: Arc<Keeper>,
    tool: ShowPictures,
    key: LogKey,
}

impl World {
    pub(crate) async fn new() -> Self {
        Self::fetching(Fetcher::Computer).await
    }

    /// A world whose pictures `fetcher` fetches.
    async fn fetching(fetcher: Fetcher) -> Self {
        let fake = FakeBackend::start().await;
        let account = Account::new();
        let agent = account.agent_secret().derive_agent_key_pair();
        let backend = Arc::new(Backend::new(&fake.url, agent));
        let log = HomeLog::new(
            WriterId::from_array([0x99; 16]),
            HomeKey::from_rng(&mut SysRng::new()),
            account.log_key(),
            *account.account_key().public_key(),
            backend.clone(),
            Reader::Cloud(Gate::Disk),
            Limits::default(),
        );
        let keeper = Keeper::new(log, backend, fetcher);
        Self {
            fake,
            keeper: keeper.clone(),
            tool: ShowPictures { keeper },
            key: account.log_key(),
        }
    }

    /// Runs a `show_pictures` call with `input` on `computer`: its result,
    /// and the blobs it gave.
    async fn show(
        &self,
        computer: &MemoryComputer,
        input: Value,
    ) -> (Result<String, ToolError>, Vec<BlobRef>) {
        Self::run(&self.tool, computer, input, false).await
    }

    /// Runs a call of `tool` with `input` on `computer`, in a turn nobody
    /// attends if `unattended`: its result, and the blobs it gave.
    pub(crate) async fn run(
        tool: &dyn Tool,
        computer: &MemoryComputer,
        input: Value,
        unattended: bool,
    ) -> (Result<String, ToolError>, Vec<BlobRef>) {
        let mut sink = RecordingSink::default();
        let item = NodeId::from_array([1; 16]);
        let mut cx = ToolContext::new(computer, &mut sink, item)
            .with_unattended(unattended);
        let result = tool.run(input, &mut cx).await;
        (result, cx.given().to_vec())
    }

    /// The file a device opens of `blob`.
    pub(crate) fn open(&self, blob: &BlobRef) -> Vec<u8> {
        let sealed = self.fake.blob(&blob.hash).expect("Uploaded");
        self.key.open_blob(&blob.hash, &sealed).unwrap()
    }
}

/// What the fake curl answers for an address.
pub(crate) struct Answer {
    exit: i32,
    error: &'static str,
    code: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Answer {
    pub(crate) fn ok(content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            exit: 0,
            error: "",
            code: 200,
            content_type,
            body,
        }
    }

    pub(crate) fn code(code: u16) -> Self {
        Self {
            code,
            ..Self::ok("text/html", b"<p>No</p>".to_vec())
        }
    }

    /// A computer whose curl answers each address as `answer` says, and
    /// which has nothing for a home that starts to remove.
    pub(crate) fn computer(
        answer: impl Fn(&str) -> Answer + Send + 'static,
    ) -> MemoryComputer {
        let computer = MemoryComputer::new(ComputerState::Ready);
        computer.on_exec(move |exec| {
            if Folders::removes_left(exec) {
                return ExecOutput {
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                    status: ExitStatus::Code(0),
                };
            }
            let url = url(exec);
            let Answer {
                exit,
                error,
                code,
                content_type,
                body,
            } = answer(&url);
            let facts = format!(
                "{error}\n@read_page\n{code}\n0\n{content_type}\n{url}\n"
            );
            ExecOutput {
                stdout: body,
                stderr: facts.into_bytes(),
                status: ExitStatus::Code(exit),
            }
        });
        computer
    }
}

/// The address a fetch asks for.
fn url(exec: &Exec) -> String {
    let at = exec.argv.iter().position(|arg| arg == "--url").unwrap();
    exec.argv[at + 1].clone()
}

fn input(urls: &[&str]) -> Value {
    let pictures = urls.iter().map(|url| json!({ "url": url }));
    json!({ "pictures": pictures.collect::<Vec<_>>() })
}

/// Each picture fetched is shown: the result says so, and gives a blob for
/// each, in order, which a device opens to the picture made anew, and
/// which pairs with the call's captions and links. curl fetches with its
/// bounds for a picture.
#[tokio::test]
async fn every_picture_is_shown() {
    let world = World::new().await;
    let opaque = file(
        &picture(64, 48, false, [10, 200, 10, 255]),
        ImageFormat::Png,
    );
    let clear = file(&picture(8, 8, false, [10, 10, 10, 0]), ImageFormat::Gif);
    let computer = Answer::computer(move |url| match url {
        "https://shop.example/mug.png" =>
            Answer::ok("image/png", opaque.clone()),
        _ => Answer::ok("application/octet-stream", clear.clone()),
    });
    let input = json!({ "pictures": [
        {
            "url": "https://shop.example/mug.png",
            "caption": "Green mug",
            "link": "https://shop.example/mug",
        },
        { "url": "https://cdn.example/cup.gif", "caption": "Clear cup" },
    ] });
    let (result, given) = world.show(&computer, input.clone()).await;

    let said = result.unwrap();
    let shown = serde_json::from_str::<Shown>(&said).unwrap();
    let expected = Shown {
        shown: vec![1, 2],
        not_shown: Vec::new(),
    };
    assert_eq!(shown, expected);
    assert_eq!(said, r#"{"shown":[1,2]}"#);
    let names = given.iter().map(|blob| blob.name.as_deref().unwrap());
    assert_eq!(
        names.collect::<Vec<_>>(),
        ["picture-1.jpg", "picture-2.png"]
    );
    let types = given.iter().map(|blob| blob.media_type.as_str());
    assert_eq!(types.collect::<Vec<_>>(), ["image/jpeg", "image/png"]);
    for (blob, magic) in given.iter().zip([JPEG, PNG]) {
        let data = world.open(blob);
        assert!(data.starts_with(magic));
        assert_eq!(data.len() as u64, blob.size);
    }
    assert_eq!(world.fake.blob_puts(), 2);

    let pictures = Pictures::from_value(input).unwrap();
    let output = [Part::Text { text: said }]
        .into_iter()
        .chain(given.iter().map(|blob| Part::Blob { blob: blob.clone() }))
        .collect::<Vec<_>>();
    let paired = pictures.pair(&output).unwrap();
    let captions = paired.iter().map(|(p, _)| p.caption.as_deref().unwrap());
    assert_eq!(captions.collect::<Vec<_>>(), ["Green mug", "Clear cup"]);

    let execs = computer.execs();
    let argv = execs[0].argv.iter().map(String::as_str).collect::<Vec<_>>();
    let pairs = argv.windows(2).collect::<Vec<_>>();
    let accept = format!("Accept: {}", Keeper::ACCEPT);
    for pair in [
        ["--proto", "=http,https"],
        ["--proto-redir", "=http,https"],
        ["--max-redirs", "10"],
        ["--max-time", "20"],
        ["--max-filesize", "8388608"],
        ["--header", accept.as_str()],
    ] {
        assert!(pairs.contains(&&pair[..]), "{pair:?}");
    }
}

/// A picture that fails is left out, and the result says why in a few
/// words; its type is read from its bytes, never its label.
#[tokio::test]
async fn a_picture_that_fails_is_left_out() {
    let world = World::new().await;
    let png = file(&picture(10, 10, false, [1, 2, 3, 255]), ImageFormat::Png);
    let computer = Answer::computer(move |url| match url {
        "https://a.example/missing.png" => Answer::code(404),
        "https://a.example/page.png" =>
            Answer::ok("image/png", b"<!doctype html><p>Hi</p>".to_vec()),
        "https://a.example/huge.png" => Answer {
            exit: 63,
            ..Answer::ok("image/png", Vec::new())
        },
        "https://nowhere.example/a.png" => Answer {
            exit: 6,
            error: "curl: (6) Could not resolve host: nowhere.example",
            ..Answer::code(0)
        },
        _ => Answer::ok("text/html", png.clone()),
    });
    let urls = [
        "https://a.example/ok.png",
        "https://a.example/missing.png",
        "https://a.example/page.png",
        "https://a.example/huge.png",
        "https://nowhere.example/a.png",
        "https://a.example/labelled-html",
    ];
    let (result, given) = world.show(&computer, input(&urls)).await;

    let shown = serde_json::from_str::<Shown>(&result.unwrap()).unwrap();
    let not = |picture: usize, why: &str| NotShown {
        picture,
        why: why.to_owned(),
    };
    let expected = Shown {
        shown: vec![1, 6],
        not_shown: vec![
            not(2, "The site answered 404 Not Found"),
            not(3, "it isn't a JPEG, PNG, GIF or WebP picture"),
            not(4, "it is over 8 MiB"),
            not(
                5,
                "it couldn't be fetched: curl: (6) Could not resolve host: \
                 nowhere.example",
            ),
        ],
    };
    assert_eq!(shown, expected);
    let names = given.iter().map(|blob| blob.name.as_deref().unwrap());
    assert_eq!(
        names.collect::<Vec<_>>(),
        ["picture-1.jpg", "picture-6.jpg"]
    );
}

/// On a home without a computer, the host fetches the pictures, and leaves
/// out one at an address off the public internet. The tool needs no
/// computer and runs no program.
#[tokio::test]
async fn the_host_fetches_pictures_without_a_computer() {
    crate::install_crypto();
    let png = file(&picture(16, 16, false, [9, 9, 9, 255]), ImageFormat::Png);
    let served =
        move || async move { ([(header::CONTENT_TYPE, "image/png")], png) };
    let site = Router::new().route("/a.png", get(served));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, site).await.unwrap() });
    let host = HostFetcher::new(Reach::Local(addr));
    let world = World::fetching(Fetcher::Host(host)).await;
    assert!(!world.tool.needs_computer() && !world.tool.runs_programs());

    let computer = MemoryComputer::new(ComputerState::Absent);
    let urls = ["http://shop.example/a.png", "http://127.0.0.1/b.png"];
    let (result, given) = world.show(&computer, input(&urls)).await;
    let shown = serde_json::from_str::<Shown>(&result.unwrap()).unwrap();
    let why = "it couldn't be fetched: 127.0.0.1 isn't on the public internet";
    let expected = Shown {
        shown: vec![1],
        not_shown: vec![NotShown {
            picture: 2,
            why: why.to_owned(),
        }],
    };
    assert_eq!(shown, expected);
    assert!(world.open(&given[0]).starts_with(JPEG));
    assert!(computer.execs().is_empty());
}

/// A call that shows no picture fails, saying why each wasn't, and gives
/// nothing; so does one whose input the tool doesn't take, before anything
/// is fetched, and one on an unavailable computer fails as any call does.
#[tokio::test]
async fn a_call_that_shows_none_fails() {
    let world = World::new().await;
    let computer = Answer::computer(|_| Answer::code(500));
    let urls = ["https://a.example/1.png", "https://a.example/2.png"];
    let (result, given) = world.show(&computer, input(&urls)).await;
    let Err(ToolError::Failed(said)) = result else {
        panic!("{result:?}");
    };
    let why = "The site answered 500 Internal Server Error";
    let expected = json!({ "shown": [], "not_shown": [
        { "picture": 1, "why": why },
        { "picture": 2, "why": why },
    ] });
    assert_eq!(serde_json::from_str::<Value>(&said).unwrap(), expected);
    assert!(given.is_empty());
    assert_eq!(world.fake.blob_puts(), 0);

    let computer = MemoryComputer::new(ComputerState::Ready);
    let (result, _) = world.show(&computer, input(&[])).await;
    assert!(
        matches!(result, Err(ToolError::Failed(why)) if why == "Give 1 to 6 pictures.")
    );
    assert!(computer.execs().is_empty());

    computer.refuse_execs(Some(ComputerError::Unavailable));
    let (result, _) = world.show(&computer, input(&urls)).await;
    let unavailable = ComputerError::Unavailable;
    assert!(matches!(result, Err(ToolError::Computer(e)) if e == unavailable));
}

/// The same picture, however often shown, from whatever address, is
/// uploaded once, as one blob, even twice in one call, side by side.
#[tokio::test]
async fn the_same_picture_is_one_blob() {
    let world = World::new().await;
    let png = file(&picture(12, 12, false, [5, 5, 5, 255]), ImageFormat::Png);
    let computer =
        Answer::computer(move |_| Answer::ok("image/png", png.clone()));
    let urls = ["https://a.example/1.png", "https://b.example/same.png"];
    let (first, given) = world.show(&computer, input(&urls)).await;
    first.unwrap();
    let (again, more) = world.show(&computer, input(&urls[..1])).await;
    again.unwrap();
    let hashes = given.iter().chain(&more).map(|blob| blob.hash);
    let hashes = hashes.collect::<Vec<_>>();
    assert_eq!(hashes, [hashes[0]; 3]);
    assert_eq!(world.fake.blob_puts(), 1);
    assert_eq!(given[1].name.as_deref(), Some("picture-2.jpg"));
}

/// The pictures of a call take at most 20 seconds in all: one not fetched
/// by then is left out as too slow.
#[tokio::test(start_paused = true)]
async fn pictures_take_at_most_20_seconds() {
    let world = World::new().await;
    let computer = Answer::computer(|_| Answer::code(404));
    computer.hang_execs(|exec| url(exec).contains("slow"));
    let urls = [
        "https://a.example/slow.png",
        "https://a.example/gone.png",
        "https://b.example/slow.png",
    ];
    let start = Instant::now();
    let (result, _) = world.show(&computer, input(&urls)).await;
    assert_eq!(start.elapsed(), Duration::from_secs(20));
    let Err(ToolError::Failed(said)) = result else {
        panic!("{result:?}");
    };
    let shown = serde_json::from_str::<Shown>(&said).unwrap();
    let whys = shown.not_shown.iter().map(|not| not.why.as_str());
    let slow = "it took longer than 20 seconds";
    let expected = [slow, "The site answered 404 Not Found", slow];
    assert_eq!(whys.collect::<Vec<_>>(), expected);
}

/// A picture not cleaned within 10 seconds of its fetch, its wait for its
/// turn included, is left out as too slow, as is one not uploaded within
/// 10 more; and one left out is tried again when next shown.
#[tokio::test(start_paused = true)]
async fn cleaning_and_uploading_are_bounded() {
    let world = World::new().await;
    let png = file(&picture(8, 8, false, [1, 2, 3, 255]), ImageFormat::Png);
    let computer =
        Answer::computer(move |_| Answer::ok("image/png", png.clone()));
    let urls = ["https://a.example/1.png"];
    let why = |result: Result<String, ToolError>| {
        let Err(ToolError::Failed(said)) = result else {
            panic!("{result:?}");
        };
        let shown = serde_json::from_str::<Shown>(&said).unwrap();
        shown.not_shown[0].why.clone()
    };

    // Another picture's clean holds the turn.
    let turn = world.keeper.cleaning.clone().acquire_owned().await.unwrap();
    let start = Instant::now();
    let (result, _) = world.show(&computer, input(&urls)).await;
    assert_eq!(start.elapsed(), Duration::from_secs(10));
    assert_eq!(why(result), "it took longer than 10 seconds to prepare");
    drop(turn);

    // The backend holds the upload for good. Paused time would pass while
    // the upload is on its way to the backend, so it stands still, with
    // the runtime kept busy, until the upload arrives.
    world.fake.hold_blob_puts(2);
    let arrived = async {
        while world.fake.blob_puts() == 0 {
            tokio::task::yield_now().await;
        }
    };
    let ((result, _), ()) =
        tokio::join!(world.show(&computer, input(&urls)), arrived);
    assert_eq!(why(result), "it took longer than 10 seconds to store");
    assert_eq!(world.fake.blob_puts(), 1);
}

/// A slow upload holds up no other: with each upload held until two have
/// come, both pictures of a call are uploaded at once and shown, as are
/// those of two calls at once.
#[tokio::test]
async fn a_slow_upload_holds_up_no_other() {
    let world = World::new().await;
    // Each address's picture is its own, of a shade its digit gives.
    let computer = Answer::computer(|url| {
        let digit = url.bytes().find(u8::is_ascii_digit).unwrap();
        let image = picture(8, 8, false, [digit, 0, 0, 255]);
        Answer::ok("image/png", file(&image, ImageFormat::Png))
    });

    world.fake.hold_blob_puts(2);
    let urls = ["https://a.example/1.png", "https://a.example/2.png"];
    let (result, given) = world.show(&computer, input(&urls)).await;
    assert_eq!(result.unwrap(), r#"{"shown":[1,2]}"#);
    assert_eq!(given.len(), 2);

    world.fake.hold_blob_puts(2);
    let (first, second) = tokio::join!(
        world.show(&computer, input(&["https://a.example/3.png"])),
        world.show(&computer, input(&["https://a.example/4.png"])),
    );
    for (result, given) in [first, second] {
        assert_eq!(result.unwrap(), r#"{"shown":[1]}"#);
        assert_eq!(given.len(), 1);
    }
    assert_eq!(world.fake.blob_puts(), 4);
}

/// The tool is declared, waits for no approval in any mode, runs a program,
/// and tells the model where addresses come from and that it doesn't see
/// the pictures.
#[tokio::test]
async fn the_tool_is_declared() {
    let world = World::new().await;
    let tool = &world.tool as &dyn Tool;
    assert_eq!(tool.name(), "show_pictures");
    for mode in [Mode::Ask, Mode::Auto, Mode::Unknown] {
        assert_eq!(tool.gate(mode, &input(&["https://a.example/1.png"])), None);
    }
    assert!(tool.runs_programs() && !tool.ends_turn());
    let guidelines = tool.guidelines().join("\n");
    assert!(guidelines.contains("read_page's `picture`"));
    assert!(guidelines.contains("never from memory"));
    assert!(tool.description().contains("you don't see them"));
}

/// An incognito turn shows pictures up to its bounds, those of its earlier
/// runs included, and its calls leave out the rest. None is a blob.
#[tokio::test]
async fn an_album_holds_a_turns_pictures_to_its_bounds() {
    let world = World::new().await;
    let png = file(&picture(10, 10, false, [1, 2, 3, 255]), ImageFormat::Png);
    let computer =
        Answer::computer(move |_| Answer::ok("image/png", png.clone()));
    let turn = NodeId::from_array([2; 16]);
    let node = |id, payload| Node {
        chat: ChatId::from_array([3; 16]),
        id,
        parent: None,
        re: None,
        at: 0,
        payload,
        harness: None,
    };
    let result = |blobs: Vec<BlobRef>| Payload::ToolResult {
        call: "c1".to_owned(),
        output: blobs.into_iter().map(|blob| Part::Blob { blob }).collect(),
        is_error: false,
    };
    let blob = |size| BlobRef {
        hash: BlobHash::from_array([4; 32]),
        name: None,
        media_type: "image/png".to_owned(),
        size,
        rest: Default::default(),
    };
    let other = NodeId::from_array([5; 16]);
    let show = async |album: &Arc<Album>, count: usize| {
        let keeper = world.keeper.incognito(Fetcher::Computer, album.clone());
        let urls = vec!["https://a.example/1.png"; count];
        let tool = ShowPictures { keeper };
        let (said, given) =
            World::run(&tool, &computer, input(&urls), false).await;
        // A call that shows none fails, with the same words.
        let said = said.unwrap_or_else(|error| match error {
            ToolError::Failed(said) => said,
            error => panic!("{error}"),
        });
        let shown = serde_json::from_str::<Shown>(&said).unwrap();
        assert_eq!(shown.shown.len(), given.len());
        for left_out in shown.not_shown {
            assert_eq!(left_out.why, Unshown::AlbumFull.to_string());
        }
        given
    };

    // An earlier turn's pictures don't count.
    let earlier = node(other, result(vec![blob(Album::MAX_BYTES); 30]));
    let asked = node(turn, result(Vec::new()));
    let album = Album::new(&turn, &[earlier, asked.clone()]);
    let mut given = Vec::new();
    for _ in 0..5 {
        given.extend(show(&album, 6).await);
    }
    assert_eq!(given.len(), Album::MAX_PICTURES);
    for shown in &given {
        let data = album.take(&shown.hash).unwrap();
        assert_eq!(data.len() as u64, shown.size);
        assert_eq!(album.take(&shown.hash), None);
    }

    // The turn's next run goes on from what it showed.
    let most = vec![blob(1); Album::MAX_PICTURES - 1];
    let album = Album::new(&turn, &[asked.clone(), node(other, result(most))]);
    assert_eq!(show(&album, 2).await.len(), 1);
    let most = vec![blob(Album::MAX_BYTES)];
    let album = Album::new(&turn, &[asked, node(other, result(most))]);
    assert_eq!(show(&album, 1).await.len(), 0);
    assert_eq!(world.fake.blob_puts(), 0);
}
