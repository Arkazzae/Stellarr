use super::*;
use stellarr_client::chat_ops::security::{Account, Identity, Me, Method, Provider, Session};

const SECRET: &str = "AAAABBBBCCCCDDDD";

fn view() -> View {
    View {
        account: Account {
            has_password: true,
            methods: vec![Method {
                id: "m1".into(),
                kind: "totp".into(),
                name: "Telefon".into(),
                created_at: "2026-12-01T10:00:00Z".into(),
                ..Default::default()
            }],
            remaining_recovery_codes: 2,
            identities: vec![Identity {
                id: "i1".into(),
                provider_id: Some("p1".into()),
                name: "Konto".into(),
                created_at: "2026-11-01T10:00:00Z".into(),
            }],
            identity_providers: vec![
                Provider {
                    id: "p1".into(),
                    display_name: "Forgejo".into(),
                },
                Provider {
                    id: "p2".into(),
                    display_name: "Keycloak".into(),
                },
            ],
            passkey_available: true,
            email_code_available: true,
            ..Default::default()
        },
        sessions: vec![
            Session {
                id: "s1".into(),
                device: "Stellarr-Desktop/0.3.0 (Linux)".into(),
                current: true,
                ip_address: "192.0.2.1".into(),
                last_seen_at: "2026-12-21T10:00:00Z".into(),
                ..Default::default()
            },
            Session {
                id: "s2".into(),
                device: "Mozilla/5.0 (Windows NT 10.0) Firefox/133.0".into(),
                ip_address: "192.0.2.2".into(),
                last_seen_at: "2026-12-20T09:00:00Z".into(),
                ..Default::default()
            },
        ],
        me: Me {
            username: "maja".into(),
            email: Some("maja@example.test".into()),
        },
        ..Default::default()
    }
}

/// Enrolment asks which way to add, as the worker does in the settings.
fn choose(email: bool, passkey: bool) -> Enrollment {
    Enrollment::Choose {
        email,
        passkey,
        recovery: false,
        account: "maja".into(),
    }
}

/// A new authenticator key with the server's address for it.
fn enter() -> Enrollment {
    let address = format!("otpauth://totp/Stellarr:maja?secret={SECRET}&issuer=Stellarr");
    Enrollment::Enter(
        Some(Secret::new(SECRET.into())),
        stellarr_client::Qr::otpauth(&address, SECRET),
    )
}

fn way(kind: WayKind, name: &str) -> stellarr_client::Way {
    stellarr_client::Way {
        kind,
        name: name.into(),
        address: None,
    }
}

/// The profile the sheet asked for has come, so the next answer is the pane's.
fn profile_came(c: &mut ChatScene) {
    use stellarr_client::chat_ops::admin::{Account as Profile, Panel};
    let me = Profile::fixture("me", "Maja", "maja", "", "");
    c.chat_result(0, ResultView::Admin(Panel::Account(me)));
}

fn scene(w: u32, h: u32, page: Page) -> ChatScene {
    let mut c = ChatScene::connected(w, h, "Home".into(), "Me".into(), vec!["general".into()]);
    c.open_security(page);
    // The sheet asks for the profile; the pane asks for its list on its own.
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(
            0,
            Op::Admin(stellarr_client::chat_ops::admin::Request::Account)
        ))
    );
    assert_eq!(c.security_deadline(), Some(0));
    assert_eq!(c.poll_security(0), Some((0, Op::Security(Task::Overview))));
    c.chat_result(0, ResultView::Security(Box::new(view())));
    c
}

fn click(c: &mut ChatScene, target: Target) {
    let r = match c.step_pieces() {
        Some((_, list)) => list
            .iter()
            .filter_map(Piece::target)
            .find(|(_, t)| *t == target)
            .map(|(r, _)| r),
        None => c.security_control(target),
    }
    .unwrap_or_else(|| panic!("no {target:?} on screen"));
    c.event(
        Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2),
        0,
    );
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}

fn targets(c: &ChatScene) -> Vec<Target> {
    match c.step_pieces() {
        Some((_, list)) => list.iter().filter_map(Piece::target).map(|p| p.1).collect(),
        None => c.security_controls(),
    }
}

