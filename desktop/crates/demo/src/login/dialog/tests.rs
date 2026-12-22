use super::super::tests::{choose, click, ids, key, way};
use super::*;
use stellarr_client::{Enrollment, WayKind};

fn dialog(w: u32, h: u32) -> Login {
    Login::dialog(Screen::of(w, h), "maja", None)
}
/// Every step the settings can come to, each as full as it gets.
fn steps(w: u32, h: u32) -> Vec<(&'static str, Login)> {
    let open = |name, fill: fn(&mut Login)| {
        let mut login = dialog(w, h);
        fill(&mut login);
        (name, login)
    };
    let ways = || {
        vec![
            way(WayKind::App, "Telefon"),
            way(WayKind::App, "Tablet"),
            way(WayKind::Email, "maja@example.test"),
            way(WayKind::Recovery, ""),
        ]
    };
    let mut all = vec![
        open("password", |l| {
            l.ask_password(Some("Hasło się nie zgadza."))
        }),
        open("provider", |l| {
            l.ask_provider(vec!["Forgejo".into(), "Keycloak".into()])
        }),
        open("no-provider", |l| l.ask_provider(Vec::new())),
        open("browser", |l| l.wait_for_browser(None)),
        open("link", |l| l.wait_for_browser(Some("Keycloak".into()))),
        open("preparing", |l| {
            l.enrollment(choose(true, true));
        }),
        open("app", |l| {
            l.enrollment(choose(true, true));
            l.trusted_device(14, false);
            l.enrollment(key());
        }),
        open("passkey", |l| {
            l.begin_with(PASSKEY);
            l.enrollment(choose(true, true));
        }),
        open("mail", |l| {
            l.begin_with(MAIL);
            l.enrollment(choose(true, true));
            l.trusted_device(14, false);
            l.mailed(true, 60);
        }),
        open("address", |l| {
            l.enrollment(choose(true, true));
            l.enrollment(Enrollment::Key("https://chat.example.test".into()));
        }),
        open("codes", |l| {
            let code = || Secret::new("EXAMPLE-EXAMPLE-EXAMPLE-EXAMPLE".into());
            l.enrollment(Enrollment::Save((0..10).map(|_| code()).collect()));
        }),
    ];
    for i in 0..4 {
        let mut login = dialog(w, h);
        login.challenge_with_key(ways());
        login.choose(i);
        all.push(("challenge", login));
    }
    all
}

#[test]
fn every_step_fits_its_card_at_web_widths_in_three_languages() {
    use language::Locale::*;
    for locale in [Pl, En, De] {
        language::sign_in(locale);
        for (w, h) in [(320, 300), (390, 844), (680, 760), (768, 900), (1440, 900)] {
            for (name, mut login) in steps(w, h) {
                let card = login.sheet().card;
                let at = card.at;
                assert!(!card.title.is_empty(), "{name} has no title");
                assert!(at.x >= 0 && at.x + at.width as i32 <= w as i32, "{name}");
                assert!(at.y >= 0 && foot(at) <= h as i32, "{name} {at:?}");
                for id in ids(&login) {
                    login.reveal(id);
                    let r = login.rect(id).unwrap();
                    let inside = r.x >= at.x && r.x + r.width as i32 <= at.x + at.width as i32;
                    assert!(inside, "{name} {w} {id:?} {r:?} {at:?}");
                    // What the page scrolls stays under the head.
                    let view = login.sheet().card.view;
                    let shown = r.y >= view.y && foot(r) <= foot(view);
                    assert!(id == Id::Close || shown, "{name} {w}x{h} {id:?} {r:?}");
                }
            }
        }
    }
    language::sign_in(Pl);
}

