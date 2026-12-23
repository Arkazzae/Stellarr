use super::*;
use stellarr_client::social::Secret;

pub(super) fn way(kind: WayKind, name: &str) -> Way {
    Way {
        kind,
        name: name.into(),
        address: (kind == WayKind::Email).then(|| "a***@example.test".into()),
    }
}
pub(super) fn ids(login: &Login) -> Vec<Id> {
    login.hits().into_iter().map(|h| h.id).collect()
}
pub(super) fn click(login: &mut Login, id: Id) -> Option<LoginAction> {
    login.reveal(id);
    let r = login
        .rect(id)
        .unwrap_or_else(|| panic!("{id:?} not on {:?}", login.page));
    login.event(Event::Move(r.x + 1, r.y + 2));
    login.event(Event::Down);
    login.event(Event::Up)
}
/// Whether `id` does not answer a click.
fn click_off(login: &mut Login, id: Id) -> bool {
    !ids(login).contains(&id) && login.activate(id).is_none()
}
fn type_in(login: &mut Login, f: Field, text: &str) {
    click(login, Id::Field(f));
    login.event(Event::Key(Key::End));
    login.event(Event::Text(text.into()));
}
fn facts(name: &str, setup: bool, passkey: bool) -> Facts {
    Facts {
        name: name.into(),
        setup,
        providers: Vec::new(),
        passkey,
        older: None,
    }
}
fn provider(id: &str, name: &str, sign_up: bool) -> entry::SignInProvider {
    entry::SignInProvider {
        id: id.into(),
        name: name.into(),
        login: if id == "default" {
            "/api/auth/oidc/login".into()
        } else {
            format!("/api/auth/oidc/{id}/login")
        },
        sign_up,
    }
}
fn older_than_the_app() -> Facts {
    Facts {
        older: stellarr_client::age::Version::read("0.6.1"),
        ..facts("Nocna ekipa", false, false)
    }
}
/// An instance with three providers, two of which may make accounts.
fn with_providers(name: &str, passkey: bool) -> Facts {
    Facts {
        providers: vec![
            provider("default", "Firma", true),
            provider("work", "Praca", false),
            provider("lab", "Laboratorium", true),
        ],
        ..facts(name, false, passkey)
    }
}
/// The sign-in page once the instance said what it offers.
fn probed(w: u32, h: u32, facts: Facts) -> Login {
    let mut login = Login::new(w, h, "https://example.test".into());
    assert!(login.start().is_some());
    login.recovery(Recovery::Instance(facts));
    login
}
/// The ways in under the form, with what a screen reader says for each.
fn alternatives(login: &Login) -> Vec<(Id, String)> {
    login
        .hits()
        .into_iter()
        .filter(|h| matches!(h.id, Id::Passkey | Id::Provider(_)))
        .map(|h| (h.id, h.label))
        .collect()
}
fn preview() -> Preview {
    Preview {
        server: "Nocna ekipa".into(),
        description: "Gramy w piątki.".into(),
        channel: Some("ogólny".into()),
        inviter: "Ola".into(),
        color: "oklch(0.58 0.14 264)".into(),
        expires: Some("2027-01-31T12:00:00Z".into()),
    }
}
pub(super) fn choose(email: bool, passkey: bool) -> Enrollment {
    Enrollment::Choose {
        email,
        passkey,
        recovery: false,
        account: String::new(),
    }
}
const KEY: &str = "DEMOEXAMPLEONLYXDEMOEXAMPLEONLYX";
/// The key and QR code the server's otpauth address gives.
pub(super) fn key() -> Enrollment {
    let address = format!(
        "otpauth://totp/Stellarr%3Amaja?secret={KEY}&issuer=Stellarr&algorithm=SHA1&digits=6&period=30"
    );
    Enrollment::Enter(
        Secret::new(KEY.into()),
        stellarr_client::Qr::otpauth(&address, KEY),
    )
}
fn offline() -> String {
    language::worker_message(stellarr_client::NETWORK).to_owned()
}
fn refused(raw: &'static str) -> String {
    language::worker_message(raw).to_owned()
}
/// A sign-in that went out and waits for its answer.
pub(super) fn signing_in(w: u32, h: u32) -> Login {
    let mut login = Login::new(w, h, "https://example.test".into());
    type_in(&mut login, Field::Identifier, "qa");
    type_in(&mut login, Field::Password, "secret password");
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect {
            access: Access::Password,
            ..
        })
    ));
    login
}

#[test]
fn instance_page_leads_to_sign_in_and_back() {
    let mut login = Login::new(320, 300, String::new());
    assert_eq!(login.page, Page::Instance);
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Origin)));
    assert!(login.event(Event::Key(Key::Enter)).is_none());
    assert!(matches!(login.problem, Some((Some(Field::Origin), _))));
    login.event(Event::Text("chat.example.test/".into()));
    assert!(login.problem.is_none());
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect { access: Access::Restore, origin, .. }) if origin == "https://chat.example.test"
    ));
    login.recovery(Recovery::Instance(facts("Stellarr", false, true)));
    assert_eq!(login.page, Page::SignIn);
    assert_eq!(login.origin, "https://chat.example.test");
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Identifier)));
    click(&mut login, Id::Change);
    assert_eq!(login.page, Page::Instance);
    assert_eq!(login.value(Field::Origin), "https://chat.example.test");
}

#[test]
fn a_step_is_set_up_by_any_way_and_ends_with_saved_codes() {
    let mut login = signing_in(320, 300);
    // It opens on the app, whose key is asked for at once.
    assert!(matches!(
        login.enrollment(choose(true, true)),
        Some(LoginAction::Enroll(Enroll::Start { email: false }))
    ));
    assert_eq!(login.page, Page::Enroll);
    assert_eq!(ids(&login), [Id::Way(1), Id::Way(2), Id::Cancel]);
    // The key comes while another way is read, and waits there.
    assert!(click(&mut login, Id::Way(2)).is_none());
    login.enrollment(key());
    let code = Id::Field(Field::Code);
    assert!(!ids(&login).contains(&code), "nothing was mailed yet");
    assert!(login.event(Event::Key(Key::Enter)).is_none());
    assert!(matches!(
        click(&mut login, Id::Send),
        Some(LoginAction::Enroll(Enroll::Start { email: true }))
    ));
    login.mailed(true, 60);
    // The button that was pressed counts down now, and Tab goes on from it.
    assert_eq!(login.focus.focused, None);
    login.event(Event::Tab { reverse: false });
    assert_eq!(login.focus.focused, Some(code));
    assert!(click_off(&mut login, Id::Send), "not before the time is up");
    // Six digits are not sent by themselves: the box under them may follow.
    login.trusted_device(14, false);
    click(&mut login, code);
    assert!(login.event(Event::Text("123456".into())).is_none());
    let order = ids(&login);
    let at = |id: Id| order.iter().position(|&i| i == id).unwrap();
    assert!(at(code) < at(Id::Remember) && at(Id::Remember) < at(Id::Submit));
    assert!(
        matches!(click(&mut login, Id::Submit), Some(LoginAction::Verify(1, code)) if code == "123456")
    );
    login.challenge_message("Ten kod nie pasuje albo już wygasł.");
    // The code stays to be put right, as the web keeps it here.
    assert_eq!(login.value(Field::Code), "123456");
    assert_eq!(login.focus.focused, Some(code));
    // Back at the app there is a new key, as on the web.
    assert!(matches!(
        click(&mut login, Id::Way(0)),
        Some(LoginAction::Enroll(Enroll::Start { email: false }))
    ));
    assert!(!ids(&login).contains(&Id::Copy));
    login.enrollment(key());
    assert!(
        matches!(click(&mut login, Id::Copy), Some(LoginAction::Copy(key)) if key.reveal() == KEY)
    );
    click(&mut login, code);
    login.event(Event::Text("654321".into()));
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Verify(0, _))
    ));
    login.enrollment(Enrollment::Save(vec![Secret::new("A".repeat(31)); 10]));
    assert_eq!(login.page, Page::Codes);
    assert!(login.event(Event::Key(Key::Escape)).is_none());
    assert!(!ids(&login).contains(&Id::Submit), "not before the tick");
    assert!(login.event(Event::Key(Key::Enter)).is_none());
    assert_eq!(login.focus.focused, Some(Id::Saved));
    login.event(Event::Key(Key::Enter));
    assert!(!login.saved, "a box takes Space");
    login.event(Event::Text(" ".into()));
    assert!(matches!(
        click(&mut login, Id::Submit),
        Some(LoginAction::Enroll(Enroll::Acknowledge))
    ));
    login.error("");
    assert!(login.codes.is_empty() && login.page == Page::SignIn);
}

#[test]
fn a_key_that_was_not_made_can_be_asked_for_again() {
    let mut login = signing_in(320, 640);
    login.enrollment(choose(false, false));
    login.challenge_message("Nie udało się potwierdzić. Spróbuj ponownie.");
    assert!(login.problem.is_some());
    assert!(matches!(
        click(&mut login, Id::Submit),
        Some(LoginAction::Enroll(Enroll::Start { email: false }))
    ));
    assert!(login.problem.is_none() && !ids(&login).contains(&Id::Submit));
}

#[test]
fn challenge_routes_email_and_recovery_and_clears_code() {
    let mut login = signing_in(320, 300);
    login.challenge(vec![
        way(WayKind::Email, "Work"),
        way(WayKind::Recovery, ""),
    ]);
    assert_eq!(login.page, Page::Challenge);
    // A mailed code is asked for before it can be typed.
    assert_eq!(login.focus.focused, None);
    assert!(matches!(
        click(&mut login, Id::Send),
        Some(LoginAction::SendEmail(0))
    ));
    login.mailed(true, 0);
    assert!(login.problem.is_none());
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Code)));
    assert!(
        matches!(login.event(Event::Text("12-34 56".into())), Some(LoginAction::Verify(0, code)) if code == "123456")
    );
    assert!(login.busy);
    login.challenge_message("Ten kod nie pasuje albo już wygasł.");
    assert!(login.value(Field::Code).is_empty());
    click(&mut login, Id::Way(1));
    assert!(login.code_is_text());
    login.event(Event::Text("abcd-1234".into()));
    assert!(
        matches!(login.event(Event::Key(Key::Enter)), Some(LoginAction::Verify(1, code)) if code == "abcd-1234")
    );
    assert!(matches!(
        login.event(Event::Key(Key::Escape)),
        Some(LoginAction::Cancel)
    ));
    assert!(login.ways.is_empty() && login.value(Field::Code).is_empty());
    assert_eq!(login.page, Page::SignIn);
}

#[test]
fn another_mail_waits_and_the_button_counts_down() {
    use stellarr_ui::motion::Reduce;
    let mut login = signing_in(680, 900);
    login.challenge(vec![
        way(WayKind::Email, "Work"),
        way(WayKind::Recovery, ""),
    ]);
    let mut s = Surface::new(680, 900);
    let mut frame = |login: &Login, at| {
        s.frame(at, Reduce::Setting);
        login.draw(&mut s, &DeviceTheme::default());
        s.next_frame()
    };
    assert_eq!(frame(&login, 1000), None);
    // Asked for too soon after one sent from elsewhere. Nothing counts down:
    // the button can be pressed again, as on the web.
    click(&mut login, Id::Send);
    login.mailed(false, 45);
    assert!(login.problem.as_ref().unwrap().1.contains("45"));
    assert!(!login.mailed && ids(&login).contains(&Id::Send));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Code)));
    frame(&login, 1400);
    assert_eq!(frame(&login, 1900), None);
    click(&mut login, Id::Send);
    assert!(login.problem.is_none());
    login.mailed(true, 45);
    assert!(!login.busy && !ids(&login).contains(&Id::Send));
    assert!(login.activate(Id::Send).is_none());
    let next = frame(&login, 2000).expect("the seconds go on");
    assert!((2001..=3000).contains(&next), "{next}");
    login.until = Some(Instant::now());
    assert!(ids(&login).contains(&Id::Send));
    assert_eq!(frame(&login, 3000), None);
}

