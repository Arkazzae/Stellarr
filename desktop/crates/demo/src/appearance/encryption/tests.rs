use super::*;
use stellarr_client::chat_ops::Op;
use stellarr_client::chat_ops::admin::Request;
use stellarr_client::social::View;

const PHRASE: &str = "00112233-44556677-8899AABB-CCDDEEFF-00112233-44556677-8899AABB-CCDDEEFF";

fn device(id: &str, label: &str, current: bool) -> Device {
    Device {
        id: id.into(),
        label: label.into(),
        created_at: "2026-12-01T10:00:00Z".into(),
        last_seen_at: "2026-12-20T09:30:00Z".into(),
        current,
    }
}

fn status(has_key: bool, unlocked: bool) -> Status {
    Status {
        has_key,
        unlocked,
        backup: has_key,
        migration: false,
        keeping: Keeping::Missing,
        devices: Some(vec![
            device("this-device", "Stellarr Desktop", true),
            device("old-laptop", "Firefox", false),
        ]),
        notice: None,
    }
}

fn code(ticket: Option<&str>, reset: bool) -> Report {
    Report::Code {
        code: Secret::new(PHRASE.into()),
        ticket: ticket.map(Into::into),
        legacy: false,
        reset,
        password: true,
    }
}

/// The sheet opened on the encryption page, with its status asked for.
fn scene(w: u32, h: u32) -> ChatScene {
    let mut c = ChatScene::connected(w, h, "Klub".into(), "Ada".into(), vec!["ogólny".into()]);
    c.open_settings(Some(Page::Encryption));
    // The profile is asked for first; the status goes with the next tick.
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Account)))
    );
    assert!(matches!(
        c.poll_encryption(),
        Some(Social::Encryption(Task::Status))
    ));
    c
}

fn pane(s: Status) -> ChatScene {
    let mut c = scene(1280, 800);
    answer(&mut c, Report::Status(Box::new(s)));
    c
}

fn answer(c: &mut ChatScene, report: Report) {
    assert_eq!(c.social_result(View::Encryption(report)), None);
}

fn sent(c: &mut ChatScene) -> Option<Task> {
    match c.take_action() {
        None => None,
        Some(Action::Social(Social::Encryption(task))) => Some(task),
        Some(other) => panic!("unexpected {other:?}"),
    }
}

fn ids(c: &ChatScene) -> Vec<u16> {
    c.settings_layout()
        .items
        .iter()
        .filter_map(|i| match i.target {
            Target::Slot(Page::Encryption, id) => Some(id),
            _ => None,
        })
        .collect()
}

fn press(c: &mut ChatScene, id: u16) {
    assert!(ids(c).contains(&id), "control {id} is not on the pane");
    c.activate_setting(slot(id));
}

fn type_in(c: &mut ChatScene, text: &str) {
    c.appearance_event(Event::Text(text.into()));
}

/// Everything the pane lays out as text: decor and control labels.
fn text(c: &ChatScene) -> String {
    let l = c.settings_layout();
    let mut out: Vec<String> = l
        .decor
        .iter()
        .filter_map(|d| match d {
            Decor::Text(_, _, _, t, ..) | Decor::Wrap(_, t, ..) => Some(t.to_string()),
            _ => None,
        })
        .collect();
    out.extend(l.items.iter().map(|i| i.label.to_owned()));
    // Every line of a wrapped sentence is a text of its own.
    out.join(" ")
}

fn step(c: &ChatScene) -> &Step {
    &c.appearance.encryption.step
}

#[test]
fn removing_another_device_needs_its_own_confirmation() {
    let mut c = pane(status(true, false));
    let t = text(&c);
    assert!(t.contains("Stellarr Desktop") && t.contains("Klucze od 1 grudnia 2026."));
    assert!(t.contains(keeping(Keeping::Missing)));
    // The current device has no removal button.
    assert!(!ids(&c).contains(&DEVICE) && ids(&c).contains(&(DEVICE + 1)));
    press(&mut c, DEVICE + 1);
    assert_eq!(sent(&mut c), None);
    assert!(text(&c).contains(web!("e2ee.settings.removeTitle")));
    // The confirmation removes the device pressed, whatever the list does.
    let e = &mut c.appearance.encryption;
    e.status
        .as_mut()
        .unwrap()
        .devices
        .as_mut()
        .unwrap()
        .reverse();
    press(&mut c, REMOVE);
    assert_eq!(sent(&mut c), Some(Task::RemoveDevice("old-laptop".into())));
    // Presses wait for the answer.
    press(&mut c, CANCEL);
    assert!(matches!(step(&c), Step::Remove { .. }));
    answer(&mut c, Report::Status(Box::new(status(true, false))));
    assert!(matches!(step(&c), Step::Status));
}

