//! A real activity in the real engine against a real instance: the SDK
//! example `orbita` installed on a disposable API, framed by the host page at
//! the instance's own origin under the instance's unchanged headers, its
//! calls performed by the owner's client, its state read by a second
//! participant. Needs the engine pack, `STELLARR_API_BIN` and `sqlite3`.
#![cfg(target_os = "linux")]

#[path = "../../engine/tests/common/scene.rs"]
mod scene;
mod support;

use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};
use stellarr_engine::{FromHelper, Open, Sandbox, ToHelper};
use stellarr_ui::paint::{Rect, Surface};
use support::instance::{Instance, Launch, ORIGIN, uuid};
use support::{Run, shots};

/// Orbita's option buttons.
const OPTION: [u8; 3] = [0x39, 0x31, 0x5b];

fn open(origin: &str, launch: &Launch) -> ToHelper {
    ToHelper::Open(Open {
        origin: origin.into(),
        src: launch.src.clone(),
        title: "Orbita".into(),
        permissions: launch.permissions.clone(),
        embed_hosts: vec![],
        locale: "pl".into(),
        volume: 1.0,
        ..Default::default()
    })
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn orbita() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/activities/orbita")
}

fn answers(room: &Value) -> Value {
    room["changes"]
        .as_array()
        .and_then(|c| c.last())
        .map(|c| c["state"]["answers"].clone())
        .unwrap_or_default()
}

fn stage(run: &Run, scale: f32, name: &str) {
    let (width, height) = (run.picture.width, run.picture.height);
    let margin = (24.0 * scale) as u32;
    let mut surface = Surface::new(width + 2 * margin, height + 2 * margin);
    let rect = Rect::new(margin as i32, margin as i32, width, height);
    scene::stage(&mut surface, rect, scale, &run.picture, "Orbita");
    let bg = scene::BACKGROUND;
    let at = ((margin * surface.width() + margin) * 4) as usize;
    assert_eq!(surface.pixels()[at..at + 3], [bg.r, bg.g, bg.b]);
    if let Some(dir) = shots() {
        scene::save(&surface, &dir.join(format!("{name}.ppm")));
    }
}