#[test]
fn a_step_can_be_used_while_its_code_is_mailed() {
    let mut login = signing_in(680, 900);
    login.challenge(vec![
        way(WayKind::Email, "Work"),
        way(WayKind::Recovery, ""),
    ]);
    assert!(click(&mut login, Id::Send).is_some());
    // One press is one mail.
    assert!(!login.busy && click(&mut login, Id::Send).is_none());
    // A code that came quickly, or from an earlier mail, goes out at once.
    click(&mut login, Id::Field(Field::Code));
    let sent = login.event(Event::Text("123456".into()));
    assert!(matches!(sent, Some(LoginAction::Verify(0, _))));
    // The mail's answer comes first and does not end the wait for the code's.
    login.mailed(true, 60);
    assert!(login.busy && login.mailed);
    login.challenge_message("Ten kod nie pasuje albo już wygasł.");
    assert!(!login.busy && login.value(Field::Code).is_empty());
}

#[test]
fn the_code_stays_in_sight_in_a_low_window() {
    let mut login = signing_in(1024, 300);
    login.challenge(vec![way(WayKind::App, "Telefon")]);
    login.trusted_device(14, false);
    let code = login.rect(Id::Field(Field::Code)).unwrap();
    assert!(
        code.y >= 0 && code.y + code.height as i32 <= 300,
        "{code:?}"
    );
    // Tab takes the page along, and a press where it shows moves nothing.
    login.event(Event::Tab { reverse: true });
    let tick = login.rect(Id::Remember).unwrap();
    assert!(
        tick.y >= 0 && tick.y + tick.height as i32 <= 300,
        "{tick:?}"
    );
    let at = login.scroll;
    click(&mut login, Id::Remember);
    assert_eq!(login.scroll, at);
}

#[test]
fn the_step_says_whom_it_is_for_and_leads_back() {
    let mut login = signing_in(680, 900);
    login.challenge(vec![way(WayKind::App, "Phone"), way(WayKind::Recovery, "")]);
    login.trusted_device(14, false);
    login.asked(Someone {
        username: "maja".into(),
        display_name: "Maja Nowak".into(),
        avatar_color: "oklch(0.58 0.14 30)".into(),
    });
    let order = ids(&login);
    assert_eq!(order.iter().filter(|&&id| id == Id::Cancel).count(), 1);
    assert_eq!(order[0], Id::Cancel);
    assert_eq!(login.hits()[0].label, web!("auth.mfa.notMe"));
    assert!(matches!(
        click(&mut login, Id::Cancel),
        Some(LoginAction::Cancel)
    ));
    assert!(login.page == Page::SignIn && login.someone.is_none());
}

#[test]
fn several_apps_share_one_way_and_are_picked_from_a_list() {
    let mut login = signing_in(680, 900);
    login.challenge(vec![
        way(WayKind::App, "Telefon"),
        way(WayKind::App, "Tablet"),
        way(WayKind::Recovery, ""),
    ]);
    assert_eq!(
        ids(&login),
        [
            Id::Apps,
            Id::Field(Field::Code),
            Id::Submit,
            Id::Way(2),
            Id::Cancel
        ]
    );
    login.event(Event::Tab { reverse: true });
    assert_eq!(login.focus.focused, Some(Id::Apps));
    for key in [Key::Enter, Key::Down, Key::Enter] {
        assert!(login.event(Event::Key(key)).is_none());
    }
    assert!(!login.apps.is_open());
    assert_eq!(login.way, 1);
    // Escape closes the list and not the step.
    click(&mut login, Id::Apps);
    assert!(login.apps.is_open());
    assert!(login.event(Event::Key(Key::Escape)).is_none());
    assert!(!login.apps.is_open() && login.page == Page::Challenge);
    click(&mut login, Id::Field(Field::Code));
    assert!(matches!(
        login.event(Event::Text("123456".into())),
        Some(LoginAction::Verify(1, _))
    ));
}

#[test]
fn wrong_mfa_code_keeps_the_step_and_empties_the_cells() {
    let mut login = signing_in(680, 900);
    login.challenge(vec![way(WayKind::App, "Phone"), way(WayKind::Recovery, "")]);
    login.event(Event::Text("111111".into()));
    assert!(login.busy);
    login.challenge_message("Ten kod nie pasuje albo już wygasł.");
    assert_eq!(login.page, Page::Challenge);
    assert!(!login.busy && login.value(Field::Code).is_empty());
    assert!(login.problem.is_some() && login.invalid(Field::Code));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Code)));
    login.event(Event::Key(Key::Backspace));
    assert!(
        matches!(login.event(Event::Text("222222".into())), Some(LoginAction::Verify(0, code)) if code == "222222")
    );
}

#[test]
fn late_answers_after_going_back_are_ignored() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    click(&mut login, Id::Forgot);
    type_in(&mut login, Field::Email, "qa@example.test");
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect {
            access: Access::Forgot { .. },
            ..
        })
    ));
    assert!(matches!(
        login.event(Event::Key(Key::Escape)),
        Some(LoginAction::Cancel)
    ));
    login.recovery(Recovery::Requested);
    assert_eq!(login.page, Page::Forgot);
    assert!(!login.busy);

    let mut login = signing_in(320, 640);
    assert!(matches!(
        login.event(Event::Key(Key::Escape)),
        Some(LoginAction::Cancel)
    ));
    login.challenge(vec![way(WayKind::Recovery, "")]);
    login.enrollment(choose(false, false));
    login.recovery(Recovery::Reset);
    assert_eq!(login.page, Page::SignIn);
    assert!(login.ways.is_empty() && login.making.is_none());
    // Settings open a fresh overlay for the step and must still get it.
    let mut overlay = Login::new(320, 640, String::new());
    overlay.challenge(vec![way(WayKind::Recovery, "")]);
    assert_eq!(overlay.page, Page::Challenge);
}

#[test]
fn a_passkey_is_used_only_after_its_address_was_shown() {
    let origin = "https://chat.example";
    let mut login = probed(320, 300, facts("Nocna ekipa", false, true));
    type_in(&mut login, Field::Password, "unused");
    assert!(
        matches!(click(&mut login, Id::Passkey), Some(LoginAction::Connect { access: Access::Passkey, password, .. }) if password.is_empty())
    );
    login.enrollment(Enrollment::Key(origin.into()));
    assert_eq!(login.page, Page::Key);
    assert!(matches!(
        click(&mut login, Id::Submit),
        Some(LoginAction::Enroll(Enroll::UseKey(_)))
    ));
    // Given up, the sign-in is over; refused, the form says so.
    login.error("Ten klucz dostępu nie został przyjęty.");
    assert!(login.page == Page::SignIn && login.problem.is_some());
    click(&mut login, Id::Passkey);
    login.enrollment(Enrollment::Key(origin.into()));
    assert!(matches!(
        click(&mut login, Id::Cancel),
        Some(LoginAction::Cancel)
    ));
    assert_eq!(login.page, Page::SignIn);
}

#[test]
fn a_key_that_was_not_used_keeps_its_page_for_another_try() {
    let mut login = signing_in(320, 640);
    login.challenge_with_key(vec![way(WayKind::Recovery, "")]);
    click(&mut login, Id::Submit);
    login.enrollment(Enrollment::Key("https://chat.example".into()));
    let with_pin = cfg!(any(target_os = "linux", target_os = "macos"));
    let used = |action| match action {
        Some(LoginAction::Enroll(Enroll::UseKey(pin))) => pin.reveal().to_owned(),
        _ => panic!("the key is used"),
    };
    for _ in 0..2 {
        let pin = if with_pin { "2580" } else { "" };
        if with_pin {
            type_in(&mut login, Field::Pin, pin);
        }
        assert_eq!(used(click(&mut login, Id::Submit)), pin);
        // The key has it now; a second press says nothing more.
        assert!(login.event(Event::Key(Key::Enter)).is_none());
        login.enrollment(Enrollment::Again("Wymagany PIN klucza FIDO2."));
        assert!(login.page == Page::Key && login.problem.is_some());
        // The PIN is typed anew, not sent again by one more press.
        assert!(login.value(Field::Pin).is_empty());
        let pin = with_pin.then_some(Id::Field(Field::Pin));
        assert_eq!(login.focus.focused, pin);
    }
    // Given up, it is not brought back by an answer on its way.
    login.event(Event::Key(Key::Escape));
    login.enrollment(Enrollment::Again("Wymagany PIN klucza FIDO2."));
    assert!(login.problem.is_none());
    login.challenge_message("Nie użyto klucza dostępu.");
    assert_eq!(login.page, Page::Challenge);
}

#[test]
fn all_a_security_key_may_say_is_translated() {
    let own = [
        include_str!("../../../client/src/auth/passkey/ctap.rs"),
        include_str!("../../../client/src/auth/passkey/ctap/pin.rs"),
    ];
    let mut said = 0;
    for source in own {
        for words in source.split('"').skip(1).step_by(2) {
            if !words.ends_with('.') || !words.contains(' ') {
                continue;
            }
            said += 1;
            let words: &'static str = Box::leak(words.to_owned().into());
            for locale in [language::Locale::En, language::Locale::De] {
                language::sign_in(locale);
                assert_ne!(language::worker_message(words), words);
            }
        }
    }
    language::sign_in(language::Locale::Pl);
    assert!(said > 25, "{said} found");
}

#[test]
fn a_second_step_opens_on_the_passkey_and_comes_back_from_it() {
    let origin = "https://chat.example";
    let mut login = signing_in(320, 640);
    login.challenge_with_key(vec![way(WayKind::App, "Phone"), way(WayKind::Recovery, "")]);
    login.trusted_device(14, false);
    assert!(!ids(&login).contains(&Id::Field(Field::Code)));
    click(&mut login, Id::Remember);
    for _ in 0..2 {
        // Enter on the box sends the form and leaves the box as it is.
        assert!(matches!(
            login.event(Event::Key(Key::Enter)),
            Some(LoginAction::Enroll(Enroll::Passkey))
        ));
        login.enrollment(Enrollment::Key(origin.into()));
        assert_eq!(login.page, Page::Key);
        // Given up once: a second Escape would end the sign-in itself.
        assert!(matches!(
            login.event(Event::Key(Key::Escape)),
            Some(LoginAction::Enroll(Enroll::Cancel))
        ));
        assert!(login.event(Event::Key(Key::Escape)).is_none());
        login.challenge_message("Nie użyto klucza dostępu.");
        assert!(login.page == Page::Challenge && login.problem.is_some());
        assert!(login.remember && !login.busy);
    }
    // The other ways are still there, and lead back to the passkey.
    click(&mut login, Id::Way(0));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Code)));
    click(&mut login, Id::Way(2));
    assert!(!ids(&login).contains(&Id::Field(Field::Code)));
    // One made while a step is set up comes back there.
    let mut login = signing_in(320, 640);
    login.enrollment(choose(false, true));
    click(&mut login, Id::Way(1));
    assert!(matches!(
        click(&mut login, Id::Submit),
        Some(LoginAction::Enroll(Enroll::Passkey))
    ));
    login.enrollment(Enrollment::Key(origin.into()));
    login.challenge_message("Nie użyto klucza dostępu.");
    assert!(login.page == Page::Enroll && ids(&login).contains(&Id::Way(0)));
}

