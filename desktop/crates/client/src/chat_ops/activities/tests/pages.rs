//! Pages against the scripted server: the room task relays the page's
//! calls, learns who is inside from them, and keeps the lease meanwhile.
use super::*;
use data_encoding::BASE64;
use scripted::{ADMITS, GIF, INSTALL, KEY, OWN, PAGE, TICKET, webp};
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

/// A launch whose files the server puts at `src`: what came of it, whether
/// the seat it took went back, and the room's events.
async fn launched(
    script: &Arc<Mutex<scripted::Script>>,
    src: String,
) -> (View, bool, mpsc::Receiver<Event>) {
    let description = {
        let mut s = script.lock().unwrap();
        s.src = Some(src);
        if s.description.is_empty() {
            s.description = PAGE.into();
        }
        s.description.clone()
    };
    let (api, scope) = scripted::api(scripted::start(script.clone()).await);
    let (tx, rx) = mpsc::channel(4);
    let entry: Entry = serde_json::from_value(scripted::entry(&description)).unwrap();
    let launch = Request::Launch("personal".into(), Box::new(entry));
    let view = execute(&api, &scope, launch, tx).await.unwrap();
    let left = script.lock().unwrap().ops.iter().any(|op| op == "(leave)");
    (view, left, rx)
}
fn own_start() -> String {
    format!("https://{OWN}/_stellarr/start/{TICKET}")
}

#[tokio::test]
async fn a_page_launches_from_the_instance_origin() {
    let script = page_script(&["storage.shared", "media.gifs"]);
    let (handle, state, _rx) = play(&script, "personal", PAGE).await;
    let page = state.page().expect("a page");
    assert_eq!(
        page.src,
        format!("https://chat.test/_activity/{KEY}/index.html")
    );
    assert_eq!(page.origin, "https://chat.test");
    assert_eq!(page.cookie, None);
    assert_eq!(page.permissions, ["storage.shared", "media.gifs"]);
    assert!(page.files && page.gifs && !page.giphy);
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
    // Your own has no seat among others; a call's has one, never printed.
    assert_eq!(handle.lease(), None);
    drop(handle);
    let (handle, ..) = play(&page_script(&[]), PLACE, PAGE).await;
    let seat = handle.lease().expect("a seat");
    assert_eq!(seat.parts(), (INSTALL, "lease"));
    let printed = format!("{seat:?} {handle:?}");
    assert!(!printed.contains("lease"), "{printed}");
    drop(handle);
    // A page the instance names relative to itself is its own.
    let relative = format!("/_activity/{KEY}/index.html");
    let (view, left, _rx) = launched(&page_script(&[]), relative).await;
    let View::Playing(_, _, state) = view else {
        panic!("{view:?}")
    };
    assert_eq!(
        state.page().unwrap().src,
        format!("https://chat.test/_activity/{KEY}/index.html")
    );
    assert!(!left);
    // Elsewhere it is refused, and the seat it took goes back.
    for src in [
        format!("https://orbita.games.test/_stellarr/start/{TICKET}"),
        format!("http://chat.test/_activity/{KEY}/index.html"),
        "https://chat.test/files/index.html".to_owned(),
        format!("https://chat.test/_activity/{KEY}/index.html?next=1"),
    ] {
        let script = page_script(&[]);
        let (view, left, _) = launched(&script, src.clone()).await;
        assert!(matches!(view, View::Refused(_, _, INVALID)), "{src}");
        assert!(left, "{src}");
        assert!(!went_out(&script, "/_activity-files/"), "{src}");
    }
}
/// Whether a request for a path that starts so came.
fn went_out(script: &Mutex<scripted::Script>, start: &str) -> bool {
    let script = script.lock().unwrap();
    script.paths.iter().any(|path| path.starts_with(start))
}

