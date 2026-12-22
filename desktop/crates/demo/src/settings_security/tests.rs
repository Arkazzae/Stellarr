use super::*;
use crate::settings_frame::Scroller;
use stellarr_client::chat_ops::security::{Account, Identity, Me, Method, Provider, Session};
use stellarr_client::{Enrollment, WayKind};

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
    enter_with(SECRET)
}
fn enter_with(secret: &str) -> Enrollment {
    let address = format!("otpauth://totp/Stellarr:maja?secret={secret}&issuer=Stellarr");
    Enrollment::Enter(
        Secret::new(secret.into()),
        stellarr_client::Qr::otpauth(&address, secret),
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
    let r = c.security_control(target);
    let r = r.unwrap_or_else(|| panic!("no {target:?} on screen"));
    c.event(
        Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2),
        0,
    );
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}

fn targets(c: &ChatScene) -> Vec<Target> {
    c.security_controls()
}

/// Brings what a screen reader calls `name` in an open step into view.
fn reach(c: &mut ChatScene, name: &str) {
    let t = tree(c);
    assert!(
        named(&t, name).focus(None, Some(c)),
        "{name:?} takes no focus"
    );
}
/// Presses it where it stands then.
fn press(c: &mut ChatScene, name: &str) {
    reach(c, name);
    let at = named(&tree(c), name).node.bounds().unwrap();
    let middle = |a: f64, b: f64| ((a + b) / 2.) as i32;
    c.event(Event::Move(middle(at.x0, at.x1), middle(at.y0, at.y1)), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
/// The place of `name` as a screen reader comes to it.
fn place(c: &ChatScene, name: &str) -> Option<usize> {
    let t = tree(c);
    t.items.iter().position(|i| i.node.label() == Some(name))
}
/// The title over an open step.
fn title(c: &ChatScene) -> String {
    let t = tree(c);
    assert_eq!(t.items[0].node.role(), accesskit::Role::Dialog);
    t.items[0].node.label().unwrap_or_default().to_owned()
}
fn ten_codes() -> Told {
    let codes = (0..10).map(|i| Secret::new(format!("sample-{i:04}")));
    Told::Step(Enrollment::Save(codes.collect()))
}

#[test]
fn removing_a_method_asks_first_and_runs_on_the_worker() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Remove(0));
    assert!(c.take_action().is_none());
    c.answer_security(true);
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(
            0,
            Op::Security(Task::RemoveMethod("m1".into()))
        ))
    );
    assert!(c.security_waiting());
    // The worker asks for the password when the session is too old.
    assert_eq!(c.security_told(Told::Password(None)), None);
    assert_eq!(title(&c), web!("security.password.title"));
    c.event(Event::Text("hunter-sample".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    let Some(Action::Ceremony(Ceremony::Password(given))) = c.take_action() else {
        panic!("no password sent")
    };
    assert_eq!(given.reveal(), "hunter-sample");
    assert!(tree(&c).items[0].node.is_busy());
    // A wrong password asks again, says why and keeps what was typed.
    c.security_told(Told::Password(Some(say::WRONG_PASSWORD)));
    let why = language::worker_message(say::WRONG_PASSWORD);
    assert!(said(&tree(&c)).contains(why));
    c.event(Event::Text("2".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    let Some(Action::Ceremony(Ceremony::Password(given))) = c.take_action() else {
        panic!("no password sent again")
    };
    assert_eq!(given.reveal(), "hunter-sample2");
    let mut done = view();
    done.account.methods.clear();
    done.message = Some(say::METHOD_REMOVED);
    c.chat_result(0, ResultView::Security(Box::new(done)));
    assert!(!c.security_waiting());
    assert!(c.account.steps.is_none());
    // The list without it says so itself, as on the web.
    assert_eq!(c.account.note, None);
}

#[test]
fn a_wrong_code_keeps_the_step_and_what_was_typed() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Way(Way::Totp));
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Security(Task::Enroll)))
    );
    // The way chosen on the pane answers the worker's question by itself.
    assert_eq!(
        c.security_told(Told::Step(choose(true, true))),
        Some(Ceremony::Start { email: false })
    );
    assert_eq!(c.security_told(Told::Step(enter())), None);
    reach(&mut c, web!("auth.enroll.name"));
    c.event(Event::Text("Laptop".into()), 0);
    reach(&mut c, web!("auth.mfa.code"));
    c.event(Event::Text("12a34".into()), 0);
    c.event(Event::Text("56".into()), 0);
    // Not by itself: there is more to fill in than the code.
    assert!(c.take_action().is_none());
    let sent = |c: &mut ChatScene| {
        press(c, web!("auth.enroll.confirm"));
        let Some(Action::Ceremony(Ceremony::Verify(0, code, name))) = c.take_action() else {
            panic!("the code was not sent")
        };
        (code.reveal().to_owned(), name)
    };
    let first = sent(&mut c);
    assert_eq!(first, ("123456".into(), Some("Laptop".into())));
    let why = "Sprawdź kod lub rozpocznij ponownie.";
    assert_eq!(c.security_told(Told::Refused(why)), None);
    assert!(said(&tree(&c)).contains(why) && c.security_waiting());
    assert_eq!(sent(&mut c), first);
}

