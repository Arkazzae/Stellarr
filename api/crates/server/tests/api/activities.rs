//! Personal sessions are account-scoped even when both users launch one release.
//! A voice channel runs one activity at a time, hosted by whoever launched it.
use crate::support::{Person, Request, Response, Server};
use crate::voice::{Peer, Rig, VIEW_CHANNEL};
use http::Method;
use rusqlite::params;
use serde_json::{Value, json};
use stellarr_api::values::Id;

const ORIGIN: &str = "https://chat.test";
const ACTIVITIES: &[(&str, &str)] = &[
    ("STELLARR_ACTIVITY_DOMAIN", "games.test"),
    ("STELLARR_ACTIVITY_ORIGIN", ORIGIN),
];
const INSTALL: &str = "9f77e982-01b8-4934-ada0-1fb14cc3dd71";
const VOICE_ONLY: &str = "18f8c6a1-26ea-471b-a6db-eb11c353095c";
const FRAME: &str = "05245c20-5a7a-4464-a422-595ff87e9e84";

/// A call from the web client, which names its origin.
fn request(path: &str) -> Request {
    Request::new(Method::POST, path)
        .header("Origin", ORIGIN)
        .header("X-Forwarded-Host", "chat.test")
        .header("X-Forwarded-Proto", "https")
}
async fn post(person: &Person, path: &str, data: Value) -> Response {
    person.client.send(request(path).json(&data)).await
}
async fn get(person: &Person, path: &str) -> Response {
    person.client.send(Request::new(Method::GET, path)).await
}
fn seed(server: &Server, id: &str, personal: bool) {
    let mut manifest = json!({"id":if personal{"personal-demo"}else{"voice-demo"},"name":if personal{"Demo"}else{"Duel"},"version":"1.0.0","description":"Board","protocol":1});
    if personal {
        manifest["launchModes"] = json!(["voice", "personal"]);
    }
    install(server, id, &manifest);
}
/// An installation of a release that this manifest describes.
fn install(server: &Server, id: &str, manifest: &Value) {
    let db = server.database();
    let digest = "b".repeat(64);
    db.execute("INSERT INTO ActivityInstalls(Id,Source,Activity,Digest,Enabled) VALUES(?1,'https://github.com/test/demo',?2,?3,1)",
        params![id.to_uppercase(),manifest["id"].as_str().unwrap(),digest]).unwrap();
    db.execute("INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES(?1,?2,'commit','release',?3,200)",
        params![id.to_uppercase(),digest,manifest.to_string()]).unwrap();
}
async fn launch(who: &Person, id: &str) -> Response {
    post(
        who,
        "/api/activities/personal/launch",
        json!({"install":id,"device":"desktop"}),
    )
    .await
}
async fn room(who: &Person, token: &Value, mut action: Value) -> Response {
    action["frame"] = json!(FRAME);
    post(
        who,
        "/api/activities/personal/room",
        json!({"install":INSTALL,"access":token,"action":action}),
    )
    .await
}
/// A refusal the client explains by its code.
#[track_caller]
fn refused(response: &Response, status: u16, code: &str) {
    assert_eq!(response.status, status, "{}", response.text());
    assert_eq!(response.json::<Value>()["code"], code, "{}", response.text());
}
/// The voice rig with an activity domain.
async fn voice_rig() -> Rig {
    Rig::start_with(ACTIVITIES).await
}
/// Starts, joins or swaps the activity of a voice channel.
async fn launch_in(who: &Person, channel: Id, body: Value) -> Response {
    post(who, &format!("/api/activities/{channel}/launch"), body).await
}
/// Ends the activity of a voice channel, with no body, as the client does.
async fn end_in(who: &Person, channel: Id) -> Response {
    who.client
        .send(request(&format!("/api/activities/{channel}/end")))
        .await
}
/// The next announcement of what runs in the channel that `accept` takes.
async fn announced(peer: &mut Peer, channel: Id, accept: impl Fn(&Value) -> bool) -> Value {
    let channel = channel.to_string();
    peer.next_where("VoiceActivityChanged", |d| {
        d["channelId"] == channel.as_str() && accept(&d["activity"])
    })
    .await["activity"]
        .clone()
}

async fn browser(rig: &Rig, person: &Person) -> Peer {
    use crate::support::{HubClient, upgrade_with};
    let cookie = format!(
        "stellarr-dev-session={}",
        person.client.cookie("stellarr-dev-session").unwrap()
    );
    let upgraded = upgrade_with(
        rig.server.address(),
        "",
        Some(&cookie),
        "chat.test",
        &[
            ("Origin", ORIGIN),
            ("X-Forwarded-Proto", "https"),
            ("Sec-WebSocket-Protocol", "stellarr.v1"),
        ],
    )
    .await;
    Peer {
        hub: HubClient::from_upgrade(upgraded).await,
    }
}

#[tokio::test]
async fn activity_cameras_share_only_the_activity_sfu_room_and_lose_access_on_departure() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    let guest = rig.person("guest").await;
    install(
        &rig.server,
        INSTALL,
        &json!({"id":"charades","name":"Charades","description":"Game",
        "version":"1.0.0","protocol":1,"permissions":["media.cameraTile"]}),
    );
    let mut alice_ws = browser(&rig, &rig.owner).await;
    let mut bob_ws = browser(&rig, &bob).await;
    let mut guest_ws = browser(&rig, &guest).await;
    for peer in [&mut alice_ws, &mut bob_ws, &mut guest_ws] {
        peer.join(rig.salon).await;
    }
    let call = alice_ws.open_media(rig.salon).await;
    let mut launches = Vec::new();
    for person in [&rig.owner, &bob] {
        let reply = launch_in(
            person,
            rig.salon,
            json!({"install":INSTALL, "device":"desktop"}),
        )
        .await;
        launches.push(reply.json::<Value>()["access"].clone());
    }
    let camera = |index: usize, action: Value| {
        json!([rig.salon,{
            "install":INSTALL, "access":launches[index], "action":action
        }])
    };
    let open = json!({"op":"open"});
    assert_eq!(
        guest_ws.ok("ActivityCamera", camera(0, open.clone())).await["status"],
        403
    );
    let alice = alice_ws.ok("ActivityCamera", camera(0, open.clone())).await["value"].clone();
    let bob_cam = bob_ws.ok("ActivityCamera", camera(1, open.clone())).await["value"].clone();
    let room = Id::parse(alice["channelId"].as_str().unwrap()).unwrap();
    let id = alice["sessionId"].as_str().unwrap();
    let viewer = bob_cam["sessionId"].as_str().unwrap();
    assert_eq!(bob_cam["channelId"], json!(room));
    assert_ne!(room, rig.salon);
    assert_eq!(
        rig.media.session_of(id),
        Some((room.to_string(), rig.owner.id.clone()))
    );
    assert_eq!(
        rig.media.session_of(viewer),
        Some((room.to_string(), bob.id.clone()))
    );
    guest_ws
        .refused(
            "OpenMediaSession",
            json!([room]),
            "Not seated in this voice room.",
        )
        .await;
    let subscriptions = r#"{"mids":[]}"#;
    guest_ws
        .media_refused(
            room,
            id,
            "subscriptions",
            subscriptions,
            "Invalid media signal.",
        )
        .await;
    alice_ws
        .media(room, id, "subscriptions", subscriptions)
        .await;
    bob_ws
        .media(room, viewer, "subscriptions", subscriptions)
        .await;
    alice_ws
        .media(rig.salon, &call, "subscriptions", subscriptions)
        .await;

    rig.media.signal(viewer, "tracks", r#"{"tracks":[]}"#);
    let event = bob_ws
        .next_where("MediaSignal", |event| event["sessionId"] == viewer)
        .await;
    assert_eq!(event["channelId"], json!(room));
    assert!(guest_ws.drain("MediaSignal").await.is_empty());

    let leave = format!("/api/activities/{}/leave", rig.salon);
    assert_eq!(
        post(
            &bob,
            &leave,
            json!({"install":INSTALL,"access":launches[1]})
        )
        .await
        .status,
        200
    );
    rig.media.delete_of(viewer).await;
    bob_ws
        .media_refused(
            room,
            viewer,
            "subscriptions",
            subscriptions,
            "Invalid media signal.",
        )
        .await;
    assert_eq!(
        bob_ws.ok("ActivityCamera", camera(1, open)).await["status"],
        403
    );
    alice_ws
        .media(room, id, "subscriptions", subscriptions)
        .await;
    assert_eq!(end_in(&rig.owner, rig.salon).await.status, 200);
    rig.media.delete_of(id).await;
    alice_ws
        .media(rig.salon, &call, "subscriptions", subscriptions)
        .await;
}

#[tokio::test]
async fn room_socket_delivers_to_the_subscribed_connection_and_wakes_host_commands() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    install(
        &rig.server,
        INSTALL,
        &json!({"id":"cards","name":"Cards","description":"Table",
        "version":"1.0.0","protocol":1,"authority":"host","seats":2}),
    );
    let mut alice_ws = browser(&rig, &rig.owner).await;
    let mut bob_ws = browser(&rig, &bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let salon = rig.salon.to_string();
    let path = format!("/api/activities/{salon}/room");
    let open = json!({"op":"open","frame":FRAME,"initialState":{}});
    let mut grants = Vec::new();
    for person in [&rig.owner, &bob] {
        let launched = launch_in(
            person,
            rig.salon,
            json!({"device":"desktop","install":INSTALL}),
        )
        .await
        .json::<Value>();
        let grant = json!({"install":INSTALL,"access":launched["access"]});
        let mut body = grant.clone();
        body["action"] = open.clone();
        let opened = post(person, &path, body).await.json::<Value>();
        assert_eq!(opened["roomHub"], true);
        assert!(opened.get("roomEvents").is_none());
        grants.push(grant);
    }
    let args = |who: usize, mut action: Value| {
        let mut body = grants[who].clone();
        action["frame"] = json!(FRAME);
        body["action"] = action;
        json!([salon, body])
    };
    let denied = alice_ws.ok("ActivityCamera", args(0, json!({"op":"open"}))).await;
    assert_eq!(denied["status"], 403, "the manifest only requested room access");
    let read = json!({"op":"read","after":0,"roomEvents":true});
    assert_eq!(
        bob_ws.ok("ActivityRoom", args(0, read.clone())).await["status"],
        403
    );
    let alice = alice_ws.ok("ActivityRoom", args(0, read.clone())).await;
    assert_eq!(alice["value"]["host"], json!(rig.owner.id));
    bob_ws.ok("ActivityRoom", args(1, read.clone())).await;
    let send = json!({"op":"send","to":bob.id,"kind":"cursor","data":17});
    let sent = alice_ws.ok("ActivityRoom", args(0, send)).await;
    assert_eq!(sent, json!({"value":{"accepted":true}}));
    let event = bob_ws
        .next_where("ActivityRoomUpdate", |e| e["message"]["kind"] == "cursor")
        .await;
    assert_eq!(event["message"]["from"], json!(rig.owner.id));
    assert_eq!(event["message"]["data"], 17);
    assert_eq!(
        bob_ws.ok("ActivityRoom", args(1, read.clone())).await["value"]["messages"],
        json!([])
    );

    // A legacy HTTP submitter can wake a host on the hub. A second submit
    // returns the cached outcome, also after switching transports.
    let submit = json!({"op":"submit","kind":"guess","id":"turn","data":42});
    assert_eq!(
        post(&bob, &path, args(1, submit.clone())[1].clone())
            .await
            .json::<Value>()["pending"],
        true
    );
    let wake = alice_ws.next_where("ActivityRoomUpdate", |_| true).await;
    assert_eq!(wake, json!({"frame":FRAME}));
    let packet = alice_ws.ok("ActivityRoom", args(0, read.clone())).await;
    assert_eq!(packet["value"]["command"]["id"], "turn");
    let decision = json!({"op":"decide","from":bob.id,"id":"turn","epoch":packet["value"]["epoch"],
        "expected":0,"patch":{"score":1},"assignments":{bob.id.as_str():"secret"},"result":"yes"});
    assert_eq!(
        alice_ws.ok("ActivityRoom", args(0, decision)).await["value"]["revision"],
        1
    );
    let settled = bob_ws
        .next_where("ActivityRoomUpdate", |e| e["settled"] == "turn")
        .await;
    assert_eq!(settled, json!({"frame":FRAME,"settled":"turn"}));
    assert_eq!(
        bob_ws.ok("ActivityRoom", args(1, submit)).await["value"]["result"],
        "yes"
    );
    assert_eq!(
        bob_ws.ok("ActivityRoom", args(1, read)).await["value"]["assignment"],
        "secret"
    );

    let mut resumed = browser(&rig, &bob).await;
    let catch_up = resumed
        .ok(
            "ActivityRoom",
            args(1, json!({"op":"read","after":0,"roomEvents":true})),
        )
        .await;
    assert_eq!(catch_up["value"]["changes"][0]["state"]["score"], 1);
    alice_ws
        .ok(
            "ActivityRoom",
            args(
                0,
                json!({"op":"send","to":bob.id,"kind":"after-reconnect","data":1}),
            ),
        )
        .await;
    resumed
        .next_where("ActivityRoomUpdate", |e| {
            e["message"]["kind"] == "after-reconnect"
        })
        .await;
    let retired = bob_ws
        .hub
        .quiet_for(std::time::Duration::from_millis(30))
        .await;
    assert!(
        !retired
            .iter()
            .any(|e| e["data"]["message"]["kind"] == "after-reconnect")
    );
}