#[test]
fn a_step_is_a_card_in_the_window_and_the_whole_of_a_phone() {
    for (name, login) in steps(1440, 1200) {
        let card = login.sheet().card;
        assert_eq!((card.at.x, card.at.width), (480, 480), "{name}");
        assert_eq!(card.max, 0, "{name} has the room it wants");
        let (over, under) = (card.at.y, 1200 - foot(card.at));
        assert!((over - under).abs() <= 1, "{name} {:?}", card.at);
    }
    for (name, login) in steps(390, 844) {
        let at = login.sheet().card.at;
        assert_eq!((at.x, at.width), (0, 390), "{name}");
    }
}

#[test]
fn a_short_window_scrolls_the_page_under_the_head() {
    let mut login = dialog(1280, 420);
    login.enrollment(choose(true, true));
    login.enrollment(key());
    let before = login.sheet();
    assert!(before.card.max > 0 && before.card.at.y >= 0);
    let cross = login.rect(Id::Close).unwrap();
    let copy = login.rect(Id::Copy).unwrap();
    // The pointer cannot reach what is scrolled out of the card.
    let below = login.rect(Id::Way(MAIL)).unwrap();
    let point = |login: &mut Login, r: Rect| {
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        login.dialog_event(&Event::Move(x, y));
        login.hovered()
    };
    assert!(below.y > foot(before.card.view));
    assert_eq!(point(&mut login, below), None);
    login.dialog_event(&Event::Scroll(60));
    assert_eq!(login.rect(Id::Copy).unwrap().y, copy.y - 60);
    assert_eq!(login.rect(Id::Close).unwrap(), cross);
    login.dialog_event(&Event::Scroll(10_000));
    assert!(foot(login.rect(Id::Cancel).unwrap()) <= foot(before.card.view));
    assert_eq!(point(&mut login, cross), Some(Id::Close));
    // Tab brings what it comes to back into view.
    for _ in 0..20 {
        login.dialog_event(&Event::Tab { reverse: false });
        let id = login.focus.focused.unwrap();
        let r = login.rect(id).unwrap();
        let view = login.sheet().card.view;
        assert!(id == Id::Close || (r.y >= view.y && foot(r) <= foot(view)));
    }
}

#[test]
fn a_step_opens_with_the_keyboard_on_its_field_or_on_the_cross() {
    let opened = |fill: fn(&mut Login)| {
        let mut login = dialog(1280, 800);
        fill(&mut login);
        login.opened(true);
        login.focus.focused
    };
    let cross = Some(Id::Close);
    assert_eq!(opened(|l| l.wait_for_browser(None)), cross);
    assert_eq!(opened(|l| l.ask_provider(vec!["Forgejo".into()])), cross);
    let making = |l: &mut Login| {
        l.enrollment(choose(true, true));
    };
    assert_eq!(opened(making), cross);
    let password = Some(Id::Field(Field::Password));
    assert_eq!(opened(|l| l.ask_password(None)), password);
    // One more Enter must not throw the codes away.
    let codes = |l: &mut Login| {
        l.enrollment(Enrollment::Save(vec![Secret::new("EXAMPLE".into())]));
    };
    assert_eq!(opened(codes), None);
}

#[test]
fn a_provider_that_did_not_confirm_is_asked_again() {
    let mut login = dialog(1280, 800);
    login.ask_provider(vec!["Forgejo".into()]);
    let foot = |l: &Login| super::foot(l.sheet().card.at);
    let before = foot(&login);
    let pressed = click(&mut login, Id::Provider(0));
    let provider =
        |a: Option<LoginAction>| matches!(a, Some(LoginAction::Enroll(Enroll::Provider(0))));
    assert!(provider(pressed) && login.busy);
    login.wait_for_browser(None);
    // The worker asks once more and says why.
    login.ask_provider(vec!["Forgejo".into()]);
    login.challenge_message("Zalogowano na inne konto.");
    assert!(!login.busy && login.problem.is_some());
    assert!(foot(&login) > before, "no room for the words");
    let words = login.reading(false).1;
    assert!(words.iter().any(|w| w.words == "Zalogowano na inne konto."));
    assert!(provider(click(&mut login, Id::Provider(0))));
    assert!(login.problem.is_none());
}