#[test]
fn removing_a_method_asks_first_and_runs_on_the_worker() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Remove(0));
    assert!(c.take_action().is_none());
    assert!(matches!(c.account.step, Some(Step::Confirm(_))));
    click(&mut c, Target::Primary);
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(
            0,
            Op::Security(Task::RemoveMethod("m1".into()))
        ))
    );
    assert!(c.security_waiting());
    // The worker asks for the password when the session is too old.
    c.security_password(None);
    c.event(Event::Text("hunter-sample".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    let Some(Action::Ceremony(Ceremony::Password(given))) = c.take_action() else {
        panic!("no password sent")
    };
    assert_eq!(given.reveal(), "hunter-sample");
    assert!(c.account.inputs.iter().all(|d| d.body.is_empty()));
    // A wrong password asks again and says why.
    c.security_password(Some(say::WRONG_PASSWORD));
    assert!(matches!(
        c.account.step,
        Some(Step::Password(Some(say::WRONG_PASSWORD)))
    ));
    let mut done = view();
    done.account.methods.clear();
    done.message = Some(say::METHOD_REMOVED);
    c.chat_result(0, ResultView::Security(Box::new(done)));
    assert!(!c.security_waiting());
    assert!(c.account.step.is_none());
    // The list without it says so itself, as on the web.
    assert_eq!(c.account.note, None);
}

#[test]
fn a_wrong_code_keeps_the_step_and_clears_the_code() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Way(Way::Totp));
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Security(Task::Enroll)))
    );
    // The way chosen on the pane answers the worker's question by itself.
    assert_eq!(
        c.security_enrollment(choose(true, true)),
        Some(Ceremony::Start { email: false })
    );
    c.security_enrollment(enter());
    let Some(Step::Enter(enter)) = &c.account.step else {
        panic!("no code step")
    };
    assert!(enter.qr.as_ref().is_some_and(|q| q.size() >= 21));
    c.account.focus = Some(Target::Step(1));
    c.event(Event::Text("Laptop".into()), 0);
    c.account.focus = Some(Target::Step(0));
    c.event(Event::Text("12a34".into()), 0);
    assert_eq!(c.account.inputs[0].body, "1234");
    assert!(c.take_action().is_none());
    c.event(Event::Text("56".into()), 0);
    let Some(Action::Ceremony(Ceremony::Verify(0, code, name))) = c.take_action() else {
        panic!("the sixth digit did not submit")
    };
    assert_eq!((code.reveal(), name.as_deref()), ("123456", Some("Laptop")));
    c.security_message("Sprawdź kod lub rozpocznij ponownie.");
    let Some(Step::Enter(enter)) = &c.account.step else {
        panic!("the step closed on a wrong code")
    };
    assert!(enter.error.is_some());
    assert!(c.account.inputs[0].body.is_empty());
    assert!(c.security_waiting());
}

#[test]
fn a_new_method_can_remember_this_device_as_on_the_web() {
    let mut c = scene(680, 800, Page::Login);
    click(&mut c, Target::Way(Way::Passkey));
    c.take_action();
    c.security_enrollment(choose(true, true));
    assert!(matches!(c.account.step, Some(Step::Passkey)));
    // Only once the change offers it.
    assert!(!targets(&c).contains(&Target::Remember));
    c.security_trust(14);
    let order = targets(&c);
    let at = |t: Target| order.iter().position(|&o| o == t).unwrap();
    assert!(
        at(Target::Step(1)) < at(Target::Remember) && at(Target::Remember) < at(Target::Primary)
    );
    let said = |c: &ChatScene| {
        let (_, list) = c.step_pieces().unwrap();
        list.iter().find_map(|p| match p {
            Piece::Check(_, Target::Remember, on, label) => Some((*on, label.clone())),
            _ => None,
        })
    };
    assert_eq!(
        said(&c),
        Some((
            false,
            "Nie pytaj o kod na tym urządzeniu przez 14 dni".into()
        ))
    );
    click(&mut c, Target::Remember);
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Remember(true)))
    );
    assert_eq!(said(&c).map(|s| s.0), Some(true));
    click(&mut c, Target::Primary);
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Passkey(None)))
    );
    // An app or mail code goes by itself at its sixth digit, so the box,
    // still ticked, comes before it.
    c.security_enrollment(enter());
    let order = targets(&c);
    let at = |t: Target| order.iter().position(|&o| o == t).unwrap();
    assert!(
        at(Target::Step(1)) < at(Target::Remember) && at(Target::Remember) < at(Target::Step(0))
    );
    assert_eq!(said(&c).map(|s| s.0), Some(true));
    // The next change starts unticked and asks again.
    c.chat_result(0, ResultView::Security(Box::new(view())));
    click(&mut c, Target::Way(Way::Totp));
    c.take_action();
    c.security_enrollment(choose(true, true));
    c.security_enrollment(enter());
    assert!(!targets(&c).contains(&Target::Remember));
}

#[test]
fn an_expired_step_ends_the_change_but_not_the_session() {
    let mut c = scene(680, 700, Page::Login);
    click(&mut c, Target::Regenerate);
    click(&mut c, Target::Primary);
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Security(Task::Regenerate)))
    );
    c.security_challenge(
        vec![way(WayKind::App, "Telefon"), way(WayKind::Recovery, "")],
        true,
    );
    assert!(targets(&c).contains(&Target::Passkey));
    c.security_cancelled();
    c.chat_result(0, ResultView::Error(say::EXPIRED));
    assert!(!c.security_waiting());
    assert!(c.account.step.is_none());
    assert_eq!(c.account.page, Some(Page::Login));
    assert_eq!(c.account.note, Some((Spot::Steps, true, say::EXPIRED)));
    // A cancelled change says nothing.
    click(&mut c, Target::Regenerate);
    click(&mut c, Target::Primary);
    c.take_action();
    c.chat_result(0, ResultView::Error(say::CANCELLED));
    assert_eq!(c.account.note, None);
}

