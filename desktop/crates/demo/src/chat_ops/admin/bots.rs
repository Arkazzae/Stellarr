use super::*;
use stellarr_client::chat_ops::admin::bots::{Action, Catalogue, ChangeSet};

#[derive(Clone)]
pub(crate) struct Step {
    list: Arc<Catalogue>,
    index: usize,
    page: Page,
}
#[derive(Clone)]
enum Page {
    Details,
    Channels(Vec<String>),
    Toggle(usize),
    Confirm(ChangeSet),
}
fn step(list: &Arc<Catalogue>, index: usize, page: Page) -> Pick {
    Pick::Bots(Box::new(Step {
        list: list.clone(),
        index,
        page,
    }))
}
pub(super) fn menu() -> Choice {
    request("Boty serwera", Request::Bots(Action::List))
}
pub(super) fn list(t: &mut Tools, list: Arc<Catalogue>) {
    let mut items = vec![];
    for (index, e) in list.bots.iter().enumerate() {
        let status = match &e.installation {
            None => "Dostępny",
            Some(_) if !e.app.enabled => "Wyłączony",
            Some(i) if i.state == "awaiting-operator" => "Nowy operator",
            Some(i) if i.pending.is_some() => "Aktualizacja",
            Some(i) if i.channel_ids.is_empty() => "Brak kanałów",
            Some(_) if e.app.online => "Aktywny",
            _ => "Offline",
        };
        items.push((
            format!("{status} · {} · {}", e.app.name, e.app.slug),
            step(&list, index, Page::Details),
        ));
    }
    let title = if items.is_empty() {
        "Brak dostępnych botów"
    } else {
        "Boty serwera"
    };
    items.push(menu());
    t.show(format!("{title} · {}", list.name), "", items);
}
pub(in crate::chat_ops) fn info(rows: &mut Vec<Choice>, text: &str, w: u32) {
    let width = w.saturating_sub(92).clamp(120, 450);
    for line in wrap(text, 15, width) {
        rows.push((line.into(), Pick::Info));
    }
}
pub(crate) fn choose(t: &mut Tools, step_data: Step, w: u32) {
    let Step { list, index, page } = step_data;
    let Some(e) = list.bots.get(index) else {
        return;
    };
    let app = &e.app;
    let button = |s: &str, p: Page| (s.to_string(), step(&list, index, p));
    let back = button("Wróć do szczegółów", Page::Details);
    let mut rows = vec![];
    match page {
        Page::Details => {
            rows.push(menu());
            let mut line = |s: String| info(&mut rows, &s, w);
            line(format!("Serwer · {}", list.name));
            line(format!(
                "{} · {} · {}",
                app.slug,
                app.version,
                if app.enabled && app.online {
                    "online"
                } else if app.enabled {
                    "offline"
                } else {
                    "wyłączony"
                }
            ));
            line(app.description.clone());
            line(format!("Autor · {} · {}", app.author.name, app.author.url));
            line(format!(
                "Operator · {} · {}",
                app.operator.name, app.operator.url
            ));
            line("commands.respond · Operator otrzyma polecenie i jego argumenty. Bot może odpowiedzieć w wybranym kanale. Nie wpisuj sekretów.".into());
            for cmd in &app.commands {
                line(format!("/{} · {}", cmd.name, cmd.description));
                for arg in &cmd.options {
                    line(format!(
                        "{} · {}{} · {}",
                        arg.name,
                        arg.kind,
                        if arg.required { " · wymagane" } else { "" },
                        arg.description
                    ));
                }
            }
            if let Some(i) = &e.installation {
                line(format!("Zainstalowano · {}", i.version));
                if i.operator != app.operator {
                    line(format!(
                        "Poprzedni operator · {} · {}",
                        i.operator.name, i.operator.url
                    ));
                }
                if let Some(p) = &i.pending {
                    line(format!(
                        "Zmiany w {} · {} · termin {}",
                        p.version, p.difference.kind, p.expires_at
                    ));
                    for c in &p.difference.changes {
                        line(format!(
                            "{} {} {}",
                            c.what,
                            c.command.as_deref().unwrap_or(""),
                            c.option.as_deref().unwrap_or("")
                        ));
                    }
                }
                rows.push(button(
                    "Zmień kanały",
                    Page::Channels(i.channel_ids.clone()),
                ));
                if i.pending.is_some() {
                    rows.push(button(
                        "Zatwierdź wersję…",
                        Page::Confirm(ChangeSet::AcceptVersion),
                    ));
                }
                if i.operator != app.operator {
                    rows.push(button(
                        "Zatwierdź operatora…",
                        Page::Confirm(ChangeSet::AcceptOperator),
                    ));
                }
                rows.push(button("Odinstaluj…", Page::Confirm(ChangeSet::Remove)));
            } else if app.enabled {
                rows.push(button("Wybierz kanały…", Page::Channels(vec![])));
            }
            t.show(app.name.clone(), "", rows);
        }
        Page::Channels(ids) => {
            rows.push(back);
            for (n, (id, name)) in list.channels.iter().enumerate() {
                rows.push(button(
                    &format!("{} · #{name}", if ids.contains(id) { "Tak" } else { "Nie" }),
                    Page::Toggle(n),
                ));
            }
            let change = if e.installation.is_some() {
                ChangeSet::Channels(ids.clone())
            } else {
                ChangeSet::Install(ids.clone())
            };
            rows.push(button("Dalej", Page::Confirm(change)));
            t.show(format!("Kanały · {}", app.name), "", rows);
            t.permissions = ids;
        }
        Page::Toggle(n) => {
            let Some((id, _)) = list.channels.get(n) else {
                return;
            };
            let mut ids = std::mem::take(&mut t.permissions);
            if ids.contains(id) {
                ids.retain(|v| v != id)
            } else {
                ids.push(id.clone())
            }
            choose(
                t,
                Step {
                    list,
                    index,
                    page: Page::Channels(ids),
                },
                w,
            );
            t.selected = n + 1;
        }
        Page::Confirm(change) => {
            if matches!(&change,ChangeSet::Install(ids) if ids.is_empty()) {
                t.error = "Wybierz przynajmniej jeden kanał.".into();
                return;
            }
            let cancel = match &change {
                ChangeSet::Channels(ids) | ChangeSet::Install(ids) => Page::Channels(ids.clone()),
                _ => Page::Details,
            };
            rows.push(button("Anuluj", cancel));
            info(
                &mut rows,
                &format!("{} · {} · {}", list.name, app.name, app.slug),
                w,
            );
            let label = match &change {
                ChangeSet::Install(_) => "Zainstaluj",
                ChangeSet::Channels(_) => "Zapisz kanały",
                ChangeSet::AcceptOperator => "Zatwierdź operatora",
                ChangeSet::AcceptVersion => "Zatwierdź wersję",
                ChangeSet::Remove => "Odinstaluj bota",
            };
            if !matches!(change, ChangeSet::Remove) {
                info(
                    &mut rows,
                    &format!(
                        "Wersja katalogowa {} · {} · {}",
                        app.version, app.operator.name, app.operator.url
                    ),
                    w,
                );
            }
            if let ChangeSet::Install(ids) | ChangeSet::Channels(ids) = &change {
                if ids.is_empty() {
                    info(&mut rows, "Bot straci dostęp do wszystkich kanałów.", w)
                }
                for (id, name) in &list.channels {
                    if ids.contains(id) {
                        info(&mut rows, &format!("#{name}"), w)
                    }
                }
            }
            rows.push(request(
                label,
                Request::Bots(Action::Apply {
                    reviewed: list.clone(),
                    app: app.id.clone(),
                    change,
                }),
            ));
            t.show("Potwierdź zmianę", "", rows);
        }
    }
}
#[test]
fn explicit_channel_review_before_install() {
    use stellarr_client::chat_ops::admin::bots::{App, Entry, Party};
    let operator = Party {
        name: "Host".into(),
        url: "https://example.test".into(),
    };
    let list = Arc::new(Catalogue {
        server: "s".into(),
        name: "Space".into(),
        channels: vec![("channel".into(), "chat".into())],
        bots: vec![Entry {
            app: App {
                id: "dice".into(),
                slug: "dice".into(),
                name: "Dice".into(),
                version: "1".into(),
                description: "Test".into(),
                author: operator.clone(),
                operator,
                enabled: true,
                online: true,
                commands: vec![],
            },
            installation: None,
        }],
    });
    let mut t = Tools::default();
    let page = |t: &mut Tools, page| {
        choose(
            t,
            Step {
                list: list.clone(),
                index: 0,
                page,
            },
            320,
        )
    };
    page(&mut t, Page::Channels(vec![]));
    page(&mut t, Page::Confirm(ChangeSet::Install(vec![])));
    assert!(!t.error.is_empty());
    page(&mut t, Page::Toggle(0));
    let Pick::Bots(next) = t.choices[2].1.clone() else {
        panic!()
    };
    choose(&mut t, *next, 320);
    assert_eq!(t.choices[t.selected].0, "Anuluj");
    assert!(t.choices.iter().any(|(s, _)| s == "#chat"));
    assert!(
        matches!(&t.choices[t.choices.len()-2].1,Pick::Run(Op::Admin(Request::Bots(Action::Apply{change:ChangeSet::Install(ids),..}))) if ids==&["channel"])
    );
}