#[test]
fn a_new_methods_name_is_copied_and_its_code_is_not() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Way(Way::Totp));
    c.take_action();
    c.security_told(Told::Step(choose(true, true)));
    c.security_told(Told::Step(enter()));
    reach(&mut c, web!("auth.enroll.name"));
    c.event(Event::Text("Laptop".into()), 0);
    c.event(Event::Extend(Key::Home), 0);
    c.event(Event::Key(Key::Copy), 0);
    let Some(Action::CopySecret(name)) = c.take_action() else {
        panic!("the name was not copied")
    };
    assert_eq!(name.reveal(), "Laptop");
    reach(&mut c, web!("auth.mfa.code"));
    c.event(Event::Text("1234".into()), 0);
    c.event(Event::Key(Key::SelectAll), 0);
    c.event(Event::Key(Key::Copy), 0);
    assert!(c.take_action().is_none());
}

#[test]
fn a_new_method_can_remember_this_device_as_on_the_web() {
    let mut c = scene(680, 800, Page::Login);
    click(&mut c, Target::Way(Way::Email));
    c.take_action();
    // The dialog opens on the way that was pressed, which asks for nothing.
    assert_eq!(c.security_told(Told::Step(choose(true, false))), None);
    let label = "Nie pytaj o kod na tym urządzeniu przez 14 dni";
    press(&mut c, web!("auth.mfa.sendEmail"));
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Start { email: true }))
    );
    let mailed = Told::Mailed {
        sent: true,
        wait: 60,
    };
    c.security_told(mailed);
    // Only once the change offers it.
    assert_eq!(place(&c, label), None);
    c.security_told(Told::Trust(14));
    let code = place(&c, web!("auth.mfa.code"));
    let submit = place(&c, web!("auth.enroll.confirm"));
    assert!(code < place(&c, label) && place(&c, label) < submit);
    let ticked = |c: &ChatScene| named(&tree(c), label).node.toggled();
    assert_eq!(ticked(&c), Some(accesskit::Toggled::False));
    press(&mut c, label);
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Remember(true)))
    );
    // It stays ticked for another way, whose name is the web's own.
    press(&mut c, web!("auth.mfa.wayTotp"));
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Start { email: false }))
    );
    c.security_told(Told::Step(enter()));
    assert_eq!(ticked(&c), Some(accesskit::Toggled::True));
    reach(&mut c, web!("auth.mfa.code"));
    c.event(Event::Text("123456".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    let Some(Action::Ceremony(Ceremony::Verify(0, _, name))) = c.take_action() else {
        panic!("the code was not sent")
    };
    assert_eq!(name.as_deref(), Some(web!("auth.enroll.totpName")));
    // The next change starts unticked and asks again.
    c.chat_result(0, ResultView::Security(Box::new(view())));
    click(&mut c, Target::Way(Way::Totp));
    c.take_action();
    c.security_told(Told::Step(choose(true, true)));
    c.security_told(Told::Step(enter()));
    assert_eq!(place(&c, label), None);
}

#[test]
fn a_steps_scrollbar_is_dragged() {
    let mut c = scene(1280, 420, Page::Login);
    click(&mut c, Target::Way(Way::Totp));
    c.take_action();
    c.security_told(Told::Step(choose(true, true)));
    c.security_told(Told::Step(enter()));
    let bar = |c: &ChatScene| {
        let card = c.account.steps.as_ref().unwrap().bar_card();
        let bar = card.and_then(|card| card.bar(Scroller::Pane));
        bar.expect("the step scrolls")
    };
    c.event(Event::Wheel(-10_000), 0);
    let before = bar(&c);
    assert_eq!(before.at, 0);
    let r = before.thumb();
    let (x, y) = (r.x + 4, r.y + 2);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(x - 300, y + 20), 0);
    let after = bar(&c);
    assert!(after.at > 20, "{}", after.at);
    assert!((after.thumb().y - r.y - 20).abs() <= 1);
    // Let go beside the card, it is still the bar's.
    c.event(Event::Move(4, y + 20), 0);
    c.event(Event::Up, 0);
    assert!(c.account.steps.is_some() && bar(&c).at == after.at);
}