#[test]
fn codes_are_shown_once_and_need_saving() {
    let mut c = scene(320, 680, Page::Login);
    click(&mut c, Target::Regenerate);
    click(&mut c, Target::Primary);
    c.take_action();
    let codes = (0..10)
        .map(|i| Secret::new(format!("sample-{i}")))
        .collect();
    c.security_enrollment(Enrollment::Save(codes));
    click(&mut c, Target::Primary);
    assert!(c.take_action().is_none(), "done before saving");
    click(&mut c, Target::Copy);
    let Some(Action::CopySecret(text)) = c.take_action() else {
        panic!("no copy")
    };
    assert!(text.reveal().contains("maja") && text.reveal().contains("sample-9"));
    assert!(!format!("{:?}", Action::CopySecret(text)).contains("sample"));
    c.event(Event::Key(Key::Escape), 0);
    assert!(matches!(c.account.step, Some(Step::Codes(_))));
    click(&mut c, Target::Saved);
    click(&mut c, Target::Primary);
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Acknowledge))
    );
}

#[test]
fn the_last_way_in_is_kept_with_the_web_message() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Unlink(0));
    click(&mut c, Target::Primary);
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(
            0,
            Op::Security(Task::Unlink("i1".into(), None))
        ))
    );
    c.chat_result(0, ResultView::Error(say::LAST_PROVIDER));
    assert_eq!(
        c.account.note,
        Some((Spot::Links, true, say::LAST_PROVIDER))
    );
    // A provider that is not linked offers its link button instead.
    let t = targets(&c);
    assert!(t.contains(&Target::Link(1)) && !t.contains(&Target::Link(0)));
}

#[test]
fn providers_are_linked_and_unlinked_as_on_the_web() {
    let mut c = scene(1280, 800, Page::Login);
    // What is linked first, then each provider not linked yet.
    let t = targets(&c);
    let at = |target| t.iter().position(|t| *t == target).unwrap();
    assert!(at(Target::Unlink(0)) < at(Target::Link(1)));
    // Each button is read out with its row, as the web labels it.
    c.security_control(Target::Link(1));
    let t = tree(&c);
    assert_eq!(
        named(&t, "Odłącz Konto").node.description(),
        None,
        "the row is not read twice"
    );
    named(&t, "Połącz z Keycloak");
    click(&mut c, Target::Link(1));
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Security(Task::Link("p2".into()))))
    );
    assert!(matches!(&c.account.step, Some(Step::Browser(Some(name))) if name == "Keycloak"));
    let t = tree(&c);
    assert_eq!(t.items[0].node.label(), Some("Połącz z Keycloak"));
    // The browser opened; leaving it there is done with Cancel here.
    c.security_browser_opened();
    assert!(matches!(&c.account.step, Some(Step::Browser(Some(_)))));
    assert_eq!(c.account.focus, Some(Target::Secondary));
    click(&mut c, Target::Secondary);
    assert_eq!(c.take_action(), Some(Action::Ceremony(Ceremony::Cancel)));
    c.chat_result(0, ResultView::Error(say::CANCELLED));
    assert!(c.account.step.is_none() && c.account.note.is_none());
    // A browser that was signed in already links nothing, and says so.
    click(&mut c, Target::Link(1));
    c.take_action();
    c.chat_result(0, ResultView::Error(say::NOT_LINKED));
    assert_eq!(c.account.note, Some((Spot::Links, true, say::NOT_LINKED)));
    assert!(c.account.step.is_none());
    // Linked: the provider moves up among what is linked.
    click(&mut c, Target::Link(1));
    c.take_action();
    let mut linked = view();
    linked.account.identities.push(Identity {
        id: "i2".into(),
        provider_id: Some("p2".into()),
        name: "Keycloak".into(),
        created_at: "2026-12-21T10:00:00Z".into(),
    });
    linked.message = Some(say::LINKED);
    c.chat_result(0, ResultView::Security(Box::new(linked)));
    assert_eq!(c.account.note, Some((Spot::Links, false, say::LINKED)));
    assert!(c.account.step.is_none());
    let t = targets(&c);
    assert!(t.contains(&Target::Unlink(1)) && !t.iter().any(|t| matches!(t, Target::Link(_))));
}

