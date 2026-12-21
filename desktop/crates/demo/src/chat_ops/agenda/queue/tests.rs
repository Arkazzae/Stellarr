use super::*;
use crate::language::{Locale, sign_in};
use stellarr_client::chat_ops::{
    ResultView,
    agenda::{Destination, Failure, Inbox as Page},
};
use stellarr_client::live::{Changes, Page as Read, Target};

const NOW: &str = "2026-11-26T12:00:00Z";
const TODAY: &str = "2026-11-26T18:00:00Z";
const TOMORROW: &str = "2026-11-27T08:00:00Z";
const MONDAY: &str = "2026-11-30T08:00:00Z";

fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}
fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").unwrap()
}
fn row(id: &str, send_at: &str) -> Scheduled {
    Scheduled {
        reply_to_message_id: None,
        attachments: vec![],
        failure: None,
        id: id.into(),
        content: Some(format!("Words {id}")),
        send_at: send_at.into(),
        state: "pending".into(),
        target: Destination {
            kind: "channel".into(),
            channel_name: Some("general".into()),
            server_name: Some("Gwiazdy".into()),
            conversation_id: None,
            channel_id: Some("c1".into()),
            server_id: Some("s1".into()),
            elsewhere: false,
            channel_index: Some(0),
        },
    }
}
fn failed(id: &str, send_at: &str, code: &str) -> Scheduled {
    Scheduled {
        state: "failed".into(),
        failure: Some(Failure { code: code.into() }),
        ..row(id, send_at)
    }
}
fn sized(w: u32, h: u32) -> ChatScene {
    let mut c = ChatScene::connected(w, h, "S".into(), "Me".into(), vec!["general".into()]);
    c.shell.me_id = "me".into();
    c
}
fn still(q: &mut Queue) {
    q.now = Some(at(NOW));
    q.zone = Some(warsaw());
}
fn opened(c: &mut ChatScene, rows: Vec<Scheduled>) {
    c.open_scheduled();
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(_, Op::Agenda(Request::Schedule)))
    ));
    still(c.queue_mut().unwrap());
    c.chat_result(0, ResultView::Agenda(View::Schedule(rows)));
}
fn press(c: &mut ChatScene, spot: Spot) {
    if let Some(i) = spot.row() {
        // A waiting row shows its buttons while it is pointed at.
        let l = c.queue_layout().unwrap();
        let f = l.rows.iter().find(|r| r.index == i).unwrap().frame;
        c.event(Event::Move(f.x + 30, f.y + 10), 0);
    }
    let l = c.queue_layout().unwrap();
    let r = l
        .rect(spot)
        .unwrap_or_else(|| panic!("{spot:?} is not shown"));
    for e in [Event::Move(r.x + 3, r.y + 3), Event::Down, Event::Up] {
        c.event(e, 0);
    }
}
fn managed(
    c: &mut ChatScene,
) -> (
    Box<stellarr_client::chat_ops::agenda::account::Version>,
    Change,
) {
    match c.take_action() {
        Some(Action::Chat(_, Op::Agenda(Request::Manage(v, change)))) => (v, change),
        other => panic!("{other:?}"),
    }
}
fn changed(c: &mut ChatScene) {
    c.chat_result(
        0,
        ResultView::Agenda(View::Changed("Zapisano wiadomość", Request::AccountQueue)),
    );
}

