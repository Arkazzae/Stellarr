use super::*;
use crate::language::{Locale, sign_in};
use stellarr_client::chat_ops::{
    ResultView,
    agenda::{Destination, Failure, Inbox as Page},
};
use stellarr_client::live::{Changes, Page as Read, Queued, Target};
use stellarr_ui::icons::FIELD_CLOCK;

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
/// The channel's list over the author's list at hand: nothing is read.
fn opened(c: &mut ChatScene, rows: Vec<Scheduled>) {
    c.take_scheduled(rows);
    c.open_scheduled();
    assert!(c.take_action().is_none());
    still(c.queue_mut().unwrap());
}
fn heard(c: &mut ChatScene, row: Scheduled) {
    c.hear_scheduled(Queued::Changed(Box::new(row)))
}
fn ids(c: &ChatScene) -> Vec<String> {
    let q = c.queue().unwrap();
    q.rows.iter().map(|r| r.id.clone()).collect()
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
    // A deletion waits on its question, anything else under a number.
    let op = match c.take_action() {
        Some(Action::Chat(_, Op::Tagged(_, op))) => *op,
        Some(Action::Chat(_, op)) => op,
        other => panic!("{other:?}"),
    };
    match op {
        Op::Agenda(Request::Manage(v, change)) => (v, change),
        other => panic!("{other:?}"),
    }
}
/// The answer to the oldest change on its way, else to the question's.
fn answered(c: &mut ChatScene, view: ResultView) {
    let sent = c.queue().and_then(|q| q.sent.first());
    let view = match sent.map(|s| s.tag) {
        Some(tag) => ResultView::Tagged(tag, Box::new(view)),
        None => view,
    };
    c.chat_result(0, view)
}
fn changed(c: &mut ChatScene) {
    let view = View::Changed("Zapisano wiadomość", Request::AccountQueue);
    answered(c, ResultView::Agenda(view))
}