#[test]
fn a_change_without_a_password_is_confirmed_at_a_provider() {
    let mut c = scene(1280, 800, Page::Login);
    let mut passwordless = view();
    passwordless.account.has_password = false;
    passwordless.account.methods.clear();
    c.chat_result(0, ResultView::Security(Box::new(passwordless)));
    // Linking in the browser ends in a password sign-in, which it cannot
    // make: no browser, and the web client named instead.
    click(&mut c, Target::Link(1));
    assert_eq!(c.take_action(), None);
    assert_eq!(c.account.note, Some((Spot::Links, true, say::LINK_IN_WEB)));
    assert!(c.account.step.is_none());
    click(&mut c, Target::Edit(Editing::Password));
    // There is no password to ask for first.
    assert!(!targets(&c).contains(&Target::Input(0)));
    c.focus_security(Some(Target::Input(1)));
    c.event(Event::Text("zielony.most.42".into()), 0);
    c.focus_security(Some(Target::Input(2)));
    c.event(Event::Text("zielony.most.42".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::Security(Task::FirstPassword(_))))
    ));
    // The worker asks for a fresh sign-in at a provider the account uses.
    c.security_provider_proof(vec!["Forgejo".into()]);
    assert_eq!(targets(&c), [Target::Choice(0), Target::Secondary]);
    assert_eq!(c.account.focus, Some(Target::Choice(0)));
    let t = tree(&c);
    assert_eq!(
        t.items[0].node.label(),
        Some(web!("security.provider.title"))
    );
    assert_eq!(
        t.items[0].node.description(),
        Some(web!("security.provider.description"))
    );
    named(&t, "Zaloguj się przez dostawcę Forgejo");
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Provider(0)))
    );
    assert!(matches!(c.account.step, Some(Step::Browser(None))));
    c.security_browser_opened();
    // Back with a fresh session, the change went through.
    let mut done = view();
    done.message = Some(say::PASSWORD_SET);
    c.chat_result(0, ResultView::Security(Box::new(done)));
    assert!(c.account.step.is_none());
    assert_eq!(
        c.account.note,
        Some((Spot::Password, false, say::PASSWORD_SET))
    );
    // None of its providers is set up any more: the web's words, a way back.
    c.security_send(Task::Regenerate);
    c.take_action();
    c.security_provider_proof(Vec::new());
    assert_eq!(targets(&c), [Target::Secondary]);
    let t = tree(&c);
    assert_eq!(
        t.items[0].node.description(),
        Some(web!("security.provider.none"))
    );
    click(&mut c, Target::Secondary);
    assert_eq!(c.take_action(), Some(Action::Ceremony(Ceremony::Cancel)));
}

#[test]
fn password_change_checks_locally_and_sends_secrets_only() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Edit(Editing::Password));
    c.focus_security(Some(Target::Input(0)));
    c.event(Event::Text("old-sample".into()), 0);
    c.focus_security(Some(Target::Input(1)));
    c.event(Event::Text("zielony.most.42".into()), 0);
    assert!(!c.account.mismatch(), "the second one is not begun");
    c.focus_security(Some(Target::Input(2)));
    c.event(Event::Text("zielony.most.43".into()), 0);
    // Said while typing, and nothing can be sent until they match.
    assert!(c.account.refused(Target::Input(2)));
    assert!(words(&mut c).contains(web!("account.passwordMismatch")));
    assert!(c.security_off(Target::Save));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.take_action().is_none());
    c.event(Event::Key(Key::Backspace), 0);
    c.event(Event::Text("2".into()), 0);
    assert!(!c.security_off(Target::Save));
    c.event(Event::Key(Key::Enter), 0);
    let Some(Action::Chat(0, Op::Security(Task::Password(old, new)))) = c.take_action() else {
        panic!("no change sent")
    };
    assert_eq!(
        (old.reveal(), new.reveal()),
        ("old-sample", "zielony.most.42")
    );
    // While it runs the button says so and nothing is sent twice.
    assert!(words(&mut c).contains(web!("common.saving")));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.take_action().is_none());
    // Refused: said under the row, with what was typed still there.
    c.chat_result(0, ResultView::Error(say::WRONG_CURRENT));
    assert!(words(&mut c).contains(web!("account.passwordWrongCurrent")));
    assert!(c.account.refused(Target::Input(0)));
    assert_eq!(c.account.fields[1].body, "zielony.most.42");
    c.focus_security(Some(Target::Input(0)));
    c.event(Event::Text("!".into()), 0);
    assert!(c.account.note.is_none(), "typing takes the answer back");
    c.event(Event::Key(Key::Enter), 0);
    let mut done = view();
    done.message = Some(say::PASSWORD_CHANGED);
    c.chat_result(0, ResultView::Security(Box::new(done)));
    assert!(c.account.editing.is_none());
    assert!(c.account.fields.iter().all(|d| d.body.is_empty()));
    assert!(words(&mut c).contains(web!("account.passwordChanged")));
}

/// Every word the pane shows, scrolled or not: its own, then its controls'.
fn words(c: &mut ChatScene) -> String {
    let mut all = c.sheet_words();
    all.extend(c.account.laid.borrow().iter().filter_map(|p| match p {
        Piece::Button(_, _, label, _) => Some(label.clone()),
        Piece::Text(_, _, text, ..) => Some(text.clone()),
        _ => None,
    }));
    all.join("\n")
}