#[tokio::test]
async fn a_page_with_an_origin_of_its_own_is_let_in_by_its_cookie() {
    let script = page_script(&["storage.shared"]);
    script.lock().unwrap().start = scripted::admitted();
    let (view, left, mut rx) = launched(&script, own_start()).await;
    let View::Playing(_, handle, state) = view else {
        panic!("{view:?}")
    };
    assert!(!left);
    let page = state.page().unwrap().clone();
    assert_eq!(page.src, format!("https://{OWN}/index.html"));
    assert_eq!(page.origin, "https://chat.test");
    let cookie = page.cookie.as_ref().expect("a cookie");
    assert_eq!((cookie.name.as_str(), cookie.value.as_str()), ADMITS);
    let printed = format!("{state:?} {cookie:?} {handle:?}");
    for secret in [OWN, TICKET, ADMITS.0, ADMITS.1] {
        assert!(!printed.contains(secret), "{printed}");
    }
    // The ticket went to that origin alone, without the account's session,
    // and the redirect was not followed.
    let heads = |start: &str| -> Vec<String> {
        let script = script.lock().unwrap();
        let of = |head: &&String| head.starts_with(&format!("GET {start}"));
        let heads = script.heads.iter().filter(of);
        heads.map(|head| head.to_ascii_lowercase()).collect()
    };
    let start = heads("/_activity-files/_stellarr/start/");
    assert_eq!(start.len(), 1);
    assert!(start[0].contains(&format!("host: {OWN}")), "{}", start[0]);
    assert!(!start[0].contains("cookie"), "{}", start[0]);
    assert!(heads("/_activity-files/index.html").is_empty());
    // The page loads again by the same cookie, with no new launch.
    assert!(handle.submit(Input::Reload));
    let again = state_of(until(&mut rx, update(|s| s.page().is_some_and(|p| p.load == 1))).await);
    assert_eq!(again.page().unwrap(), &Page { load: 1, ..page });
    assert_eq!(heads("/_activity-files/_stellarr/start/").len(), 1);
    assert_eq!(script.lock().unwrap().launches.len(), 1);
}

#[tokio::test]
async fn a_quiz_is_read_at_an_origin_of_its_own_by_the_same_cookie() {
    let script = page_script(&[]);
    {
        let mut s = script.lock().unwrap();
        s.start = scripted::admitted();
        s.description = scripted::QUIZ.into();
    }
    let (view, _, mut rx) = launched(&script, own_start()).await;
    let View::Playing(_, handle, state) = view else {
        panic!("{view:?}")
    };
    assert!(state.quiz().is_some_and(|b| b.total > 0));
    assert!(handle.submit(Input::Reload));
    until(&mut rx, update(|s| s.phase == Phase::Ready)).await;
    let script = script.lock().unwrap();
    let quizzes: Vec<_> = script
        .heads
        .iter()
        .filter(|head| head.starts_with("GET /_activity-files/quiz.json "))
        .collect();
    assert_eq!(quizzes.len(), 2);
    for head in quizzes {
        let head = head.to_ascii_lowercase();
        let cookies: Vec<_> = head.lines().filter(|l| l.starts_with("cookie:")).collect();
        let own = format!("cookie: {}={}", ADMITS.0.to_ascii_lowercase(), ADMITS.1);
        assert_eq!(cookies, [own.as_str()]);
        assert!(head.contains(&format!("host: {OWN}")), "{head}");
    }
    assert_eq!(script.launches.len(), 1);
}

