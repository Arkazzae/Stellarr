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
        let (instance, code) = server();
        let db = instance.dir.join("db/stellarr.db");
        let origin = instance.origin.clone();
        (instance, code, origin, db)
    }
}
async fn event(receiver: &mut mpsc::Receiver<Event>) -> View {
    let Some(Event::Chat(_, ResultView::Activity(v))) =
        tokio::time::timeout(Duration::from_secs(8), receiver.recv())
            .await
            .unwrap()
    else {
        panic!("missing activity event")
    };
    *v
}
#[tokio::test]
#[ignore = "uses disposable STELLARR_API_BIN and sqlite3"]
async fn real_activity() {
    let (_server, code, origin, db) = fixture::start();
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
    let id = new_message_id().to_uppercase();
    let digest = "b".repeat(64);
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/activities/orbita");
    let manifest = fs::read_to_string(package.join("stellarr.json"))
        .unwrap()
        .replace('\'', "''");
    let sql = |query: String| {
        assert!(
            std::process::Command::new("sqlite3")
                .arg(&db)
                .arg(query)
                .status()
                .unwrap()
                .success()
        )
    };
    sql(format!("INSERT INTO ActivityInstalls(Id,Source,Activity,Digest,Enabled) VALUES('{id}','https://github.com/test/demo','orbita','{digest}',1);
 INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES('{id}','{digest}','commit','release','{manifest}',200);
 INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES('{id}','{digest}','quiz.json',readfile('{}'));",package.join("quiz.json").display()));
    let (tx, mut rx) = mpsc::channel(4);
    let run = |request| execute(&api, &scope, request, tx.clone());
    let list = || run(Request::List("personal".into()));
    let View::Catalogue(_, mut library) = list().await.unwrap() else {
        panic!()
    };
    let entry = library.activities.remove(0);
    let launch = || run(Request::Launch("personal".into(), Box::new(entry.clone())));
    let View::Playing(_, handle, mut board) = launch().await.unwrap() else {
        panic!()
    };
    assert!(board.host);
    assert_eq!(board.players, ["Owner"]);
    for answer in [1, 0, 2, 1, 0] {
        assert!(handle.submit(Input::Answer(board.revision, answer)));
        let View::Update(_, next) = event(&mut rx).await else {
            panic!()
        };
        assert_eq!(next.revision, board.revision + 1);
        board = next;
    }
    assert!(board.finished());
    assert_eq!(board.best, 5);
    drop(handle);
    assert!(matches!(event(&mut rx).await, View::Closed(..)));
    let View::Playing(_, handle, board) = launch().await.unwrap() else {
        panic!()
    };
    assert_eq!(board.best, 5);
    assert_eq!(board.revision, 0);
    assert!(handle.submit(Input::End));
    assert!(matches!(
        event(&mut rx).await,
        View::Closed(_, "Zakończono aktywność.")
    ));
    sql(format!(
        "UPDATE ActivityFiles SET Content=x'7B7D' WHERE Install='{id}'"
    ));
    assert!(launch().await.is_err());
    let View::Catalogue(_, library) = list().await.unwrap() else {
        panic!()
    };
    assert!(!library.activities[0].running);
}