#[test]
fn the_pane_reads_in_the_webs_order_without_icons() {
    let mut c = scene(1440, 900, Page::Login);
    let all = words(&mut c);
    let at = |text: &str| all.find(text).unwrap_or_else(|| panic!("no {text}"));
    let order = [
        web!("security.twoStep.title"),
        web!("security.twoStep.onTitle"),
        web!("security.codes.title"),
        web!("security.twoStep.addAnother"),
        web!("account.passwordAndEmail"),
        web!("account.passwordDetail"),
        web!("account.email"),
        "maja@example.test",
        web!("account.recoveryEmailDetail"),
        web!("security.identities.title"),
    ];
    assert!(order.windows(2).all(|w| at(w[0]) < at(w[1])), "{all}");
    // A method by its own name, its kind under it.
    assert!(all.contains("Telefon\nAplikacja uwierzytelniająca · Dodana 1.12.2026"));
    // Two codes are few: said in amber, with new ones the thing to do.
    let few = "Zostało już niewiele: 2.";
    assert!(all.contains(few), "{all}");
    // Rows hold words and buttons; only the ways to add carry icons.
    let icons = |c: &ChatScene| {
        c.account
            .laid
            .borrow()
            .iter()
            .filter(|p| matches!(p, Piece::Icon(..)))
            .count()
    };
    assert_eq!(icons(&c), 0);
    let mut off = view();
    off.account.methods.clear();
    c.chat_result(0, ResultView::Security(Box::new(off)));
    let all = words(&mut c);
    assert!(all.contains(web!("security.twoStep.offTitle")));
    assert_eq!(icons(&c), 3, "one on each card");
    let mut c = scene(1440, 900, Page::Sessions);
    words(&mut c);
    assert_eq!(icons(&c), 0);
}

#[test]
fn rows_stand_ready_before_the_list_has_come() {
    let mut c = ChatScene::connected(
        1440,
        900,
        "Home".into(),
        "Me".into(),
        vec!["general".into()],
    );
    c.open_security(Page::Login);
    c.take_action();
    c.poll_security(0);
    // The second step waits in its box; the password can be changed.
    let all = words(&mut c);
    assert!(all.contains(web!("common.loading")), "{all}");
    assert!(!all.contains(web!("security.identities.title")));
    click(&mut c, Target::Edit(Editing::Password));
    assert!(targets(&c).contains(&Target::Input(2)));
    // A list that cannot be read says so there, and the rest stays.
    profile_came(&mut c);
    c.chat_result(0, ResultView::Error("Brak połączenia z serwerem."));
    let all = words(&mut c);
    assert!(all.contains(web!("security.loadFailed")), "{all}");
    assert!(targets(&c).contains(&Target::Save));
}

#[test]
fn the_email_form_starts_from_the_saved_address() {
    let mut c = scene(1440, 900, Page::Login);
    click(&mut c, Target::Edit(Editing::Email));
    // The row's own button is gone while its form is open.
    assert!(!targets(&c).contains(&Target::Edit(Editing::Email)));
    assert!(targets(&c).contains(&Target::Edit(Editing::Password)));
    assert_eq!(c.account.fields[0].body, "maja@example.test");
    c.focus_security(Some(Target::Input(1)));
    c.event(Event::Text("old-sample".into()), 0);
    assert!(c.security_off(Target::Save), "the same address");
    c.focus_security(Some(Target::Input(0)));
    c.event(Event::Key(Key::SelectAll), 0);
    c.event(Event::Text("nowa@example.test".into()), 0);
    click(&mut c, Target::Save);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::Security(Task::Email(_, Some(_)))))
    ));
    let mut sent = view();
    sent.message = Some(say::EMAIL_SENT);
    c.chat_result(0, ResultView::Security(Box::new(sent)));
    // It is said where it went, and the address on the row is still the old.
    let all = words(&mut c);
    assert!(
        all.contains("Wysłaliśmy link na nowa@example.test."),
        "{all}"
    );
    assert!(all.contains("maja@example.test") && c.account.editing.is_none());
}

#[test]
fn new_passwords_stand_side_by_side_until_a_phone() {
    let at = |w: u32| {
        let mut c = scene(w, 900, Page::Login);
        click(&mut c, Target::Edit(Editing::Password));
        [0, 1, 2].map(|i| c.security_control(Target::Input(i)).unwrap())
    };
    let [current, new, again] = at(768);
    assert_eq!((new.y, new.x), (again.y, current.x));
    assert!(again.x == new.x + new.width as i32 + 16 && new.width == again.width);
    assert_eq!(new.height, 46);
    let [current, new, again] = at(767);
    assert_eq!((new.x, new.width), (again.x, current.width));
    assert!(
        again.y > new.y && new.height == 49,
        "16 px words on a phone"
    );
}