#[tokio::test]
async fn independent_authenticated_personal_sessions_enforce_launch_modes_tokens_and_revocation() {
    let server = Server::start_with(ACTIVITIES).await;
    let alice = server.found("owner").await;
    let bob = server.register("visitor").await;
    seed(&server, INSTALL, true);
    seed(&server, VOICE_ONLY, false);
    let list = post(
        &bob,
        "/api/activities/personal/list",
        json!({"device":"desktop"}),
    )
    .await;
    assert_eq!(list.status, 200, "{}", list.text());
    let entries = list.json::<Value>()["activities"].clone();
    assert_eq!(entries.as_array().unwrap().len(), 1);
    assert_eq!(entries[0]["install"], INSTALL);
    assert_eq!(launch(&bob, VOICE_ONLY).await.status, 403);
    let first = launch(&alice, INSTALL).await;
    let second = launch(&bob, INSTALL).await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(second.status, 200, "{}", second.text());
    let a = first.json::<Value>();
    let b = second.json::<Value>();
    let open = json!({"op":"open","initialState":{"score":0}});
    let a_open = room(&alice, &a["access"], open.clone())
        .await
        .json::<Value>();
    let b_open = room(&bob, &b["access"], open.clone()).await.json::<Value>();
    assert_ne!(a_open["sessionId"], b_open["sessionId"]);
    assert_eq!(a_open["launchMode"], "personal");
    assert!(a_open["place"].is_null());
    assert_eq!(a_open["standalone"], false);
    assert_eq!(b_open["participants"].as_array().unwrap().len(), 1);
    assert_eq!(
        room(
            &alice,
            &a["access"],
            json!({"op":"write","sequence":1,"patch":{"score":8}})
        )
        .await
        .status,
        200
    );
    let snapshot = room(&bob, &b["access"], json!({"op":"read","after":-1}))
        .await
        .json::<Value>();
    assert_eq!(snapshot["changes"][0]["state"]["score"], 0);
    assert_eq!(
        room(&bob, &a["access"], json!({"op":"read","after":-1}))
            .await
            .status,
        403
    );
    let as_channel = format!("/api/activities/{}/launch", alice.id);
    assert_eq!(
        post(
            &alice,
            &as_channel,
            json!({"install":INSTALL,"device":"desktop"})
        )
        .await
        .status,
        403
    );
    let manage = format!("/api/cockpit/activities/{INSTALL}/manage");
    assert_eq!(
        post(&alice, &manage, json!({"action":"disable"}))
            .await
            .status,
        200
    );
    assert_eq!(
        room(&bob, &b["access"], json!({"op":"read","after":-1}))
            .await
            .status,
        410
    );
    assert_eq!(
        post(&alice, &manage, json!({"action":"enable"}))
            .await
            .status,
        200
    );
    let resumed = launch(&alice, INSTALL).await.json::<Value>();
    let fresh = room(&alice, &resumed["access"], open).await.json::<Value>();
    assert_ne!(a_open["sessionId"], fresh["sessionId"]);
    assert_eq!(fresh["changes"][0]["state"]["score"], 0);
    // A newly approved, voice-only release cannot change an existing personal
    // room's grants. After the update only the account with that pin may resume.
    {
        let db = server.database();
        let manifest = json!({"id":"personal-demo","name":"Demo","version":"2.0.0","description":"New voice version","protocol":1,"launchModes":["voice"]});
        let digest = "c".repeat(64);
        db.execute("INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES(?1,?2,'commit2','release2',?3,201)",
            params![INSTALL.to_uppercase(),digest,manifest.to_string()]).unwrap();
        db.execute(
            "UPDATE ActivityInstalls SET Digest=?2 WHERE Id=?1",
            params![INSTALL.to_uppercase(), digest],
        )
        .unwrap();
    }
    let pinned = post(
        &alice,
        "/api/activities/personal/list",
        json!({"device":"desktop"}),
    )
    .await
    .json::<Value>();
    assert_eq!(pinned["activities"][0]["version"], "1.0.0");
    assert_eq!(launch(&alice, INSTALL).await.status, 200);
    assert_eq!(launch(&bob, INSTALL).await.status, 403);
    assert_eq!(
        post(
            &bob,
            "/api/activities/personal/list",
            json!({"device":"desktop"})
        )
        .await
        .json::<Value>()["activities"],
        json!([])
    );
}

