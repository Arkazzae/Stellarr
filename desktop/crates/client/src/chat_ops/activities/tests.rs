use super::*;
use crate::new_message_id;
use std::{
    fs,
    io::{BufRead, BufReader},
    net::SocketAddr,
    path::PathBuf,
    process::{Child, Stdio},
    time::Duration,
};
mod fixture {
    use super::*;
    use std::sync::mpsc;
    include!("../../../tests/support/server.rs");
    pub(super) fn start() -> (impl Drop, String, String, PathBuf) {
        started(server())
    }
    pub(super) fn start_with(settings: &[(&str, &str)]) -> (impl Drop, String, String, PathBuf) {
        started(server_with(settings))
    }
    fn started((instance, code): (Server, String)) -> (impl Drop, String, String, PathBuf) {
        let db = instance.dir.join("db/stellarr.db");
        let origin = instance.origin.clone();
        (instance, code, origin, db)
    }
}
async fn event(receiver: &mut mpsc::Receiver<Event>) -> View {
    let Some(Event::Chat(_, ResultView::Activity(v))) =
        tokio::time::timeout(Duration::from_secs(30), receiver.recv())
            .await
            .unwrap()
    else {
        panic!("missing activity event")
    };
    *v
}
/// The first activity event that passes `wanted`; timer reads may come first.
async fn until(receiver: &mut mpsc::Receiver<Event>, wanted: impl Fn(&View) -> bool) -> View {
    loop {
        let view = event(receiver).await;
        if wanted(&view) {
            return view;
        }
    }
}
/// Waits until the list has renewed the seat twice more, and tells how often
/// it has by then.
async fn renewed_twice(script: &std::sync::Mutex<scripted::Script>) -> usize {
    let renewals = || script.lock().unwrap().renewals;
    let wanted = renewals() + 2;
    let end = Instant::now() + Duration::from_secs(60);
    while renewals() < wanted {
        assert!(Instant::now() < end, "the seat was not renewed");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    renewals()
}
fn state_of(view: View) -> State {
    match view {
        View::Update(_, state) => *state,
        other => panic!("{other:?}"),
    }
}
fn quiz(state: &State) -> Board {
    state.quiz().expect("a quiz").clone()
}
/// A disposable server with its owner signed in, and its database.
async fn signed_in() -> (impl Drop, Api, stellarr_cache::Scope, PathBuf) {
    sign_in(fixture::start()).await
}
async fn sign_in<S>(
    (server, code, origin, db): (S, String, String, PathBuf),
) -> (S, Api, stellarr_cache::Scope, PathBuf) {
    let mut headers = reqwest::header::HeaderMap::new();
    for (key, value) in [
        ("x-stellarr-client", "desktop-linux"),
        ("x-stellarr-client-version", env!("CARGO_PKG_VERSION")),
        ("host", "chat.test"),
        ("origin", "https://chat.test"),
        ("x-forwarded-host", "chat.test"),
        ("x-forwarded-proto", "https"),
    ] {
        headers.insert(key, value.parse().unwrap());
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .default_headers(headers)
        .build()
        .unwrap();
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("{origin}/api/auth/register"))
        .header("origin", &origin)
        .header("x-stellarr-client", "desktop-linux")
        .header("x-stellarr-client-version", env!("CARGO_PKG_VERSION"))
        .json(&json!({
            "username":"owner","displayName":"Owner","email":"owner@example.test",
            "password":format!("Qa7!{}",new_message_id()),"setupCode":code
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let cookie = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|line| line.to_str().ok()?.split(';').next())
        .find(|pair| {
            pair.contains("stellarr-session=") || pair.starts_with("stellarr-dev-session=")
        })
        .unwrap()
        .parse()
        .unwrap();
    let api = Api {
        client,
        cookie,
        origin,
        server: String::new(),
    };
    let boot: Value = read(api.session(api.client.get(format!("{}/api/bootstrap", api.origin))))
        .await
        .unwrap();
    let scope = stellarr_cache::Scope {
        user_id: boot["user"]["id"].as_str().unwrap().into(),
        channel_id: boot["channels"][0]["id"].as_str().unwrap().into(),
        server_id: boot["server"]["id"].as_str().unwrap().into(),
        origin: api.origin.clone(),
    };
    (server, api, scope, db)
}
/// A page's session call as the host page relays it.
fn relayed(input: Value) -> Value {
    json!({"kind":"call","input":input})
}
/// One bridge request and its answer, as the app hands them over.
async fn ask(caller: &Caller, body: Value) -> (bool, Value) {
    let (tx, rx) = tokio::sync::oneshot::channel();
    caller.call(
        body.to_string(),
        Box::new(move |ok, text| {
            let _ = tx.send((ok, text));
        }),
    );
    let (ok, text) = tokio::time::timeout(Duration::from_secs(8), rx)
        .await
        .unwrap()
        .unwrap();
    (ok, serde_json::from_str(&text).unwrap())
}
fn sql(db: &Path, query: String) {
    assert!(
        std::process::Command::new("sqlite3")
            .arg(db)
            .arg(query)
            .status()
            .unwrap()
            .success()
    )
}
fn orbita() -> (PathBuf, String) {
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/activities/orbita");
    let manifest = fs::read_to_string(package.join("stellarr.json"))
        .unwrap()
        .replace('\'', "''");
    (package, manifest)
}
/// Installs the example quiz under `activity`, declared as the manifest
/// says, and gives back the install.
fn install_quiz(db: &Path, activity: &str) -> String {
    let id = new_message_id().to_uppercase();
    let digest = "b".repeat(64);
    let (package, manifest) = orbita();
    let manifest = manifest.replace("\"orbita\"", &format!("\"{activity}\""));
    sql(db, format!("INSERT INTO ActivityInstalls(Id,Source,Activity,Digest,Enabled) VALUES('{id}','https://github.com/test/{activity}','{activity}','{digest}',1);
 INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES('{id}','{digest}','commit','release','{manifest}',200);
 INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES('{id}','{digest}','quiz.json',readfile('{}'));
 INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES('{id}','{digest}','orbita.png',readfile('{}'));",
        package.join("quiz.json").display(),
        package.join("orbita.png").display()));
    id
}
#[tokio::test]
#[ignore = "uses disposable STELLARR_API_BIN and sqlite3"]
async fn real_activity() {
    let (_server, api, scope, db) = signed_in().await;
    let install = install_quiz(&db, "orbita");
    let digest = "b".repeat(64);
    let (package, manifest) = orbita();
    let sql = |query: String| sql(&db, query);
    let (tx, mut rx) = mpsc::channel(4);
    let run = |request| execute(&api, &scope, request, tx.clone());
    let list = || run(Request::List("personal".into()));
    let View::Catalogue(_, mut library) = list().await.unwrap() else {
        panic!()
    };
    let entry = library.activities.remove(0);
    // The list names the package's icon on this server, where it downloads.
    let icon = entry
        .artwork
        .icon
        .clone()
        .expect("the manifest declares an icon");
    assert_eq!(
        crate::images::activity_art(&icon),
        Some(crate::images::Art::Icon)
    );
    let response = api
        .session(api.client.get(format!("{}{icon}", api.origin)))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    let launch = || run(Request::Launch("personal".into(), Box::new(entry.clone())));
    let View::Playing(_, handle, state) = launch().await.unwrap() else {
        panic!()
    };
    assert!(state.presence.host);
    assert_eq!(state.presence.players, ["Owner"]);
    let mut board = quiz(&state);
    for answer in [1, 0, 2, 1, 0] {
        assert!(handle.submit(Input::Quiz(Move::Answer(board.revision, answer))));
        let next = quiz(&state_of(event(&mut rx).await));
        assert_eq!(next.revision, board.revision + 1);
        board = next;
    }
    assert!(board.finished());
    assert_eq!(board.best, 5);
    drop(handle);
    let closed = until(&mut rx, |v| matches!(v, View::Closed(..))).await;
    assert!(matches!(closed, View::Closed(_, LEFT)));
    let View::Playing(_, first, state) = launch().await.unwrap() else {
        panic!()
    };
    let board = quiz(&state);
    assert_eq!(board.best, 5);
    assert_eq!(board.revision, 0);
    // Opening the same session again, as from another device, takes the
    // seat. The first room says so and its exit leaves the new seat alone.
    let View::Playing(_, second, state) = launch().await.unwrap() else {
        panic!()
    };
    let board = quiz(&state);
    let closed = until(&mut rx, |v| matches!(v, View::Closed(..))).await;
    assert!(matches!(closed, View::Closed(ref id, TAKEN) if *id == first.id));
    assert!(second.submit(Input::Quiz(Move::Answer(board.revision, 1))));
    let next = quiz(&state_of(
        until(
            &mut rx,
            |v| matches!(v, View::Update(_, s) if s.quiz().is_some_and(|b| !b.answers.is_empty())),
        )
        .await,
    ));
    assert_eq!(next.answers, [1]);
    assert!(second.submit(Input::End));
    assert!(matches!(event(&mut rx).await, View::Closed(_, FINISHED)));
    drop(first);
    sql(format!(
        "UPDATE ActivityFiles SET Content=x'7B7D' WHERE Install='{id}'",
        id = install
    ));
    assert!(matches!(launch().await.unwrap(), View::Refused(_, _, _)));
    let View::Catalogue(_, library) = list().await.unwrap() else {
        panic!()
    };
    assert!(!library.activities[0].running);
    // A package without a declaration runs as a page, which reads and
    // writes its room itself through the app.
    let web = new_message_id().to_uppercase();
    let manifest = manifest
        .replace("[native:quiz-v1] ", "")
        .replace("\"orbita\"", "\"orbita-web\"")
        .replace(
            "\"seats\"",
            "\"permissions\": [\"storage.shared\"],\n  \"seats\"",
        );
    sql(format!("INSERT INTO ActivityInstalls(Id,Source,Activity,Digest,Enabled) VALUES('{web}','https://github.com/test/web','orbita-web','{digest}',1);
 INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES('{web}','{digest}','commit','release','{manifest}',200);
 INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES('{web}','{digest}','index.html',readfile('{}'));",
        package.join("index.html").display()));
    let View::Catalogue(_, library) = list().await.unwrap() else {
        panic!()
    };
    let page = library
        .activities
        .iter()
        .find(|e| e.install.eq_ignore_ascii_case(&web))
        .unwrap()
        .clone();
    assert_eq!(page.support(), Support::Page);
    let View::Playing(_, handle, state) = run(Request::Launch("personal".into(), Box::new(page)))
        .await
        .unwrap()
    else {
        panic!()
    };
    let shown = state.page().unwrap();
    assert!(
        shown.src.starts_with("https://chat.test/_activity/") && shown.src.ends_with("/index.html")
    );
    assert_eq!(shown.origin, "https://chat.test");
    assert_eq!(shown.permissions, ["storage.shared"]);
    assert!(shown.files);
    let caller = handle.caller().unwrap();
    let frame = new_message_id();
    let (ok, opened) = ask(
        &caller,
        relayed(json!({"op":"open","initialState":{},"frame":frame})),
    )
    .await;
    assert!(ok, "{opened}");
    assert!(
        opened["me"]["id"]
            .as_str()
            .unwrap()
            .eq_ignore_ascii_case(&scope.user_id)
    );
    let seen = state_of(
        until(
            &mut rx,
            |v| matches!(v, View::Update(_, s) if s.presence.players == ["Owner"]),
        )
        .await,
    );
    assert!(seen.presence.host);
    // A write and a read of the shared state.
    let write = json!({"op":"write","sequence":1,"patch":{"n":1},"frame":frame});
    let (ok, written) = ask(&caller, relayed(write)).await;
    assert!(ok, "{written}");
    let (ok, read) = ask(
        &caller,
        relayed(json!({"op":"read","after":0,"frame":frame})),
    )
    .await;
    assert!(ok, "{read}");
    assert_eq!(
        read["changes"].as_array().unwrap().last().unwrap()["state"],
        json!({"n":1})
    );
    // What the room refuses comes back as the web's frame hears it.
    let (ok, refused) = ask(&caller, relayed(json!({"op":"dance","frame":frame}))).await;
    assert!(!ok);
    assert_eq!(
        refused,
        json!({"error":"Unknown session operation.","status":400})
    );
    // A shared file goes up and comes back with its type.
    let put = json!({"kind":"filePut","scope":"mine","name":"notatka.txt","type":"text/plain",
        "frame":frame,"data":data_encoding::BASE64.encode("Orbita".as_bytes())});
    let (ok, kept) = ask(&caller, put).await;
    assert!(ok, "{kept}");
    let get = json!({"kind":"fileGet","scope":"mine","file":kept["id"],"frame":frame});
    let (ok, got) = ask(&caller, get).await;
    assert!(ok, "{got}");
    assert_eq!(got["type"], "text/plain");
    assert_eq!(
        got["data"],
        data_encoding::BASE64.encode("Orbita".as_bytes())
    );
    // A reload lets the old frame go: the room hears it disconnected.
    assert!(handle.submit(Input::Reload));
    until(
        &mut rx,
        |v| matches!(v, View::Update(_, s) if s.page().is_some_and(|p| p.load == 1)),
    )
    .await;
    let read = |frame: &str| relayed(json!({"op":"read","frame":frame}));
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let (ok, refused) = ask(&caller, read(&frame)).await;
        if !ok && refused["status"] == 409 {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{refused}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The new frame opens; the old one's refusal no longer ends the room.
    let new = new_message_id();
    let (ok, opened) = ask(
        &caller,
        relayed(json!({"op":"open","initialState":{},"frame":new})),
    )
    .await;
    assert!(ok, "{opened}");
    let (ok, refused) = ask(&caller, read(&frame)).await;
    assert!(!ok);
    assert_eq!(refused["status"], 403);
    assert!(ask(&caller, read(&new)).await.0);
    drop(handle);
    let closed = until(&mut rx, |v| matches!(v, View::Closed(..))).await;
    assert!(matches!(closed, View::Closed(_, LEFT)));
    let View::Catalogue(_, library) = list().await.unwrap() else {
        panic!()
    };
    assert!(library.activities.iter().all(|e| !e.running));
}

/// On a server with an activity domain a launch brings a ticket: the app
/// trades it for the cookie that the release's own origin gives its files by.
#[tokio::test]
#[ignore = "uses disposable STELLARR_API_BIN and sqlite3"]
async fn real_activity_with_an_origin_of_its_own() {
    let (_server, api, scope, db) = sign_in(fixture::start_with(&[
        ("STELLARR_ACTIVITY_DOMAIN", "games.test"),
        ("STELLARR_ACTIVITY_ORIGIN", "https://chat.test"),
    ]))
    .await;
    let native = install_quiz(&db, "orbita");
    let web = install_quiz(&db, "kometa");
    let (package, _) = orbita();
    sql(&db, format!("UPDATE ActivityVersions SET Manifest=replace(Manifest,'[native:quiz-v1] ','') WHERE Install='{web}';
 INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES('{web}','{digest}','index.html',readfile('{}'));",
        package.join("index.html").display(), digest = "b".repeat(64)));
    let (tx, mut rx) = mpsc::channel(4);
    let run = |request| execute(&api, &scope, request, tx.clone());
    let View::Catalogue(_, library) = run(Request::List("personal".into())).await.unwrap() else {
        panic!()
    };
    let launch = |install: &str| {
        let mut entries = library.activities.iter();
        let entry = entries.find(|e| e.install.eq_ignore_ascii_case(install));
        run(Request::Launch(
            "personal".into(),
            Box::new(entry.unwrap().clone()),
        ))
    };
    // A quiz's questions come from there too.
    let View::Playing(_, handle, state) = launch(&native).await.unwrap() else {
        panic!()
    };
    assert_eq!(quiz(&state).total, 5);
    drop(handle);
    until(&mut rx, |v| matches!(v, View::Closed(..))).await;
    let View::Playing(_, handle, state) = launch(&web).await.unwrap() else {
        panic!()
    };
    let shown = state.page().unwrap();
    let host = shown.src.strip_prefix("https://").unwrap();
    let host = host.strip_suffix("/index.html").unwrap();
    let (label, domain) = host.split_once('.').unwrap();
    assert_eq!((label.len(), domain), (48, "games.test"));
    assert_eq!(shown.origin, "https://chat.test");
    // The cookie opens the release's files as often as the page needs them,
    // and nothing opens them without it.
    let cookie = shown.cookie.as_ref().unwrap();
    let file = |cookie: Option<String>| {
        let request = api
            .client
            .get(format!("{}/_activity-files/index.html", api.origin))
            .header("host", host);
        match cookie {
            Some(cookie) => request.header("cookie", cookie),
            None => request,
        }
        .send()
    };
    for _ in 0..2 {
        let answer = file(Some(format!("{}={}", cookie.name, cookie.value))).await;
        assert_eq!(answer.unwrap().status(), 200);
    }
    assert_eq!(file(None).await.unwrap().status(), 403);
    // The room is the instance's, as for any other activity.
    let open = json!({"op":"open","initialState":{},"frame":new_message_id()});
    let (ok, opened) = ask(&handle.caller().unwrap(), relayed(open)).await;
    assert!(ok, "{opened}");
}

/// The host swaps the voice channel's activity for another: the one that
/// ran ends for the people in it and the channel lists the new one.
#[tokio::test]
#[ignore = "uses disposable STELLARR_API_BIN and sqlite3"]
async fn real_activity_swap_on_a_voice_channel() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
    let (_server, api, scope, db) = signed_in().await;
    let first = install_quiz(&db, "orbita");
    let second = install_quiz(&db, "kometa");
    let channel: Value = read(
        api.session(
            api.client
                .post(format!("{}/api/admin/channels", api.origin))
                .json(&json!({"name":"Głos","kind":"voice"})),
        ),
    )
    .await
    .unwrap();
    let voice = channel["id"].as_str().unwrap().to_owned();
    // A seat in the voice channel, held by the hub connection.
    let url = format!(
        "{}/hubs/app?serverId={}",
        api.origin.replace("http://", "ws://"),
        scope.server_id
    );
    let mut request = url.into_client_request().unwrap();
    for (key, value) in [
        ("host", "chat.test"),
        ("origin", "https://chat.test"),
        ("x-forwarded-host", "chat.test"),
        ("x-forwarded-proto", "https"),
        ("sec-websocket-protocol", "stellarr.v1"),
        ("x-stellarr-client", "desktop-linux"),
        ("x-stellarr-client-version", env!("CARGO_PKG_VERSION")),
    ] {
        request.headers_mut().insert(key, value.parse().unwrap());
    }
    request.headers_mut().insert("cookie", api.cookie.clone());
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        while let Some(Ok(Message::Text(data))) = socket.next().await {
            let frame: Value = serde_json::from_str(&data).unwrap();
            match frame["type"].as_str() {
                Some("ready") => socket
                    .send(Message::text(
                        json!({"type":"call","id":1,"method":"JoinVoice","args":[voice]})
                            .to_string(),
                    ))
                    .await
                    .unwrap(),
                Some("error") => panic!("could not join voice: {frame}"),
                Some("result") if frame["id"] == 1 => break,
                _ => {}
            }
        }
    })
    .await
    .expect("no voice seat");
    let (tx, mut rx) = mpsc::channel(8);
    let run = |request| execute(&api, &scope, request, tx.clone());
    let View::Catalogue(_, library) = run(Request::List(voice.clone())).await.unwrap() else {
        panic!()
    };
    let pick = |install: &str| {
        library
            .activities
            .iter()
            .find(|e| e.install.eq_ignore_ascii_case(install))
            .unwrap()
            .clone()
    };
    let (orbita, kometa) = (pick(&first), pick(&second));
    let View::Playing(_, running, state) = run(Request::Launch(voice.clone(), Box::new(orbita)))
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(state.presence.host);
    // Another activity is never launched over the running one by accident.
    let refused = run(Request::Launch(voice.clone(), Box::new(kometa.clone())))
        .await
        .unwrap();
    assert!(matches!(refused, View::Refused(_, _, RUNNING)));
    let View::Playing(_, swapped, state) = run(Request::Replace(voice.clone(), Box::new(kometa)))
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(state.presence.host);
    assert!(swapped.install.eq_ignore_ascii_case(&second));
    // The app leaves the old room as it opens the new one; that leave must
    // not take the seat in the new one.
    running.submit(Input::Leave);
    let closed = until(&mut rx, |v| matches!(v, View::Closed(..))).await;
    assert!(matches!(closed, View::Closed(ref id, _) if *id == running.id));
    let View::Catalogue(_, library) = run(Request::List(voice.clone())).await.unwrap() else {
        panic!()
    };
    let live = library.live.unwrap();
    assert!(live.install.eq_ignore_ascii_case(&second));
    assert!(live.participants.contains(&scope.user_id));
    drop(swapped);
    let _ = socket.close(None).await;
}

/// A room server in miniature: one activity of the declared kind, a channel
/// list whose host the test changes, and a switch that drops every request
/// as a lost connection would.
mod scripted {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[derive(Default)]
    pub(super) struct Script {
        pub(super) paths: Vec<String>,
        /// Room operations in the order they came.
        pub(super) ops: Vec<String>,
        /// Lists that carried a lease, which renews it.
        pub(super) renewals: usize,
        pub(super) host: String,
        pub(super) inside: Vec<String>,
        /// The shared state; null until somebody opens the room.
        pub(super) state: Value,
        pub(super) revision: u64,
        pub(super) down: bool,
        /// The listed description, with its declaration.
        pub(super) description: String,
        /// The room no longer takes this seat's lease.
        pub(super) gone: bool,
        /// The quiz file no longer loads.
        pub(super) broken: bool,
        /// Another activity runs on the channel: its install.
        pub(super) running: Option<String>,
        /// The hosting moved to somebody else after the list was read.
        pub(super) taken: bool,
        /// Launch bodies in the order they came.
        pub(super) launches: Vec<Value>,
        /// The roster version room answers carry.
        pub(super) version: i64,
        /// What the launch says the release may use.
        pub(super) permissions: Vec<String>,
        /// Where the launch says the page is, instead of the instance's own.
        pub(super) src: Option<String>,
        /// What a ticket gets at the activity's own origin: a status and
        /// header lines.
        pub(super) start: (u16, String),
        /// The answer every room call and file transfer gets instead.
        pub(super) refuse: Option<(u16, String)>,
        /// Room bodies in the order they came.
        pub(super) rooms: Vec<Value>,
        /// Request heads in the order they came.
        pub(super) heads: Vec<String>,
        /// Uploads of shared files: their heads and bytes.
        pub(super) uploads: Vec<(String, Vec<u8>)>,
        /// Fetches of shared files: their bodies.
        pub(super) fetches: Vec<Value>,
        /// The shared file a fetch gets, and its type.
        pub(super) file: Vec<u8>,
        pub(super) file_type: String,
        /// What the instance says of its GIF provider; none when null.
        pub(super) gif_config: Value,
        /// The person's privacy settings.
        pub(super) privacy: Value,
    }
    pub(super) const INSTALL: &str = "4f1b2a9e-3c8d-4b7a-9e2f-1a2b3c4d5e6f";
    pub(super) const QUIZ: &str = "[native:quiz-v1] Quiz.";
    pub(super) const PROBE: &str = "[native:probe-v1] Licznik.";
    /// No declaration: a page.
    pub(super) const PAGE: &str = "Piaskownica cząstek.";
    /// The asset key of every launch.
    pub(super) const KEY: &str = "0b1c2d3e-4f50-4617-8293-a4b5c6d7e8f9";
    /// A release's name under an activity domain, its ticket and the cookie
    /// the ticket brings.
    pub(super) const OWN: &str = "00112233445566778899aabbccddeeff0011223344556677.games.test";
    pub(super) const TICKET: &str = "5d6e7f80-91a2-4b3c-8d4e-5f60718293a4";
    pub(super) const ADMITS: (&str, &str) = (
        "__Host-stellarr-act-personal-6e7f8091-a2b3-4c4d-9e5f-60718293a4b5",
        "7f8091a2-b3c4-4d5e-8f60-718293a4b5c6",
    );
    /// The server's answer to a ticket.
    pub(super) fn admitted() -> (u16, String) {
        let (name, value) = ADMITS;
        let how = "Path=/; Secure; HttpOnly; SameSite=None; Partitioned";
        (
            302,
            format!("location: /index.html\r\nset-cookie: {name}={value}; {how}\r\n"),
        )
    }
    pub(super) fn entry(description: &str) -> Value {
        json!({"install":INSTALL,"name":"Orbita","version":"1.0.0","description":description,
            "running":false,"supported":true,"devices":null,"seats":8,"minPlayers":1,
            "categories":["quiz"],"author":null,"permissions":[],"solo":true})
    }
    fn reply(script: &mut Script, path: &str, body: &Value) -> (u16, String) {
        let quiz = include_str!("../../../../../examples/activities/orbita/quiz.json");
        let digest = "c".repeat(64);
        let people = || {
            json!(
                script
                    .inside
                    .iter()
                    .map(|id| json!({"id":id,"name":format!("Osoba {id}"),"connected":true}))
                    .collect::<Vec<_>>()
            )
        };
        let room = |s: &Script| json!({"changes":[{"revision":s.revision,"state":s.state}],"participants":people(),"version":s.version});
        if path.ends_with("/list") {
            script.renewals += usize::from(!body["lease"].is_null());
            let mut e = entry(&script.description);
            e["running"] = json!(!script.inside.is_empty() && script.running.is_none());
            let install = script.running.as_deref().unwrap_or(INSTALL);
            let live = (!script.inside.is_empty()).then(|| json!({"install":install,"name":"Orbita","host":script.host,"participants":script.inside,"seats":8}));
            return (
                200,
                json!({"activities":[e],"live":live,"voiceOnly":[],"owner":null}).to_string(),
            );
        }
        if path.ends_with("/launch") {
            script.launches.push(body.clone());
            if let Some(other) = script.running.clone()
                && body["install"] != other.as_str()
            {
                if body["replace"] != true {
                    return (409, json!({"code":"activity-running"}).to_string());
                }
                if script.host != "me" || script.taken {
                    return (403, json!({"code":"not-host"}).to_string());
                }
                script.running = None;
                script.inside.clear();
            }
            if !script.inside.contains(&"me".to_string()) {
                script.inside.push("me".into());
            }
            let src = script
                .src
                .clone()
                .unwrap_or_else(|| format!("https://chat.test/_activity/{KEY}/index.html"));
            return (200, json!({"install":INSTALL,"access":"lease","src":src,
                "title":"Orbita","permissions":script.permissions,"embedHosts":[],"host":script.host,"digest":digest}).to_string());
        }
        if path.contains("/files/") {
            return (
                200,
                json!({"digest":digest,"files":[{"path":"quiz.json","bytes":quiz.len()}]})
                    .to_string(),
            );
        }
        if path.ends_with("/quiz.json") {
            return if script.broken {
                (404, "{}".into())
            } else {
                (200, quiz.to_string())
            };
        }
        if path.ends_with("/leave") {
            script.ops.push("(leave)".into());
            script.inside.retain(|id| id != "me");
            return (200, json!({"ok":true}).to_string());
        }
        if path.ends_with("/end") {
            if script.host != "me" {
                return (403, json!({"code":"not-host"}).to_string());
            }
            script.inside.clear();
            return (200, json!({"ok":true}).to_string());
        }
        if script.gone {
            return (410, "{}".into());
        }
        let action = &body["action"];
        let op = action["op"].as_str().unwrap_or_default();
        script.ops.push(op.into());
        script.rooms.push(body.clone());
        if let Some(refused) = script.refuse.clone() {
            return refused;
        }
        let value = match op {
            "open" => {
                if script.state.is_null() {
                    script.state = action["initialState"].clone();
                }
                let mut v = room(script);
                v["authority"] = json!("shared");
                v["me"] = json!({"id":"me"});
                v["roomHub"] = json!(false);
                v
            }
            "loadProgress" => json!({"revision":0,"data":null}),
            "write" if action["expected"] == script.revision => {
                for (k, v) in action["patch"].as_object().unwrap() {
                    script.state[k] = v.clone();
                }
                script.revision += 1;
                json!({"conflict":false})
            }
            "write" => json!({"conflict":true}),
            _ => room(script),
        };
        (200, value.to_string())
    }
    /// Shared files: an upload keeps its head and bytes, a fetch gets the
    /// script's file with its type in a header. A ticket is answered too.
    fn store(script: &mut Script, path: &str, head: &str, body: &[u8]) -> Option<Served> {
        if path.starts_with("/_activity-files/_stellarr/start/") {
            let (status, lines) = script.start.clone();
            return Some((status, vec![], lines));
        }
        let refused = script
            .refuse
            .clone()
            .map(|(s, t)| (s, t.into_bytes(), String::new()));
        if path.contains("/storage/files?") {
            script.uploads.push((head.to_owned(), body.to_vec()));
            let file = json!({"id":"file-1","name":"plan a.txt","type":"text/plain","size":body.len(),"author":"me","createdAt":1});
            return Some(refused.unwrap_or((200, file.to_string().into_bytes(), String::new())));
        }
        if path.ends_with("/storage/file") {
            script
                .fetches
                .push(serde_json::from_slice(body).unwrap_or_default());
            let header = format!("x-stellarr-file-type: {}\r\n", script.file_type);
            return Some(refused.unwrap_or((200, script.file.clone(), header)));
        }
        None
    }
    /// A status, a body and more header lines.
    type Served = (u16, Vec<u8>, String);
    /// A GIF of 20×10 and a WebP of 40×20, as the custom provider serves them.
    pub(super) const GIF: &[u8] = b"GIF89a\x14\x00\x0a\x00\x00\x00;";
    pub(super) fn webp() -> Vec<u8> {
        let mut webp = b"RIFF\x16\x00\x00\x00WEBPVP8X\x0a\x00\x00\x00\x00\x00\x00\x00".to_vec();
        webp.extend([39, 0, 0, 19, 0, 0]);
        webp
    }
    /// The instance's GIF settings, the person's switch and the custom
    /// provider's GIFs.
    fn gifs(script: &Script, path: &str) -> Option<Served> {
        let answer = |v: Value| (200, v.to_string().into_bytes(), String::new());
        let image = |kind: &str, bytes: Vec<u8>| (200, bytes, format!("content-type: {kind}\r\n"));
        if path == "/api/config/gifs" {
            return Some(answer(if script.gif_config.is_null() {
                json!({"provider":null})
            } else {
                script.gif_config.clone()
            }));
        }
        if path == "/api/me/settings" {
            return Some(answer(json!({"privacy":script.privacy})));
        }
        let star = json!({"id":"star-1","alt":"Gwiazda","width":40,"height":20});
        let plain = json!({"id":"plain","width":5,"height":5});
        let wrong = json!({"id":"bad id","width":1,"height":1});
        let rest = path.strip_prefix("/api/gifs/")?;
        Some(match rest.split('?').next().unwrap_or_default() {
            "search" => answer(json!({"items":[star, wrong, plain],"offset":0,"total":3})),
            "star-1" => answer(star),
            "plain" => answer(plain),
            "star-1/preview" => image("image/gif", GIF.to_vec()),
            "star-1/full" => image("image/webp", webp()),
            "plain/preview" => image("text/plain", b"hello".to_vec()),
            "busy" => (429, b"{}".to_vec(), String::new()),
            _ => (404, b"{}".to_vec(), String::new()),
        })
    }
    pub(super) async fn start(script: Arc<Mutex<Script>>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = listener.accept().await {
                let script = script.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 8192];
                    loop {
                        let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                            match tcp.read(&mut chunk).await {
                                Ok(0) | Err(_) => return,
                                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                            }
                            continue;
                        };
                        let head = String::from_utf8_lossy(&buf[..end]).to_string();
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        while buf.len() < end + 4 + length {
                            match tcp.read(&mut chunk).await {
                                Ok(0) | Err(_) => return,
                                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                            }
                        }
                        let raw = buf[end + 4..end + 4 + length].to_vec();
                        let body: Value = serde_json::from_slice(&raw).unwrap_or_default();
                        buf.drain(..end + 4 + length);
                        let path = head
                            .split_whitespace()
                            .nth(1)
                            .unwrap_or_default()
                            .to_string();
                        let (status, text, more) = {
                            let mut s = script.lock().unwrap();
                            s.paths.push(path.clone());
                            s.heads.push(head.clone());
                            if s.down {
                                (503, b"{}".to_vec(), String::new())
                            } else if let Some(answer) = gifs(&s, &path) {
                                answer
                            } else if let Some(answer) = store(&mut s, &path, &head, &raw) {
                                answer
                            } else {
                                let (status, text) = reply(&mut s, &path, &body);
                                (status, text.into_bytes(), String::new())
                            }
                        };
                        // A call that takes its time, without holding the script.
                        if body["action"]["op"] == "slow" {
                            tokio::time::sleep(Duration::from_secs(60)).await;
                        }
                        // JSON unless the route says what it sends.
                        let kind = if more.contains("content-type:") {
                            ""
                        } else {
                            "content-type: application/json\r\n"
                        };
                        let answer = format!(
                            "HTTP/1.1 {status} X\r\n{kind}{more}content-length: {}\r\n\r\n",
                            text.len()
                        );
                        if tcp.write_all(answer.as_bytes()).await.is_err()
                            || tcp.write_all(&text).await.is_err()
                        {
                            return;
                        }
                    }
                });
            }
        });
        origin
    }
    pub(super) fn api(origin: String) -> (Api, stellarr_cache::Scope) {
        let scope = stellarr_cache::Scope {
            user_id: "me".into(),
            channel_id: "text".into(),
            server_id: "server".into(),
            origin: origin.clone(),
        };
        let api = Api {
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            origin,
            server: String::new(),
            cookie: "test=fixture".parse().unwrap(),
        };
        (api, scope)
    }
}