#[test]
#[ignore = "needs the engine pack, STELLARR_API_BIN and sqlite3"]
fn orbita_runs_under_the_instance_headers_and_a_second_player_sees_its_answer() {
    let instance = Instance::start();
    let install = instance.install(&orbita(), "orbita");
    let launch = instance.launch(&install);
    assert!(
        launch.src.starts_with("https://chat.test/_activity/"),
        "{}",
        launch.src
    );
    let started = Instant::now();
    let mut run = Run::start("orbita", Sandbox::Off, &instance.switches()).unwrap();
    let (host, relayed) = (&instance, launch.clone());
    run.relay = Some(Box::new(move |body| host.relay(&relayed, body)));
    run.send(ToHelper::Resize {
        width: 960,
        height: 540,
        scale: 1.0,
    });
    run.send(open(ORIGIN, &launch));

    // The frame connected through the page and its `open` went to the API.
    run.wait(
        Duration::from_secs(30),
        |e| matches!(e, FromHelper::Bridge { body, .. } if body.contains("\"op\":\"open\"")),
    )
    .unwrap_or_else(|| panic!("no open call: {:?}\n{}", run.said, run.helper_log()));
    let opened = started.elapsed();
    let end = Instant::now() + Duration::from_secs(20);
    while run.find(OPTION).is_none() {
        assert!(
            Instant::now() < end,
            "orbita drew no options: {:?}",
            run.said
        );
        run.idle(Duration::from_millis(200));
    }
    eprintln!(
        "orbita: open call after {opened:?}, options drawn after {:?}",
        started.elapsed()
    );
    if let Some(dir) = shots() {
        run.save(&dir.join("orbita-open.ppm"));
    }

    // The engine got the frame's own headers, as the API sends them.
    let src = launch.src.split('#').next().unwrap();
    let seen = run
        .said
        .iter()
        .find_map(|e| match e {
            FromHelper::Response {
                url,
                status,
                headers,
            } if url.starts_with(src) => Some((*status, headers.clone())),
            _ => None,
        })
        .expect("the frame's response");
    assert_eq!(seen.0, 200);
    let direct = instance.fetch_headers(&launch.src);
    let engine_csp = header(&seen.1, "content-security-policy").expect("csp in engine");
    let direct_csp = header(&direct, "content-security-policy").expect("csp direct");
    eprintln!("frame CSP as the engine saw it:\n{engine_csp}");
    assert_eq!(engine_csp, direct_csp);
    assert!(engine_csp.contains("frame-ancestors https://chat.test"));
    for name in [
        "permissions-policy",
        "referrer-policy",
        "x-content-type-options",
    ] {
        assert_eq!(header(&seen.1, name), header(&direct, name), "{name}");
    }

    // A second participant joins and reads the room before the answer...
    let guest = instance.guest_launch(&install);
    let frame = uuid();
    let before = instance
        .guest_room(
            &guest,
            json!({"op":"open","frame":frame,"initialState":{"answers":[]}}),
        )
        .expect("guest open");
    assert_eq!(answers(&before), json!([]));

    // ...the owner clicks the first option in the engine...
    let (x, y) = run.find(OPTION).unwrap();
    let writes = run.calls("\"op\":\"write\"");
    run.click(x as i32 + 24, y as i32 + 12);
    run.wait(
        Duration::from_secs(10),
        |e| matches!(e, FromHelper::Bridge { body, .. } if body.contains("\"op\":\"write\"")),
    )
    .unwrap_or_else(|| panic!("no write after the click: {:?}", run.said));
    assert_eq!(run.calls("\"op\":\"write\""), writes + 1);

    // ...and the second participant sees it through the API.
    let end = Instant::now() + Duration::from_secs(10);
    let seen = loop {
        run.idle(Duration::from_millis(300));
        let room = instance
            .guest_room(&guest, json!({"op":"read","frame":frame}))
            .expect("guest read");
        if answers(&room) != json!([]) {
            break answers(&room);
        }
        assert!(Instant::now() < end, "the guest never saw the answer");
    };
    assert_eq!(seen, json!([0]));
    run.idle(Duration::from_secs(1));
    if let Some(dir) = shots() {
        run.save(&dir.join("orbita-answered.ppm"));
    }

    // The picture through the stage: rounded corners and native controls
    // over it, at scale 1, then resized at scale 2.
    stage(&run, 1.0, "orbita-stage-1x");
    run.send(ToHelper::Resize {
        width: 1920,
        height: 1080,
        scale: 2.0,
    });
    let end = Instant::now() + Duration::from_secs(10);
    while (run.picture.width, run.picture.height) != (1920, 1080) {
        assert!(Instant::now() < end, "no picture at the new size");
        run.idle(Duration::from_millis(100));
    }
    run.idle(Duration::from_millis(500));
    stage(&run, 2.0, "orbita-stage-2x");

    // The account session never reached the engine: nothing in its profile
    // holds the owner's cookie value. Nor did the page's own data: no file
    // names the instance, since its history and caches stay in memory.
    let cookie = instance.owner.cookie.to_str().unwrap().to_owned();
    let value = cookie.split_once('=').unwrap().1.as_bytes().to_vec();
    assert!(!value.is_empty());
    assert!(run.engine.close(Duration::from_secs(10)).is_some());
    let (mut leaked, mut named) = (Vec::new(), Vec::new());
    let mut stack = vec![run.dir.join("profile")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let bytes = std::fs::read(&path).unwrap_or_default();
            let holds = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
            if holds(&value) {
                leaked.push(path.clone());
            }
            if holds(b"chat.test") {
                named.push(path);
            }
        }
    }
    assert!(leaked.is_empty(), "session found in {leaked:?}");
    assert!(named.is_empty(), "the instance named in {named:?}");
}

/// The same frame under a host page at another origin: the instance's
/// `frame-ancestors` keeps it out, and the activity never connects.
#[test]
#[ignore = "needs the engine pack, STELLARR_API_BIN and sqlite3"]
fn another_origin_cannot_frame_the_activity() {
    let instance = Instance::start();
    let install = instance.install(&orbita(), "orbita");
    let launch = instance.launch(&install);
    // Both names reach the same front here, so the engine's local network
    // checks would refuse the frame before its headers are read; counting the
    // front as public leaves the decision to the instance's own headers.
    let mut switches = instance.switches();
    switches.push(format!(
        "ip-address-space-overrides={}:{}=public",
        instance.front.ip, instance.front.port
    ));
    let mut run = Run::start("other", Sandbox::Off, &switches).unwrap();
    let (host, relayed) = (&instance, launch.clone());
    run.relay = Some(Box::new(move |body| host.relay(&relayed, body)));
    run.send(open("https://other.test", &launch));
    let refused = run.wait(
        Duration::from_secs(30),
        |e| matches!(e, FromHelper::Console { text, .. } if text.contains("frame-ancestors")),
    );
    run.idle(Duration::from_secs(5));
    eprintln!("other origin: {refused:?}");
    assert!(refused.is_some(), "{:?}", run.said);
    assert!(run.said.iter().any(|e| matches!(e,
        FromHelper::Loaded { url, main: true, status: 200 } if url.starts_with("https://other.test/_stellarr/host/"))));
    assert_eq!(run.calls("\"op\":\"open\""), 0);
    if let Some(dir) = shots() {
        run.save(&dir.join("other-origin.ppm"));
    }
}
