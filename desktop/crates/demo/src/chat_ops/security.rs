use super::*;
use stellarr_client::chat_ops::security::{Op as Task, View};
pub(super) fn overview() -> Choice {
    run("Bezpieczeństwo i sesje", Op::Security(Task::Overview))
}
pub(super) fn show(t: &mut Tools, view: View, w: u32) {
    if let Some(events) = view.activity {
        let mut rows = vec![overview()];
        if events.is_empty() {
            rows.push(("Brak zdarzeń".into(), Pick::Info))
        }
        for event in events {
            admin::bots::info(
                &mut rows,
                &format!(
                    "{} · {} · {} · {} · {}",
                    event.created_at, event.kind, event.detail, event.device, event.ip_address
                ),
                w,
            );
        }
        t.show("Historia zabezpieczeń", "", rows);
        return;
    }
    if let Some(message) = view.message {
        let mut rows = vec![overview()];
        admin::bots::info(&mut rows, message, w);
        t.show("Bezpieczeństwo", "", rows);
        return;
    }
    let mut choices = vec![run("Dodaj metodę MFA", Op::Security(Task::Enroll))];
    let has_password = view.account.has_password;
    choices.push(run("Historia zabezpieczeń", Op::Security(Task::Activity)));
    if view.account.methods.iter().any(|m| !m.pending) {
        choices.push(run("Ponownie potwierdź MFA", Op::Security(Task::Reverify)));
    }
    let open = |s: &str, form| (s.into(), Pick::Credential(Step::Open(form)));
    choices.push(open(
        if has_password {
            "Zmień hasło…"
        } else {
            "Ustaw pierwsze hasło…"
        },
        Kind::Password(has_password),
    ));
    choices.push(open("Zmień e-mail…", Kind::Email(has_password)));
    choices.push(open("Potwierdź link z poczty…", Kind::Confirm));
    for id in view.account.identities {
        let label = format!("{} · {}", id.name, id.created_at);
        choices.push(open(
            &format!("Odłącz · {label}…"),
            Kind::Unlink(id.id, label, has_password),
        ));
    }
    if !view.account.identity_providers.is_empty() {
        admin::bots::info(
            &mut choices,
            "Łączenie kont i ponowne logowanie przez dostawcę wymagają sesji przeglądarki.",
            w,
        );
        for p in view.account.identity_providers {
            choices.push((p.display_name, Pick::Info));
        }
    }
    let confirm = |label: String, task| (label, Pick::Security(task));
    if view.account.methods.iter().any(|m| !m.pending) {
        choices.push(confirm("Zastąp kody zapasowe".into(), Task::Regenerate));
    }
    for method in view.account.methods.iter().filter(|m| !m.pending) {
        choices.push(
            if matches!(method.kind.as_str(), "totp" | "email" | "passkey") {
                confirm(
                    format!(
                        "Usuń MFA · {} · {} · {}",
                        method.kind,
                        method.id.get(..8).unwrap_or_default(),
                        method.name
                    ),
                    Task::RemoveMethod(method.id.clone()),
                )
            } else {
                run(
                    format!("MFA · {}", method.name),
                    Op::Security(Task::Overview),
                )
            },
        );
    }
    if view.sessions.iter().any(|s| !s.current) {
        choices.push(confirm(
            "Wyloguj pozostałe sesje".into(),
            Task::RevokeOthers,
        ));
    }
    for s in view.sessions {
        let date = s
            .last_seen_at
            .get(..16)
            .unwrap_or_default()
            .replace('T', " ");
        let label = format!("{} · {} · {}", s.device, s.ip_address, date);
        choices.push(if s.current {
            run(format!("Teraz · {label}"), Op::Security(Task::Overview))
        } else {
            confirm(format!("Wyloguj · {label}"), Task::Revoke(s.id))
        });
    }
    for trusted in view.account.trusted_devices {
        choices.push(confirm(
            format!("Usuń zaufane urządzenie · {}", trusted.name),
            Task::Untrust(trusted.id),
        ));
    }
    t.show(
        format!(
            "MFA   ·   kody zapasowe: {}",
            view.account.remaining_recovery_codes
        ),
        "",
        choices,
    );
}