#[tokio::test]
async fn a_ticket_brings_exactly_one_cookie_or_nothing_starts() {
    let (status, good) = scripted::admitted();
    let (name, value) = ADMITS;
    let cookie = format!("set-cookie: {name}={value}\r\n");
    for (status, lines) in [
        (403, String::new()),
        (200, good.clone()),
        (301, good.clone()),
        (status, good.replace("/index.html", "/")),
        (
            status,
            good.replace("/index.html", "https://example.org/index.html"),
        ),
        (status, good.replace("location: /index.html\r\n", "")),
        (status, "location: /index.html\r\n".into()),
        (status, format!("{good}{cookie}")),
        (status, good.replace(name, "session")),
        (status, good.replace("personal-", "other-")),
        (status, good.replace(name, "__Host-stellarr-act-personal-x")),
        (status, good.replace(value, "x")),
        (status, good.replace(value, "")),
    ] {
        let script = page_script(&[]);
        script.lock().unwrap().start = (status, lines.clone());
        let (view, left, _) = launched(&script, own_start()).await;
        assert!(
            matches!(view, View::Refused(_, _, INVALID)),
            "{status} {lines}"
        );
        assert!(left, "{status} {lines}");
    }
    // Other cookies are not the activity's.
    let script = page_script(&[]);
    script.lock().unwrap().start = (status, format!("{good}set-cookie: theme=dark\r\n"));
    let (view, ..) = launched(&script, own_start()).await;
    assert!(matches!(view, View::Playing(..)), "{view:?}");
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
    let idle = renewed_twice(&script).await;
    // A page that reads more often than the room task ticks holds nothing up.
    let frame = new_message_id();
    assert!(ask(&caller, open(&frame)).await.0);
    let end = Instant::now() + Duration::from_secs(60);
    while renewals() < idle + 2 {
        assert!(Instant::now() < end, "the reads held up the renewals");
        assert!(
            ask(&caller, relayed(json!({"op":"read","frame":frame})))
                .await
                .0
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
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
    // Its answer is a minute away: leaving that waited for it would not end
    // within the wait for an event.
    assert!(handle.submit(Input::Leave));
    assert!(matches!(
        until(&mut rx, closed).await,
        View::Closed(_, LEFT)
    ));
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

fn refusal(status: u16, error: &str, code: &str) -> (bool, Value) {
    (false, json!({"error":error,"status":status,"code":code}))
}

#[tokio::test]
async fn a_page_gets_gifs_from_the_instance_provider() {
    let script = page_script(&["media.gifs"]);
    script.lock().unwrap().gif_config = json!({"provider":"custom","custom":{"name":"Gwiazdy","link":"https://gifs.example/g/{id}"}});
    let (handle, state, _rx) = play(&script, "personal", PAGE).await;
    assert!(state.page().unwrap().gifs);
    let caller = handle.caller().unwrap();
    // The search goes to the instance with the session, in the app's
    // language; only what the provider's contract allows comes back.
    let search =
        json!({"kind":"gifSearch","query":"  gwiazda ","offset":0,"limit":12,"locale":"de"});
    let (ok, page) = ask(&caller, search).await;
    assert!(ok, "{page}");
    assert_eq!(
        page,
        json!({"items":[{"id":"c.star-1","alt":"Gwiazda","width":40,"height":20},
            {"id":"c.plain","width":5,"height":5}],"offset":0,"total":3})
    );
    {
        let s = script.lock().unwrap();
        let head = s
            .heads
            .iter()
            .find(|h| h.contains("/api/gifs/search"))
            .unwrap()
            .to_ascii_lowercase();
        assert!(
            head.starts_with("get /api/gifs/search?q=gwiazda&offset=0&limit=12&locale=de "),
            "{head}"
        );
        assert!(head.contains("cookie: test=fixture"));
    }
    // A GIF the search found loads at once, its size from its own header.
    let load = |gif: &str, size: &str, max: u64| json!({"kind":"gifLoad","gif":gif,"size":size,"maxBytes":max});
    let (ok, preview) = ask(&caller, load("c.star-1", "preview", 4 << 20)).await;
    assert!(ok, "{preview}");
    assert_eq!(
        preview,
        json!({"type":"image/gif","width":20,"height":10,"alt":"Gwiazda","data":BASE64.encode(GIF)})
    );
    let (ok, full) = ask(&caller, load("c.star-1", "full", 8 << 20)).await;
    assert!(ok, "{full}");
    assert_eq!(
        (&full["type"], &full["width"], &full["height"]),
        (&json!("image/webp"), &json!(40), &json!(20))
    );
    assert_eq!(
        BASE64
            .decode(full["data"].as_str().unwrap().as_bytes())
            .unwrap(),
        webp()
    );
    assert!(
        !script
            .lock()
            .unwrap()
            .paths
            .iter()
            .any(|p| p == "/api/gifs/star-1")
    );
    // Nothing larger than asked for, nothing but a GIF or WebP, nothing the
    // provider lacks, and no id of the other provider's form.
    assert_eq!(
        ask(&caller, load("c.star-1", "preview", 8)).await,
        refusal(502, "The GIF is too large.", "failed")
    );
    assert_eq!(
        ask(&caller, load("c.plain", "preview", 4 << 20)).await,
        refusal(
            502,
            "The GIF provider sent something other than a GIF.",
            "failed"
        )
    );
    assert_eq!(
        ask(&caller, load("c.ghost", "preview", 4 << 20)).await,
        refusal(404, "The GIF provider has no such GIF.", "notFound")
    );
    assert_eq!(
        ask(&caller, load("c.busy", "preview", 4 << 20)).await,
        refusal(
            429,
            "GIFs were asked for too often. Try again in a minute.",
            "rateLimited"
        )
    );
    let asked = script.lock().unwrap().paths.len();
    assert_eq!(
        ask(&caller, load("abc123", "preview", 4 << 20)).await,
        refusal(404, "No such GIF.", "notFound")
    );
    // The provider is asked once for the room.
    let s = script.lock().unwrap();
    assert_eq!(s.paths.len(), asked);
    let configs = s.paths.iter().filter(|p| *p == "/api/config/gifs");
    assert_eq!(configs.count(), 1);
    drop(s);
    drop(handle);
}

#[tokio::test]
async fn a_page_hears_why_it_gets_no_gifs() {
    let script = page_script(&[]);
    let (handle, _, _rx) = play(&script, "personal", PAGE).await;
    let search = json!({"kind":"gifSearch","query":"kot","offset":0,"limit":12,"locale":"pl"});
    assert_eq!(
        ask(&handle.caller().unwrap(), search.clone()).await,
        refusal(403, "GIFs are unavailable here.", "unavailable")
    );
    drop(handle);
    let script = page_script(&["media.gifs"]);
    let (handle, _, _rx) = play(&script, "personal", PAGE).await;
    assert_eq!(
        ask(&handle.caller().unwrap(), search.clone()).await,
        refusal(403, "GIFs are off on this instance.", "unavailable")
    );
    drop(handle);
    // GIPHY is never asked against the person's own switch, nor while the
    // switch cannot be read: it is read for every request.
    let script = page_script(&["media.gifs"]);
    {
        let mut s = script.lock().unwrap();
        s.gif_config = json!({"provider":"giphy","giphy":{"apiKey":"key"}});
        s.privacy = json!({"giphy":false});
    }
    let (handle, _, _rx) = play(&script, "personal", PAGE).await;
    let caller = handle.caller().unwrap();
    let declined = refusal(
        403,
        "This player turned GIPHY off in their privacy settings.",
        "declined",
    );
    let load = json!({"kind":"gifLoad","gif":"abc123","size":"preview","maxBytes":4 << 20});
    assert_eq!(ask(&caller, search.clone()).await, declined);
    assert_eq!(ask(&caller, load.clone()).await, declined);
    let mut custom = load.clone();
    custom["gif"] = json!("c.star-1");
    assert_eq!(
        ask(&caller, custom).await,
        refusal(404, "No such GIF.", "notFound")
    );
    script.lock().unwrap().privacy = json!("unreadable");
    assert_eq!(
        ask(&caller, search).await,
        refusal(
            502,
            "This player's GIPHY setting has not arrived yet.",
            "failed"
        )
    );
    drop(handle);
}
