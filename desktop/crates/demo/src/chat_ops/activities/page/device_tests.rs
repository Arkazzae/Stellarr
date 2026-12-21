//! The devices a page asks for, from its question to the end of what it got,
//! through the app's own session code with the stand-in helper. The level is
//! written by the test where a microphone would write it.
use super::super::access;
use super::super::question::Choice;
use super::super::window::Target as Bar;
use super::pump::Msg;
use super::tests::*;
use super::*;
use std::path::PathBuf;
use stellarr_client::chat_ops::activities::View;
use stellarr_engine::fake::Mode as Fake;

const BOARD: &str = "7e6d5c4b-3a29-4817-a6b5-c4d3e2f1a0b9";
const LEVEL: Device = Device::MicrophoneLevel;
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
    let body = format!(r#"{{"kind":"device","op":"{op}","device":"{device}","id":{id}}}"#);
    let text = format!("fake:bridge {body}");
    let _ = shared(c).tx.send(Msg::Send(ToHelper::Commit { text }));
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
    let card = c.consent_card().unwrap();
    click(c, card.confirm);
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
            View::Playing(CALL.into(), handle, playing(asking(0))),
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
    assert_eq!(consent.answer.focus, Choice::Cancel);
    assert!(target(&c, Bar::Stop(LEVEL)).is_none());
    shot(&c, "consent-room");
    // A press beside the card does nothing, nor reaches what is under it.
    click(&mut c, Rect::new(area.x + 5, area.y + 5, 1, 1));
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
    let v = c.voice.as_mut().unwrap();
    if v.muted {
        v.mute();
    }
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
