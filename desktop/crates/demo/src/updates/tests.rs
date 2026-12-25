use super::ask::Loss;
use super::*;
use crate::accessibility::Snapshot;
use language::Locale;

pub(crate) fn offer() -> Offer {
    Offer {
        version: Version(0, 3, 0),
        date: "2027-01-20".into(),
        size: 170_000_000,
    }
}
pub(crate) fn loading() -> Step {
    Step::Loading {
        offer: offer(),
        have: 42_000_000,
        held: false,
    }
}
pub(crate) fn status(step: Step) -> Status {
    Status {
        own: Version(0, 2, 0),
        automatic: true,
        looked: None,
        kind: Some(Kind::Installer),
        step,
        taken_back: None,
    }
}
fn managed(step: Step) -> Status {
    Status {
        kind: Some(Kind::Deb),
        ..status(step)
    }
}
fn scene(w: u32) -> ChatScene {
    language::sign_in(Locale::En);
    let h = if w < 768 { 720 } else { 800 };
    let mut c = ChatScene::writing(w, h, "Klub".into(), "Ada".into(), vec!["ogólny".into()]);
    c.composer_permissions(vec!["sendMessages".into()]);
    c
}
/// The version the pane shows holds for the whole run: every test says the
/// same one.
fn described() {
    let log = "/home/ada/.local/state/stellarr/stellarr.log";
    describe_app("9.8.7", Some(log.into()));
}
fn told(c: &mut ChatScene, status: Status) {
    c.update_status(Some(&status))
}
fn place(c: &ChatScene, control: Control) -> Option<Rect> {
    let list = c.controls();
    let found = list.into_iter().find(|(there, _)| *there == control);
    found.map(|(_, r)| r)
}
fn press(c: &mut ChatScene, control: Control) {
    let r = place(c, control).expect("the control");
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    for event in [Event::Move(x, y), Event::Down, Event::Up] {
        c.event(event, 0);
    }
}
fn row(status: Status, asked: bool) -> Option<(String, String)> {
    words::row(&status, asked.then_some(Version(0, 3, 0)))
}
/// What a reader finds with the scene as it is.
fn names(c: &ChatScene) -> Vec<String> {
    let tree = Snapshot::new(1., None, Some(c));
    let said = tree
        .items
        .iter()
        .flat_map(|i| [i.node.label(), i.node.value()]);
    said.flatten().map(str::to_owned).collect()
}

#[test]
fn a_ready_version_has_a_row_over_your_activity_and_the_rail_gives_it_room() {
    let mut c = scene(1280);
    let rail = c.geometry.rail;
    for step in [Step::Idle, Step::Looking, Step::Newest, loading()] {
        told(&mut c, status(step));
        assert_eq!(place(&c, Control::RailUpdate), None);
    }
    assert_eq!(c.geometry.rail, rail);
    let _rx = c.run_own_activity("Orbita");
    told(&mut c, status(Step::Ready(offer())));
    assert_eq!(c.geometry.rail.height, rail.height - 59 - 47);
    let row = place(&c, Control::RailUpdate).unwrap();
    let cross = place(&c, Control::RailUpdateClose).unwrap();
    let activity = place(&c, Control::RailActivity).unwrap();
    let list_end = c.geometry.rail.y + c.geometry.rail.height as i32;
    assert!(row.y > list_end && row.y + row.height as i32 <= activity.y);
    assert!(cross.x >= row.x + row.width as i32 && row.intersection(cross).is_none());
    // A reader finds it in that order, and hears both lines.
    let order = crate::accessibility::reading_order(&c);
    let foot = [
        Control::RailUpdate,
        Control::RailUpdateClose,
        Control::RailActivity,
    ];
    assert!(order.windows(3).any(|w| w == foot));
    let names = names(&c);
    for name in ["Restart, Version 0.3.0 is ready", "Not now"] {
        assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
    }
    // It goes with the version.
    told(&mut c, status(Step::Newest));
    assert_eq!(c.geometry.rail.height, rail.height - 47);
    language::sign_in(Locale::Pl);
}