#[test]
fn narrow_prompt_requires_every_line_of_the_origin_before_authentication() {
    let origin = format!(
        "https://{}example.test:8443",
        format!("{}.", "m".repeat(48)).repeat(4)
    );
    let mut login = signing_in(320, 300);
    login.enrollment(Enrollment::Key(origin.clone()));
    let mut shown = String::new();
    loop {
        let w = login.frame().w;
        let (lines, more) = login.origin_lines(w);
        for line in lines {
            assert!(stellarr_ui::text::mono::width(line, 13) <= pen::plate_room(w));
            shown.push_str(line);
        }
        if !more {
            break;
        }
        assert!(click(&mut login, Id::Submit).is_none());
    }
    assert_eq!(shown, origin);
    assert!(matches!(
        click(&mut login, Id::Submit),
        Some(LoginAction::Enroll(Enroll::UseKey(_)))
    ));
}

#[test]
fn language_picker_keeps_credentials_and_changes_labels_at_minimum_size() {
    let mut login = Login::new(320, 300, String::new());
    login.event(Event::Text("https://example.test".into()));
    let submit = |login: &Login| {
        login
            .hits()
            .into_iter()
            .find(|h| h.id == Id::Submit)
            .unwrap()
            .label
    };
    use language::Locale::*;
    for (label, picked) in [("Continue", En), ("Weiter", De), ("Dalej", Pl)] {
        // The app keeps each pick for the next start.
        assert!(matches!(
            click(&mut login, Id::Language),
            Some(LoginAction::Language(locale)) if locale == picked
        ));
        assert_eq!(submit(&login), label);
        assert_eq!(login.value(Field::Origin), "https://example.test");
    }
}

#[test]
fn keyboard_first_page_and_password_visibility() {
    let mut login = Login::new(420, 680, String::new());
    // The first page is the address, its button and the language, and Tab
    // goes round them.
    assert_eq!(
        ids(&login),
        [Id::Field(Field::Origin), Id::Submit, Id::Language]
    );
    login.event(Event::Tab { reverse: true });
    assert_eq!(login.focus.focused, Some(Id::Language));
    login.event(Event::Tab { reverse: false });
    login.event(Event::Text("https://example.test".into()));
    login.event(Event::Key(Key::Enter));
    login.recovery(Recovery::Instance(facts("Stellarr", false, true)));
    assert_eq!(
        &ids(&login)[..6],
        [
            Id::Field(Field::Identifier),
            Id::Forgot,
            Id::Field(Field::Password),
            Id::Show,
            Id::Keep,
            Id::Submit
        ]
    );
    type_in(&mut login, Field::Password, "żę🦀");
    assert_eq!(login.shown_value(Field::Password).0, "•••");
    click(&mut login, Id::Show);
    assert_eq!(login.shown_value(Field::Password).0, "żę🦀");
    login.event(Event::Blur);
    assert_eq!(login.shown_value(Field::Password).0, "•••");
    click(&mut login, Id::Field(Field::Password));
    login.event(Event::Key(Key::Home));
    login.event(Event::Key(Key::Delete));
    assert_eq!(login.value(Field::Password), "ę🦀");
    assert!(login.ime_position().is_none());
    click(&mut login, Id::Field(Field::Identifier));
    assert!(login.ime_position().is_some());
}

#[test]
fn the_field_keeps_the_keyboard_across_a_window_blur() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    type_in(&mut login, Field::Identifier, "q");
    login.event(Event::Blur);
    login.event(Event::Text("a".into()));
    assert_eq!(login.value(Field::Identifier), "qa");
}

#[test]
fn register_from_an_invite_checks_fields_in_web_order() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    click(&mut login, Id::Invite);
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Invite)));
    login.event(Event::Text("not a link!".into()));
    login.event(Event::Key(Key::Enter));
    assert_eq!(login.page, Page::SignIn);
    assert!(matches!(login.problem, Some((Some(Field::Invite), _))));
    login.event(Event::Key(Key::End));
    for _ in 0..11 {
        login.event(Event::Key(Key::Backspace));
    }
    login.event(Event::Text("https://example.test/invite/Ab_9".into()));
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect { access: Access::Invite { code }, .. }) if code == "Ab_9"
    ));
    assert_eq!(login.page, Page::Checking);
    assert_eq!(ids(&login), [Id::Language, Id::Change]);
    login.recovery(Recovery::Invite(Some(preview())));
    assert_eq!(login.page, Page::Invite);
    login.event(Event::Key(Key::Enter));
    assert_eq!(login.page, Page::Register);
    assert_eq!(login.value(Field::Invite), "Ab_9");
    type_in(&mut login, Field::Display, "Łukasz Żółć");
    assert_eq!(login.value(Field::Username), "lukasz.zolc");
    login.event(Event::Key(Key::Enter));
    assert!(matches!(login.problem, Some((Some(Field::Email), _))));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Email)));
    login.event(Event::Text("qa@example.test".into()));
    login.event(Event::Key(Key::Enter));
    assert!(matches!(login.problem, Some((Some(Field::Password), _))));
    type_in(&mut login, Field::Username, "x");
    type_in(&mut login, Field::Display, " Jr");
    assert_eq!(login.value(Field::Username), "lukasz.zolcx");
    type_in(&mut login, Field::Password, "kotek mruczy w oknie");
    assert!(
        matches!(login.event(Event::Key(Key::Enter)), Some(LoginAction::Connect { access: Access::Register { email, code, founder: false, display_name }, origin, username, password })
            if origin == "https://example.test" && email == "qa@example.test" && code.reveal() == "Ab_9"
            && display_name == "Łukasz Żółć Jr" && username == "lukasz.zolcx" && password == "kotek mruczy w oknie")
    );
    // Refused, everything typed is there to be corrected.
    login.error(&refused(entry::USERNAME_TAKEN));
    assert_eq!(login.page, Page::Register);
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Username)));
    assert!(login.invalid(Field::Username) && !login.invalid(Field::Display));
    assert_eq!(login.value(Field::Password), "kotek mruczy w oknie");
}

#[test]
fn owner_setup_asks_for_the_code_first() {
    let mut login = probed(320, 640, facts("Stellarr", true, true));
    assert_eq!(login.page, Page::Setup);
    login.event(Event::Key(Key::Enter));
    assert!(matches!(login.problem, Some((Some(Field::Setup), _))));
    login.event(Event::Text("setup-code".into()));
    type_in(&mut login, Field::Display, "Owner");
    type_in(&mut login, Field::Email, "owner@example.test");
    type_in(&mut login, Field::Password, "kotek mruczy w oknie");
    assert!(login.event(Event::Key(Key::Enter)).is_none());
    assert_eq!(login.page, Page::Server);
    assert_eq!(login.value(Field::Text), "ogólny");
    assert_eq!(login.value(Field::Password), "kotek mruczy w oknie");
    login.event(Event::Key(Key::Enter));
    assert!(matches!(login.problem, Some((Some(Field::Server), _))));
    login.event(Event::Text("Nocna ekipa".into()));
    click(&mut login, Id::Field(Field::Voice));
    login.event(Event::Key(Key::End));
    for _ in 0..8 {
        login.event(Event::Key(Key::Backspace));
    }
    login.event(Event::Text("ogólny".into()));
    login.event(Event::Key(Key::Enter));
    assert!(
        matches!(login.problem, Some((Some(Field::Voice), ref m)) if m == web!("auth.setup.collision"))
    );
    click(&mut login, Id::Voice);
    assert!(!ids(&login).contains(&Id::Field(Field::Voice)));
    click(&mut login, Id::Back);
    assert_eq!(login.page, Page::Setup);
    assert_eq!(login.value(Field::Password), "kotek mruczy w oknie");
    login.event(Event::Key(Key::Enter));
    assert_eq!(login.value(Field::Server), "Nocna ekipa");
    assert!(
        matches!(login.event(Event::Key(Key::Enter)), Some(LoginAction::Connect { access: Access::Found { code, server, email, .. }, username, password, .. })
            if code.reveal() == "setup-code" && username == "owner" && email == "owner@example.test"
            && password == "kotek mruczy w oknie" && server.name == "Nocna ekipa" && server.text == "ogólny" && server.voice.is_none())
    );
}

#[test]
fn owner_setup_returns_to_the_refused_step_and_shows_the_first_invite() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    login.go(Page::Setup);
    type_in(&mut login, Field::Setup, "wrong");
    type_in(&mut login, Field::Display, "Owner");
    type_in(&mut login, Field::Email, "owner@example.test");
    type_in(&mut login, Field::Password, "kotek mruczy w oknie");
    login.event(Event::Key(Key::Enter));
    type_in(&mut login, Field::Server, "Nocna ekipa");
    assert!(login.event(Event::Key(Key::Enter)).is_some());
    login.error(&refused(entry::SERVER_REFUSED));
    assert_eq!(login.page, Page::Server);
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Server)));
    assert_eq!(login.value(Field::Password), "kotek mruczy w oknie");
    assert!(login.event(Event::Key(Key::Enter)).is_some());
    login.error(&refused(entry::SETUP_REFUSED));
    assert_eq!(login.page, Page::Setup);
    assert!(
        matches!(login.problem, Some((Some(Field::Setup), ref m)) if m == web!("auth.setup.codeRefused"))
    );
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Setup)));
    // The refusal stands right under the code, not at the form's end.
    let shown = |login: &Login, id| login.rect(id).unwrap().y;
    let gap = shown(&login, Id::Field(Field::Display)) - shown(&login, Id::Field(Field::Setup));
    login.problem = Some((Some(Field::Email), "x".into()));
    let plain = shown(&login, Id::Field(Field::Display)) - shown(&login, Id::Field(Field::Setup));
    assert!(gap > plain);
    login.event(Event::Key(Key::Enter));
    assert!(login.event(Event::Key(Key::Enter)).is_some());
    // The page is there before its link, which cannot be copied yet.
    login.founding();
    assert_eq!(login.page, Page::Founded);
    assert_eq!(ids(&login), [Id::Submit]);
    login.founded(Some("http://localhost:8080/invite/Ab-1".into()));
    assert_eq!(login.page, Page::Founded);
    assert!(matches!(
        click(&mut login, Id::Guide),
        Some(LoginAction::Open(_))
    ));
    assert!(login.value(Field::Password).is_empty());
    assert!(login.event(Event::Key(Key::Escape)).is_none());
    assert_eq!(login.page, Page::Founded);
    assert!(
        matches!(click(&mut login, Id::Copy), Some(LoginAction::Copy(code)) if code.reveal() == "Ab-1")
    );
    login.copied(true);
    assert!(matches!(
        click(&mut login, Id::Submit),
        Some(LoginAction::Enroll(Enroll::Acknowledge))
    ));
    assert!(ids(&login).is_empty());
}

#[test]
fn new_pages_tab_in_reading_order_and_enter_submits() {
    let origin = || "https://example.test".to_string();
    let mut login = Login::new(680, 900, origin());
    login.go(Page::Server);
    let field = |f| Id::Field(f);
    assert_eq!(
        ids(&login),
        [
            field(Field::Server),
            field(Field::About),
            field(Field::Text),
            Id::Voice,
            field(Field::Voice),
            Id::Submit,
            Id::Back,
            Id::Language,
            Id::Change
        ]
    );
    for _ in 0..4 {
        login.event(Event::Tab { reverse: false });
    }
    assert_eq!(login.focus.focused, Some(Id::Voice));
    login.event(Event::Key(Key::Enter));
    assert!(!login.voice && !ids(&login).contains(&field(Field::Voice)));
    let bar = [Id::Language, Id::Change];
    login.preview = Some(preview());
    login.go(Page::Invite);
    assert_eq!(ids(&login), [&[Id::Submit, Id::Account], &bar[..]].concat());
    login.link = Link::Ready("https://example.test/invite/x".into());
    login.go(Page::Founded);
    assert_eq!(ids(&login), [Id::Copy, Id::Submit]);
    login.go(Page::Offline);
    assert_eq!(ids(&login), [&[Id::Submit], &bar[..]].concat());
    login.go(Page::Redeem);
    let redeem = [field(Field::Recovery), Id::Submit, Id::Home];
    assert_eq!(ids(&login), [&redeem, &bar[..]].concat());
    login.event(Event::Key(Key::Escape));
    assert_eq!(login.page, Page::SignIn);
}