mod pages;

#[test]
fn declarations_and_seats() {
    let e: Entry =
        serde_json::from_value(scripted::entry("[native:quiz-v1] Kosmiczny quiz.")).unwrap();
    assert_eq!(
        (e.kind(), e.summary()),
        (Some("quiz-v1"), "Kosmiczny quiz.")
    );
    assert!(e.native());
    let plain: Entry = serde_json::from_value(scripted::entry("Szachy w kanale.")).unwrap();
    assert_eq!((plain.kind(), plain.summary()), (None, "Szachy w kanale."));
    let live = Live {
        install: scripted::INSTALL.into(),
        participants: vec!["a".into(), "me".into()],
        host: "a".into(),
        name: "Orbita".into(),
        seats: Some(2),
        icon: None,
    };
    assert!(!live.full("me") && live.full("you"));
    // The list nests an entry's pictures under "artwork"; the running one
    // has its icon on top.
    let art = |kind: &str| {
        format!(
            "/api/activities/personal/art/{}/{}/{kind}",
            scripted::INSTALL,
            "c".repeat(64)
        )
    };
    let mut listed = scripted::entry(scripted::QUIZ);
    listed["artwork"] = json!({"icon":art("icon"),"cover":null});
    let library: Library = serde_json::from_value(json!({
        "activities":[listed, scripted::entry(scripted::QUIZ)],
        "live":{"install":scripted::INSTALL,"participants":[],"host":"a","icon":art("icon")},
        "voiceOnly":[],"owner":null
    }))
    .unwrap();
    let e = &library.activities[0];
    assert_eq!(e.artwork.icon.as_deref(), Some(art("icon").as_str()));
    assert!(e.artwork.cover.is_none());
    assert_eq!(library.activities[1].artwork, Artwork::default());
    assert_eq!(
        library.art().collect::<Vec<_>>(),
        [art("icon"), art("icon")]
    );
    // A new picture alone is still the same entry to launch.
    assert!(library.activities[1].same(e));
}

