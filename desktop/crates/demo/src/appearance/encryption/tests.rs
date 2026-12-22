use super::*;
use crate::appearance::pane::Decor;
use crate::chat_ops::card::{Card, Piece, foot};
use crate::settings_frame::Scroller;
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

/// The open dialog.
fn card(c: &ChatScene) -> Card<Hit> {
    c.encryption_card().expect("no dialog is open")
}
/// All the words on it, a wrapped sentence whole.
fn told(c: &ChatScene) -> String {
    let words = card(c).words().into_iter().map(|(_, t)| t);
    words.collect::<Vec<_>>().join(" ")
}
fn off(c: &ChatScene, hit: Hit) -> bool {
    card(c).find(&hit).expect("no such control").off
}
/// Clicks the middle of a dialog's control, after scrolling to it.
fn tap(c: &mut ChatScene, hit: Hit) {
    let k = card(c).stops.iter().position(|t| t.hit == hit);
    assert!(c.encryption_focus(k.expect("no such control")));
    let at = card(c).find(&hit).unwrap().at;
    click(c, at.x + at.width as i32 / 2, at.y + at.height as i32 / 2);
}
fn click(c: &mut ChatScene, x: i32, y: i32) {
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        c.appearance_event(e)
    }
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
    c.answer_security(false);
    assert_eq!(sent(&mut c), None);
    press(&mut c, DEVICE + 1);
    assert_eq!(sent(&mut c), None);
    // The confirmation removes the device pressed, whatever the list does.
    let e = &mut c.appearance.encryption;
    e.status
        .as_mut()
        .unwrap()
        .devices
        .as_mut()
        .unwrap()
        .reverse();
    c.answer_security(true);
    assert_eq!(sent(&mut c), Some(Task::RemoveDevice("old-laptop".into())));
    // Presses wait for the answer, and a refusal is said on the pane.
    press(&mut c, UNLOCK);
    assert!(matches!(step(&c), Step::Status));
    answer(&mut c, Report::Error("Brak połączenia z serwerem."));
    assert!(text(&c).contains(web!("e2ee.settings.removeFailed")));
    press(&mut c, UNLOCK);
    assert!(!text(&c).contains(web!("e2ee.settings.removeFailed")));
}

#[test]
fn unlocking_takes_a_masked_code_once_it_is_whole() {
    let mut c = pane(status(true, false));
    assert!(ids(&c).contains(&FORGOT));
    press(&mut c, UNLOCK);
    // The keyboard is in the field; a part of a code cannot be sent.
    type_in(&mut c, "0011 2233-");
    assert!(off(&c, Hit::Submit));
    c.appearance_event(Event::Key(Key::Enter));
    assert_eq!(sent(&mut c), None);
    c.appearance_event(Event::Key(Key::SelectAll));
    type_in(&mut c, PHRASE);
    assert!(!off(&c, Hit::Submit));
    let shown = card(&c).words();
    assert!(!shown.iter().any(|(_, t)| t.contains("8899AABB")));
    assert!(shown.iter().any(|(_, t)| *t == "•".repeat(PHRASE.len())));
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
    // Nothing closes it now, and it says that it is checking.
    assert!(card(&c).says(web!("e2ee.unlock.working")));
    assert!(off(&c, Hit::Close) && off(&c, Hit::Cancel) && off(&c, Hit::Input));
    click(&mut c, 2, 2);
    assert!(matches!(step(&c), Step::Unlock { pin: false }));
    // A wrong code says how many attempts are left and starts empty again.
    answer(&mut c, Report::WrongCode(3));
    assert!(told(&c).contains("Zostały 3 próby"));
    assert!(c.appearance.encryption.field.body.is_empty());
    assert!(c.appearance.encryption.field.body.capacity() >= LIMIT);
    // Any other trouble is told in the web's words.
    type_in(&mut c, PHRASE);
    tap(&mut c, Hit::Submit);
    assert!(sent(&mut c).is_some());
    answer(&mut c, Report::Error("Brak połączenia z serwerem."));
    assert!(told(&c).contains(UNREADABLE));
    // Beside the card is the way out.
    click(&mut c, 2, 2);
    assert!(matches!(step(&c), Step::Status) && c.appearance.open);
    assert!(!text(&c).contains(UNREADABLE));
}