#[derive(Clone)]
pub(super) enum Kind {
    Password(bool),
    Email(bool),
    Confirm,
    Unlink(String, String, bool),
}
#[derive(Clone)]
pub(super) enum Step {
    Open(Kind),
    Apply(Kind),
}
pub(super) fn choose(t: &mut Tools, step: Step, w: u32) -> Option<Task> {
    use stellarr_client::social::Secret;
    match step {
        Step::Open(kind) => {
            let (title, mut fields, button, warning) = match &kind {
                Kind::Password(has) => {
                    let mut fields = vec!["Nowe hasło", "Powtórz"];
                    if *has {
                        fields.insert(0, "Stare hasło")
                    }
                    (
                        "Hasło",
                        fields,
                        if *has {
                            "Zmień hasło"
                        } else {
                            "Ustaw hasło"
                        },
                        if *has {
                            "Pozostałe sesje wygasną.".to_owned()
                        } else {
                            "Wymagane jest niedawne logowanie lub MFA.".to_owned()
                        },
                    )
                }
                Kind::Email(has) => (
                    "Nowy e-mail",
                    if *has {
                        vec!["E-mail", "Powtórz", "Hasło"]
                    } else {
                        vec!["E-mail", "Powtórz"]
                    },
                    "Wyślij link",
                    "Powtórz nowy adres. Pozostań zalogowany do potwierdzenia zmiany.".into(),
                ),
                Kind::Confirm => (
                    "Zmiana adresu",
                    vec!["Link"],
                    "Potwierdź zmianę",
                    "Wklej pełny link z własnej poczty. Nie wklejaj linku innej osoby.".into(),
                ),
                Kind::Unlink(_, label, has) => (
                    "Odłączenie",
                    if *has { vec!["Hasło"] } else { vec![] },
                    "Odłącz konto",
                    format!("Usunąć powiązanie z {label}? Zachowaj inną metodę logowania."),
                ),
            };
            let mut rows = vec![("Anuluj".into(), Pick::Run(Op::Security(Task::Overview)))];
            let count = fields.len();
            for (i, label) in fields.drain(..).enumerate() {
                rows.push((label.into(), Pick::Field(i)))
            }
            admin::bots::info(&mut rows, &warning, w);
            rows.push((button.into(), Pick::Credential(Step::Apply(kind))));
            t.show(title, "", rows);
            t.form.private = true;
            t.form.fields = (0..count).map(|_| Draft::default()).collect();
            t.selected = usize::from(count > 0);
            None
        }
        Step::Apply(kind) => {
            let mut values = t
                .form
                .fields
                .iter_mut()
                .map(|f| Secret::new(std::mem::take(f).body))
                .collect::<Vec<_>>()
                .into_iter();
            if values.as_slice().iter().any(|s| s.reveal().is_empty()) {
                t.error = "Uzupełnij wszystkie pola ponownie.".into();
                return None;
            }
            let task = match kind {
                Kind::Password(has) => {
                    let old = if has { Some(values.next()?) } else { None };
                    let new = values.next()?;
                    if new != values.next()? {
                        t.error = "Hasła różnią się. Wpisz je ponownie.".into();
                        return None;
                    }
                    match old {
                        Some(old) => Task::Password(old, new),
                        None => Task::FirstPassword(new),
                    }
                }
                Kind::Email(_) => {
                    let address = values.next()?;
                    if address != values.next()? || !address.reveal().contains('@') {
                        t.error = "Sprawdź adresy i wpisz dane ponownie.".into();
                        return None;
                    }
                    Task::Email(address, values.next())
                }
                Kind::Confirm => Task::ConfirmEmail(values.next()?),
                Kind::Unlink(id, _, _) => Task::Unlink(id, values.next()),
            };
            t.show("Bezpieczeństwo", "", vec![overview()]);
            Some(task)
        }
    }
}
#[test]
fn passwords_are_masked_and_never_queued_for_replay() {
    let mut t = Tools::default();
    let form = Kind::Password(true);
    choose(&mut t, Step::Open(form.clone()), 320);
    assert!(t.form.private);
    for (f, value) in t
        .form
        .fields
        .iter_mut()
        .zip(["old-credential", "new-credential", "mismatch"])
    {
        f.insert(value)
    }
    assert!(choose(&mut t, Step::Apply(form.clone()), 320).is_none());
    assert!(t.form.fields.iter().all(|f| f.body.is_empty()));
    for (f, value) in
        t.form
            .fields
            .iter_mut()
            .zip(["old-credential", "new-credential", "new-credential"])
    {
        f.insert(value)
    }
    let task = choose(&mut t, Step::Apply(form), 320).unwrap();
    assert!(matches!(task, Task::Password(..)));
    assert!(!format!("{task:?}").contains("credential"));
    assert!(
        t.form.fields.is_empty()
            && t.choices
                .iter()
                .all(|(_, p)| !matches!(p, Pick::Credential(_)))
    );
}