#[tokio::test]
async fn root_relative_assets_follow_the_origin_of_each_pinned_build() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    let visitor = server.register("visitor").await;
    seed(&server, INSTALL, true);

    let old_digest = "b".repeat(64);
    let new_digest = "c".repeat(64);
    let web_files = |installation: &str, digest: &str, version: &str| {
        let db = server.database();
        for (path, body) in [
            ("index.html", "<link rel='stylesheet' href='/assets/game.css'><script type='module' src='/assets/main.js'></script>".to_owned()),
            ("assets/game.css", format!("/* {version} */")),
            ("assets/main.js", "import('/assets/lazy.js')".to_owned()),
            ("assets/lazy.js", format!("export default '{version}'")),
        ] {
            db.execute("INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES(?1,?2,?3,?4)",
                params![installation.to_uppercase(),digest,path,body.as_bytes()]).unwrap();
        }
    };
    web_files(INSTALL, &old_digest, "first");
    let frame = |response: Response| {
        assert_eq!(response.status, 200, "{}", response.text());
        let json = response.json::<Value>();
        let (host, ticket) = json["src"]
            .as_str()
            .unwrap()
            .strip_prefix("https://")
            .unwrap()
            .split_once('/')
            .unwrap();
        let label = host.strip_suffix(".games.test").unwrap();
        assert!(label.len() <= 63 && !label.contains('.'));
        (host.to_owned(), format!("/{ticket}"))
    };
    // The wildcard vhost forwards every path into this private API namespace,
    // retaining the public Host. Each request supplies explicit browser cookies.
    let get = |host: &str, path: &str, cookie: &str| {
        let addr = server.address();
        let request = format!(
            "GET /_activity-files{path} HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        );
        async move { crate::support::raw_request(addr, request.as_bytes()).await }
    };

    let (first_host, first_ticket) = frame(launch(&owner, INSTALL).await);
    let start = get(&first_host, &first_ticket, "").await;
    assert_eq!(start.status, 302, "{}", start.text());
    assert_eq!(start.header("location"), Some("/index.html"));
    let set_cookie = start.header("set-cookie").unwrap();
    assert!(set_cookie.contains("Path=/; Secure; HttpOnly; SameSite=None; Partitioned"));
    assert!(!set_cookie.to_lowercase().contains("domain="));
    let first_cookie = set_cookie.split(';').next().unwrap();
    assert_eq!(get(&first_host, &first_ticket, "").await.status, 403);

    {
        let db = server.database();
        let manifest = json!({"id":"personal-demo","name":"Demo","version":"2.0.0","description":"Game","protocol":1,"launchModes":["personal"]});
        db.execute("INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES(?1,?2,'commit2','release2',?3,201)",
            params![INSTALL.to_uppercase(),new_digest,manifest.to_string()]).unwrap();
        db.execute(
            "UPDATE ActivityInstalls SET Digest=?2 WHERE Id=?1",
            params![INSTALL.to_uppercase(), new_digest],
        )
        .unwrap();
        // A second source distributes exactly the same ZIP and declares the
        // same activity ID. It receives an independent installation origin.
        db.execute("INSERT INTO ActivityInstalls(Id,Source,Activity,Digest,Enabled) VALUES(?1,'https://github.com/other/demo','personal-demo',?2,1)",
            params![VOICE_ONLY.to_uppercase(),new_digest]).unwrap();
        db.execute("INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES(?1,?2,'commit2','release2',?3,201)",
            params![VOICE_ONLY.to_uppercase(),new_digest,manifest.to_string()]).unwrap();
    }
    web_files(INSTALL, &new_digest, "second");
    web_files(VOICE_ONLY, &new_digest, "second");
    let (second_host, second_ticket) = frame(launch(&visitor, INSTALL).await);
    let (other_host, other_ticket) = frame(launch(&visitor, VOICE_ONLY).await);
    assert_ne!(first_host, second_host);
    assert_ne!(second_host, other_host);
    assert_eq!(get(&first_host, &second_ticket, "").await.status, 403);
    let start = get(&second_host, &second_ticket, "").await;
    assert_eq!(start.status, 302);
    let second_cookie = start
        .header("set-cookie")
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let other = get(&other_host, &other_ticket, "").await;
    assert_eq!(other.status, 302);

    for (host, cookie, version) in [
        (&first_host, first_cookie, "first"),
        (&second_host, second_cookie, "second"),
    ] {
        for page in ["/", "/index.html"] {
            let index = get(host, page, cookie).await;
            assert_eq!(index.status, 200, "{}", index.text());
            assert!(index.text().contains("src='/assets/main.js'"));
        }
        let css = get(host, "/assets/game.css", cookie).await;
        assert_eq!(css.header("content-type"), Some("text/css"));
        assert_eq!(css.text(), format!("/* {version} */"));
        let main = get(host, "/assets/main.js", cookie).await;
        assert_eq!(main.header("content-type"), Some("text/javascript"));
        assert_eq!(main.text(), "import('/assets/lazy.js')");
        assert_eq!(
            get(host, "/assets/lazy.js", cookie).await.text(),
            format!("export default '{version}'")
        );
        assert_eq!(get(host, "/_stellarr/sdk/v1.js", cookie).await.status, 200);
        assert_eq!(get(host, "/assets/missing.js", cookie).await.status, 404);
        for path in [
            "/",
            "/index.html",
            "/assets/lazy.js",
            "/_stellarr/sdk/v1.js",
        ] {
            assert_eq!(get(host, path, "").await.status, 403);
        }
    }
    for (host, cookie) in [
        (&first_host, second_cookie),
        (&second_host, first_cookie),
        (&other_host, second_cookie),
    ] {
        assert_eq!(get(host, "/assets/lazy.js", cookie).await.status, 403);
    }
    assert_eq!(
        post(
            &owner,
            &format!("/api/cockpit/activities/{INSTALL}/manage"),
            json!({"action":"disable"})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        get(&first_host, "/assets/lazy.js", first_cookie)
            .await
            .status,
        403
    );
    assert_eq!(
        get(&second_host, "/assets/lazy.js", second_cookie)
            .await
            .status,
        403
    );
    let other_cookie = other
        .header("set-cookie")
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    assert_eq!(
        get(&other_host, "/assets/lazy.js", other_cookie)
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn a_static_activity_checks_its_own_launch_even_after_the_installation_is_enabled_again() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    let other = server.register("viewer").await;
    seed(&server, INSTALL, true);
    let list = "/api/activities/personal/list";
    let manage = format!("/api/cockpit/activities/{INSTALL}/manage");
    let heartbeat = |token: &Value| json!({"device": "desktop", "lease": {"install": INSTALL, "access": token}});

    // This page never opens the SDK; only the surrounding picker makes requests.
    let first = launch(&owner, INSTALL).await.json::<Value>();
    let original = heartbeat(&first["access"]);
    assert_eq!(post(&owner, list, original.clone()).await.status, 200);
    assert_eq!(post(&other, list, original.clone()).await.status, 410);
    assert_eq!(
        post(&owner, &manage, json!({"action":"disable"}))
            .await
            .status,
        200
    );
    assert_eq!(
        post(&owner, &manage, json!({"action":"enable"}))
            .await
            .status,
        200
    );

    let next = launch(&owner, INSTALL).await.json::<Value>();
    let listed = post(&owner, list, json!({"device":"desktop"}))
        .await
        .json::<Value>();
    assert_eq!(listed["activities"][0]["running"], true);
    assert_eq!(post(&owner, list, original).await.status, 410);
    assert_eq!(
        post(&owner, list, heartbeat(&next["access"])).await.status,
        200
    );
}

#[tokio::test]
async fn voice_channel_runs_at_most_one_activity_joins_directly_and_clears_when_last_person_leaves()
{
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    let carol = rig.person("carol").await;
    seed(&rig.server, INSTALL, true);
    seed(&rig.server, VOICE_ONLY, false);

    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    let mut carol_ws = rig.connect(&carol).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;

    let salon = rig.salon.to_string();
    let launch_path = format!("/api/activities/{salon}/launch");
    let leave_path = format!("/api/activities/{salon}/leave");

    // Idle voice channel has nothing to join without an install id.
    assert_eq!(
        post(&rig.owner, &launch_path, json!({"device": "desktop"}))
            .await
            .status,
        404
    );

    // Starting the first activity announces it over realtime to everyone in the room.
    let alice_launch = post(
        &rig.owner,
        &launch_path,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await;
    assert_eq!(alice_launch.status, 200, "{}", alice_launch.text());
    let alice_session = alice_launch.json::<Value>();
    assert_eq!(alice_session["install"], INSTALL);

    let started = bob_ws
        .next_where("VoiceActivityChanged", |d| {
            d["channelId"] == salon.as_str() && !d["activity"].is_null()
        })
        .await;
    assert_eq!(started["activity"]["install"], INSTALL);
    assert_eq!(started["activity"]["name"], "Demo");

    // A second, different activity on the same voice channel is refused while one runs.
    refused(
        &post(
            &bob,
            &launch_path,
            json!({"install": VOICE_ONLY, "device": "desktop"}),
        )
        .await,
        409,
        "activity-running",
    );

    // Joining from the voice bar without specifying `install` joins the running channel activity.
    let bob_launch = post(&bob, &launch_path, json!({"device": "desktop"})).await;
    assert_eq!(bob_launch.status, 200, "{}", bob_launch.text());
    let bob_session = bob_launch.json::<Value>();
    assert_eq!(bob_session["install"], INSTALL);

    let room_path = format!("/api/activities/{salon}/room");
    let op = |session: &Value, mut action: Value| {
        action["frame"] = json!(FRAME);
        json!({"install":INSTALL, "access":session["access"], "action":action})
    };
    let open = json!({"op":"open", "initialState":{}});
    assert_eq!(
        post(&rig.owner, &room_path, op(&alice_session, open.clone()))
            .await
            .status,
        200
    );
    let peers = post(&bob, &room_path, op(&bob_session, open.clone()))
        .await
        .json::<Value>();
    assert_eq!(peers["participants"][0]["username"], rig.owner.username);
    let personal = launch(&rig.owner, INSTALL).await.json::<Value>();
    let access = &personal["access"];
    assert_eq!(room(&rig.owner, access, open).await.status, 200);
    let voice_save = op(
        &alice_session,
        json!({"op":"saveProgress", "expected":0, "data":{"mode":"voice"}}),
    );
    let solo_save = json!({"op":"saveProgress", "expected":0, "data":{"mode":"solo"}});
    let (v, s) = tokio::join!(
        post(&rig.owner, &room_path, voice_save),
        room(&rig.owner, access, solo_save)
    );
    let mut statuses = [v.status.as_u16(), s.status.as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    let load = json!({"op":"loadProgress"});
    let shared = post(&rig.owner, &room_path, op(&alice_session, load.clone()))
        .await
        .json::<Value>();
    assert_eq!(shared["revision"], 1);
    assert_eq!(
        shared,
        room(&rig.owner, access, load.clone()).await.json::<Value>()
    );
    let visitor = post(&bob, &room_path, op(&bob_session, load))
        .await
        .json::<Value>();
    assert!(visitor["data"].is_null());

    // Someone joining the voice channel later is immediately told about the live activity.
    carol_ws.join(rig.salon).await;
    let announced = carol_ws
        .next_where("VoiceActivityChanged", |d| {
            d["channelId"] == salon.as_str() && !d["activity"].is_null()
        })
        .await;
    assert_eq!(announced["activity"]["install"], INSTALL);

    // When Alice leaves the activity, Bob still holds a lease so the session stays running.
    let alice_left = post(
        &rig.owner,
        &leave_path,
        json!({"install": INSTALL, "access": alice_session["access"]}),
    )
    .await;
    assert_eq!(alice_left.status, 200);
    assert_eq!(alice_left.json::<Value>()["running"], true);

    // When Bob (the last participant) leaves, the room closes at once and announces `activity: null`.
    let bob_left = post(
        &bob,
        &leave_path,
        json!({"install": INSTALL, "access": bob_session["access"]}),
    )
    .await;
    assert_eq!(bob_left.status, 200);
    assert_eq!(bob_left.json::<Value>()["running"], false);

    let cleared = alice_ws
        .next_where("VoiceActivityChanged", |d| {
            d["channelId"] == salon.as_str() && d["activity"].is_null()
        })
        .await;
    assert!(cleared["activity"].is_null());

    // With the channel idle again, the other activity can now be launched.
    assert_eq!(
        post(
            &bob,
            &launch_path,
            json!({"install": VOICE_ONLY, "device": "desktop"})
        )
        .await
        .status,
        200
    );
}

#[tokio::test]
async fn installed_packages_share_the_instance_address_with_isolated_revocable_assets() {
    let server = crate::uploads::started(&[]).await;
    let owner = server.found("owner").await;
    install(&server, INSTALL, &json!({
        "id": "personal-demo", "name": "Demo", "version": "1.0.0", "description": "Board", "protocol": 1,
        "launchModes": ["personal"], "connects": [
            {"host":"media.example","why":"Player"}, {"host":"chat.test","why":"Instance API"}
        ]
    }));
    server
        .database()
        .execute(
            "INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES(?1,?2,'index.html',?3)",
            params![
                INSTALL.to_uppercase(),
                "b".repeat(64),
                b"<p>Custom activity</p>".as_slice()
            ],
        )
        .unwrap();
    let launched = launch(&owner, INSTALL).await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let body = launched.json::<Value>();
    let path = body["src"].as_str().unwrap().strip_prefix(ORIGIN).unwrap();
    assert!(path.starts_with("/_activity/") && path.ends_with("/index.html"));
    assert!(!path.contains(body["access"].as_str().unwrap()));
    assert_eq!(body["embedHosts"], json!(["media.example", "chat.test"]));
    let browser = server.anonymous();
    let shell_path = path.replace("/index.html", "/_stellarr/embed.html");
    let shell = browser.get(&shell_path).await;
    assert_eq!(shell.status, 200);
    assert!(shell.text().contains("/_stellarr/sdk/embed-frame.js"));
    let shell_policy = shell.header("content-security-policy").unwrap();
    assert!(shell_policy.contains("default-src 'none'"));
    assert!(shell_policy.contains("frame-src https://media.example;"));
    let asset = browser.get(path).await;
    assert_eq!(asset.status, 200, "{}", asset.text());
    assert_eq!(asset.text(), "<p>Custom activity</p>");
    let policy = asset.header("content-security-policy").unwrap();
    assert!(policy.contains("sandbox allow-scripts allow-forms allow-presentation allow-downloads;"));
    assert!(policy.contains("frame-ancestors https://chat.test;"));
    assert_eq!(asset.header("access-control-allow-origin"), Some("*"));
    assert_eq!(asset.header("referrer-policy"), Some("strict-origin"));
    assert_eq!(asset.header("cache-control"), Some("no-store"));
    assert!(asset.header("set-cookie").is_none());
    let sdk = browser.get("/_stellarr/sdk/v1.js").await;
    assert_eq!(sdk.status, 200);
    assert_eq!(sdk.header("access-control-allow-origin"), Some("*"));
    let photo = owner
        .client
        .send(crate::uploads::image("face.png").post("/api/me/images/avatar"))
        .await;
    assert_eq!(photo.status, 201);
    let opened = room(
        &owner,
        &body["access"],
        json!({"op":"open","initialState":{}}),
    )
    .await
    .json::<Value>();
    let portrait = opened["me"]["avatar"].as_str().unwrap();
    let image_url = format!("{}{}", path.strip_suffix("/index.html").unwrap(), portrait);
    assert_eq!(
        browser.get(&image_url).await.body.as_ref() as &[u8],
        crate::uploads::PNG
    );
    let saved = room(
        &owner,
        &body["access"],
        json!({"op":"saveProgress","expected":0,"data":{"level":3}}),
    )
    .await;
    assert_eq!(saved.status, 200);
    assert_eq!(
        room(&owner, &body["access"], json!({"op":"loadProgress"}))
            .await
            .json::<Value>()["data"]["level"],
        3
    );
    let disabled = post(
        &owner,
        &format!("/api/cockpit/activities/{INSTALL}/manage"),
        json!({"action":"disable"}),
    )
    .await;
    assert_eq!(disabled.status, 200);
    assert_eq!(browser.get(path).await.status, 403);
    assert_eq!(browser.get(&image_url).await.status, 403);
    assert_eq!(browser.get(&shell_path).await.status, 403);
}

/// A large binary pack, a file of a type the server has no name for, a sound
/// and an image named in capitals, as a release built for a 3D game holds them.
fn game_files(server: &Server, installation: &str) -> Vec<u8> {
    let pack: Vec<u8> = (0..1 << 20).map(|i: u32| (i % 251) as u8).collect();
    let db = server.database();
    for (path, body) in [
        ("index.html", b"<p>Game</p>".to_vec()),
        ("assets/pack.bin", pack.clone()),
        ("assets/level.sep", b"0123456789".to_vec()),
        ("audio/tone.mp3", vec![0xff; 4096]),
        ("art/Logo.PNG", crate::uploads::PNG.to_vec()),
        ("assets/empty.json", Vec::new()),
    ] {
        db.execute(
            "INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES(?1,?2,?3,?4)",
            params![installation.to_uppercase(), "b".repeat(64), path, body],
        )
        .unwrap();
    }
    pack
}

#[tokio::test]
async fn every_installed_file_answers_a_range_the_frame_can_read() {
    let server = crate::uploads::started(&[]).await;
    let owner = server.found("owner").await;
    install(&server, INSTALL, &json!({
        "id": "personal-demo", "name": "Demo", "version": "1.0.0", "description": "Board", "protocol": 1,
        "launchModes": ["personal"],
    }));
    let pack = game_files(&server, INSTALL);
    let launched = launch(&owner, INSTALL).await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let body = launched.json::<Value>();
    let page = body["src"].as_str().unwrap().strip_prefix(ORIGIN).unwrap();
    let files = page.strip_suffix("index.html").unwrap().to_owned();
    // The opaque frame asks anonymously, across origins.
    let browser = server.anonymous();
    let get = |path: &str, headers: &[(&str, &str)]| {
        let mut request = Request::new(Method::GET, &format!("{files}{path}"));
        for (name, value) in headers {
            request = request.header(name, value);
        }
        browser.send(request)
    };

    let part = get("assets/pack.bin", &[("Range", "bytes=1000-1999")]).await;
    assert_eq!(part.status, 206, "{}", part.text());
    assert_eq!(part.body.as_ref() as &[u8], &pack[1000..2000]);
    assert_eq!(part.header("content-range"), Some("bytes 1000-1999/1048576"));
    assert_eq!(part.header("content-length"), Some("1000"));
    assert_eq!(part.header("content-type"), Some("application/octet-stream"));
    assert_eq!(part.header("accept-ranges"), Some("bytes"));
    assert_eq!(part.header("access-control-allow-origin"), Some("*"));
    assert_eq!(
        part.header("access-control-expose-headers"),
        Some("Content-Range, Accept-Ranges")
    );
    assert_eq!(part.header("cache-control"), Some("no-store"));
    let tail = get("assets/pack.bin", &[("Range", "bytes=-16")]).await;
    assert_eq!(tail.status, 206);
    assert_eq!(tail.body.as_ref() as &[u8], &pack[pack.len() - 16..]);
    let whole = get("assets/pack.bin", &[]).await;
    assert_eq!(whole.status, 200);
    assert_eq!(whole.body.len(), pack.len());
    assert_eq!(whole.header("accept-ranges"), Some("bytes"));
    // Nothing here has a validator for If-Range to match.
    let unmatched = get(
        "assets/pack.bin",
        &[("Range", "bytes=0-9"), ("If-Range", "\"old\"")],
    )
    .await;
    assert_eq!(unmatched.status, 200);
    assert_eq!(unmatched.body.len(), pack.len());
    let past = get("assets/pack.bin", &[("Range", "bytes=1048576-")]).await;
    assert_eq!(past.status, 416);
    assert_eq!(past.header("content-range"), Some("bytes */1048576"));
    assert!(past.body.is_empty());
    let several = get("assets/pack.bin", &[("Range", "bytes=0-1,4-5")]).await;
    assert_eq!(several.status, 200);

    let unknown = get("assets/level.sep", &[("Range", "bytes=2-4")]).await;
    assert_eq!(unknown.status, 206);
    assert_eq!(unknown.text(), "234");
    assert_eq!(unknown.header("content-type"), Some("application/octet-stream"));
    let sound = get("audio/tone.mp3", &[("Range", "bytes=0-99")]).await;
    assert_eq!(sound.status, 206);
    assert_eq!(sound.header("content-type"), Some("audio/mpeg"));
    assert_eq!(sound.body.len(), 100);
    let image = get("art/Logo.PNG", &[]).await;
    assert_eq!(image.header("content-type"), Some("image/png"));
    assert_eq!(image.body.as_ref() as &[u8], crate::uploads::PNG);
    let document = get("index.html", &[("Range", "bytes=3-6")]).await;
    assert_eq!(document.status, 206);
    assert_eq!(document.text(), "Game");
    assert_eq!(
        document.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    // An empty file has no range to send: it answers whole.
    for headers in [&[][..], &[("Range", "bytes=0-9")][..]] {
        let empty = get("assets/empty.json", headers).await;
        assert_eq!(empty.status, 200);
        assert!(empty.body.is_empty());
        assert_eq!(empty.header("content-length"), Some("0"));
    }
    assert_eq!(get("assets/missing.bin", &[]).await.status, 404);
}

#[tokio::test]
async fn a_dedicated_origin_answers_ranges_of_every_file() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    seed(&server, INSTALL, true);
    let pack = game_files(&server, INSTALL);
    let launched = launch(&owner, INSTALL).await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let (host, ticket) = launched.json::<Value>()["src"]
        .as_str()
        .unwrap()
        .strip_prefix("https://")
        .unwrap()
        .split_once('/')
        .map(|(host, ticket)| (host.to_owned(), format!("/{ticket}")))
        .unwrap();
    let get = |path: &str, cookie: &str, range: &str| {
        let addr = server.address();
        let request = format!(
            "GET /_activity-files{path} HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\n{range}Connection: close\r\n\r\n"
        );
        async move { crate::support::raw_request(addr, request.as_bytes()).await }
    };
    let start = get(&ticket, "", "").await;
    assert_eq!(start.status, 302);
    let cookie = start
        .header("set-cookie")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let part = get("/assets/pack.bin", &cookie, "Range: bytes=524288-524351\r\n").await;
    assert_eq!(part.status, 206, "{}", part.text());
    assert_eq!(part.body, &pack[524288..524352]);
    assert_eq!(
        part.header("content-range"),
        Some("bytes 524288-524351/1048576")
    );
    assert_eq!(part.header("accept-ranges"), Some("bytes"));
    assert_eq!(part.header("access-control-allow-origin"), None);
    let unknown = get("/assets/level.sep", &cookie, "Range: bytes=-3\r\n").await;
    assert_eq!(unknown.status, 206);
    assert_eq!(unknown.text(), "789");
    let sdk = get("/_stellarr/sdk/v1.js", &cookie, "Range: bytes=0-5\r\n").await;
    assert_eq!(sdk.status, 206);
    assert_eq!(sdk.text(), "import");
    let past = get("/assets/level.sep", &cookie, "Range: bytes=10-\r\n").await;
    assert_eq!(past.status, 416);
    assert_eq!(past.header("content-range"), Some("bytes */10"));
}

/// The web client's request for the file index of a launch's release, with the
/// launch's lease in `X-Stellarr-Access` (`session.assets`).
async fn file_index(client: &crate::support::Client, install: &str, access: Option<&str>) -> Response {
    let mut request = Request::new(Method::GET, &format!("/api/activities/personal/files/{install}"));
    if let Some(access) = access {
        request = request.header("X-Stellarr-Access", access);
    }
    client.send(request).await
}

/// The (installation, release) pairs the list tells this person's device to keep.
async fn installed(person: &Person) -> Vec<(String, String)> {
    let list = post(person, "/api/activities/personal/list", json!({"device": "desktop"})).await;
    assert_eq!(list.status, 200, "{}", list.text());
    let mut pairs: Vec<(String, String)> = list.json::<Value>()["installed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["install"].as_str().unwrap().to_owned(),
                entry["digest"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    pairs.sort();
    pairs
}

#[tokio::test]
async fn a_launch_names_its_release_and_only_its_lease_reads_the_file_index() {
    let server = crate::uploads::started(&[]).await;
    let owner = server.found("owner").await;
    let visitor = server.register("visitor").await;
    install(&server, INSTALL, &json!({
        "id": "personal-demo", "name": "Demo", "version": "1.0.0", "description": "Board", "protocol": 1,
        "launchModes": ["personal"],
    }));
    let pack = game_files(&server, INSTALL);
    // A voice-only activity is listed for clean-up all the same; a disabled one is not.
    seed(&server, VOICE_ONLY, false);
    let disabled = "4c1f8a2e-3b5d-4e6f-9a7b-8c9d0e1f2a3b";
    install(&server, disabled, &json!({
        "id": "off-demo", "name": "Off", "version": "1.0.0", "description": "Off", "protocol": 1,
        "launchModes": ["personal"],
    }));
    server
        .database()
        .execute("UPDATE ActivityInstalls SET Enabled=0 WHERE Id=?1", [disabled.to_uppercase()])
        .unwrap();
    let old = "b".repeat(64);
    let mut expected = vec![(INSTALL.to_owned(), old.clone()), (VOICE_ONLY.to_owned(), old.clone())];
    expected.sort();
    assert_eq!(installed(&owner).await, expected);

    let launched = launch(&owner, INSTALL).await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let body = launched.json::<Value>();
    assert_eq!(body["digest"], old);
    let access = body["access"].as_str().unwrap().to_owned();

    let index = file_index(&owner.client, INSTALL, Some(&access)).await;
    assert_eq!(index.status, 200, "{}", index.text());
    assert_eq!(index.header("cache-control"), Some("private, no-store"));
    let listed = index.json::<Value>();
    assert_eq!(listed["digest"], old);
    assert_eq!(
        listed["files"],
        json!([
            {"path": "art/Logo.PNG", "bytes": crate::uploads::PNG.len()},
            {"path": "assets/empty.json", "bytes": 0},
            {"path": "assets/level.sep", "bytes": 10},
            {"path": "assets/pack.bin", "bytes": pack.len()},
            {"path": "audio/tone.mp3", "bytes": 4096},
            {"path": "index.html", "bytes": 11},
        ])
    );

    // Without the lease, with another one, as somebody else, from another
    // session of the same account, or with no session at all, it says nothing.
    assert_eq!(file_index(&owner.client, INSTALL, None).await.status, 403);
    let stranger = Id::random().to_string();
    assert_eq!(file_index(&owner.client, INSTALL, Some(&stranger)).await.status, 403);
    assert_eq!(file_index(&owner.client, INSTALL, Some("not-an-id")).await.status, 403);
    assert_eq!(file_index(&visitor.client, INSTALL, Some(&access)).await.status, 403);
    let elsewhere = server.sign_in(&owner).await;
    assert_eq!(file_index(&elsewhere, INSTALL, Some(&access)).await.status, 403);
    assert_eq!(file_index(&server.anonymous(), INSTALL, Some(&access)).await.status, 401);
    // The lease names the installation it was given for.
    assert_eq!(file_index(&owner.client, VOICE_ONLY, Some(&access)).await.status, 403);

    // An Update while the session runs: the list keeps the pinned release
    // beside the new one, and the index still describes the pinned one.
    let new = "c".repeat(64);
    {
        let db = server.database();
        let manifest = json!({"id":"personal-demo","name":"Demo","version":"2.0.0","description":"Board","protocol":1,"launchModes":["personal"]});
        db.execute("INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) VALUES(?1,?2,'commit2','release2',?3,201)",
            params![INSTALL.to_uppercase(), new, manifest.to_string()]).unwrap();
        db.execute("UPDATE ActivityInstalls SET Digest=?2 WHERE Id=?1", params![INSTALL.to_uppercase(), new]).unwrap();
        db.execute(
            "INSERT INTO ActivityFiles(Install,Digest,Path,Content) VALUES(?1,?2,'index.html',?3)",
            params![INSTALL.to_uppercase(), new, b"<p>Two</p>".as_slice()],
        )
        .unwrap();
    }
    let mut expected = vec![
        (INSTALL.to_owned(), old.clone()),
        (INSTALL.to_owned(), new.clone()),
        (VOICE_ONLY.to_owned(), old.clone()),
    ];
    expected.sort();
    assert_eq!(installed(&owner).await, expected);
    // Somebody without a session in it has only the current release to keep.
    let mut theirs = vec![(INSTALL.to_owned(), new.clone()), (VOICE_ONLY.to_owned(), old.clone())];
    theirs.sort();
    assert_eq!(installed(&visitor).await, theirs);
    let pinned = file_index(&owner.client, INSTALL, Some(&access)).await;
    assert_eq!(pinned.status, 200);
    assert_eq!(pinned.json::<Value>()["digest"], old);

    // Disable ends the session: the index refuses, and the list drops the
    // installation, so the device deletes its copies.
    let disable = post(
        &owner,
        &format!("/api/cockpit/activities/{INSTALL}/manage"),
        json!({"action":"disable"}),
    )
    .await;
    assert_eq!(disable.status, 200);
    assert_eq!(file_index(&owner.client, INSTALL, Some(&access)).await.status, 403);
    assert_eq!(installed(&owner).await, vec![(VOICE_ONLY.to_owned(), old.clone())]);

    // Signed out, the session's own cookie reads nothing either.
    let enable = post(
        &owner,
        &format!("/api/cockpit/activities/{INSTALL}/manage"),
        json!({"action":"enable"}),
    )
    .await;
    assert_eq!(enable.status, 200);
    let again = launch(&owner, INSTALL).await.json::<Value>();
    let access = again["access"].as_str().unwrap().to_owned();
    assert_eq!(again["digest"], new);
    let current = file_index(&owner.client, INSTALL, Some(&access)).await;
    assert_eq!(current.json::<Value>()["files"], json!([{"path": "index.html", "bytes": 10}]));
    let out = owner.client.post_json("/api/auth/logout", &json!({})).await;
    assert!(out.status.is_success(), "{}", out.text());
    assert_eq!(file_index(&owner.client, INSTALL, Some(&access)).await.status, 401);
}

#[tokio::test]
async fn the_file_index_needs_a_seat_in_the_voice_channel() {
    let rig = voice_rig().await;
    seed(&rig.server, INSTALL, true);
    let mut alice_ws = rig.connect(&rig.owner).await;
    alice_ws.join(rig.salon).await;
    let launched = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let body = launched.json::<Value>();
    assert_eq!(body["digest"], "b".repeat(64));
    let access = body["access"].as_str().unwrap();
    let path = format!("/api/activities/{}/files/{INSTALL}", rig.salon);
    let ask = || {
        rig.owner
            .client
            .send(Request::new(Method::GET, &path).header("X-Stellarr-Access", access))
    };
    let seated = ask().await;
    assert_eq!(seated.status, 200, "{}", seated.text());
    assert_eq!(seated.json::<Value>()["files"], json!([]));
    alice_ws.leave().await;
    assert_eq!(ask().await.status, 403);
}

#[tokio::test]
async fn private_progress_survives_a_release_and_server_restart_on_a_second_device() {
    let folder = crate::support::TempDir::new();
    let env = [
        ("STELLARR_ACTIVITY_DOMAIN", "games.test"),
        ("STELLARR_ACTIVITY_ORIGIN", ORIGIN),
    ];
    let server = Server::start_in(folder.path(), &env).await;
    let mut alice = server.found("owner").await;
    let bob = server.register("visitor").await;
    seed(&server, INSTALL, true);
    let phone = post(
        &alice,
        "/api/activities/personal/launch",
        json!({"install":INSTALL,"device":"phone"}),
    )
    .await
    .json::<Value>();
    let access = &phone["access"];
    let open = json!({"op":"open","initialState":{}});
    let load = json!({"op":"loadProgress"});
    assert_eq!(room(&alice, access, load.clone()).await.status, 403);
    let first = room(&alice, access, open.clone()).await.json::<Value>();
    assert_eq!(first["progress"], true);
    let save = |level| json!({"op":"saveProgress","expected":0,"data":{"level":level}});
    let (one, two) = tokio::join!(room(&alice, access, save(7)), room(&alice, access, save(9)));
    let (level, other) = if one.status == 200 {
        (7, two)
    } else {
        assert_eq!(two.status, 200);
        (9, one)
    };
    assert_eq!(other.status, 409);
    assert_eq!(
        room(&alice, access, save(level)).await.json::<Value>()["revision"],
        1
    );
    assert_eq!(
        room(
            &alice,
            access,
            json!({"op":"saveProgress","expected":1,"data":{"x":"a".repeat(65536)}})
        )
        .await
        .status,
        413
    );
    let bob_launch = launch(&bob, INSTALL).await.json::<Value>();
    let bob_open = room(&bob, &bob_launch["access"], open.clone())
        .await
        .json::<Value>();
    assert!(bob_open.get("data").is_none());
    assert_eq!(
        room(&bob, &bob_launch["access"], load.clone())
            .await
            .json::<Value>(),
        json!({"revision":0,"data":null})
    );
    assert_eq!(room(&bob, access, load.clone()).await.status, 403);

    let second = "c".repeat(64);
    {
        let db = server.database();
        db.execute("INSERT INTO ActivityVersions(Install,Digest,Revision,Release,Manifest,Bytes) SELECT Install,?2,'v2','release2',json_set(Manifest,'$.version','2.0.0'),Bytes FROM ActivityVersions WHERE Install=?1", params![INSTALL.to_uppercase(), second]).unwrap();
        db.execute(
            "UPDATE ActivityInstalls SET Digest=?2 WHERE Id=?1",
            params![INSTALL.to_uppercase(), second],
        )
        .unwrap();
    }
    assert!(server.stop().await);
    let server = Server::start_in(folder.path(), &env).await;
    alice.client = server.sign_in(&alice).await;
    let desktop = launch(&alice, INSTALL).await.json::<Value>();
    assert_ne!(
        phone["src"].as_str().unwrap().split('/').nth(2),
        desktop["src"].as_str().unwrap().split('/').nth(2)
    );
    let opened = room(&alice, &desktop["access"], open).await.json::<Value>();
    assert_ne!(opened["sessionId"], first["sessionId"]);
    assert_eq!(opened["me"]["id"], first["me"]["id"]);
    let saved = json!({"revision":1,"data":{"level":level}});
    assert_eq!(
        room(&alice, &desktop["access"], load.clone())
            .await
            .json::<Value>(),
        saved
    );
    assert_eq!(
        post(
            &alice,
            &format!("/api/cockpit/activities/{INSTALL}/manage"),
            json!({"action":"uninstall"})
        )
        .await
        .status,
        200
    );
    seed(&server, VOICE_ONLY, true);
    let reinstalled = launch(&alice, VOICE_ONLY).await.json::<Value>();
    let in_reinstall = |action: Value| json!({"install":VOICE_ONLY,"access":reinstalled["access"],"action":action});
    let route = "/api/activities/personal/room";
    assert_eq!(
        post(
            &alice,
            route,
            in_reinstall(json!({"op":"open","initialState":{},"frame":FRAME}))
        )
        .await
        .status,
        200
    );
    assert_eq!(
        post(
            &alice,
            route,
            in_reinstall(json!({"op":"loadProgress","frame":FRAME}))
        )
        .await
        .json::<Value>(),
        saved
    );
    assert_eq!(
        post(
            &alice,
            &format!("/api/cockpit/activities/{VOICE_ONLY}/manage"),
            json!({"action":"uninstall"})
        )
        .await
        .status,
        200
    );
    seed(&server, INSTALL, true);
    server
        .database()
        .execute(
            "UPDATE ActivityInstalls SET Source='https://github.com/unrelated/demo' WHERE Id=?1",
            [INSTALL.to_uppercase()],
        )
        .unwrap();
    let unrelated = launch(&alice, INSTALL).await.json::<Value>();
    assert_eq!(
        room(
            &alice,
            &unrelated["access"],
            json!({"op":"open","initialState":{}})
        )
        .await
        .status,
        200
    );
    assert_eq!(
        room(&alice, &unrelated["access"], load)
            .await
            .json::<Value>(),
        json!({"revision":0,"data":null})
    );
}

#[tokio::test]
async fn activity_profiles_refresh_and_the_frame_can_load_a_members_current_avatar() {
    let server = crate::uploads::started(&[
        ("STELLARR_ACTIVITY_DOMAIN", "games.test"),
        ("STELLARR_ACTIVITY_ORIGIN", ORIGIN),
    ])
    .await;
    let alice = server.found("owner").await;
    seed(&server, INSTALL, true);
    let launch = launch(&alice, INSTALL).await.json::<Value>();
    let access = &launch["access"];
    let initial = room(&alice, access, json!({"op":"open","initialState":{}}))
        .await
        .json::<Value>();
    assert!(initial["me"]["avatar"].is_null());
    let photo = alice
        .client
        .send(crate::uploads::image("face.png").post("/api/me/images/avatar"))
        .await;
    assert_eq!(photo.status, 201, "{}", photo.text());
    assert_eq!(
        alice
            .client
            .send(Request::new(Method::PATCH, "/api/me").json(&json!({"displayName":"New Name"})))
            .await
            .status,
        200
    );
    let latest = room(&alice, access, json!({"op":"read"}))
        .await
        .json::<Value>();
    let player = &latest["participants"][0];
    assert_eq!(player["name"], "New Name");
    let avatar = player["avatar"].as_str().unwrap();
    let src = launch["src"]
        .as_str()
        .unwrap()
        .strip_prefix("https://")
        .unwrap();
    let (host, start) = src.split_once('/').unwrap();
    let get = |path: &str, cookie: &str| {
        let request = format!(
            "GET /_activity-files/{path} HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        );
        let address = server.address();
        async move { crate::support::raw_request(address, request.as_bytes()).await }
    };
    let started = get(start, "").await;
    let cookie = started
        .header("set-cookie")
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let path = avatar.trim_start_matches('/');
    let picture = get(path, cookie).await;
    assert_eq!(picture.status, 200);
    assert_eq!(picture.header("content-type"), Some("image/png"));
    assert_eq!(picture.body.as_slice(), crate::uploads::PNG);
    assert_eq!(get(path, "").await.status, 403);
    assert_eq!(
        alice
            .client
            .send(Request::new(Method::DELETE, "/api/me/images/avatar"))
            .await
            .status,
        200
    );
    let removed = room(&alice, access, json!({"op":"read"}))
        .await
        .json::<Value>();
    assert!(removed["participants"][0]["avatar"].is_null());
    assert_eq!(get(path, cookie).await.status, 403);
}

#[tokio::test]
async fn the_picker_names_the_owner_the_permissions_the_card_details_and_what_runs_only_in_voice() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    let visitor = server.register("visitor").await;
    install(
        &server,
        INSTALL,
        &json!({"id":"personal-demo","name":"Demo","version":"1.0.0","description":"Board","protocol":1,
            "launchModes":["personal"],"permissions":["media.microphoneLevel"],"seats":6,"minPlayers":2,
            "categories":["games","party"],"author":{"name":"Stellarr Activities","url":"https://example.org/labs"}}),
    );
    seed(&server, VOICE_ONLY, false);

    let listed = post(
        &visitor,
        "/api/activities/personal/list",
        json!({"device":"desktop"}),
    )
    .await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    let listed = listed.json::<Value>();
    assert_eq!(
        listed["activities"][0]["permissions"],
        json!(["media.microphoneLevel"])
    );
    // What the picker's card shows, as the manifest says it.
    let card = &listed["activities"][0];
    assert_eq!(card["seats"], 6);
    assert_eq!(card["minPlayers"], 2);
    assert_eq!(card["categories"], json!(["games", "party"]));
    assert_eq!(
        card["author"],
        json!({"name": "Stellarr Activities", "url": "https://example.org/labs"})
    );
    assert_eq!(card["solo"], true);
    assert_eq!(listed["voiceOnly"], json!(["Duel"]));
    assert!(listed["live"].is_null());
    assert_eq!(
        listed["owner"],
        json!({"id": owner.id, "name": "Owner", "avatar": null})
    );
    assert_eq!(listed["viewerIsOwner"], false);
    let own = post(
        &owner,
        "/api/activities/personal/list",
        json!({"device":"desktop"}),
    )
    .await
    .json::<Value>();
    assert_eq!(own["viewerIsOwner"], true);
}

#[tokio::test]
async fn a_release_refuses_a_device_it_does_not_run_on() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    install(
        &server,
        INSTALL,
        &json!({"id":"personal-demo","name":"Demo","version":"1.0.0","description":"Board","protocol":1,
            "launchModes":["personal"],"devices":["desktop"]}),
    );

    let phone = post(
        &owner,
        "/api/activities/personal/launch",
        json!({"install": INSTALL, "device": "phone"}),
    )
    .await;
    refused(&phone, 422, "unsupported-device");
}

#[tokio::test]
async fn whoever_launches_a_voice_activity_hosts_it_and_the_picker_shows_it_running() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    seed(&rig.server, INSTALL, true);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;

    let launched = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    assert_eq!(launched.json::<Value>()["host"], rig.owner.id.as_str());

    let listed = post(
        &bob,
        &format!("/api/activities/{}/list", rig.salon),
        json!({"device": "desktop"}),
    )
    .await
    .json::<Value>();
    assert_eq!(listed["live"]["install"], INSTALL);
    assert_eq!(listed["live"]["host"], rig.owner.id.as_str());
}

#[tokio::test]
async fn members_who_see_the_channel_hear_of_its_activity_without_sitting_in_it() {
    let rig = voice_rig().await;
    let carol = rig.person("carol").await;
    seed(&rig.server, INSTALL, true);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut carol_ws = rig.connect(&carol).await;
    alice_ws.join(rig.salon).await;

    let launched = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await;
    assert_eq!(launched.status, 200, "{}", launched.text());

    let activity = announced(&mut carol_ws, rig.salon, |a| !a.is_null()).await;
    assert_eq!(
        activity,
        json!({"install": INSTALL, "name": "Demo", "icon": null, "host": rig.owner.id,
            "participants": [rig.owner.id], "seats": null})
    );
}

#[tokio::test]
async fn hosting_passes_to_whoever_has_been_inside_longest_when_the_host_leaves_the_activity() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    let carol = rig.person("carol").await;
    seed(&rig.server, INSTALL, true);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    let mut carol_ws = rig.connect(&carol).await;
    for ws in [&mut alice_ws, &mut bob_ws, &mut carol_ws] {
        ws.join(rig.salon).await;
    }

    let alice = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await
    .json::<Value>();
    for who in [&bob, &carol] {
        let joined = launch_in(who, rig.salon, json!({"device": "desktop"})).await;
        assert_eq!(joined.status, 200, "{}", joined.text());
    }
    let left = post(
        &rig.owner,
        &format!("/api/activities/{}/leave", rig.salon),
        json!({"install": INSTALL, "access": alice["access"]}),
    )
    .await;
    assert_eq!(left.status, 200, "{}", left.text());

    let activity = announced(&mut bob_ws, rig.salon, |a| a["host"] == bob.id.as_str()).await;
    assert_eq!(activity["participants"], json!([bob.id, carol.id]));
}

#[tokio::test]
async fn hosting_passes_on_when_the_host_leaves_the_voice_channel() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    seed(&rig.server, INSTALL, true);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let launched = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let joined = launch_in(&bob, rig.salon, json!({"device": "desktop"})).await;
    assert_eq!(joined.status, 200, "{}", joined.text());

    // The host's lease goes with the seat, at once rather than when it lapses.
    alice_ws.leave().await;

    let activity = announced(&mut bob_ws, rig.salon, |a| a["host"] == bob.id.as_str()).await;
    assert_eq!(activity["participants"], json!([bob.id]));
}

#[tokio::test]
async fn the_host_ends_the_activity_for_everyone_in_it() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    seed(&rig.server, INSTALL, true);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let launched = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let joined = launch_in(&bob, rig.salon, json!({"device": "desktop"})).await;
    assert_eq!(joined.status, 200, "{}", joined.text());

    let ended = end_in(&rig.owner, rig.salon).await;
    assert_eq!(ended.status, 200, "{}", ended.text());
    assert_eq!(ended.json::<Value>(), json!({"ok": true}));
    announced(&mut bob_ws, rig.salon, Value::is_null).await;
}

#[tokio::test]
async fn only_the_host_ends_an_activity_and_only_one_that_runs() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    seed(&rig.server, INSTALL, true);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;

    refused(&end_in(&rig.owner, rig.salon).await, 404, "not-found");
    let launched = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    refused(&end_in(&bob, rig.salon).await, 403, "not-host");
}