#[test]
fn an_expired_step_ends_the_change_but_not_the_session() {
    let mut c = scene(680, 700, Page::Login);
    click(&mut c, Target::Regenerate);
    c.answer_security(true);
    assert_eq!(
        c.take_action(),
        Some(Action::Chat(0, Op::Security(Task::Regenerate)))
    );
    let ways = vec![way(WayKind::App, "Telefon"), way(WayKind::Recovery, "")];
    c.security_told(Told::Ways(ways, false));
    assert_eq!(title(&c), web!("auth.mfa.totpTitle"));
    // Here the sixth digit sends the code, as at sign-in.
    c.event(Event::Text("123456".into()), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Verify(0, ..)))
    ));
    c.security_cancelled();
    c.chat_result(0, ResultView::Error(say::EXPIRED));
    assert!(!c.security_waiting());
    assert!(c.account.steps.is_none());
    assert_eq!(c.account.page, Some(Page::Login));
    assert_eq!(c.account.note, Some((Spot::Steps, true, say::EXPIRED)));
    // A cancelled change says nothing.
    click(&mut c, Target::Regenerate);
    c.answer_security(true);
    c.take_action();
    c.chat_result(0, ResultView::Error(say::CANCELLED));
    assert_eq!(c.account.note, None);
}

#[test]
fn a_closed_step_gives_up_whatever_the_change_still_asks() {
    let mut c = scene(1280, 800, Page::Login);
    let start = |c: &mut ChatScene| {
        click(c, Target::Regenerate);
        c.answer_security(true);
        c.take_action();
        c.security_told(Told::Password(None));
    };
    start(&mut c);
    // A press that began beside the card ends the change there too.
    c.event(Event::Move(4, 4), 0);
    c.event(Event::Down, 0);
    assert!(c.take_action().is_none());
    c.event(Event::Up, 0);
    assert_eq!(c.take_action(), Some(Action::Ceremony(Ceremony::Cancel)));
    assert!(c.account.steps.is_none() && c.security_waiting());
    // What was on its way is answered without opening a dialog again.
    let ways = vec![way(WayKind::App, "Telefon")];
    let late = c.security_told(Told::Ways(ways, false));
    assert_eq!(late, Some(Ceremony::Cancel));
    assert_eq!(c.security_told(Told::Trust(14)), None);
    assert!(c.account.steps.is_none());
    // Codes come once, so they are shown even now.
    assert_eq!(c.security_told(ten_codes()), None);
    assert_eq!(title(&c), web!("auth.codes.title"));
    c.chat_result(0, ResultView::Security(Box::new(view())));
    // The next change asks as usual.
    start(&mut c);
    assert_eq!(title(&c), web!("security.password.title"));
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(c.take_action(), Some(Action::Ceremony(Ceremony::Cancel)));
    assert!(c.appearance.open);
}

