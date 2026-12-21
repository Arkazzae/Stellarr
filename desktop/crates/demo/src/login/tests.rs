use super::*;
use stellarr_client::social::Secret;

fn way(kind: WayKind, name: &str) -> Way {
    Way {
        kind,
        name: name.into(),
        address: (kind == WayKind::Email).then(|| "a***@example.test".into()),
    }
}
fn ids(login: &Login) -> Vec<Id> {
    login.layout().0.into_iter().map(|h| h.id).collect()
}
fn click(login: &mut Login, id: Id) -> Option<LoginAction> {
    login.reveal(id);
    let r = login
        .rect(id)
        .unwrap_or_else(|| panic!("{id:?} not on {:?}", login.page));
    login.event(Event::Move(r.x + 1, r.y + 2));
    login.event(Event::Down);
    login.event(Event::Up)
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
        .layout()
        .0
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
        expires: Some("2027-01-31T12:00:00Z".into()),
    }
}
fn choose(email: bool, passkey: bool) -> Enrollment {
    Enrollment::Choose {
        email,
        passkey,
        recovery: false,
        account: String::new(),
    }
}
const KEY: &str = "DEMOEXAMPLEONLYXDEMOEXAMPLEONLYX";
/// The key and QR code the server's otpauth address gives.
fn key() -> Enrollment {
    let address = format!(
        "otpauth://totp/Stellarr%3Amaja?secret={KEY}&issuer=Stellarr&algorithm=SHA1&digits=6&period=30"
    );
    Enrollment::Enter(
        Some(Secret::new(KEY.into())),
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
fn signing_in(w: u32, h: u32) -> Login {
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
fn enrollment_requires_explicit_choice_and_backup_acknowledgment() {
    let mut login = Login::new(320, 300, String::new());
    login.enrollment(choose(true, true));
    assert_eq!(login.page, Page::Enroll);
    assert!(matches!(
        click(&mut login, Id::Way(2)),
        Some(LoginAction::Enroll(Enroll::Start { email: true }))
    ));
    login.enrollment(Enrollment::Enter(None, None));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Code)));
    assert!(login.event(Event::Text("12345".into())).is_none());
    assert!(
        matches!(login.event(Event::Text("6".into())), Some(LoginAction::Verify(0, code)) if code == "123456")
    );
    assert!(login.value(Field::Code).is_empty());
    login.enrollment(Enrollment::Save(vec![Secret::new("A".repeat(31)); 10]));
    assert!(login.event(Event::Key(Key::Escape)).is_none());
    let mut surface = Surface::new(320, 300);
    login.draw(&mut surface, &DeviceTheme::default());
    assert!(click(&mut login, Id::Submit).is_none());
    assert_eq!(login.focus.focused, Some(Id::Saved));
    login.event(Event::Text(" ".into()));
    assert!(login.saved);
    assert!(matches!(
        click(&mut login, Id::Submit),
        Some(LoginAction::Enroll(Enroll::Acknowledge))
    ));
    login.error("");
    assert!(login.enrollment.is_none());
    assert_eq!(login.page, Page::Instance);
}

#[test]
fn challenge_routes_email_and_recovery_and_clears_code() {
    let mut login = signing_in(320, 300);
    login.challenge(vec![
        way(WayKind::Email, "Work"),
        way(WayKind::Recovery, ""),
    ]);
    assert_eq!(login.page, Page::Challenge);
    assert!(!ids(&login).contains(&Id::Show));
    assert!(matches!(
        click(&mut login, Id::Send),
        Some(LoginAction::SendEmail(0))
    ));
    login.challenge_message(language::worker_message(stellarr_client::CODE_SENT));
    assert!(!login.notice.is_empty() && login.problem.is_none());
    click(&mut login, Id::Field(Field::Code));
    assert!(
        matches!(login.event(Event::Text("12-34 56".into())), Some(LoginAction::Verify(0, code)) if code == "123456")
    );
    assert!(login.value(Field::Code).is_empty());
    assert!(login.busy);
    login.challenge_message(language::worker_message(
        "Sprawdź kod lub rozpocznij logowanie ponownie.",
    ));
    click(&mut login, Id::Way(1));
    assert!(login.code_is_text());
    login.event(Event::Text("abcd-1234".into()));
    assert!(
        matches!(login.event(Event::Key(Key::Enter)), Some(LoginAction::Verify(1, code)) if code == "abcd-1234")
    );
    assert!(login.value(Field::Code).is_empty());
    assert!(matches!(
        login.event(Event::Key(Key::Escape)),
        Some(LoginAction::Cancel)
    ));
    assert!(login.ways.is_empty());
    assert_eq!(login.page, Page::SignIn);
}