#[tokio::test]
async fn packages_that_cannot_run_are_refused_before_any_request() {
    use std::sync::{Arc, Mutex};
    let script = Arc::new(Mutex::new(scripted::Script::default()));
    let (api, scope) = scripted::api(scripted::start(script.clone()).await);
    let (tx, _rx) = mpsc::channel(4);
    let entry = |description: &str, supported: bool| {
        let mut e: Entry = serde_json::from_value(scripted::entry(description)).unwrap();
        e.supported = supported;
        e
    };
    for (description, supported, support) in [
        ("[native:chess-v1] Szachy.", true, Support::Unknown),
        ("[native:quiz-v1] Quiz.", false, Support::Device),
        ("[native:quiz-v1]Quiz.", true, Support::Invalid),
    ] {
        let launch = Request::Launch("personal".into(), Box::new(entry(description, supported)));
        let view = execute(&api, &scope, launch, tx.clone()).await.unwrap();
        assert!(
            matches!(view, View::Refused(_, ref i, r) if i == scripted::INSTALL && r == support.reason()),
            "{description}"
        );
    }
    assert!(script.lock().unwrap().paths.is_empty());
    // A stale card claims a declaration the server no longer lists: the list
    // is the only request, so no seat, file index or asset is touched.
    let claimed = entry("[native:quiz-v1] Quiz.", true);
    let launch = Request::Launch("personal".into(), Box::new(claimed));
    let view = execute(&api, &scope, launch, tx).await.unwrap();
    assert!(matches!(view, View::Refused(_, _, CHANGED)));
    assert_eq!(
        script.lock().unwrap().paths,
        ["/api/activities/personal/list"]
    );
}