#[tokio::test]
async fn somebody_who_does_not_host_cannot_swap_the_activity() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    seed(&rig.server, INSTALL, true);
    seed(&rig.server, VOICE_ONLY, false);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let launched = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await;
    assert_eq!(launched.status, 200, "{}", launched.text());

    let swap = launch_in(
        &bob,
        rig.salon,
        json!({"install": VOICE_ONLY, "device": "desktop", "replace": true}),
    )
    .await;
    refused(&swap, 403, "not-host");
}

#[tokio::test]
async fn the_host_swaps_the_activity_for_everyone_and_hosts_the_next() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    seed(&rig.server, INSTALL, true);
    seed(&rig.server, VOICE_ONLY, false);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let launched = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": INSTALL, "device": "desktop"}),
    )
    .await;
    assert_eq!(launched.status, 200, "{}", launched.text());
    let joined = launch_in(&bob, rig.salon, json!({"device": "desktop"})).await;
    assert_eq!(joined.status, 200, "{}", joined.text());

    let swapped = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": VOICE_ONLY, "device": "desktop", "replace": true}),
    )
    .await;
    assert_eq!(swapped.status, 200, "{}", swapped.text());
    assert_eq!(swapped.json::<Value>()["install"], VOICE_ONLY);

    // Those who were in the old activity hear it end, then what runs instead.
    announced(&mut bob_ws, rig.salon, Value::is_null).await;
    let next = announced(&mut bob_ws, rig.salon, |_| true).await;
    assert_eq!(next["install"], VOICE_ONLY);
    assert_eq!(next["participants"], json!([rig.owner.id]));
}