#[test]
fn wrong_mfa_code_keeps_the_step_and_empties_the_cells() {
    let mut login = signing_in(680, 900);
    login.challenge(vec![way(WayKind::App, "Phone"), way(WayKind::Recovery, "")]);
    login.event(Event::Text("111111".into()));
    assert!(login.busy);
    login.challenge_message(language::worker_message(
        "Sprawdź kod lub rozpocznij logowanie ponownie.",
    ));
    assert_eq!(login.page, Page::Challenge);
    assert!(!login.busy && login.value(Field::Code).is_empty());
    assert!(matches!(login.problem, Some((Some(Field::Code), _))));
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
        click(&mut login, Id::Cancel),
        Some(LoginAction::Cancel)
    ));
    login.challenge(vec![way(WayKind::Recovery, "")]);
    login.enrollment(choose(false, false));
    login.recovery(Recovery::Reset);
    assert_eq!(login.page, Page::SignIn);
    assert!(login.ways.is_empty() && login.enrollment.is_none());
    // Settings open a fresh overlay for the step and must still get it.
    let mut overlay = Login::new(320, 640, String::new());
    overlay.challenge(vec![way(WayKind::Recovery, "")]);
    assert_eq!(overlay.page, Page::Challenge);
}

#[test]
fn native_passkey_prompts_are_explicit_and_never_send_passwords() {
    let origin = "https://chat.example";
    let mut login = Login::new(320, 300, origin.into());
    type_in(&mut login, Field::Password, "unused");
    assert!(
        matches!(click(&mut login, Id::Passkey), Some(LoginAction::Connect { access: Access::Passkey, password, .. }) if password.is_empty())
    );
    assert!(login.value(Field::Password).is_empty());
    let mut login = Login::new(320, 300, String::new());
    login.enrollment(choose(false, true));
    assert!(matches!(
        click(&mut login, Id::Way(1)),
        Some(LoginAction::Enroll(Enroll::Passkey))
    ));
    login.enrollment(Enrollment::Key(origin.into()));
    assert!(!ids(&login).contains(&Id::Show));
    assert!(matches!(
        click(&mut login, Id::Submit),
        Some(LoginAction::Enroll(Enroll::UseKey(_)))
    ));
    let mut login = Login::new(320, 300, String::new());
    login.challenge_with_key(vec![way(WayKind::Recovery, "")]);
    assert_eq!(login.focus.focused, Some(Id::Passkey));
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Enroll(Enroll::Passkey))
    ));
}

#[test]
fn narrow_prompt_requires_every_line_of_the_origin_before_authentication() {
    let origin = format!(
        "https://{}example.test:8443",
        format!("{}.", "m".repeat(48)).repeat(4)
    );
    let mut login = Login::new(320, 300, String::new());
    login.enrollment(Enrollment::Key(origin.clone()));
    assert!(login.more_origin());
    let mut shown = String::new();
    loop {
        let room = pages::plate_width(login.geometry().w);
        for line in wrap(&origin, 13, room).skip(login.code_page).take(4) {
            assert!(super::width(line, 13) <= room);
            shown.push_str(line);
        }
        if !login.more_origin() {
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
            .layout()
            .0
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
        let (language, demo) = (
            login.rect(Id::Language).unwrap(),
            login.rect(Id::Demo).unwrap(),
        );
        assert!(language.intersection(demo).is_none());
    }
}

#[test]
fn keyboard_demo_and_password_visibility() {
    let mut login = Login::new(420, 680, String::new());
    assert_eq!(ids(&login).last(), Some(&Id::Demo));
    login.event(Event::Tab { reverse: true });
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Demo)
    ));
    login.event(Event::Tab { reverse: false });
    login.event(Event::Text("https://example.test".into()));
    login.event(Event::Key(Key::Enter));
    login.recovery(Recovery::Instance(facts("Stellarr", false, true)));
    assert_eq!(
        &ids(&login)[..7],
        [
            Id::Change,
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
    assert_eq!(ids(&login), [Id::Cancel]);
    login.recovery(Recovery::Invite(Some(preview())));
    assert_eq!(login.page, Page::Invite);
    login.event(Event::Key(Key::Enter));
    assert_eq!(login.page, Page::Register);
    assert_eq!(login.value(Field::Invite), "Ab_9");
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Display)));
    login.event(Event::Text("Łukasz Żółć".into()));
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
    assert!(login.value(Field::Password).is_empty());
    login.error("Sprawdź dane");
    assert_eq!(login.page, Page::Register);
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Password)));
}

