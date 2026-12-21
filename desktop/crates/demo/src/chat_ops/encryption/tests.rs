use super::*;

const CODE: &str = "00112233-44556677-8899AABB-CCDDEEFF-00112233-44556677-8899AABB-CCDDEEFF";

fn scene() -> ChatScene {
    ChatScene::connected(840, 600, "Home".into(), "Me".into(), vec!["channel".into()])
}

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

// Opens the pane from its entry and answers with `report`.
fn open(s: &mut ChatScene, report: Report) {
    s.tools.show("Security", "", vec![entry()]);
    s.choose(0);
    assert_eq!(
        s.take_action(),
        Some(Action::Chat(0, Op::Encryption(Task::Status)))
    );
    s.chat_result(0, ResultView::Encryption(report));
}

fn row(s: &ChatScene, find: impl Fn(&Pick) -> bool) -> usize {
    s.tools.choices.iter().position(|(_, p)| find(p)).unwrap()
}

fn step(s: &ChatScene, find: impl Fn(&Step) -> bool) -> usize {
    row(s, |p| matches!(p, Pick::Encryption(b) if find(b)))
}

// Wrapped text starts with its first line.
fn shows(s: &ChatScene, text: &str) -> bool {
    s.tools
        .choices
        .iter()
        .any(|(l, _)| !l.is_empty() && text.starts_with(l.as_str()))
}

fn labels(s: &ChatScene) -> String {
    s.tools
        .choices
        .iter()
        .map(|(l, _)| l.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn removing_another_device_needs_its_own_confirmation() {
    let mut s = scene();
    open(&mut s, Report::Status(Box::new(status(true, false))));
    let text = labels(&s);
    assert!(text.contains("Stellarr Desktop · ") && text.contains("2026-12-01 10:00"));
    assert!(shows(&s, keeping(Keeping::Missing)));
    // The current device has no removal row.
    let remove = step(
        &s,
        |p| matches!(p, Step::Remove(id, _) if id == "old-laptop"),
    );
    assert!(
        !s.tools
            .choices
            .iter()
            .any(|(_, p)| matches!(p, Pick::Encryption(b) if matches!(&**b, Step::Remove(id, _) if id == "this-device")))
    );
    s.choose(remove);
    assert!(s.take_action().is_none());
    assert_eq!(s.tools.title, web!("e2ee.settings.removeTitle"));
    let confirm = row(
        &s,
        |p| matches!(p, Pick::Run(Op::Encryption(Task::RemoveDevice(id))) if id == "old-laptop"),
    );
    s.choose(confirm);
    assert_eq!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Encryption(Task::RemoveDevice("old-laptop".into()))
        ))
    );
}

#[test]
fn unlocking_takes_a_masked_code_and_refuses_a_blank_one() {
    let mut s = scene();
    open(&mut s, Report::Status(Box::new(status(true, false))));
    assert!(labels(&s).contains(web!("e2ee.settings.forgot")));
    s.choose(step(&s, |p| matches!(p, Step::Ask(Ask::Unlock))));
    assert!(s.tools.form.private);
    let submit = step(&s, |p| matches!(p, Step::Submit(Ask::Unlock)));
    s.choose(submit);
    assert!(s.take_action().is_none());
    assert!(!s.tools.error.is_empty());
    s.tools.form.fields[0].insert(CODE);
    s.choose(submit);
    let action = s.take_action().unwrap();
    assert!(!format!("{action:?}").contains("8899AABB"));
    assert_eq!(
        action,
        Action::Chat(0, Op::Encryption(Task::Unlock(Secret::new(CODE.into()))))
    );
    assert!(s.tools.form.fields[0].body.is_empty());
}