#[test]
fn a_change_holds_every_other_one_until_it_ends() {
    let mut c = scene(1440, 900, Page::Sessions);
    profile_came(&mut c);
    click(&mut c, Target::Revoke(1));
    c.take_action();
    for t in [Target::Revoke(1), Target::RevokeOthers, Target::Regenerate] {
        assert!(c.security_off(t), "{t:?}");
    }
    click(&mut c, Target::Revoke(1));
    assert!(c.take_action().is_none());
    c.chat_result(0, ResultView::Error("Serwer odrzucił żądanie."));
    assert!(!c.security_off(Target::RevokeOthers));
    assert!(words(&mut c).starts_with("Serwer odrzucił żądanie."));
}

#[test]
fn only_other_sessions_can_be_signed_out() {
    let mut c = scene(1280, 800, Page::Sessions);
    let t = targets(&c);
    assert!(t.contains(&Target::Revoke(1)) && !t.contains(&Target::Revoke(0)));
    // At once: a device signed out signs in again.
    click(&mut c, Target::Revoke(1));
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Security(Task::Revoke("s2".into()))))
    );
    let mut left = view();
    left.sessions.truncate(1);
    left.message = Some(say::SIGNED_OUT);
    c.chat_result(0, ResultView::Security(Box::new(left)));
    assert!(!targets(&c).contains(&Target::RevokeOthers));
    // The open list refreshes itself, so sessions ended elsewhere go away.
    assert_eq!(c.security_deadline(), Some(POLL_MS));
    assert!(c.poll_security(5).is_none());
    assert!(c.poll_security(POLL_MS).is_some());
    assert!(
        c.poll_security(5 + POLL_MS).is_none(),
        "one request at a time"
    );
}

#[test]
fn the_pane_and_its_change_survive_a_new_session() {
    let mut old = scene(1280, 800, Page::Login);
    click(&mut old, Target::Way(Way::Passkey));
    old.take_action();
    assert_eq!(old.security_enrollment(choose(false, true)), None);
    assert!(matches!(old.account.step, Some(Step::Passkey)));
    let mut new = ChatScene::connected(
        1280,
        800,
        "Home".into(),
        "Me".into(),
        vec!["general".into()],
    );
    new.adopt_security(&mut old);
    assert!(new.appearance.open && new.security_waiting());
    assert_eq!(new.security_page(), Some(Page::Login));
    assert!(old.account.page.is_none());
    // The next step owns the action slot while the change runs.
    assert_eq!(new.take_action(), None);
    new.event(Event::Text("Klucz USB".into()), 0);
    click(&mut new, Target::Primary);
    assert_eq!(
        new.take_action(),
        Some(Action::Ceremony(Ceremony::Passkey(Some(
            "Klucz USB".into()
        ))))
    );
    // Escape leaves the sheet open while the change runs.
    new.event(Event::Key(Key::Escape), 0);
    assert!(new.appearance.open && new.security_waiting());
}

#[test]
fn the_sheet_knows_each_control_by_a_lasting_number() {
    let all = [
        Target::Way(Way::Passkey),
        Target::Remove(3),
        Target::Regenerate,
        Target::Edit(Editing::Link),
        Target::Input(2),
        Target::Save,
        Target::Cancel,
        Target::Unlink(1),
        Target::Revoke(40),
        Target::RevokeOthers,
        Target::Untrust(0),
    ];
    for t in all {
        assert_eq!(Target::from_id(t.id()), Some(t));
    }
    // Step controls never reach the sheet.
    assert_eq!(Target::from_id(Target::Primary.id()), None);
    assert_eq!(Target::from_id(0), None);
}

#[test]
fn leaving_the_pane_forgets_what_was_typed() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Edit(Editing::Password));
    c.focus_security(Some(Target::Input(0)));
    c.event(Event::Text("old-sample".into()), 0);
    assert_eq!(c.account.fields[0].body, "old-sample");
    c.leave_security();
    assert_eq!(c.security_page(), None);
    assert_eq!(c.security_deadline(), Some(0));
    assert_eq!(c.poll_security(1), None);
    assert!(c.account.editing.is_none());
    assert!(c.account.fields.iter().all(|d| d.body.is_empty()));
    assert_eq!(c.security_deadline(), None);
}

#[test]
fn a_running_change_does_not_wake_the_app_for_lists() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Regenerate);
    click(&mut c, Target::Primary);
    assert!(c.security_waiting());
    c.appearance.open = false;
    assert_eq!(c.security_deadline(), None);
    assert_eq!(c.poll_security(1), None);
    assert_eq!(c.account.page, Some(Page::Login));
}

#[test]
fn escape_closes_the_open_form_before_the_sheet() {
    let mut c = scene(1280, 800, Page::Login);
    // A press leaves the keyboard alone; from the keyboard it goes on into
    // the form.
    click(&mut c, Target::Edit(Editing::Email));
    assert_eq!(c.sheet_focus(), None);
    click(&mut c, Target::Cancel);
    c.focus_security(Some(Target::Edit(Editing::Email)));
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Tab { reverse: true }, 0);
    assert_eq!(c.sheet_focus(), Some(Target::Edit(Editing::Email)));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.sheet_focus(), Some(Target::Input(0)));
    c.event(Event::Text("nowy@example.test".into()), 0);
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.account.editing.is_none() && c.appearance.open);
    assert!(c.account.fields[0].body.is_empty());
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.appearance.open);
}

