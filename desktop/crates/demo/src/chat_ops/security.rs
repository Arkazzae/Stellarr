use super::*;
use stellarr_client::chat_ops::security::{Op as Task, View};
pub(super) fn overview() -> Choice {
    run("Bezpieczeństwo i sesje", Op::Security(Task::Overview))
}
pub(super) fn show(t: &mut Tools, view: View) {
    let mut choices = vec![run("Dodaj metodę MFA", Op::Security(Task::Enroll))];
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
