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
        items.push(access("Dziennik zdarzeń", Action::Audit(None)))
    }
    if allowed("manageChannels") {
        items.push(edit("+ Nowa sekcja", Edit::Section(None)));
        for s in &menu.sections {
            items.push(access(
                format!("Sekcja    ·    {}", s.name),
                Action::Arrange(s.clone()),
            ));
        }
    }
    if allowed("manageRoles") {
        for s in &menu.sections {
            items.push(access(
                format!("Uprawnienia sekcji    ·    {}", s.name),
                Action::List(Target::Section(s.id.clone())),
            ));
        }
        for r in &menu.channels {
            items.push(access(
                format!("Uprawnienia    ·    #{}", r.name),
                Action::List(Target::Channel(r.id.clone())),
            ));
        }
    }
}

pub(super) fn show(t: &mut Tools, view: View) {
    let back = request("Wróć do ustawień", Request::Menu);
    match view {
        View::Layout(sections, index) => {
            let Some(section) = sections.get(index) else {
                return;
            };
            let mut items = vec![edit("Zmień nazwę", Edit::Section(Some(section.clone())))];
            if index > 0 {
                items.push(access(
                    format!("Przenieś nad · {}", sections[index - 1].name),
                    Action::Shift(sections.clone(), index, true),
                ));
            }
            if let Some(next) = sections.get(index + 1) {
                items.push(access(
                    format!("Przenieś pod · {}", next.name),
                    Action::Shift(sections.clone(), index, false),
                ));
            }
            items.push(access(
                "Usuń pustą sekcję…",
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
                format!("Usunąć sekcję „{}”?", section.name),
                "",
                vec![
                    access("Anuluj", Action::Arrange(section.clone())),
                    access(format!("Usuń · {}", section.name), Action::Delete(section)),
                ],
            );
        }
        View::Deleted => t.show("Usunięto sekcję", "", vec![back]),
        View::Section(s) => t.show(format!("Zapisano sekcję {}", s.name), "", vec![back]),
        View::Saved(target, subject) => t.show(
            "Zapisano uprawnienia",
            "",
            vec![
                match subject {
                    Subject::Member { .. } => access("Uprawnienia osób", Action::Members(target)),
                    Subject::Role { .. } => access("Uprawnienia ról", Action::List(target)),
                },
                back,
            ],
        ),
        View::Members(target, title, rows) => {
            let mut items = vec![access("Wróć do ról", Action::List(target.clone()))];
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
            t.show(format!("Osoby · {title}"), "", items)
        }
        View::Rules(target, title, roles, rules) => {
            let mut items = vec![access("Uprawnienia osób", Action::Members(target.clone()))];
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
                let label = format!(
                    "{}    ·    Zezwól {}    ·    Zabroń {}",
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
            t.show(format!("Role · {title}"), "", items)
        }
        View::Audit(entries) => {
            let next = entries
                .last()
                .filter(|_| entries.len() >= 50)
                .map(|e| access("Starsze wpisy", Action::Audit(Some(e.at.clone()))));
            let mut items = entries
                .into_iter()
                .map(|e| {
                    let line = format!("{}    ·    {}", e.at, e.summary);
                    (line.clone(), Pick::Copy(line))
                })
                .collect::<Vec<_>>();
            items.extend(next);
            items.push(back);
            t.show("Dziennik · wybierz, by skopiować", "", items)
        }
    }
}
pub(super) fn label(rule: &Rule, key: &str, name: &str) -> String {
    let state = if rule.allow.iter().any(|s| s == key) {
        "Zezwól"
    } else if rule.deny.iter().any(|s| s == key) {
        "Zabroń"
    } else {
        "Dziedzicz"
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
