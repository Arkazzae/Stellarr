//! The models fetched from stand-in servers on loopback sockets, and texts
//! translated by a stand-in for the engine, which writes them in capitals.
use super::*;
use desk::Loaded;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::{Mutex, atomic::AtomicUsize},
    time::Duration,
};
use stellarr_translate::File;
use tokio::sync::mpsc;

const LONG: Duration = Duration::from_secs(15);
const NEVER: Duration = Duration::from_secs(600);

const fn file(path: &'static str, size: u64, sha256: &'static str) -> File {
    File { path, size, sha256 }
}
/// Each holds "made-up", then its path with a space in it.
static MODELS: [[File; 3]; 2] = [
    [
        file(
            "plen/model",
            18,
            "98d9c612b908e2365c46e2f4a95023770864dd0b587db974ac02aa62ea223ad1",
        ),
        file(
            "plen/lex",
            16,
            "f9de3f358f1582811441f0acadcc908df544bd6384de7f799690700077ec5b52",
        ),
        file(
            "plen/vocab",
            18,
            "308cf7852a55135a3d4bc64dad4ad80b7ffc7739a6716cddb05931bd84e27747",
        ),
    ],
    [
        file(
            "enpl/model",
            18,
            "7b5ddb52c2fd5f4694bc5783186fa273fde3e20726929c987eb545eff467bb20",
        ),
        file(
            "enpl/lex",
            16,
            "a4c746b79ee24ddbdd1eea18b5e4528062ba112eebb5fb01d907aa2a713da033",
        ),
        file(
            "enpl/vocab",
            18,
            "2deda29941349dbb9cbec9d3af1f082a4d210cefac40a0e65de579bcc8749ced",
        ),
    ],
];
fn content(path: &str) -> Vec<u8> {
    format!("made-up {}", path.replace('/', " ")).into_bytes()
}

/// What the server does when it is asked for a file.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Whole,
    Status(u16),
    /// Its own page, as an old server answers an address it does not know.
    Page,
    /// As long as the file and not the file.
    Changed,
    /// Without saying how long it is, and on and on.
    Endless,
    /// Breaks off in the middle.
    Broken,
}

struct Stand {
    api: Api,
    dir: PathBuf,
    ways: Arc<Mutex<Vec<(&'static str, Way)>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Stand {
    fn new(name: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Api {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            cookie: "mock=only".parse().unwrap(),
            server: "here".into(),
            client: reqwest::Client::new(),
        };
        let dir = format!("stellarr-translation-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        let _ = std::fs::remove_dir_all(&dir);
        let stand = Self {
            api,
            dir,
            ways: Arc::default(),
            asked: Arc::default(),
        };
        let (ways, asked) = (stand.ways.clone(), stand.asked.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut head = String::new();
                let mut reader = BufReader::new(&stream);
                while !head.ends_with("\r\n\r\n") {
                    if reader.read_line(&mut head).unwrap_or(0) == 0 {
                        break;
                    }
                }
                assert!(!head.to_lowercase().contains("cookie"), "{head}");
                let path = head.split(' ').nth(1).unwrap_or_default();
                let path = path.strip_prefix("/bergamot-models/").unwrap_or(path);
                asked.lock().unwrap().push(path.to_owned());
                let way = (ways.lock().unwrap().iter())
                    .find(|(of, _)| *of == path)
                    .map_or(Way::Whole, |(_, way)| *way);
                let _ = answer(&mut stream, way, content(path));
            }
        });
        stand
    }
    /// How the server answers from here on.
    fn answers(&self, ways: &[(&'static str, Way)]) {
        *self.ways.lock().unwrap() = ways.to_vec();
    }
    /// What it was asked for since the last time.
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
    /// The names in the folder.
    fn kept(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.dir).into_iter().flatten();
        let name = |entry: std::io::Result<std::fs::DirEntry>| entry.unwrap().file_name();
        let mut names: Vec<_> = entries
            .map(|entry| name(entry).into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn run(&self, desk: Desk, script: impl AsyncFnOnce(&mut Scene)) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let (events, told) = mpsc::channel(64);
            let out = Output {
                events,
                wake: Box::new(|| {}),
            };
            let files = |pair: Pair| &MODELS[pair as usize];
            let source = files::Source::new(&self.api, Some(self.dir.clone()), files);
            let mut service = Service::over(source, desk);
            let mut scene = Scene {
                asks: service.asks.clone(),
                told,
            };
            tokio::select! {
                never = service.serve(&out) => match never {},
                () = script(&mut scene) => {}
            }
        });
    }
}
impl Drop for Stand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn answer(stream: &mut impl Write, way: Way, mut body: Vec<u8>) -> std::io::Result<()> {
    let mut length = body.len();
    let mut status = 200;
    match way {
        Way::Whole => {}
        Way::Status(code) => {
            status = code;
            body = b"no".to_vec();
            length = 2;
        }
        Way::Page => {
            body = b"<!doctype html><title>Stellarr</title>".to_vec();
            length = body.len();
        }
        Way::Changed => body[0] = b'M',
        Way::Broken => body.truncate(5),
        Way::Endless => {
            write!(stream, "HTTP/1.1 200 Said\r\nConnection: close\r\n\r\n")?;
            loop {
                stream.write_all(&[b'x'; 4096])?;
            }
        }
    }
    let head = format!("HTTP/1.1 {status} Said\r\nContent-Length: {length}");
    write!(stream, "{head}\r\nConnection: close\r\n\r\n")?;
    stream.write_all(&body)
}