#[test]
fn codes_are_shown_once_and_need_saving() {
    let mut c = scene(320, 680, Page::Login);
    click(&mut c, Target::Regenerate);
    c.answer_security(true);
    c.take_action();
    c.security_told(ten_codes());
    let done = web!("security.codesDone");
    assert_eq!(place(&c, done), None, "done before saving");
    press(&mut c, web!("auth.codes.copy"));
    let Some(Action::CopySecret(text)) = c.take_action() else {
        panic!("no copy")
    };
    // A saved copy says whose they are, as the web's.
    assert!(text.reveal().contains("maja") && text.reveal().contains("sample-0009"));
    assert!(!format!("{:?}", Action::CopySecret(text)).contains("sample"));
    // The step says what became of them, not a notice under it.
    assert!(place(&c, web!("auth.codes.copied")).is_some());
    assert!(c.security_not_copied());
    assert!(place(&c, web!("auth.codes.copy")).is_some());
    press(&mut c, web!("auth.codes.download"));
    let Some(Action::SaveCodes { name, text }) = c.take_action() else {
        panic!("no file")
    };
    assert_eq!(name, "stellarr-recovery-codes-maja.txt");
    assert!(text.reveal().contains("sample-0009"));
    assert!(!format!("{:?}", Action::SaveCodes { name, text }).contains("sample"));
    c.security_saved(false);
    assert!(said(&tree(&c)).contains("Nie udało się zapisać pliku."));
    press(&mut c, web!("auth.codes.saved"));
    press(&mut c, done);
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Acknowledge))
    );
    assert!(c.account.steps.is_none());
    // Closing the dialog takes them as read, as the web's cross does.
    c.chat_result(0, ResultView::Security(Box::new(view())));
    click(&mut c, Target::Regenerate);
    c.answer_security(true);
    c.take_action();
    c.security_told(ten_codes());
    c.event(Event::Key(Key::Escape), 0);
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Acknowledge))
    );
    assert!(!c.security_not_copied(), "no step to say it in");
}

#[test]
fn the_last_way_in_is_kept_with_the_web_message() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Unlink(0));
    c.answer_security(true);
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
    assert_eq!(title(&c), "Połącz z Keycloak");
    // The browser opened; leaving it there is done with Cancel here.
    c.security_told(Told::Browser);
    assert_eq!(title(&c), "Połącz z Keycloak");
    press(&mut c, web!("common.cancel"));
    assert_eq!(c.take_action(), Some(Action::Ceremony(Ceremony::Cancel)));
    c.chat_result(0, ResultView::Error(say::CANCELLED));
    assert!(c.account.steps.is_none() && c.account.note.is_none());
    // A browser that was signed in already links nothing, and says so.
    click(&mut c, Target::Link(1));
    c.take_action();
    c.chat_result(0, ResultView::Error(say::NOT_LINKED));
    assert_eq!(c.account.note, Some((Spot::Links, true, say::NOT_LINKED)));
    assert!(c.account.steps.is_none());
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
    assert!(c.account.steps.is_none());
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
    assert!(c.account.steps.is_none());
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
    c.security_told(Told::Provider(vec!["Forgejo".into()]));
    assert_eq!(title(&c), web!("security.provider.title"));
    let t = tree(&c);
    let description = t.items[0].node.description();
    assert_eq!(description, Some(web!("security.provider.description")));
    press(&mut c, "Zaloguj się przez dostawcę Forgejo");
    assert_eq!(
        c.take_action(),
        Some(Action::Ceremony(Ceremony::Provider(0)))
    );
    c.security_told(Told::Browser);
    let t = tree(&c);
    let description = t.items[0].node.description().unwrap_or_default();
    assert!(description.contains("dwie minuty"), "{description}");
    // Back with a fresh session, the change went through.
    let mut done = view();
    done.message = Some(say::PASSWORD_SET);
    c.chat_result(0, ResultView::Security(Box::new(done)));
    assert!(c.account.steps.is_none());
    assert_eq!(
        c.account.note,
        Some((Spot::Password, false, say::PASSWORD_SET))
    );
    // None of its providers is set up any more: the web's words, a way back.
    c.security_send(Task::Regenerate);
    c.take_action();
    c.security_told(Told::Provider(Vec::new()));
    assert!(said(&tree(&c)).contains(web!("security.provider.none")));
    press(&mut c, web!("common.close"));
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
    c.chat_result(0, ResultView::Error(stellarr_client::REFUSED));
    assert!(!c.security_off(Target::RevokeOthers));
    assert!(words(&mut c).starts_with(web!("security.actionFailed")));
}