/// Launches the scripted activity at a place, declared as `description`.
async fn play(
    script: &std::sync::Arc<std::sync::Mutex<scripted::Script>>,
    place: &str,
    description: &str,
) -> (Handle, State, mpsc::Receiver<Event>) {
    script.lock().unwrap().description = description.into();
    let (api, scope) = scripted::api(scripted::start(script.clone()).await);
    let (tx, rx) = mpsc::channel(4);
    let entry: Entry = serde_json::from_value(scripted::entry(description)).unwrap();
    let launch = Request::Launch(place.into(), Box::new(entry));
    let View::Playing(_, handle, state) = execute(&api, &scope, launch, tx).await.unwrap() else {
        panic!("not playing")
    };
    (handle, *state, rx)
}
fn shared(script: scripted::Script) -> std::sync::Arc<std::sync::Mutex<scripted::Script>> {
    std::sync::Arc::new(std::sync::Mutex::new(script))
}
const PLACE: &str = "7d0e8c6a-2b1f-4e3d-9c5b-6a7f8e9d0c1b";
fn count(state: &State) -> u64 {
    match state.content {
        Content::Probe(n) => n,
        _ => panic!("not the probe"),
    }
}
fn update(wanted: fn(&State) -> bool) -> impl Fn(&View) -> bool {
    move |v: &View| matches!(v, View::Update(_, s) if wanted(s))
}

