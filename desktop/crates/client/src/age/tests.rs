//! The server's age read from stand-in servers on loopback sockets.
use super::*;
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    time::Duration,
};
use tokio::sync::mpsc;

const LONG: Duration = Duration::from_secs(15);
const ABOUT: &str = "GET /.well-known/stellarr/client";
const SILENT: [Age; 0] = [];
const GIFS: &str = "GET /api/config/gifs signed in";

/// What a server answers, as a status and a body. None leaves the request
/// without an answer.
type Answer = Option<(u16, String)>;

struct Stand {
    api: Api,
    about: Arc<Mutex<Answer>>,
    asked: Arc<Mutex<Vec<String>>>,
}
impl Stand {
    fn new(about: Answer, gifs: u16) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Api {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            cookie: "mock=only".parse().unwrap(),
            server: "here".into(),
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_millis(1500))
                .build()
                .unwrap(),
        };
        let (about, asked) = (Arc::new(Mutex::new(about)), Arc::<Mutex<_>>::default());
        let stand = Self {
            api,
            about: about.clone(),
            asked: asked.clone(),
        };
        std::thread::spawn(move || {
            let mut unanswered = vec![];
            for stream in listener.incoming() {
                let stream = stream.unwrap();
                let Some(request) = request(&stream) else {
                    continue;
                };
                let answer = match request.as_str() {
                    ABOUT => about.lock().unwrap().clone(),
                    _ => Some((gifs, "{}".into())),
                };
                asked.lock().unwrap().push(request);
                match answer {
                    Some((status, body)) => reply(&stream, status, &body),
                    None => unanswered.push(stream),
                }
            }
        });
        stand
    }
    fn named(version: &str) -> Self {
        Self::new(about(version), 200)
    }
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
    /// What the app is told when a session opens and nothing happens to its
    /// connection.
    async fn tells(&self) -> Vec<Age> {
        let (events, mut told) = mpsc::channel(8);
        let out = Output {
            events,
            wake: Box::new(|| {}),
        };
        // With the other end gone no return of the connection is waited for.
        let (_, back) = watch::channel(());
        let done = serve(self.api.clone(), back, &out);
        tokio::time::timeout(LONG, done).await.unwrap();
        std::iter::from_fn(|| told.try_recv().ok())
            .map(age)
            .collect()
    }
}
fn age(event: Event) -> Age {
    match event {
        Event::ServerAge(age) => age,
        other => panic!("{other:?}"),
    }
}
/// The answer of a server of that version.
fn about(version: &str) -> Answer {
    let about = json!({"product":"stellarr","instanceName":"Test","serverVersion":version});
    Some((200, about.to_string()))
}
/// The request line, and whether it came with the session.
fn request(stream: &TcpStream) -> Option<String> {
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if reader.read_line(&mut head).unwrap_or(0) == 0 {
            return None;
        }
    }
    let line = head.split(" HTTP/1.1").next()?.to_owned();
    let signed_in = head.to_lowercase().contains("\r\ncookie: mock=only\r\n");
    Some(line + if signed_in { " signed in" } else { "" })
}
fn reply(mut stream: &TcpStream, status: u16, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status} Said\r\nLocation: /login\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}
fn older(version: &str) -> Age {
    Age::Older(Version::read(version))
}

#[test]
fn versions_are_read_and_compared_by_number() {
    let read = |text| Version::read(text);
    assert_eq!(read("0.7.0"), Some(Version(0, 7, 0)));
    assert_eq!(read("0.6.1+3f9c2e1"), Some(Version(0, 6, 1)));
    assert_eq!(read("0.7.0-rc.1"), Some(EXPECTED));
    assert!(read("0.10.0") > read("0.9.9") && read("1.0.0") > read("0.10.0"));
    for unclear in [
        "", "dev", "0.7", "0.7.0.1", "0..1", "v0.7.0", "0.7.x", "+1.2.3",
    ] {
        assert_eq!(read(unclear), None, "{unclear}");
    }
    assert_eq!(Version(0, 6, 1).to_string(), "0.6.1");
}

#[tokio::test]
async fn an_older_server_is_told_with_its_version() {
    for version in ["0.6.1", "0.2.0", "0.1.1", "0.6.2+3f9c2e1"] {
        let stand = Stand::named(version);
        assert_eq!(stand.tells().await, [older(version)], "{version}");
        assert_eq!(stand.asked(), [ABOUT]);
    }
}

#[tokio::test]
async fn a_new_server_is_asked_once_and_nothing_is_said() {
    for version in ["0.7.0", "0.7.1", "0.10.0", "1.0.0"] {
        let stand = Stand::named(version);
        assert_eq!(stand.tells().await, SILENT, "{version}");
        assert_eq!(stand.asked(), [ABOUT]);
        // Another session on it, after a switch to another of its servers.
        assert_eq!(stand.tells().await, SILENT);
        assert!(stand.asked().is_empty());
    }
}

#[tokio::test]
async fn a_build_without_a_version_is_old_when_it_lacks_what_is_expected() {
    for version in ["dev", "0.1.0"] {
        let old = Stand::new(about(version), 404);
        assert_eq!(old.tells().await, [Age::Older(None)], "{version}");
        assert_eq!(old.asked(), [ABOUT, GIFS]);
        let new = Stand::new(about(version), 200);
        assert_eq!(new.tells().await, SILENT, "{version}");
        // The session ended, or the server or the way to it fails.
        for status in [302, 401, 403, 429, 500, 502, 503] {
            let unclear = Stand::new(about(version), status);
            assert_eq!(unclear.tells().await, SILENT, "{version} {status}");
        }
    }
}