#[test]
fn a_backup_that_cannot_be_opened_offers_only_new_keys() {
    for gone in [BACKUP_DELETED, BACKUP_MISSING, BACKUP_UNUSABLE] {
        let mut c = pane(status(true, false));
        press(&mut c, UNLOCK);
        type_in(&mut c, PHRASE);
        tap(&mut c, Hit::Submit);
        assert!(sent(&mut c).is_some());
        answer(&mut c, Report::Error(gone));
        let card = card(&c);
        assert!(card.find(&Hit::Input).is_none() && card.find(&Hit::Forgot).is_none());
        assert!(card.says(web!("e2ee.forgot.submit")));
        tap(&mut c, Hit::Submit);
        assert!(matches!(step(&c), Step::Forgot));
        assert_eq!(sent(&mut c), None);
    }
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
        let shown = card(&c).words();
        let leaks = |t: &String| t.contains("8899AABB") || t.contains("44556677");
        assert!(!shown.iter().any(|(_, t)| leaks(t)));
        c.draw(&mut Surface::recorder(1280, 800));
        assert!(c.encryption_dirty());
        // Saving waits for the box saying the code is kept.
        assert!(off(&c, Hit::Submit));
        tap(&mut c, Hit::Saved);
        match ticket {
            None => {
                assert!(card(&c).find(&Hit::Input).is_none());
                // Enter in the box sends the form and leaves its mark.
                c.appearance_event(Event::Key(Key::Enter));
                assert!(matches!(step(&c), Step::Code { saved: true, .. }));
                assert_eq!(sent(&mut c), Some(Task::Setup(Secret::new(PHRASE.into()))));
                assert!(card(&c).says(web!("e2ee.setup.working")));
                answer(&mut c, Report::Status(Box::new(status(true, true))));
                assert!(matches!(step(&c), Step::Status) && !c.encryption_dirty());
                assert!(ids(&c).contains(&CHANGE));
            }
            Some(ticket) => {
                // A replacement also needs the account password.
                assert!(off(&c, Hit::Submit));
                tap(&mut c, Hit::Input);
                type_in(&mut c, "hunter2");
                tap(&mut c, Hit::Submit);
                let task = Task::Replace(ticket.into(), Secret::new("hunter2".into()));
                assert_eq!(sent(&mut c), Some(task.clone()));
                // A refused password stays with the code for another try.
                answer(&mut c, Report::Error(WRONG_PASSWORD));
                assert!(matches!(step(&c), Step::Code { saved: true, .. }));
                assert!(card(&c).says(WRONG_PASSWORD));
                tap(&mut c, Hit::Submit);
                assert_eq!(sent(&mut c), Some(task));
            }
        }
    }
}

/// In a label the web writes on one line, nothing but its space stands
/// between the box and the words.
#[test]
fn a_space_stands_between_a_box_to_tick_and_its_words() {
    let mut c = pane(status(false, false));
    press(&mut c, SET);
    assert!(sent(&mut c).is_some());
    answer(&mut c, code(None, false));
    let (mut tick, mut words) = (None, None);
    let mut all = card(&c).pieces;
    while let Some(p) = all.pop() {
        match p {
            Piece::Scroll(_, inner) => all.extend(inner),
            Piece::Tick { at, .. } => tick = Some(at),
            Piece::Text(x, row, t, face, _) if web!("e2ee.recovery.saved") == t => {
                let baseline = row.on(face).top(15, 1.) + 15;
                words = Some((x, face.width(" "), baseline))
            }
            _ => {}
        }
    }
    let (tick, (x, space, baseline)) = (tick.unwrap(), words.unwrap());
    assert_eq!(x - tick.x, (tick.width + space) as i32);
    assert_eq!(foot(tick), baseline);
}

/// Chrome's places of a new code at 1280 x 800, where the card begins at
/// 207.17: its field, the box to tick and the answers.
#[test]
fn a_new_code_stands_between_two_pixels_as_in_the_browser() {
    let mut c = pane(status(false, false));
    c.resize(1280, 800);
    press(&mut c, SET);
    assert!(sent(&mut c).is_some());
    answer(&mut c, code(None, false));
    let card = card(&c);
    let at = |hit| card.find(&hit).unwrap().at;
    assert_eq!((card.at.y, foot(card.at)), (207, 593));
    let field = at(Hit::Code);
    assert_eq!((field.y, foot(field)), (371, 462));
    assert_eq!((at(Hit::Submit).y, foot(at(Hit::Submit))), (526, 568));
}

