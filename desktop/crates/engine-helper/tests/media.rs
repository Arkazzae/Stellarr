//! The two devices an activity may use and the places it has for cameras, with
//! a page that uses the SDK's own client: the person's yes and no, the
//! microphone's level, a Stop from either side, a question withdrawn after a
//! minute, a device that went, the call's camera going off, and the places as
//! the page scrolls, scales and fills the screen. The test speaks for the app;
//! the page (`tests/media`) logs each finding to the console as
//! `media <what> <json>`. Needs the engine pack and `STELLARR_API_BIN`.
#![cfg(any(target_os = "linux", windows))]

mod support;

use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use stellarr_engine::{FromHelper, Open, ToHelper};
use support::instance::{Instance, Launch, ORIGIN, sdk};
use support::{APP_SANDBOX, Run};

/// A place for a camera: whose, and left, top, width and height, in the page's
/// own box of 800 by 600.
type Place<'a> = (&'a str, [f64; 4]);

const SOON: Duration = Duration::from_secs(10);

/// The page's buttons.
const LEVEL: i32 = 70;
const CAMERA: i32 = 190;
const STOP: i32 = 310;
const HURRY: i32 = 430;
const RAW: i32 = 550;
const TILES: i32 = 670;
/// And those in its second row.
const SCROLL: i32 = 70;
const EDGE: i32 = 190;
const FULL: i32 = 310;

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
    /// The places for cameras it last told of, and what it was allowed when
    /// it opened.
    laid: Rc<RefCell<Option<Value>>>,
    opened: Rc<RefCell<Vec<Value>>>,
    /// How much of `asked` was looked at.
    read: usize,
    /// How many findings of a kind were looked at.
    seen: std::collections::HashMap<String, usize>,
}

fn launched(instance: &Instance) -> Launch {
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/media");
    instance.launch(&instance.install_with(&package, "media", &sdk()))
}