#[test]
fn a_founded_owner_returns_to_sign_in_not_setup() {
    let mut login = Login::new(320, 640, String::new());
    login.event(Event::Text("example.test".into()));
    login.event(Event::Key(Key::Enter));
    login.recovery(Recovery::Instance(facts("Stellarr", true, true)));
    assert_eq!(login.page, Page::Setup);
    type_in(&mut login, Field::Setup, "setup-code");
    type_in(&mut login, Field::Display, "Owner");
    type_in(&mut login, Field::Email, "owner@example.test");
    type_in(&mut login, Field::Password, "kotek mruczy w oknie");
    login.event(Event::Key(Key::Enter));
    type_in(&mut login, Field::Server, "Nocna ekipa");
    assert!(login.event(Event::Key(Key::Enter)).is_some());
    login.founding();
    login.founded(None);
    assert_eq!(login.page, Page::Founded);
    assert!(login.event(Event::Key(Key::Enter)).is_some());
    login.error("");
    assert_eq!(login.page, Page::SignIn);
    // A second step the instance asks for after registration counts too.
    let mut login = Login::new(320, 640, String::new());
    login.event(Event::Text("example.test".into()));
    login.event(Event::Key(Key::Enter));
    login.recovery(Recovery::Instance(facts("Stellarr", true, true)));
    type_in(&mut login, Field::Setup, "setup-code");
    type_in(&mut login, Field::Display, "Owner");
    type_in(&mut login, Field::Email, "owner@example.test");
    type_in(&mut login, Field::Password, "kotek mruczy w oknie");
    login.event(Event::Key(Key::Enter));
    type_in(&mut login, Field::Server, "Nocna ekipa");
    login.event(Event::Key(Key::Enter));
    login.enrollment(choose(false, false));
    assert!(matches!(
        login.event(Event::Key(Key::Escape)),
        Some(LoginAction::Cancel)
    ));
    assert_eq!(login.page, Page::SignIn);
}

#[test]
fn pasted_code_fills_the_cells_and_is_checked_once() {
    let mut login = signing_in(320, 640);
    login.challenge(vec![way(WayKind::App, "Phone")]);
    assert!(matches!(
        login.event(Event::Text("482 913".into())),
        Some(LoginAction::Verify(0, code)) if code == "482913"
    ));
    assert!(login.event(Event::Text("7".into())).is_none());
    login.challenge_message("");
    assert!(matches!(
        login.event(Event::Text("Kod: 482-913 \n".into())),
        Some(LoginAction::Verify(0, code)) if code == "482913"
    ));
}

#[test]
fn a_broken_session_offers_to_connect_to_the_same_server_again() {
    let origin = || "https://chat.example.test".to_string();
    let mut login = Login::new(680, 900, origin());
    login.failed();
    assert_eq!(login.page, Page::Failed);
    assert_eq!(login.outcome(), Some("27-connecting"));
    assert!(login.frame().scene.is_none());
    assert_eq!(ids(&login), [Id::Submit, Id::Language, Id::Change]);
    let Some(LoginAction::Connect {
        access: Access::Restore,
        origin: asked,
        ..
    }) = login.event(Event::Key(Key::Enter))
    else {
        panic!("reconnecting signs in with the kept session, or asks the server")
    };
    assert_eq!(asked, origin());
    // No answer either: the server is the problem now.
    login.error(&offline());
    assert_eq!(login.page, Page::Offline);
    login.failed();
    login.event(Event::Key(Key::Escape));
    assert_eq!(login.page, Page::Instance);
}

#[test]
fn an_older_server_is_named_over_the_form() {
    let shown = |facts| {
        let login = probed(680, 900, facts);
        let form = login.rect(Id::Submit).unwrap();
        let items = accessibility::Snapshot::new(1., Some(&login), None).items;
        let words = |i: accessibility::Item| i.node.value().or(i.node.label()).map(str::to_owned);
        let said: Vec<String> = items.into_iter().filter_map(words).collect();
        (said.into_iter().find(|w| w.contains("0.6.1")), form.y)
    };
    let (line, lower) = shown(older_than_the_app());
    let line = line.unwrap();
    assert!(line.contains(&stellarr_client::age::EXPECTED.to_string()));
    let (none, form) = shown(facts("Nocna ekipa", false, false));
    assert!(none.is_none() && form < lower);
}

#[test]
fn instance_answers_lead_to_setup_sign_in_or_offline() {
    let mut login = Login::new(680, 900, String::new());
    login.event(Event::Text("chat.example.test".into()));
    login.event(Event::Key(Key::Enter));
    login.error(&offline());
    assert_eq!(login.page, Page::Offline);
    assert!(login.frame().scene.is_none());
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect {
            access: Access::Restore,
            ..
        })
    ));
    login.recovery(Recovery::Instance(facts("Nocna ekipa", true, true)));
    assert_eq!(login.page, Page::Setup);
    click(&mut login, Id::Change);
    assert_eq!(login.page, Page::Instance);
    login.event(Event::Key(Key::Enter));
    login.recovery(Recovery::Instance(facts("Nocna ekipa", false, false)));
    assert_eq!(login.page, Page::SignIn);
    let shown = ids(&login);
    assert!(!shown.contains(&Id::Passkey));
    assert!(!shown.iter().any(|id| matches!(id, Id::Provider(_))));
    // The probe's answer for another address is about a page that is gone.
    click(&mut login, Id::Change);
    login.event(Event::Key(Key::Enter));
    login.event(Event::Key(Key::Escape));
    login.recovery(Recovery::Instance(facts("Inna", true, true)));
    assert_eq!(login.page, Page::Instance);
}

#[test]
fn invite_sign_in_joins_and_late_previews_are_ignored() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    click(&mut login, Id::Invite);
    login.event(Event::Text("Ab_9".into()));
    login.event(Event::Key(Key::Enter));
    assert!(matches!(
        login.event(Event::Key(Key::Escape)),
        Some(LoginAction::Cancel)
    ));
    login.recovery(Recovery::Invite(Some(preview())));
    assert_eq!(login.page, Page::SignIn);
    type_in(&mut login, Field::Identifier, "qa");
    type_in(&mut login, Field::Password, "secret password");
    login.event(Event::Key(Key::Enter));
    login.recovery(Recovery::Invite(Some(preview())));
    assert_eq!(login.page, Page::SignIn);
    login.error("");
    click(&mut login, Id::Invite);
    login.event(Event::Key(Key::Enter));
    // No answer: the invite is asked about again, not the instance.
    login.error(&offline());
    assert_eq!(login.page, Page::Offline);
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect { access: Access::Invite { code }, .. }) if code == "Ab_9"
    ));
    assert_eq!(login.page, Page::Checking);
    login.recovery(Recovery::Invite(None));
    assert_eq!(login.page, Page::Invite);
    assert_eq!(login.outcome(), Some("27-connecting"));
    login.event(Event::Key(Key::Enter));
    assert_eq!(login.page, Page::SignIn);
    click(&mut login, Id::Invite);
    login.event(Event::Key(Key::Enter));
    login.recovery(Recovery::Invite(Some(preview())));
    click(&mut login, Id::Account);
    assert_eq!(login.page, Page::SignIn);
    type_in(&mut login, Field::Password, "secret password");
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect { access: Access::Join { code }, username, .. }) if code == "Ab_9" && username == "qa"
    ));
}

#[test]
fn operator_recovery_credential_is_readable_and_redeemed() {
    let mut login = signing_in(320, 640);
    login.recovery(Recovery::Redeem);
    assert_eq!(login.page, Page::Redeem);
    login.event(Event::Key(Key::Enter));
    assert!(matches!(login.problem, Some((Some(Field::Recovery), _))));
    login.event(Event::Text("CANARY-CREDENTIAL-0001".into()));
    // Copied off paper, it can be checked; a screen reader gets no value.
    assert_eq!(
        login.shown_value(Field::Recovery).0,
        "CANARY-CREDENTIAL-0001"
    );
    assert!(Field::Recovery.secret() && !ids(&login).contains(&Id::Show));
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect { access: Access::Redeem { credential }, .. }) if credential.reveal() == "CANARY-CREDENTIAL-0001"
    ));
    login.error(&refused(entry::REDEEM_REFUSED));
    assert_eq!(login.page, Page::Redeem);
    assert!(
        matches!(login.problem, Some((Some(Field::Recovery), ref m)) if m == web!("auth.recover.invalid"))
    );
    // A late redeem prompt after going back is ignored.
    click(&mut login, Id::Home);
    assert!(login.value(Field::Recovery).is_empty());
    login.recovery(Recovery::Redeem);
    assert_eq!(login.page, Page::SignIn);
}

#[test]
fn keep_me_signed_in_is_the_webs_tickchecked_at_first() {
    let mut login = probed(1280, 800, facts("Nocna ekipa", false, true));
    let order = ids(&login);
    let at = |id: Id| order.iter().position(|&i| i == id).unwrap();
    // After the password, before the problem and the button, as on the web.
    assert!(at(Id::Field(Field::Password)) < at(Id::Keep) && at(Id::Keep) < at(Id::Submit));
    let tree = crate::accessibility::Snapshot::new(1.0, Some(&login), None);
    let item = |tree: &crate::accessibility::Snapshot| {
        let label = web!("auth.login.keepSignedIn");
        let found = tree.items.iter().find(|i| i.node.label() == Some(label));
        let node = &found.expect("the box is in the tree").node;
        (node.role(), node.toggled())
    };
    use accesskit::{Role, Toggled};
    assert_eq!(item(&tree), (Role::CheckBox, Some(Toggled::True)));
    assert!(login.keep && login.keep_signed_in());
    click(&mut login, Id::Keep);
    assert!(!login.keep_signed_in());
    let tree = crate::accessibility::Snapshot::new(1.0, Some(&login), None);
    assert_eq!(item(&tree), (Role::CheckBox, Some(Toggled::False)));
    click(&mut login, Id::Keep);
    // A running sign-in keeps the choice it was sent with.
    type_in(&mut login, Field::Identifier, "maja");
    type_in(&mut login, Field::Password, "correct horse");
    assert!(matches!(
        login.activate(Id::Submit),
        Some(LoginAction::Connect {
            access: Access::Password,
            ..
        })
    ));
    assert!(login.activate(Id::Keep).is_none());
    assert!(login.keep_signed_in());
    // The words beside the box keep the hand meanwhile, as on the web, and
    // the box itself has the arrow at any time.
    let place = |login: &Login, id: Id| {
        let hits = login.all_hits();
        hits.iter().find(|h| h.id == id).unwrap().rect
    };
    let cursor = |login: &mut Login, id: Id, along: i32| {
        let r = place(login, id);
        login.event(Event::Move(r.x + along, r.y + 4));
        login.cursor()
    };
    assert_eq!(cursor(&mut login, Id::Keep, 40), Cursor::Pointer);
    assert_eq!(cursor(&mut login, Id::Keep, 8), Cursor::Default);
    assert_eq!(cursor(&mut login, Id::Submit, 40), Cursor::Default);
    // An account made here is kept; the operator's credential never is.
    login.error("");
    assert_eq!(cursor(&mut login, Id::Keep, 40), Cursor::Pointer);
    assert_eq!(cursor(&mut login, Id::Keep, 8), Cursor::Default);
    assert_eq!(cursor(&mut login, Id::Submit, 40), Cursor::Pointer);
    click(&mut login, Id::Keep);
    login.go(Page::Register);
    assert!(login.keep_signed_in());
    login.go(Page::Redeem);
    assert!(!login.keep_signed_in());
    login.go(Page::SignIn);
    assert!(!login.keep_signed_in());
}