#[tokio::test]
async fn a_full_activity_turns_the_next_person_away() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    install(
        &rig.server,
        VOICE_ONLY,
        &json!({"id":"voice-demo","name":"Duel","version":"1.0.0","description":"Board","protocol":1,"seats":1}),
    );
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let launched = launch_in(
        &rig.owner,
        rig.salon,
        json!({"install": VOICE_ONLY, "device": "desktop"}),
    )
    .await;
    assert_eq!(launched.status, 200, "{}", launched.text());

    refused(
        &launch_in(&bob, rig.salon, json!({"device": "desktop"})).await,
        409,
        "full",
    );
}

#[tokio::test]
async fn the_channel_list_learns_what_runs_in_the_voice_channels_a_member_sees() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    let carol = rig.person("carol").await;
    seed(&rig.server, INSTALL, true);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut carol_ws = rig.connect(&carol).await;
    alice_ws.join(rig.night).await;
    carol_ws.join(rig.salon).await;
    for (who, room) in [(&rig.owner, rig.night), (&carol, rig.salon)] {
        let launched = launch_in(who, room, json!({"install": INSTALL, "device": "desktop"})).await;
        assert_eq!(launched.status, 200, "{}", launched.text());
    }
    // Bob sees the salon, but no longer the night shift.
    rig.channel_override(rig.base_role(), rig.night, 0, VIEW_CHANNEL);

    let snapshot = get(&bob, &format!("/api/activities/live?server={}", rig.server_id)).await;
    assert_eq!(snapshot.status, 200, "{}", snapshot.text());
    let snapshot = snapshot.json::<Value>();
    assert_eq!(snapshot.as_array().map(Vec::len), Some(1), "{snapshot}");
    assert_eq!(snapshot[0]["channelId"], rig.salon.to_string().as_str());
    assert_eq!(snapshot[0]["activity"]["host"], carol.id.as_str());
    let elsewhere = get(&bob, &format!("/api/activities/live?server={}", Id::random())).await;
    assert_eq!(elsewhere.status, 403);
}