#[test]
fn unlocking_takes_a_masked_code_and_refuses_a_blank_one() {
    let mut c = pane(status(true, false));
    assert!(ids(&c).contains(&FORGOT));
    press(&mut c, UNLOCK);
    assert_eq!(c.appearance.focus, Some(slot(INPUT)));
    press(&mut c, SUBMIT);
    assert_eq!(sent(&mut c), None);
    assert!(c.appearance.encryption.error.is_some());
    type_in(&mut c, PHRASE);
    assert!(!text(&c).contains("8899AABB"));
    c.draw(&mut Surface::recorder(1280, 800));
    // What is typed is neither composed on screen nor copied out.
    c.appearance_event(Event::Key(Key::SelectAll));
    c.appearance_event(Event::Key(Key::Copy));
    c.appearance_event(Event::Preedit("x".into()));
    assert_eq!(c.take_action(), None);
    assert!(c.preedit.is_empty());
    c.appearance_event(Event::Key(Key::End));
    c.appearance_event(Event::Key(Key::Enter));
    assert_eq!(sent(&mut c), Some(Task::Unlock(Secret::new(PHRASE.into()))));
    assert!(c.appearance.encryption.field.body.is_empty());
    assert!(c.appearance.encryption.field.body.capacity() >= LIMIT);
}

#[test]
fn a_kept_key_changes_the_code_without_typing_it() {
    let mut c = pane(status(true, true));
    assert!(!ids(&c).contains(&FORGOT) && !ids(&c).contains(&UNLOCK));
    press(&mut c, CHANGE);
    assert_eq!(sent(&mut c), Some(Task::Change(Secret::new(String::new()))));
}

#[test]
fn an_account_without_keys_offers_a_recovery_code_only() {
    let c = pane(status(false, false));
    assert_eq!(ids(&c), vec![SET]);
    let t = text(&c);
    assert!(t.contains(web!("e2ee.settings.pinNone")));
    assert!(!t.contains(web!("e2ee.settings.devices")));
}

#[test]
fn a_new_code_is_drawn_from_the_secret_and_never_laid_out() {
    for ticket in [None, Some("ticket-1")] {
        let mut c = pane(status(ticket.is_some(), ticket.is_some()));
        press(&mut c, if ticket.is_some() { CHANGE } else { SET });
        assert!(sent(&mut c).is_some());
        answer(&mut c, code(ticket, false));
        let t = text(&c);
        assert!(!t.contains("8899AABB") && !t.contains("44556677"));
        let Step::Code { code, .. } = step(&c) else {
            panic!("no code step")
        };
        for per in [1, 2, 4] {
            assert_eq!(code_lines(code.reveal(), per).concat(), PHRASE);
        }
        c.draw(&mut Surface::recorder(1280, 800));
        assert!(c.encryption_dirty());
        // Saving waits for the box saying the code is kept.
        press(&mut c, SUBMIT);
        assert_eq!(sent(&mut c), None);
        press(&mut c, SAVED);
        match ticket {
            None => {
                assert!(!ids(&c).contains(&INPUT));
                press(&mut c, SUBMIT);
                assert_eq!(sent(&mut c), Some(Task::Setup(Secret::new(PHRASE.into()))));
                answer(&mut c, Report::Status(Box::new(status(true, true))));
                assert!(matches!(step(&c), Step::Status) && !c.encryption_dirty());
                assert!(ids(&c).contains(&CHANGE));
            }
            Some(ticket) => {
                // A replacement also needs the account password.
                press(&mut c, SUBMIT);
                assert_eq!(sent(&mut c), None);
                press(&mut c, INPUT);
                type_in(&mut c, "hunter2");
                press(&mut c, SUBMIT);
                assert_eq!(
                    sent(&mut c),
                    Some(Task::Replace(ticket.into(), Secret::new("hunter2".into())))
                );
                // A refused password keeps the code for another try.
                answer(
                    &mut c,
                    Report::Error(stellarr_client::encryption::WRONG_PASSWORD),
                );
                assert!(matches!(step(&c), Step::Code { saved: true, .. }));
                assert!(c.appearance.encryption.field.body.is_empty());
                assert!(c.appearance.encryption.error.is_some());
            }
        }
    }
}