#[tokio::test]
async fn a_server_that_fails_is_not_called_old() {
    let old = json!({"product":"stellarr","serverVersion":"0.6.1"}).to_string();
    let other = json!({"product":"other","serverVersion":"0.6.1"}).to_string();
    let page = "<!doctype html><title>Sign in</title>";
    for (status, body) in [
        (500, old.as_str()),
        (503, old.as_str()),
        (502, page),
        (404, "{}"),
        (401, "{}"),
        (429, "{}"),
        (302, ""),
        (200, page),
        (200, "{}"),
        (200, &old[..old.len() - 4]),
        (200, other.as_str()),
    ] {
        // The rest of the server would answer as an old one does.
        let stand = Stand::new(Some((status, body.into())), 404);
        assert_eq!(stand.tells().await, SILENT, "{status} {body}");
        assert_eq!(stand.asked(), [ABOUT]);
    }
    // One that takes too long.
    let late = Stand::new(None, 404);
    assert_eq!(late.tells().await, SILENT);
    assert_eq!(late.asked(), [ABOUT]);
    // What it is comes out the next time it answers.
    *late.about.lock().unwrap() = about("0.6.1");
    assert_eq!(late.tells().await, [older("0.6.1")]);
}

#[tokio::test]
async fn an_update_of_the_server_is_noticed_when_the_connection_is_back() {
    let stand = Stand::named("0.6.1");
    let (events, mut told) = mpsc::channel(8);
    let out = Output {
        events,
        wake: Box::new(|| {}),
    };
    let (back, returned) = watch::channel(());
    let person = async {
        assert_eq!(age(told.recv().await.unwrap()), older("0.6.1"));
        assert_eq!(stand.asked(), [ABOUT]);
        // It restarts with a page of its proxy in the meantime.
        *stand.about.lock().unwrap() = Some((502, "<html>".into()));
        back.send_replace(());
        while stand.asked().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        *stand.about.lock().unwrap() = about("0.6.2");
        back.send_replace(());
        assert_eq!(age(told.recv().await.unwrap()), older("0.6.2"));
        *stand.about.lock().unwrap() = about("0.7.0");
        back.send_replace(());
        assert_eq!(age(told.recv().await.unwrap()), Age::Right);
    };
    let both = async { tokio::join!(serve(stand.api.clone(), returned, &out), person) };
    tokio::time::timeout(LONG, both).await.unwrap();
    // The next session has nothing to ask or say.
    stand.asked();
    assert_eq!(stand.tells().await, SILENT);
    assert!(stand.asked().is_empty());
}

#[tokio::test]
async fn what_the_sign_in_page_read_is_not_asked_again() {
    let read = |stand: &Stand, version: &str| {
        let about = json!({"product":"stellarr","serverVersion":version});
        super::older(&stand.api.origin, &about)
    };
    let new = Stand::named("0.7.0");
    assert_eq!(read(&new, "0.7.0"), None);
    assert_eq!(new.tells().await, SILENT);
    assert!(new.asked().is_empty());
    // An old one is said at once, and asked whether it still is.
    let old = Stand::named("0.6.1");
    assert_eq!(read(&old, "0.6.1"), Some(Version(0, 6, 1)));
    assert_eq!(old.tells().await, [older("0.6.1")]);
    assert_eq!(old.asked(), [ABOUT]);
    *old.about.lock().unwrap() = about("0.7.0");
    assert_eq!(old.tells().await, [older("0.6.1"), Age::Right]);
    // A build without a version is told apart after the sign-in only.
    let unnumbered = Stand::new(about("dev"), 404);
    assert_eq!(read(&unnumbered, "dev"), None);
    assert_eq!(unnumbered.tells().await, [Age::Older(None)]);
}

#[test]
fn a_closed_notice_stays_closed_until_the_app_or_the_server_changes() {
    let dir = std::env::temp_dir().join(format!("stellarr-age-{}", crate::new_message_id()));
    let here = under(&dir, "https://chat.example.test");
    let old = Version::read("0.6.1");
    assert!(!closed(&here, old) && !closed(&here, None));
    close(&here, old).unwrap();
    assert!(closed(&here, old));
    // The server was updated, though not far enough, or names no version.
    assert!(!closed(&here, Version::read("0.6.2")) && !closed(&here, None));
    // Another server has a notice of its own.
    assert!(!closed(&under(&dir, "https://other.example.test"), old));
    // The next version of the app says it again.
    let before = Closed {
        app: "0.0.9".into(),
        server: old,
    };
    crate::layout::keep(&here, before).unwrap();
    assert!(!closed(&here, old));
    close(&here, None).unwrap();
    assert!(closed(&here, None) && !closed(&here, old));
    std::fs::write(&here, b"{not json").unwrap();
    assert!(!closed(&here, None));
    std::fs::remove_dir_all(dir).unwrap();
}

/// The repository's file at `path`.
fn repository(path: &str) -> PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../..")).join(path)
}

#[test]
fn the_newest_release_notes_name_the_expected_server() {
    let notes = std::fs::read_dir(repository("desktop/releases")).unwrap();
    let newest = notes
        .map(|entry| entry.unwrap().path())
        .filter_map(|path| Some((Version::read(path.file_stem()?.to_str()?)?, path)))
        .max()
        .unwrap()
        .1;
    let text = std::fs::read_to_string(&newest).unwrap();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let named = format!("Stellarr {EXPECTED} or later");
    assert!(text.contains(&named), "{}: {named}", newest.display());
}

#[test]
fn a_server_built_from_this_tree_is_not_called_old() {
    let workspace = std::fs::read_to_string(repository("api/Cargo.toml")).unwrap();
    let version = workspace
        .lines()
        .find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
        .unwrap();
    let about = json!({"product":"stellarr","serverVersion":version});
    let age = named(&about).map(Age::of);
    assert!(matches!(age, None | Some(Age::Right)), "{version}");
}