#[tokio::test]
async fn the_library_says_when_each_activity_came_and_what_the_last_update_check_found() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    let viewer = server.register("viewer").await;
    seed(&server, INSTALL, true);
    seed(&server, VOICE_ONLY, false);
    let (old, dated) = (INSTALL.to_uppercase(), VOICE_ONLY.to_uppercase());
    let db = server.database();
    let check = "INSERT INTO ActivityUpdateChecks(Install,Digest,CheckedAt,NextAt,Version,Release,Error) VALUES(?1,?2,?3,?4,?5,?6,?7)";
    // Installed before dates were kept, and looked at since.
    db.execute(check, params![old, "b".repeat(64), "2026-11-28 09:30:00", "2026-11-28 21:30:00",
        "1.1.0", "https://github.com/test/demo/releases/tag/v1.1.0", Option::<String>::None]).unwrap();
    // Installed on the first, updated on the twentieth, and looked at only
    // while the version before was installed.
    db.execute("UPDATE ActivityInstalls SET InstalledAt='2026-11-01 10:00:00' WHERE Id=?1", [&dated]).unwrap();
    db.execute("UPDATE ActivityVersions SET InstalledAt='2026-11-20 08:15:00' WHERE Install=?1", [&dated]).unwrap();
    db.execute(check, params![dated, "a".repeat(64), "2026-11-10 09:30:00", "2026-11-10 21:30:00",
        Option::<String>::None, Option::<String>::None, "GitHub could not supply the releases."]).unwrap();

    let library = get(&owner, "/api/cockpit/activities").await.json::<Value>();
    assert_eq!(library["checkHours"], 12);
    let entry = |id: &str| {
        library["activities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["install"].as_str().unwrap().eq_ignore_ascii_case(id))
            .unwrap()
            .clone()
    };
    let first = entry(INSTALL);
    assert_eq!(first["installedAt"], Value::Null);
    assert_eq!(first["updatedAt"], Value::Null);
    assert_eq!(
        first["check"],
        json!({"checkedAt":"2026-11-28T09:30:00Z","version":"1.1.0",
            "release":"https://github.com/test/demo/releases/tag/v1.1.0","error":null})
    );
    let second = entry(VOICE_ONLY);
    assert_eq!(second["installedAt"], "2026-11-01T10:00:00Z");
    assert_eq!(second["updatedAt"], "2026-11-20T08:15:00Z");
    assert_eq!(second["check"], Value::Null, "a finding about a replaced version is not shown");

    // Looking now is the owner's, and an installation that is not there is not looked for.
    let unknown = "/api/cockpit/activities/0b5c4f0e-7b1d-4a52-9d3e-2f6a1c9e8b70/check";
    assert_eq!(viewer.client.send(request(unknown)).await.status, 403);
    assert_eq!(owner.client.send(request(unknown)).await.status, 404);

    // Uninstalling takes the installation's findings with it.
    let manage = format!("/api/cockpit/activities/{INSTALL}/manage");
    assert_eq!(post(&owner, &manage, json!({"action":"uninstall"})).await.status, 200);
    let kept: Vec<String> = db
        .prepare("SELECT Install FROM ActivityUpdateChecks")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kept, [dated]);
}

#[tokio::test]
async fn a_look_for_an_update_is_kept_for_the_library_failure_and_all() {
    let server = Server::start_with(ACTIVITIES).await;
    let owner = server.found("owner").await;
    seed(&server, INSTALL, true);
    // A source the installer refuses to read, so the look fails before it reaches GitHub.
    server
        .database()
        .execute(
            "UPDATE ActivityInstalls SET Source='https://example.com/test/demo' WHERE Id=?1",
            [INSTALL.to_uppercase()],
        )
        .unwrap();

    let answer = owner
        .client
        .send(request(&format!("/api/cockpit/activities/{INSTALL}/check")))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let check = answer.json::<Value>();
    assert_eq!(check["error"], "Paste a public GitHub repository or release URL.");
    assert_eq!(check["version"], Value::Null);
    assert!(check["checkedAt"].is_string());

    let library = get(&owner, "/api/cockpit/activities").await.json::<Value>();
    assert_eq!(library["activities"][0]["check"], check);
}

/// An installation of a demo that asks for shared storage, with `extra` in its manifest.
fn storing(server: &Server, id: &str, extra: Value) {
    let mut manifest = json!({"id":"board-demo","name":"Board","version":"1.0.0","description":"Board",
        "protocol":1,"launchModes":["voice","personal"],"permissions":["storage.shared"]});
    for (key, value) in extra.as_object().unwrap() {
        manifest[key] = value.clone();
    }
    install(server, id, &manifest);
}
/// One shared storage call of a frame in a voice channel's session.
async fn stored(who: &Person, channel: Id, session: &Value, mut action: Value) -> Response {
    action["op"] = json!("storage");
    action["frame"] = json!(FRAME);
    post(
        who,
        &format!("/api/activities/{channel}/room"),
        json!({"install":session["install"],"access":session["access"],"action":action}),
    )
    .await
}
/// Opens a frame of a voice channel's session.
async fn opened(who: &Person, channel: Id, session: &Value) -> Value {
    let answer = post(
        who,
        &format!("/api/activities/{channel}/room"),
        json!({"install":session["install"],"access":session["access"],
            "action":{"op":"open","initialState":{},"frame":FRAME}}),
    )
    .await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    answer.json()
}
/// What an installation keeps in shared storage, as Cockpit reads it.
async fn usage(owner: &Person) -> Value {
    let answer = get(owner, &format!("/api/cockpit/activities/{INSTALL}/storage")).await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    answer.json()
}

#[tokio::test]
async fn shared_storage_is_kept_for_the_instance_and_per_channel_and_goes_with_its_channel() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    storing(&rig.server, INSTALL, json!({}));
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let alice = launch_in(&rig.owner, rig.salon, json!({"install": INSTALL, "device": "desktop"}))
        .await
        .json::<Value>();
    let joined = launch_in(&bob, rig.salon, json!({"device": "desktop"}))
        .await
        .json::<Value>();
    assert_eq!(opened(&rig.owner, rig.salon, &alice).await["storage"], true);
    opened(&bob, rig.salon, &joined).await;
    let (owner, salon) = (&rig.owner, rig.salon);

    let set = json!({"scope":"instance","call":"recordSet","key":"doc","value":{"v":1},"expected":0});
    let first = stored(owner, salon, &alice, set.clone()).await;
    assert_eq!(first.json::<Value>(), json!({"revision": 1}), "{}", first.text());
    let read = stored(&bob, salon, &joined, json!({"scope":"instance","call":"recordGet","key":"doc"}))
        .await
        .json::<Value>();
    assert_eq!(read["record"]["value"], json!({"v": 1}));
    assert_eq!(read["record"]["author"], owner.id.as_str());
    // Somebody else's write against the same revision loses, and says why.
    let mut late = set.clone();
    late["value"] = json!({"v": 2});
    refused(&stored(&bob, salon, &joined, late).await, 409, "conflict");
    let here = json!({"scope":"channel","call":"recordSet","key":"here","value":"salon"});
    assert_eq!(stored(owner, salon, &alice, here).await.status, 200);

    let save = json!({"scope":"instance","call":"boardSave","board":"best","score":7,"data":{"level":2}});
    assert_eq!(stored(owner, salon, &alice, save).await.json::<Value>()["saved"], true);
    // Under shared authority each person writes only their own entry.
    let theirs = json!({"scope":"instance","call":"boardSave","board":"best","score":9,"for":owner.id});
    refused(&stored(&bob, salon, &joined, theirs).await, 403, "readOnly");
    let top = stored(&bob, salon, &joined, json!({"scope":"instance","call":"boardTop","board":"best"}))
        .await
        .json::<Value>();
    assert_eq!(top["total"], 1);
    assert_eq!(top["items"][0]["rank"], 1);
    assert_eq!(top["items"][0]["person"]["id"], owner.id.as_str());
    assert!(top["items"][0]["person"]["name"].is_string());
    assert_eq!(top["items"][0]["data"], json!({"level": 2}));

    // A launch of one's own reads the instance's data, and has no channel.
    let solo = launch(&bob, INSTALL).await.json::<Value>();
    let access = &solo["access"];
    assert_eq!(
        room(&bob, access, json!({"op":"open","initialState":{}})).await.status,
        200
    );
    let fetch = |scope: &str, key: &str| json!({"op":"storage","scope":scope,"call":"recordGet","key":key});
    assert_eq!(
        room(&bob, access, fetch("instance", "doc")).await.json::<Value>()["record"]["revision"],
        1
    );
    assert_eq!(room(&bob, access, fetch("channel", "here")).await.status, 400);

    let counted = json!({
        "instance": {"records": 1, "recordBytes": 7, "boards": 1, "entries": 1, "files": 0, "fileBytes": 0},
        "channel": {"records": 1, "recordBytes": 7, "boards": 0, "entries": 0, "files": 0, "fileBytes": 0,
            "channels": 1},
        "mine": {"records": 0, "recordBytes": 0, "boards": 0, "entries": 0, "files": 0, "fileBytes": 0,
            "accounts": 0},
    });
    assert_eq!(usage(owner).await, counted);
    let path = format!("/api/cockpit/activities/{INSTALL}/storage");
    assert_eq!(get(&bob, &path).await.status, 403);

    // Deleting the channel deletes what the activity kept in it.
    let removed = owner
        .client
        .send(Request::new(Method::DELETE, &format!("/api/admin/channels/{salon}")))
        .await;
    assert!(removed.status.is_success(), "{}", removed.text());
    let left = usage(owner).await;
    assert_eq!(left["instance"], counted["instance"]);
    assert_eq!(left["channel"]["records"], 0);
    assert_eq!(left["channel"]["channels"], 0);

    let wiped = post(owner, &format!("{path}/wipe"), json!({})).await;
    assert_eq!(wiped.status, 200, "{}", wiped.text());
    assert_eq!(wiped.json::<Value>()["instance"]["records"], 0);
    assert_eq!(
        room(&bob, access, fetch("instance", "doc")).await.json::<Value>(),
        json!({"record": null})
    );
    // Revisions keep counting after a wipe, so none is given twice.
    let again = json!({"op":"storage","scope":"instance","call":"recordSet","key":"doc","value":3});
    assert_eq!(room(&bob, access, again).await.json::<Value>()["revision"], 3);
    let uninstalled = post(
        owner,
        &format!("/api/cockpit/activities/{INSTALL}/manage"),
        json!({"action":"uninstall"}),
    )
    .await;
    assert_eq!(uninstalled.status, 200, "{}", uninstalled.text());
    let rows: i64 = rig
        .server
        .database()
        .query_row(
            "SELECT (SELECT COUNT(*) FROM ActivityRecords) + (SELECT COUNT(*) FROM ActivityBoards)
                + (SELECT COUNT(*) FROM ActivityStoreRevisions)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn under_host_authority_only_the_host_writes_and_without_the_permission_nobody_reads() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    storing(&rig.server, INSTALL, json!({"authority": "host"}));
    seed(&rig.server, VOICE_ONLY, true);
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let alice = launch_in(&rig.owner, rig.salon, json!({"install": INSTALL, "device": "desktop"}))
        .await
        .json::<Value>();
    let joined = launch_in(&bob, rig.salon, json!({"device": "desktop"}))
        .await
        .json::<Value>();
    opened(&rig.owner, rig.salon, &alice).await;
    opened(&bob, rig.salon, &joined).await;
    let (owner, salon) = (&rig.owner, rig.salon);

    let write = json!({"scope":"instance","call":"recordSet","key":"doc","value":1});
    refused(&stored(&bob, salon, &joined, write).await, 403, "readOnly");
    let for_bob = json!({"scope":"channel","call":"boardSave","board":"best","score":3,"for":bob.id});
    assert_eq!(stored(owner, salon, &alice, for_bob).await.json::<Value>()["saved"], true);
    let mine = json!({"scope":"channel","call":"boardGet","board":"best","person":bob.id});
    let entry = stored(&bob, salon, &joined, mine.clone()).await.json::<Value>();
    assert_eq!(entry["entry"]["person"]["id"], bob.id.as_str());
    assert_eq!(entry["entry"]["rank"], 1);
    let remove = json!({"scope":"channel","call":"boardRemove","board":"best"});
    refused(&stored(&bob, salon, &joined, remove.clone()).await, 403, "readOnly");
    let mut for_him = remove;
    for_him["for"] = json!(bob.id);
    assert_eq!(stored(owner, salon, &alice, for_him).await.status, 200);
    assert_eq!(
        stored(&bob, salon, &joined, mine).await.json::<Value>(),
        json!({"entry": null})
    );
    // Somebody outside the session is nobody the host writes for.
    let stranger = json!({"scope":"instance","call":"boardSave","board":"best","score":1,"for":Id::random()});
    refused(&stored(owner, salon, &alice, stranger).await, 404, "notFound");

    // An activity that never asked for shared storage reads none of it.
    let plain = launch(&bob, VOICE_ONLY).await.json::<Value>();
    let in_plain = |action: Value| json!({"install":VOICE_ONLY,"access":plain["access"],"action":action});
    let route = "/api/activities/personal/room";
    let open = json!({"op":"open","initialState":{},"frame":FRAME});
    assert_eq!(post(&bob, route, in_plain(open)).await.status, 200);
    let read = json!({"op":"storage","scope":"instance","call":"recordGet","key":"doc","frame":FRAME});
    refused(&post(&bob, route, in_plain(read)).await, 403, "permission");
}

