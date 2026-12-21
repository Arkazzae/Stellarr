mod event_sheet;
mod events;
mod picker;
mod sheet;
use super::*;
use picker::Picker;
pub(super) use sheet::Sheet;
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
/// Invitations, mentions and event notices are worded here, so they follow
/// the reader's language; every other notice arrives already written.
pub(super) fn worded(n: &stellarr_client::chat_ops::agenda::Notification) -> (String, String) {
    let source = n.source.as_ref();
    let module = source.map_or("", |s| s.module_name.as_str());
    if let Some(t) = n.target.as_deref().filter(|t| t.kind == "server-invite") {
        let server = t.server_name.as_deref().unwrap_or_default();
        let inviter = t.invited_by_name.as_deref().unwrap_or_default();
        return (
            tr_fmt!(
                "Zaproszenie na serwer {server}",
                "Invitation to {server}",
                "Einladung auf den Server {server}"
            ),
            tr_fmt!(
                "{inviter} zaprasza Cię na serwer {server}.",
                "{inviter} invited you to join {server}.",
                "{inviter} hat Sie auf den Server {server} eingeladen."
            ),
        );
    }
    match source.map(|s| (s.package_id.as_str(), s.module_id.as_str())) {
        Some(("stellarr.mention", _)) => (
            tr_fmt!(
                "{module} oznacza Cię w wiadomości",
                "{module} mentioned you in a message",
                "{module} hat Sie in einer Nachricht erwähnt"
            ),
            n.body.clone(),
        ),
        Some(("stellarr.events", "reminder")) => (
            tr_fmt!(
                "Za 15 minut: {module}",
                "In 15 minutes: {module}",
                "In 15 Minuten: {module}"
            ),
            web!("notifications.event.reminderBody").into(),
        ),
        Some(("stellarr.events", "seat")) => (
            tr_fmt!(
                "Masz miejsce: {module}",
                "You have a seat: {module}",
                "Du hast einen Platz: {module}"
            ),
            web!("notifications.event.seatBody").into(),
        ),
        Some(("stellarr.events", "cancelled")) => (
            tr_fmt!(
                "Odwołane: {module}",
                "Cancelled: {module}",
                "Abgesagt: {module}"
            ),
            web!("notifications.event.cancelledBody").into(),
        ),
        Some(("stellarr.events", "changed")) => (
            tr_fmt!(
                "Zmiana: {module}",
                "Changed: {module}",
                "Geändert: {module}"
            ),
            web!("notifications.event.changedBody").into(),
        ),
        _ => (n.title.clone(), n.body.clone()),
    }
}
/// The inbox's count as the web caps it: "Nieprzeczytane: 99+".
pub(super) fn unread_label(count: u64) -> String {
    if count == 0 {
        return web!("notifications.allRead").into();
    }
    let n = if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    };
    tr_fmt!("Nieprzeczytane: {n}", "Unread: {n}", "Ungelesen: {n}")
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
                items.push(request(web!("notifications.markAllRead"), Request::ReadAll));
            }
            if page.items.is_empty() {
                items.push((web!("notifications.emptyTitle").into(), Pick::Info));
                items.extend(copy(web!("notifications.emptyBody"), width));
            }
            for n in page.items {
                let title = worded(&n).0;
                items.push(request(
                    format!("{}{title}", if n.read_at.is_none() { "●  " } else { "" }),
                    Request::Read(n.id),
                ));
            }
            if let Some(next) = page.next_before_sequence {
                items.push(request(
                    web!("notifications.loadOlder"),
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
            format!(
                "{} · {}",
                web!("notifications.title"),
                unread_label(page.unread_count)
            )
        }
        View::Notification(n) => {
            let (title, body) = worded(&n);
            items.extend(copy(&body, width));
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
            title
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
/// Opens the schedule sheet: a message, the month grid and the time.
fn compose(
    t: &mut Tools,
    title: impl Into<String>,
    notes: Vec<String>,
    text: Option<String>,
    picker: Option<Picker>,
    choices: Vec<Choice>,
) {
    let primary = picker.is_some();
    t.show(title, "", choices);
    t.agenda = Some(Box::new(Sheet::new(notes, text, picker, primary)));
}
fn schedule_picker(initial: Option<&str>) -> Picker {
    Picker::schedule(clock::zone(), None, initial.and_then(clock::parse))
}
/// The sheet's text and its UTC minute, or why it cannot be scheduled yet.
fn composed(t: &mut Tools, files: bool) -> Option<(String, String)> {
    let sheet = t.agenda.as_deref()?;
    let text = sheet
        .text
        .as_ref()
        .map_or(String::new(), |d| d.body.trim().to_owned());
    let when = sheet.picker.as_ref()?.checked();
    match when {
        Ok(_) if text.is_empty() && !files => {
            t.error = web!("composer.schedule.refused.content").into();
            None
        }
        Ok(at) => Some((text, clock::utc_minute(at))),
        Err(problem) => {
            t.error = problem.into();
            None
        }
    }
}
fn attachments(row: &Scheduled) -> Vec<String> {
    row.attachments
        .iter()
        .map(|f| format!("{} · {} B", f.name, f.size))
        .collect()
}
pub(super) fn choose(t: &mut Tools, step: Step, width: u32) -> Option<Op> {
    match step {
        Step::Channel(_) => None,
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
            None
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
            None
        }
        Step::Files(index) => {
            let notes = t
                .files
                .iter()
                .map(|path| {
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into()
                })
                .collect();
            let caption = t.edit.body.clone();
            let upload = local(
                web!("composer.schedule.confirm"),
                Step::Upload(index, t.files.clone()),
            );
            compose(
                t,
                tr!(
                    "Zaplanuj z plikami",
                    "Schedule with files",
                    "Mit Dateien planen"
                ),
                notes,
                Some(caption),
                Some(schedule_picker(None)),
                vec![upload],
            );
            None
        }
        Step::Upload(_, files) => {
            let (text, at) = composed(t, true)?;
            Some(Op::Agenda(Request::Upload(files, text, at)))
        }
        Step::Manage(row, target) => {
            let version = row.version();
            let pending = row.state == "pending";
            let mut notes = vec![target.clone()];
            if !pending {
                notes.push(tr_fmt!(
                    "Błąd wysyłki · {}",
                    "Send failed · {}",
                    "Versandfehler · {}",
                    stamp(&row.send_at)
                ));
                notes.extend(row.content.clone());
            }
            notes.extend(row.failure.as_ref().map(|f| f.code.clone()));
            notes.extend(attachments(&row));
            let mut actions = vec![];
            if pending {
                actions.push(local(
                    web!("common.save"),
                    Step::EditAccount(version.clone()),
                ));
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
            compose(
                t,
                tr!(
                    "Zaplanowane na koncie",
                    "Scheduled on account",
                    "Im Konto geplant"
                ),
                notes,
                pending.then(|| row.content.clone().unwrap_or_default()),
                pending.then(|| schedule_picker(Some(&row.send_at))),
                actions,
            );
            None
        }
        Step::EditAccount(version) => {
            let (text, at) = composed(t, false)?;
            Some(Op::Agenda(Request::Manage(version, Change::Edit(text, at))))
        }
        Step::Message(row) => {
            let content = row
                .as_ref()
                .and_then(|m| m.content.clone())
                .unwrap_or_default();
            let mut notes = vec![];
            let mut actions = vec![local(
                if row.is_some() {
                    web!("common.save")
                } else {
                    web!("composer.schedule.confirm")
                },
                Step::Submit(row.as_ref().map(|m| m.id.clone())),
            )];
            let initial = row.as_ref().map(|m| m.send_at.clone());
            if let Some(m) = row {
                if let Some(failure) = &m.failure {
                    notes.push(tr_fmt!(
                        "Błąd wysyłki · {}",
                        "Send failed · {}",
                        "Versandfehler · {}",
                        failure.code
                    ));
                }
                notes.extend(attachments(&m));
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
                actions.push(request(tr!("Powrót", "Back", "Zurück"), Request::Schedule));
            }
            compose(
                t,
                if initial.is_some() {
                    web!("scheduled.reschedule")
                } else {
                    tr!("Zaplanuj wiadomość", "Schedule message", "Nachricht planen")
                },
                notes,
                Some(content),
                Some(schedule_picker(initial.as_deref())),
                actions,
            );
            None
        }
        Step::Calendar(step) => events::choose(t, *step, width),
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
            None
        }
        Step::Submit(id) => {
            let (text, at) = composed(t, false)?;
            Some(Op::Agenda(Request::Save(id, text, at)))
        }
    }
}
#[test]
fn scheduled_editor_submits_and_refreshes() {
    let mut scene = ChatScene::new(420, 640, 8);
    let t = &mut scene.tools;
    assert!(choose(t, Step::Message(None), 420).is_none());
    let sheet = t.agenda.as_deref_mut().unwrap();
    sheet.text.as_mut().unwrap().insert("Lunch");
    let at = clock::utc_minute(sheet.picker.as_ref().unwrap().checked().unwrap());
    scene.choose(0);
    assert!(
        matches!(scene.take_action(), Some(Action::Chat(_,Op::Agenda(Request::Save(None,body,time)))) if body=="Lunch" && time==at)
    );
    scene.chat_result(
        scene.active,
        ResultView::Agenda(View::Changed("OK", Request::Schedule)),
    );
    assert!(scene.tools.agenda.is_none());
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
    let sheet = scene.tools.agenda.as_deref().unwrap();
    assert_eq!(sheet.text.as_ref().unwrap().body, "Lunch");
    let submit = 0;
    scene.active = 1;
    scene.choose(submit);
    assert!(scene.take_action().is_none());
    scene.active = 0;
    scene.choose(submit);
    assert!(
        matches!(scene.take_action(),Some(Action::Chat(0,Op::Agenda(Request::Upload(paths,text,_)))) if paths==[PathBuf::from("test.png")] && text=="Lunch")
    );
    assert!(scene.tools.transferring);
    scene.draw(&mut Surface::new(320, 580));
}

#[test]
fn notices_are_worded_in_the_reader_language_and_capped() {
    use crate::language::{Locale, sign_in};
    use stellarr_client::chat_ops::agenda::{Notification, Source, Target};
    let source = |package: &str, module: &str, name: &str| Source {
        package_id: package.into(),
        package_name: String::new(),
        module_id: module.into(),
        module_name: name.into(),
    };
    let target = |kind: &str| Target {
        kind: kind.into(),
        channel_id: None,
        event_id: None,
        server_name: Some("Gwiazdy".into()),
        invite_code: Some("abc".into()),
        invited_by_name: Some("Ola".into()),
        server_id: None,
    };
    let notice =
        |title: &str, body: &str, source: Option<Source>, target: Option<Target>| Notification {
            id: "n".into(),
            title: title.into(),
            body: body.into(),
            read_at: None,
            created_at: None,
            source,
            target: target.map(Box::new),
            channel_index: None,
        };
    let mention = notice(
        "Ola mentioned you",
        "Hi @me",
        Some(source("stellarr.mention", "message", "Ola")),
        Some(target("channel")),
    );
    let seat = notice(
        "Seat",
        "",
        Some(source("stellarr.events", "seat", "Raid")),
        None,
    );
    let invite = notice("Invite", "", None, Some(target("server-invite")));
    let plain = notice("Build done", "Green", None, None);
    sign_in(Locale::En);
    assert_eq!(
        worded(&mention),
        ("Ola mentioned you in a message".into(), "Hi @me".into())
    );
    assert_eq!(worded(&seat).0, "You have a seat: Raid");
    assert_eq!(worded(&invite).1, "Ola invited you to join Gwiazdy.");
    assert_eq!(unread_label(120), "Unread: 99+");
    sign_in(Locale::Pl);
    assert_eq!(worded(&seat).1, web!("notifications.event.seatBody"));
    assert_eq!(worded(&plain), ("Build done".into(), "Green".into()));
    assert_eq!(unread_label(0), "Wszystko przeczytane");
    assert_eq!(unread_label(7), "Nieprzeczytane: 7");
}