#[test]
fn a_key_is_broken_between_its_groups() {
    let groups = ["DEMO", "EXAM", "PLEO", "NLYX", "DE"];
    let wide = |text| stellarr_ui::text::mono::width_tracked(text, 13, 40);
    let lines = |text| pen::key_lines(&groups, wide(text));
    assert_eq!(lines("DEMO EXAM PLE"), ["DEMO EXAM", "PLEO NLYX", "DE"]);
    assert_eq!(lines("DEMO EXAM PLEO NLYX DE").len(), 1);
    // Nothing is lost where not even one fits.
    assert_eq!(lines("D"), groups);
}

#[test]
fn a_key_can_be_copied_while_its_code_is_checked() {
    let mut login = dialog(390, 844);
    login.enrollment(choose(true, true));
    login.enrollment(key());
    let at = |l: &Login, id| l.rect(id).unwrap();
    let copy = at(&login, Id::Copy);
    click(&mut login, Id::Field(Field::Code));
    login.event(Event::Text("123456".into()));
    assert!(click(&mut login, Id::Submit).is_some() && login.busy);
    // Only what does not touch the request.
    let left = ids(&login);
    assert!(left.contains(&Id::Copy) && !left.contains(&Id::Submit));
    assert_eq!(at(&login, Id::Copy), copy);
    let copied = click(&mut login, Id::Copy);
    assert!(matches!(copied, Some(LoginAction::Copy(_))) && login.busy);
}

/// A window that lost the keyboard forgets where the pointer was, and may get
/// a press before it hears of it again.
#[test]
fn a_press_on_the_way_back_to_the_window_keeps_the_dialog() {
    let mut login = dialog(1280, 800);
    let code = || Secret::new("EXAMPLE-EXAMPLE-EXAMPLE-EXAMPLE".into());
    login.enrollment(Enrollment::Save((0..10).map(|_| code()).collect()));
    let press = |login: &mut Login| {
        assert!(login.dialog_event(&Event::Down).is_none());
        login.dialog_event(&Event::Up)
    };
    login.dialog_event(&Event::Move(640, 400));
    login.dialog_event(&Event::Blur);
    assert!(press(&mut login).is_none());
    assert!(login.shows_codes());
    // Beside the card it still gives up.
    login.dialog_event(&Event::Move(4, 4));
    assert!(matches!(press(&mut login), Some(LoginAction::Cancel)));
}

#[test]
fn escape_goes_from_the_passkey_back_to_its_step_and_then_out() {
    let mut login = dialog(1280, 800);
    login.begin_with(PASSKEY);
    login.enrollment(choose(false, true));
    let made = click(&mut login, Id::Submit);
    assert!(matches!(made, Some(LoginAction::Enroll(Enroll::Passkey))));
    login.enrollment(Enrollment::Key("https://chat.example.test".into()));
    let escape = Event::Key(Key::Escape);
    let back = login.dialog_event(&escape);
    assert!(matches!(back, Some(LoginAction::Enroll(Enroll::Cancel))));
    // The worker answers it; the step stands again for another try.
    login.challenge_message("Nie użyto klucza dostępu.");
    assert_eq!(login.page, Page::Enroll);
    assert!(ids(&login).contains(&Id::Submit));
    let out = login.dialog_event(&escape);
    assert!(matches!(out, Some(LoginAction::Cancel)));
}

#[test]
fn a_new_step_is_named_as_the_web_names_it() {
    let mut login = dialog(1280, 800);
    assert_eq!(login.method_name(), None, "nothing is set up");
    for (way, name) in [
        (APP, web!("auth.enroll.totpName")),
        (PASSKEY, web!("auth.enroll.passkeyName")),
        (MAIL, web!("auth.enroll.emailName")),
    ] {
        login.begin_with(way);
        login.enrollment(choose(true, true));
        assert_eq!(login.method_name().as_deref(), Some(name));
    }
    login.set(Field::Method, "  Telefon ");
    assert_eq!(login.method_name().as_deref(), Some("Telefon"));
}