#[test]
fn a_change_fails_in_the_webs_words() {
    use stellarr_client::{ACCESS, INVALID, LIMITED, NETWORK, REFUSED};
    let failed = web!("security.actionFailed");
    for error in [ACCESS, INVALID, NETWORK, REFUSED, say::FAILED] {
        assert_eq!(steps::trouble(error), failed, "{error}");
    }
    assert_eq!(steps::trouble(LIMITED), web!("auth.mfa.tooMany"));
    // What has words of its own keeps them.
    let own = language::worker_message(say::OTHER_ACCOUNT);
    assert_eq!(steps::trouble(say::OTHER_ACCOUNT), own);
    // In a step as on the pane.
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Way(Way::Totp));
    c.take_action();
    c.security_told(Told::Step(choose(true, true)));
    c.security_told(Told::Step(enter()));
    c.security_told(Told::Refused(NETWORK));
    assert!(said(&tree(&c)).contains(failed));
}

#[test]
fn the_steps_are_gone_once_the_change_goes_through_on_them() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Regenerate);
    c.answer_security(true);
    c.take_action();
    let ways = vec![way(WayKind::App, "Telefon")];
    c.security_told(Told::Ways(ways, false));
    c.event(Event::Text("123456".into()), 0);
    let sent = c.take_action();
    assert!(matches!(
        sent,
        Some(Action::Ceremony(Ceremony::Verify(0, ..)))
    ));
    c.security_cancelled();
    // The pane is back and still waits for the change.
    assert!(c.account.steps.is_none() && c.security_waiting());
    assert!(c.security_off(Target::Regenerate));
    c.chat_result(0, ResultView::Security(Box::new(view())));
    assert!(!c.security_waiting());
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
    assert_eq!(old.security_told(Told::Step(choose(false, true))), None);
    let mut new =
        ChatScene::connected(390, 844, "Home".into(), "Me".into(), vec!["general".into()]);
    new.adopt_security(&mut old);
    assert!(new.appearance.open && new.security_waiting());
    assert_eq!(new.security_page(), Some(Page::Login));
    assert!(old.account.page.is_none());
    // The next step owns the action slot while the change runs.
    assert_eq!(new.take_action(), None);
    // It fits the window it is in now.
    let card = tree(&new).items[0].node.bounds().unwrap();
    assert!(card.x1 <= 390. && card.y1 <= 844., "{card:?}");
    reach(&mut new, web!("auth.enroll.name"));
    new.event(Event::Text("Klucz USB".into()), 0);
    press(&mut new, web!("auth.enroll.createPasskey"));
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
fn words_in_a_form_are_picked_with_the_pointer_and_copied() {
    let mut c = scene(1280, 800, Page::Login);
    let drag = |c: &mut ChatScene, target: Target| {
        let r = c.security_control(target).unwrap();
        let y = r.y + r.height as i32 / 2;
        c.event(Event::Move(r.x + 2, y), 0);
        c.event(Event::Down, 0);
        c.event(Event::Move(r.x + r.width as i32 - 2, y), 0);
        c.event(Event::Up, 0);
    };
    click(&mut c, Target::Edit(Editing::Email));
    drag(&mut c, Target::Input(0));
    // Let go, it is held no more.
    c.event(Event::Move(0, 0), 0);
    let copied = |c: &mut ChatScene, key: Key| {
        c.event(Event::Key(key), 0);
        c.take_action()
    };
    let words = |t: &str| Some(Action::Copy(t.into()));
    assert_eq!(copied(&mut c, Key::Copy), words("maja@example.test"));
    c.event(Event::Key(Key::Up), 0);
    c.event(Event::Extend(Key::Right), 0);
    assert_eq!(copied(&mut c, Key::Cut), words("m"));
    assert_eq!(c.account.fields[0].body, "aja@example.test");
    assert_eq!(c.sheet_focus(), Some(Target::Input(0)));
    // A password is picked and typed over, and never copied out.
    click(&mut c, Target::Input(1));
    c.event(Event::Text("old".into()), 0);
    drag(&mut c, Target::Input(1));
    assert_eq!(copied(&mut c, Key::Cut), None);
    assert_eq!(c.account.fields[1].body, "old");
    c.event(Event::Text("n".into()), 0);
    assert_eq!(c.account.fields[1].body, "n");
}

#[test]
fn tab_passes_over_a_form_that_cannot_be_sent() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Edit(Editing::Email));
    let after_cancel = |c: &mut ChatScene| {
        c.focus_security(Some(Target::Cancel));
        c.event(Event::Tab { reverse: false }, 0);
        c.sheet_focus()
    };
    let next = after_cancel(&mut c);
    assert!(next.is_some() && next != Some(Target::Save));
    for (i, text) in ["nowa@example.test", "haslo"].into_iter().enumerate() {
        click(&mut c, Target::Input(i));
        c.event(Event::Text(text.into()), 0);
    }
    assert_eq!(after_cancel(&mut c), Some(Target::Save));
}

