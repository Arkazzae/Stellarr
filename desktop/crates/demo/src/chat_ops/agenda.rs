mod event_card;
mod event_sheet;
mod events;
mod inbox;
pub(crate) mod picker;
mod queue;
pub(crate) mod send_menu;
mod sheet;
mod waiting;
pub(crate) mod when;
use super::*;
use crate::composer::chips::Place;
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
    Channel(usize),
    Delete(String),
    Invite(String, String),
    /// A new scheduled message: its words, a day and a time.
    Message,
    Submit,
    /// A field's chips: the channel's or a thread's, the chips, and the
    /// ids the server gave their files.
    Attached(Place, Vec<u64>, Vec<String>),
}
fn local(label: impl Into<String>, step: Step) -> Choice {
    (label.into(), Pick::Agenda(Box::new(step)))
}
fn request(label: impl Into<String>, req: Request) -> Choice {
    run(label, Op::Agenda(req))
}
/// The channel menu's agenda entries. As on the web, scheduled messages are
/// reached from the bar over the field and from the inbox's tab, which also
/// lists the ones that did not go out.
pub(super) fn menu() -> [Choice; 2] {
    [
        request(web!("channel.notifications"), Request::Inbox(None)),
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
        // The author's list goes to the scene's store; no dialog reads it.
        View::AccountQueue(_) => return,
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
fn with_files() -> &'static str {
    tr!(
        "Zaplanuj z plikami",
        "Schedule with files",
        "Mit Dateien planen"
    )
}
impl ChatScene {
    /// Whether "schedule a message" takes the open field's chips: the
    /// channel's from its menu, or the thread's from the thread's.
    pub(super) fn schedule_takes_chips(&self) -> bool {
        match self.chip_place() {
            Some(place) if place.thread.is_some() => {
                self.tools.in_thread() && self.chips.any(&place)
            }
            Some(_) => !self.tools.in_thread() && self.chips_go(),
            None => false,
        }
    }
    /// Opens the schedule sheet for the open field's chips, with the
    /// field's words as their caption, once every file is on the server:
    /// the web schedules the composer's files with its text.
    pub(super) fn schedule_chips(&mut self) {
        let Some(place) = self.chip_place() else {
            return;
        };
        let Some(ready) = self.chips.ready(&place) else {
            self.tools = Tools::default();
            self.field_notice(&place, web!("composer.waitForAttachments"));
            return;
        };
        let notes = self
            .chips
            .list(&place)
            .iter()
            .map(|c| c.name.clone())
            .collect();
        let (chips, ids) = ready.into_iter().unzip();
        let caption = if place.thread.is_some() {
            self.thread_caption().to_owned()
        } else {
            self.room().draft.body.clone()
        };
        compose(
            &mut self.tools,
            with_files(),
            notes,
            Some(caption),
            Some(schedule_picker()),
            vec![local(
                web!("composer.schedule.confirm"),
                Step::Attached(place, chips, ids),
            )],
        );
    }
    /// The answer to a scheduled message with the chips: once it is saved,
    /// its files and its words leave the channel's composer; refused, both
    /// wait for another try.
    pub(super) fn chips_scheduled(&mut self, result: &ResultView) {
        let saved = match result {
            ResultView::Agenda(View::Changed(..)) => true,
            ResultView::Error(_) => false,
            _ => return,
        };
        if let Some((place, words)) = self.chips.scheduled(saved) {
            match place.thread {
                Some(root) => self.thread_sent((place.room, root), &words),
                None => {
                    let r = &mut self.rooms[place.room];
                    r.draft.consume(&words);
                    // The time and the reply go with the message they were for.
                    r.send_at = None;
                    if matches!(r.mode, Some(Mode::Reply(..))) {
                        r.cancel();
                    }
                }
            }
            self.chips_moved();
        }
    }
    /// The same answer with no sheet waiting for it, as for a draft sent
    /// with its time: the bar over the field shows a saved message, as on
    /// the web, and the notice says why one was refused.
    pub(super) fn chips_scheduled_away(&mut self, result: &ResultView) {
        let refused = match result {
            ResultView::Agenda(View::Changed(..)) => None,
            ResultView::Error(e) => Some(*e),
            _ => return,
        };
        let place = self.chips.scheduling_place().cloned();
        self.chips_scheduled(result);
        let said = refused.map_or("", language::worker_message);
        match place {
            Some(place) => self.field_notice(&place, said),
            None => self.notice(said),
        }
    }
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
        Step::Attached(_, _, ids) => {
            let (text, at) = composed(t, true)?;
            Some(Op::Agenda(Request::Attached(ids, text, at)))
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
        Step::Submit => {
            let (text, at) = composed(t, false)?;
            Some(Op::Agenda(Request::Save(text, at)))
        }
    }
}
#[test]
fn scheduled_editor_submits_and_closes() {
    let mut scene = ChatScene::new(420, 640, 8);
    let t = &mut scene.tools;
    assert!(choose(t, Step::Message, 420).is_none());
    let sheet = t.agenda.as_deref_mut().unwrap();
    sheet.text.as_mut().unwrap().insert("Lunch");
    let at = clock::utc_minute(sheet.picker.as_ref().unwrap().checked().unwrap());
    scene.choose(0);
    assert!(
        matches!(scene.take_action(), Some(Action::Chat(_,Op::Agenda(Request::Save(body,time)))) if body=="Lunch" && time==at)
    );
    scene.chat_result(
        scene.active,
        ResultView::Agenda(View::Changed("OK", Request::AccountQueue)),
    );
    // As on the web, the sheet goes and no list opens; the hub's row
    // brings the message to the bar over the field, with nothing read.
    assert!(!scene.tools.is_open());
    assert!(scene.queue().is_none());
    assert!(scene.take_action().is_none());
    assert!(!scene.scheduled_stale);
}

#[test]
fn scheduled_chips_keep_caption_and_channel() {
    use crate::composer::chips::uploaded;
    use stellarr_client::chat_ops::ResultView;
    let mut scene = ChatScene::connected(
        320,
        580,
        "S".into(),
        "Me".into(),
        vec!["general".into(), "other".into()],
    );
    scene.event(Event::Drop("test.png".into()), 0);
    scene.event(Event::Text("Lunch".into()), 0);
    let Some((0, Op::Attach(chip, _))) = scene.take_uploads().pop() else {
        panic!()
    };
    // The sheet waits for the file to be on the server.
    scene.schedule_chips();
    assert!(!scene.tools.is_open());
    scene.chat_result(0, uploaded(chip, "f1"));
    scene.schedule_chips();
    let sheet = scene.tools.agenda.as_deref().unwrap();
    assert_eq!(sheet.text.as_ref().unwrap().body, "Lunch");
    let submit = 0;
    scene.active = 1;
    scene.choose(submit);
    assert!(scene.take_action().is_none());
    scene.active = 0;
    scene.choose(submit);
    assert!(
        matches!(scene.take_action(),Some(Action::Chat(0,Op::Agenda(Request::Attached(ids,text,_)))) if ids==["f1"] && text=="Lunch")
    );
    scene.draw(&mut Surface::new(320, 580));
    // A refusal keeps both; a saved one takes them.
    scene.chat_result(0, ResultView::Error("offline"));
    assert!(scene.chips.any(0));
    assert_eq!(scene.room().draft.body, "Lunch");
    scene.choose(submit);
    assert!(scene.take_action().is_some());
    scene.chat_result(
        0,
        ResultView::Agenda(View::Changed("Zaplanowano", Request::AccountQueue)),
    );
    assert!(!scene.chips.any(0));
    assert!(scene.room().draft.body.is_empty());
}

#[test]
fn a_late_schedule_answer_still_settles_the_chips() {
    use crate::composer::chips::uploaded;
    use stellarr_client::chat_ops::ResultView;
    let mut scene = ChatScene::connected(
        320,
        580,
        "S".into(),
        "Me".into(),
        vec!["general".into(), "other".into()],
    );
    let schedule = |scene: &mut ChatScene, name: &str, file: &str| {
        scene.event(Event::Drop(name.into()), 0);
        let Some((0, Op::Attach(chip, _))) = scene.take_uploads().pop() else {
            panic!()
        };
        scene.chat_result(0, uploaded(chip, file));
        scene.schedule_chips();
        scene.choose(0);
        assert!(scene.take_action().is_some());
        // The sheet closes and another channel opens before the answer.
        scene.tools = Tools::default();
        scene.active = 1;
    };
    scene.focus.focused = Some(Control::Input);
    scene.event(Event::Text("Lunch".into()), 0);
    schedule(&mut scene, "a.png", "f1");
    scene.chat_result(0, ResultView::Error("offline"));
    assert!(scene.chips.any(0));
    assert!(!scene.chips.scheduling());
    assert_eq!(scene.rooms[0].draft.body, "Lunch");
    assert_eq!(
        scene.live.as_ref().unwrap().notice,
        language::worker_message("offline")
    );
    scene.active = 0;
    scene.chips.remove(0, 0);
    schedule(&mut scene, "b.png", "f2");
    scene.chat_result(
        0,
        ResultView::Agenda(View::Changed("Zaplanowano", Request::AccountQueue)),
    );
    assert!(!scene.chips.any(0));
    assert!(scene.rooms[0].draft.body.is_empty());
    assert_eq!(scene.live.as_ref().unwrap().notice, "");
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