#[derive(Debug, PartialEq)]
enum Told {
    Model(Model),
    Done(u64, Option<String>),
}
use Told::Done;

struct Scene {
    asks: Asks,
    told: mpsc::Receiver<Event>,
}
impl Scene {
    async fn next(&mut self) -> Told {
        loop {
            let event = tokio::time::timeout(LONG, self.told.recv()).await;
            match event.expect("the service says something").unwrap() {
                Event::Translation(Update::Asks(_)) => {}
                Event::Translation(Update::Model(model)) => return Told::Model(model),
                Event::Translation(Update::Done(id, made)) => {
                    return Done(id, made.map(|text| text.reveal().to_owned()));
                }
                other => panic!("{other:?}"),
            }
        }
    }
    /// The model's states up to this one, without how the download went on.
    async fn until(&mut self, last: Model) -> Vec<Model> {
        let mut states = vec![];
        loop {
            match self.next().await {
                Told::Model(Model::Fetching(percent)) => assert!(percent < 100),
                Told::Model(model) => {
                    states.push(model);
                    if model == last {
                        return states;
                    }
                }
                done => panic!("{done:?}"),
            }
        }
    }
}

fn ask(text: &str) -> Ask {
    Ask::new(Arc::new(Secret::new(text.into())))
}
fn wish(into: Language, texts: &[&Ask]) -> Wish {
    Wish {
        into: Some(into),
        texts: texts.iter().map(|&ask| ask.clone()).collect(),
        fetch: 0,
    }
}
fn made(ask: &Ask, text: &str) -> Told {
    Done(ask.id, Some(text.into()))
}

fn load(files: [Vec<u8>; 3]) -> Option<Loaded> {
    let of = |pair: &[File; 3]| pair.map(|file| content(file.path));
    assert!(MODELS.iter().any(|pair| of(pair) == files));
    Some(Box::new(|text: &str| {
        if text == "slow" {
            std::thread::sleep(Duration::from_millis(150));
        }
        assert!(text != "broken", "{text}");
        text.to_uppercase()
    }))
}
fn desk() -> Desk {
    Desk::new(load, NEVER)
}
use Language::{English, Polish};
use Model::{Checking, Failed, Missing, Ready, Unavailable};