/// Only the host swaps what runs on a voice channel, and only when asked to.
#[tokio::test]
async fn only_the_host_swaps_the_running_activity() {
    let script = shared(scripted::Script {
        host: "ola".into(),
        inside: vec!["ola".into()],
        running: Some("5e6f7a8b-9c0d-4e1f-8a2b-3c4d5e6f7a8b".into()),
        description: scripted::PROBE.into(),
        ..Default::default()
    });
    let (api, scope) = scripted::api(scripted::start(script.clone()).await);
    let (tx, _rx) = mpsc::channel(4);
    let entry: Entry = serde_json::from_value(scripted::entry(scripted::PROBE)).unwrap();
    let run = |request| execute(&api, &scope, request, tx.clone());
    let refused = |view: View| match view {
        View::Refused(_, _, reason) => reason,
        other => panic!("{other:?}"),
    };
    let launch = || Request::Launch(PLACE.into(), Box::new(entry.clone()));
    let replace = |place: &str| Request::Replace(place.into(), Box::new(entry.clone()));
    // A launch never swaps, and somebody else hosts: both are refused before
    // any request, and a personal activity has nothing to swap.
    assert_eq!(refused(run(launch()).await.unwrap()), RUNNING);
    assert_eq!(refused(run(replace(PLACE)).await.unwrap()), NOT_HOST_SWAP);
    assert_eq!(refused(run(replace("personal")).await.unwrap()), INVALID);
    assert!(script.lock().unwrap().launches.is_empty());
    // The hosting moved after the list: the server says no.
    {
        let mut s = script.lock().unwrap();
        s.host = "me".into();
        s.taken = true;
    }
    assert_eq!(refused(run(replace(PLACE)).await.unwrap()), NOT_HOST_SWAP);
    script.lock().unwrap().taken = false;
    let View::Playing(..) = run(replace(PLACE)).await.unwrap() else {
        panic!("not playing")
    };
    let s = script.lock().unwrap();
    assert_eq!(s.launches.len(), 2);
    assert!(s.launches.iter().all(|b| b["replace"] == true));
    assert!(s.running.is_none());
}