/// What the remember box is called and whether it is ticked, as a screen
/// reader finds it.
fn remember_item(login: &Login) -> Option<(accesskit::Role, Option<accesskit::Toggled>)> {
    let tree = crate::accessibility::Snapshot::new(1.0, Some(login), None);
    let label = "Nie pytaj o kod na tym urządzeniu przez 14 dni";
    let found = tree.items.iter().find(|i| i.node.label() == Some(label))?;
    Some((found.node.role(), found.node.toggled()))
}

#[test]
fn the_second_step_offers_to_remember_the_device_as_on_the_web() {
    use accesskit::{Role, Toggled};
    let mut login = signing_in(680, 900);
    login.challenge(vec![
        way(WayKind::Email, "Work"),
        way(WayKind::Recovery, ""),
    ]);
    // Until the step says it may, nothing is offered.
    assert!(!ids(&login).contains(&Id::Remember));
    login.trusted_device(14, false);
    let order = ids(&login);
    let at = |id: Id| order.iter().position(|&i| i == id).unwrap();
    // After sending the email and above the code, as on the web.
    assert!(!order.contains(&Id::Trusted));
    assert!(at(Id::Send) < at(Id::Remember) && at(Id::Remember) < at(Id::Field(Field::Code)));
    assert_eq!(
        remember_item(&login),
        Some((Role::CheckBox, Some(Toggled::False)))
    );
    assert!(matches!(
        click(&mut login, Id::Remember),
        Some(LoginAction::Enroll(Enroll::Remember(true)))
    ));
    assert_eq!(
        remember_item(&login),
        Some((Role::CheckBox, Some(Toggled::True)))
    );
    // Another way keeps the choice and the box.
    click(&mut login, Id::Way(1));
    assert!(login.remember && ids(&login).contains(&Id::Remember));
    login.event(Event::Text("abcd-1234".into()));
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Verify(1, _))
    ));
    // While the answer runs the choice stays as it was sent.
    assert!(login.activate(Id::Remember).is_none());
    assert!(login.remember);
    login.challenge_message("Ten kod nie pasuje albo już wygasł.");
    assert!(matches!(
        click(&mut login, Id::Remember),
        Some(LoginAction::Enroll(Enroll::Remember(false)))
    ));
    // Back at sign-in the offer is gone, and a passkey sign-in has none.
    assert!(matches!(
        login.event(Event::Key(Key::Escape)),
        Some(LoginAction::Cancel)
    ));
    assert!(login.trust.is_none() && !login.remember);
    login.trusted_device(14, true);
    assert!(login.trust.is_none());
}

#[test]
fn a_remembered_device_answers_the_step_in_one_click() {
    let mut login = signing_in(320, 640);
    login.challenge(vec![way(WayKind::App, "Phone"), way(WayKind::Recovery, "")]);
    login.trusted_device(30, true);
    let order = ids(&login);
    // The button and the divider come first; the code keeps the focus.
    assert_eq!(order[0], Id::Trusted);
    assert!(order.contains(&Id::Remember));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Code)));
    let label = |login: &Login, id: Id| {
        login
            .hits()
            .into_iter()
            .find(|h| h.id == id)
            .map(|h| h.label)
    };
    assert_eq!(
        label(&login, Id::Trusted).as_deref(),
        Some(web!("auth.mfa.useTrustedDevice"))
    );
    assert_eq!(
        label(&login, Id::Remember).as_deref(),
        Some("Nie pytaj o kod na tym urządzeniu przez 30 dni")
    );
    assert!(matches!(
        click(&mut login, Id::Trusted),
        Some(LoginAction::Enroll(Enroll::Trusted))
    ));
    assert!(login.busy);
    // Nothing else goes while it is checked.
    assert!(login.activate(Id::Trusted).is_none());
    assert!(login.activate(Id::Submit).is_none());
    login.challenge_message("Ten kod nie pasuje albo już wygasł.");
    assert!(!login.busy && ids(&login).contains(&Id::Trusted));
}

#[test]
fn a_session_that_ended_asks_the_instance_again_and_says_why() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    // Nothing is restored: the session that ended is gone.
    assert!(matches!(
        login.restart("Wylogowano."),
        Some(LoginAction::Connect { access: Access::Probe, origin, .. }) if origin == "https://example.test"
    ));
    assert!(login.problem.is_none());
    login.recovery(Recovery::Instance(facts("Nocna ekipa", false, true)));
    assert_eq!(login.page, Page::SignIn);
    assert!(ids(&login).contains(&Id::Passkey));
    assert_eq!(login.problem, Some((None, "Wylogowano.".into())));
    // A form that knows the instance says it at once.
    assert!(login.restart("Koniec sesji.").is_none());
    assert_eq!(login.problem, Some((None, "Koniec sesji.".into())));
    // A server that is away for a while does not make it forgotten.
    let mut login = Login::new(320, 640, "https://example.test".into());
    login.restart("Koniec sesji.");
    for _ in 0..2 {
        login.error(&offline());
        assert_eq!(login.page, Page::Offline);
        assert!(login.event(Event::Key(Key::Enter)).is_some());
        // The page says it is checked, as the web's does.
        assert!(login.page == Page::SignIn && login.checking());
    }
    login.recovery(Recovery::Instance(facts("Nocna ekipa", false, true)));
    assert_eq!(login.problem, Some((None, "Koniec sesji.".into())));
    // The person going back drops what was to be said.
    let mut login = Login::new(320, 640, "https://example.test".into());
    login.restart("Wylogowano.");
    login.event(Event::Key(Key::Escape));
    login.recovery(Recovery::Instance(facts("Nocna ekipa", false, true)));
    assert!(login.problem.is_none());
}

#[test]
fn a_given_address_is_asked_what_it_offers_first() {
    let given = || Login::new(320, 640, "https://example.test".into());
    let mut login = given();
    assert!(matches!(
        login.start(),
        Some(LoginAction::Connect { access: Access::Restore, origin, .. }) if origin == "https://example.test"
    ));
    assert!(!ids(&login).contains(&Id::Field(Field::Identifier)));
    assert!(login.start().is_none());
    login.recovery(Recovery::Instance(facts("Nocna ekipa", false, false)));
    assert_eq!(login.page, Page::SignIn);
    assert!(!login.probing && !ids(&login).contains(&Id::Passkey));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Identifier)));
    assert!(login.start().is_none());
    // An instance waiting for its owner opens the setup.
    let mut login = given();
    login.start();
    login.recovery(Recovery::Instance(facts("Stellarr", true, true)));
    assert_eq!(login.page, Page::Setup);
    // No answer leads to the offline page.
    let mut login = given();
    login.start();
    login.error(&offline());
    assert_eq!(login.page, Page::Offline);
    // Escape keeps the plain form and drops a late answer.
    let mut login = given();
    login.start();
    assert!(matches!(
        login.event(Event::Key(Key::Escape)),
        Some(LoginAction::Cancel)
    ));
    assert!(login.page == Page::SignIn && !login.busy && !login.probing);
    login.recovery(Recovery::Instance(facts("Late", false, true)));
    assert!(login.facts.is_none());
    // A sign-in's answer is never taken for the instance's.
    let mut login = signing_in(320, 640);
    assert!(login.start().is_none());
    login.recovery(Recovery::Instance(facts("Late", true, true)));
    assert!(login.page == Page::SignIn && login.busy);
}

#[test]
fn a_kept_session_opens_on_the_outline_and_never_on_a_form() {
    let mut login = Login::new(1280, 800, "https://example.test".into());
    login.kept = |_| true;
    assert!(matches!(
        login.start(),
        Some(LoginAction::Connect {
            access: Access::Restore,
            ..
        })
    ));
    assert_eq!(login.page, Page::Loading);
    login.opening();
    // It is not there to be used yet, nor to be left by a stray key.
    assert!(ids(&login).is_empty() && login.focus.focused.is_none());
    for event in [
        Event::Key(Key::Enter),
        Event::Text(" ".into()),
        Event::Tab { reverse: false },
        Event::Key(Key::Escape),
    ] {
        assert!(login.event(event).is_none());
    }
    assert_eq!(login.page, Page::Loading);
    // Only a session the server no longer takes leads to the form.
    login.recovery(Recovery::Instance(facts("Nocna ekipa", false, true)));
    assert_eq!(login.page, Page::SignIn);
    assert!(!login.busy && login.problem.is_none());
    // An address typed in whose session is kept opens the app too.
    let mut login = Login::new(1280, 800, String::new());
    login.kept = |origin| origin == "https://chat.example.test";
    login.event(Event::Text("chat.example.test".into()));
    login.event(Event::Key(Key::Enter));
    assert_eq!(login.page, Page::Loading);
}

#[test]
fn a_finished_sign_in_says_it_is_checked_until_the_app_opens() {
    let mut password = signing_in(320, 640);
    password.opening();
    let mut code = signing_in(320, 640);
    code.challenge(vec![way(WayKind::App, "Phone")]);
    code.opening();
    for mut login in [password, code] {
        assert!(login.page == Page::SignIn && login.checking());
        assert_eq!(ids(&login), [Id::Language, Id::Change]);
        assert!(matches!(
            click(&mut login, Id::Change),
            Some(LoginAction::Cancel)
        ));
        assert_eq!(login.page, Page::Instance);
    }
    // The form an account is made in stays, and the last step of setting an
    // instance up leads straight to the app.
    let mut login = Login::new(320, 640, "https://example.test".into());
    login.go(Page::Register);
    login.opening();
    assert_eq!(login.page, Page::Register);
    login.go(Page::Founded);
    login.opening();
    assert_eq!(login.page, Page::Loading);
}

#[test]
fn an_app_that_stopped_is_opened_again_or_left_by_its_own_buttons() {
    let origin = "https://example.test";
    let mut login = Login::waiting(1280, 800, origin.into());
    login.stopped(Stop::Broken);
    assert_eq!(ids(&login), [Id::Again, Id::Change]);
    // Enter with nothing chosen does nothing.
    assert!(login.event(Event::Key(Key::Enter)).is_none());
    let tried = click(&mut login, Id::Again);
    assert!(matches!(tried, Some(LoginAction::Reload)));
    assert_eq!(login.page, Page::Loading);
    // Without a network the page that says so stays while it is tried.
    login.stopped(Stop::Offline);
    for _ in 0..2 {
        let tried = click(&mut login, Id::Again);
        assert!(matches!(tried, Some(LoginAction::Reload)));
        assert_eq!(login.page, Page::Stopped(Stop::Offline));
        assert_eq!(ids(&login), [Id::Change], "only the way out");
        login.stopped(Stop::Offline);
    }
    // Another address lets go of the app that is waited for.
    assert!(matches!(
        click(&mut login, Id::Change),
        Some(LoginAction::Cancel)
    ));
    assert_eq!(login.page, Page::Instance);
    assert_eq!(login.value(Field::Origin), origin);
}

