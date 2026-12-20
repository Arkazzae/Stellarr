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
        request("Powiadomienia", Request::Inbox(None)),
        request("Zaplanowane wiadomości", Request::Schedule),
        request("Wydarzenia", Request::Events),
    ]
}
pub(super) fn voters(items: &mut Vec<Choice>, message: &Wire) {
    if let Some(poll) = &message.poll {
        for a in &poll.answers {
            items.push(request(
                format!("Głosy · {} · {}", a.votes, a.text),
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
                .unwrap_or("Serwer"),
            t.channel_name
                .as_deref()
                .or(t.channel_id.as_deref())
                .unwrap_or("Kanał")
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
    let inbox = request("Wróć do powiadomień", Request::Inbox(None));
    let events = request("Wszystkie wydarzenia", Request::Events);
    let mut items = vec![];
    let title = match view {
        View::Inbox(page) => {
            if page.unread_count > 0 {
                items.push(request(
                    "Oznacz wszystkie jako przeczytane",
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
                items.push(request("Starsze powiadomienia", Request::Inbox(Some(next))))
            }
            items.push(request("Odśwież", Request::Inbox(None)));
            items.push(request(
                "Wszystkie zaplanowane wiadomości",
                Request::AccountQueue,
            ));
            format!("Powiadomienia · {} nowych", page.unread_count)
        }
        View::Notification(n) => {
            items.extend(copy(&n.body, width));
            if let Some(target) = n.target {
                match target.kind.as_str() {
                    "event" => {
                        if let Some(id) = target.event_id {
                            items.push(request(
                                "Otwórz wydarzenie",
                                Request::Calendar(Calendar::Get(id)),
                            ))
                        }
                    }
                    "channel" => {
                        if let Some(index) = n.channel_index {
                            items.push(local("Otwórz kanał", Step::Channel(index)))
                        }
                    }
                    "server-invite" => {
                        if let (Some(code), Some(name)) = (target.invite_code, target.server_name) {
                            items.push(local(
                                format!("Dołącz do {name}…"),
                                Step::Invite(code, name),
                            ))
                        }
                    }
                    _ => {}
                }
            }
            items.push(inbox);
            items.push(local("Usuń powiadomienie…", Step::Delete(n.id)));
            n.title
        }
        View::Voters(id, answer, page) => {
            for user in page.voters {
                items.push((user.display_name, Pick::Info));
            }
            if items.is_empty() {
                items.push(("Brak głosów".into(), Pick::Info));
            }
            if let Some(cursor) = page.next_cursor {
                items.push(request(
                    "Następne osoby",
                    Request::Voters(id, answer, Some(cursor)),
                ))
            }
            "Głosujący".into()
        }
        View::AccountQueue(rows) => {
            if rows.is_empty() {
                items.push(("Brak zaplanowanych wiadomości".into(), Pick::Info));
            }
            for row in rows {
                let target = place(&row, social);
                let failed = if row.state == "failed" {
                    "Błąd · "
                } else {
                    ""
                };
                items.push(local(
                    format!(
                        "{failed}{} · {} · {}",
                        stamp(&row.send_at),
                        target,
                        row.content.as_deref().unwrap_or("Załącznik")
                    ),
                    Step::Manage(Box::new(row), target),
                ));
            }
            items.push(request("Odśwież", Request::AccountQueue));
            format!("Zaplanowane na koncie · {}", clock::name())
        }
        View::Schedule(rows) => {
            items.push(local("+ Zaplanuj wiadomość", Step::Message(None)));
            items.push(request(
                "Wszystkie serwery i rozmowy",
                Request::AccountQueue,
            ));
            for row in rows {
                let status = if row.state == "failed" {
                    "Błąd · "
                } else {
                    ""
                };
                items.push(local(
                    format!(
                        "{status}{} · {}",
                        stamp(&row.send_at),
                        row.content.as_deref().unwrap_or("Załącznik")
                    ),
                    Step::Message(Some(row)),
                ));
            }
            items.push(request("Odśwież", Request::Schedule));
            format!("Na tym kanale · {}", clock::name())
        }
        View::Events(rows) => {
            items.push(request(
                "+ Utwórz wydarzenie",
                Request::Calendar(Calendar::Edit(None)),
            ));
            for e in rows {
                items.push(request(
                    format!("{} · {}", stamp(&e.starts_at), e.name),
                    Request::Calendar(Calendar::Get(e.id)),
                ))
            }
            items.push(request("Odśwież", Request::Events));
            format!("Wydarzenia · {}", clock::name())
        }
        View::Editor(editor) => return events::editor(t, *editor),
        View::People(page) => return events::people(t, page),
        View::Meeting(e) => {
            let mine = e.mine.as_deref().unwrap_or("none");
            let state = match mine {
                "signed" => "Zapisano",
                "waiting" => "Lista oczekujących",
                _ => "Bez zapisu",
            };
            items.extend(copy(
                &format!(
                    "{} {}\n{}\n{}\n{}\n{state} · {} osób · {} czeka",
                    stamp(&e.starts_at),
                    clock::name(),
                    e.ends_at
                        .as_deref()
                        .map(|s| format!("Do {} {}", stamp(s), clock::name()))
                        .unwrap_or_default(),
                    e.place.text.as_deref().unwrap_or("Kanał głosowy"),
                    e.description.as_deref().unwrap_or(""),
                    e.signed_up,
                    e.waiting
                ),
                width,
            ));
            events::details(&mut items, &e, width);
            if !matches!(e.state.as_str(), "ended" | "cancelled") {
                items.push(request(
                    if mine == "none" {
                        "Zapisz się"
                    } else {
                        "Wypisz się"
                    },
                    Request::Attend(e.id, e.occurrence_id, mine == "none"),
                ));
            }
            items.push(events);
            e.name
        }
        View::Changed(label, req) => {
            items.push(request("Odśwież listę", req));
            label.into()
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
            let mut rows = vec![request("Anuluj", Request::Inbox(None))];
            admin::bots::info(&mut rows, &format!("Dołączyć do serwera „{name}”?"), width);
            rows.push(run(
                "Dołącz",
                Op::Servers(stellarr_client::chat_ops::servers::Request::Invite(code)),
            ));
            t.show("Zaproszenie", "", rows);
            return None;
        }
        Step::Delete(id) => {
            t.show(
                "Usunąć powiadomienie?",
                "",
                vec![
                    request("Anuluj", Request::Read(id.clone())),
                    request("Usuń", Request::DeleteNotice(id)),
                ],
            );
            return None;
        }
        Step::Files(index) => {
            fields.extend([("Opis", t.edit.body.clone()), ("Termin", clock::after(60))]);
            for path in &t.files {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                admin::bots::info(&mut actions, &name, width);
            }
            actions.push(local(
                "Zaplanuj z plikami",
                Step::Upload(index, t.files.clone()),
            ));
            "Załączniki · RRRR-MM-DD GG:MM"
        }
        Step::Upload(_, files) => {
            let mut fields = t.form.fields.iter().map(|f| f.body.trim().to_owned());
            return Some(Op::Agenda(Request::Upload(
                files,
                fields.next()?,
                clock::to_utc(&fields.next()?)
                    .map_err(|e| t.error = e.into())
                    .ok()?,
            )));
        }
        Step::Manage(row, target) => {
            let version = row.version();
            let at = stamp(&row.send_at);
            let content = row.content.unwrap_or_default();
            if row.state == "pending" {
                fields.extend([("Wiadomość", content), ("Termin", at)]);
                actions.push(local("Zapisz termin", Step::EditAccount(version.clone())));
            } else {
                admin::bots::info(&mut actions, &format!("Błąd wysyłki · {at}"), width);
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
                ("Wyślij zapisaną wersję teraz", Change::Deliver),
                ("Usuń z kolejki", Change::Cancel),
            ] {
                actions.push(local(
                    title,
                    Step::Confirm(
                        format!("{title} · {target}"),
                        Request::Manage(version.clone(), action),
                    ),
                ));
            }
            actions.push(request("Powrót", Request::AccountQueue));
            "Zaplanowane na koncie"
        }
        Step::EditAccount(version) => {
            let mut fields = t.form.fields.iter().map(|f| f.body.trim().to_owned());
            return Some(Op::Agenda(Request::Manage(
                version,
                Change::Edit(
                    fields.next()?,
                    clock::to_utc(&fields.next()?)
                        .map_err(|e| t.error = e.into())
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
            fields.extend([("Wiadomość", content), ("Termin", at)]);
            actions.push(local(
                "Zapisz termin",
                Step::Submit(row.as_ref().map(|m| m.id.clone())),
            ));
            if let Some(m) = row {
                if let Some(failure) = m.failure {
                    admin::bots::info(
                        &mut actions,
                        &format!("Błąd wysyłki · {}", failure.code),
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
                        "Wyślij zapisaną wersję teraz",
                        Request::SendNow(m.id.clone()),
                    ),
                    ("Usuń z kolejki", Request::Cancel(m.id)),
                ] {
                    actions.push(local(title, Step::Confirm(title.into(), action)));
                }
            }
            actions.push(request("Powrót", Request::Schedule));
            "Zaplanuj · RRRR-MM-DD GG:MM"
        }
        Step::Calendar(step) => return events::choose(t, *step, width),
        Step::Confirm(label, req) => {
            t.show(
                format!("{label}?"),
                "",
                vec![
                    request(
                        "Anuluj",
                        if matches!(req, Request::Manage(..)) {
                            Request::AccountQueue
                        } else {
                            Request::Schedule
                        },
                    ),
                    request("Potwierdź", req),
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
                    .map_err(|e| t.error = e.into())
                    .ok()?,
            )));
        }
    };
    let mut choices = fields
        .iter()
        .enumerate()
        .map(|(i, (key, _))| {
            (
                if *key == "Termin" {
                    format!("Termin · {}", clock::name())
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
