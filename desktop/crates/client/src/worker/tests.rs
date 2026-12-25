//! The worker's own loop against a stand-in server on a loopback socket.
use super::*;
use crate::chat_ops::{self, ResultView, uploads::Source};
use crate::social::{self, Upload, View};
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc as std_mpsc,
    },
};

const ROOM: &str = "room";
const WORDS: &[u8] = b"trasa";
const LONG: Duration = Duration::from_secs(15);

#[derive(Default)]
struct Held {
    /// Files the server has whole and has not answered yet.
    files: Mutex<Vec<TcpStream>>,
    /// Whether it was asked for the friends.
    friends: AtomicBool,
}

fn answer(mut stream: TcpStream, status: &str, body: &Value) {
    let body = body.to_string();
    let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}", body.len());
    let _ = write!(stream, "{head}\r\nConnection: close\r\n\r\n{body}");
}

/// Answers one request. No other server opens, and the files are answered
/// only once one was asked for. The directory comes after the friends. The
/// hub and the rest stay quiet.
fn serve(stream: TcpStream, held: &Held, sent: &std_mpsc::Sender<()>) {
    let mut stream = BufReader::new(stream);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if stream.read_line(&mut head).unwrap_or(0) == 0 {
            return;
        }
    }
    let lower = head.to_lowercase();
    let length = lower
        .lines()
        .find_map(|l| l.strip_prefix("content-length: "));
    let mut body = vec![0; length.map_or(0, |n| n.parse().unwrap())];
    stream.read_exact(&mut body).unwrap();
    let mut stream = stream.into_inner();
    match head.split_whitespace().nth(1) {
        Some("/api/social") => {
            let list = json!({
                "requests": [], "friends": [], "blocked": [],
                "conversations": [{
                    "id": "dm", "unread": 0, "encryption": { "state": "off" },
                    "peer": { "id": "maja", "username": "maja", "displayName": "Maja" },
                }],
            });
            held.friends.store(true, Ordering::SeqCst);
            answer(stream, "200 OK", &list)
        }
        Some("/api/servers/discover") => {
            let started = Instant::now();
            while !held.friends.load(Ordering::SeqCst) && started.elapsed() < LONG {
                std::thread::sleep(Duration::from_millis(5));
            }
            answer(stream, "200 OK", &json!([]))
        }
        Some("/api/uploads/images") => {
            held.files.lock().unwrap().push(stream);
            let _ = sent.send(());
        }
        Some("/api/bootstrap") => {
            answer(stream, "503 Service Unavailable", &json!({}));
            let file = json!({
                "id": "file-1", "name": "trasa.txt", "size": WORDS.len(),
                "contentType": "text/plain", "isVoiceMessage": false, "previewUrl": null,
            });
            for stream in held.files.lock().unwrap().drain(..) {
                answer(stream, "200 OK", &file)
            }
        }
        _ => {
            let _ = stream.read_to_end(&mut vec![]);
        }
    }
}

/// The server, and word of each file it has.
fn stand() -> (Arc<Api>, std_mpsc::Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = Api {
        origin: format!("http://{}", listener.local_addr().unwrap()),
        cookie: "mock=only".parse().unwrap(),
        server: "here".into(),
        client: reqwest::Client::new(),
    };
    let (told, sent) = std_mpsc::channel();
    let held = Arc::<Held>::default();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (stream, held, told) = (stream.unwrap(), held.clone(), told.clone());
            std::thread::spawn(move || serve(stream, &held, &told));
        }
    });
    (Arc::new(api), sent)
}

