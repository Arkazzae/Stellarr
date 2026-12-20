use super::*;
use stellarr_client::chat_ops::admin::access::{Action, Rule, Target, View};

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
            items.push(edit(
                format!("Edytuj sekcję    ·    {}", s.name),
                Edit::Section(Some(s.clone())),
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
        View::Section(s) => t.show(format!("Zapisano sekcję {}", s.name), "", vec![back]),
        View::Saved(target) => t.show(
            "Zapisano uprawnienia",
            "",
            vec![access("Uprawnienia ról", Action::List(target)), back],
        ),
        View::Rules(target, roles, rules) => {
            let mut items = vec![];
            for role in roles.into_iter().filter(|r| !r.is_owner) {
                let rule = rules
                    .iter()
                    .find(|r| r.role_id == role.id)
                    .cloned()
                    .unwrap_or_else(|| Rule {
                        role_id: role.id,
                        allow: vec![],
                        deny: vec![],
                    });
                let label = format!(
                    "{}    ·    Zezwól {}    ·    Zabroń {}",
                    role.name,
                    rule.allow.len(),
                    rule.deny.len()
                );
                items.push(edit(label, Edit::Rule(target.clone(), role.name, rule)));
            }
            items.push(back);
            t.show("Uprawnienia ról", "", items)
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
            role_id: "role".into(),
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