#[test]
fn owner_setup_asks_for_the_code_first() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    click(&mut login, Id::Owner);
    assert_eq!(login.page, Page::Setup);
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Setup)));
    login.event(Event::Key(Key::Enter));
    assert!(matches!(login.problem, Some((Some(Field::Setup), _))));
    login.event(Event::Text("setup-code".into()));
    type_in(&mut login, Field::Display, "Owner");
    type_in(&mut login, Field::Email, "owner@example.test");
    type_in(&mut login, Field::Password, "kotek mruczy w oknie");
    assert!(login.event(Event::Key(Key::Enter)).is_none());
    assert_eq!(login.page, Page::Server);
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Server)));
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
    login.event(Event::Key(Key::Enter));
    type_in(&mut login, Field::Password, "kotek mruczy w oknie");
    login.event(Event::Key(Key::Enter));
    assert!(login.event(Event::Key(Key::Enter)).is_some());
    login.founded(Some("http://localhost:8080/invite/Ab-1".into()));
    assert_eq!(login.page, Page::Founded);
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
            Id::Back
        ]
    );
    login.event(Event::Tab { reverse: false });
    login.event(Event::Tab { reverse: false });
    login.event(Event::Tab { reverse: false });
    assert_eq!(login.focus.focused, Some(Id::Voice));
    login.event(Event::Key(Key::Enter));
    assert!(!login.voice && !ids(&login).contains(&field(Field::Voice)));
    login.preview = Some(Some(preview()));
    login.go(Page::Invite);
    assert_eq!(ids(&login), [Id::Submit, Id::Account, Id::Home]);
    login.link = Some("https://example.test/invite/x".into());
    login.go(Page::Founded);
    assert_eq!(ids(&login), [Id::Copy, Id::Submit]);
    login.go(Page::Offline);
    assert_eq!(ids(&login), [Id::Submit, Id::Change]);
    login.go(Page::Redeem);
    assert_eq!(
        ids(&login),
        [field(Field::Recovery), Id::Show, Id::Submit, Id::Home]
    );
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
    assert!(login.geometry().scene.is_none());
    assert_eq!(ids(&login), [Id::Submit, Id::Change]);
    assert_eq!(login.focus.focused, Some(Id::Submit));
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
fn instance_answers_lead_to_setup_sign_in_or_offline() {
    let mut login = Login::new(680, 900, String::new());
    login.event(Event::Text("chat.example.test".into()));
    login.event(Event::Key(Key::Enter));
    login.error(&offline());
    assert_eq!(login.page, Page::Offline);
    assert!(login.geometry().scene.is_none());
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
    assert!(
        !shown.contains(&Id::Passkey)
            && !shown.iter().any(|id| matches!(id, Id::Provider(_)))
            && !shown.contains(&Id::Owner)
    );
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
    assert!(!ids(&login).contains(&Id::Invite));
    type_in(&mut login, Field::Password, "secret password");
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect { access: Access::Join { code }, username, .. }) if code == "Ab_9" && username == "qa"
    ));
}

#[test]
fn operator_recovery_credential_is_masked_and_redeemed() {
    let mut login = signing_in(320, 640);
    login.recovery(Recovery::Redeem);
    assert_eq!(login.page, Page::Redeem);
    assert!(Field::Recovery.secret());
    login.event(Event::Key(Key::Enter));
    assert!(matches!(login.problem, Some((Some(Field::Recovery), _))));
    login.event(Event::Text("CANARY-CREDENTIAL-0001".into()));
    assert!(!login.shown_value(Field::Recovery).0.contains("CANARY"));
    assert!(matches!(
        login.event(Event::Key(Key::Enter)),
        Some(LoginAction::Connect { access: Access::Redeem { credential }, .. }) if credential.reveal() == "CANARY-CREDENTIAL-0001"
    ));
    assert!(login.value(Field::Recovery).is_empty());
    login.error(&refused(entry::REDEEM_REFUSED));
    assert_eq!(login.page, Page::Redeem);
    assert!(
        matches!(login.problem, Some((Some(Field::Recovery), ref m)) if m == web!("auth.recover.invalid"))
    );
    // A late redeem prompt after going back is ignored.
    click(&mut login, Id::Home);
    login.recovery(Recovery::Redeem);
    assert_eq!(login.page, Page::SignIn);
}