#[test]
fn an_address_is_taken_back_and_a_password_is_not_kept() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Edit(Editing::Email));
    // The field starts with the address the account has.
    for (i, left) in [(0, "maja@example.test"), (1, "abc")] {
        click(&mut c, Target::Input(i));
        c.event(Event::Text("abc".into()), 0);
        c.event(Event::Key(Key::Undo), 0);
        assert_eq!(c.account.fields[i].body, left);
    }
    click(&mut c, Target::Input(0));
    c.event(Event::Key(Key::Redo), 0);
    assert!(c.account.fields[0].body.contains("abc"));
}

/// They keep their type and so their width.
#[test]
fn buttons_and_fields_are_tall_enough_for_a_finger() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Edit(Editing::Email));
    let all = [Target::Remove(0), Target::Way(Way::Totp), Target::Save];
    let sizes = |c: &mut ChatScene| {
        all.map(|t| {
            let r = c.security_control(t).unwrap();
            (r.width, r.height)
        })
    };
    let mouse = sizes(&mut c);
    assert_eq!(mouse.map(|(_, h)| h), [32, 32, 36]);
    let field = c.security_control(Target::Input(0)).unwrap().height;
    c.pointer_coarse(true);
    assert_eq!(sizes(&mut c), mouse.map(|(w, _)| (w, 44)));
    let larger = c.security_control(Target::Input(0)).unwrap().height;
    assert!(larger >= field + 3);
    c.draw(&mut Surface::recorder(1280, 800));
}

/// With a letter as the push-to-talk key, `typing` is what keeps it a letter.
#[test]
fn a_letter_that_talks_is_typed_in_the_forms_and_the_steps() {
    let compose = |c: &mut ChatScene, words: &str| c.event(Event::Preedit(words.into()), 0);
    let mut c = scene(1280, 800, Page::Login);
    assert!(!c.typing() && c.ime_position().is_none());
    click(&mut c, Target::Edit(Editing::Email));
    click(&mut c, Target::Input(0));
    let r = c.security_control(Target::Input(0)).unwrap();
    let (x, y) = c.ime_position().expect("a place for its window");
    assert!(c.typing() && !c.block_talk() && r.contains(x, y));
    compose(&mut c, "にほ");
    assert!(c.ime_position().unwrap().0 > x);
    c.draw(&mut Surface::recorder(1280, 800));
    compose(&mut c, "");
    // The password under it takes the letter too, and no input method. Not
    // even a key held with Ctrl talks from there.
    click(&mut c, Target::Input(1));
    assert!(c.typing() && c.block_talk() && c.ime_position().is_none());
    compose(&mut c, "x");
    c.event(Event::Text("v".into()), 0);
    assert!(c.preedit.is_empty());
    assert_eq!(c.account.fields[1].body, "v");

    // Nothing is typed in a question, and a password in the step after it.
    click(&mut c, Target::Remove(0));
    assert!(!c.typing() && c.ime_position().is_none());
    c.answer_security(true);
    c.take_action();
    c.security_told(Told::Password(None));
    assert!(c.typing() && c.block_talk() && c.ime_position().is_none());
    compose(&mut c, "x");
    c.event(Event::Text("v".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    let Some(Action::Ceremony(Ceremony::Password(given))) = c.take_action() else {
        panic!("no password sent")
    };
    assert_eq!(given.reveal(), "v");
}

#[test]
fn an_input_method_names_a_new_method() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Way(Way::Totp));
    c.take_action();
    c.security_told(Told::Step(choose(true, true)));
    c.security_told(Told::Step(enter()));
    reach(&mut c, web!("auth.enroll.name"));
    let (x, _) = c.ime_position().expect("a place for its window");
    c.event(Event::Preedit("にほ".into()), 0);
    assert!(c.typing() && c.ime_position().unwrap().0 > x);
    c.draw(&mut Surface::recorder(1280, 800));
    // It is not in the name yet, and the keys are the method's.
    c.event(Event::Key(Key::Escape), 0);
    c.event(Event::Preedit(String::new()), 0);
    assert_eq!(c.ime_position().unwrap().0, x);
    // The web's code is a field of text too, a digit in each of its cells.
    reach(&mut c, web!("auth.mfa.code"));
    assert!(c.typing() && c.ime_position().is_some());
    reach(&mut c, web!("common.close"));
    assert!(!c.typing() && c.ime_position().is_none());
}