/// The parent page's upload of a file for a frame of this session: the lease
/// and the frame ride in headers, the bytes are the body.
async fn put_file(who: &Person, channel: &str, session: &Value, query: &str, bytes: &[u8]) -> Response {
    let install = session["install"].as_str().unwrap_or(INSTALL);
    let upload = request(&format!("/api/activities/{channel}/storage/files?{query}"))
        .header("X-Stellarr-Install", install)
        .header("X-Stellarr-Access", session["access"].as_str().unwrap())
        .header("X-Stellarr-Frame", FRAME)
        .bytes("application/octet-stream", bytes.to_vec());
    who.client.send(upload).await
}
/// The parent page's download of one file's bytes for a frame of this session.
async fn file_bytes(who: &Person, channel: &str, session: &Value, scope: &str, file: &Value) -> Response {
    let install = session["install"].as_str().unwrap_or(INSTALL);
    post(
        who,
        &format!("/api/activities/{channel}/storage/file"),
        json!({"install":install,"access":session["access"],
            "action":{"call":"fileGet","scope":scope,"file":file,"frame":FRAME}}),
    )
    .await
}
fn queued_for_deletion(server: &Server, file: &Value) -> bool {
    server
        .database()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM ObjectDeletions WHERE ObjectKey=?1)",
            [format!("activity-files/{}", file.as_str().unwrap())],
            |row| row.get(0),
        )
        .unwrap()
}

#[tokio::test]
async fn shared_files_pass_through_the_parent_page_and_go_by_their_author_or_from_cockpit() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    storing(&rig.server, INSTALL, json!({}));
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(&bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let alice = launch_in(&rig.owner, rig.salon, json!({"install": INSTALL, "device": "desktop"}))
        .await
        .json::<Value>();
    let joined = launch_in(&bob, rig.salon, json!({"device": "desktop"}))
        .await
        .json::<Value>();
    opened(&rig.owner, rig.salon, &alice).await;
    opened(&bob, rig.salon, &joined).await;
    let (owner, salon) = (&rig.owner, rig.salon.to_string());

    let put = put_file(owner, &salon, &alice, "scope=instance&name=notes.txt&type=text%2Fplain", b"hello").await;
    assert_eq!(put.status, 200, "{}", put.text());
    let notes = put.json::<Value>();
    assert_eq!(notes["name"], "notes.txt");
    assert_eq!(notes["type"], "text/plain");
    assert_eq!(notes["size"], 5);
    assert_eq!(notes["author"], owner.id.as_str());
    assert!(notes["createdAt"].is_i64());
    let put = put_file(&bob, &salon, &joined, "scope=channel&name=b%C3%B3b.bin&type=application%2Fx-save", b"bob").await;
    assert_eq!(put.status, 200, "{}", put.text());
    let saved = put.json::<Value>();
    assert_eq!(saved["name"], "bób.bin");

    // The bytes come back inert; the type the frame gave rides beside them.
    let got = file_bytes(&bob, &salon, &joined, "instance", &notes["id"]).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.body.as_ref(), b"hello");
    assert_eq!(got.header("content-type"), Some("application/octet-stream"));
    assert_eq!(got.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(got.header("x-stellarr-file-type"), Some("text/plain"));
    // Each scope holds its own files.
    refused(&file_bytes(&bob, &salon, &joined, "channel", &notes["id"]).await, 404, "notFound");
    let info = json!({"scope":"channel","call":"fileInfo","file":saved["id"]});
    assert_eq!(stored(owner, rig.salon, &alice, info).await.json::<Value>(), json!({"file": saved}));
    let page = stored(&bob, rig.salon, &joined, json!({"scope":"instance","call":"fileList"}))
        .await
        .json::<Value>();
    assert_eq!(page, json!({"items": [notes], "next": null}));

    // What the room refuses is refused before a byte is kept: a type that is
    // more than a plain media type, and an upload without its lease.
    let html = put_file(owner, &salon, &alice, "scope=instance&name=a.html&type=text%2Fhtml%3Bcharset%3Dutf-8", b"<p>").await;
    assert_eq!(html.status, 400, "{}", html.text());
    let mut leaseless = alice.clone();
    leaseless["access"] = json!(Id::random());
    assert_eq!(put_file(owner, &salon, &leaseless, "scope=instance&name=a&type=text%2Fplain", b"a").await.status, 403);

    let counted = usage(owner).await;
    assert_eq!((counted["instance"]["files"].clone(), counted["instance"]["fileBytes"].clone()), (json!(1), json!(5)));
    assert_eq!((counted["channel"]["files"].clone(), counted["channel"]["fileBytes"].clone()), (json!(1), json!(3)));
    assert_eq!(counted["channel"]["channels"], 1);

    // Only the author deletes a file under shared authority.
    let drop_notes = json!({"scope":"instance","call":"fileDelete","file":notes["id"]});
    refused(&stored(&bob, rig.salon, &joined, drop_notes.clone()).await, 403, "readOnly");
    assert_eq!(stored(owner, rig.salon, &alice, drop_notes.clone()).await.json::<Value>(), json!({}));
    assert!(queued_for_deletion(&rig.server, &notes["id"]));
    refused(&file_bytes(&bob, &salon, &joined, "instance", &notes["id"]).await, 404, "notFound");
    // A delete whose answer was lost is asked again and finds nothing to do.
    assert_eq!(stored(owner, rig.salon, &alice, drop_notes).await.status, 200);

    // Cockpit lists each file with its scope, channel and server.
    let path = format!("/api/cockpit/activities/{INSTALL}/storage/files");
    assert_eq!(get(&bob, &path).await.status, 403);
    let listed = get(owner, &path).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    let listed = listed.json::<Value>();
    assert_eq!(listed["next"], Value::Null);
    let only = &listed["items"][0];
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    assert_eq!(only["id"], saved["id"]);
    assert_eq!(only["author"]["id"], bob.id.as_str());
    assert!(only["author"]["name"].is_string());
    assert_eq!(only["scope"], "channel");
    assert_eq!(only["channel"]["id"], salon.as_str());
    assert!(only["channel"]["name"].is_string());
    assert!(only["channel"]["server"].is_string());
    assert_eq!(only["channel"]["direct"], false);
    let remove = format!("{path}/{}/delete", saved["id"].as_str().unwrap());
    let removed = post(owner, &remove, json!({})).await;
    assert_eq!(removed.status, 200, "{}", removed.text());
    assert_eq!(removed.json::<Value>()["channel"]["files"], 0);
    assert!(queued_for_deletion(&rig.server, &saved["id"]));
    assert_eq!(post(owner, &remove, json!({})).await.status, 404);
}

#[tokio::test]
async fn a_shared_file_lands_in_a_backup_and_comes_back_with_its_restore() {
    let folder = crate::support::TempDir::new();
    std::fs::create_dir_all(folder.path().join("db")).unwrap();
    let first = Server::start_in(folder.path(), ACTIVITIES).await;
    let mut owner = first.found("owner").await;
    storing(&first, INSTALL, json!({}));
    let solo = launch(&owner, INSTALL).await.json::<Value>();
    let access = &solo["access"];
    assert_eq!(room(&owner, access, json!({"op":"open","initialState":{}})).await.status, 200);
    let put = put_file(&owner, "personal", &solo, "scope=instance&name=save.bin&type=application%2Foctet-stream", b"level 3").await;
    assert_eq!(put.status, 200, "{}", put.text());
    let file = put.json::<Value>()["id"].clone();
    // An upload the server stopped in the middle of: its object is in the
    // store, its note stays, and no row names it.
    let unfinished = format!("activity-files/{}", Id::random());
    let left = folder.path().join("files").join(&unfinished);
    std::fs::write(&left, b"half").unwrap();
    first
        .database()
        .execute(
            "INSERT INTO ActivityFileUploads (ObjectKey, StartedAt) VALUES (?1, '2026-01-01 00:00:00.0000000')",
            [&unfinished],
        )
        .unwrap();

    let started = owner
        .client
        .post_json(
            "/api/cockpit/backups",
            &json!({"database": true, "objects": true, "keys": true, "instance": true}),
        )
        .await;
    assert_eq!(started.status, 202, "{}", started.text());
    let list = crate::backups::settled(&owner.client).await;
    let id = list["backups"][0]["id"].as_str().unwrap().to_string();
    let archive = folder.path().join("backups").join(&id);
    assert!(first.stop().await);
    // Gone from the store after the backup, so that only the archive holds it.
    let object = folder.path().join("files/activity-files").join(file.as_str().unwrap());
    std::fs::remove_file(&object).unwrap();

    let applied = stellarr_api::backups::restore::apply(
        &archive,
        folder.path(),
        stellarr_api::values::Timestamp::now(),
    );
    assert!(applied.is_ok(), "{applied:?}");
    let second = Server::start_in(folder.path(), ACTIVITIES).await;
    owner.client = second.sign_in(&owner).await;
    let solo = launch(&owner, INSTALL).await.json::<Value>();
    assert_eq!(room(&owner, &solo["access"], json!({"op":"open","initialState":{}})).await.status, 200);
    let got = file_bytes(&owner, "personal", &solo, "instance", &file).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.body.as_ref(), b"level 3");
    // The restore put back the store as the backup holds it, without the
    // unfinished upload's object; its note came back with the database, for
    // the housekeeping to clear.
    assert!(!left.exists(), "the backup held {unfinished}");
    let notes: i64 = second
        .database()
        .query_row("SELECT COUNT(*) FROM ActivityFileUploads", [], |row| row.get(0))
        .unwrap();
    assert_eq!(notes, 1);
    second.stop().await;
}

/// Alice and Bob in the salon's session of `INSTALL`, each with a frame open,
/// and the connections that keep them in the salon.
async fn both_in_the_salon(rig: &Rig, bob: &Person) -> (Value, Value, [Peer; 2]) {
    let mut alice_ws = rig.connect(&rig.owner).await;
    let mut bob_ws = rig.connect(bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let alice = launch_in(&rig.owner, rig.salon, json!({"install": INSTALL, "device": "desktop"}))
        .await
        .json::<Value>();
    let joined = launch_in(bob, rig.salon, json!({"device": "desktop"}))
        .await
        .json::<Value>();
    opened(&rig.owner, rig.salon, &alice).await;
    opened(bob, rig.salon, &joined).await;
    (alice, joined, [alice_ws, bob_ws])
}
/// One room operation of a frame in a voice channel's session.
async fn in_room(who: &Person, channel: Id, session: &Value, mut action: Value) -> Response {
    action["frame"] = json!(FRAME);
    post(
        who,
        &format!("/api/activities/{channel}/room"),
        json!({"install":session["install"],"access":session["access"],"action":action}),
    )
    .await
}

/// Under shared authority a file's author deletes it from any seat: a
/// spectator their own and nobody else's.
#[tokio::test]
async fn a_shared_file_goes_by_its_author_even_from_a_spectator_s_seat() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    storing(&rig.server, INSTALL, json!({}));
    let (alice, joined, _peers) = both_in_the_salon(&rig, &bob).await;
    let (owner, salon) = (&rig.owner, rig.salon);
    let query = "scope=channel&name=a.txt&type=text%2Fplain";
    let channel = salon.to_string();
    let bobs = put_file(&bob, &channel, &joined, query, b"bob").await.json::<Value>()["id"].clone();
    let alices = put_file(owner, &channel, &alice, query, b"alice").await.json::<Value>()["id"].clone();

    let watching = in_room(&bob, salon, &joined, json!({"op":"seat","claim":false})).await;
    assert_eq!(watching.status, 200, "{}", watching.text());
    assert!(!watching.json::<Value>()["seats"].as_array().unwrap().contains(&json!(bob.id)));
    refused(&put_file(&bob, &channel, &joined, query, b"more").await, 403, "readOnly");
    let drop = |file: &Value| json!({"scope":"channel","call":"fileDelete","file":file});
    refused(&stored(&bob, salon, &joined, drop(&alices)).await, 403, "readOnly");
    assert_eq!(stored(&bob, salon, &joined, drop(&bobs)).await.json::<Value>(), json!({}));
    assert!(queued_for_deletion(&rig.server, &bobs));
    let left = stored(&bob, salon, &joined, json!({"scope":"channel","call":"fileList"})).await;
    let left = left.json::<Value>()["items"].as_array().unwrap().iter().map(|item| item["id"].clone()).collect::<Vec<_>>();
    assert_eq!(left, [alices]);
}