#[test]
fn the_code_breaks_after_its_dashes_and_is_copied_as_a_secret() {
    let face = Face::regular(14);
    for room in [90, 200, 368, 2000] {
        let lines = dialogs::code_lines(PHRASE, face, room);
        assert_eq!(lines.concat(), PHRASE);
        let (last, rest) = lines.split_last().unwrap();
        assert!(rest.iter().all(|l| l.ends_with('-')) && !last.ends_with('-'));
        assert!(lines.iter().all(|l| face.width(l) <= room), "{room}");
    }
    assert_eq!(dialogs::code_lines(PHRASE, face, 2000).len(), 1);
    let mut c = pane(status(false, false));
    press(&mut c, SET);
    assert!(sent(&mut c).is_some());
    answer(&mut c, code(None, false));
    tap(&mut c, Hit::Code);
    // It is only there to be read.
    type_in(&mut c, "x");
    c.appearance_event(Event::Key(Key::Enter));
    c.appearance_event(Event::Key(Key::Copy));
    let Some(Action::CopySecret(copied)) = c.take_action() else {
        panic!("the code was not copied")
    };
    assert_eq!(copied.reveal(), PHRASE);
}

#[test]
fn forgetting_the_code_explains_the_cost_before_new_keys() {
    let mut c = pane(status(true, false));
    press(&mut c, UNLOCK);
    tap(&mut c, Hit::Forgot);
    assert!(matches!(step(&c), Step::Forgot));
    c.appearance_event(Event::Key(Key::Escape));
    press(&mut c, FORGOT);
    assert_eq!(sent(&mut c), None);
    assert_eq!(card(&c).detail, web!("e2ee.forgot.detail"));
    // A stray Enter is on the way out, never on the new keys.
    assert_eq!(c.appearance.encryption.hold.focus, Some(Hit::Close));
    tap(&mut c, Hit::Submit);
    assert_eq!(sent(&mut c), Some(Task::PrepareReset));
    answer(&mut c, code(Some("ticket-2"), true));
    let shown = card(&c);
    assert_eq!(shown.title, web!("e2ee.reset.title"));
    assert_eq!(shown.detail, web!("e2ee.forgot.note"));
    tap(&mut c, Hit::Saved);
    // The browser's own box has the arrow, and so has its label here.
    assert_eq!(c.cursor(), Cursor::Default);
    tap(&mut c, Hit::Input);
    type_in(&mut c, "pw");
    c.appearance_event(Event::Key(Key::Enter));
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
    assert!(e.error.is_some() && !e.waiting());
    // Removing a device stays available.
    press(&mut c, DEVICE + 1);
    c.answer_security(true);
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
    // An input method writes at the next box, as in the web's text field.
    let boxes = card(&c).find(&Hit::Input).unwrap().at;
    let (first, y) = c.ime_position().expect("a place for its window");
    assert!(boxes.contains(first, y - 1) && c.typing());
    // Six digits and nothing else, however much is pasted.
    type_in(&mut c, "12 34x");
    assert!(c.ime_position().unwrap().0 > first);
    assert!(off(&c, Hit::Submit));
    type_in(&mut c, "56789");
    assert_eq!(c.appearance.encryption.field.body, "123456");
    c.draw(&mut Surface::recorder(1280, 800));
    // During a call the PIN waits; what was typed stays.
    let mut voice = stellarr_client::voice::fixture();
    voice.current = Some(0);
    c.voice = Some(voice);
    tap(&mut c, Hit::Submit);
    assert_eq!(sent(&mut c), None);
    assert!(told(&c).contains(call_first()));
    assert_eq!(c.appearance.encryption.field.body, "123456");
    c.voice = None;
    tap(&mut c, Hit::Submit);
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
fn escape_closes_the_dialog_before_the_sheet() {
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
fn an_open_dialog_takes_the_keys_the_pointer_and_the_reader() {
    let mut c = pane(status(true, false));
    let at = {
        let l = c.settings_layout();
        l.items
            .iter()
            .find(|i| i.target == slot(FORGOT))
            .unwrap()
            .rect
    };
    press(&mut c, UNLOCK);
    // Tab goes round the dialog alone.
    let mut seen = vec![];
    for _ in 0..5 {
        seen.push(c.appearance.encryption.hold.focus.unwrap());
        c.appearance_event(Event::Tab { reverse: false });
    }
    assert_eq!(
        seen,
        [Hit::Input, Hit::Forgot, Hit::Cancel, Hit::Close, Hit::Input]
    );
    // A press where the pane's button stands does nothing to the pane.
    click(&mut c, at.x + 4, at.y + 4);
    assert!(!matches!(step(&c), Step::Forgot));
    // The scrim, the pointer's shape and the reader know of one dialog.
    press(&mut c, UNLOCK);
    let field = card(&c).find(&Hit::Input).unwrap().at;
    c.appearance_event(Event::Move(field.x + 20, field.y + 20));
    assert_eq!(c.cursor(), Cursor::Text);
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    let dialogs = tree
        .items
        .iter()
        .filter(|i| i.node.role() == accesskit::Role::Dialog);
    let names: Vec<_> = dialogs.filter_map(|i| i.node.label()).collect();
    assert_eq!(names, [web!("e2ee.unlock.title")]);
}

#[test]
fn leaving_the_page_drops_a_step_and_coming_back_asks_again() {
    let mut c = pane(status(true, false));
    press(&mut c, FORGOT);
    c.activate_setting(Target::Nav(Page::Language));
    assert!(matches!(step(&c), Step::Status) && c.encryption_card().is_none());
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
    assert!(matches!(step(&c), Step::Status) && !c.appearance.encryption.waiting());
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
    // A reader has it to write down, letter by letter if need be.
    let held = |c: &ChatScene| {
        let mut items = crate::accessibility::Snapshot::new(1., None, Some(c)).items;
        items.retain(|i| i.node.label() == Some(web!("e2ee.recovery.label")));
        assert_eq!(items.len(), 1);
        items.remove(0)
    };
    let field = held(&c);
    assert!(field.node.is_read_only() && field.typed.is_some());
    assert_eq!(field.node.value(), Some(PHRASE));
    let mut voice = stellarr_client::voice::fixture();
    voice.connected = true;
    voice.capture(Some(stellarr_client::voice::Source::Screen));
    c.voice = Some(voice);
    assert!(c.visible_code().is_none());
    c.draw(&mut Surface::recorder(1280, 800));
    // Nor is it read then, as what reads it may be in the share as well.
    let field = held(&c);
    assert!(field.typed.is_none() && field.node.value() != Some(PHRASE));
    let items = crate::accessibility::Snapshot::new(1., None, Some(&c)).items;
    let holds = |words: Option<&str>| words.is_some_and(|w| w.contains(&PHRASE[..8]));
    let holds = |i: &crate::accessibility::Item| {
        holds(i.node.value()) || holds(i.node.label()) || holds(i.node.description())
    };
    assert!(!items.iter().any(holds));
}

/// The password that was wrong says so itself.
#[test]
fn a_refused_password_is_told_of_its_field() {
    let mut c = replacing();
    let field = |c: &ChatScene| {
        let mut items = crate::accessibility::Snapshot::new(1., None, Some(c)).items;
        items.retain(|i| i.node.role() == accesskit::Role::PasswordInput);
        assert_eq!(items.len(), 1);
        items.remove(0).node
    };
    assert_eq!(field(&c).invalid(), None);
    answer(&mut c, Report::Error(WRONG_PASSWORD));
    let refused = field(&c);
    assert_eq!(refused.invalid(), Some(accesskit::Invalid::True));
    let words = crate::language::worker_message(WRONG_PASSWORD);
    assert!(refused.description().is_some_and(|d| d.ends_with(words)));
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
    assert!(card(&c).find(&Hit::Input).is_none());
    tap(&mut c, Hit::Saved);
    tap(&mut c, Hit::Submit);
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
    tap(&mut c, Hit::Saved);
    tap(&mut c, Hit::Submit);
    assert!(sent(&mut c).is_some() && c.appearance.encryption.waiting());
    c.appearance_event(Event::Key(Key::Escape));
    let e = &c.appearance.encryption;
    assert!(!e.waiting() && matches!(e.step, Step::Status) && !c.encryption_dirty());
    // A late status still refreshes the rows; the sheet closes as usual.
    answer(&mut c, Report::Status(Box::new(status(true, true))));
    assert!(c.appearance.encryption.status.as_ref().unwrap().has_key);
    c.appearance_event(Event::Key(Key::Escape));
    assert!(!c.appearance.open);
}

#[test]
fn a_short_windows_scrollbar_is_dragged() {
    let mut c = scene(1280, 400);
    answer(&mut c, Report::Status(Box::new(status(false, false))));
    press(&mut c, SET);
    answer(&mut c, code(None, false));
    let bar = |c: &ChatScene| card(c).bar(Scroller::Pane).expect("the dialog scrolls");
    c.appearance_event(Event::Scroll(-10_000));
    let r = bar(&c).thumb();
    let (x, y) = (r.x + 4, r.y + 2);
    for e in [Event::Move(x, y), Event::Down, Event::Move(x - 300, y + 10)] {
        c.appearance_event(e)
    }
    let after = bar(&c);
    assert!(after.at > 5 && (after.thumb().y - r.y - 10).abs() <= 1);
    // Let go beside the card, it is still the bar's.
    c.appearance_event(Event::Move(4, y + 10));
    c.appearance_event(Event::Up);
    assert!(c.encryption_card().is_some());
}

#[test]
fn every_dialog_fits_its_window() {
    for (w, h) in [(320, 700), (680, 400), (900, 700), (1280, 480), (1280, 800)] {
        let mut c = scene(w, h);
        answer(&mut c, Report::Status(Box::new(status(true, false))));
        fits(&c);
        for id in [UNLOCK, FORGOT] {
            press(&mut c, id);
            dialog_fits(&mut c, (w, h));
            c.appearance_event(Event::Key(Key::Escape));
        }
        press(&mut c, FORGOT);
        tap(&mut c, Hit::Submit);
        assert!(sent(&mut c).is_some());
        answer(&mut c, code(Some("ticket-4"), true));
        dialog_fits(&mut c, (w, h));
        c.draw(&mut Surface::recorder(w, h));
    }
}
/// The card is in the window, and every control of it can be reached whole
/// and apart from the others.
fn dialog_fits(c: &mut ChatScene, (w, h): (u32, u32)) {
    let whole = card(c);
    assert!(whole.at.x >= 0 && whole.at.y >= 0);
    assert!(
        whole.at.width <= w && whole.at.height <= h,
        "{:?}",
        whole.at
    );
    for k in 0..whole.stops.len() {
        assert!(c.encryption_focus(k));
        let card = card(c);
        let room = |scrolls| if scrolls { card.view } else { card.at };
        let stop = &card.stops[k];
        let (r, room_here) = (stop.at, room(stop.scrolls));
        assert!(
            r.y >= room_here.y && foot(r) <= foot(room_here),
            "{r:?} leaves {room_here:?}"
        );
        for other in card.stops.iter().filter(|o| o.hit != stop.hit) {
            let seen = other.at.intersection(room(other.scrolls));
            let both = seen.and_then(|seen| seen.intersection(r));
            assert!(both.is_none(), "{:?} overlaps {:?}", stop.hit, other.hit);
        }
    }
}

/// The boxes of the web's dialogs, from its style sheets.
#[test]
fn the_dialogs_have_the_webs_measures() {
    let mut c = pane(status(true, false));
    c.resize(1440, 900);
    press(&mut c, UNLOCK);
    let shown = card(&c);
    // The head with two lines of detail, a field of 26.6 and 46.4 px, the
    // link of 20.8 and the answers' 90: 317.4 px from 291.3 on.
    assert_eq!((shown.at.width, shown.at.height), (448, 318));
    assert_eq!(shown.find(&Hit::Input).unwrap().at.width, 398);
    // The answers are alike but for the border "Anuluj" has.
    let wide = |hit| shown.find(&hit).unwrap().at.width;
    assert_eq!((wide(Hit::Cancel), wide(Hit::Submit)), (194, 192));
    // For a finger its letters are 16 px, which is 3.2 px more.
    let high = shown.find(&Hit::Input).unwrap().at.height;
    c.pointer_coarse(true);
    let large = card(&c).find(&Hit::Input).unwrap().at.height;
    assert!((3..=4).contains(&(large - high)), "{high} {large}");
    let mut old = status(true, false);
    old.migration = true;
    let mut c = pane(old);
    press(&mut c, UNLOCK);
    let pin = |c: &ChatScene| card(c).find(&Hit::Input).unwrap().at;
    assert_eq!((pin(&c).width, pin(&c).height), (312, 52));
    c.resize(390, 844);
    assert_eq!((pin(&c).width, pin(&c).height), (288, 48));
    assert_eq!(card(&c).at, Rect::new(0, 0, 390, 844));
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
        shots.push(("forgot", picture(&c, w, h)));
        tap(&mut c, Hit::Submit);
        sent(&mut c);
        answer(&mut c, code(Some("ticket-6"), true));
        tap(&mut c, Hit::Saved);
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
        c.encryption_pane(&mut p);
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

/// The dialog of a new code, saved and sent with the password "hunter2".
fn replacing() -> ChatScene {
    let mut c = pane(status(true, true));
    press(&mut c, CHANGE);
    assert!(sent(&mut c).is_some());
    answer(&mut c, code(Some("ticket-1"), false));
    tap(&mut c, Hit::Saved);
    tap(&mut c, Hit::Input);
    type_in(&mut c, "hunter2");
    tap(&mut c, Hit::Submit);
    assert!(matches!(sent(&mut c), Some(Task::Replace(..))));
    c
}
fn app_code() -> SecurityTold {
    let app = stellarr_client::Way {
        kind: stellarr_client::WayKind::App,
        name: "Telefon".into(),
        address: None,
    };
    SecurityTold::Ways(vec![app], false)
}

#[test]
fn new_keys_ask_for_a_fresh_proof_over_their_dialog() {
    let mut c = replacing();
    answer(&mut c, Report::Proof(true));
    assert!(c.security_waiting());
    assert_eq!(c.security_told(app_code()), None);
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&c));
    assert_eq!(tree.items[0].node.label(), Some(web!("auth.mfa.totpTitle")));
    // Typing goes to the step, and its last digit sends the code.
    c.appearance_event(Event::Text("123456".into()));
    assert!(matches!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Verify(0, ..)))
    ));
    answer(&mut c, Report::Proof(false));
    assert!(!c.security_waiting() && card(&c).says(web!("e2ee.setup.working")));
    // The proof was good and the password was not: said on a new session's
    // scene, with the code and what was typed still there.
    answer(&mut c, Report::Error(WRONG_PASSWORD));
    let mut next = ChatScene::connected(
        1280,
        800,
        "Klub".into(),
        "Ada".into(),
        vec!["ogólny".into()],
    );
    next.adopt_security(&mut c);
    next.take_action();
    assert!(next.appearance.open && card(&next).says(WRONG_PASSWORD));
    tap(&mut next, Hit::Submit);
    let task = Task::Replace("ticket-1".into(), Secret::new("hunter2".into()));
    assert_eq!(sent(&mut next), Some(task));
}

#[test]
fn a_proof_that_is_not_given_says_what_is_missing() {
    let mut c = replacing();
    answer(&mut c, Report::Proof(true));
    c.security_told(app_code());
    c.appearance_event(Event::Key(Key::Escape));
    assert_eq!(c.take_action(), Some(Action::Ceremony(Ceremony::Cancel)));
    answer(&mut c, Report::Proof(false));
    answer(&mut c, Report::Error(SECOND_STEP));
    assert!(card(&c).says(SECOND_STEP));
    // A dialog that was closed meanwhile waits for no proof.
    let mut c = replacing();
    c.appearance_event(Event::Key(Key::Escape));
    assert!(matches!(step(&c), Step::Status));
    answer(&mut c, Report::Proof(true));
    assert_eq!(c.security_told(app_code()), Some(Ceremony::Cancel));
    answer(&mut c, Report::Proof(false));
    assert!(!c.security_waiting());
}
