//! The devices a page asks for, from its question to the end of what it got,
//! through the app's own session code with the stand-in helper. The level and
//! the pictures come from the test where a microphone and a call would give
//! them.
use super::super::access;
use super::super::window::Target as Bar;
use super::pump::{Msg, Shared};
use super::tests::*;
use super::*;
use std::path::PathBuf;
use stellarr_client::chat_ops::activities::View;
use stellarr_client::voice::Source;
use stellarr_engine::fake::Mode as Fake;

const BOARD: &str = "7e6d5c4b-3a29-4817-a6b5-c4d3e2f1a0b9";
const LEVEL: Device = Device::MicrophoneLevel;
const CAMERA: Device = Device::CameraTile;
const WAIT: Duration = Duration::from_secs(10);

/// A page whose package declares both devices.
fn asking(load: u32) -> Page {
    Page {
        permissions: Device::ALL.map(|d| String::from(d.permission())).to_vec(),
        ..page(load)
    }
}

/// The page of the latest start says this to the app.
fn says(c: &ChatScene, op: &str, device: &str, id: u32) {
    say(&shared(c), op, device, id)
}
fn say(page: &Shared, op: &str, device: &str, id: u32) {
    let body = format!(r#"{{"kind":"device","op":"{op}","device":"{device}","id":{id}}}"#);
    let text = format!("fake:bridge {body}");
    let _ = page.tx.send(Msg::Send(ToHelper::Commit { text }));
}

fn asks(c: &mut ChatScene, id: u32) {
    says(c, "ask", "microphoneLevel", id);
    until(c, "the question", |c| c.consent_open());
}

/// How often the page of a start was pushed a message with all of `parts`.
fn count(c: &ChatScene, start: usize, parts: &[&str]) -> usize {
    let lines = setup(c).watch.lines(start);
    let push = |l: &&String| l.starts_with("push {") && parts.iter().all(|p| l.contains(p));
    lines.iter().filter(push).count()
}

fn told(c: &mut ChatScene, start: usize, parts: &[&str]) {
    let watch = setup(c).watch.clone();
    until(c, &parts.join(" "), |_| pushed(&watch, start, parts));
}

fn answer(id: u32, yes: bool) -> [String; 2] {
    [format!(r#""id":{id}"#), format!(r#""allowed":{yes}"#)]
}

fn answered(c: &mut ChatScene, start: usize, id: u32, yes: bool) {
    let [id, yes] = answer(id, yes);
    told(c, start, &[&id, &yes]);
}

/// The meter the voice side writes for the activity.
fn meter(c: &mut ChatScene) -> Arc<Meter> {
    c.voice.as_mut().unwrap().activity_level(true).unwrap()
}

/// Asked, allowed with the card's button and opened, as question `id`.
fn allowed(c: &mut ChatScene, start: usize, id: u32) -> Arc<Meter> {
    asks(c, id);
    let card = c.activity_question_card().unwrap();
    click(c, card.yes.unwrap());
    answered(c, start, id, true);
    says(c, "open", "microphoneLevel", id);
    told(c, start, &[&format!(r#""id":{id}"#), r#""opened":true"#]);
    meter(c)
}

fn running(name: &str, call: bool) -> (ChatScene, PathBuf) {
    let dir = folder(name);
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, ..) = Handle::page_fixture("room-1", BOARD, "Tablica");
    if call {
        in_call(&mut c);
        deliver(
            &mut c,
            View::Playing(CALL.into(), handle.seated(), playing(asking(0))),
        );
    } else {
        c.voice = Some(stellarr_client::voice::fixture());
        own(&mut c, handle, asking(0));
    }
    loaded(&mut c);
    (c, dir)
}

#[test]
fn a_page_hears_the_level_the_person_lets_it_until_they_stop_it() {
    let (mut c, dir) = running("level", false);
    let area = content(&c);
    click(&mut c, Rect::new(area.x + 50, area.y + 50, 1, 1));
    assert!(session(&c).body.focused());
    // The question is over everything and has the keyboard, on its refusal.
    asks(&mut c, 1);
    assert_eq!(c.activity_layer(), access::Layer::Alone);
    assert!(!session(&c).body.focused() && !c.wants_raw_keys());
    let consent = session(&c).consent.as_ref().unwrap();
    assert_eq!(consent.asking.at, crate::controls::Stop::No);
    assert!(target(&c, Bar::Stop(LEVEL)).is_none());
    shot(&c, "consent-room");
    // A press on the card does nothing, nor reaches what is under it.
    let card = c.activity_question_card().unwrap().card;
    click(&mut c, Rect::new(card.x + 5, card.y + 5, 1, 1));
    assert!(c.consent_open() && !session(&c).body.focused());
    c.event(Event::Text("a".into()), 0);
    assert!(c.consent_open());
    c.event(Event::Key(Key::Enter), 0);
    answered(&mut c, 1, 1, false);
    assert!(!c.consent_open());
    // The page has the keyboard it had.
    assert!(session(&c).body.focused());
    assert!(!setup(&c).watch.lines(1).iter().any(|l| l.contains(" 97 ")));

    // Yes: its Stop is there at once, the level comes when it is open.
    asks(&mut c, 2);
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Text(" ".into()), 0);
    answered(&mut c, 1, 2, true);
    let stop = target(&c, Bar::Stop(LEVEL)).expect("its Stop");
    let settings = target(&c, Bar::Settings).unwrap();
    assert!(stop.x < settings.x);
    assert_eq!(count(&c, 1, &[r#""level""#]), 0);
    says(&c, "open", "microphoneLevel", 2);
    told(&mut c, 1, &[r#""id":2"#, r#""opened":true"#]);
    meter(&mut c).hear(0.25);
    told(&mut c, 1, &[r#""level":0.25"#]);
    shot(&c, "level-room");
    // A second question about it is refused without the person.
    says(&c, "ask", "microphoneLevel", 3);
    answered(&mut c, 1, 3, false);
    assert!(!c.consent_open());

    // Stopped, the page hears why and no level after it.
    click(&mut c, stop);
    told(
        &mut c,
        1,
        &[r#""stop""#, r#""microphoneLevel""#, r#""stopped""#],
    );
    assert!(target(&c, Bar::Stop(LEVEL)).is_none());
    let before = count(&c, 1, &[r#""level""#]);
    std::thread::sleep(Duration::from_millis(200));
    c.receive_activity(0);
    assert_eq!(count(&c, 1, &[r#""level""#]), before);
    // It has to ask again.
    says(&c, "open", "microphoneLevel", 2);
    told(&mut c, 1, &[r#""id":2"#, r#""ended":true"#]);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_question_goes_with_its_page_and_only_for_what_it_declares() {
    let (mut c, dir) = running("withdrawn", false);
    // The page withdraws it, as the SDK does after a minute.
    asks(&mut c, 1);
    says(&c, "close", "microphoneLevel", 1);
    until(&mut c, "the withdrawal", |c| !c.consent_open());
    assert_eq!(count(&c, 1, &[r#""allowed""#]), 0);
    // A room's update without the permission refuses it at once.
    let bare = Page {
        permissions: vec![],
        ..asking(0)
    };
    deliver(&mut c, View::Update("room-1".into(), playing(bare)));
    says(&c, "ask", "microphoneLevel", 2);
    answered(&mut c, 1, 2, false);
    assert!(session(&c).body.devices().is_empty());
    deliver(&mut c, View::Update("room-1".into(), playing(asking(0))));
    // A new load ends the question and the device of the last.
    asks(&mut c, 3);
    deliver(&mut c, View::Update("room-1".into(), playing(asking(1))));
    c.sync_body();
    assert!(!c.consent_open());
    until(&mut c, "the second start", |c| {
        setup(c).watch.starts.load(Ordering::SeqCst) == 2
    });
    loaded(&mut c);
    let heard = allowed(&mut c, 2, 1);
    deliver(&mut c, View::Update("room-1".into(), playing(asking(2))));
    c.sync_body();
    assert!(target(&c, Bar::Stop(LEVEL)).is_none());
    // The microphone closed with it, and the next one is another.
    until(&mut c, "the third start", |c| {
        setup(c).watch.starts.load(Ordering::SeqCst) == 3
    });
    loaded(&mut c);
    assert!(!Arc::ptr_eq(&heard, &meter(&mut c)));
    // Leaving takes the question along.
    asks(&mut c, 1);
    c.leave_activity();
    c.sync_body();
    assert!(!c.consent_open());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_microphone_that_goes_ends_the_level() {
    let (mut c, dir) = running("lost", false);
    let heard = allowed(&mut c, 1, 1);
    heard.lose();
    told(&mut c, 1, &[r#""id":1"#, r#""ended":true"#]);
    assert!(target(&c, Bar::Stop(LEVEL)).is_none());
    // Asked again it opens afresh.
    let again = allowed(&mut c, 1, 2);
    assert!(!Arc::ptr_eq(&heard, &again));
    // Without a voice side there is no microphone to open.
    c.voice = None;
    c.sync_body();
    told(&mut c, 1, &[r#""id":2"#, r#""ended":true"#]);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_device_can_be_stopped_wherever_the_activity_shows() {
    let (mut c, dir) = running("stops", true);
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    let mut id = 0;
    let mut start = |c: &mut ChatScene| {
        id += 1;
        allowed(c, 1, id);
    };
    let stops = |c: &mut ChatScene, t: Bar| {
        let at = target(c, t).expect("a Stop");
        let before = count(c, 1, &[r#""stop""#]);
        click(c, at);
        until(c, "the stop", |c| count(c, 1, &[r#""stop""#]) > before);
        assert!(target(c, t).is_none());
    };
    // On the stage's own bar.
    start(&mut c);
    shot(&c, "level-stage");
    stops(&mut c, Bar::Stop(LEVEL));
    // In the settings, which list what it may ask for.
    let settings = target(&c, Bar::Settings).unwrap();
    click(&mut c, settings);
    assert!(target(&c, Bar::StopListed(LEVEL)).is_none());
    shot(&c, "level-settings-idle");
    asks(&mut c, 40);
    c.event(Event::Key(Key::Escape), 0);
    start(&mut c);
    if target(&c, Bar::StopListed(LEVEL)).is_none() {
        let settings = target(&c, Bar::Settings).unwrap();
        click(&mut c, settings);
    }
    shot(&c, "level-settings");
    stops(&mut c, Bar::StopListed(LEVEL));
    c.event(Event::Key(Key::Escape), 0);
    // In full screen: the question over it, then the Stop in its dock.
    shared(&c).note(Note::Fullscreen(true));
    c.receive_activity(0);
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    asks(&mut c, 41);
    shot(&c, "consent-full");
    c.event(Event::Key(Key::Escape), 0);
    answered(&mut c, 1, 41, false);
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    start(&mut c);
    // The dock comes up for the pointer at the bottom.
    c.event(Event::Move(640, 755), c.activity.clock);
    until(&mut c, "the dock", |c| session(c).dock);
    shot(&c, "level-dock");
    stops(&mut c, Bar::Stop(LEVEL));
    // Your mute in the call is a level of nothing, not its end.
    let heard = {
        start(&mut c);
        meter(&mut c)
    };
    heard.hear(0.5);
    told(&mut c, 1, &[r#""level":0.5"#]);
    c.voice.as_mut().unwrap().mute();
    let zeros = count(&c, 1, &[r#""level":0.0"#]);
    heard.hear(0.5);
    until(&mut c, "the mute", |c| {
        heard.hear(0.5);
        count(c, 1, &[r#""level":0.0"#]) > zeros
    });
    assert!(session(&c).body.measures());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_crashed_page_has_no_question_left() {
    let (mut c, dir) = running("gone", false);
    asks(&mut c, 1);
    let _ = shared(&c).tx.send(Msg::Send(ToHelper::Close));
    until(&mut c, "the failure", |c| {
        matches!(session(c).state(c.activity.clock), Some(Err(_)))
    });
    c.sync_body();
    assert!(!c.consent_open());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the voice side was last told the activity wants of the cameras.
fn wanted(c: &ChatScene) -> Cameras {
    c.voice.as_ref().unwrap().wanted_cameras().remove(0)
}

/// The page has these places for people's cameras: left, top, width and
/// height in the picture's own box.
fn places(c: &mut ChatScene, tiles: &[(&str, [i32; 4])]) {
    let area = content(c);
    let tile = |(user, box_): &(&str, [i32; 4])| format!(r#"{{"user":"{user}","box":{box_:?}}}"#);
    let tiles: Vec<String> = tiles.iter().map(tile).collect();
    let text = format!(
        r#"fake:bridge {{"kind":"tiles","tiles":[{}],"view":[{},{}]}}"#,
        tiles.join(","),
        area.width,
        area.height
    );
    let _ = shared(c).tx.send(Msg::Send(ToHelper::Commit { text }));
}

/// The page has a list open there: left, top, width and height.
fn lists(c: &ChatScene, [x, y, w, h]: [u32; 4]) {
    let text = format!("fake:list {x} {y} {w} {h}");
    let _ = shared(c).tx.send(Msg::Send(ToHelper::Commit { text }));
}

fn watching(c: &mut ChatScene, who: &[&str]) {
    until(c, "whose cameras it shows", |c| wanted(c).watching == who);
}

/// A camera's picture of one colour.
fn camera(color: Color) -> Arc<Picture> {
    crate::shell::fixture_picture(320, 240, |s| s.clear(color))
}

/// Whether a point of the page's box has about this colour: a picture's
/// comes back from its planes a step or two off.
fn shows(c: &ChatScene, (x, y): (i32, i32), color: Color) -> bool {
    let area = content(c);
    let got = pixel(&shot(c, "tiles"), 1280, (area.x + x, area.y + y));
    let want = [color.r, color.g, color.b];
    got.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 8)
}

const OLA: Color = rgb(40, 170, 90);
const ME: Color = rgb(200, 180, 60);
const LATER: Color = rgb(150, 60, 190);

/// Asked for with the card, as question `id`, up to the open device.
fn camera_allowed(c: &mut ChatScene, start: usize, id: u32) {
    says(c, "ask", "cameraTile", id);
    until(c, "the question", |c| c.consent_open());
    assert!(!wanted(c).sending);
    let card = c.activity_question_card().unwrap();
    click(c, card.yes.unwrap());
    answered(c, start, id, true);
    // Its Stop is there from the yes on; the camera opens when the page says.
    assert!(target(c, Bar::Stop(CAMERA)).is_some() && !wanted(c).sending);
    says(c, "open", "cameraTile", id);
    until(c, "the camera", |c| wanted(c).sending);
}

#[test]
fn a_page_shows_the_cameras_in_the_places_it_has_for_them() {
    let (mut c, dir) = running("tiles", true);
    let want = wanted(&c);
    assert!(want.lease.is_some() && want.watching.is_empty() && !want.sending);
    let page = [(10, 10), (60, 60), (260, 60)].map(|(x, y)| {
        let area = content(&c);
        pixel(&shot(&c, "tiles"), 1280, (area.x + x, area.y + y))
    });
    let page = page.map(|[r, g, b]| rgb(r, g, b));
    let (ola, me) = ([20, 20, 160, 120], [220, 20, 160, 120]);
    places(
        &mut c,
        &[("ola", ola), ("me", me), ("ola", [20, 160, 40, 30])],
    );
    // Each of the others once, and never yourself.
    watching(&mut c, &["ola"]);
    // A place without a picture shows the page.
    assert!(shows(&c, (60, 60), page[1]));
    assert!(session(&c).body.reading(content(&c)).is_empty());
    want.showcase.show("ola", camera(OLA));
    want.showcase.show("stranger", camera(LATER));
    until(&mut c, "a redraw", |c| shows(c, (60, 60), OLA));
    assert!(shows(&c, (40, 175), OLA), "in both of her places");
    assert!(shows(&c, (10, 10), page[0]) && shows(&c, (260, 60), page[2]));
    // The corners are the page's still.
    let area = content(&c);
    let s = shot(&c, "tiles");
    let corner = pixel(&s, 1280, (area.x + 20, area.y + 20));
    assert_ne!(corner, pixel(&s, 1280, (area.x + 60, area.y + 60)));
    let read = session(&c).body.reading(area);
    let first = Rect::new(area.x + 20, area.y + 20, 160, 120);
    assert_eq!(read.len(), 2);
    assert_eq!(read[0], (first, web!("activities.cameraImage").into()));
    // A list the page has open is over the cameras, for as long as it is.
    lists(&c, [40, 40, 60, 50]);
    until(&mut c, "the list", |c| shows(c, (60, 60), page[1]));
    assert!(shows(&c, (30, 60), OLA) && shows(&c, (60, 100), OLA));
    lists(&c, [0; 4]);
    until(&mut c, "the cameras again", |c| shows(c, (60, 60), OLA));

    // Yours, once you let it and once the call has a picture.
    says(&c, "ask", "cameraTile", 1);
    until(&mut c, "the question", |c| c.consent_open());
    shot(&c, "consent-camera");
    c.event(Event::Key(Key::Enter), 0);
    answered(&mut c, 1, 1, false);
    assert!(!wanted(&c).sending);
    camera_allowed(&mut c, 1, 2);
    assert_eq!(count(&c, 1, &[r#""opened""#]), 0);
    want.showcase.filmed(camera(ME));
    told(&mut c, 1, &[r#""id":2"#, r#""opened":true"#]);
    assert!(shows(&c, (260, 60), ME));
    shot(&c, "camera-stage");
    // The page scrolls: the pictures go along, cut at its edge.
    places(&mut c, &[("ola", [-100, 60, 160, 120]), ("me", me)]);
    let bare = page_at(&c, (100, 120));
    until(&mut c, "the scroll", |c| shows(c, (100, 120), bare));
    assert!(shows(&c, (30, 120), OLA));
    let outside = pixel(&shot(&c, "tiles"), 1280, (area.x - 4, area.y + 120));
    assert_ne!(outside, [OLA.r, OLA.g, OLA.b]);

    // Stopped with the button: closed, gone from the page and told why.
    let stop = target(&c, Bar::Stop(CAMERA)).unwrap();
    click(&mut c, stop);
    assert!(!wanted(&c).sending && want.showcase.own().is_none());
    told(&mut c, 1, &[r#""stop""#, r#""cameraTile""#, r#""stopped""#]);
    assert!(target(&c, Bar::Stop(CAMERA)).is_none());
    assert!(!shows(&c, (260, 60), ME) && shows(&c, (30, 120), OLA));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the page itself paints at a point, without any camera.
fn page_at(c: &ChatScene, (x, y): (i32, i32)) -> Color {
    let shared = shared(c);
    let p = shared.picture.lock().unwrap();
    let i = 4 * (y as usize * p.width as usize + x as usize);
    rgb(p.rgba[i], p.rgba[i + 1], p.rgba[i + 2])
}

#[test]
fn a_camera_ends_with_the_calls_own_and_with_what_showed_it() {
    let (mut c, dir) = running("cameras", true);
    let showcase = wanted(&c).showcase;
    // It did not open.
    camera_allowed(&mut c, 1, 1);
    showcase.failed();
    told(&mut c, 1, &[r#""id":1"#, r#""ended":true"#]);
    until(&mut c, "the end", |c| !wanted(c).sending);
    assert!(target(&c, Bar::Stop(CAMERA)).is_none());
    // The call's camera goes on, which changes nothing here, then off.
    camera_allowed(&mut c, 1, 2);
    showcase.filmed(camera(ME));
    told(&mut c, 1, &[r#""id":2"#, r#""opened":true"#]);
    let voice = |c: &mut ChatScene, on: bool| {
        let v = c.voice.as_mut().unwrap();
        match on {
            true => v.capture(Some(Source::Camera)),
            false => v.stop(Source::Camera),
        }
        c.sync_body();
    };
    voice(&mut c, true);
    assert!(wanted(&c).sending && showcase.own().is_some());
    voice(&mut c, false);
    assert!(!wanted(&c).sending && showcase.own().is_none());
    told(
        &mut c,
        1,
        &[r#""stop""#, r#""cameraTile""#, r#""camera-off""#],
    );
    assert_eq!(count(&c, 1, &[r#""stopped""#]), 0);
    // Out of sight it follows whose cameras the page has.
    places(&mut c, &[("ola", [20, 20, 160, 120])]);
    watching(&mut c, &["ola"]);
    c.one_mut().unwrap().body.shown(false);
    places(
        &mut c,
        &[("ada", [20, 20, 160, 120]), ("ola", [0, 0, 9, 9])],
    );
    watching(&mut c, &["ada", "ola"]);
    // A new load has no place and no camera of the last.
    camera_allowed(&mut c, 1, 3);
    deliver(&mut c, View::Update("room-1".into(), playing(asking(1))));
    c.sync_body();
    let want = wanted(&c);
    assert!(want.watching.is_empty() && !want.sending);
    // Without the permission it has none, and with the activity they go.
    let bare = Page {
        permissions: vec![],
        ..asking(1)
    };
    deliver(&mut c, View::Update("room-1".into(), playing(bare)));
    c.sync_body();
    assert!(c.voice.as_ref().unwrap().wanted_cameras().is_empty());
    deliver(&mut c, View::Update("room-1".into(), playing(asking(1))));
    c.sync_body();
    wanted(&c);
    c.leave_activity();
    c.sync_body();
    assert!(c.voice.as_ref().unwrap().wanted_cameras().is_empty());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_activities_have_the_devices_each_for_itself() {
    let (mut c, dir) = running("both", true);
    let (mine, ..) = Handle::page_fixture("room-2", BOARD, "Zeszyt");
    let mine = View::Playing(PERSONAL.into(), mine, playing(asking(0)));
    deliver(&mut c, mine);
    c.sync_body();
    until(&mut c, "your own page", |c| {
        let s = c.activity.sessions.on(Side::Own).unwrap();
        s.state(c.activity.clock).is_none()
    });
    let pages = setup(&c).watch.runs.lock().unwrap().clone();
    let [call, own] = &pages[..] else {
        panic!("two pages")
    };
    let yes = |c: &mut ChatScene, start| {
        until(c, "the question", |c| c.consent_open());
        let card = c.activity_question_card().unwrap();
        click(c, card.yes.unwrap());
        answered(c, start, 1, true);
    };
    // One question at a time; the second is asked once the first is
    // answered.
    say(call, "ask", "cameraTile", 1);
    until(&mut c, "the question", |c| c.consent_open());
    say(own, "ask", "cameraTile", 1);
    yes(&mut c, 1);
    assert_eq!(count(&c, 2, &[r#""allowed""#]), 0);
    yes(&mut c, 2);
    let cameras = |c: &ChatScene| c.voice.as_ref().unwrap().wanted_cameras();
    for page in [call, own] {
        say(page, "open", "cameraTile", 1);
    }
    until(&mut c, "both cameras", |c| {
        cameras(c).len() == 2 && cameras(c).iter().all(|w| w.sending)
    });
    for wanted in cameras(&c) {
        wanted.showcase.filmed(camera(ME));
    }
    for start in [1, 2] {
        told(&mut c, start, &[r#""id":1"#, r#""opened":true"#]);
    }
    // The level goes only where the person let it.
    say(own, "ask", "microphoneLevel", 2);
    until(&mut c, "the question", |c| c.consent_open());
    let card = c.activity_question_card().unwrap();
    click(&mut c, card.yes.unwrap());
    answered(&mut c, 2, 2, true);
    say(own, "open", "microphoneLevel", 2);
    told(&mut c, 2, &[r#""id":2"#, r#""opened":true"#]);
    let (heard, watch) = (meter(&mut c), setup(&c).watch.clone());
    until(&mut c, "the level", |_| {
        heard.hear(0.25);
        pushed(&watch, 2, &[r#""level":0.25"#])
    });
    assert_eq!(count(&c, 1, &[r#""level":"#]), 0);
    // Your own leaves with its devices, and the call's keeps its camera.
    c.fire_on(Side::Own, Bar::Leave);
    c.sync_body();
    let [left] = &cameras(&c)[..] else {
        panic!("one activity's cameras")
    };
    assert!(left.lease.is_some() && left.sending && left.showcase.own().is_some());
    assert_eq!(count(&c, 1, &[r#""ended""#]), 0);
    assert!(!session(&c).body.measures());
    // With the last of them nobody has a camera any more.
    c.fire_on(Side::Call, Bar::Leave);
    c.sync_body();
    assert!(cameras(&c).is_empty());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_yes_to_one_activity_gives_the_other_no_camera() {
    let (mut c, dir) = running("neighbour", true);
    camera_allowed(&mut c, 1, 1);
    // Your own has not said it wants the camera, then it only may ask.
    let bare = Page {
        permissions: vec![],
        ..asking(0)
    };
    let (mine, ..) = Handle::page_fixture("room-2", BOARD, "Zeszyt");
    deliver(&mut c, View::Playing(PERSONAL.into(), mine, playing(bare)));
    c.sync_body();
    until(&mut c, "your own page", |c| {
        let s = c.activity.sessions.on(Side::Own).unwrap();
        s.state(c.activity.clock).is_none()
    });
    let cameras = |c: &ChatScene| c.voice.as_ref().unwrap().wanted_cameras();
    let own = setup(&c).watch.runs.lock().unwrap()[1].clone();
    // The place it has for you stays the page's.
    places(&mut c, &[("me", [40, 40, 160, 120])]);
    let page = page_at(&c, (100, 100));
    cameras(&c)[0].showcase.filmed(camera(ME));
    told(&mut c, 1, &[r#""id":1"#, r#""opened":true"#]);
    assert_eq!(cameras(&c).len(), 1);
    assert!(shows(&c, (100, 100), page) && !shows(&c, (100, 100), ME));
    say(&own, "ask", "cameraTile", 5);
    answered(&mut c, 2, 5, false);
    assert!(!c.consent_open());
    say(&own, "open", "cameraTile", 5);
    told(&mut c, 2, &[r#""id":5"#, r#""ended":true"#]);
    deliver(&mut c, View::Update("room-2".into(), playing(asking(0))));
    c.sync_body();
    let [call, yours] = &cameras(&c)[..] else {
        panic!("two activities")
    };
    assert!(call.sending && !yours.sending);
    assert!(call.showcase.own().is_some() && yours.showcase.own().is_none());
    assert!(!shows(&c, (100, 100), ME));
    say(&own, "open", "cameraTile", 6);
    told(&mut c, 2, &[r#""id":6"#, r#""ended":true"#]);
    assert_eq!(count(&c, 2, &[r#""opened":true"#]), 0);
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}
