mod events;
use super::*;
use stellarr_client::chat_ops::agenda::events::Action as Calendar;
use stellarr_client::chat_ops::agenda::{Request, Scheduled, View, clock};
use stellarr_client::{
    chat_ops::agenda::account::{Change, Version},
    social::State,
};

#[derive(Clone)]
pub(super) enum Step {
    Calendar(Box<events::Step>),
    Channel(usize),
    Delete(String),
    Invite(String, String),
    Message(Option<Scheduled>),
    Manage(Box<Scheduled>, String),
    EditAccount(Box<Version>),
    Submit(Option<String>),
    Files(usize),
    Upload(usize, Vec<PathBuf>),

    Confirm(String, Request),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Agenda(Box::new(step)))
}
fn request(label: impl Into<String>, req: Request) -> Choice {
    run(label, Op::Agenda(req))
}
pub(super) fn menu() -> [Choice; 3] {
    [
        request(web!("channel.notifications"), Request::Inbox(None)),
        request(
            tr!(
                "Zaplanowane wiadomości",
                "Scheduled messages",
                "Geplante Nachrichten"
            ),
            Request::Schedule,
        ),
        request(web!("event.list"), Request::Events),
    ]
}
pub(super) fn voters(items: &mut Vec<Choice>, message: &Wire) {
    if let Some(poll) = &message.poll {
        for a in &poll.answers {
            items.push(request(
                tr_fmt!(
                    "Głosy · {} · {}",
                    "Votes · {} · {}",
                    "Stimmen · {} · {}",
                    a.votes,
                    a.text
                ),
                Request::Voters(message.id.clone(), a.id, None),
            ));
        }
    }
}
fn copy(text: &str, width: u32) -> Vec<Choice> {
    wrap(text, 15, width.saturating_sub(80).clamp(100, 480))
        .filter(|line| !line.is_empty())
        .map(|line| (line.into(), Pick::Copy(line.into())))
        .collect()
}
fn stamp(value: &str) -> String {
    clock::stamp(value)
}
fn place(row: &Scheduled, social: &State) -> String {
    let t = &row.target;
    let label = if let Some(id) = &t.conversation_id {
        social
            .conversations
            .iter()
            .find(|c| c.id == *id)
            .map(|c| format!("DM · {} (@{})", c.peer.display_name, c.peer.username))
            .unwrap_or_else(|| format!("DM · {id}"))
    } else {
        format!(
            "{} · #{}",
            t.server_name
                .as_deref()
                .or(t.server_id.as_deref())
                .unwrap_or(web!("srv.audit.kind.server")),
            t.channel_name
                .as_deref()
                .or(t.channel_id.as_deref())
                .unwrap_or(web!("srv.audit.f.channel"))
        )
    };
    label
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .collect()
}
pub(super) fn show(t: &mut Tools, view: View, width: u32, social: &State) {
    let inbox = request(
        tr!(
            "Wróć do powiadomień",
            "Back to notifications",
            "Zurück zu Mitteilungen"
        ),
        Request::Inbox(None),
    );
    let events = request(
        tr!("Wszystkie wydarzenia", "All events", "Alle Veranstaltungen"),
        Request::Events,
    );
    let mut items = vec![];
    let title = match view {
        View::Inbox(page) => {
            if page.unread_count > 0 {
                items.push(request(
                    tr!(
                        "Oznacz wszystkie jako przeczytane",
                        "Mark all as read",
                        "Alle als gelesen markieren"
                    ),
                    Request::ReadAll,
                ));
            }
            for n in page.items {
                items.push(request(
                    format!(
                        "{}{}",
                        if n.read_at.is_none() { "●  " } else { "" },
                        n.title
                    ),
                    Request::Read(n.id),
                ));
            }
            if let Some(next) = page.next_before_sequence {
                items.push(request(
                    tr!(
                        "Starsze powiadomienia",
                        "Older notifications",
                        "Ältere Mitteilungen"
                    ),
                    Request::Inbox(Some(next)),
                ))
            }
            items.push(request(
                tr!("Odśwież", "Refresh", "Aktualisieren"),
                Request::Inbox(None),
            ));
            items.push(request(
                tr!(
                    "Wszystkie zaplanowane wiadomości",
                    "All scheduled messages",
                    "Alle geplanten Nachrichten"
                ),
                Request::AccountQueue,
            ));
            tr_fmt!(
                "Powiadomienia · nowe: {}",
                "Notifications · unread: {}",
                "Mitteilungen · ungelesen: {}",
                page.unread_count
            )
        }
        View::Notification(n) => {
            items.extend(copy(&n.body, width));
            if let Some(target) = n.target {
                match target.kind.as_str() {
                    "event" => {
                        if let Some(id) = target.event_id {
                            items.push(request(
                                tr!("Otwórz wydarzenie", "Open event", "Veranstaltung öffnen"),
                                Request::Calendar(Calendar::Get(id)),
                            ))
                        }
                    }
                    "channel" => {
                        if let Some(index) = n.channel_index {
                            items.push(local(
                                tr!("Otwórz kanał", "Open channel", "Kanal öffnen"),
                                Step::Channel(index),
                            ))
                        }
                    }
                    "server-invite" => {
                        if let (Some(code), Some(name)) = (target.invite_code, target.server_name) {
                            items.push(local(
                                tr_fmt!("Dołącz do {name}…", "Join {name}…", "{name} beitreten…"),
                                Step::Invite(code, name),
                            ))
                        }
                    }
                    _ => {}
                }
            }
            items.push(inbox);
            items.push(local(
                tr!(
                    "Usuń powiadomienie…",
                    "Delete notification…",
                    "Mitteilung löschen…"
                ),
                Step::Delete(n.id),
            ));
            n.title
        }
        View::Voters(id, answer, page) => {
            for user in page.voters {
                items.push((user.display_name, Pick::Info));
            }
            if items.is_empty() {
                items.push((
                    tr!("Brak głosów", "No votes", "Keine Stimmen").into(),
                    Pick::Info,
                ));
            }
            if let Some(cursor) = page.next_cursor {
                items.push(request(
                    tr!("Następne osoby", "More people", "Weitere Personen"),
                    Request::Voters(id, answer, Some(cursor)),
                ))
            }
            tr!("Głosujący", "Voters", "Abstimmende").into()
        }
        View::AccountQueue(rows) => {
            if rows.is_empty() {
                items.push((
                    tr!(
                        "Brak zaplanowanych wiadomości",
                        "No scheduled messages",
                        "Keine geplanten Nachrichten"
                    )
                    .into(),
                    Pick::Info,
                ));
            }
            for row in rows {
                let target = place(&row, social);
                let failed = if row.state == "failed" {
                    tr!("Błąd · ", "Error · ", "Fehler · ")
                } else {
                    ""
                };
                items.push(local(
                    format!(
                        "{failed}{} · {} · {}",
                        stamp(&row.send_at),
                        target,
                        row.content.as_deref().unwrap_or(web!("dm.attachment"))
                    ),
                    Step::Manage(Box::new(row), target),
                ));
            }
            items.push(request(
                tr!("Odśwież", "Refresh", "Aktualisieren"),
                Request::AccountQueue,
            ));
            tr_fmt!(
                "Zaplanowane na koncie · {}",
                "Scheduled on account · {}",
                "Im Konto geplant · {}",
                clock::name()
            )
        }
        View::Schedule(rows) => {
            items.push(local(
                tr!(
                    "+ Zaplanuj wiadomość",
                    "+ Schedule message",
                    "+ Nachricht planen"
                ),
                Step::Message(None),
            ));
            items.push(request(
                tr!(
                    "Wszystkie serwery i rozmowy",
                    "All servers and chats",
                    "Alle Server und Chats"
                ),
                Request::AccountQueue,
            ));
            for row in rows {
                let status = if row.state == "failed" {
                    tr!("Błąd · ", "Error · ", "Fehler · ")
                } else {
                    ""
                };
                items.push(local(
                    format!(
                        "{status}{} · {}",
                        stamp(&row.send_at),
                        row.content.as_deref().unwrap_or(web!("dm.attachment"))
                    ),
                    Step::Message(Some(row)),
                ));
            }
            items.push(request(
                tr!("Odśwież", "Refresh", "Aktualisieren"),
                Request::Schedule,
            ));
            tr_fmt!(
                "Na tym kanale · {}",
                "In this channel · {}",
                "In diesem Kanal · {}",
                clock::name()
            )
        }
        View::Events(rows) => {
            items.push(request(
                tr!(
                    "+ Utwórz wydarzenie",
                    "+ Create event",
                    "+ Veranstaltung erstellen"
                ),
                Request::Calendar(Calendar::Edit(None)),
            ));
            for e in rows {
                items.push(request(
                    format!("{} · {}", stamp(&e.starts_at), e.name),
                    Request::Calendar(Calendar::Get(e.id)),
                ))
            }
            items.push(request(
                tr!("Odśwież", "Refresh", "Aktualisieren"),
                Request::Events,
            ));
            tr_fmt!(
                "Wydarzenia · {}",
                "Events · {}",
                "Veranstaltungen · {}",
                clock::name()
            )
        }
        View::Editor(editor) => return events::editor(t, *editor),
        View::People(page) => return events::people(t, page),
        View::Meeting(e) => {
            let mine = e.mine.as_deref().unwrap_or("none");
            let state = match mine {
                "signed" => tr!("Zapisano", "Signed up", "Angemeldet"),
                "waiting" => tr!("Lista oczekujących", "Waiting list", "Warteliste"),
                _ => tr!("Bez zapisu", "Not signed up", "Nicht angemeldet"),
            };
            items.extend(copy(
                &format!(
                    "{} {}\n{}\n{}\n{}\n{state} · {} · {} {}",
                    stamp(&e.starts_at),
                    clock::name(),
                    e.ends_at
                        .as_deref()
                        .map(|s| tr_fmt!(
                            "Do {} {}",
                            "Until {} {}",
                            "Bis {} {}",
                            stamp(s),
                            clock::name()
                        ))
                        .unwrap_or_default(),
                    e.place
                        .text
                        .as_deref()
                        .unwrap_or(web!("voice.mediaSessionChannel")),
                    e.description.as_deref().unwrap_or(""),
                    language::counted(
                        e.signed_up,
                        ["osoba", "osoby", "osób"],
                        ["person", "people"],
                        ["Person", "Personen"]
                    ),
                    tr!("Czeka:", "Waiting:", "Warteliste:"),
                    e.waiting
                ),
                width,
            ));
            events::details(&mut items, &e, width);
            if !matches!(e.state.as_str(), "ended" | "cancelled") {
                items.push(request(
                    if mine == "none" {
                        web!("event.signUp")
                    } else {
                        web!("event.signOut")
                    },
                    Request::Attend(e.id, e.occurrence_id, mine == "none"),
                ));
            }
            items.push(events);
            e.name
        }
        View::Changed(label, req) => {
            items.push(request(
                tr!("Odśwież listę", "Refresh list", "Liste aktualisieren"),
                req,
            ));
            language::worker_message(label).into()
        }
    };
    t.show(title, "", items)
}
pub(super) fn choose(t: &mut Tools, step: Step, width: u32) -> Option<Op> {
    let mut fields = vec![];
    let mut actions = vec![];
    let title = match step {
        Step::Channel(_) => return None,
        Step::Invite(code, name) => {
            let mut rows = vec![request(web!("friends.cancel"), Request::Inbox(None))];
            admin::bots::info(
                &mut rows,
                &tr_fmt!(
                    "Dołączyć do serwera „{name}”?",
                    "Join server “{name}”?",
                    "Server „{name}“ beitreten?"
                ),
                width,
            );
            rows.push(run(
                web!("shell.joinServer"),
                Op::Servers(stellarr_client::chat_ops::servers::Request::Invite(code)),
            ));
            t.show(web!("auth.setup.stepInvite"), "", rows);
            return None;
        }
        Step::Delete(id) => {
            t.show(
                tr!(
                    "Usunąć powiadomienie?",
                    "Delete notification?",
                    "Mitteilung löschen?"
                ),
                "",
                vec![
                    request(web!("friends.cancel"), Request::Read(id.clone())),
                    request(web!("common.remove"), Request::DeleteNotice(id)),
                ],
            );
            return None;
        }
        Step::Files(index) => {
            fields.extend([
                (web!("srv.audit.f.description"), t.edit.body.clone()),
                (tr!("Termin", "Time", "Zeit"), clock::after(60)),
            ]);
            for path in &t.files {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                admin::bots::info(&mut actions, &name, width);
            }
            actions.push(local(
                tr!(
                    "Zaplanuj z plikami",
                    "Schedule with files",
                    "Mit Dateien planen"
                ),
                Step::Upload(index, t.files.clone()),
            ));
            tr!(
                "Załączniki · RRRR-MM-DD GG:MM",
                "Attachments · YYYY-MM-DD HH:MM",
                "Anhänge · JJJJ-MM-TT HH:MM"
            )
        }
        Step::Upload(_, files) => {
            let mut fields = t.form.fields.iter().map(|f| f.body.trim().to_owned());
            return Some(Op::Agenda(Request::Upload(
                files,
                fields.next()?,
                clock::to_utc(&fields.next()?)
                    .map_err(|e| t.error = language::worker_message(e).into())
                    .ok()?,
            )));
        }
        Step::Manage(row, target) => {
            let version = row.version();
            let at = stamp(&row.send_at);
            let content = row.content.unwrap_or_default();
            if row.state == "pending" {
                fields.extend([
                    (web!("composer.commands.group.message"), content),
                    (tr!("Termin", "Time", "Zeit"), at),
                ]);
                actions.push(local(
                    tr!("Zapisz termin", "Save time", "Zeit speichern"),
                    Step::EditAccount(version.clone()),
                ));
            } else {
                admin::bots::info(
                    &mut actions,
                    &tr_fmt!(
                        "Błąd wysyłki · {at}",
                        "Send failed · {at}",
                        "Versandfehler · {at}"
                    ),
                    width,
                );
                actions.extend(copy(&content, width));
            }
            admin::bots::info(&mut actions, &target, width);
            if let Some(failure) = row.failure {
                admin::bots::info(&mut actions, &failure.code, width);
            }
            for file in row.attachments {
                admin::bots::info(
                    &mut actions,
                    &format!("{} · {} B", file.name, file.size),
                    width,
                );
            }
            for (title, action) in [
                (
                    tr!(
                        "Wyślij zapisaną wersję teraz",
                        "Send saved version now",
                        "Gespeicherte Version jetzt senden"
                    ),
                    Change::Deliver,
                ),
                (
                    tr!(
                        "Usuń z kolejki",
                        "Remove from queue",
                        "Aus Warteschlange entfernen"
                    ),
                    Change::Cancel,
                ),
            ] {
                actions.push(local(
                    title,
                    Step::Confirm(
                        format!("{title} · {target}"),
                        Request::Manage(version.clone(), action),
                    ),
                ));
            }
            actions.push(request(
                tr!("Powrót", "Back", "Zurück"),
                Request::AccountQueue,
            ));
            tr!(
                "Zaplanowane na koncie",
                "Scheduled on account",
                "Im Konto geplant"
            )
        }
        Step::EditAccount(version) => {
            let mut fields = t.form.fields.iter().map(|f| f.body.trim().to_owned());
            return Some(Op::Agenda(Request::Manage(
                version,
                Change::Edit(
                    fields.next()?,
                    clock::to_utc(&fields.next()?)
                        .map_err(|e| t.error = language::worker_message(e).into())
                        .ok()?,
                ),
            )));
        }
        Step::Message(row) => {
            let content = row
                .as_ref()
                .and_then(|m| m.content.clone())
                .unwrap_or_default();
            let at = row
                .as_ref()
                .map(|m| stamp(&m.send_at))
                .unwrap_or_else(|| clock::after(60));
            fields.extend([
                (web!("composer.commands.group.message"), content),
                (tr!("Termin", "Time", "Zeit"), at),
            ]);
            actions.push(local(
                tr!("Zapisz termin", "Save time", "Zeit speichern"),
                Step::Submit(row.as_ref().map(|m| m.id.clone())),
            ));
            if let Some(m) = row {
                if let Some(failure) = m.failure {
                    admin::bots::info(
                        &mut actions,
                        &tr_fmt!(
                            "Błąd wysyłki · {}",
                            "Send failed · {}",
                            "Versandfehler · {}",
                            failure.code
                        ),
                        width,
                    );
                }
                for file in m.attachments {
                    admin::bots::info(
                        &mut actions,
                        &format!("{} · {} B", file.name, file.size),
                        width,
                    );
                }
                for (title, action) in [
                    (
                        tr!(
                            "Wyślij zapisaną wersję teraz",
                            "Send saved version now",
                            "Gespeicherte Version jetzt senden"
                        ),
                        Request::SendNow(m.id.clone()),
                    ),
                    (
                        tr!(
                            "Usuń z kolejki",
                            "Remove from queue",
                            "Aus Warteschlange entfernen"
                        ),
                        Request::Cancel(m.id),
                    ),
                ] {
                    actions.push(local(title, Step::Confirm(title.into(), action)));
                }
            }
            actions.push(request(tr!("Powrót", "Back", "Zurück"), Request::Schedule));
            tr!(
                "Zaplanuj · RRRR-MM-DD GG:MM",
                "Schedule · YYYY-MM-DD HH:MM",
                "Planen · JJJJ-MM-TT HH:MM"
            )
        }
        Step::Calendar(step) => return events::choose(t, *step, width),
        Step::Confirm(label, req) => {
            t.show(
                format!("{label}?"),
                "",
                vec![
                    request(
                        web!("friends.cancel"),
                        if matches!(req, Request::Manage(..)) {
                            Request::AccountQueue
                        } else {
                            Request::Schedule
                        },
                    ),
                    request(web!("e2ee.card.confirm"), req),
                ],
            );
            return None;
        }
        Step::Submit(id) => {
            let mut fields = t.form.fields.iter().map(|f| f.body.trim().to_owned());
            return Some(Op::Agenda(Request::Save(
                id,
                fields.next()?,
                clock::to_utc(&fields.next()?)
                    .map_err(|e| t.error = language::worker_message(e).into())
                    .ok()?,
            )));
        }
    };
    let mut choices = fields
        .iter()
        .enumerate()
        .map(|(i, (key, _))| {
            (
                if i == 1 {
                    tr_fmt!("Termin · {}", "Time · {}", "Zeit · {}", clock::name())
                } else {
                    (*key).into()
                },
                Pick::Field(i),
            )
        })
        .collect::<Vec<_>>();
    choices.extend(actions);
    t.show(title, "", choices);
    t.form.fields = fields
        .into_iter()
        .map(|(_, body)| Draft {
            caret: body.len(),
            body,
            anchor: None,
        })
        .collect();
    None
}
#[test]
fn scheduled_editor_submits_and_refreshes() {
    let mut scene = ChatScene::new(420, 640, 8);
    let t = &mut scene.tools;
    assert!(choose(t, Step::Message(None), 420).is_none());
    t.form.fields[0].body = "Lunch".into();
    let at = clock::to_utc(&t.form.fields[1].body).unwrap();
    scene.choose(2);
    assert!(
        matches!(scene.take_action(), Some(Action::Chat(_,Op::Agenda(Request::Save(None,body,time)))) if body=="Lunch" && time==at)
    );
    scene.chat_result(
        scene.active,
        ResultView::Agenda(View::Changed("OK", Request::Schedule)),
    );
    assert!(matches!(
        scene.take_action(),
        Some(Action::Chat(_, Op::Agenda(Request::Schedule)))
    ));
}

#[test]
fn scheduled_files_keep_caption_and_channel() {
    let mut scene = ChatScene::connected(
        320,
        580,
        "S".into(),
        "Me".into(),
        vec!["general".into(), "other".into()],
    );
    scene.event(Event::Drop("test.png".into()), 0);
    scene.event(Event::Text("Lunch".into()), 0);
    scene.choose(scene.tools.choices.len() - 2);
    assert_eq!(scene.tools.form.fields[0].body, "Lunch");
    let submit = scene.tools.choices.len() - 2;
    scene.active = 1;
    scene.choose(submit);
    assert!(scene.take_action().is_none());
    scene.active = 0;
    scene.choose(submit);
    assert!(
        matches!(scene.take_action(),Some(Action::Chat(0,Op::Agenda(Request::Upload(paths,text,_)))) if paths==[PathBuf::from("test.png")] && text=="Lunch")
    );
    assert!(scene.tools.transferring);
}
