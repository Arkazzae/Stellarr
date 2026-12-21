//! Pages against the scripted server: the room task relays the page's
//! calls, learns who is inside from them, and keeps the lease meanwhile.
use super::*;
use data_encoding::BASE64;
use scripted::{INSTALL, KEY, PAGE};
use std::sync::{Arc, Mutex};

fn page_script(permissions: &[&str]) -> Arc<Mutex<scripted::Script>> {
    shared(scripted::Script {
        permissions: permissions.iter().map(|p| p.to_string()).collect(),
        version: 1,
        ..Default::default()
    })
}
fn closed(view: &View) -> bool {
    matches!(view, View::Closed(..))
}
/// Nothing that passes `wanted` comes for a while.
async fn quiet(rx: &mut mpsc::Receiver<Event>, wanted: impl Fn(&View) -> bool) {
    let waited = tokio::time::timeout(Duration::from_millis(1500), until(rx, wanted)).await;
    assert!(waited.is_err(), "{:?}", waited.unwrap());
}
fn open(frame: &str) -> Value {
    relayed(json!({"op":"open","initialState":{},"frame":frame}))
}

#[tokio::test]
async fn a_page_launches_from_the_instance_origin_only() {
    let script = page_script(&["storage.shared", "media.gifs"]);
    let (handle, state, _rx) = play(&script, "personal", PAGE).await;
    let page = state.page().expect("a page");
    assert_eq!(
        page.src,
        format!("https://chat.test/_activity/{KEY}/index.html")
    );
    assert_eq!(page.origin, "https://chat.test");
    assert_eq!(page.permissions, ["storage.shared", "media.gifs"]);
    assert!(page.files && !page.gifs && !page.giphy);
    assert_eq!(page.load, 0);
    // You are inside alone until the page opens its room; the room task
    // never opens or reads it for the page.
    assert!(state.presence.host);
    assert_eq!(state.presence.inside, 1);
    assert!(script.lock().unwrap().rooms.is_empty());
    assert!(handle.caller().is_some());
    // The asset key and the lease never show in what is printed.
    let printed = format!("{state:?} {handle:?}");
    assert!(
        !printed.contains(KEY) && !printed.contains("lease"),
        "{printed}"
    );
    drop(handle);
    let launch = |src: String| async move {
        let script = page_script(&[]);
        {
            let mut s = script.lock().unwrap();
            s.src = Some(src);
            s.description = PAGE.into();
        }
        let (api, scope) = scripted::api(scripted::start(script.clone()).await);
        let (tx, rx) = mpsc::channel(4);
        let entry: Entry = serde_json::from_value(scripted::entry(PAGE)).unwrap();
        let view = execute(
            &api,
            &scope,
            Request::Launch("personal".into(), Box::new(entry)),
            tx,
        )
        .await
        .unwrap();
        let left = script.lock().unwrap().ops.iter().any(|op| op == "(leave)");
        (view, left, rx)
    };
    // A page the instance names relative to itself is its own.
    let (view, left, _rx) = launch(format!("/_activity/{KEY}/index.html")).await;
    let View::Playing(_, _, state) = view else {
        panic!("{view:?}")
    };
    assert_eq!(
        state.page().unwrap().src,
        format!("https://chat.test/_activity/{KEY}/index.html")
    );
    assert!(!left);
    // Elsewhere it is refused, and the seat it took goes back.
    for (src, reason) in [
        (
            "https://orbita.activities.test/_stellarr/start/ticket".to_owned(),
            page::DOMAIN,
        ),
        (
            format!("http://chat.test/_activity/{KEY}/index.html"),
            page::DOMAIN,
        ),
        ("https://chat.test/files/index.html".to_owned(), INVALID),
        (
            format!("https://chat.test/_activity/{KEY}/index.html?next=1"),
            INVALID,
        ),
    ] {
        let (view, left, _) = launch(src.clone()).await;
        assert!(
            matches!(view, View::Refused(_, Some(_), r) if r == reason),
            "{src}"
        );
        assert!(left, "{src}");
    }
}