/// The host rule, a dropped connection and the room's moves, run against
/// the stand-in kind: the room task needs no quiz file and no progress.
#[tokio::test]
async fn host_leaving_mid_round_and_a_dropped_connection_keep_the_seat() {
    let script = shared(scripted::Script {
        host: "host".into(),
        inside: vec!["host".into(), "next".into()],
        ..Default::default()
    });
    let (handle, state, mut rx) = play(&script, PLACE, scripted::PROBE).await;
    let seen = &state.presence;
    assert!(!seen.host);
    assert_eq!((seen.host_name.as_str(), seen.inside), ("Osoba host", 3));
    assert!(handle.submit(Input::Probe(1)));
    let state = state_of(until(&mut rx, update(|s| count(s) == 1)).await);
    assert_eq!(state.presence.inside, 3);
    // The host leaves mid-round: the one inside longest after them hosts.
    {
        let mut s = script.lock().unwrap();
        s.inside.retain(|id| id != "host");
        s.host = "next".into();
    }
    assert!(handle.submit(Input::Check));
    let seen = state_of(until(&mut rx, update(|s| s.presence.inside == 2)).await).presence;
    assert_eq!((seen.host, seen.host_name.as_str()), (false, "Osoba next"));
    // Ending is the host's: the server says so and nothing ends.
    assert!(handle.submit(Input::End));
    let seen = state_of(until(&mut rx, update(|s| s.presence.warning.is_some())).await);
    assert_eq!(seen.presence.warning, Some(NOT_HOST));
    {
        let mut s = script.lock().unwrap();
        s.inside.retain(|id| id != "next");
        s.host = "me".into();
    }
    assert!(handle.submit(Input::Check));
    let state = state_of(until(&mut rx, update(|s| s.presence.host)).await);
    let seen = &state.presence;
    assert!(!seen.others && seen.successor.is_empty() && seen.host_name.is_empty());
    assert_eq!((count(&state), seen.inside), (1, 1));
    // A dropped connection: the seat waits, then the round goes on.
    script.lock().unwrap().down = true;
    state_of(until(&mut rx, update(|s| s.presence.offline)).await);
    // An end asked for meanwhile is answered too, not waited for in vain.
    assert!(handle.submit(Input::End));
    state_of(until(&mut rx, update(|s| s.presence.offline)).await);
    script.lock().unwrap().down = false;
    state_of(until(&mut rx, update(|s| !s.presence.offline)).await);
    assert!(handle.submit(Input::Probe(2)));
    state_of(until(&mut rx, update(|s| count(s) == 2)).await);
    {
        let s = script.lock().unwrap();
        assert!(
            !s.paths
                .iter()
                .any(|p| p.contains("/files/") || p.ends_with(".json"))
        );
        assert!(!s.ops.iter().any(|op| op.contains("Progress")));
    }
    // The host ends it for everyone.
    assert!(handle.submit(Input::End));
    assert!(matches!(
        until(&mut rx, |v| matches!(v, View::Closed(..))).await,
        View::Closed(_, FINISHED)
    ));
}

