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
    login.event(Event::Key(Key::Enter));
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
    login.enrollment(Enrollment::Choose {
        email: true,
        passkey: true,
    });
    assert_eq!(login.page, Page::Enroll);
    assert!(matches!(
        click(&mut login, Id::Way(2)),
        Some(LoginAction::Enroll(Enroll::Start { email: true }))
    ));
    login.enrollment(Enrollment::Enter(None));
    assert_eq!(login.focus.focused, Some(Id::Field(Field::Code)));
    assert!(login.event(Event::Text("12345".into())).is_none());
    assert!(
        matches!(login.event(Event::Text("6".into())), Some(LoginAction::Verify(0, code)) if code == "123456")
    );
    assert!(login.value(Field::Code).is_empty());
    login.enrollment(Enrollment::Save(vec![Secret::new("A".repeat(31)); 10]));
    assert!(login.event(Event::Key(Key::Escape)).is_none());
    let mut surface = Surface::new(320, 300);
    login.draw(&mut surface);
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
    login.enrollment(Enrollment::Choose {
        email: false,
        passkey: false,
    });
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
    login.enrollment(Enrollment::Choose {
        email: false,
        passkey: true,
    });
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
    for label in ["Continue", "Weiter", "Dalej"] {
        click(&mut login, Id::Language);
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
    assert_eq!(
        &ids(&login)[..6],
        [
            Id::Change,
            Id::Field(Field::Identifier),
            Id::Field(Field::Password),
            Id::Show,
            Id::Forgot,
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
    assert!(
        matches!(login.event(Event::Key(Key::Enter)), Some(LoginAction::Connect { access: Access::Register { code, founder: true, .. }, username, .. })
            if code.reveal() == "setup-code" && username == "owner")
    );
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
                login.draw(&mut list);
                let pictures = list
                    .commands()
                    .iter()
                    .filter(|c| c.picture.is_some())
                    .count();
                assert!(w < 960 || pictures > 0, "{:?} has no scene", login.page);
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
    let origin = || "https://chat.example.test".to_string();
    let mut pages = vec![Login::new(w, h, String::new()), Login::new(w, h, origin())];
    let mut register = Login::new(w, h, origin());
    register.set(Field::Invite, "abc");
    register.go(Page::Register);
    pages.push(register);
    for page in [Page::Setup, Page::Forgot, Page::Reset, Page::Changed] {
        let mut login = Login::new(w, h, origin());
        login.go(page);
        pages.push(login);
    }
    let mut challenge = Login::new(w, h, String::new());
    challenge.challenge_with_key(vec![
        way(WayKind::App, "Phone"),
        way(WayKind::Email, "Work"),
        way(WayKind::Recovery, ""),
    ]);
    pages.push(challenge);
    for state in [
        Enrollment::Choose {
            email: true,
            passkey: true,
        },
        Enrollment::Key(origin()),
        Enrollment::Enter(Some(Secret::new("DEMOEXAMPLEONLYX".repeat(2)))),
        Enrollment::Save(vec![
            Secret::new("EXAMPLE-EXAMPLE-EXAMPLE-EXAMPLE".into());
            10
        ]),
    ] {
        let mut login = Login::new(w, h, String::new());
        login.enrollment(state);
        pages.push(login);
    }
    pages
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
        login.draw(&mut list);
        let recorded = start.elapsed();
        let mut cpu = Surface::new(1280, 800);
        login.draw(&mut cpu);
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
    let names = [
        "instance",
        "signin",
        "register",
        "setup",
        "forgot",
        "reset",
        "changed",
        "challenge",
        "choose",
        "key",
        "totp",
        "codes",
    ];
    use language::Locale::*;
    for (locale, tag) in [(Pl, "pl"), (En, "en"), (De, "de")] {
        language::sign_in(locale);
        for (w, h) in [(320, 720), (680, 900), (1280, 800)] {
            for (mut login, name) in sample_pages(w, h).into_iter().zip(names) {
                if name == "signin" {
                    login.set(Field::Identifier, "ola");
                    login.problem = Some((None, web!("auth.login.missing").into()));
                }
                let mut surface = Surface::new(w, h);
                login.draw(&mut surface);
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