#[test]
fn forgetting_the_code_explains_the_cost_before_new_keys() {
    let mut c = pane(status(true, false));
    press(&mut c, FORGOT);
    assert_eq!(sent(&mut c), None);
    assert!(text(&c).contains(web!("e2ee.forgot.detail")));
    press(&mut c, RESET);
    assert_eq!(sent(&mut c), Some(Task::PrepareReset));
    answer(&mut c, code(Some("ticket-2"), true));
    let t = text(&c);
    assert!(t.contains(web!("e2ee.reset.title")) && t.contains(web!("e2ee.forgot.note")));
    press(&mut c, SAVED);
    press(&mut c, INPUT);
    type_in(&mut c, "pw");
    press(&mut c, SUBMIT);
    assert_eq!(
        sent(&mut c),
        Some(Task::Reset("ticket-2".into(), Secret::new("pw".into())))
    );
}

#[test]
fn codes_and_key_changes_wait_for_the_call_to_end() {
    let mut c = pane(status(true, true));
    let mut voice = stellarr_client::voice::fixture();
    voice.current = Some(0);
    c.voice = Some(voice);
    press(&mut c, CHANGE);
    assert_eq!(sent(&mut c), None);
    let e = &c.appearance.encryption;
    assert!(e.error.is_some() && !e.waiting);
    // Removing a device stays available.
    press(&mut c, DEVICE + 1);
    press(&mut c, REMOVE);
    assert_eq!(sent(&mut c), Some(Task::RemoveDevice("old-laptop".into())));
    answer(&mut c, Report::Status(Box::new(status(true, true))));
    c.voice.as_mut().unwrap().current = None;
    press(&mut c, CHANGE);
    assert!(matches!(sent(&mut c), Some(Task::Change(_))));
}

#[test]
fn a_legacy_pin_moves_to_a_recovery_code() {
    let mut s = status(true, false);
    s.migration = true;
    let mut c = pane(s.clone());
    assert!(text(&c).contains(web!("e2ee.migrate.unlock")));
    press(&mut c, UNLOCK);
    assert!(text(&c).contains(web!("e2ee.pin.label")));
    type_in(&mut c, "123456");
    // During a call the PIN waits; what was typed stays.
    let mut voice = stellarr_client::voice::fixture();
    voice.current = Some(0);
    c.voice = Some(voice);
    press(&mut c, SUBMIT);
    assert_eq!(sent(&mut c), None);
    assert_eq!(c.appearance.encryption.field.body, "123456");
    c.voice = None;
    press(&mut c, SUBMIT);
    assert_eq!(
        sent(&mut c),
        Some(Task::Change(Secret::new("123456".into())))
    );
    s.unlocked = true;
    answer(&mut c, Report::Status(Box::new(s)));
    assert!(text(&c).contains(web!("e2ee.migrate.detail")));
    // The kept key cannot open a PIN backup, so the change asks for the PIN.
    press(&mut c, CHANGE);
    assert_eq!(sent(&mut c), None);
    assert!(matches!(step(&c), Step::Unlock { pin: true }));
}

#[test]
fn escape_leaves_a_step_before_closing_the_sheet() {
    let mut c = pane(status(true, false));
    press(&mut c, UNLOCK);
    type_in(&mut c, "abc");
    // What is typed holds the sheet, as a half-typed profile does.
    c.activate_setting(Target::Close);
    c.activate_setting(Target::Nav(Page::Language));
    assert!(c.appearance.open && c.appearance.page == Page::Encryption);
    c.appearance_event(Event::Key(Key::Escape));
    assert!(c.appearance.open && matches!(step(&c), Step::Status));
    assert!(c.appearance.encryption.field.body.is_empty());
    c.appearance_event(Event::Key(Key::Escape));
    assert!(!c.appearance.open);
}

#[test]
fn leaving_the_page_drops_a_step_and_coming_back_asks_again() {
    let mut c = pane(status(true, false));
    press(&mut c, FORGOT);
    c.activate_setting(Target::Nav(Page::Language));
    assert!(matches!(step(&c), Step::Status));
    c.activate_setting(Target::Nav(Page::Encryption));
    assert_eq!(sent(&mut c), Some(Task::Status));
    answer(&mut c, Report::Status(Box::new(status(false, false))));
    assert!(ids(&c).contains(&SET));
    // A control the pane does not show now is not taken.
    c.activate_setting(Target::Nav(Page::Security));
    c.activate_setting(slot(SET));
    assert_eq!(sent(&mut c), None);
}