#[tokio::test]
async fn a_page_call_goes_beside_the_lease_and_comes_back_unchanged() {
    let script = page_script(&[]);
    let (handle, _, mut rx) = play(&script, "personal", PAGE).await;
    let caller = handle.caller().unwrap();
    let frame = new_message_id();
    let opening = json!({"op":"open","initialState":{"n":0},"frame":frame});
    let (ok, opened) = ask(&caller, relayed(opening.clone())).await;
    assert!(ok);
    assert_eq!(opened["me"]["id"], "me");
    assert_eq!(
        script.lock().unwrap().rooms.last(),
        Some(&json!({"install":INSTALL,"access":"lease","action":opening}))
    );
    // The roster it named is the room's presence.
    let seen = state_of(until(&mut rx, update(|s| s.presence.players == ["Osoba me"])).await);
    assert_eq!(seen.presence.inside, 1);
    let (ok, read) = ask(&caller, relayed(json!({"op":"read","frame":frame}))).await;
    assert!(ok);
    assert_eq!(
        read,
        json!({"changes":[{"revision":0,"state":{"n":0}}],"version":1,
            "participants":[{"id":"me","name":"Osoba me","connected":true}]})
    );
    // A refusal says what the web's frame host says: the problem's title,
    // else the body, and the problem's code for storage alone.
    let refuse = |status, text: String| script.lock().unwrap().refuse = Some((status, text));
    let conflict = json!({"title":"Revision conflict.","status":409,"code":"conflict"});
    refuse(409, conflict.to_string());
    let storage = relayed(json!({"op":"storage","call":"set","frame":frame}));
    assert_eq!(
        ask(&caller, storage).await,
        (
            false,
            json!({"error":"Revision conflict.","status":409,"code":"conflict"})
        )
    );
    let write = relayed(json!({"op":"write","frame":frame}));
    assert_eq!(
        ask(&caller, write).await,
        (false, json!({"error":"Revision conflict.","status":409}))
    );
    refuse(400, "Unknown session operation.".into());
    let dance = relayed(json!({"op":"dance","frame":frame}));
    assert_eq!(
        ask(&caller, dance.clone()).await,
        (
            false,
            json!({"error":"Unknown session operation.","status":400})
        )
    );
    refuse(500, String::new());
    assert_eq!(
        ask(&caller, dance.clone()).await,
        (
            false,
            json!({"error":"Activity request failed (500).","status":500})
        )
    );
    // An answer that is no object reaches the page as an empty one.
    refuse(200, "[1]".into());
    assert_eq!(ask(&caller, dance).await, (true, json!({})));
    script.lock().unwrap().refuse = None;
    // What the page may not ask never leaves the app.
    let sent = script.lock().unwrap().rooms.len();
    for body in [
        relayed(json!({"op":"read"})),
        relayed(json!({"op":"read","frame":"frame-1"})),
        relayed(json!({"op":"read","frame":frame.to_uppercase()})),
        relayed(json!("read")),
        relayed(json!({"op":"","frame":frame})),
        relayed(json!({"op":"shell","dock":"hold","frame":frame})),
        json!({"kind":"shell","dock":"hold"}),
        json!({"kind":"hello"}),
        json!([]),
    ] {
        let (ok, refused) = ask(&caller, body.clone()).await;
        assert!(!ok && refused["status"] == 400, "{body}");
    }
    assert_eq!(script.lock().unwrap().rooms.len(), sent);
    // Shared files are only for a release that may use them.
    let get = json!({"kind":"fileGet","scope":"mine","file":"f","frame":frame});
    assert_eq!(
        ask(&caller, get).await,
        (
            false,
            json!({"error":"This host keeps no shared files.","status":403,"code":"unavailable"})
        )
    );
    assert!(script.lock().unwrap().fetches.is_empty());
    drop(handle);
    assert!(matches!(
        until(&mut rx, closed).await,
        View::Closed(_, LEFT)
    ));
}