#[test]
fn a_restart_that_cuts_nothing_off_comes_at_once() {
    let mut c = scene(1280);
    told(&mut c, status(Step::Ready(offer())));
    // Words in a field come back after it.
    c.event(Event::Text("Do zobaczenia".into()), 0);
    c.take_action();
    press(&mut c, Control::RailUpdate);
    assert!(!c.restart_asked());
    assert_eq!(c.take_update_press(), Some(UpdatePress::Restart));
    language::sign_in(Locale::Pl);
}

#[test]
fn a_restart_that_cuts_something_off_asks_first() {
    let mut c = scene(1280);
    told(&mut c, status(Step::Ready(offer())));
    let _rx = c.run_own_activity("Orbita");
    c.voice = Some(stellarr_client::voice::fixture());
    c.voice.as_mut().unwrap().current = Some(0);
    assert_eq!(c.update_losses(), [Loss::Call, Loss::Activity]);
    assert!(c.restart_cuts());
    press(&mut c, Control::RailUpdate);
    assert_eq!(c.take_update_press(), None);
    assert!(c.restart_asked());
    // The question is all there is for a reader, and says what goes.
    let tree = Snapshot::new(1., None, Some(&c));
    let card = &tree.items[0].node;
    assert_eq!(card.label(), Some("Restart Stellarr?"));
    let said = "Your call will end. Your activity will close.";
    assert_eq!(card.description(), Some(said));
    // A stray Enter costs nothing: the keyboard begins on the harmless answer.
    c.event(Event::Key(Key::Enter), 0);
    assert!(!c.restart_asked());
    assert_eq!(c.take_update_press(), None);
    // And the other one restarts.
    press(&mut c, Control::RailUpdate);
    crate::accessibility::read_to_end(&mut c);
    c.event(Event::Key(Key::Enter), 0);
    assert!(!c.restart_asked());
    assert_eq!(c.take_update_press(), Some(UpdatePress::Restart));
    // A version that is no longer ready takes its question along.
    press(&mut c, Control::RailUpdate);
    assert!(c.restart_asked());
    told(&mut c, status(Step::Newest));
    assert!(!c.restart_asked());
    language::sign_in(Locale::Pl);
}

#[test]
fn words_this_device_could_not_keep_count_as_lost() {
    let mut c = scene(1280);
    c.event(Event::Text("Do zobaczenia".into()), 0);
    assert_eq!(c.rooms[0].draft.body, "Do zobaczenia");
    assert_eq!(c.update_losses(), []);
    c.draft_saved(drafts::Spot::Room(c.active), false);
    assert_eq!(c.update_losses(), [Loss::Words]);
    c.draft_saved(drafts::Spot::Room(c.active), true);
    assert_eq!(c.update_losses(), []);
    language::sign_in(Locale::Pl);
}

#[test]
fn a_row_put_away_stays_away_for_that_version() {
    let mut c = scene(1280);
    told(&mut c, status(Step::Ready(offer())));
    press(&mut c, Control::RailUpdateClose);
    assert_eq!(c.take_update_press(), None);
    assert_eq!(place(&c, Control::RailUpdate), None);
    // Also in the scene of the next server.
    let mut next = scene(1280);
    told(&mut next, status(Step::Ready(offer())));
    next.adopt_updates(&mut c);
    assert_eq!(place(&next, Control::RailUpdate), None);
    // A newer one is another matter.
    let newer = Offer {
        version: Version(0, 3, 1),
        ..offer()
    };
    told(&mut next, status(Step::Ready(newer)));
    assert!(place(&next, Control::RailUpdate).is_some());
    language::sign_in(Locale::Pl);
}