impl<'a> Page<'a> {
    fn start(name: &str, instance: &'a Instance, launch: &'a Launch) -> Self {
        // Devices that are there, so that only a refusal keeps them out.
        let mut switches = instance.switches();
        switches.push("use-fake-device-for-media-stream".into());
        let mut page = Page {
            run: Run::start(name, APP_SANDBOX, &switches).unwrap(),
            asked: Rc::default(),
            laid: Rc::default(),
            opened: Rc::default(),
            read: 0,
            seen: Default::default(),
        };
        let (devices, places, sessions) =
            (page.asked.clone(), page.laid.clone(), page.opened.clone());
        page.run.relay = Some(Box::new(move |body| {
            let message: Value = serde_json::from_str(body).unwrap_or_default();
            if message["kind"] == "device" {
                devices.borrow_mut().push(message);
                return (true, "{}".into());
            }
            if message["kind"] == "tiles" {
                places.replace(Some(message));
                return (true, "{}".into());
            }
            let (ok, answer) = instance.relay(launch, body);
            if message["input"]["op"] == "open" {
                let answer: Value = serde_json::from_str(&answer).unwrap_or_default();
                sessions.borrow_mut().push(answer["permissions"].clone());
            }
            (ok, answer)
        }));
        page.resize(1.0);
        page.run.send(ToHelper::Open(Open {
            origin: ORIGIN.into(),
            src: launch.src.clone(),
            title: "Media".into(),
            permissions: launch.permissions.clone(),
            locale: "pl".into(),
            volume: 1.0,
            ..Default::default()
        }));
        page
    }
    /// The page's box stays 800 by 600, painted at this scale.
    fn resize(&self, scale: f32) {
        self.run.send(ToHelper::Resize {
            width: (800.0 * scale) as u32,
            height: (600.0 * scale) as u32,
            scale,
        })
    }
    /// The places the app was last told of become these.
    fn lies(&mut self, tiles: &[Place]) {
        let same = |(told, (user, place)): (&Value, &Place)| {
            let near = |(i, at): (usize, &f64)| {
                let told = told["box"][i].as_f64();
                told.is_some_and(|told| (told - at).abs() < 0.7)
            };
            told["user"] == *user && place.iter().enumerate().all(near)
        };
        let there = |laid: &Value| {
            assert_eq!(laid["view"], json!([800, 600]));
            let told = laid["tiles"].as_array().unwrap();
            told.len() == tiles.len() && told.iter().zip(tiles).all(same)
        };
        let end = Instant::now() + SOON;
        while !self.laid.borrow().as_ref().is_some_and(there) {
            let (laid, said) = (self.laid.borrow(), &self.run.said);
            assert!(Instant::now() < end, "{tiles:?}, not {laid:?}\n{said:?}");
            drop(laid);
            self.run.idle(Duration::from_millis(20));
        }
    }
    /// Waits until the page is up and drawn: it says so before its first
    /// picture, and a press on a page nobody sees yet is lost.
    fn ready(&mut self) -> Value {
        let ready = self.next("ready");
        let end = Instant::now() + SOON;
        while self.run.find([0x20, 0x20, 0x3a]).is_none() {
            assert!(Instant::now() < end, "no picture\n{:?}", self.run.said);
            self.run.idle(Duration::from_millis(20));
        }
        ready
    }
    fn press(&self, button: i32) {
        self.run.click(button, 40)
    }
    fn press_second(&self, button: i32) {
        self.run.click(button, 100)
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
    let launch = launched(&instance);
    let mut page = Page::start("media", &instance, &launch);
    let names = json!(["media.cameraTile", "media.microphoneLevel"]);
    assert_eq!(page.ready(), json!(["cameraTile", "microphoneLevel"]));
    assert_eq!(*page.opened.borrow(), [names]);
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

/// The app draws the cameras, so it has to know where the web's host would
/// have put them.
#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn a_pages_camera_places_follow_its_layout() {
    let instance = Instance::start();
    let launch = launched(&instance);
    let mut page = Page::start("tiles", &instance, &launch);
    page.ready();
    page.run.send(ToHelper::Focus(true));
    page.run.idle(Duration::from_millis(200));
    assert_eq!(*page.laid.borrow(), None, "nothing to tell of");
    page.press(TILES);
    assert_eq!(page.next("tiles"), 3);
    let (ola, me) = ([60.0, 140.0, 160.0, 120.0], [60.0, 280.0, 160.0, 120.0]);
    page.lies(&[("ola", ola), ("me", me)]);
    // They move with the page's own scrolling, over its edge too, as the
    // web's host knows nothing of what is around a place.
    page.press_second(SCROLL);
    assert_eq!(page.next("scroll"), 50);
    let up = |[x, y, w, h]: [f64; 4]| [x, y - 50.0, w, h];
    page.lies(&[("ola", up(ola)), ("me", up(me))]);
    page.press_second(SCROLL);
    page.lies(&[("ola", ola), ("me", me)]);
    // Past the page's own box they are cut.
    page.press_second(EDGE);
    page.lies(&[
        ("ola", [0.0, 140.0, 100.0, 120.0]),
        ("me", [0.0, 280.0, 100.0, 120.0]),
    ]);
    page.press_second(EDGE);
    page.lies(&[("ola", ola), ("me", me)]);
    // A scaled display changes the picture, not where things are on the page.
    page.laid.replace(None);
    page.resize(1.5);
    page.run
        .wait(SOON, |e| matches!(e, FromHelper::Frame { width: 1200, .. }))
        .expect("a picture at the display's scale");
    page.run.idle(Duration::from_millis(300));
    if page.laid.borrow().is_some() {
        page.lies(&[("ola", ola), ("me", me)]);
    }
    page.resize(1.0);
    page.run
        .wait(SOON, |e| matches!(e, FromHelper::Frame { width: 800, .. }))
        .expect("a picture at one to one");
    // In the page's own full screen the host's pictures are behind it.
    page.press_second(FULL);
    assert_eq!(page.next("full"), true);
    page.lies(&[]);
    page.press_second(FULL);
    assert_eq!(page.next("full"), false);
    page.lies(&[("ola", ola), ("me", me)]);
    // Let go, there are none.
    page.press(TILES);
    assert_eq!(page.next("tiles"), 0);
    page.lies(&[]);
    page.run.engine.close(Duration::from_secs(10));
}
