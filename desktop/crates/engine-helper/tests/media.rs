//! The two devices an activity may use, with a page that uses the SDK's own
//! client: the person's yes and no, the microphone's level, a Stop from
//! either side, a question withdrawn after a minute, a device that went and
//! the call's camera going off. The test speaks for the app; the page
//! (`tests/media`) logs each finding to the console as
//! `media <what> <json>`. Needs the engine pack and `STELLARR_API_BIN`.
#![cfg(any(target_os = "linux", windows))]

mod support;

use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use stellarr_engine::{FromHelper, Open, ToHelper};
use support::instance::{Instance, ORIGIN, sdk};
use support::{APP_SANDBOX, Run};

const SOON: Duration = Duration::from_secs(10);

/// The page's buttons.
const LEVEL: i32 = 70;
const CAMERA: i32 = 190;
const STOP: i32 = 310;
const HURRY: i32 = 430;
const RAW: i32 = 550;

fn findings(run: &Run, what: &str) -> Vec<Value> {
    let said = |e: &FromHelper| match e {
        FromHelper::Console { text, .. } => {
            let (w, value) = text.strip_prefix("media ")?.split_once(' ')?;
            (w == what).then(|| serde_json::from_str(value).unwrap_or_default())
        }
        _ => None,
    };
    run.said.iter().filter_map(said).collect()
}

/// The page under test with what it asked the app for.
struct Page<'a> {
    run: Run<'a>,
    asked: Rc<RefCell<Vec<Value>>>,
    /// How much of `asked` was looked at.
    read: usize,
    /// How many findings of a kind were looked at.
    seen: std::collections::HashMap<String, usize>,
}