#[test]
fn answers_the_pane_did_not_wait_for_are_dropped() {
    let mut c = pane(status(true, true));
    answer(&mut c, code(None, false));
    assert!(matches!(step(&c), Step::Status));
    // A code that comes after the sheet closed is not kept.
    press(&mut c, CHANGE);
    assert!(sent(&mut c).is_some());
    c.activate_setting(Target::Close);
    assert!(!c.appearance.open);
    answer(&mut c, code(Some("ticket-3"), false));
    assert!(matches!(step(&c), Step::Status) && !c.appearance.encryption.waiting);
}

#[test]
fn a_shared_screen_never_shows_a_new_code() {
    let mut c = pane(status(false, false));
    press(&mut c, SET);
    assert_eq!(sent(&mut c), Some(Task::Prepare));
    let mut voice = stellarr_client::voice::fixture();
    voice.connected = true;
    voice.capture(Some(stellarr_client::voice::Source::Screen));
    c.voice = Some(voice);
    answer(&mut c, code(None, false));
    assert!(matches!(step(&c), Step::Status));
    assert!(c.appearance.encryption.error.is_some());
    // A share started while the code is up hides it.
    c.voice = None;
    press(&mut c, SET);
    assert!(sent(&mut c).is_some());
    answer(&mut c, code(None, false));
    assert!(matches!(step(&c), Step::Code { .. }));
    assert!(c.visible_code().is_some());
    let mut voice = stellarr_client::voice::fixture();
    voice.connected = true;
    voice.capture(Some(stellarr_client::voice::Source::Screen));
    c.voice = Some(voice);
    assert!(c.visible_code().is_none());
    c.draw(&mut Surface::recorder(1280, 800));
}

#[test]
fn an_account_without_a_password_confirms_without_one() {
    let mut c = pane(status(true, true));
    press(&mut c, CHANGE);
    assert!(sent(&mut c).is_some());
    answer(
        &mut c,
        Report::Code {
            code: Secret::new(PHRASE.into()),
            ticket: Some("ticket-5".into()),
            legacy: false,
            reset: false,
            password: false,
        },
    );
    assert!(!ids(&c).contains(&INPUT));
    press(&mut c, SAVED);
    press(&mut c, SUBMIT);
    assert_eq!(
        sent(&mut c),
        Some(Task::Replace("ticket-5".into(), Secret::new(String::new())))
    );
}

#[test]
fn escape_stops_waiting_for_an_answer_that_may_not_come() {
    let mut c = pane(status(false, false));
    press(&mut c, SET);
    assert!(sent(&mut c).is_some());
    answer(&mut c, code(None, false));
    press(&mut c, SAVED);
    press(&mut c, SUBMIT);
    assert!(sent(&mut c).is_some() && c.appearance.encryption.waiting);
    c.appearance_event(Event::Key(Key::Escape));
    let e = &c.appearance.encryption;
    assert!(!e.waiting && matches!(e.step, Step::Status) && !c.encryption_dirty());
    // A late status still refreshes the rows; the sheet closes as usual.
    answer(&mut c, Report::Status(Box::new(status(true, true))));
    assert!(c.appearance.encryption.status.as_ref().unwrap().has_key);
    c.appearance_event(Event::Key(Key::Escape));
    assert!(!c.appearance.open);
}

#[test]
fn every_step_fits_the_column() {
    for (w, h) in [(320, 700), (680, 680), (900, 700), (1280, 800)] {
        let mut c = scene(w, h);
        answer(&mut c, Report::Status(Box::new(status(true, false))));
        fits(&c);
        for id in [UNLOCK, FORGOT, DEVICE + 1] {
            press(&mut c, id);
            fits(&c);
            press(&mut c, CANCEL);
        }
        press(&mut c, FORGOT);
        press(&mut c, RESET);
        assert!(sent(&mut c).is_some());
        answer(&mut c, code(Some("ticket-4"), true));
        fits(&c);
        c.draw(&mut Surface::recorder(w, h));
    }
}

/// The pane's controls stay inside the column and apart from each other.
fn fits(c: &ChatScene) {
    let l = c.settings_layout();
    let body = l.body;
    let mine: Vec<_> = l
        .items
        .iter()
        .filter(|i| matches!(i.target, Target::Slot(Page::Encryption, _)))
        .map(|i| i.rect)
        .collect();
    assert!(!mine.is_empty());
    for (k, r) in mine.iter().enumerate() {
        assert!(
            r.x >= body.x && r.x + r.width as i32 <= body.x + body.width as i32,
            "{r:?} leaves {body:?}"
        );
        for o in &mine[k + 1..] {
            let apart = r.x + r.width as i32 <= o.x
                || o.x + o.width as i32 <= r.x
                || r.y + r.height as i32 <= o.y
                || o.y + o.height as i32 <= r.y;
            assert!(apart, "{r:?} overlaps {o:?}");
        }
    }
}