/// A session on the server "here" with no room open.
fn session_of(api: Arc<Api>, out: &Output) -> Chat<'_> {
    let scope = Scope {
        origin: api.origin.clone(),
        user_id: "me".into(),
        server_id: api.server.clone(),
        channel_id: String::new(),
    };
    let layout = chat_ops::admin::order::Layout {
        rooms: vec![],
        sections: vec![],
    };
    Chat {
        layout: Arc::new(layout),
        marks: unread::Marks::new("me", Default::default()),
        catchup: catchup::Catchup::default(),
        vault: crate::e2ee::Vault::default(),
        wallpaper: tokio::sync::watch::channel(Default::default()).0,
        back: tokio::sync::watch::channel(()).0,
        photos: mpsc::channel(1).0,
        images: mpsc::channel(1).0,
        api,
        cache: load(None, scope, Playing::default()),
        recent: VecDeque::new(),
        dir: None,
        out,
        ids: vec![ROOM.into()],
        servers: ["here", "other"]
            .map(|id| crate::ServerInfo {
                id: id.into(),
                name: id.into(),
                icon_url: None,
            })
            .into(),
        faces: HashSet::new(),
        save_at: None,
        authorized: true,
        offline: false,
        recheck: recheck::Recheck::default(),
        held: held::Held::default(),
        shown: None,
    }
}

/// A session as long as `person` uses it: with their commands, and the news
/// they are shown.
async fn used_by(
    api: Arc<Api>,
    person: impl AsyncFnOnce(mpsc::Sender<Command>, mpsc::Receiver<Event>),
) {
    let (events, shown) = mpsc::channel(256);
    let out = Output {
        events,
        wake: Box::new(|| {}),
    };
    let mut chat = session_of(api, &out);
    let (commands, mut asked) = mpsc::channel(16);
    let (emoji, _) = tokio::sync::watch::channel(());
    let (_calls, mut call_keys) = mpsc::channel(1);
    let mut own = presence::Own::default();
    let mut saves = chat_ops::saves::Jobs::default();
    tokio::select! {
        _ = chat.listen(&mut asked, emoji, &mut call_keys, &mut own, &mut saves) => {
            panic!("the session ended")
        }
        () = person(commands, shown) => {}
    }
}

#[tokio::test]
async fn files_on_their_way_go_on_when_another_server_does_not_open() {
    let (api, sent) = stand();
    let source = Source::Bytes {
        name: "trasa.txt".into(),
        data: WORDS.into(),
    };
    let private = chat_ops::uploads::Waiting::from(source.clone());
    used_by(api, async |commands, mut shown| {
        let ask = async |command| assert!(commands.send(command).await.is_ok());
        ask(Command::Chat(ROOM.into(), chat_ops::Op::Attach(7, source))).await;
        ask(Command::Social(social::Op::Attach {
            conversation: "dm".into(),
            peer: "maja".into(),
            file: private.clone(),
            sealed: false,
        }))
        .await;
        let both = move || (0..2).all(|_| sent.recv_timeout(LONG).is_ok());
        assert!(tokio::task::spawn_blocking(both).await.unwrap());
        ask(Command::Server("other".into())).await;
        // The refusal, then each file on the server, in any order.
        let (mut refused, mut up) = (false, [false; 2]);
        while up != [true; 2] {
            let event = tokio::time::timeout(LONG, shown.recv()).await;
            match event.expect("news of both files").unwrap() {
                Event::SwitchFailed => refused = true,
                Event::Chat(room, ResultView::ChipReady { chip: 7, .. }) if room == ROOM => {
                    up[0] = refused
                }
                Event::Social(View::Upload(id, Upload::Ready(_))) if id == private.id => {
                    up[1] = refused
                }
                _ => {}
            }
        }
    })
    .await;
}

#[tokio::test]
async fn the_friends_are_asked_for_while_a_command_waits_for_its_answer() {
    let (api, _sent) = stand();
    used_by(api, async |commands, mut shown| {
        let discover = chat_ops::Op::Servers(chat_ops::servers::Request::Discover);
        let command = Command::Chat(String::new(), discover);
        assert!(commands.send(command).await.is_ok());
        let (mut listed, mut friends) = (false, false);
        while !(listed && friends) {
            let event = tokio::time::timeout(LONG / 2, shown.recv()).await;
            match event.expect("both lists").unwrap() {
                Event::Chat(_, ResultView::Servers(_)) => listed = true,
                Event::Social(View::Sync(_)) => friends = true,
                _ => {}
            }
        }
    })
    .await;
}