#[test]
fn a_version_taken_back_is_told_once_and_the_settings_have_the_rest() {
    let mut c = scene(1280);
    let mut now = status(Step::Elsewhere(offer(), Some(Reason::FellBack)));
    now.taken_back = Some(Version(0, 3, 0));
    told(&mut c, now.clone());
    assert_eq!(
        c.rail_update_names().unwrap().0,
        "Version 0.3.0 failed, The one before is back"
    );
    press(&mut c, Control::RailUpdate);
    assert!(c.version_shown());
    assert_eq!(c.take_update_press(), Some(UpdatePress::Told));
    now.taken_back = None;
    told(&mut c, now);
    assert_eq!(c.rail_update_names(), None);
    language::sign_in(Locale::Pl);
}

#[test]
fn a_row_speaks_only_of_what_the_person_can_do_or_asked_for() {
    language::sign_in(Locale::En);
    let failed = |why| Step::Failed(Some(offer()), why);
    for step in [
        Step::Idle,
        Step::Looking,
        Step::Newest,
        loading(),
        Step::Preparing(offer()),
        failed(Reason::Network),
        Step::Failed(None, Reason::Network),
        Step::Elsewhere(offer(), Some(Reason::FellBack)),
    ] {
        assert_eq!(row(status(step.clone()), false), None, "{step:?}");
    }
    let says = |status, asked| row(status, asked).map(|(title, _)| title).unwrap();
    for (now, asked, title) in [
        (
            status(Step::Offered(offer())),
            false,
            "Download version 0.3.0",
        ),
        (status(loading()), true, "Downloading 0.3.0"),
        (status(failed(Reason::Network)), true, "Try again"),
        (
            status(Step::Elsewhere(offer(), None)),
            false,
            "New version 0.3.0",
        ),
        (
            managed(Step::Ready(offer())),
            false,
            "Install version 0.3.0",
        ),
        (
            managed(Step::Installing(offer())),
            false,
            "Installing 0.3.0",
        ),
        (managed(failed(Reason::Dismissed)), false, "Try again"),
        (
            managed(Step::Elsewhere(offer(), Some(Reason::Manager))),
            false,
            "Install 0.3.0 by hand",
        ),
        (managed(Step::Installed(offer())), false, "Restart"),
    ] {
        assert_eq!(says(now, asked), title);
    }
    language::sign_in(Locale::Pl);
}

/// Every sentence stands in the settings, in each language, at the width of a
/// phone too, and the button stays inside the sheet.
#[test]
fn the_settings_say_every_state() {
    use Reason::*;
    let reasons = [
        Network, Limited, Refused, Space, Folder, Moved, Unpack, NoPrompt, Dismissed, Busy,
        Manager, FellBack,
    ];
    let mut steps = vec![
        Step::Idle,
        Step::Looking,
        Step::Newest,
        Step::Offered(offer()),
        Step::Elsewhere(offer(), None),
        loading(),
        Step::Preparing(offer()),
        Step::Ready(offer()),
        Step::Installing(offer()),
        Step::Installed(offer()),
        Step::Failed(None, Network),
    ];
    steps.extend(reasons.map(|why| Step::Failed(Some(offer()), why)));
    steps.extend(reasons.map(|why| Step::Elsewhere(offer(), Some(why))));
    described();
    for w in [420, 1280] {
        let mut c = scene(w);
        c.open_version_settings();
        c.take_action();
        for locale in [Locale::Pl, Locale::En, Locale::De] {
            language::sign_in(locale);
            for step in &steps {
                for kind in [None, Some(Kind::Rpm), Some(Kind::Mac)] {
                    let now = Status {
                        kind,
                        ..status(step.clone())
                    };
                    told(&mut c, now.clone());
                    let said = words::state(&now, Timestamp::now(), &clock::zone());
                    assert!(!said.contains("{}") && said.ends_with(['.', '…']), "{said}");
                    let names = names(&c).join(" ");
                    for word in said.split(' ') {
                        assert!(names.contains(word), "{word} of {said} in {names}");
                    }
                    assert!(names.contains(words::button(&now)));
                    c.version_button_fits();
                }
            }
        }
    }
    language::sign_in(Locale::Pl);
}