#[test]
fn a_profile_error_on_opening_stays_with_the_profile() {
    let mut c = ChatScene::connected(
        1280,
        800,
        "Home".into(),
        "Me".into(),
        vec!["general".into()],
    );
    c.open_security(Page::Sessions);
    c.take_action();
    assert!(c.poll_security(0).is_some());
    // Answers come in the order asked: the profile's first.
    c.chat_result(0, ResultView::Error("Brak połączenia."));
    assert!(c.account.loading && c.account.note.is_none());
    c.chat_result(0, ResultView::Security(Box::new(view())));
    assert!(!c.account.loading && c.account.view.is_some());
}

#[test]
fn secrets_stay_out_of_debug_output() {
    let action = Action::Ceremony(Ceremony::Verify(0, Secret::new("654321".into()), None));
    assert!(!format!("{action:?}").contains("654321"));
    let action = Action::Ceremony(Ceremony::Password(Secret::new("pw-sample".into())));
    assert!(!format!("{action:?}").contains("pw-sample"));
}

fn tree(c: &ChatScene) -> crate::accessibility::Snapshot {
    crate::accessibility::Snapshot::new(1., None, Some(c))
}

/// Everything the tree says, to check what it must never say.
fn said(t: &crate::accessibility::Snapshot) -> String {
    t.items
        .iter()
        .flat_map(|i| [i.node.label(), i.node.description(), i.node.value()])
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
}

fn named<'a>(t: &'a crate::accessibility::Snapshot, name: &str) -> &'a crate::accessibility::Item {
    t.items
        .iter()
        .find(|i| i.node.label() == Some(name))
        .unwrap_or_else(|| panic!("nothing named {name:?}"))
}

#[test]
fn a_card_reads_every_word_drawn_on_it() {
    // No second step yet: the cards to add one, the e-mail card among them,
    // whose sentence names the address the code goes to.
    let mut c = scene(1280, 800, Page::Login);
    let mut fresh = view();
    fresh.account.methods.clear();
    c.chat_result(0, ResultView::Security(Box::new(fresh)));
    assert!(targets(&c).contains(&Target::Way(Way::Email)));
    let t = tree(&c);
    let email = named(&t, web!("security.way.email"));
    assert_eq!(email.node.role(), accesskit::Role::Button);
    let about = email.node.description().unwrap();
    assert!(about.contains("maja@"), "{about}");
    assert_eq!(
        named(&t, web!("security.method.totp")).node.description(),
        Some(web!("security.way.totpDetail"))
    );
}

#[test]
fn every_control_of_the_panes_has_a_name_and_typing_stays_out() {
    use accesskit::Role;
    for page in [Page::Login, Page::Sessions] {
        let c = scene(1280, 800, page);
        let t = tree(&c);
        let controls: Vec<_> = t
            .items
            .iter()
            .filter(|i| {
                matches!(
                    i.node.role(),
                    Role::Button | Role::TextInput | Role::PasswordInput | Role::CheckBox
                )
            })
            .collect();
        assert!(controls.len() >= 4, "{page:?}");
        for i in controls {
            assert!(
                i.node.label().is_some_and(|l| !l.is_empty()),
                "a nameless {:?} on {page:?}",
                i.node.role()
            );
        }
    }
    let mut c = scene(1280, 800, Page::Login);
    let t = tree(&c);
    // A button that repeats on every row says which row it acts on.
    let remove = named(&t, "Usuń metodę Telefon");
    assert_eq!(remove.node.description(), None, "not read twice");
    named(&t, "Dodaj metodę: Aplikacja uwierzytelniająca");
    click(&mut c, Target::Edit(Editing::Password));
    c.focus_security(Some(Target::Input(0)));
    c.event(Event::Text("old-sample".into()), 0);
    let t = tree(&c);
    let field = named(&t, web!("account.currentPassword"));
    assert_eq!(field.node.role(), Role::PasswordInput);
    assert!(field.focused);
    assert!(!said(&t).contains("old-sample"));
    // What the pane says about a change is read as it appears.
    c.account.note = Some((Spot::Password, true, say::WRONG_CURRENT));
    let t = tree(&c);
    let status = t.items.iter().find(|i| i.node.role() == Role::Status);
    assert!(status.is_some_and(|s| s.node.label().is_some()));
}