#[test]
fn a_finger_gets_a_taller_button_and_larger_letters() {
    let mut login = Login::waiting(1280, 800, "https://example.test".into());
    login.stopped(Stop::Broken);
    let has = |l: &Login, button, letters| {
        assert_eq!(l.rect(Id::Again).unwrap().height, button);
        let letters = Script::Sans(Face::new(letters, 400));
        assert!(l.script(Field::Identifier) == letters);
    };
    has(&login, 32, 15);
    assert!(login.pointer_coarse(true) && !login.pointer_coarse(true));
    has(&login, 44, 16);
}

#[test]
fn someone_shut_out_is_told_why_and_can_only_sign_out() {
    let mut login = Login::waiting(1280, 800, "https://example.test".into());
    login.stopped(Stop::Shut(stellarr_client::Shut::Kicked));
    let tree = accessibility::Snapshot::new(1., Some(&login), None);
    assert!(
        tree.items
            .iter()
            .any(|i| i.node.label().unwrap().contains(web!("session.kicked")))
    );
    assert_eq!(ids(&login), [Id::Leave]);
    assert!(matches!(
        click(&mut login, Id::Leave),
        Some(LoginAction::Logout)
    ));
    assert!(ids(&login).is_empty(), "asked once");
    // Signed out, the form is back and says nothing.
    assert!(matches!(
        login.restart(""),
        Some(LoginAction::Connect {
            access: Access::Probe,
            ..
        })
    ));
    login.recovery(Recovery::Instance(facts("Nocna ekipa", false, false)));
    assert!(login.page == Page::SignIn && login.problem.is_none());
}

#[test]
fn a_button_under_the_pointer_asks_for_frames_until_it_has_changed() {
    use stellarr_ui::motion::Reduce;
    let mut login = Login::waiting(1280, 800, "https://example.test".into());
    login.stopped(Stop::Broken);
    let mut s = Surface::new(1280, 800);
    let mut frame = |login: &Login, at| {
        s.frame(at, Reduce::Off);
        login.draw(&mut s, &DeviceTheme::default());
        s.next_frame()
    };
    assert_eq!(frame(&login, 1000), None);
    let r = login.rect(Id::Again).unwrap();
    login.event(Event::Move(r.x + 4, r.y + 4));
    assert!(frame(&login, 1010).is_some());
    assert!(frame(&login, 1055).is_some());
    assert_eq!(frame(&login, 1200), None);
}

#[test]
fn recovery_codes_are_copied_and_saved_as_the_web_writes_them() {
    let mut login = signing_in(320, 640);
    login.enrollment(Enrollment::Choose {
        email: false,
        passkey: false,
        recovery: true,
        account: "maja/../x".into(),
    });
    login.enrollment(Enrollment::Save(vec![
        Secret::new("AAAA-1111".into()),
        Secret::new("BBBB-2222".into()),
    ]));
    let text = "Kody zapasowe Stellarr dla konta maja/../x. Każdy działa jeden raz.\n\nAAAA-1111\nBBBB-2222\n";
    assert!(matches!(
        click(&mut login, Id::Download),
        Some(LoginAction::Download { name, text: saved }) if name == "stellarr-recovery-codes-maja..x.txt" && saved.reveal() == text
    ));
    assert!(matches!(
        click(&mut login, Id::Copy),
        Some(LoginAction::Copy(copied)) if copied.reveal() == text
    ));
    login.downloaded(false);
    assert!(matches!(login.problem, Some((None, _))));
    // A fresh settings overlay knows no account and names none.
    let mut overlay = Login::new(320, 640, String::new());
    overlay.enrollment(Enrollment::Save(vec![Secret::new("AAAA-1111".into())]));
    assert!(matches!(
        click(&mut overlay, Id::Download),
        Some(LoginAction::Download { name, text }) if name == "stellarr-recovery-codes.txt" && text.reveal().starts_with("Kody zapasowe Stellarr. ")
    ));
}

#[test]
fn a_mailed_link_can_be_sent_again_and_pasted() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    type_in(&mut login, Field::Identifier, "qa@example.test");
    click(&mut login, Id::Forgot);
    assert_eq!(login.value(Field::Email), "qa@example.test");
    assert!(
        matches!(login.event(Event::Key(Key::Enter)), Some(LoginAction::Connect { access: Access::Forgot { email }, origin, .. })
            if email == "qa@example.test" && origin == "https://example.test")
    );
    login.recovery(Recovery::Requested);
    assert_eq!(login.page, Page::Sent);
    // A minute goes by before another.
    assert!(click_off(&mut login, Id::Send));
    login.until = None;
    assert!(
        matches!(click(&mut login, Id::Send), Some(LoginAction::Connect { access: Access::Forgot { email }, .. }) if email == "qa@example.test")
    );
    login.error(&offline());
    assert!(matches!(login.problem, Some((None, ref m)) if m == web!("auth.forgot.failed")));
    click(&mut login, Id::Send);
    login.recovery(Recovery::Requested);
    assert!(login.page == Page::Sent && login.wait() > 0 && login.problem.is_none());
    click(&mut login, Id::Mail);
    assert_eq!(login.page, Page::Reset);
    type_in(&mut login, Field::Token, "dummy");
    assert_eq!(login.shown_value(Field::Token).0, "•••••");
    type_in(&mut login, Field::Password, "kotek mruczy w oknie");
    assert!(
        matches!(login.event(Event::Key(Key::Enter)), Some(LoginAction::Connect { access: Access::Reset { token }, password, .. })
            if token.reveal() == "dummy" && password == "kotek mruczy w oknie")
    );
    login.recovery(Recovery::Reset);
    assert_eq!(login.page, Page::Changed);
    assert!(login.value(Field::Token).is_empty() && login.value(Field::Password).is_empty());
    login.event(Event::Key(Key::Enter));
    assert_eq!(login.page, Page::SignIn);
}

#[test]
fn a_refused_sign_in_keeps_what_was_typed_until_it_is_sent_again() {
    let mut login = signing_in(320, 640);
    login.error("Nieprawidłowy login lub hasło.");
    assert!(login.invalid(Field::Identifier) && login.invalid(Field::Password));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Identifier)));
    assert_eq!(login.value(Field::Password), "secret password");
    type_in(&mut login, Field::Identifier, "2");
    assert!(login.problem.is_some());
    assert!(login.event(Event::Key(Key::Enter)).is_some());
    assert!(login.problem.is_none());
    // A link that leaves the page gives the request up.
    assert!(matches!(
        click(&mut login, Id::Forgot),
        Some(LoginAction::Cancel)
    ));
    assert!(login.page == Page::Forgot && login.value(Field::Password).is_empty());
}

#[test]
fn a_field_takes_no_more_than_the_webs() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    login.go(Page::Register);
    type_in(&mut login, Field::Username, &"a".repeat(30));
    login.event(Event::Text("🦀b".into()));
    // The crab takes the two places left.
    assert_eq!(login.value(Field::Username), "a".repeat(30) + "🦀");
    login.event(Event::Key(Key::Backspace));
    login.event(Event::Text("bcd".into()));
    assert_eq!(login.value(Field::Username), "a".repeat(30) + "bc");
}

#[test]
fn a_long_page_scrolls_by_its_bar_and_the_scene_stays() {
    let mut login = Login::new(1280, 520, "https://example.test".into());
    login.go(Page::Register);
    let whole = login.frame();
    assert!(whole.limit > 0);
    let x = 1280 - 4;
    login.event(Event::Move(x, 4));
    login.event(Event::Down);
    login.event(Event::Move(x, 520));
    assert_eq!(login.scroll, whole.limit, "dragged to its end");
    login.event(Event::Up);
    login.event(Event::Move(x, 260));
    assert_eq!(login.scroll, whole.limit, "let go");
    assert_eq!(login.frame().scene, whole.scene);
    // Beside the thumb it goes a windowful.
    login.event(Event::Move(x, 2));
    login.event(Event::Down);
    login.event(Event::Up);
    assert!(login.scroll < whole.limit);
    // A page that fits has none, and the same press does nothing.
    let mut login = Login::new(1280, 900, "https://example.test".into());
    login.event(Event::Move(x, 4));
    login.event(Event::Down);
    assert!(login.drag.is_none() && login.max_scroll() == 0);
}

/// Every page in every language at the web's three widths: hit targets
/// stay inside the window and, scrolled into view, inside it vertically.
#[test]
fn every_page_fits_at_web_widths_in_three_languages() {
    use language::Locale::*;
    for locale in [Pl, En, De] {
        language::sign_in(locale);
        for (w, h) in [(320, 300), (320, 640), (680, 900), (1280, 800)] {
            for login in sample_pages(w, h) {
                let mut list = Surface::recorder(w, h);
                login.draw(&mut list, &DeviceTheme::default());
                let pictures = list
                    .commands()
                    .iter()
                    .filter(|c| c.picture.is_some())
                    .count();
                assert!(
                    w < 960 || pictures > 0 || login.instead(),
                    "{:?} has no scene",
                    login.page
                );
                let mut login = login;
                for id in ids(&login) {
                    login.reveal(id);
                    let r = login.rect(id).unwrap();
                    assert!(r.x >= 0 && r.x + r.width as i32 <= w as i32, "{id:?} {r:?}");
                    assert!(
                        r.y >= 0 && r.y + r.height as i32 <= h as i32,
                        "{id:?} {r:?}"
                    );
                }
            }
        }
    }
    language::sign_in(Pl);
}