#[tokio::test]
async fn only_a_newer_roster_from_the_page_frame_counts() {
    let script = page_script(&[]);
    script.lock().unwrap().version = 5;
    let (handle, _, mut rx) = play(&script, "personal", PAGE).await;
    let caller = handle.caller().unwrap();
    let frame = new_message_id();
    assert!(ask(&caller, open(&frame)).await.0);
    state_of(until(&mut rx, update(|s| s.presence.players == ["Osoba me"])).await);
    let read = relayed(json!({"op":"read","frame":frame}));
    // An older roster, as from a read another overtook, changes nothing.
    {
        let mut s = script.lock().unwrap();
        s.inside.push("ola".into());
        s.version = 4;
    }
    assert!(ask(&caller, read.clone()).await.0);
    quiet(&mut rx, |v| matches!(v, View::Update(..))).await;
    script.lock().unwrap().version = 6;
    assert!(ask(&caller, read).await.0);
    let seen = state_of(until(&mut rx, update(|s| s.presence.players.len() == 2)).await);
    assert_eq!(seen.presence.players, ["Osoba me", "Osoba ola"]);
    drop(handle);
}

#[tokio::test]
async fn a_refused_read_ends_the_room_only_from_the_page_frame() {
    let script = page_script(&[]);
    let (handle, _, mut rx) = play(&script, "personal", PAGE).await;
    let caller = handle.caller().unwrap();
    let old = new_message_id();
    assert!(ask(&caller, open(&old)).await.0);
    // A reload loads the page again in a new frame and lets the old one go.
    assert!(handle.submit(Input::Reload));
    let state = state_of(until(&mut rx, update(|s| s.page().is_some_and(|p| p.load == 1))).await);
    assert_eq!(state.phase, Phase::Ready);
    let gone = json!({"op":"disconnect","frame":old});
    let deadline = Instant::now() + Duration::from_secs(5);
    while !script
        .lock()
        .unwrap()
        .rooms
        .iter()
        .any(|r| r["action"] == gone)
    {
        assert!(Instant::now() < deadline, "the old frame stayed");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // The old frame's refused read is no longer the page's.
    let stale = "This frame is no longer active.";
    script.lock().unwrap().refuse = Some((403, stale.into()));
    let read = |frame: &str| relayed(json!({"op":"read","frame":frame}));
    assert_eq!(
        ask(&caller, read(&old)).await,
        (false, json!({"error":stale,"status":403}))
    );
    quiet(&mut rx, closed).await;
    // The page's own frame refused: another device holds the seat.
    script.lock().unwrap().refuse = None;
    let new = new_message_id();
    assert!(ask(&caller, open(&new)).await.0);
    script.lock().unwrap().refuse = Some((403, stale.into()));
    assert!(!ask(&caller, read(&new)).await.0);
    assert!(matches!(
        until(&mut rx, closed).await,
        View::Closed(_, TAKEN)
    ));
    assert!(!script.lock().unwrap().ops.iter().any(|op| op == "(leave)"));
}

#[tokio::test]
async fn the_list_keeps_a_page_seat_whether_it_calls_or_not() {
    let script = page_script(&[]);
    let (handle, _, _rx) = play(&script, "personal", PAGE).await;
    let caller = handle.caller().unwrap();
    let renewals = || script.lock().unwrap().renewals;
    let opened = renewals();
    tokio::time::sleep(RENEW * 3 + Duration::from_secs(1)).await;
    let idle = renewals();
    assert!(idle >= opened + 2);
    // A page that reads more often than the room task ticks holds nothing up.
    let frame = new_message_id();
    assert!(ask(&caller, open(&frame)).await.0);
    let end = Instant::now() + RENEW * 3 + Duration::from_secs(1);
    while Instant::now() < end {
        assert!(
            ask(&caller, relayed(json!({"op":"read","frame":frame})))
                .await
                .0
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(renewals() >= idle + 2);
    drop(handle);
}

#[tokio::test]
async fn a_slow_call_never_holds_up_leaving() {
    let script = page_script(&[]);
    let (handle, _, mut rx) = play(&script, "personal", PAGE).await;
    let caller = handle.caller().unwrap();
    let frame = new_message_id();
    assert!(ask(&caller, open(&frame)).await.0);
    let (tx, slow) = tokio::sync::oneshot::channel();
    let body = relayed(json!({"op":"slow","frame":frame})).to_string();
    caller.call(
        body,
        Box::new(move |ok, text| {
            let _ = tx.send((ok, text));
        }),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while !script.lock().unwrap().ops.iter().any(|op| op == "slow") {
        assert!(Instant::now() < deadline, "the slow call never went");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let started = Instant::now();
    assert!(handle.submit(Input::Leave));
    assert!(matches!(
        until(&mut rx, closed).await,
        View::Closed(_, LEFT)
    ));
    assert!(started.elapsed() < Duration::from_secs(3));
    // The page's frame disconnects before the seat goes, and the call left
    // under way hears that the room ended.
    let ops = script.lock().unwrap().ops.clone();
    assert!(
        ops.ends_with(&["disconnect".into(), "(leave)".into()]),
        "{ops:?}"
    );
    let (ok, text) = slow.await.unwrap();
    assert!(!ok);
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["status"], 410);
}

#[tokio::test]
async fn a_page_sends_and_fetches_shared_files() {
    let script = page_script(&["storage.shared"]);
    {
        let mut s = script.lock().unwrap();
        s.file = "zawartość".as_bytes().to_vec();
        s.file_type = "text/plain".into();
    }
    let (handle, state, _rx) = play(&script, "personal", PAGE).await;
    assert!(state.page().unwrap().files);
    let caller = handle.caller().unwrap();
    let frame = new_message_id();
    let bytes = "plan na wieczór".as_bytes();
    let put = json!({"kind":"filePut","scope":"channel","name":"plan a.txt","type":"text/plain",
        "frame":frame,"data":BASE64.encode(bytes)});
    let (ok, kept) = ask(&caller, put.clone()).await;
    assert!(ok);
    assert_eq!(kept["id"], "file-1");
    {
        let s = script.lock().unwrap();
        let (head, body) = s.uploads.last().unwrap();
        let head = head.to_ascii_lowercase();
        assert!(
            head.starts_with(
                "post /api/activities/personal/storage/files?scope=channel&name=plan+a.txt&type=text%2fplain "
            ),
            "{head}"
        );
        for line in [
            format!("x-stellarr-install: {INSTALL}"),
            "x-stellarr-access: lease".into(),
            format!("x-stellarr-frame: {frame}"),
            "content-type: application/octet-stream".into(),
            "cookie: test=fixture".into(),
        ] {
            assert!(head.contains(&line), "{line}");
        }
        assert_eq!(body, bytes);
    }
    let get = json!({"kind":"fileGet","scope":"channel","file":"file-1","frame":frame});
    let (ok, got) = ask(&caller, get.clone()).await;
    assert!(ok);
    assert_eq!(got["type"], "text/plain");
    let data = BASE64.decode(got["data"].as_str().unwrap().as_bytes());
    assert_eq!(data.unwrap(), "zawartość".as_bytes());
    assert_eq!(
        script.lock().unwrap().fetches.last(),
        Some(&json!({"install":INSTALL,"access":"lease",
            "action":{"call":"fileGet","scope":"channel","file":"file-1","frame":frame}}))
    );
    // A refusal carries the server's words and its code.
    let missing = json!({"title":"Not Found","detail":"No such file.","code":"notFound"});
    script.lock().unwrap().refuse = Some((404, missing.to_string()));
    assert_eq!(
        ask(&caller, get.clone()).await,
        (
            false,
            json!({"error":"No such file.","status":404,"code":"notFound"})
        )
    );
    script.lock().unwrap().refuse = None;
    // Nothing larger than the server keeps goes either way.
    let too_large = (
        false,
        json!({"error":"The file is larger than 16 MiB.","status":413,"code":"tooLarge"}),
    );
    let uploads = script.lock().unwrap().uploads.len();
    let mut large = put;
    large["data"] = json!(BASE64.encode(&vec![7; 16 * 1024 * 1024 + 1]));
    assert_eq!(ask(&caller, large).await, too_large);
    assert_eq!(script.lock().unwrap().uploads.len(), uploads);
    script.lock().unwrap().file = vec![7; 16 * 1024 * 1024 + 1];
    assert_eq!(ask(&caller, get).await, too_large);
    drop(handle);
}