#[test]
fn a_running_change_does_not_wake_the_app_for_lists() {
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Regenerate);
    c.answer_security(true);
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
fn a_step_is_read_as_a_dialog_without_the_key_and_with_new_codes() {
    use accesskit::Role;
    let mut c = scene(1280, 800, Page::Login);
    click(&mut c, Target::Way(Way::Totp));
    c.take_action();
    c.security_told(Told::Step(choose(true, true)));
    c.security_told(Told::Step(enter()));
    assert_eq!(title(&c), web!("auth.enroll.voluntaryTitle"));
    let t = tree(&c);
    assert!(t.items[0].node.is_modal());
    // The sheet waits behind the step and is not read.
    assert!(
        !t.items
            .iter()
            .any(|i| i.node.label() == Some(web!("settings.userSettings")))
    );
    assert!(!said(&t).contains("AAAA") && !said(&t).contains("otpauth"));
    let code = named(&t, web!("auth.mfa.code"));
    assert_eq!(code.node.role(), Role::TextInput);
    named(&t, web!("auth.enroll.copy"));
    // A screen reader's click focuses the control and presses it.
    reach(&mut c, web!("common.cancel"));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.take_action(), Some(Action::Ceremony(Ceremony::Cancel)));
    // Recovery codes, which come once: each is read to be written down.
    c.security_told(ten_codes());
    assert_eq!(title(&c), web!("auth.codes.title"));
    let t = tree(&c);
    let codes = t.items.iter().filter(|i| i.node.role() == Role::ListItem);
    let codes: Vec<_> = codes.map(|i| i.node.label().unwrap()).collect();
    assert_eq!(
        (codes.len(), codes[0], codes[9]),
        (10, "sample-0000", "sample-0009")
    );
    let saved = named(&t, web!("auth.codes.saved"));
    assert_eq!(saved.node.role(), Role::CheckBox);
    assert_eq!(saved.node.toggled(), Some(accesskit::Toggled::False));
    assert!(saved.focus(None, Some(&mut c)));
    c.event(Event::Text(" ".into()), 0);
    let t = tree(&c);
    let saved = named(&t, web!("auth.codes.saved"));
    assert_eq!(saved.node.toggled(), Some(accesskit::Toggled::True));
    named(&t, web!("security.codesDone"));
}

/// Others see the screen from here on.
fn share(c: &mut ChatScene) {
    let mut voice = stellarr_client::voice::fixture();
    voice.connected = true;
    voice.capture(Some(stellarr_client::voice::Source::Screen));
    c.voice = Some(voice);
}
/// The picture of the open step.
fn picture(c: &ChatScene) -> Vec<u8> {
    let mut s = Surface::new(1280, 800);
    c.paint_security_step(&mut s);
    s.pixels().to_vec()
}

/// A share that starts while the codes are up hides them from the screen and
/// from what may read it aloud there, and moves nothing.
#[test]
fn new_codes_are_neither_shown_nor_read_on_a_shared_screen() {
    let shot = |shared: bool, code: &str| {
        let mut c = scene(1280, 800, Page::Login);
        c.security_told(Told::Step(Enrollment::Save(vec![Secret::new(code.into())])));
        if shared {
            share(&mut c);
        }
        let t = tree(&c);
        let saved = named(&t, web!("auth.codes.saved")).node.bounds();
        (picture(&c), said(&t), saved)
    };
    let (one, words, saved) = shot(false, "AAAA-1111");
    assert!(words.contains("AAAA-1111"));
    assert!(one != shot(false, "BBBB-2222").0);
    let (one, words, shared) = shot(true, "AAAA-1111");
    assert!(!words.contains("AAAA-1111"));
    assert!(words.contains(crate::appearance::code_hidden()));
    assert!(one == shot(true, "BBBB-2222").0);
    assert_eq!(saved, shared);
}