impl Page<'_> {
    fn press(&self, button: i32) {
        self.run.click(button, 40)
    }
    /// The page's next finding of a kind.
    fn next(&mut self, what: &str) -> Value {
        let end = Instant::now() + SOON;
        loop {
            let seen = self.seen.entry(what.into()).or_default();
            if let Some(value) = findings(&self.run, what).into_iter().nth(*seen) {
                *seen += 1;
                return value;
            }
            assert!(
                Instant::now() < end,
                "no {what}: {:?}\n{}",
                self.run.said,
                self.run.helper_log()
            );
            self.run.idle(Duration::from_millis(20));
        }
    }
    /// The host page's next word about a device: what it wants, of which
    /// device, and its question's number.
    fn word(&mut self) -> (String, String, u64) {
        let end = Instant::now() + SOON;
        loop {
            if let Some(m) = self.asked.borrow().get(self.read) {
                self.read += 1;
                let text = |key: &str| m[key].as_str().unwrap_or_default().to_owned();
                return (text("op"), text("device"), m["id"].as_u64().unwrap());
            }
            assert!(Instant::now() < end, "the page asked nothing");
            self.run.idle(Duration::from_millis(20));
        }
    }
    fn quiet(&mut self) {
        self.run.idle(Duration::from_millis(300));
        let asked = self.asked.borrow();
        assert_eq!(asked[self.read..], [] as [Value; 0]);
    }
    fn push(&self, body: Value) {
        self.run.send(ToHelper::Push {
            body: body.to_string(),
        })
    }
    /// Asked with a press and answered; the question's number.
    fn asks(&mut self, button: i32, device: &str) -> u64 {
        self.press(button);
        let (op, of, id) = self.word();
        assert_eq!((op.as_str(), of.as_str()), ("ask", device));
        id
    }
    /// Asked, allowed and opened.
    fn opens(&mut self, button: i32, device: &str) -> u64 {
        let id = self.asks(button, device);
        self.push(json!({"device":{"id":id,"allowed":true}}));
        assert_eq!(self.word(), ("open".into(), device.into(), id));
        self.push(json!({"device":{"id":id,"opened":true}}));
        assert_eq!(self.next("open"), device);
        id
    }
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn a_page_gets_only_what_the_person_allows() {
    let instance = Instance::start();
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media");
    let install = instance.install_with(&package, "media", &sdk());
    let launch = instance.launch(&install);
    // Devices that are there, so that only a refusal keeps them out.
    let mut switches = instance.switches();
    switches.push("use-fake-device-for-media-stream".into());
    let mut run = Run::start("media", APP_SANDBOX, &switches).unwrap();
    let asked: Rc<RefCell<Vec<Value>>> = Rc::default();
    let opened: Rc<RefCell<Vec<Value>>> = Rc::default();
    let (host, relayed) = (&instance, launch.clone());
    let (devices, sessions) = (asked.clone(), opened.clone());
    run.relay = Some(Box::new(move |body| {
        let message: Value = serde_json::from_str(body).unwrap_or_default();
        if message["kind"] == "device" {
            devices.borrow_mut().push(message);
            return (true, "{}".into());
        }
        let (ok, answer) = host.relay(&relayed, body);
        if message["input"]["op"] == "open" {
            let answer: Value = serde_json::from_str(&answer).unwrap_or_default();
            sessions.borrow_mut().push(answer["permissions"].clone());
        }
        (ok, answer)
    }));
    run.send(ToHelper::Resize {
        width: 800,
        height: 600,
        scale: 1.0,
    });
    run.send(ToHelper::Open(Open {
        origin: ORIGIN.into(),
        src: launch.src.clone(),
        title: "Media".into(),
        permissions: launch.permissions.clone(),
        locale: "pl".into(),
        volume: 1.0,
        ..Default::default()
    }));
    let mut page = Page {
        run,
        asked,
        read: 0,
        seen: Default::default(),
    };
    let names = json!(["media.cameraTile", "media.microphoneLevel"]);
    assert_eq!(page.next("ready"), json!(["cameraTile", "microphoneLevel"]));
    assert_eq!(*opened.borrow(), [names]);
    page.run.send(ToHelper::Focus(true));

    // No: the page hears that and nothing opens.
    let id = page.asks(LEVEL, "microphoneLevel");
    page.push(json!({"device":{"id":id,"allowed":false}}));
    let refused = |why: &str| json!(["microphoneLevel", why]);
    assert_eq!(page.next("refused"), refused("Permission denied."));
    // While one question waits another is refused without the person, and an
    // answer to a question that is none of theirs changes nothing.
    let id = page.asks(LEVEL, "microphoneLevel");
    page.press(CAMERA);
    let other = json!(["cameraTile", "Another device request is pending."]);
    assert_eq!(page.next("refused"), other);
    page.push(json!({"device":{"id":id + 7,"allowed":true}}));
    page.quiet();
    // Yes, but the device does not open.
    page.push(json!({"device":{"id":id,"allowed":true}}));
    assert_eq!(
        page.word(),
        ("open".into(), "microphoneLevel".into(), id),
        "the page opens what was allowed"
    );
    page.push(json!({"device":{"id":id,"ended":true}}));
    assert_eq!(page.next("refused"), refused("Device unavailable."));
    assert_eq!(page.word().0, "close");

    // The level comes through as it is, and only while it is open.
    page.push(json!({"level":0.75}));
    page.opens(LEVEL, "microphoneLevel");
    for level in [0.0, 0.25, 1.0] {
        page.push(json!({ "level": level }));
        assert_eq!(page.next("level").as_f64(), Some(level));
    }
    // The device itself stays refused, here to a frame with no origin of
    // its own, and its name unknown.
    page.press(RAW);
    assert_eq!(page.next("raw"), "audio SecurityError");
    assert_eq!(page.next("raw"), "video SecurityError");
    assert_eq!(page.next("names"), json!([]));
    // The person's Stop in the app.
    let ended = |why: &str| json!(["microphoneLevel", why]);
    page.push(json!({"stop":{"device":"microphoneLevel","reason":"stopped"}}));
    assert_eq!(page.next("ended"), ended("stopped"));
    assert_eq!(page.word().0, "close");
    page.push(json!({"level":0.5}));
    page.run.idle(Duration::from_millis(200));
    assert_eq!(findings(&page.run, "level").len(), 3);
    // The page's own.
    let id = page.opens(LEVEL, "microphoneLevel");
    page.press(STOP);
    assert_eq!(page.next("ended"), ended("stopped"));
    assert_eq!(page.word(), ("close".into(), "microphoneLevel".into(), id));
    // The microphone went.
    let id = page.opens(LEVEL, "microphoneLevel");
    page.push(json!({"device":{"id":id,"ended":true}}));
    assert_eq!(page.next("ended"), ended("unavailable"));
    assert_eq!(page.word().0, "close");

    // A question no one answers is withdrawn in time; the late yes to it
    // opens nothing.
    page.press(HURRY);
    assert_eq!(page.next("hurry"), true);
    let id = page.asks(LEVEL, "microphoneLevel");
    assert_eq!(page.next("refused"), refused("Device request timed out."));
    assert_eq!(page.word(), ("close".into(), "microphoneLevel".into(), id));
    page.push(json!({"device":{"id":id,"allowed":true}}));
    page.quiet();
    page.press(HURRY);
    assert_eq!(page.next("hurry"), false);

    // The call's camera going off takes the activity's, asked or open.
    let off = json!({"stop":{"device":"cameraTile","reason":"camera-off"}});
    page.asks(CAMERA, "cameraTile");
    page.push(off.clone());
    let denied = json!(["cameraTile", "Permission denied."]);
    assert_eq!(page.next("refused"), denied);
    assert_eq!(page.word().0, "close");
    page.opens(CAMERA, "cameraTile");
    page.push(off);
    assert_eq!(page.next("ended"), json!(["cameraTile", "camera-off"]));
    assert_eq!(page.word().0, "close");
    page.quiet();
    page.run.engine.close(Duration::from_secs(10));
}
