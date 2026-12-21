mod event_card;
mod event_sheet;
mod events;
mod inbox;
pub(crate) mod picker;
mod queue;
mod sheet;
mod waiting;
use super::*;
use picker::Picker;
pub(super) use sheet::Sheet;
use stellarr_client::chat_ops::agenda::events::Action as Calendar;
use stellarr_client::chat_ops::agenda::{Request, View, clock};

#[derive(Clone)]
pub(super) enum Step {
    Calendar(Box<events::Step>),
    /// The list of coming events, which shows itself while it loads, beside
    /// the row it opens from when one is given.
    Events(Option<(i32, i32)>),
    /// The channel's scheduled messages, which show themselves while they load.
    Scheduled,
    Channel(usize),
    Delete(String),
    Invite(String, String),
    /// A new scheduled message: its words, a day and a time.
    Message,
    Submit,
    Files(usize),
    Upload(usize, Vec<PathBuf>),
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
        local(
            tr!(
                "Zaplanowane wiadomości",
                "Scheduled messages",
                "Geplante Nachrichten"
            ),
            Step::Scheduled,
        ),
        local(web!("event.list"), Step::Events(None)),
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
fn copy(text: &str, width: u32) -> Vec<Choice> {
    wrap(text, 15, width.saturating_sub(80).clamp(100, 480))
        .filter(|line| !line.is_empty())
        .map(|line| (line.into(), Pick::Copy(line.into())))
        .collect()
}
pub(super) fn show(t: &mut Tools, view: View, width: u32) {
    let inbox = request(
        tr!(
            "Wróć do powiadomień",
            "Back to notifications",
            "Zurück zu Mitteilungen"
        ),
        Request::Inbox(None),
    );
    let mut items = vec![];
    let title = match view {
        View::Inbox(page) => {
            inbox::show_inbox(t, page);
            return;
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
            queue::show_rows(t, queue::Source::Account, rows);
            return;
        }
        View::Schedule(rows) => {
            queue::show_rows(t, queue::Source::Channel, rows);
            return;
        }
        View::Events(rows) => {
            event_card::show_list(t, rows);
            return;
        }
        View::Editor(editor) => return events::editor(t, *editor),
        // Only the card asks who signed up; its own replies never reach here.
        View::People(_) => return,
        View::Meeting(e) => {
            event_card::show_event(t, *e);
            return;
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
fn schedule_picker() -> Picker {
    Picker::schedule(clock::zone(), None, None)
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
                Some(schedule_picker()),
                vec![upload],
            );
            None
        }
        Step::Upload(_, files) => {
            let (text, at) = composed(t, true)?;
            Some(Op::Agenda(Request::Upload(files, text, at)))
        }
        Step::Message => {
            compose(
                t,
                tr!("Zaplanuj wiadomość", "Schedule message", "Nachricht planen"),
                vec![],
                Some(String::new()),
                Some(schedule_picker()),
                vec![local(web!("composer.schedule.confirm"), Step::Submit)],
            );
            None
        }
        Step::Calendar(step) => events::choose(t, *step),
        Step::Events(anchor) => {
            event_card::loading_list(t, anchor);
            Some(Op::Agenda(Request::Events))
        }
        Step::Scheduled => {
            queue::loading(t, queue::Source::Channel);
            Some(Op::Agenda(Request::Schedule))
        }
        Step::Submit => {
            let (text, at) = composed(t, false)?;
            Some(Op::Agenda(Request::Save(None, text, at)))
        }
    }
}
#[test]
fn scheduled_editor_submits_and_refreshes() {
    let mut scene = ChatScene::new(420, 640, 8);
    let t = &mut scene.tools;
    assert!(choose(t, Step::Message, 420).is_none());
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
    // As on the web, the sheet goes and no list opens; the author's list is
    // read again for the bar over the field.
    assert!(!scene.tools.is_open());
    assert!(scene.queue().is_none());
    assert!(scene.take_action().is_none());
    assert!(scene.pending_changes.account_queue);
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
        server_index: None,
    };
    let notice =
        |title: &str, body: &str, source: Option<Source>, target: Option<Target>| Notification {
            id: "n".into(),
            sequence: 0,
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
    sign_in(Locale::Pl);
    assert_eq!(worded(&seat).1, web!("notifications.event.seatBody"));
    assert_eq!(worded(&plain), ("Build done".into(), "Green".into()));
}
