use super::*;
use stellarr_client::chat_ops::security::{Op as Task, View};
pub(super) fn overview() -> Choice {
    run(
        tr!(
            "Bezpieczeństwo i sesje",
            "Security and sessions",
            "Sicherheit und Sitzungen"
        ),
        Op::Security(Task::Overview),
    )
}
pub(super) fn show(t: &mut Tools, view: View, w: u32) {
    if let Some(events) = view.activity {
        let mut rows = vec![overview()];
        if events.is_empty() {
            rows.push((
                tr!("Brak zdarzeń", "No events", "Keine Ereignisse").into(),
                Pick::Info,
            ))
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
        t.show(
            tr!(
                "Historia zabezpieczeń",
                "Security history",
                "Sicherheitsverlauf"
            ),
            "",
            rows,
        );
        return;
    }
    if let Some(message) = view.message {
        let mut rows = vec![overview()];
        admin::bots::info(&mut rows, language::worker_message(message), w);
        t.show(tr!("Bezpieczeństwo", "Security", "Sicherheit"), "", rows);
        return;
    }
    let mut choices = vec![run(
        tr!(
            "Dodaj metodę MFA",
            "Add MFA method",
            "MFA-Methode hinzufügen"
        ),
        Op::Security(Task::Enroll),
    )];
    let has_password = view.account.has_password;
    choices.push(run(
        tr!(
            "Historia zabezpieczeń",
            "Security history",
            "Sicherheitsverlauf"
        ),
        Op::Security(Task::Activity),
    ));
    choices.push(super::encryption::entry());
    if view.account.methods.iter().any(|m| !m.pending) {
        choices.push(run(
            tr!(
                "Ponownie potwierdź MFA",
                "Verify MFA again",
                "MFA erneut bestätigen"
            ),
            Op::Security(Task::Reverify),
        ));
    }
    let open = |s: &str, form| (s.into(), Pick::Credential(Step::Open(form)));
    choices.push(open(
        if has_password {
            tr!("Zmień hasło…", "Change password…", "Passwort ändern…")
        } else {
            tr!(
                "Ustaw pierwsze hasło…",
                "Set your first password…",
                "Erstes Passwort festlegen…"
            )
        },
        Kind::Password(has_password),
    ));
    choices.push(open(
        tr!("Zmień e-mail…", "Change email…", "E-Mail ändern…"),
        Kind::Email(has_password),
    ));
    choices.push(open(
        tr!(
            "Potwierdź link z poczty…",
            "Confirm email link…",
            "E-Mail-Link bestätigen…"
        ),
        Kind::Confirm,
    ));
    for id in view.account.identities {
        let label = format!("{} · {}", id.name, id.created_at);
        choices.push(open(
            &tr_fmt!(
                "Odłącz · {label}…",
                "Disconnect · {label}…",
                "Trennen · {label}…"
            ),
            Kind::Unlink(id.id, label, has_password),
        ));
    }
    if !view.account.identity_providers.is_empty() {
        admin::bots::info(
            &mut choices,
            tr!(
                "Łączenie kont i ponowne logowanie przez dostawcę wymagają sesji przeglądarki.",
                "Linking accounts and signing in again through a provider require a browser session.",
                "Zum Verknüpfen und erneuten Anmelden über einen Anbieter ist eine Browsersitzung nötig."
            ),
            w,
        );
        for p in view.account.identity_providers {
            choices.push((p.display_name, Pick::Info));
        }
    }
    let confirm = |label: String, task| (label, Pick::Security(task));
    if view.account.methods.iter().any(|m| !m.pending) {
        choices.push(confirm(
            tr!(
                "Zastąp kody zapasowe",
                "Replace backup codes",
                "Ersatzcodes erneuern"
            )
            .into(),
            Task::Regenerate,
        ));
    }
    for method in view.account.methods.iter().filter(|m| !m.pending) {
        choices.push(
            if matches!(method.kind.as_str(), "totp" | "email" | "passkey") {
                confirm(
                    tr_fmt!(
                        "Usuń MFA · {} · {} · {}",
                        "Remove MFA · {} · {} · {}",
                        "MFA entfernen · {} · {} · {}",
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
            tr!(
                "Wyloguj pozostałe sesje",
                "Sign out other sessions",
                "Andere Sitzungen abmelden"
            )
            .into(),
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
            run(
                tr_fmt!("Teraz · {label}", "Current · {label}", "Aktuell · {label}"),
                Op::Security(Task::Overview),
            )
        } else {
            confirm(
                tr_fmt!(
                    "Wyloguj · {label}",
                    "Sign out · {label}",
                    "Abmelden · {label}"
                ),
                Task::Revoke(s.id),
            )
        });
    }
    for trusted in view.account.trusted_devices {
        choices.push(confirm(
            tr_fmt!(
                "Usuń zaufane urządzenie · {}",
                "Remove trusted device · {}",
                "Vertrauenswürdiges Gerät entfernen · {}",
                trusted.name
            ),
            Task::Untrust(trusted.id),
        ));
    }
    t.show(
        tr_fmt!(
            "MFA   ·   kody zapasowe: {}",
            "MFA   ·   backup codes: {}",
            "MFA   ·   Ersatzcodes: {}",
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
                    let mut fields = vec![web!("account.newPassword"), tr!("Powtórz", "Repeat", "Wiederholen")];
                    if *has {
                        fields.insert(0, tr!("Stare hasło", "Old password", "Altes Passwort"))
                    }
                    (
                        web!("account.password"),
                        fields,
                        if *has {
                            web!("account.changePassword")
                        } else {
                            web!("account.setPassword")
                        },
                        if *has {
                            tr!("Pozostałe sesje wygasną.", "Other sessions will expire.", "Andere Sitzungen laufen ab.").to_owned()
                        } else {
                            tr!("Wymagane jest niedawne logowanie lub MFA.", "Recent sign-in or MFA required.", "Kürzliche Anmeldung oder MFA nötig.").to_owned()
                        },
                    )
                }
                Kind::Email(has) => (
                    tr!("Nowy e-mail", "New email", "Neue E-Mail"),
                    if *has {
                        vec![web!("auth.enroll.emailName"), tr!("Powtórz", "Repeat", "Wiederholen"), web!("account.password")]
                    } else {
                        vec![web!("auth.enroll.emailName"), tr!("Powtórz", "Repeat", "Wiederholen")]
                    },
                    web!("account.sendEmailLink"),
                    tr!("Powtórz nowy adres. Pozostań zalogowany do potwierdzenia zmiany.", "Repeat the new address. Stay signed in until you confirm the change.", "Neue Adresse wiederholen. Bis zur Bestätigung angemeldet bleiben.").into(),
                ),
                Kind::Confirm => (
                    tr!("Zmiana adresu", "Change email", "E-Mail ändern"),
                    vec!["Link"],
                    tr!("Potwierdź zmianę", "Confirm change", "Änderung bestätigen"),
                    tr!("Wklej pełny link z własnej poczty. Nie wklejaj linku innej osoby.", "Paste the full link from your own email. Never use another person's link.", "Vollständigen Link aus deiner eigenen E-Mail einfügen. Keine fremden Links verwenden.").into(),
                ),
                Kind::Unlink(_, label, has) => (
                    tr!("Odłączenie", "Unlink account", "Verknüpfung aufheben"),
                    if *has { vec![web!("account.password")] } else { vec![] },
                    tr!("Odłącz konto", "Unlink account", "Konto trennen"),
                    tr_fmt!("Usunąć powiązanie z {label}? Zachowaj inną metodę logowania.", "Unlink {label}? Keep another sign-in method.", "{label} trennen? Behalte eine andere Anmeldemethode."),
                ),
            };
            let mut rows = vec![(
                web!("friends.cancel").into(),
                Pick::Run(Op::Security(Task::Overview)),
            )];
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
                t.error = tr!(
                    "Uzupełnij wszystkie pola ponownie.",
                    "Fill in all fields again.",
                    "Alle Felder erneut ausfüllen."
                )
                .into();
                return None;
            }
            let task = match kind {
                Kind::Password(has) => {
                    let old = if has { Some(values.next()?) } else { None };
                    let new = values.next()?;
                    if new != values.next()? {
                        t.error = tr!(
                            "Hasła różnią się. Wpisz je ponownie.",
                            "Passwords differ. Enter them again.",
                            "Passwörter stimmen nicht überein. Erneut eingeben."
                        )
                        .into();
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
                        t.error = tr!(
                            "Sprawdź adresy i wpisz dane ponownie.",
                            "Check the addresses and enter the details again.",
                            "Adressen prüfen und Daten erneut eingeben."
                        )
                        .into();
                        return None;
                    }
                    Task::Email(address, values.next())
                }
                Kind::Confirm => Task::ConfirmEmail(values.next()?),
                Kind::Unlink(id, _, _) => Task::Unlink(id, values.next()),
            };
            t.show(
                tr!("Bezpieczeństwo", "Security", "Sicherheit"),
                "",
                vec![overview()],
            );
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