#[test]
fn the_first_text_brings_the_model_and_the_next_ones_find_it() {
    let stand = Stand::new("first");
    std::fs::create_dir_all(&stand.dir).unwrap();
    for left in ["model of an older version", "half.part"] {
        std::fs::write(stand.dir.join(left), left).unwrap();
    }
    stand.run(desk(), async |scene| {
        // Turned on in the account, it fetches nothing by itself.
        scene.asks.set(wish(English, &[]));
        assert_eq!(scene.until(Missing(1)).await, [Checking, Missing(1)]);
        assert_eq!(stand.asked(), [""; 0]);
        let (one, two) = (ask("cześć"), ask("dzięki"));
        scene.asks.set(wish(English, &[&one, &two]));
        assert_eq!(scene.until(Ready).await, [Ready]);
        assert_eq!(scene.next().await, made(&one, "CZEŚĆ"));
        assert_eq!(scene.next().await, made(&two, "DZIĘKI"));
        assert_eq!(stand.asked(), ["plen/model", "plen/lex", "plen/vocab"]);
        let mut names = MODELS[0].map(|file| file.sha256);
        names.sort_unstable();
        assert_eq!(stand.kept(), names);
        // The other language has a model of its own.
        let three = ask("bye");
        scene.asks.set(wish(Polish, &[&three]));
        assert_eq!(scene.until(Ready).await, [Checking, Ready]);
        assert_eq!(scene.next().await, made(&three, "BYE"));
        assert_eq!(stand.asked(), ["enpl/model", "enpl/lex", "enpl/vocab"]);
    });
    // On the next start both are here.
    stand.run(desk(), async |scene| {
        let text = ask("jutro");
        scene.asks.set(wish(English, &[&text]));
        assert_eq!(scene.until(Ready).await, [Checking, Ready]);
        assert_eq!(scene.next().await, made(&text, "JUTRO"));
        assert_eq!(stand.asked(), [""; 0]);
        assert_eq!(stand.kept().len(), 6);
    });
}

#[test]
fn a_server_with_other_files_is_asked_once() {
    let stand = Stand::new("other");
    for way in [
        Way::Status(404),
        Way::Status(302),
        Way::Page,
        Way::Changed,
        Way::Endless,
    ] {
        stand.answers(&[("plen/lex", way)]);
        let _ = std::fs::remove_dir_all(&stand.dir);
        stand.run(desk(), async |scene| {
            let (one, two) = (ask("cześć"), ask("dzięki"));
            scene.asks.set(wish(English, &[&one]));
            assert_eq!(scene.until(Unavailable).await, [Checking, Unavailable]);
            assert_eq!(scene.next().await, Done(one.id, None));
            scene.asks.set(wish(English, &[&one, &two]));
            assert_eq!(scene.next().await, Done(two.id, None));
            assert_eq!(stand.asked(), ["plen/model", "plen/lex"]);
            // Nothing of it reached the disk.
            assert_eq!(stand.kept(), [MODELS[0][0].sha256]);
        });
    }
}

#[test]
fn a_download_that_broke_is_taken_up_when_it_is_asked_for() {
    let stand = Stand::new("lost");
    stand.answers(&[("plen/vocab", Way::Status(503))]);
    stand.run(desk(), async |scene| {
        let mut wanted = wish(English, &[]);
        wanted.fetch();
        scene.asks.set(wanted.clone());
        assert_eq!(scene.until(Failed).await, [Checking, Failed]);
        assert_eq!(stand.asked(), ["plen/model", "plen/lex", "plen/vocab"]);
        stand.answers(&[("plen/vocab", Way::Broken)]);
        wanted.fetch();
        scene.asks.set(wanted.clone());
        assert_eq!(scene.until(Failed).await, [Failed]);
        assert_eq!(stand.asked(), ["plen/vocab"]);
        stand.answers(&[]);
        // Another scene, after a change of server, asks for nothing.
        scene.asks.set(wish(English, &[]));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(stand.asked(), [""; 0]);
        let text = ask("cześć");
        wanted.fetch();
        wanted.texts.push(text.clone());
        scene.asks.set(wanted);
        assert_eq!(scene.until(Ready).await, [Ready]);
        assert_eq!(scene.next().await, made(&text, "CZEŚĆ"));
        assert_eq!(stand.asked(), ["plen/vocab"]);
    });
}

#[test]
fn a_file_damaged_on_the_disk_never_reaches_the_engine() {
    let stand = Stand::new("damaged");
    std::fs::create_dir_all(&stand.dir).unwrap();
    for file in &MODELS[0][..2] {
        let zeros = vec![0; file.size as usize];
        std::fs::write(stand.dir.join(file.sha256), zeros).unwrap();
    }
    std::fs::write(stand.dir.join(MODELS[0][2].sha256), content("plen/vocab")).unwrap();
    stand.run(desk(), async |scene| {
        let text = ask("cześć");
        scene.asks.set(wish(English, &[&text]));
        assert_eq!(scene.until(Ready).await, [Checking, Ready]);
        // Both are found out at once, and only they are fetched again.
        assert_eq!(scene.until(Ready).await, [Ready]);
        assert_eq!(scene.next().await, made(&text, "CZEŚĆ"));
        assert_eq!(stand.asked(), ["plen/model", "plen/lex"]);
    });
}