/// Under host authority the host deletes any file, and a host who handed the
/// session on still deletes their own.
#[tokio::test]
async fn under_host_authority_the_host_deletes_any_file_and_a_former_host_their_own() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    storing(&rig.server, INSTALL, json!({"authority": "host"}));
    let (alice, joined, _peers) = both_in_the_salon(&rig, &bob).await;
    let (owner, salon) = (&rig.owner, rig.salon);
    let query = "scope=instance&name=a.txt&type=text%2Fplain";
    let channel = salon.to_string();
    let first = put_file(owner, &channel, &alice, query, b"one").await.json::<Value>()["id"].clone();
    let second = put_file(owner, &channel, &alice, query, b"two").await.json::<Value>()["id"].clone();
    refused(&put_file(&bob, &channel, &joined, query, b"bob").await, 403, "readOnly");

    let view = in_room(&bob, salon, &joined, json!({"op":"read","after":0})).await.json::<Value>();
    assert_eq!(view["host"], owner.id.as_str());
    let handed = in_room(owner, salon, &alice, json!({"op":"transfer","to":bob.id,"epoch":view["epoch"]})).await;
    assert_eq!(handed.status, 200, "{}", handed.text());
    assert_eq!(handed.json::<Value>()["host"], bob.id.as_str());

    let drop = |file: &Value| json!({"scope":"instance","call":"fileDelete","file":file});
    assert_eq!(stored(owner, salon, &alice, drop(&first)).await.json::<Value>(), json!({}));
    assert_eq!(stored(&bob, salon, &joined, drop(&second)).await.json::<Value>(), json!({}));
    for file in [&first, &second] {
        assert!(queued_for_deletion(&rig.server, file));
    }
    let left = stored(&bob, salon, &joined, json!({"scope":"instance","call":"fileList"})).await;
    assert_eq!(left.json::<Value>()["items"], json!([]));
}

/// The largest file there is passes whole through the parent page's route,
/// and one byte more is refused on its declared size.
#[tokio::test]
async fn a_shared_file_holds_sixteen_mebibytes_and_not_a_byte_more() {
    let rig = voice_rig().await;
    storing(&rig.server, INSTALL, json!({}));
    let owner = &rig.owner;
    let solo = launch(owner, INSTALL).await.json::<Value>();
    assert_eq!(room(owner, &solo["access"], json!({"op":"open","initialState":{}})).await.status, 200);
    let query = "scope=instance&name=big.bin&type=application%2Foctet-stream";
    let largest: Vec<u8> = (0..16 * 1024 * 1024).map(|at: u32| (at % 251) as u8).collect();

    let put = put_file(owner, "personal", &solo, query, &largest).await;
    assert_eq!(put.status, 200, "{}", put.text());
    let kept = put.json::<Value>();
    assert_eq!(kept["size"], 16 * 1024 * 1024);
    let got = file_bytes(owner, "personal", &solo, "instance", &kept["id"]).await;
    assert_eq!(got.status, 200, "{}", got.text());
    assert_eq!(got.header("content-length"), Some("16777216"));
    assert!(got.body.as_ref() == largest.as_slice(), "the bytes came back changed");

    let over = [largest.as_slice(), b"!"].concat();
    refused(&put_file(owner, "personal", &solo, query, &over).await, 413, "tooLarge");
    assert_eq!(usage(owner).await["instance"]["files"], 1);
    // The bytes went through the staging folder, and nothing of them is left there.
    assert_eq!(crate::uploads::staged(&rig.server), 0);
}

/// Files of activities have an upload budget of their own: a player who used
/// it up still sends chat attachments, and one who used up chat's still
/// sends files to an activity.
#[tokio::test]
async fn activity_files_and_chat_uploads_count_against_budgets_of_their_own() {
    use crate::uploads::{image, upload};

    let server = Server::start_with(&[
        ("STELLARR_ENVIRONMENT", "Development"),
        ("STELLARR_ACTIVITY_DOMAIN", "games.test"),
        ("STELLARR_ACTIVITY_ORIGIN", ORIGIN),
        ("Uploads__MinimumFreeDataRootBytes", "0"),
        ("RateLimiting__Uploads__PermitLimit", "1"),
        ("RateLimiting__ActivityUploads__PermitLimit", "1"),
    ])
    .await;
    let owner = server.found("owner").await;
    let bob = server.register("bob").await;
    storing(&server, INSTALL, json!({}));
    let query = "scope=instance&name=a.bin&type=application%2Foctet-stream";
    let mut solos = Vec::new();
    for who in [&owner, &bob] {
        let solo = launch(who, INSTALL).await.json::<Value>();
        assert_eq!(room(who, &solo["access"], json!({"op":"open","initialState":{}})).await.status, 200);
        solos.push(solo);
    }
    // The owner uses up the activity's budget; chat still takes the attachment.
    assert_eq!(put_file(&owner, "personal", &solos[0], query, b"one").await.status, 200);
    let over = put_file(&owner, "personal", &solos[0], query, b"two").await;
    assert_eq!(over.status, 429);
    assert_eq!(upload(&owner, image("a.png")).await.status, 201);
    // Bob uses up chat's; the activity still takes his file.
    assert_eq!(upload(&bob, image("b.png")).await.status, 201);
    assert_eq!(upload(&bob, image("c.png")).await.status, 429);
    assert_eq!(put_file(&bob, "personal", &solos[1], query, b"three").await.status, 200);
    server.stop().await;
}

/// What somebody keeps of their own reaches nobody else, and is theirs to
/// write from any seat. A frame that watches a scope hears what changes in it
/// in every room of the activity, but not what it wrote itself.
#[tokio::test]
async fn an_accounts_own_storage_is_its_alone_and_a_watching_frame_hears_the_others() {
    let rig = voice_rig().await;
    let bob = rig.person("bob").await;
    storing(&rig.server, INSTALL, json!({"authority": "host"}));
    let mut alice_ws = browser(&rig, &rig.owner).await;
    let mut bob_ws = browser(&rig, &bob).await;
    alice_ws.join(rig.salon).await;
    bob_ws.join(rig.salon).await;
    let alice = launch_in(&rig.owner, rig.salon, json!({"install": INSTALL, "device": "desktop"}))
        .await
        .json::<Value>();
    let joined = launch_in(&bob, rig.salon, json!({"device": "desktop"}))
        .await
        .json::<Value>();
    let first = opened(&rig.owner, rig.salon, &alice).await;
    assert_eq!((first["storageMine"].clone(), first["storageWatch"].clone()), (json!(true), json!(true)));
    opened(&bob, rig.salon, &joined).await;
    let (owner, salon) = (&rig.owner, rig.salon);
    let channel = salon.to_string();

    // Bob does not host, and writes his own all the same.
    let draft = json!({"scope":"mine","call":"recordSet","key":"draft","value":"his"});
    let written = stored(&bob, salon, &joined, draft).await;
    assert_eq!(written.status, 200, "{}", written.text());
    let get = json!({"scope":"mine","call":"recordGet","key":"draft"});
    assert_eq!(stored(&bob, salon, &joined, get.clone()).await.json::<Value>()["record"]["value"], "his");
    assert_eq!(stored(owner, salon, &alice, get).await.json::<Value>(), json!({"record": null}));
    let query = "scope=mine&name=notes.txt&type=text%2Fplain";
    let file = put_file(&bob, &channel, &joined, query, b"notes").await;
    assert_eq!(file.status, 200, "{}", file.text());
    let file = file.json::<Value>()["id"].clone();
    assert_eq!(file_bytes(&bob, &channel, &joined, "mine", &file).await.status, 200);
    refused(&file_bytes(owner, &channel, &alice, "mine", &file).await, 404, "notFound");
    let files = json!({"scope":"mine","call":"fileList"});
    assert_eq!(stored(owner, salon, &alice, files.clone()).await.json::<Value>()["items"], json!([]));
    assert_eq!(stored(&bob, salon, &joined, files).await.json::<Value>()["items"].as_array().unwrap().len(), 1);
    let board = json!({"scope":"mine","call":"boardSave","board":"best","score":1});
    assert_eq!(stored(&bob, salon, &joined, board).await.status, 400);
    // Cockpit counts what each account keeps, and lists none of it.
    let counted = usage(owner).await;
    assert_eq!(
        (counted["mine"]["records"].clone(), counted["mine"]["files"].clone(), counted["mine"]["accounts"].clone()),
        (json!(1), json!(1), json!(1))
    );
    let listed = get_files(owner).await;
    assert_eq!(listed["items"], json!([]));

    // Both frames watch, and their room sockets are their streams.
    let args = |session: &Value, mut action: Value| {
        action["frame"] = json!(FRAME);
        json!([channel, {"install": session["install"], "access": session["access"], "action": action}])
    };
    let watch = json!({"op":"watch","scopes":["instance","mine"]});
    let read = json!({"op":"read","after":0,"roomEvents":true});
    for (ws, session) in [(&mut alice_ws, &alice), (&mut bob_ws, &joined)] {
        let watching = ws.ok("ActivityRoom", args(session, watch.clone())).await;
        assert_eq!(watching["value"]["watching"], json!(["instance", "mine"]));
        ws.ok("ActivityRoom", args(session, read.clone())).await;
    }
    let doc = json!({"scope":"instance","call":"recordSet","key":"doc","value":1});
    assert_eq!(stored(owner, salon, &alice, doc).await.status, 200);
    assert_eq!(bob_ws.next_where("ActivityRoomUpdate", |_| true).await, json!({"frame": FRAME}));
    let heard = bob_ws.ok("ActivityRoom", args(&joined, read.clone())).await;
    let notices = &heard["value"]["stored"];
    assert_eq!(notices.as_array().map(Vec::len), Some(1), "{heard}");
    assert_eq!(
        (notices[0]["scope"].clone(), notices[0]["key"].clone(), notices[0]["deleted"].clone()),
        (json!("instance"), json!("doc"), json!(false))
    );
    assert_eq!(notices[0]["author"], owner.id.as_str());
    // The frame that wrote hears nothing of it, and nobody hears of another's own.
    let hers = json!({"scope":"mine","call":"recordSet","key":"draft","value":"hers"});
    assert_eq!(stored(owner, salon, &alice, hers).await.status, 200);
    let alone = alice_ws.ok("ActivityRoom", args(&alice, read.clone())).await;
    assert!(alone["value"].get("stored").is_none(), "{alone}");
    let quiet = bob_ws.ok("ActivityRoom", args(&joined, read.clone())).await;
    assert!(quiet["value"].get("stored").is_none(), "{quiet}");

    // Bob's own scope reaches his frame in a room of his own.
    let solo = launch(&bob, INSTALL).await.json::<Value>();
    let access = &solo["access"];
    assert_eq!(room(&bob, access, json!({"op":"open","initialState":{}})).await.status, 200);
    assert_eq!(room(&bob, access, json!({"op":"watch","scopes":["mine"]})).await.status, 200);
    let gone = json!({"scope":"mine","call":"recordDelete","key":"draft"});
    assert_eq!(stored(&bob, salon, &joined, gone).await.status, 200);
    let elsewhere = room(&bob, access, json!({"op":"read","after":0})).await.json::<Value>();
    assert_eq!(elsewhere["stored"][0]["key"], "draft", "{elsewhere}");
    assert_eq!(elsewhere["stored"][0]["deleted"], true);
    let here = bob_ws.ok("ActivityRoom", args(&joined, read)).await;
    assert!(here["value"].get("stored").is_none(), "{here}");
}

/// Cockpit's list of an installation's files.
async fn get_files(owner: &Person) -> Value {
    let listed = get(owner, &format!("/api/cockpit/activities/{INSTALL}/storage/files")).await;
    assert_eq!(listed.status, 200, "{}", listed.text());
    listed.json()
}