#[test]
fn the_operator_credential_can_be_shown_like_a_password() {
    let mut login = signing_in(320, 640);
    login.recovery(Recovery::Redeem);
    type_in(&mut login, Field::Recovery, "CANARY-CREDENTIAL-0001");
    assert!(!login.shown_value(Field::Recovery).0.contains("CANARY"));
    let show = login.layout().0.into_iter().find(|h| h.id == Id::Show);
    assert_eq!(show.unwrap().label, "Pokaż kod odzyskiwania");
    click(&mut login, Id::Show);
    assert_eq!(
        login.shown_value(Field::Recovery).0,
        "CANARY-CREDENTIAL-0001"
    );
    login.event(Event::Blur);
    assert!(!login.shown_value(Field::Recovery).0.contains("CANARY"));
    click(&mut login, Id::Show);
    click(&mut login, Id::Home);
    assert!(!login.shown && login.value(Field::Recovery).is_empty());
}

#[test]
fn keep_me_signed_in_is_the_webs_box_checked_at_first() {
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
    // An account made here is kept; the operator's credential never is.
    login.error("");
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
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Code)));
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
    login.challenge_message(language::worker_message(
        "Sprawdź kod lub rozpocznij logowanie ponownie.",
    ));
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
    login.challenge_with_key(vec![way(WayKind::App, "Phone"), way(WayKind::Recovery, "")]);
    login.trusted_device(30, true);
    let order = ids(&login);
    // The button and the divider come first; the code keeps the focus.
    assert_eq!(order[0], Id::Trusted);
    assert!(order.contains(&Id::Remember));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Code)));
    let label = |login: &Login, id: Id| {
        login
            .layout()
            .0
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
    assert!(login.activate(Id::Passkey).is_none());
    login.challenge_message(language::worker_message(
        "Sprawdź kod lub rozpocznij logowanie ponownie.",
    ));
    assert!(!login.busy && ids(&login).contains(&Id::Trusted));
    // The passkey way keeps the box above its button.
    click(&mut login, Id::Passkey);
    login.enrollment(Enrollment::Key("https://example.test".into()));
    assert!(ids(&login).contains(&Id::Remember));
}