#[test]
fn only_what_is_still_wanted_is_translated() {
    let stand = Stand::new("wanted");
    stand.run(desk(), async |scene| {
        let [slow, passed, seen] = ["slow", "passed", "seen"].map(ask);
        scene.asks.set(wish(English, &[&slow, &passed]));
        scene.until(Ready).await;
        tokio::time::sleep(Duration::from_millis(30)).await;
        scene.asks.set(wish(English, &[&seen]));
        // The one under way is finished.
        assert_eq!(scene.next().await, made(&slow, "SLOW"));
        assert_eq!(scene.next().await, made(&seen, "SEEN"));
        // One it cannot do takes nothing from the next.
        let [broken, long, after] = ["broken", &"a".repeat(70_000), "after"].map(ask);
        scene.asks.set(wish(English, &[&broken, &long, &after]));
        assert_eq!(scene.next().await, Done(broken.id, None));
        assert_eq!(scene.next().await, Done(long.id, None));
        assert_eq!(scene.next().await, made(&after, "AFTER"));
        // The same text under a new number is a new question.
        let again = ask("after");
        scene.asks.set(wish(English, &[&again]));
        assert_eq!(scene.next().await, made(&again, "AFTER"));
    });
}

#[test]
fn an_unused_model_is_let_go() {
    static HELD: AtomicUsize = AtomicUsize::new(0);
    struct Model;
    impl Drop for Model {
        fn drop(&mut self) {
            HELD.fetch_sub(1, Ordering::SeqCst);
        }
    }
    async fn held(count: usize) {
        let there = async {
            while HELD.load(Ordering::SeqCst) != count {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(LONG, there).await.unwrap();
    }
    fn load(_: [Vec<u8>; 3]) -> Option<Loaded> {
        HELD.fetch_add(1, Ordering::SeqCst);
        let model = Model;
        Some(Box::new(move |text: &str| {
            let _ = &model;
            text.to_uppercase()
        }))
    }
    let stand = Stand::new("idle");
    // Nothing comes for a while.
    stand.run(Desk::new(load, Duration::from_millis(40)), async |scene| {
        for text in ["one", "two"].map(ask) {
            scene.asks.set(wish(English, &[&text]));
            while !matches!(scene.next().await, Done(..)) {}
            held(0).await;
        }
    });
    // Translation is turned off, or the session ends.
    stand.run(Desk::new(load, NEVER), async |scene| {
        for text in ["one", "two"].map(ask) {
            scene.asks.set(wish(English, &[&text]));
            while !matches!(scene.next().await, Done(..)) {}
            held(1).await;
            scene.asks.set(Wish::default());
            held(0).await;
        }
        scene.asks.set(wish(English, &[&ask("three")]));
        while !matches!(scene.next().await, Done(..)) {}
    });
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    runtime.enable_time().build().unwrap().block_on(held(0));
}

#[test]
fn no_text_is_printed() {
    let text = ask("a private word");
    let asks = Asks::new().0;
    asks.set(wish(English, &[&text]));
    let done = Update::Done(text.id, Some(Secret::new("a private word".into())));
    for printed in [format!("{asks:?}"), format!("{done:?}")] {
        assert!(!printed.contains("private"), "{printed}");
    }
}

/// Files as the app keeps them, readable by nobody else.
#[cfg(unix)]
#[test]
fn a_model_is_written_for_this_person_alone() {
    use std::os::unix::fs::PermissionsExt;
    let stand = Stand::new("mode");
    stand.run(desk(), async |scene| {
        scene.asks.set(wish(English, &[&ask("cześć")]));
        scene.until(Ready).await;
    });
    let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode();
    for file in &MODELS[0] {
        assert_eq!(mode(&stand.dir.join(file.sha256)) & 0o777, 0o600);
    }
}