#[test]
fn a_step_is_read_as_a_dialog_without_the_key_or_the_codes() {
    use accesskit::Role;
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Way(Way::Totp));
    c.take_action();
    c.security_enrollment(choose(true, true));
    c.security_enrollment(enter());
    let t = tree(&c);
    assert_eq!(t.items[0].node.role(), Role::Dialog);
    assert_eq!(t.items[0].node.label(), Some(web!("auth.enroll.totpName")));
    assert!(t.items[0].node.is_modal());
    // The sheet waits behind the step and is not read.
    assert!(
        !t.items
            .iter()
            .any(|i| i.node.label() == Some(web!("settings.userSettings")))
    );
    assert!(!said(&t).contains("AAAA") && !said(&t).contains("otpauth"));
    assert_eq!(
        named(&t, web!("auth.mfa.code")).node.role(),
        Role::TextInput
    );
    named(&t, web!("auth.enroll.copy"));
    // A screen reader's click focuses the control and presses it.
    assert!(named(&t, web!("common.cancel")).focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.take_action(), Some(Action::Ceremony(Ceremony::Cancel)));
    assert!(tree(&c).items[0].node.is_busy());
    // Recovery codes: named controls, never the codes.
    let codes = (0..10)
        .map(|i| Secret::new(format!("sample-{i:04}")))
        .collect();
    c.security_enrollment(Enrollment::Save(codes));
    let t = tree(&c);
    assert_eq!(t.items[0].node.label(), Some(web!("auth.codes.title")));
    assert!(!said(&t).contains("sample-"));
    let saved = named(&t, web!("auth.codes.saved"));
    assert_eq!(saved.node.role(), Role::CheckBox);
    assert!(named(&t, web!("security.codesDone")).node.is_disabled());
    assert!(saved.focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    let t = tree(&c);
    assert_eq!(
        named(&t, web!("auth.codes.saved")).node.toggled(),
        Some(accesskit::Toggled::True)
    );
    assert!(!named(&t, web!("security.codesDone")).node.is_disabled());
}

#[test]
fn a_confirmation_is_an_alert_with_its_buttons() {
    use accesskit::Role;
    let mut c = scene(1280, 800, Page::Sessions);
    click(&mut c, Target::RevokeOthers);
    let t = tree(&c);
    assert_eq!(t.items[0].node.role(), Role::AlertDialog);
    assert_eq!(
        t.items[0].node.label(),
        Some(web!("security.sessions.signOutOthersTitle"))
    );
    let cancel = named(&t, web!("common.cancel"));
    assert!(cancel.focused);
    assert!(cancel.focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.account.step.is_none() && c.take_action().is_none());
    assert_eq!(tree(&c).items[0].node.role(), Role::Dialog);
}

#[test]
#[ignore = "writes synthetic security previews to STELLARR_PREVIEW_DIR"]
fn preview_security() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    type Shot = (&'static str, u32, u32, Page, fn(&mut ChatScene));
    let shots: [Shot; 12] = [
        ("login", 1280, 800, Page::Login, |_| {}),
        ("login", 680, 760, Page::Login, |_| {}),
        ("login", 320, 680, Page::Login, |_| {}),
        ("sessions", 1280, 800, Page::Sessions, |_| {}),
        ("sessions", 320, 680, Page::Sessions, |_| {}),
        ("password", 680, 760, Page::Login, |c| {
            click(c, Target::Edit(Editing::Password));
            c.focus_security(Some(Target::Input(1)));
            c.event(Event::Text("kawa rower".into()), 0);
            c.scroll_security(300);
        }),
        ("enroll", 1280, 800, Page::Login, |c| {
            click(c, Target::Way(Way::Totp));
            c.take_action();
            c.security_enrollment(choose(false, false));
            c.security_trust(14);
            c.security_enrollment(enter());
        }),
        ("providers", 1280, 800, Page::Login, |c| {
            c.security_control(Target::Link(1));
        }),
        ("providers", 320, 680, Page::Login, |c| {
            c.security_control(Target::Link(1));
        }),
        ("provider-step", 680, 760, Page::Login, |c| {
            c.security_provider_proof(vec!["Forgejo".into(), "Keycloak".into()]);
        }),
        ("link-browser", 680, 760, Page::Login, |c| {
            click(c, Target::Link(1));
            c.take_action();
            c.security_browser_opened();
        }),
        ("codes", 320, 680, Page::Login, |c| {
            click(c, Target::Regenerate);
            click(c, Target::Primary);
            c.take_action();
            let codes = (0..10)
                .map(|i| Secret::new(format!("sample-{i:04}")))
                .collect();
            c.security_enrollment(Enrollment::Save(codes));
        }),
    ];
    for (name, w, h, page, setup) in shots {
        let mut c = scene(w, h, page);
        c.take_action();
        setup(&mut c);
        let mut s = Surface::new(w, h);
        c.draw(&mut s);
        let path = dir.join(format!("security-{name}-{w}.ppm"));
        let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        write!(out, "P6\n{w} {h}\n255\n").unwrap();
        for p in s.pixels().as_chunks::<4>().0 {
            out.write_all(&p[..3]).unwrap()
        }
        out.flush().unwrap()
    }
}