fn sample_pages(w: u32, h: u32) -> Vec<Login> {
    sample(w, h).into_iter().map(|(_, login)| login).collect()
}
fn sample(w: u32, h: u32) -> Vec<(&'static str, Login)> {
    let origin = || "https://chat.example.test".to_string();
    let mut named = vec![
        ("instance", Login::new(w, h, String::new())),
        ("signin", Login::new(w, h, origin())),
    ];
    let mut known = Login::new(w, h, origin());
    known.facts = Some(facts("Nocna ekipa", false, false));
    named.push(("known", known));
    let mut older = Login::new(w, h, origin());
    older.facts = Some(older_than_the_app());
    named.push(("older", older));
    let mut providers = Login::new(w, h, origin());
    providers.facts = Some(with_providers("Nocna ekipa", true));
    named.push(("providers", providers));
    let mut waiting = Login::new(w, h, origin());
    waiting.facts = Some(with_providers("Nocna ekipa", true));
    waiting.activate(Id::Provider(1));
    named.push(("provider-waiting", waiting));
    let mut sign_up = Login::new(w, h, origin());
    sign_up.facts = Some(with_providers("Nocna ekipa", true));
    sign_up.preview = Some(preview());
    sign_up.go(Page::Register);
    sign_up.activate(Id::Provider(0));
    named.push(("register-providers", sign_up));
    let mut register = Login::new(w, h, origin());
    register.set(Field::Invite, "abc");
    register.preview = Some(preview());
    register.go(Page::Register);
    named.push(("register", register));
    for (name, page) in [
        ("setup", Page::Setup),
        ("server", Page::Server),
        ("forgot", Page::Forgot),
        ("sent", Page::Sent),
        ("reading", Page::Checking),
        ("reset", Page::Reset),
        ("changed", Page::Changed),
        ("offline", Page::Offline),
        ("failed", Page::Failed),
        ("redeem", Page::Redeem),
    ] {
        let mut login = Login::new(w, h, origin());
        login.set(Field::Text, "ogólny");
        login.set(Field::Voice, "rozmowa");
        login.go(page);
        named.push((name, login));
    }
    for (name, preview) in [("invite", Some(preview())), ("unusable", None)] {
        let mut login = Login::new(w, h, origin());
        login.preview = preview;
        login.go(Page::Invite);
        named.push((name, login));
    }
    for (name, link) in [
        ("founded", Some("https://chat.example.test/invite/Ab_9XyZ")),
        ("local", Some("http://localhost:8080/invite/Ab_9XyZ")),
        ("nolink", None),
        ("making", Some("")),
    ] {
        let mut login = Login::new(w, h, origin());
        login.set(Field::Server, "Nocna ekipa");
        login.link = match link {
            Some("") => Link::Making,
            Some(link) => Link::Ready(link.into()),
            None => Link::Failed,
        };
        login.go(Page::Founded);
        named.push((name, login));
    }
    let ways = || {
        vec![
            way(WayKind::App, "Telefon"),
            way(WayKind::App, "Tablet"),
            way(WayKind::Email, "Praca"),
            way(WayKind::Recovery, ""),
        ]
    };
    // Each way to confirm; with a device the instance remembers there is
    // also the button that answers with it.
    for (i, name) in ["challenge", "apps", "mail", "code", "passkey"]
        .into_iter()
        .enumerate()
    {
        let mut login = Login::new(w, h, String::new());
        login.challenge_with_key(ways());
        login.trusted_device(14, i == 0);
        if i > 0 {
            login.asked(Someone {
                username: "maja".into(),
                display_name: "Maja Nowak".into(),
                avatar_color: "oklch(0.58 0.14 30)".into(),
            });
            login.choose(i - usize::from(i < 4));
        }
        if name == "mail" {
            login.mailed(true, 0);
        }
        named.push((name, login));
    }
    for (name, state) in [
        ("preparing", None),
        ("key", Some(Enrollment::Key(origin()))),
        ("key-again", Some(Enrollment::Key(origin()))),
        ("totp", Some(key())),
        (
            "codes",
            Some(Enrollment::Save(vec![
                Secret::new(
                    "EXAMPLE-EXAMPLE-EXAMPLE-EXAMPLE".into()
                );
                10
            ])),
        ),
    ] {
        let mut login = Login::new(w, h, String::new());
        login.enrollment(choose(true, true));
        login.trusted_device(14, false);
        if let Some(state) = state {
            login.enrollment(state);
        }
        if name == "key-again" {
            // The longest there is.
            login.enrollment(Enrollment::Again("Została ostatnia próba PIN-u. Kolejny błędny PIN zablokuje klucz, a wyzerowanie go usunie wszystkie zapisane na nim klucze dostępu. Wpisz PIN jeszcze raz tylko wtedy, gdy masz pewność."));
        }
        named.push((name, login));
    }
    for (name, way) in [("new-passkey", 1), ("new-mail", 2)] {
        let mut login = Login::new(w, h, String::new());
        login.enrollment(choose(true, true));
        login.trusted_device(14, false);
        login.choose(way);
        named.push((name, login));
    }
    let mut reset = Login::new(w, h, String::new());
    reset.enrollment(Enrollment::Choose {
        email: false,
        passkey: false,
        recovery: true,
        account: "maja".into(),
    });
    named.push(("operator", reset));
    let mut checking = Login::new(w, h, origin());
    assert!(checking.start().is_some());
    named.push(("checking", checking));
    named.push(("loading", Login::waiting(w, h, origin())));
    for (name, stop) in [
        ("stopped", Stop::Unreachable),
        ("offline-app", Stop::Offline),
        ("unreadable", Stop::Unreadable),
        ("banned", Stop::Shut(stellarr_client::Shut::Banned)),
    ] {
        let mut login = Login::waiting(w, h, origin());
        login.stopped(stop);
        named.push((name, login));
    }
    for (name, pinned) in [("certificate", None), ("renewed", Some([0x5c; 32]))] {
        let mut login = Login::new(w, h, origin());
        login.certificate(refusal(pinned));
        named.push((name, login));
    }
    named
}

fn refusal(pinned: Option<[u8; 32]>) -> Refusal {
    Refusal {
        origin: "https://chat.example.test".into(),
        host: "chat.example.test".into(),
        seen: [0xab; 32],
        pinned,
    }
}

#[test]
fn a_certificate_is_trusted_only_by_its_own_button() {
    let mut login = Login::new(640, 900, "https://chat.example.test".into());
    assert!(login.start().is_some());
    login.certificate(refusal(None));
    assert!(login.page == Page::Certificate && !login.busy);
    assert_eq!(ids(&login), [Id::Trust, Id::Change, Id::Language]);
    // Enter with nothing chosen trusts nothing.
    assert!(login.event(Event::Key(Key::Enter)).is_none());
    let Some(LoginAction::Trust(trusted)) = click(&mut login, Id::Trust) else {
        panic!("trust was not asked for")
    };
    assert_eq!(trusted, refusal(None));
    // Trusted, it signs in with the session kept for the instance, if any.
    assert!(matches!(
        login.trusted(),
        Some(LoginAction::Connect {
            access: Access::Restore,
            ..
        })
    ));
    assert!(login.busy && login.probing && login.certificate.is_none());
    assert_eq!(login.value(Field::Origin), "https://chat.example.test");
    // A changed certificate offers leaving first and trust after it.
    login.certificate(refusal(Some([1; 32])));
    assert_eq!(ids(&login), [Id::Change, Id::Trust, Id::Language]);
    login.event(Event::Key(Key::Escape));
    assert_eq!(login.page, Page::Instance);
}

#[test]
fn a_light_page_gets_a_dark_mark_and_an_edge_round_its_sticker() {
    for light in [false, true] {
        let theme = DeviceTheme::new(stellarr_client::chat_ops::appearance::Theme {
            light,
            ..Default::default()
        });
        let mut list = Surface::recorder(680, 900);
        signing_in(680, 900).draw(&mut list, &theme);
        let drawn = list.commands();
        let mark = drawn.iter().find(|c| c.color == theme.tones.mark);
        assert_eq!(mark.expect("the mark").color.r < 128, light);
        let cast = |c: &Color| c.a > 0 && theme.tones.sticker.contains(c);
        let shadow = drawn.iter().rposition(|c| cast(&c.color));
        let sticker = drawn.iter().position(|c| c.picture.is_some());
        assert_eq!(shadow.is_some_and(|at| Some(at) < sticker), light);
    }
}

#[test]
#[ignore = "measures the first sign-in frame; run with --nocapture"]
fn first_frame_cost() {
    use std::time::{Duration, Instant};
    let mut samples: Vec<[Duration; 3]> = Vec::new();
    for _ in 0..111 {
        let start = Instant::now();
        let login = Login::new(1280, 800, String::new());
        let built = start.elapsed();
        let mut list = Surface::recorder(1280, 800);
        login.draw(&mut list, &DeviceTheme::default());
        let recorded = start.elapsed();
        let mut cpu = Surface::new(1280, 800);
        login.draw(&mut cpu, &DeviceTheme::default());
        samples.push([built, recorded - built, start.elapsed() - recorded]);
    }
    let cold = samples.remove(0);
    samples.drain(..10);
    for (i, name) in ["construct", "record", "cpu draw"].iter().enumerate() {
        let mut column: Vec<_> = samples.iter().map(|s| s[i].as_micros()).collect();
        column.sort_unstable();
        println!(
            "first frame {name}: cold={} p50={} p95={} max={} us",
            cold[i].as_micros(),
            column[49],
            column[94],
            column[99]
        );
    }
}

#[test]
#[ignore = "write synthetic native previews to STELLARR_PREVIEW_DIR"]
fn preview_account() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    use language::Locale::*;
    for (locale, tag) in [(Pl, "pl"), (En, "en"), (De, "de")] {
        language::sign_in(locale);
        for (w, h) in [(320, 720), (680, 900), (1280, 800)] {
            for (name, mut login) in sample(w, h) {
                if name == "signin" {
                    login.set(Field::Identifier, "ola");
                    login.problem = Some((None, web!("auth.login.missing").into()));
                }
                // The provider buttons sit under the form: shown scrolled
                // to the end, with what the page says under them.
                if matches!(name, "providers" | "register-providers") {
                    login.scroll = login.max_scroll();
                }
                let mut surface = Surface::new(w, h);
                login.draw(&mut surface, &DeviceTheme::default());
                let mut file = std::io::BufWriter::new(
                    std::fs::File::create(dir.join(format!("{tag}-{name}-{w}.ppm"))).unwrap(),
                );
                write!(file, "P6\n{w} {h}\n255\n").unwrap();
                for pixel in surface.pixels().as_chunks::<4>().0 {
                    file.write_all(&pixel[..3]).unwrap()
                }
                file.flush().unwrap();
            }
        }
    }
    language::sign_in(Pl);
}

#[test]
fn each_provider_is_offered_in_the_servers_order_with_the_webs_names() {
    let login = probed(1280, 800, with_providers("", true));
    assert_eq!(login.page, Page::SignIn);
    assert_eq!(
        alternatives(&login),
        [
            (Id::Passkey, web!("auth.login.passkeyFull").to_owned()),
            (Id::Provider(0), "Zaloguj się przez Firma".to_owned()),
            (Id::Provider(1), "Zaloguj się przez Praca".to_owned()),
            (Id::Provider(2), "Zaloguj się przez Laboratorium".to_owned()),
        ]
    );
    // Two to a row as on the web: the passkey beside the first provider.
    let row = |id| login.rect(id).unwrap();
    assert_eq!(row(Id::Passkey).y, row(Id::Provider(0)).y);
    assert!(row(Id::Provider(1)).y > row(Id::Passkey).y);
    assert_eq!(row(Id::Provider(1)).y, row(Id::Provider(2)).y);
    // No passkey here: the providers alone, an odd last one across the row.
    let login = probed(
        1280,
        800,
        Facts {
            providers: vec![provider("default", "Firma", true)],
            ..facts("", false, false)
        },
    );
    assert_eq!(
        alternatives(&login),
        [(Id::Provider(0), "Zaloguj się przez Firma".to_owned())]
    );
    assert_eq!(
        login.rect(Id::Provider(0)).unwrap().width,
        login.rect(Id::Submit).unwrap().width
    );
    language::sign_in(language::Locale::De);
    assert_eq!(alternatives(&login)[0].1, "Mit Firma anmelden");
    language::sign_in(language::Locale::Pl);
}

#[test]
fn a_provider_signs_in_through_the_browser_and_can_be_left() {
    let mut login = probed(680, 900, with_providers("Nocna ekipa", false));
    type_in(&mut login, Field::Password, "never sent");
    let Some(LoginAction::Connect {
        access: Access::Provider { login: route, join },
        origin,
        username,
        password,
    }) = click(&mut login, Id::Provider(1))
    else {
        panic!("no provider sign-in");
    };
    assert_eq!(route, "/api/auth/oidc/work/login");
    assert_eq!(join, None);
    assert_eq!(origin, "https://example.test");
    assert!(username.is_empty() && password.is_empty());
    // While the browser is open the page waits, with a way out.
    let shown = ids(&login);
    assert!(shown.contains(&Id::Cancel) && !shown.contains(&Id::Submit));
    assert!(!shown.iter().any(|id| matches!(id, Id::Provider(_))));
    assert!(login.activate(Id::Provider(0)).is_none());
    assert!(matches!(
        click(&mut login, Id::Cancel),
        Some(LoginAction::Cancel)
    ));
    // Run out or refused: the page says why and offers the buttons again.
    login.error("Link wygasł. Rozpocznij logowanie ponownie.");
    assert!(ids(&login).contains(&Id::Provider(2)));
    // A sign-in that came from an invite still joins it.
    login.joining = Some(("Ab_9".into(), "Nocna ekipa".into()));
    assert!(matches!(
        click(&mut login, Id::Provider(2)),
        Some(LoginAction::Connect {
            access: Access::Provider { join: Some(code), .. },
            ..
        }) if code == "Ab_9"
    ));
}