/// Whoever has the key makes the account's codes for good: a shared screen
/// has neither it nor its QR code, though it can still be copied.
#[test]
fn a_new_key_and_its_qr_code_stay_off_a_shared_screen() {
    let shot = |shared: bool, secret: &str| {
        let mut c = scene(1280, 800, Page::Login);
        c.security_told(Told::Step(choose(true, true)));
        c.security_told(Told::Step(enter_with(secret)));
        if shared {
            share(&mut c);
        }
        let code = named(&tree(&c), web!("auth.mfa.code")).node.bounds();
        (picture(&c), code, c)
    };
    let (one, code, _) = shot(false, "AAAABBBBCCCCDDDD");
    assert!(one != shot(false, "EEEEFFFFGGGGHHHH").0);
    let (one, shared, mut c) = shot(true, "AAAABBBBCCCCDDDD");
    assert!(one == shot(true, "EEEEFFFFGGGGHHHH").0);
    assert_eq!(code, shared);
    let words = said(&tree(&c));
    assert!(!words.contains("AAAA") && !words.contains(web!("auth.enroll.qrLabel")));
    assert_eq!(words.matches(crate::appearance::code_hidden()).count(), 2);
    press(&mut c, web!("auth.enroll.copy"));
    let Some(Action::CopySecret(key)) = c.take_action() else {
        panic!("the key was not copied")
    };
    assert_eq!(key.reveal(), "AAAABBBBCCCCDDDD");
}

/// What is typed to confirm a change is dots there, a password shown by its
/// button before the share included.
#[test]
fn a_password_and_a_backup_code_are_dots_on_a_shared_screen() {
    let show = web!("auth.password.show");
    let steps: [fn() -> (Told, bool); 2] = [
        || (Told::Password(None), true),
        || (Told::Ways(vec![way(WayKind::Recovery, "")], false), false),
    ];
    for step in steps {
        let shots = ["sample-1", "sample-2"].map(|typed| {
            let (told, button) = step();
            let mut c = scene(1280, 800, Page::Login);
            c.security_told(told);
            c.event(Event::Text(typed.into()), 0);
            if button {
                press(&mut c, show);
            }
            let open = picture(&c);
            share(&mut c);
            let shared = picture(&c);
            if button {
                press(&mut c, show);
                assert!(picture(&c) == shared, "the button shows it");
            }
            (open, shared)
        });
        let [one, two] = shots;
        assert!(one.0 != two.0 && one.1 == two.1);
    }
}

#[test]
fn a_question_is_read_alone_with_its_answers() {
    let mut c = scene(1280, 800, Page::Sessions);
    click(&mut c, Target::RevokeOthers);
    assert_eq!(title(&c), web!("security.sessions.signOutOthersTitle"));
    let t = tree(&c);
    assert_eq!(t.items.len(), 3, "the card and its two answers");
    let cancel = named(&t, web!("common.cancel"));
    assert!(cancel.focused);
    assert!(cancel.focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.account.question.is_none() && c.take_action().is_none());
    assert_ne!(title(&c), web!("security.sessions.signOutOthersTitle"));
    // The red answer does it.
    click(&mut c, Target::RevokeOthers);
    c.answer_security(true);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(0, Op::Security(Task::RevokeOthers)))
    ));
}

#[test]
#[ignore = "writes synthetic security previews to STELLARR_PREVIEW_DIR"]
fn preview_security() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    type Shot = (&'static str, u32, u32, Page, fn(&mut ChatScene));
    let shots: [Shot; 13] = [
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
            c.security_told(Told::Step(choose(false, false)));
            c.security_told(Told::Trust(14));
            c.security_told(Told::Step(enter()));
        }),
        ("question", 680, 760, Page::Login, |c| {
            click(c, Target::Remove(0));
        }),
        ("providers", 1280, 800, Page::Login, |c| {
            c.security_control(Target::Link(1));
        }),
        ("providers", 320, 680, Page::Login, |c| {
            c.security_control(Target::Link(1));
        }),
        ("provider-step", 680, 760, Page::Login, |c| {
            c.security_told(Told::Provider(vec!["Forgejo".into(), "Keycloak".into()]));
        }),
        ("link-browser", 680, 760, Page::Login, |c| {
            click(c, Target::Link(1));
            c.take_action();
            c.security_told(Told::Browser);
        }),
        ("codes", 320, 680, Page::Login, |c| {
            click(c, Target::Regenerate);
            c.answer_security(true);
            c.take_action();
            c.security_told(ten_codes());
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