#[test]
#[ignore = "writes synthetic encryption previews to STELLARR_PREVIEW_DIR"]
fn preview_encryption() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    for (w, h) in [(320, 700), (1280, 800)] {
        let mut c = scene(w, h);
        answer(&mut c, Report::Status(Box::new(status(true, false))));
        let mut shots = vec![("status", picture(&c, w, h))];
        press(&mut c, UNLOCK);
        type_in(&mut c, "0011");
        shots.push(("unlock", picture(&c, w, h)));
        c.appearance_event(Event::Key(Key::Escape));
        press(&mut c, FORGOT);
        press(&mut c, RESET);
        sent(&mut c);
        answer(&mut c, code(Some("ticket-6"), true));
        press(&mut c, SAVED);
        shots.push(("reset", picture(&c, w, h)));
        for (name, s) in shots {
            let path = dir.join(format!("encryption-{name}-{w}.ppm"));
            let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(out, "P6\n{w} {h}\n255\n").unwrap();
            for p in s.pixels().as_chunks::<4>().0 {
                out.write_all(&p[..3]).unwrap()
            }
            out.flush().unwrap()
        }
    }
}

fn picture(c: &ChatScene, w: u32, h: u32) -> Surface {
    let mut s = Surface::new(w, h);
    c.draw(&mut s);
    s
}

/// The heights and tops of Chrome's rows, in the pane at 1440 and 390 px.
#[test]
fn the_rows_stand_where_the_browser_has_them() {
    for (window, width, tall, button) in [(1440, 778, 224, (564, 47)), (390, 350, 268, (17, 122))] {
        let mut c = pane(status(false, false));
        c.resize(window, 900);
        let mut p = Pane::new(0, 0, width);
        c.status_pane(&mut p);
        let heading = p.decor.iter().find_map(|d| match d {
            Decor::Group(r) => Some(r.y - 30),
            _ => None,
        });
        assert!((p.y - 30 - heading.unwrap() - tall).abs() <= 1, "{}", p.y);
        let r = p.items[0].rect;
        assert!((r.x - button.0).abs() <= 1 && r.height == 32, "{r:?}");
        assert!((r.y - heading.unwrap() - button.1).abs() <= 1, "{r:?}");
    }
}

#[test]
fn rows_stand_before_the_status_and_say_nothing_untrue() {
    let mut c = scene(1280, 800);
    let t = text(&c);
    assert!(
        t.contains(web!("e2ee.settings.pin")) && t.contains(web!("e2ee.settings.conversations"))
    );
    assert!(!t.contains(web!("e2ee.settings.pinNone")) && ids(&c).is_empty());
    answer(&mut c, Report::Error("Brak połączenia."));
    assert!(text(&c).contains("Brak połączenia."));
    press(&mut c, RETRY);
    assert_eq!(sent(&mut c), Some(Task::Status));
    // An unread list of devices leaves their box empty and says so above.
    let mut unread = status(true, true);
    unread.devices = None;
    answer(&mut c, Report::Status(Box::new(unread)));
    let t = text(&c);
    let at = |s: &str| t.find(s).unwrap();
    assert!(at(web!("e2ee.settings.loadFailed")) < at(web!("e2ee.settings.section")));
    assert!(ids(&c) == [CHANGE]);
    // The key store's line, this app's own, stands under everything else.
    assert!(at(keeping(Keeping::Missing)) > at(web!("e2ee.settings.devices")));
}

#[test]
fn the_status_is_asked_for_as_the_sheet_opens() {
    let mut c = ChatScene::connected(
        1280,
        800,
        "Klub".into(),
        "Ada".into(),
        vec!["ogólny".into()],
    );
    c.open_settings(None);
    assert_eq!(c.encryption_deadline(), Some(0));
    assert!(matches!(
        c.poll_encryption(),
        Some(Social::Encryption(Task::Status))
    ));
    assert_eq!(c.encryption_deadline(), None);
    assert!(c.poll_encryption().is_none());
    // The pane does not ask a second time while the answer is out.
    c.take_action();
    c.activate_setting(Target::Nav(Page::Encryption));
    assert_eq!(sent(&mut c), None);
    answer(&mut c, Report::Status(Box::new(status(true, true))));
    assert!(ids(&c).contains(&CHANGE));
}