#[test]
fn registration_offers_the_providers_that_make_accounts() {
    let mut login = probed(680, 900, with_providers("", true));
    login.preview = Some(preview());
    login.go(Page::Invite);
    assert!(ids(&login).contains(&Id::Provider(1)), "to sign in with");
    login.go(Page::Register);
    let offered: Vec<_> = login
        .hits()
        .into_iter()
        .filter(|h| matches!(h.id, Id::Provider(_)))
        .map(|h| (h.id, h.label))
        .collect();
    assert_eq!(
        offered,
        [
            (
                Id::Provider(0),
                "Załóż przez dostawcę Firma, bez hasła".to_owned()
            ),
            (
                Id::Provider(2),
                "Załóż przez dostawcę Laboratorium, bez hasła".to_owned()
            ),
        ]
    );
    // Wide, one under another, under the form.
    let (first, second) = (
        login.rect(Id::Provider(0)).unwrap(),
        login.rect(Id::Provider(2)).unwrap(),
    );
    assert_eq!(first.width, login.rect(Id::Submit).unwrap().width);
    assert!(first.y > login.rect(Id::Submit).unwrap().y && second.y > first.y);
    // The web's own address for it, finished in the browser.
    assert!(matches!(
        click(&mut login, Id::Provider(2)),
        Some(LoginAction::Open(url))
            if url == "https://example.test/api/auth/oidc/lab/login?returnUrl=%2Fregister%3Fwith%3Dprovider"
    ));
    assert!(login.notice.contains("Laboratorium"));
    assert_eq!(login.page, Page::Register);
    assert!(!login.busy);
    // An instance whose providers make no accounts shows none.
    let mut login = probed(
        680,
        900,
        Facts {
            providers: vec![provider("work", "Praca", false)],
            ..facts("", false, true)
        },
    );
    login.go(Page::Register);
    assert!(!ids(&login).iter().any(|id| matches!(id, Id::Provider(_))));
}

#[test]
fn the_wheel_eases_a_page_and_less_motion_does_not() {
    let mut login = Login::new(400, 520, "https://example.test".into());
    login.go(Page::Register);
    let limit = login.max_scroll();
    assert!(limit > 240);
    // Without frames between inputs a notch scrolls at once.
    login.event(Event::Wheel(100));
    assert_eq!(login.scrolled(), 100);
    smooth_scrolling(true);
    // A clock that has not begun stands still.
    login.began = Instant::now() + Duration::from_secs(60);
    login.event(Event::Wheel(40));
    login.event(Event::Wheel(40));
    assert_eq!(login.scrolled(), 100, "on its way");
    login.began = Instant::now() - Duration::from_secs(1);
    assert_eq!(login.scrolled(), 180, "both notches");
    // It stops at the page's end, and what scrolls next starts from there.
    login.event(Event::Wheel(9000));
    login.began -= Duration::from_secs(1);
    assert_eq!(login.scrolled(), limit);
    login.event(Event::Scroll(-10));
    assert_eq!(login.scrolled(), limit - 10);
    login.set_calm(true);
    login.event(Event::Wheel(-40));
    assert_eq!(login.scrolled(), limit - 50);
    // Set to one screen at a time, a notch is a page.
    login.event(Event::WheelPage(-1.));
    let page = crate::smooth::page_step(520) as i32;
    assert_eq!(login.scrolled(), (limit - 50 - page).max(0));
    smooth_scrolling(false);
}

#[test]
fn a_refusal_that_moves_the_form_leaves_nothing_lit_under_the_pointer() {
    let mut login = Login::new(1280, 800, "https://example.test".into());
    let submit = login.rect(Id::Submit).unwrap();
    login.event(Event::Move(submit.x + 40, submit.y + 4));
    assert_eq!(login.cursor(), Cursor::Pointer);
    login.event(Event::Down);
    assert!(login.event(Event::Up).is_none(), "nothing was typed");
    // The message stands where the button was.
    assert!(login.rect(Id::Submit).unwrap().y > submit.y + 4);
    assert_eq!(login.cursor(), Cursor::Default);
    login.event(Event::Down);
    assert_eq!(login.focus.pressed, None);
}

#[test]
fn a_reader_hears_which_field_was_refused_and_why() {
    let named = |login: &Login, name: &str| {
        let tree = crate::accessibility::Snapshot::new(1., Some(login), None);
        let mut items = tree.items.into_iter().map(|i| i.node);
        items.find(|n| n.label() == Some(name)).unwrap()
    };
    let mut login = Login::new(1280, 800, "https://example.test".into());
    login.go(Page::Register);
    let username = |login: &Login| named(login, web!("auth.register.username"));
    let hint = web!("auth.register.usernameHint");
    assert_eq!(username(&login).description(), Some(hint));
    login.problem = Some((Some(Field::Username), "Zajęta.".into()));
    let refused = username(&login);
    assert_eq!(refused.invalid(), Some(accesskit::Invalid::True));
    assert_eq!(refused.description(), Some(&*format!("{hint} Zajęta.")));
    assert!(named(&login, web!("auth.password")).invalid().is_none());
    // The line that stands for the form says that it is not all yet.
    let mut login = signing_in(1280, 800);
    login.opening();
    assert!(named(&login, web!("auth.login.checking")).is_busy());
}

/// Chrome's last rows of ink under the name and the heading, and its lines of
/// the sentence at the foot, which is half a pixel wider than a phone's page.
#[test]
fn the_page_puts_its_words_on_the_browsers_rows() {
    language::sign_in(language::Locale::Pl);
    for (w, h, name, heading, lines) in [
        (
            1280,
            800,
            (233, 156, 67, 34, 178),
            (190, 200, 140, 45, 239),
            1,
        ),
        (420, 720, (57, 56, 68, 34, 78), (18, 200, 122, 46, 239), 2),
    ] {
        let mut login = Login::new(w, h, "https://chat.example.test".into());
        login.facts = Some(facts("Stellarr", false, false));
        let mut s = Surface::new(w, h);
        login.draw(&mut s, &DeviceTheme::default());
        let at = |x: u32, y: u32| {
            let i = 4 * (y * w + x) as usize;
            [0, 1, 2].map(|k| i32::from(s.pixels()[i + k]))
        };
        for (x, y, wide, tall, last) in [name, heading] {
            let ground = at(x, y);
            let ink = |x, y| (0..3).any(|k| (at(x, y)[k] - ground[k]).abs() > 40);
            let row = (y..y + tall)
                .rev()
                .find(|&y| (x..x + wide).any(|x| ink(x, y)));
            assert_eq!(row, Some(last), "{w}");
        }
        let (_, said) = login.reading();
        let foot = said.iter().find(|s| s.words.starts_with("Nie masz konta?"));
        assert_eq!(foot.unwrap().rect.height, 21 * lines, "{w}");
    }
}

/// An invite pressed in the app of "czat.example".
fn led_to(origin: &str) -> Login {
    let invite = Invite {
        origin: origin.into(),
        code: "Ab_9".into(),
        url: format!("{origin}/invite/Ab_9"),
    };
    Login::invited(420, 680, invite, "https://czat.example".into())
}
/// The person goes on from that app, which is closed for it.
fn go_on(login: &mut Login) -> Option<LoginAction> {
    let action = click(login, Id::Submit);
    assert!(login.leave_app());
    action
}
#[test]
fn an_invite_to_another_instance_waits_at_its_address() {
    let mut login = led_to("https://inny.example");
    assert_eq!(login.page, Page::Instance);
    assert_eq!(login.value(Field::Origin), "https://inny.example");
    let (_, said) = login.reading();
    assert!(said.iter().any(|w| w.words.contains("czat.example")));
    // An Enter that was meant for the app goes back to it, and so does Escape.
    for back in [Key::Enter, Key::Escape] {
        assert!(matches!(
            login.event(Event::Key(back)),
            Some(LoginAction::Back(to)) if to == "https://czat.example"
        ));
    }
    // The person goes on, and the instance answers.
    assert!(matches!(
        go_on(&mut login),
        Some(LoginAction::Connect { access: Access::Restore, origin, .. })
            if origin == "https://inny.example"
    ));
    let next = login.recovery(Recovery::Instance(facts("Inny", false, true)));
    assert!(matches!(
        next,
        Some(LoginAction::Connect { access: Access::Invite { code }, origin, .. })
            if code == "Ab_9" && origin == "https://inny.example"
    ));
    login.recovery(Recovery::Invite(Some(preview())));
    assert_eq!(login.page, Page::Invite);
    // Read once, it is not asked about again, and the way back stays.
    assert!(login.unread_invite().is_none());
    click(&mut login, Id::Change);
    assert!(ids(&login).contains(&Id::Cancel));
}
#[test]
fn an_invites_page_stays_whatever_happens_to_the_app_behind_it() {
    let words = |login: &Login| login.reading().1.into_iter().map(|w| w.words);
    let over = |login: &Login| words(login).any(|w| w.contains("rozłączy się z czat.example"));
    let stays = |login: &mut Login| {
        assert_eq!(login.page, Page::Instance);
        assert_eq!(login.focus.focused, Some(Id::Cancel));
        let back = login.event(Event::Key(Key::Escape));
        assert!(matches!(back, Some(LoginAction::Back(to)) if to == "https://czat.example"));
    };
    let mut login = led_to("https://inny.example");
    assert!(login.over_app() && login.in_place_of_app().is_none());
    // Read anew, the app is stood for by its outline until it is there.
    login.opening();
    stays(&mut login);
    assert!(over(&login));
    assert_eq!(login.in_place_of_app().unwrap().page, Page::Loading);
    login.app_open();
    assert!(login.over_app() && login.in_place_of_app().is_none());
    login.stopped(Stop::Unreachable);
    stays(&mut login);
    assert!(!over(&login));
    let stopped = login.in_place_of_app().unwrap();
    assert_eq!(stopped.page, Page::Stopped(Stop::Unreachable));
    // Its session's end is told on the page, and the invite still leads on.
    let ends: [fn(&mut Login) -> Option<LoginAction>; 4] = [
        |login| login.restart("Sesja wygasła."),
        |login| {
            login.failed();
            None
        },
        |login| {
            login.certificate(refusal(None));
            None
        },
        |login| login.recovery(Recovery::Instance(facts("Czat", false, true))),
    ];
    for (i, end) in ends.into_iter().enumerate() {
        let mut login = led_to("https://inny.example");
        assert!(end(&mut login).is_none());
        stays(&mut login);
        assert!(words(&login).any(|w| w.contains("czat.example się zakończyło")));
        assert_eq!(login.problem.is_some(), i < 2);
        assert!(!login.over_app() && !login.leave_app());
        assert!(click(&mut login, Id::Submit).is_some());
        let next = login.recovery(Recovery::Instance(facts("Inny", false, true)));
        assert!(matches!(next, Some(LoginAction::Connect { .. })));
    }
    // Gone on from, the page is that of the new address alone.
    let mut login = led_to("https://inny.example");
    assert!(go_on(&mut login).is_some());
    login.certificate(refusal(None));
    assert_eq!(login.page, Page::Certificate);
}
#[test]
fn an_invite_goes_with_its_own_address_only() {
    let mut login = led_to("https://inny.example");
    login.kept = |_| true;
    // The session kept for the address opens the app there with the link.
    assert!(go_on(&mut login).is_some());
    assert_eq!(login.page, Page::Loading);
    assert_eq!(
        login.unread_invite().as_deref(),
        Some("https://inny.example/invite/Ab_9")
    );
    let mut login = led_to("https://inny.example");
    login.set(Field::Origin, "https://trzeci.example");
    assert!(go_on(&mut login).is_some());
    let next = login.recovery(Recovery::Instance(facts("Trzeci", false, true)));
    assert!(next.is_none() && login.page == Page::SignIn);
}