#[tokio::test]
async fn a_closed_room_says_why_and_a_long_outage_gives_up_the_seat() {
    let script = shared(scripted::Script {
        host: "host".into(),
        inside: vec!["host".into()],
        ..Default::default()
    });
    let closed = |v: &View| matches!(v, View::Closed(..));
    // The room refuses the lease while the channel still lists you inside:
    // another device holds the seat, and this one must not leave it.
    let (handle, _, mut rx) = play(&script, PLACE, scripted::PROBE).await;
    script.lock().unwrap().gone = true;
    assert!(handle.submit(Input::Check));
    assert!(matches!(
        until(&mut rx, closed).await,
        View::Closed(_, TAKEN)
    ));
    assert!(
        !script
            .lock()
            .unwrap()
            .paths
            .iter()
            .any(|p| p.ends_with("/leave"))
    );
    drop(handle);
    // Nobody inside any more: the activity was ended.
    script.lock().unwrap().gone = false;
    let (handle, _, mut rx) = play(&script, PLACE, scripted::PROBE).await;
    {
        let mut s = script.lock().unwrap();
        s.gone = true;
        s.inside.clear();
    }
    assert!(handle.submit(Input::Check));
    assert!(matches!(
        until(&mut rx, closed).await,
        View::Closed(_, STOPPED)
    ));
    drop(handle);
    // A connection that stays down past the grace period gives up the seat.
    {
        let mut s = script.lock().unwrap();
        s.gone = false;
        s.inside = vec!["host".into()];
    }
    let (handle, _, mut rx) = play(&script, PLACE, scripted::PROBE).await;
    script.lock().unwrap().down = true;
    let started = Instant::now();
    assert!(matches!(
        until(&mut rx, closed).await,
        View::Closed(_, LOST)
    ));
    assert!(started.elapsed() >= GRACE);
    drop(handle);
}