#[test]
fn a_kept_key_changes_the_code_without_typing_it() {
    let mut s = scene();
    open(&mut s, Report::Status(Box::new(status(true, true))));
    assert!(!labels(&s).contains(web!("e2ee.settings.forgot")));
    s.choose(step(&s, |p| {
        matches!(p, Step::Ask(Ask::Change { kept: true, .. }))
    }));
    s.choose(step(&s, |p| matches!(p, Step::Submit(_))));
    assert_eq!(
        s.take_action(),
        Some(Action::Chat(
            0,
            Op::Encryption(Task::Change(Secret::new(String::new())))
        ))
    );
}

#[test]
fn an_account_without_keys_offers_a_recovery_code_only() {
    let mut s = scene();
    open(&mut s, Report::Status(Box::new(status(false, false))));
    row(&s, |p| {
        matches!(p, Pick::Run(Op::Encryption(Task::Prepare)))
    });
    assert!(!labels(&s).contains(web!("e2ee.settings.devices")));
    assert!(shows(
        &s,
        &format!(
            "{} · {}",
            web!("e2ee.settings.pin"),
            web!("e2ee.settings.pinNone")
        )
    ));
}

#[test]
fn a_new_code_is_drawn_from_the_secret_and_never_becomes_a_label() {
    for ticket in [None, Some("ticket-1".to_owned())] {
        let mut s = scene();
        open(
            &mut s,
            Report::Code {
                code: Secret::new(CODE.into()),
                ticket: ticket.clone(),
                legacy: false,
                reset: ticket.is_some(),
            },
        );
        assert!(!labels(&s).contains("8899AABB") && !labels(&s).contains("44556677"));
        let halves: Vec<&str> = s
            .tools
            .choices
            .iter()
            .filter_map(|(_, p)| match p {
                Pick::Encryption(b) => b.code(),
                _ => None,
            })
            .collect();
        assert_eq!(halves.concat(), CODE);
        s.choose(step(&s, |p| matches!(p, Step::Saved(..))));
        match ticket {
            None => assert_eq!(
                s.take_action(),
                Some(Action::Chat(
                    0,
                    Op::Encryption(Task::Setup(Secret::new(CODE.into())))
                ))
            ),
            Some(ticket) => {
                // A reset confirms with the account password, blank if none.
                assert!(s.take_action().is_none());
                assert!(s.tools.form.private);
                s.choose(step(&s, |p| {
                    matches!(p, Step::Submit(Ask::Password { .. }))
                }));
                assert_eq!(
                    s.take_action(),
                    Some(Action::Chat(
                        0,
                        Op::Encryption(Task::Reset(ticket, Secret::new(String::new())))
                    ))
                );
            }
        }
    }
}

#[test]
fn forgetting_the_code_explains_the_loss_before_new_keys() {
    let mut s = scene();
    open(&mut s, Report::Status(Box::new(status(true, false))));
    s.choose(step(&s, |p| matches!(p, Step::Forgot)));
    assert!(s.take_action().is_none());
    assert_eq!(s.tools.title, web!("e2ee.forgot.title"));
    assert!(shows(&s, web!("e2ee.forgot.note")));
    s.choose(row(&s, |p| {
        matches!(p, Pick::Run(Op::Encryption(Task::PrepareReset)))
    }));
    assert_eq!(
        s.take_action(),
        Some(Action::Chat(0, Op::Encryption(Task::PrepareReset)))
    );
}

#[test]
fn codes_and_key_changes_wait_for_the_call_to_end() {
    let mut s = scene();
    let mut voice = stellarr_client::voice::fixture();
    voice.current = Some(0);
    s.voice = Some(voice);
    open(&mut s, Report::Status(Box::new(status(true, true))));
    s.choose(step(&s, |p| matches!(p, Step::Ask(Ask::Change { .. }))));
    s.choose(step(&s, |p| matches!(p, Step::Submit(_))));
    assert!(s.take_action().is_none());
    assert!(!s.tools.error.is_empty() && !s.tools.busy);
    // Reading the status and removing a device stay available.
    s.voice.as_mut().unwrap().current = None;
    s.choose(step(&s, |p| matches!(p, Step::Submit(_))));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Encryption(Task::Change(_))))
    ));
}