#[test]
fn it_says_what_the_web_list_says() {
    sign_in(Locale::Pl);
    let (now, z) = (at(NOW), warsaw());
    let day = |s: &str| clock::wall(at(s), &z).date;
    assert_eq!(
        day_heading(day(TODAY), now, &z),
        "Dziś, czwartek 26 listopada"
    );
    assert_eq!(
        day_heading(day(TOMORROW), now, &z),
        "Jutro, piątek 27 listopada"
    );
    assert_eq!(
        day_heading(day(MONDAY), now, &z),
        "Poniedziałek, 30 listopada"
    );
    let mut q = Queue::new(Source::Account, false);
    still(&mut q);
    assert_eq!(q.summary(), "Nic nie czeka");
    let mut gone = failed("f", "2026-11-24T07:00:00Z", "no_access");
    gone.content = Some("  ".into());
    q.take(vec![
        row("b", TOMORROW),
        gone,
        row("a", TODAY),
        row("c", "2026-11-27T16:30:00Z"),
    ]);
    let ids: Vec<&str> = q.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c", "f"], "soonest first, failed last");
    assert_eq!(q.summary(), "3 wiadomości czekają, 1 nie wyszła");
    let headings: Vec<String> = q.groups().into_iter().map(|g| g.0).collect();
    assert_eq!(
        headings,
        [
            "Dziś, czwartek 26 listopada",
            "Jutro, piątek 27 listopada",
            "Nie wyszły"
        ]
    );
    assert_eq!(time_label(&q.rows[0], &z), "19:00");
    assert_eq!(time_label(&q.rows[3], &z), "wt 8:00");
    assert_eq!(words(&q.rows[3]), "(tylko załączniki)");
    let social = State::default();
    assert_eq!(
        meta(&q.rows[3], &social),
        "# general · nie masz już dostępu do tego kanału"
    );
    assert_eq!(q.actions(3), [Spot::Copy(3), Spot::Delete(3)]);
    assert_eq!(
        q.actions(0),
        [Spot::Send(0), Spot::Edit(0), Spot::Move(0), Spot::Delete(0)]
    );
    let mut away = row("x", TODAY);
    away.target.elsewhere = true;
    assert_eq!(goes_to(&away, &social), "# general · Gwiazdy");
    away.target.channel_name = None;
    assert_eq!(goes_to(&away, &social), "usunięty kanał");
    away.target.kind = "conversation".into();
    assert_eq!(goes_to(&away, &social), "wiadomość prywatna");
    sign_in(Locale::En);
    assert_eq!(q.summary(), "3 messages waiting, 1 did not go out");
    assert_eq!(
        day_heading(day(TOMORROW), now, &z),
        "Tomorrow, Friday 27 November"
    );
    sign_in(Locale::De);
    assert_eq!(
        day_heading(day(TOMORROW), now, &z),
        "Morgen, Freitag, 27. November"
    );
    assert_eq!(q.summary(), "3 Nachrichten warten, 1 wurde nicht gesendet");
    sign_in(Locale::Pl);
}
#[test]
fn the_channel_list_sends_a_row_and_reads_itself_again() {
    let mut c = sized(1280, 800);
    opened(&mut c, vec![row("b", TOMORROW), row("a", TODAY)]);
    assert_eq!(c.tools.watch, Some(Target::Queue));
    let l = c.queue_layout().unwrap();
    assert!(
        l.rect(Spot::Send(0)).is_none() && l.rows[0].dots.is_some(),
        "three dots until the row is pointed at"
    );
    let version = c.queue().unwrap().rows[0].version();
    press(&mut c, Spot::Send(0));
    assert_eq!(managed(&mut c), (version, Change::Deliver));
    c.draw(&mut Surface::new(1280, 800));
    changed(&mut c);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(_, Op::Agenda(Request::Schedule)))
    ));
    c.chat_result(
        0,
        ResultView::Agenda(View::Schedule(vec![row("b", TOMORROW)])),
    );
    let q = c.queue().unwrap();
    assert_eq!(q.rows.len(), 1);
    assert!(q.working.is_none());
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.tools.is_open());
}
#[test]
fn new_words_and_a_new_time_go_one_at_a_time() {
    let mut c = sized(1280, 800);
    opened(&mut c, vec![row("a", TOMORROW)]);
    press(&mut c, Spot::Edit(0));
    assert_eq!(c.queue().unwrap().focus, Some(Spot::Field));
    c.event(Event::Key(Key::SelectAll), 0);
    c.event(Event::Text("Nowe".into()), 0);
    c.event(Event::Key(Key::Enter), 0);
    c.event(Event::Text("słowa".into()), 0);
    c.draw(&mut Surface::new(1280, 800));
    c.event(Event::Key(Key::Submit), 0);
    let (_, change) = managed(&mut c);
    assert_eq!(change, Change::Edit("Nowe\nsłowa".into()));
    changed(&mut c);
    assert!(c.queue().unwrap().editing.is_none());
    c.take_action();
    c.chat_result(
        0,
        ResultView::Agenda(View::Schedule(vec![row("a", TOMORROW)])),
    );
    // Empty words with no files are not sent.
    press(&mut c, Spot::Edit(0));
    c.event(Event::Key(Key::SelectAll), 0);
    c.event(Event::Key(Key::Backspace), 0);
    c.event(Event::Key(Key::Submit), 0);
    assert!(c.take_action().is_none());
    c.event(Event::Key(Key::Escape), 0);
    assert!(
        c.queue().unwrap().editing.is_none(),
        "Escape drops the edit"
    );
    assert!(c.tools.is_open());
    // A new time: the next day at the same hour.
    press(&mut c, Spot::Move(0));
    assert!(c.queue_layout().unwrap().popover.is_some());
    assert_eq!(c.queue().unwrap().focus, Some(Spot::Pick(Part::Grid)));
    c.event(Event::Key(Key::Right), 0);
    c.draw(&mut Surface::new(1280, 800));
    press(&mut c, Spot::Reschedule);
    let (_, change) = managed(&mut c);
    assert_eq!(change, Change::Move("2026-11-28 08:00".into()));
    assert!(c.queue().unwrap().moving.is_none());
}
#[test]
fn deleting_asks_first() {
    let mut c = sized(1280, 800);
    opened(&mut c, vec![row("a", TODAY), row("b", TOMORROW)]);
    press(&mut c, Spot::Delete(1));
    assert!(c.queue_layout().unwrap().question.is_some());
    c.draw(&mut Surface::new(1280, 800));
    c.event(Event::Key(Key::Escape), 0);
    let q = c.queue().unwrap();
    assert!(q.asking.is_none());
    assert_eq!(q.focus, Some(Spot::Delete(1)));
    assert!(c.take_action().is_none());
    press(&mut c, Spot::Delete(1));
    press(&mut c, Spot::Confirm);
    let (version, change) = managed(&mut c);
    assert_eq!(
        (version, change),
        (row("b", TOMORROW).version(), Change::Cancel)
    );
    assert!(
        c.queue().unwrap().asking.is_some(),
        "the question waits for the answer"
    );
    changed(&mut c);
    assert!(c.queue().unwrap().asking.is_none());
}
#[test]
fn a_row_changed_elsewhere_is_refused_and_the_list_catches_up() {
    let mut c = sized(1280, 800);
    let channels = ["general".to_string()];
    opened(&mut c, vec![row("a", TOMORROW)]);
    press(&mut c, Spot::Send(0));
    managed(&mut c);
    let stale = "Wiadomość zmieniono lub usunięto. Otwórz ponownie kolejkę.";
    c.chat_result(0, ResultView::Error(stale));
    assert!(!c.queue_layout().unwrap().error.is_empty());
    // The live refresh brings the row as it stands now.
    let mut now = row("a", TOMORROW);
    now.content = Some("Changed elsewhere".into());
    c.invalidate(Changes {
        queue: true,
        ..Default::default()
    });
    let read = c
        .reads("me", "S", &channels, false)
        .into_iter()
        .find(|r| r.target == Target::Queue)
        .unwrap();
    c.refreshed(
        &channels,
        read,
        Ok(Read::Agenda(View::Schedule(vec![now.clone()]))),
    );
    assert_eq!(
        c.queue().unwrap().rows[0].content.as_deref(),
        Some("Changed elsewhere")
    );
    press(&mut c, Spot::Send(0));
    assert_eq!(managed(&mut c).0, now.version(), "sent as it now stands");
}
#[test]
fn a_failed_row_is_copied_and_tried_again_only_when_it_may_go() {
    let mut c = sized(1280, 800);
    opened(
        &mut c,
        vec![
            failed("g", "2026-11-25T08:00:00Z", "target_gone"),
            failed("f", "2026-11-24T08:00:00Z", "other"),
        ],
    );
    let l = c.queue_layout().unwrap();
    assert!(
        l.rect(Spot::Send(0)).is_some(),
        "failed rows show their buttons"
    );
    assert!(
        l.rect(Spot::Send(1)).is_none(),
        "a place that is gone cannot be retried"
    );
    assert!(l.rect(Spot::Copy(1)).is_some());
    press(&mut c, Spot::Copy(0));
    assert!(matches!(c.take_action(), Some(Action::Copy(t)) if t == "Words f"));
    assert_eq!(c.queue().unwrap().copied.as_deref(), Some("f"));
    c.draw(&mut Surface::new(1280, 800));
    press(&mut c, Spot::Send(0));
    assert_eq!(managed(&mut c).1, Change::Deliver);
}
#[test]
fn a_narrow_list_is_a_sheet_with_buttons_under_the_words() {
    let mut c = sized(420, 700);
    opened(&mut c, vec![row("a", TOMORROW)]);
    let l = c.queue_layout().unwrap();
    assert_eq!((l.frame.x, l.frame.width), (0, 420));
    assert_eq!(l.frame.y + l.frame.height as i32, 700, "from the bottom");
    let send = l.rect(Spot::Send(0)).expect("always shown when narrow");
    assert!(send.y > l.rows[0].meta.0);
    c.draw(&mut Surface::new(420, 700));
}
#[test]
fn the_authors_list_is_read_once_then_after_each_change() {
    let mut c = sized(1280, 800);
    let channels = ["c0".to_string()];
    let account = |c: &ChatScene, busy| {
        c.reads("me", "S", &channels, busy)
            .into_iter()
            .find(|r| r.target == Target::AccountQueue && r.nonce.is_empty())
    };
    // The session asks for it at connect, with no list open.
    c.invalidate(Changes {
        inbox: true,
        account_queue: true,
        ..Default::default()
    });
    let read = account(&c, false).expect("the first read");
    c.refreshed(
        &channels,
        read,
        Ok(Read::Agenda(View::AccountQueue(vec![row("a", TOMORROW)]))),
    );
    assert_eq!(c.scheduled.as_ref().map(Vec::len), Some(1));
    c.refresh_sent(c.pending_changes, false, false);
    assert!(account(&c, false).is_none(), "no timer reads it again");
    // The hub reports a change while a dialog waits for its answer, and the
    // reader has gone to another channel by the time the list comes back.
    c.tools.busy = true;
    c.invalidate(Changes {
        account_queue: true,
        ..Default::default()
    });
    let read = account(&c, true).expect("a read despite the busy dialog");
    // Sent once: the next pass, still busy, does not send it again, and
    // the change stays for the lists the dialog holds back.
    c.refresh_sent(c.pending_changes, false, true);
    assert!(account(&c, true).is_none(), "no second read while busy");
    assert!(c.pending_changes.account_queue);
    c.refreshed(
        &["c1".to_string()],
        read,
        Ok(Read::Agenda(View::AccountQueue(vec![]))),
    );
    assert_eq!(c.scheduled.as_ref().map(Vec::len), Some(0));
    // A change of the reader's own asks for it again at once.
    c.tools.busy = false;
    c.refresh_sent(c.pending_changes, false, false);
    opened(&mut c, vec![row("a", TOMORROW)]);
    press(&mut c, Spot::Delete(0));
    press(&mut c, Spot::Confirm);
    managed(&mut c);
    changed(&mut c);
    assert!(c.scheduled_stale);
    assert!(account(&c, true).is_some());
}
#[test]
fn a_conversations_list_keeps_to_it_through_a_change() {
    let to = |id: &str, conversation: &str| {
        let mut r = row(id, TOMORROW);
        r.target.kind = "conversation".into();
        r.target.conversation_id = Some(conversation.into());
        r.target.channel_id = None;
        r.target.channel_index = None;
        r
    };
    let all = || {
        vec![
            to("a", "dm"),
            to("b", "dm"),
            to("x", "other"),
            row("c", TOMORROW),
        ]
    };
    let ids = |c: &ChatScene| {
        let q = c.queue().unwrap();
        q.rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>()
    };
    let mut c = sized(1280, 800);
    c.take_scheduled(all());
    // Opened from the author's list at hand: nothing is read.
    c.open_conversation_scheduled("dm".into());
    assert!(c.conversation_list_open());
    assert!(c.take_action().is_none());
    still(c.queue_mut().unwrap());
    assert_eq!(ids(&c), ["a", "b"]);
    press(&mut c, Spot::Delete(0));
    press(&mut c, Spot::Confirm);
    let (_, change) = managed(&mut c);
    assert!(matches!(change, Change::Cancel));
    changed(&mut c);
    // The list asks for the author's list again and keeps to its place.
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(_, Op::Agenda(Request::AccountQueue)))
    ));
    let mut after = all();
    after.remove(0);
    c.chat_result(0, ResultView::Agenda(View::AccountQueue(after)));
    assert_eq!(ids(&c), ["b"]);
    assert!(c.conversation_list_open());
    // Before the author's list is read, the dialog reads it.
    let mut c = sized(1280, 800);
    c.open_conversation_scheduled("dm".into());
    assert!(c.queue().is_some_and(|q| q.loading));
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(_, Op::Agenda(Request::AccountQueue)))
    ));
    c.chat_result(0, ResultView::Agenda(View::AccountQueue(all())));
    assert_eq!(ids(&c), ["a", "b"]);
    // Other dialogs are not this one.
    c.tools = Default::default();
    c.open_scheduled();
    assert!(!c.conversation_list_open());
}
#[test]
fn the_inbox_counts_and_lists_what_waits() {
    let mut c = sized(1280, 800);
    let channels = ["general".to_string()];
    c.open_notifications();
    c.take_action();
    let page = Page {
        items: vec![],
        unread_count: 0,
        next_before_sequence: None,
    };
    c.chat_result(0, ResultView::Agenda(View::Inbox(page)));
    // The count is read in the background, never holding the inbox busy.
    assert!(!c.tools.busy);
    let read = c
        .reads("me", "S", &channels, false)
        .into_iter()
        .find(|r| r.target == Target::AccountQueue)
        .expect("a read for the count");
    assert!(read.nonce.is_empty());
    let mut away = row("x", MONDAY);
    away.target.elsewhere = true;
    c.refreshed(
        &channels,
        read,
        Ok(Read::Agenda(View::AccountQueue(vec![
            row("a", TODAY),
            away,
        ]))),
    );
    let inbox = |c: &ChatScene| {
        c.tools
            .agenda
            .as_deref()
            .and_then(|s| s.inbox.as_deref())
            .map(|i| (i.scheduled, i.queue.as_ref().map(|q| q.rows.len())))
    };
    assert_eq!(inbox(&c), Some((false, Some(2))));
    c.draw(&mut Surface::new(1280, 800));
    // Close, then the two tabs.
    for _ in 0..3 {
        c.event(Event::Tab { reverse: false }, 0);
    }
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(inbox(&c), Some((true, Some(2))));
    assert!(
        c.take_action().is_none(),
        "the count already brought the rows"
    );
    assert_eq!(c.tools.watch, Some(Target::AccountQueue));
    let q = c.queue().unwrap();
    assert!(q.compact);
    still(c.queue_mut().unwrap());
    let l = c.queue_layout().unwrap();
    assert_eq!(l.frame.x, c.inbox_box().0, "inside the inbox card");
    assert!(l.title.is_none());
    c.draw(&mut Surface::new(1280, 800));
    press(&mut c, Spot::Send(1));
    managed(&mut c);
    changed(&mut c);
    assert!(
        matches!(
            c.take_action(),
            Some(Action::Chat(_, Op::Agenda(Request::AccountQueue)))
        ),
        "the tab reads the account's list again"
    );
    c.chat_result(
        0,
        ResultView::Agenda(View::AccountQueue(vec![row("a", TODAY)])),
    );
    assert_eq!(inbox(&c), Some((true, Some(1))));
    press(&mut c, Spot::Tab(false));
    assert_eq!(inbox(&c), Some((false, Some(1))));
    assert_eq!(c.tools.watch, Some(Target::Inbox(None)));
}
#[test]
fn the_tab_loads_its_list_when_no_count_came() {
    let mut c = sized(1280, 800);
    c.open_notifications();
    c.take_action();
    let page = Page {
        items: vec![],
        unread_count: 0,
        next_before_sequence: None,
    };
    c.chat_result(0, ResultView::Agenda(View::Inbox(page)));
    for _ in 0..3 {
        c.event(Event::Tab { reverse: false }, 0);
    }
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(
        c.take_action(),
        Some(Action::Chat(_, Op::Agenda(Request::AccountQueue)))
    ));
    assert!(c.queue().unwrap().loading);
    c.draw(&mut Surface::new(1280, 800));
    c.chat_result(0, ResultView::Agenda(View::AccountQueue(vec![])));
    let q = c.queue().unwrap();
    assert!(!q.loading && q.compact);
    assert_eq!(c.tools.watch, Some(Target::AccountQueue));
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.tools.is_open());
}
#[test]
#[ignore = "writes preview images"]
fn preview_scheduled() {
    use std::io::Write;
    let Some(dir) = std::env::var_os("STELLARR_PREVIEW_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let save = |c: &ChatScene, name: &str| {
        let g = &c.geometry;
        let (w, h) = (g.w, g.h);
        let mut surface = Surface::new(w, h);
        c.draw(&mut surface);
        let mut out = std::io::BufWriter::new(
            std::fs::File::create(dir.join(format!("{name}-{w}.ppm"))).unwrap(),
        );
        write!(out, "P6\n{w} {h}\n255\n").unwrap();
        for p in surface.pixels().as_chunks::<4>().0 {
            out.write_all(&p[..3]).unwrap()
        }
    };
    let rows = || {
        let mut long = row("b", TOMORROW);
        long.content = Some(
            "Przypomnienie: jutro o dziewiątej zbieramy się przy obserwatorium. Weźcie latarki, \
             termosy i coś ciepłego, bo w nocy ma być przymrozek."
                .into(),
        );
        let mut away = row("c", MONDAY);
        away.target.elsewhere = true;
        away.target.channel_name = Some("ogłoszenia".into());
        let mut gone = failed("f", "2026-11-24T07:00:00Z", "other");
        gone.content = Some("Kto ma klucze do sali?".into());
        vec![row("a", TODAY), long, away, gone]
    };
    for (w, h) in [(1280, 800), (420, 760)] {
        let mut c = sized(w, h);
        opened(&mut c, rows());
        let l = c.queue_layout().unwrap();
        let f = l.rows[1].frame;
        c.event(Event::Move(f.x + 40, f.y + 12), 0);
        save(&c, "scheduled");
        press(&mut c, Spot::Edit(0));
        save(&c, "scheduled-edit");
        c.event(Event::Key(Key::Escape), 0);
        press(&mut c, Spot::Move(1));
        save(&c, "scheduled-move");
        c.event(Event::Key(Key::Escape), 0);
        press(&mut c, Spot::Delete(1));
        save(&c, "scheduled-delete");
    }
    let mut c = sized(1280, 800);
    c.open_notifications();
    c.take_action();
    c.chat_result(
        0,
        ResultView::Agenda(View::Inbox(Page {
            items: vec![],
            unread_count: 0,
            next_before_sequence: None,
        })),
    );
    c.take_scheduled(rows());
    save(&c, "inbox-tabs");
    for _ in 0..3 {
        c.event(Event::Tab { reverse: false }, 0);
    }
    c.event(Event::Key(Key::Enter), 0);
    still(c.queue_mut().unwrap());
    save(&c, "inbox-scheduled");
}