#[test]
fn the_settings_button_and_the_switch_ask_the_app() {
    let mut c = scene(1280);
    described();
    told(&mut c, status(Step::Newest));
    c.open_version_settings();
    c.take_action();
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.take_update_press(), Some(UpdatePress::Look));
    // Nothing to press while it looks, and the keyboard keeps its place.
    told(&mut c, status(Step::Looking));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.take_update_press(), None);
    told(&mut c, status(Step::Failed(None, Reason::Network)));
    assert!(names(&c).iter().any(|n| n.starts_with("GitHub cannot be")));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.take_update_press(), Some(UpdatePress::Go));
    // The switch turns at the press.
    c.event(Event::Key(Key::Down), 0);
    c.event(Event::Key(Key::Enter), 0);
    let off = Some(UpdatePress::Automatic(false));
    assert_eq!(c.take_update_press(), off);
    assert!(!c.updates_shown().unwrap().automatic);
    language::sign_in(Locale::Pl);
}

/// The scenes of every state, for a look at them.
#[test]
#[ignore = "writes the updates' pictures to STELLARR_UPDATES_PPM"]
fn updates_preview() {
    let dir = std::env::var_os("STELLARR_UPDATES_PPM").expect("a folder");
    let keep = |name: &str, (w, h): (u32, u32), draw: &dyn Fn(&mut Surface)| {
        let mut s = Surface::new(w, h);
        draw(&mut s);
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        for px in s.pixels().as_chunks::<4>().0 {
            out.extend_from_slice(&px[..3])
        }
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.ppm")), out).unwrap();
    };
    describe_app(
        "0.2.0",
        Some("/home/ada/.local/state/stellarr/stellarr.log".into()),
    );
    let at = Timestamp::now().as_second() as u64 - 600;
    let failed = |why| Step::Failed(Some(offer()), why);
    let mut taken = status(Step::Elsewhere(offer(), Some(Reason::FellBack)));
    taken.taken_back = Some(Version(0, 3, 0));
    let states = [
        ("looking", status(Step::Looking)),
        ("newest", status(Step::Newest)),
        ("offered", status(Step::Offered(offer()))),
        ("loading", status(loading())),
        ("preparing", status(Step::Preparing(offer()))),
        ("ready", status(Step::Ready(offer()))),
        ("password", managed(Step::Ready(offer()))),
        ("installing", managed(Step::Installing(offer()))),
        ("failed", status(failed(Reason::Space))),
        ("dismissed", managed(failed(Reason::Dismissed))),
        (
            "unwilling",
            managed(Step::Elsewhere(offer(), Some(Reason::Manager))),
        ),
        (
            "byhand",
            status(Step::Elsewhere(offer(), Some(Reason::Moved))),
        ),
        ("takenback", taken),
    ];
    for (w, h) in [(1280, 800), (420, 720)] {
        for (name, state) in &states {
            let state = Status {
                looked: Some(at),
                ..state.clone()
            };
            let mut c = scene(w);
            language::sign_in(Locale::Pl);
            c.updates.asked = Some(Version(0, 3, 0));
            told(&mut c, state.clone());
            if w < 768 {
                c.shell.drawer = true
            }
            keep(&format!("rail-{name}-{w}"), (w, h), &|s| c.draw(s));
            c.open_version_settings();
            keep(&format!("settings-{name}-{w}"), (w, h), &|s| c.draw(s));
            let mut login = Login::new(w, h, "https://chat.example.test".into());
            login.update_status(Some(&state));
            if login.news().is_some() {
                let theme = DeviceTheme::default();
                keep(&format!("sign-in-{name}-{w}"), (w, h), &|s| {
                    login.draw(s, &theme)
                });
            }
        }
        let mut c = scene(w);
        language::sign_in(Locale::Pl);
        let _rx = c.run_own_activity("Orbita");
        c.voice = Some(stellarr_client::voice::fixture());
        c.voice.as_mut().unwrap().current = Some(0);
        told(&mut c, status(Step::Ready(offer())));
        c.update_pressed();
        assert!(c.restart_asked());
        keep(&format!("question-{w}"), (w, h), &|s| c.draw(s));
    }
}
