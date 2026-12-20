use super::*;
use stellarr_client::chat_ops::admin::access::{Action, Rule, Subject, Target, View};

fn access(label: impl Into<String>, action: Action) -> Choice {
    request(label, Request::Access(action))
}

pub(super) fn choices(
    menu: &stellarr_client::chat_ops::admin::Menu,
    allowed: impl Fn(&str) -> bool,
    items: &mut Vec<Choice>,
) {
    if allowed("viewAuditLog") {
        items.push(access(web!("srv.nav.audit"), Action::Audit(None)))
    }
    if allowed("manageChannels") {
        items.push(edit(
            tr!("+ Nowa sekcja", "+ New section", "+ Neuer Bereich"),
            Edit::Section(None),
        ));
        for s in &menu.sections {
            items.push(access(
                tr_fmt!(
                    "Sekcja    ·    {}",
                    "Section    ·    {}",
                    "Bereich    ·    {}",
                    s.name
                ),
                Action::Arrange(s.clone()),
            ));
        }
    }
    if allowed("manageRoles") {
        for s in &menu.sections {
            items.push(access(
                tr_fmt!(
                    "Uprawnienia sekcji    ·    {}",
                    "Section permissions    ·    {}",
                    "Bereichsrechte    ·    {}",
                    s.name
                ),
                Action::List(Target::Section(s.id.clone())),
            ));
        }
        for r in &menu.channels {
            items.push(access(
                tr_fmt!(
                    "Uprawnienia    ·    #{}",
                    "Permissions    ·    #{}",
                    "Rechte    ·    #{}",
                    r.name
                ),
                Action::List(Target::Channel(r.id.clone())),
            ));
        }
    }
}

pub(super) fn show(t: &mut Tools, view: View) {
    let back = request(
        tr!(
            "Wróć do ustawień",
            "Back to settings",
            "Zurück zu Einstellungen"
        ),
        Request::Menu,
    );
    match view {
        View::Layout(sections, index) => {
            let Some(section) = sections.get(index) else {
                return;
            };
            let mut items = vec![edit(
                web!("srv.webhooks.rename"),
                Edit::Section(Some(section.clone())),
            )];
            if index > 0 {
                items.push(access(
                    tr_fmt!(
                        "Przenieś nad · {}",
                        "Move above · {}",
                        "Darüber verschieben · {}",
                        sections[index - 1].name
                    ),
                    Action::Shift(sections.clone(), index, true),
                ));
            }
            if let Some(next) = sections.get(index + 1) {
                items.push(access(
                    tr_fmt!(
                        "Przenieś pod · {}",
                        "Move below · {}",
                        "Darunter verschieben · {}",
                        next.name
                    ),
                    Action::Shift(sections.clone(), index, false),
                ));
            }
            items.push(access(
                tr!(
                    "Usuń pustą sekcję…",
                    "Delete empty section…",
                    "Leeren Bereich löschen…"
                ),
                Action::ConfirmDelete(section.clone()),
            ));
            items.push(back);
            t.show(
                format!("{} / {} · {}", index + 1, sections.len(), section.name),
                "",
                items,
            );
        }
        View::ConfirmDelete(section) => {
            t.show(
                tr_fmt!(
                    "Usunąć sekcję „{}”?",
                    "Delete section “{}”?",
                    "Bereich „{}“ löschen?",
                    section.name
                ),
                "",
                vec![
                    access(web!("friends.cancel"), Action::Arrange(section.clone())),
                    access(
                        tr_fmt!("Usuń · {}", "Delete · {}", "Löschen · {}", section.name),
                        Action::Delete(section),
                    ),
                ],
            );
        }
        View::Deleted => t.show(
            tr!("Usunięto sekcję", "Section deleted", "Bereich gelöscht"),
            "",
            vec![back],
        ),
        View::Section(s) => t.show(
            tr_fmt!(
                "Zapisano sekcję {}",
                "Saved section {}",
                "Bereich {} gespeichert",
                s.name
            ),
            "",
            vec![back],
        ),
        View::Saved(target, subject) => t.show(
            tr!(
                "Zapisano uprawnienia",
                "Permissions saved",
                "Rechte gespeichert"
            ),
            "",
            vec![
                match subject {
                    Subject::Member { .. } => access(
                        tr!("Uprawnienia osób", "Member permissions", "Mitgliederrechte"),
                        Action::Members(target),
                    ),
                    Subject::Role { .. } => access(
                        tr!("Uprawnienia ról", "Role permissions", "Rollenrechte"),
                        Action::List(target),
                    ),
                },
                back,
            ],
        ),
        View::Members(target, title, rows) => {
            let mut items = vec![access(
                tr!("Wróć do ról", "Back to roles", "Zurück zu Rollen"),
                Action::List(target.clone()),
            )];
            for (user, rule) in rows {
                let label = format!(
                    "@{} · {} · +{} / −{}",
                    user.username,
                    user.display_name,
                    rule.allow.len(),
                    rule.deny.len()
                );
                items.push(edit(
                    label,
                    Edit::Rule(
                        target.clone(),
                        format!("@{} · {title}", user.username),
                        rule,
                    ),
                ));
            }
            t.show(
                tr_fmt!(
                    "Osoby · {title}",
                    "Members · {title}",
                    "Mitglieder · {title}"
                ),
                "",
                items,
            )
        }
        View::Rules(target, title, roles, rules) => {
            let mut items = vec![access(
                tr!("Uprawnienia osób", "Member permissions", "Mitgliederrechte"),
                Action::Members(target.clone()),
            )];
            for role in roles.into_iter().filter(|r| !r.is_owner) {
                let rule = rules
                    .iter()
                    .find(|r| matches!(&r.subject,Subject::Role{role_id} if role_id==&role.id))
                    .cloned()
                    .unwrap_or_else(|| Rule {
                        subject: Subject::Role { role_id: role.id },
                        allow: vec![],
                        deny: vec![],
                    });
                let label = tr_fmt!(
                    "{}    ·    Zezwól {}    ·    Zabroń {}",
                    "{}    ·    Allow {}    ·    Deny {}",
                    "{}    ·    Erlauben {}    ·    Verbieten {}",
                    role.name,
                    rule.allow.len(),
                    rule.deny.len()
                );
                items.push(edit(
                    label,
                    Edit::Rule(target.clone(), format!("{} · {title}", role.name), rule),
                ));
            }
            items.push(back);
            t.show(
                tr_fmt!("Role · {title}", "Roles · {title}", "Rollen · {title}"),
                "",
                items,
            )
        }
        View::Audit(entries) => {
            let next = entries.last().filter(|_| entries.len() >= 50).map(|e| {
                access(
                    tr!("Starsze wpisy", "Older entries", "Ältere Einträge"),
                    Action::Audit(Some(e.at.clone())),
                )
            });
            let mut items = entries
                .into_iter()
                .map(|e| {
                    let line = format!("{}    ·    {}", e.at, e.summary);
                    (line.clone(), Pick::Copy(line))
                })
                .collect::<Vec<_>>();
            items.extend(next);
            items.push(back);
            t.show(
                tr!(
                    "Dziennik · wybierz, by skopiować",
                    "Audit log · select to copy",
                    "Protokoll · zum Kopieren auswählen"
                ),
                "",
                items,
            )
        }
    }
}
pub(super) fn label(rule: &Rule, key: &str, name: &str) -> String {
    let state = if rule.allow.iter().any(|s| s == key) {
        web!("settings.permission.allow")
    } else if rule.deny.iter().any(|s| s == key) {
        tr!("Zabroń", "Deny", "Verbieten")
    } else {
        web!("settings.permission.inherit")
    };
    format!("{state}    ·    {name}")
}

