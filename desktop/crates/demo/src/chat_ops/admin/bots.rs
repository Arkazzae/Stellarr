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
    request(
        tr!("Boty serwera", "Server bots", "Server-Bots"),
        Request::Bots(Action::List),
    )
}
pub(super) fn list(t: &mut Tools, list: Arc<Catalogue>) {
    let mut items = vec![];
    for (index, e) in list.bots.iter().enumerate() {
        let status = match &e.installation {
            None => tr!("Dostępny", "Available", "Verfügbar"),
            Some(_) if !e.app.enabled => web!("channel.slowMode.off"),
            Some(i) if i.state == "awaiting-operator" => web!("srv.bots.operator.new"),
            Some(i) if i.pending.is_some() => tr!("Aktualizacja", "Update", "Aktualisierung"),
            Some(i) if i.channel_ids.is_empty() => {
                tr!("Brak kanałów", "No channels", "Keine Kanäle")
            }
            Some(_) if e.app.online => tr!("Aktywny", "Active", "Aktiv"),
            _ => "Offline",
        };
        items.push((
            format!("{status} · {} · {}", e.app.name, e.app.slug),
            step(&list, index, Page::Details),
        ));
    }
    let title = if items.is_empty() {
        tr!(
            "Brak dostępnych botów",
            "No bots available",
            "Keine Bots verfügbar"
        )
    } else {
        tr!("Boty serwera", "Server bots", "Server-Bots")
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
    let back = button(
        tr!("Wróć do szczegółów", "Back to details", "Zurück zu Details"),
        Page::Details,
    );
    let mut rows = vec![];
    match page {
        Page::Details => {
            rows.push(menu());
            let mut line = |s: String| info(&mut rows, &s, w);
            line(tr_fmt!(
                "Serwer · {}",
                "Server · {}",
                "Server · {}",
                list.name
            ));
            line(format!(
                "{} · {} · {}",
                app.slug,
                app.version,
                if app.enabled && app.online {
                    "online"
                } else if app.enabled {
                    "offline"
                } else {
                    tr!("wyłączony", "disabled", "deaktiviert")
                }
            ));
            line(app.description.clone());
            line(tr_fmt!(
                "Autor · {} · {}",
                "Author · {} · {}",
                "Autor · {} · {}",
                app.author.name,
                app.author.url
            ));
            line(tr_fmt!(
                "Operator · {} · {}",
                "Operator · {} · {}",
                "Betreiber · {} · {}",
                app.operator.name,
                app.operator.url
            ));
            line(tr!("commands.respond · Operator otrzyma polecenie i jego argumenty. Bot może odpowiedzieć w wybranym kanale. Nie wpisuj sekretów.", "commands.respond · The operator receives the command and its arguments. The bot can reply in the selected channel. Never enter secrets.", "commands.respond · Der Betreiber erhält den Befehl und seine Argumente. Der Bot kann im gewählten Kanal antworten. Keine Geheimnisse eingeben.").into());
            for cmd in &app.commands {
                line(format!("/{} · {}", cmd.name, cmd.description));
                for arg in &cmd.options {
                    line(format!(
                        "{} · {}{} · {}",
                        arg.name,
                        arg.kind,
                        if arg.required {
                            tr!(" · wymagane", " · required", " · erforderlich")
                        } else {
                            ""
                        },
                        arg.description
                    ));
                }
            }
            if let Some(i) = &e.installation {
                line(tr_fmt!(
                    "Zainstalowano · {}",
                    "Installed · {}",
                    "Installiert · {}",
                    i.version
                ));
                if i.operator != app.operator {
                    line(tr_fmt!(
                        "Poprzedni operator · {} · {}",
                        "Previous operator · {} · {}",
                        "Vorheriger Betreiber · {} · {}",
                        i.operator.name,
                        i.operator.url
                    ));
                }
                if let Some(p) = &i.pending {
                    line(tr_fmt!(
                        "Zmiany w {} · {} · termin {}",
                        "Changes to {} · {} · deadline {}",
                        "Änderungen an {} · {} · Frist {}",
                        p.version,
                        p.difference.kind,
                        p.expires_at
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
                    tr!("Zmień kanały", "Change channels", "Kanäle ändern"),
                    Page::Channels(i.channel_ids.clone()),
                ));
                if i.pending.is_some() {
                    rows.push(button(
                        tr!(
                            "Zatwierdź wersję…",
                            "Approve version…",
                            "Version bestätigen…"
                        ),
                        Page::Confirm(ChangeSet::AcceptVersion),
                    ));
                }
                if i.operator != app.operator {
                    rows.push(button(
                        tr!(
                            "Zatwierdź operatora…",
                            "Approve operator…",
                            "Betreiber bestätigen…"
                        ),
                        Page::Confirm(ChangeSet::AcceptOperator),
                    ));
                }
                rows.push(button(
                    tr!("Odinstaluj…", "Uninstall…", "Deinstallieren…"),
                    Page::Confirm(ChangeSet::Remove),
                ));
            } else if app.enabled {
                rows.push(button(
                    tr!("Wybierz kanały…", "Choose channels…", "Kanäle auswählen…"),
                    Page::Channels(vec![]),
                ));
            }
            t.show(app.name.clone(), "", rows);
        }
        Page::Channels(ids) => {
            rows.push(back);
            for (n, (id, name)) in list.channels.iter().enumerate() {
                rows.push(button(
                    &format!(
                        "{} · #{name}",
                        if ids.contains(id) {
                            tr!("Tak", "Yes", "Ja")
                        } else {
                            tr!("Nie", "No", "Nein")
                        }
                    ),
                    Page::Toggle(n),
                ));
            }
            let change = if e.installation.is_some() {
                ChangeSet::Channels(ids.clone())
            } else {
                ChangeSet::Install(ids.clone())
            };
            rows.push(button(
                web!("shell.createServerNext"),
                Page::Confirm(change),
            ));
            t.show(
                tr_fmt!("Kanały · {}", "Channels · {}", "Kanäle · {}", app.name),
                "",
                rows,
            );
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
                t.error = tr!(
                    "Wybierz przynajmniej jeden kanał.",
                    "Select at least one channel.",
                    "Mindestens einen Kanal auswählen."
                )
                .into();
                return;
            }
            let cancel = match &change {
                ChangeSet::Channels(ids) | ChangeSet::Install(ids) => Page::Channels(ids.clone()),
                _ => Page::Details,
            };
            rows.push(button(web!("friends.cancel"), cancel));
            info(
                &mut rows,
                &format!("{} · {} · {}", list.name, app.name, app.slug),
                w,
            );
            let label = match &change {
                ChangeSet::Install(_) => web!("srv.bots.install"),
                ChangeSet::Channels(_) => web!("srv.bots.manage.saveChannels"),
                ChangeSet::AcceptOperator => tr!(
                    "Zatwierdź operatora",
                    "Approve operator",
                    "Betreiber bestätigen"
                ),
                ChangeSet::AcceptVersion => {
                    tr!("Zatwierdź wersję", "Approve version", "Version bestätigen")
                }
                ChangeSet::Remove => tr!("Odinstaluj bota", "Uninstall bot", "Bot deinstallieren"),
            };
            if !matches!(change, ChangeSet::Remove) {
                info(
                    &mut rows,
                    &tr_fmt!(
                        "Wersja katalogowa {} · {} · {}",
                        "Directory version {} · {} · {}",
                        "Katalogversion {} · {} · {}",
                        app.version,
                        app.operator.name,
                        app.operator.url
                    ),
                    w,
                );
            }
            if let ChangeSet::Install(ids) | ChangeSet::Channels(ids) = &change {
                if ids.is_empty() {
                    info(
                        &mut rows,
                        tr!(
                            "Bot straci dostęp do wszystkich kanałów.",
                            "The bot will lose access to every channel.",
                            "Der Bot verliert den Zugriff auf alle Kanäle."
                        ),
                        w,
                    )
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
            t.show(
                tr!("Potwierdź zmianę", "Confirm change", "Änderung bestätigen"),
                "",
                rows,
            );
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