/// Your own activity keeps its seat through the list, as a voice one does.
#[tokio::test]
async fn the_list_renews_the_lease_of_your_own_activity_too() {
    let script = shared(scripted::Script::default());
    let (handle, _, _rx) = play(&script, "personal", scripted::PROBE).await;
    renewed_twice(&script).await;
    drop(handle);
}

/// A reload loads the quiz file again. When it cannot, the content says why
/// and the seat stays until the next reload works.
#[tokio::test]
async fn a_reload_that_fails_keeps_the_seat() {
    let script = shared(scripted::Script::default());
    let (handle, state, mut rx) = play(&script, "personal", scripted::QUIZ).await;
    let board = quiz(&state);
    assert!(handle.submit(Input::Quiz(Move::Answer(board.revision, 1))));
    state_of(
        until(
            &mut rx,
            update(|s| s.quiz().is_some_and(|b| b.answers == [1])),
        )
        .await,
    );
    script.lock().unwrap().broken = true;
    assert!(handle.submit(Input::Reload));
    state_of(until(&mut rx, update(|s| s.phase == Phase::Loading)).await);
    let failed = state_of(until(&mut rx, update(|s| matches!(s.phase, Phase::Failed(_)))).await);
    assert_eq!(quiz(&failed).answers, [1]);
    assert!(
        !script
            .lock()
            .unwrap()
            .paths
            .iter()
            .any(|p| p.ends_with("/leave"))
    );
    script.lock().unwrap().broken = false;
    assert!(handle.submit(Input::Reload));
    let ready = state_of(until(&mut rx, update(|s| s.phase == Phase::Ready)).await);
    assert_eq!(quiz(&ready).answers, [1]);
    drop(handle);
    assert!(matches!(
        until(&mut rx, |v| matches!(v, View::Closed(..))).await,
        View::Closed(_, LEFT)
    ));
}