pub(super) fn cycle(items: &mut [Choice], key: &str, name: &str) -> Option<String> {
    let rule = items.iter_mut().find_map(|(_, item)| match item {
        Pick::Submit(edit) => match &mut **edit {
            Edit::Rule(_, _, rule) => Some(rule),
            _ => None,
        },
        _ => None,
    })?;
    if rule.allow.iter().any(|s| s == key) {
        rule.allow.retain(|s| s != key);
        rule.deny.push(key.into());
    } else if rule.deny.iter().any(|s| s == key) {
        rule.deny.retain(|s| s != key);
    } else {
        rule.allow.push(key.into());
    }
    Some(label(rule, key, name))
}
#[test]
fn rule_cycles_without_changing_other_permissions() {
    let mut t = Tools::default();
    let target = Target::Section("area".into());
    t.editor_form(Box::new(Edit::Rule(
        target.clone(),
        "role".into(),
        Rule {
            subject: Subject::Role {
                role_id: "role".into(),
            },
            allow: vec![],
            deny: vec!["sendMessages".into()],
        },
    )));
    for (allow, deny) in [(true, false), (false, true), (false, false)] {
        t.permission(0, "viewChannel", "Dostęp");
        let (_, Pick::Submit(edit)) = &t.choices[t.choices.len() - 2] else {
            panic!()
        };
        let Request::Access(Action::Save(place, rule)) = t.request(edit).unwrap() else {
            panic!()
        };
        assert_eq!(place, target);
        assert_eq!(rule.allow.contains(&"viewChannel".into()), allow);
        assert_eq!(rule.deny.contains(&"viewChannel".into()), deny);
        assert!(rule.deny.contains(&"sendMessages".into()));
    }
}

#[test]
fn member_editor_preserves_subject_and_target() {
    let mut t = Tools::default();
    let target = Target::Channel("room".into());
    let subject = Subject::Member {
        user_id: "person".into(),
    };
    t.editor_form(Box::new(Edit::Rule(
        target.clone(),
        "@anna · #room".into(),
        Rule {
            subject: subject.clone(),
            allow: vec![],
            deny: vec![],
        },
    )));
    assert!(t.title.contains("@anna · #room"));
    for _ in 0..2 {
        t.permission(0, "viewChannel", "Dostęp");
    }
    let (_, Pick::Submit(edit)) = &t.choices[t.choices.len() - 2] else {
        panic!()
    };
    let Request::Access(Action::Save(place, rule)) = t.request(edit).unwrap() else {
        panic!()
    };
    assert_eq!(place, target);
    assert_eq!(rule.subject, subject);
    assert_eq!(rule.deny, ["viewChannel"]);
    assert!(rule.allow.is_empty());
}

#[test]
fn section_delete_defaults_to_cancel() {
    let mut tools = Tools::default();
    let section = stellarr_client::chat_ops::admin::access::Section {
        id: "s".into(),
        name: "News".into(),
    };
    show(&mut tools, View::ConfirmDelete(section.clone()));
    assert!(
        matches!(&tools.choices[tools.selected].1,Pick::Run(Op::Admin(Request::Access(Action::Arrange(s)))) if s==&section)
    );
    assert!(
        matches!(&tools.choices[1].1,Pick::Run(Op::Admin(Request::Access(Action::Delete(s)))) if s==&section)
    );
}