#[test]
fn setting_a_step_up_offers_the_box_with_each_way() {
    let mut login = signing_in(680, 900);
    login.enrollment(choose(true, true));
    login.trusted_device(14, false);
    let order = ids(&login);
    let at = |id: Id| order.iter().position(|&i| i == id).unwrap();
    // A passkey is made from its row, so the box is on the list too.
    assert!(at(Id::Way(2)) < at(Id::Remember));
    assert!(matches!(
        click(&mut login, Id::Remember),
        Some(LoginAction::Enroll(Enroll::Remember(true)))
    ));
    assert!(matches!(
        click(&mut login, Id::Way(0)),
        Some(LoginAction::Enroll(Enroll::Start { email: false }))
    ));
    login.enrollment(key());
    // Above the code, which goes by itself at its sixth digit; still ticked.
    let order = ids(&login);
    let at = |id: Id| order.iter().position(|&i| i == id).unwrap();
    assert!(at(Id::Copy) < at(Id::Remember) && at(Id::Remember) < at(Id::Field(Field::Code)));
    assert!(login.remember);
    // A new step starts unticked.
    login.enrollment(choose(false, false));
    assert!(!login.remember && login.trust.is_none());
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
        assert_eq!(ids(&login), [Id::Change, Id::Language]);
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
        assert!(ids(&login).is_empty());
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
fn an_operator_reset_names_the_step_and_the_codes_file() {
    let mut login = Login::new(320, 640, String::new());
    login.enrollment(Enrollment::Choose {
        email: false,
        passkey: false,
        recovery: true,
        account: "maja/../x".into(),
    });
    assert_eq!(login.enroll_titles().0, web!("auth.enroll.recoveryTitle"));
    login.enrollment(key());
    assert_eq!(login.enroll_titles().0, web!("auth.enroll.recoveryTitle"));
    // The QR code stands above the key, so the page grows by its square.
    let with = login.measure().1;
    login.enrollment(Enrollment::Enter(Some(Secret::new(KEY.into())), None));
    assert!(with >= login.measure().1 + 176);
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
    assert_eq!(overlay.enroll_titles().0, web!("auth.enroll.title"));
    assert!(matches!(
        click(&mut overlay, Id::Download),
        Some(LoginAction::Download { name, text }) if name == "stellarr-recovery-codes.txt" && text.reveal().starts_with("Kody zapasowe Stellarr. ")
    ));
}

#[test]
fn reset_keeps_origin_and_hides_the_link() {
    let mut login = Login::new(320, 640, "https://example.test".into());
    type_in(&mut login, Field::Identifier, "qa@example.test");
    click(&mut login, Id::Forgot);
    assert_eq!(login.value(Field::Email), "qa@example.test");
    assert!(
        matches!(login.event(Event::Key(Key::Enter)), Some(LoginAction::Connect { access: Access::Forgot { email }, origin, .. })
            if email == "qa@example.test" && origin == "https://example.test")
    );
    login.recovery(Recovery::Requested);
    assert_eq!(login.page, Page::Reset);
    assert_eq!(login.sent_to.as_deref(), Some("qa@example.test"));
    login.event(Event::Text("dummy".into()));
    assert_eq!(login.shown_value(Field::Token).0, "•••••");
    type_in(&mut login, Field::Password, "kotek mruczy w oknie");
    assert!(
        matches!(login.event(Event::Key(Key::Enter)), Some(LoginAction::Connect { access: Access::Reset { token }, password, .. })
            if token.reveal() == "dummy" && password == "kotek mruczy w oknie")
    );
    assert!(login.value(Field::Token).is_empty() && login.value(Field::Password).is_empty());
    login.recovery(Recovery::Reset);
    assert_eq!(login.page, Page::Changed);
    login.event(Event::Key(Key::Enter));
    assert_eq!(login.page, Page::SignIn);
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
    let mut providers = Login::new(w, h, origin());
    providers.facts = Some(with_providers("Nocna ekipa", true));
    named.push(("providers", providers));
    let mut waiting = Login::new(w, h, origin());
    waiting.facts = Some(with_providers("Nocna ekipa", true));
    waiting.activate(Id::Provider(1));
    named.push(("provider-waiting", waiting));
    let mut sign_up = Login::new(w, h, origin());
    sign_up.facts = Some(with_providers("Nocna ekipa", true));
    sign_up.preview = Some(Some(preview()));
    sign_up.go(Page::Register);
    sign_up.activate(Id::Provider(0));
    named.push(("register-providers", sign_up));
    let mut register = Login::new(w, h, origin());
    register.set(Field::Invite, "abc");
    register.preview = Some(Some(preview()));
    register.go(Page::Register);
    named.push(("register", register));
    for (name, page) in [
        ("setup", Page::Setup),
        ("server", Page::Server),
        ("forgot", Page::Forgot),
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
        login.preview = Some(preview);
        login.go(Page::Invite);
        named.push((name, login));
    }
    for (name, link) in [
        ("founded", Some("https://chat.example.test/invite/Ab_9XyZ")),
        ("local", Some("http://localhost:8080/invite/Ab_9XyZ")),
        ("nolink", None),
    ] {
        let mut login = Login::new(w, h, origin());
        login.set(Field::Server, "Nocna ekipa");
        login.link = link.map(str::to_owned);
        login.go(Page::Founded);
        named.push((name, login));
    }
    let mut pages: Vec<Login> = Vec::new();
    // A sign-in's step offers to remember the device; one the instance
    // remembers already also gets the button that answers with it.
    for known in [false, true] {
        let mut challenge = Login::new(w, h, String::new());
        challenge.challenge_with_key(vec![
            way(WayKind::App, "Phone"),
            way(WayKind::Email, "Work"),
            way(WayKind::Recovery, ""),
        ]);
        challenge.trusted_device(14, known);
        pages.push(challenge);
    }
    for state in [
        choose(true, true),
        Enrollment::Key(origin()),
        key(),
        Enrollment::Save(vec![
            Secret::new("EXAMPLE-EXAMPLE-EXAMPLE-EXAMPLE".into());
            10
        ]),
    ] {
        let mut login = Login::new(w, h, String::new());
        let offered = !matches!(state, Enrollment::Save(_));
        login.enrollment(state);
        if offered {
            login.trusted_device(14, false);
        }
        pages.push(login);
    }
    let rest = ["challenge", "trusted", "choose", "key", "totp", "codes"];
    named.extend(rest.into_iter().zip(pages));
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
    assert_eq!(ids(&login), [Id::Trust, Id::Change]);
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
    assert_eq!(ids(&login), [Id::Change, Id::Trust]);
    login.event(Event::Key(Key::Escape));
    assert_eq!(login.page, Page::Instance);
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
    assert!(login.value(Field::Password).is_empty());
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
    login.preview = Some(Some(preview()));
    login.go(Page::Register);
    let offered: Vec<_> = login
        .layout()
        .0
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