fn confirm(c: &mut ChatScene) {
    let [_, yes] = c.ask_answers().expect("the question");
    c.event(Event::Move(yes.x + 5, yes.y + 5), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}
fn says(l: &Layout, text: &str) -> bool {
    l.top.iter().chain(&l.words).any(|w| w.text == text)
}

#[test]
fn a_list_is_laid_out_in_the_webs_sizes() {
    sign_in(Locale::Pl);
    let mut c = sized(1280, 800);
    opened(&mut c, vec![row("a", TOMORROW)]);
    let l = c.queue_layout().unwrap();
    // 1 + 20 + 28.8 + 3 + 20.8 + 12, then 10 + 19.2 + 6 + 63.5 + 10 and 1.
    assert_eq!(l.frame, Rect::new(320, 302, 640, 196));
    let close = l.rect(Spot::Close).unwrap();
    assert_eq!(close, Rect::new(320 + 639 - 52, 323, 32, 32));
    assert_eq!(l.rows[0].frame, Rect::new(321, 388 + 35, 638, 64));
    let trash = l.rows[0].buttons[3].1;
    assert_eq!(trash, Rect::new(959 - 14 - 32, 388 + 46, 32, 32));
    // A long message ends in its second line.
    let long = "Weźcie latarki, termosy i coś ciepłego. ".repeat(6);
    let lines = two_lines(long.trim(), 300);
    assert!(lines.len() == 2 && lines[1].ends_with('…'));
    assert!(SAID.width(&lines[1]) <= 300);
    assert_eq!(two_lines("Krótko", 300), ["Krótko"]);
    // Rows a finger presses are taller and hide nothing.
    c.shell.coarse = true;
    let l = c.queue_layout().unwrap();
    assert_eq!(l.rect(Spot::Send(0)).unwrap().width, 44);
}
#[test]
fn the_words_being_changed_take_the_pointer_and_the_arrows() {
    let mut c = sized(1280, 800);
    let mut two = row("a", TOMORROW);
    two.content = Some("abc\ndef".into());
    opened(&mut c, vec![two]);
    press(&mut c, Spot::Edit(0));
    let caret = |c: &ChatScene| {
        let (_, d) = c.queue().unwrap().editing.as_ref().unwrap();
        (d.caret, d.selection())
    };
    assert_eq!(caret(&c).0, 0);
    c.event(Event::Key(Key::Down), 0);
    assert_eq!(caret(&c).0, 4);
    // A drag from the first line's start into the second marks both.
    let (r, ..) = c.queue_words().unwrap();
    c.event(Event::Move(r.x + 10, r.y + 13), 0);
    assert_eq!(c.cursor(), Cursor::Text);
    c.event(Event::Down, 0);
    c.event(Event::Move(r.x + 210, r.y + 38), 0);
    c.event(Event::Up, 0);
    assert_eq!(caret(&c), (7, 0..7));
    c.event(Event::Key(Key::Copy), 0);
    assert!(matches!(c.take_action(), Some(Action::Copy(t)) if t == "abc\ndef"));
    // What an input method writes stands in its place until it is settled.
    c.event(Event::Preedit("ą".into()), 0);
    assert!(c.ime_position().is_some_and(|(x, _)| x > r.x));
    c.event(Event::Text("ą".into()), 0);
    assert_eq!(caret(&c), (2, 2..2));
    // The corner drags their field taller, until the next words.
    let tall = |c: &ChatScene| c.queue_words().unwrap().0.height as i32;
    let first = tall(&c);
    let (end, foot) = (r.x + r.width as i32, r.y + r.height as i32);
    c.event(Event::Move(end - 4, foot - 4), 0);
    assert_eq!(c.cursor(), Cursor::ResizeHeight);
    c.event(Event::Down, 0);
    c.event(Event::Move(end - 4, foot + 26), 0);
    c.event(Event::Up, 0);
    assert_eq!(tall(&c), first + 30);
    assert_eq!(caret(&c), (2, 2..2));
    press(&mut c, Spot::Discard);
    press(&mut c, Spot::Edit(0));
    assert_eq!(tall(&c), first);
}

#[test]
fn the_words_being_changed_make_room_for_their_bar() {
    let mut c = sized(1280, 800);
    let mut long = row("a", TOMORROW);
    let said = "Podsumowanie tygodnia: zamknęliśmy głosowanie, nowy serwer stoi, a w \
                piątek spotykamy się u Oli. Kto może, niech weźmie planszówki, picie i \
                coś do jedzenia, bo ostatnio zabrakło.\n\nSzczegóły w przypiętej wiadomości.";
    long.content = Some(said.into());
    opened(&mut c, vec![long]);
    press(&mut c, Spot::Edit(0));
    // Every line and how far under the field's top it begins.
    let lines = |c: &ChatScene| -> Vec<(String, i32)> {
        let (r, hand, d, _) = c.queue_words().unwrap();
        let lines = d.drawn(r, hand).into_iter();
        lines
            .map(|(line, _, y)| (d.body[line].trim_end().to_owned(), y - r.y))
            .collect()
    };
    // As Chrome breaks them in a field of this width.
    let (r, ..) = c.queue_words().unwrap();
    assert_eq!((r.width, r.height), (388, 83));
    let (words, tops): (Vec<_>, Vec<_>) = lines(&c).into_iter().unzip();
    let chrome = [
        "Podsumowanie tygodnia: zamknęliśmy głosowanie, nowy",
        "serwer stoi, a w piątek spotykamy się u Oli. Kto może,",
        "niech weźmie planszówki, picie i coś do jedzenia, bo",
        "ostatnio zabrakło.",
        "",
        "Szczegóły w przypiętej wiadomości.",
    ];
    assert_eq!(words, chrome);
    assert_eq!(tops, [8, 30, 53, 75, 98, 120]);
    // The wheel over them is theirs, and so is their bar, not the words'.
    c.event(Event::Move(r.x + 50, r.y + 40), 0);
    c.event(Event::Scroll(30), 0);
    assert_eq!(lines(&c)[0].1, 8 - 30);
    assert_eq!(c.queue().unwrap().scroll, 0);
    let bar = r.x + r.width as i32 - 4;
    c.event(Event::Move(bar, r.y + 30), 0);
    assert_eq!(c.cursor(), Cursor::Default);
    c.event(Event::Down, 0);
    c.event(Event::Move(bar, r.y - 20), 0);
    c.event(Event::Up, 0);
    assert_eq!(lines(&c)[0].1, 8);
    let (_, d) = c.queue().unwrap().editing.as_ref().unwrap();
    assert_eq!((d.caret, d.selection()), (0, 0..0));
    // Three lines need no bar.
    c.event(Event::Key(Key::SelectAll), 0);
    c.event(Event::Text("a\nb\nc".into()), 0);
    c.event(Event::Move(bar, r.y + 30), 0);
    assert_eq!(c.cursor(), Cursor::Text);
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
fn the_channel_list_sends_a_row_and_takes_the_hubs_answer() {
    let mut c = sized(1280, 800);
    let mut away = row("x", TODAY);
    away.target.channel_index = Some(1);
    opened(&mut c, vec![row("b", TOMORROW), row("a", TODAY), away]);
    // Its own channel's rows only, read from nowhere.
    assert_eq!(ids(&c), ["a", "b"]);
    assert_eq!(c.tools.watch, None);
    let l = c.queue_layout().unwrap();
    assert!(
        l.rect(Spot::Send(0)).is_none() && !l.rows[0].shown,
        "three dots until the row is pointed at"
    );
    let version = c.queue().unwrap().rows[0].version();
    press(&mut c, Spot::Send(0));
    assert_eq!(managed(&mut c), (version, Change::Deliver));
    c.draw(&mut Surface::new(1280, 800));
    changed(&mut c);
    // Nothing is read again: the hub says it went.
    assert!(c.take_action().is_none());
    assert!(!c.scheduled_stale);
    assert!(c.queue().unwrap().sent.is_empty());
    c.hear_scheduled(Queued::Removed("a".into()));
    assert_eq!(ids(&c), ["b"]);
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
    assert!(c.take_action().is_none());
    // The hub brings the row with its new words.
    let mut edited = row("a", TOMORROW);
    edited.content = Some("Nowe\nsłowa".into());
    heard(&mut c, edited);
    let words = c.queue().unwrap().rows[0].content.clone();
    assert_eq!(words.as_deref(), Some("Nowe\nsłowa"));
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
    let (_, when) = c.queue().unwrap().moving.as_ref().unwrap();
    assert_eq!(when.focus, when::Spot::Pick(Part::Grid));
    // The card stands 64 px down the list, in the middle of it, and keeps
    // the keys and the presses from the rows.
    let l = c.queue_layout().unwrap();
    let card = l.popover.as_ref().unwrap();
    assert_eq!((card.frame.x, card.frame.width), (480, 320));
    assert!(l.hit(l.list.x + 4, l.list.y + 4).is_none());
    let confirm = card.confirm;
    // The time has the browser's clock at its end.
    let clocks = |c: &ChatScene| {
        let mut s = Surface::recorder(1280, 800);
        c.draw(&mut s);
        let square = (FIELD_CLOCK, FIELD_CLOCK);
        let all = s.commands().iter();
        all.filter(|c| (c.rect.width, c.rect.height) == square && c.color == WHITE)
            .count()
    };
    assert_eq!(clocks(&c), 1);
    c.event(Event::Key(Key::Right), 0);
    c.draw(&mut Surface::new(1280, 800));
    for e in [
        Event::Move(confirm.x + 3, confirm.y + 3),
        Event::Down,
        Event::Up,
    ] {
        c.event(e, 0);
    }
    let (_, change) = managed(&mut c);
    assert_eq!(change, Change::Move("2026-11-28 08:00".into()));
    assert!(c.queue().unwrap().moving.is_none());
    changed(&mut c);
    // Escape closes the card alone, and its button has the keys again.
    press(&mut c, Spot::Move(0));
    c.event(Event::Key(Key::Escape), 0);
    let q = c.queue().unwrap();
    assert!(q.moving.is_none() && c.tools.is_open());
    assert_eq!(q.focus, Some(Spot::Move(0)));
}
#[test]
fn a_row_being_saved_leaves_the_others_in_use() {
    let mut c = sized(1280, 800);
    opened(&mut c, vec![row("a", TODAY), row("b", TOMORROW)]);
    press(&mut c, Spot::Edit(0));
    c.event(Event::Text("Nowe ".into()), 0);
    press(&mut c, Spot::Save);
    let (_, change) = managed(&mut c);
    assert_eq!(change, Change::Edit("Nowe Words a".into()));
    let waits = |c: &ChatScene, spot| c.queue().unwrap().waits(spot);
    // Its own buttons wait, and its words may still be written and left.
    for spot in [Spot::Save, Spot::Send(0), Spot::Move(0), Spot::Delete(0)] {
        assert!(waits(&c, spot), "{spot:?}");
        press(&mut c, spot);
        assert!(c.take_action().is_none() && c.ask_answers().is_none());
    }
    assert!(!waits(&c, Spot::Field) && !waits(&c, Spot::Discard));
    // The other row goes out meanwhile.
    press(&mut c, Spot::Send(1));
    assert_eq!(managed(&mut c).1, Change::Deliver);
    assert!(waits(&c, Spot::Edit(1)));
    // Each answer frees its own row, and the words close with theirs.
    changed(&mut c);
    assert!(c.queue().unwrap().editing.is_none());
    assert!(!waits(&c, Spot::Edit(0)) && waits(&c, Spot::Edit(1)));
    press(&mut c, Spot::Edit(0));
    answered(&mut c, ResultView::Error("x"));
    let refused = web!("composer.schedule.refused.other");
    assert!(says(&c.queue_layout().unwrap(), refused));
    assert!(c.queue().unwrap().editing.is_some());
    // After a reconnect no row waits for an answer that may be lost.
    press(&mut c, Spot::Send(1));
    managed(&mut c);
    c.invalidate(Changes {
        account_queue: true,
        ..Default::default()
    });
    assert!(!waits(&c, Spot::Send(1)));
}
#[test]
fn the_letter_that_talks_goes_into_the_words() {
    let mut c = sized(1280, 800);
    opened(&mut c, vec![row("a", TOMORROW)]);
    // The list has no words until some are changed, nor has the message
    // field under it.
    c.focus.focused = Some(Control::Input);
    assert!(!c.typing() && c.ime_position().is_none());
    // A question over it has buttons alone.
    press(&mut c, Spot::Delete(0));
    assert!(c.ask_answers().is_some() && !c.typing());
    c.event(Event::Key(Key::Escape), 0);
    // The days of its other card take no figures, and the time does.
    press(&mut c, Spot::Move(0));
    assert!(!c.typing());
    let (_, when) = c.queue_mut().unwrap().moving.as_mut().unwrap();
    when.focus = when::Spot::Pick(Part::Time);
    assert!(c.typing() && c.ime_position().is_none());
    c.event(Event::Key(Key::Escape), 0);
    press(&mut c, Spot::Edit(0));
    c.event(Event::Key(Key::End), 0);
    assert!(c.typing() && c.ime_position().is_some());
    c.event(Event::Text("v".into()), 0);
    let (_, words) = c.queue().unwrap().editing.as_ref().unwrap();
    assert_eq!(words.body, "Words av");
}
#[test]
fn deleting_asks_first() {
    let mut c = sized(1280, 800);
    opened(&mut c, vec![row("a", TODAY), row("b", TOMORROW)]);
    press(&mut c, Spot::Delete(1));
    assert!(c.ask_answers().is_some());
    c.draw(&mut Surface::new(1280, 800));
    c.event(Event::Key(Key::Escape), 0);
    assert!(c.ask_answers().is_none());
    assert_eq!(c.queue().unwrap().focus, Some(Spot::Delete(1)));
    assert!(c.take_action().is_none());
    press(&mut c, Spot::Delete(1));
    confirm(&mut c);
    let (version, change) = managed(&mut c);
    assert_eq!(
        (version, change),
        (row("b", TOMORROW).version(), Change::Cancel)
    );
    assert!(
        c.ask_answers().is_some(),
        "the question waits for the answer"
    );
    changed(&mut c);
    assert!(c.ask_answers().is_none());
}
#[test]
fn a_row_changed_elsewhere_is_refused_and_the_list_catches_up() {
    let mut c = sized(1280, 800);
    let channels = ["general".to_string()];
    opened(&mut c, vec![row("a", TOMORROW)]);
    press(&mut c, Spot::Send(0));
    managed(&mut c);
    let stale = "Wiadomość zmieniono lub usunięto. Otwórz ponownie kolejkę.";
    answered(&mut c, ResultView::Error(stale));
    let refused = web!("composer.schedule.refused.changed");
    assert!(says(&c.queue_layout().unwrap(), refused));
    // As on the web, the author's list is read again at once.
    let mut now = row("a", TOMORROW);
    now.content = Some("Changed elsewhere".into());
    let read = c
        .reads("me", "S", &channels, false)
        .into_iter()
        .find(|r| r.target == Target::AccountQueue && r.nonce.is_empty())
        .expect("the author's list is read again");
    c.refreshed(
        &channels,
        read,
        Ok(Read::Agenda(View::AccountQueue(vec![now.clone()]))),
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
    let f = l.rows[0].frame;
    // 11 + 42.5 + 2 under a row that begins in the middle of a pixel.
    assert_eq!(send, Rect::new(81, f.y + 55, 32, 32));
    assert_eq!(f.y + f.height as i32, send.y + 42);
    c.draw(&mut Surface::new(420, 700));
}
#[test]
fn the_authors_list_is_read_at_connect_then_takes_each_row_the_hub_sends() {
    let mut c = sized(1280, 800);
    let channels = ["c0".to_string()];
    let account = |c: &ChatScene| {
        c.reads("me", "S", &channels, false)
            .into_iter()
            .find(|r| r.target == Target::AccountQueue && r.nonce.is_empty())
    };
    let store = |c: &ChatScene| {
        let rows = c.scheduled.as_deref().unwrap_or_default();
        rows.iter()
            .map(|r| format!("{}:{}", r.id, r.content.as_deref().unwrap_or_default()))
            .collect::<Vec<_>>()
    };
    // The session asks for it at connect, with no list open.
    c.invalidate(Changes {
        inbox: true,
        account_queue: true,
        ..Default::default()
    });
    let read = account(&c).expect("the first read");
    c.refresh_sent(c.pending_changes, false);
    assert!(account(&c).is_none(), "sent once, never on a timer");
    // What the hub says while the read is out is applied over its answer,
    // so the read cannot undo it.
    heard(&mut c, row("b", MONDAY));
    let mut gone = row("g", MONDAY);
    gone.content = None;
    c.refreshed(
        &channels,
        read,
        Ok(Read::Agenda(View::AccountQueue(vec![row("a", TOMORROW)]))),
    );
    assert_eq!(store(&c), ["a:Words a", "b:Words b"]);
    // From then on each row is taken as it comes, with nothing read.
    let mut edited = row("a", TOMORROW);
    edited.content = Some("Edited".into());
    heard(&mut c, edited);
    c.hear_scheduled(Queued::Removed("b".into()));
    assert_eq!(store(&c), ["a:Edited"]);
    assert!(account(&c).is_none());
    // An open list follows the hub even while a change of the reader's own
    // is out, and the answer to that change reads nothing.
    c.open_scheduled();
    press(&mut c, Spot::Delete(0));
    confirm(&mut c);
    managed(&mut c);
    assert!(c.tools.busy);
    c.hear_scheduled(Queued::Removed("a".into()));
    assert!(ids(&c).is_empty());
    changed(&mut c);
    assert!(c.take_action().is_none());
    assert!(account(&c).is_none());
    assert!(store(&c).is_empty());
    // A read lost to a dropped connection leaves nothing to replay: the
    // read after the reconnect holds what is there.
    c.tools = Default::default();
    c.invalidate(Changes {
        account_queue: true,
        ..Default::default()
    });
    c.refresh_sent(c.pending_changes, false);
    heard(&mut c, gone);
    c.invalidate(Changes {
        account_queue: true,
        ..Default::default()
    });
    let read = account(&c).expect("read again after a reconnect");
    c.refresh_sent(c.pending_changes, false);
    c.refreshed(
        &channels,
        read,
        Ok(Read::Agenda(View::AccountQueue(vec![]))),
    );
    assert!(store(&c).is_empty());
    assert!(c.scheduled_heard.is_none());
}
#[test]
fn a_lost_read_is_asked_again_when_a_list_opens() {
    let mut c = sized(1280, 800);
    let channels = ["general".to_string()];
    let account = |c: &ChatScene| {
        c.reads("me", "S", &channels, false)
            .into_iter()
            .find(|r| r.target == Target::AccountQueue && r.nonce.is_empty())
    };
    c.invalidate(Changes {
        account_queue: true,
        ..Default::default()
    });
    assert!(account(&c).is_some());
    c.refresh_sent(c.pending_changes, false);
    // The answer never comes; what the hub says meanwhile is kept.
    heard(&mut c, row("b", MONDAY));
    c.open_scheduled();
    assert!(c.queue().unwrap().loading);
    let read = account(&c).expect("asked again");
    let rows = vec![row("a", TOMORROW)];
    c.refreshed(&channels, read, Ok(Read::Agenda(View::AccountQueue(rows))));
    assert_eq!(ids(&c), ["a", "b"]);
}
#[test]
fn rows_placed_again_follow_the_channels() {
    let mut c = sized(1280, 800);
    // A message for a channel the reader had not learned of yet.
    let mut early = row("a", TOMORROW);
    early.target.channel_index = None;
    c.take_scheduled(vec![early]);
    assert_eq!(c.waiting_here(), None);
    c.place_scheduled_again(|r| r.target.channel_index = Some(0));
    assert_eq!(c.waiting_here().map(|w| w.count), Some(1));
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
    let mut c = sized(1280, 800);
    let channels = ["general".to_string()];
    c.take_scheduled(all());
    // Opened from the author's list at hand: nothing is read.
    c.open_conversation_scheduled("dm".into());
    assert!(c.tools.is_open());
    assert!(c.take_action().is_none());
    still(c.queue_mut().unwrap());
    assert_eq!(ids(&c), ["a", "b"]);
    press(&mut c, Spot::Delete(0));
    confirm(&mut c);
    let (_, change) = managed(&mut c);
    assert!(matches!(change, Change::Cancel));
    changed(&mut c);
    // The hub's answer reaches the list, which keeps to its place; a row
    // for another place leaves it alone.
    assert!(c.take_action().is_none());
    c.hear_scheduled(Queued::Removed("a".into()));
    heard(&mut c, to("y", "other"));
    assert_eq!(ids(&c), ["b"]);
    assert!(c.tools.is_open());
    // Before the author's list is read, the dialog waits for it.
    let mut c = sized(1280, 800);
    c.open_conversation_scheduled("dm".into());
    assert!(c.queue().is_some_and(|q| q.loading));
    assert!(c.take_action().is_none());
    let read = c
        .reads("me", "S", &channels, false)
        .into_iter()
        .find(|r| r.target == Target::AccountQueue && r.nonce.is_empty())
        .expect("the author's list is read");
    c.refreshed(&channels, read, Ok(Read::Agenda(View::AccountQueue(all()))));
    assert_eq!(ids(&c), ["a", "b"]);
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
    let tab = format!("{} 2", web!("scheduled.title"));
    crate::accessibility::read_to(&mut c, &tab);
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(inbox(&c), Some((true, Some(2))));
    assert!(
        c.take_action().is_none(),
        "the count already brought the rows"
    );
    assert_eq!(c.tools.watch, None, "the hub keeps it current");
    let q = c.queue().unwrap();
    assert!(q.compact);
    still(c.queue_mut().unwrap());
    let l = c.queue_layout().unwrap();
    assert_eq!(l.frame.x, c.inbox_box().0, "inside the inbox card");
    assert!(!says(&l, web!("scheduled.title")));
    c.draw(&mut Surface::new(1280, 800));
    press(&mut c, Spot::Send(1));
    managed(&mut c);
    changed(&mut c);
    assert!(c.take_action().is_none(), "nothing is read again");
    c.hear_scheduled(Queued::Removed("x".into()));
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
    crate::accessibility::read_to(&mut c, web!("scheduled.title"));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.take_action().is_none(), "read in the background");
    assert!(c.queue().unwrap().loading);
    c.draw(&mut Surface::new(1280, 800));
    let channels = ["general".to_string()];
    let account = |c: &ChatScene| {
        c.reads("me", "S", &channels, false)
            .into_iter()
            .find(|r| r.target == Target::AccountQueue && r.nonce.is_empty())
    };
    // A read that fails says so in the list that waited for it...
    let read = account(&c).expect("the author's list is read");
    c.refresh_sent(c.pending_changes, false);
    c.refreshed(&channels, read, Err("Brak połączenia z serwerem."));
    assert!(!c.queue().unwrap().loading);
    assert!(!c.tools.error.is_empty());
    assert!(account(&c).is_none(), "not again on its own");
    // ...and the next list to open asks again.
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.tools.is_open());
    c.open_scheduled();
    assert!(c.queue().unwrap().loading);
    let read = account(&c).expect("asked again");
    c.refreshed(
        &channels,
        read,
        Ok(Read::Agenda(View::AccountQueue(vec![]))),
    );
    let q = c.queue().unwrap();
    assert!(!q.loading && !q.compact);
    assert_eq!(c.tools.watch, None);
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

/// The channel's thread "root" open beside it.
fn reading(c: &mut ChatScene) {
    c.open_thread(0, "root".into(), false);
    let Some(Action::Lookup(0, token, Some(Op::Thread(id)))) = c.take_action() else {
        panic!("the thread is read")
    };
    let first = stellarr_client::Message {
        id: "root".into(),
        content: "Kto idzie?".into(),
        created_at: NOW.into(),
        ..Default::default()
    };
    c.lookup_result(0, token, ResultView::Thread(id, vec![first]));
    assert!(c.panel.reading());
}
fn reply(id: &str, send_at: &str, root: &str) -> Scheduled {
    Scheduled {
        reply_to_message_id: Some(root.into()),
        ..row(id, send_at)
    }
}

#[test]
fn a_threads_list_changes_its_replies_through_the_authors_list() {
    let mut c = sized(1280, 800);
    reading(&mut c);
    let mut gone = reply("f", "2026-11-25T08:00:00Z", "root");
    gone.state = "failed".into();
    c.take_scheduled(vec![
        reply("b", MONDAY, "root"),
        row("c", TODAY),
        reply("o", TODAY, "other"),
        gone,
        reply("a", TOMORROW, "root"),
    ]);
    // What the thread's composer left behind would make a change a reply.
    c.tools.thread = Some((0, "root".into()));
    c.open_thread_scheduled();
    assert!(c.take_action().is_none());
    still(c.queue_mut().unwrap());
    assert_eq!(c.queue().unwrap().source, Source::Thread(0, "root".into()));
    assert_eq!(ids(&c), ["a", "b", "f"]);
    let version = c.queue().unwrap().rows[0].version();
    press(&mut c, Spot::Send(0));
    // The author's list changes it, as the channel's does: no thread post.
    assert_eq!(managed(&mut c), (version, Change::Deliver));
    changed(&mut c);
    assert!(c.tools.is_open() && c.queue().is_some());
    assert!(c.panel.reading());
    // The hub's row reaches the list and the bar alike.
    c.hear_scheduled(Queued::Removed("a".into()));
    assert_eq!(ids(&c), ["b", "f"]);
    assert_eq!(c.thread_waiting().map(|w| w.count), Some(1));
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.tools.is_open());
    assert!(c.panel.reading());
}

#[test]
fn a_reader_has_each_message_its_time_and_the_question() {
    use crate::accessibility::{Item, Snapshot};
    use accesskit::Role;
    sign_in(Locale::Pl);
    let mut c = sized(1280, 800);
    opened(
        &mut c,
        vec![row("a", TOMORROW), failed("b", TODAY, "other")],
    );
    let read = |c: &ChatScene| Snapshot::new(1., None, Some(c)).items;
    let press = |c: &mut ChatScene, name: &str| {
        let named = |i: &Item| i.node.label() == Some(name);
        let item = read(c).into_iter().find(named).expect(name);
        assert!(item.focus(None, Some(c)));
        c.event(Event::Key(Key::Enter), 0);
    };
    let tree = read(&c);
    let said = |words: &str| tree.iter().any(|i| i.node.value() == Some(words));
    assert!(said("9:00\nWords a\n# general"));
    assert!(said(
        "cz 19:00\nWords b\n# general · nie udało się jej wysłać"
    ));
    let days = tree.iter().filter(|i| i.node.role() == Role::Heading);
    let days: Vec<_> = days.map(|i| i.node.label().unwrap()).collect();
    assert_eq!(
        days,
        ["Jutro, piątek 27 listopada", web!("scheduled.failedGroup")]
    );
    // The buttons a row shows only under the pointer are there too.
    press(&mut c, web!("scheduled.reschedule"));
    let tree = read(&c);
    assert!(tree[0].node.is_modal() && tree[0].node.label() == Some("Listopad 2026"));
    let day = tree.iter().find(|i| i.focused).unwrap();
    assert_eq!(day.node.label(), Some("piątek, 27 listopada 2026"));
    press(&mut c, web!("common.cancel"));
    press(&mut c, web!("scheduled.delete"));
    let tree = read(&c);
    assert_eq!(tree[0].node.label(), Some(web!("scheduled.deleteTitle")));
    assert!(tree.iter().any(|i| i.focused && i.inside == Some(0)));
    press(&mut c, web!("common.cancel"));
    assert!(c.tools.ask.is_none() && c.queue().is_some());
}

#[test]
fn a_bin_held_while_its_message_is_put_off_removes_no_other() {
    let mut c = sized(1280, 800);
    let [soon, later] = ["2026-11-27T09:00:00Z", "2026-11-27T10:00:00Z"];
    opened(&mut c, vec![row("a", TOMORROW), row("b", soon)]);
    let place = |c: &ChatScene| c.queue_layout().unwrap().rect(Spot::Delete(0));
    let f = c.queue_layout().unwrap().rows[0].frame;
    c.event(Event::Move(f.x + 30, f.y + 10), 0);
    let r = place(&c).unwrap();
    for e in [Event::Move(r.x + 3, r.y + 3), Event::Down] {
        c.event(e, 0);
    }
    heard(&mut c, row("a", later));
    assert_eq!((&*ids(&c)[0], place(&c)), ("b", Some(r)));
    c.event(Event::Up, 0);
    assert!(c.tools.ask.is_none() && c.take_action().is_none());
}
