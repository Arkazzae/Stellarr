use super::super::tests::{load, rows, scene};
use super::*;
use crate::transcript::Source;

fn reader(c: &ChatScene) -> &Reader {
    c.panel.reader.as_ref().unwrap()
}
fn press(c: &mut ChatScene, r: Rect) {
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        c.event(e, 0);
    }
}
/// `count` messages a minute apart: the first and the third by Ada, the rest
/// by Emil.
fn talk(count: usize) -> Vec<Wire> {
    let mut list = rows(count);
    for (i, m) in list.iter_mut().enumerate() {
        let emil = i != 0 && i != 2;
        m.author.id = if emil { "emil" } else { "ada" }.into();
        m.created_at = format!("2026-12-19T17:{:02}:00Z", 40 + i.min(9));
    }
    list
}

#[test]
fn answers_share_a_head_but_never_the_first_messages() {
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    let mut list = talk(6);
    // The first message and the first answer are by one person.
    list[1].author.id = "ada".into();
    c.thread_result(ResultView::Thread("0".into(), list));
    let grouped: Vec<_> = reader(&c).rows.iter().map(|row| row.grouped).collect();
    assert_eq!(grouped, [false, false, true, false, true, true]);
    let front = c.thread_front().unwrap();
    assert!(front.author(1).is_some() && front.author(2).is_none());
    // The one after a message that goes starts the block now.
    c.thread_changed(0, ThreadChange::Removed("3".into()));
    let grouped: Vec<_> = reader(&c).rows.iter().map(|row| row.grouped).collect();
    assert_eq!(grouped, [false, false, true, false, true]);
}

#[test]
fn a_message_is_as_tall_in_a_thread_as_in_the_channel() {
    for (w, compact) in [(1440, false), (680, false), (1440, true)] {
        let mut c = scene(w, 900);
        c.appearance.style.block = if compact { 4 } else { 9 };
        c.appearance.style.gap = if compact { 0 } else { 2 };
        load(&mut c, false, 3);
        let mut list = rows(3);
        list[1].pinned_at = Some("2026-12-19T18:00:00Z".into());
        list[2].content = "🎉".into();
        c.thread_result(ResultView::Thread("0".into(), list));
        let front = c.thread_front().unwrap();
        for (i, row) in front.messages.iter().enumerate() {
            let tall = row.height(front.column, front.style);
            assert_eq!(front.timeline.tall(i), tall, "{w}, row {i}");
        }
        // 16 px on both sides of the face, the gap and the words.
        assert_eq!(front.text(), front.view.x + 16 + 52);
        let dots = if c.geometry.compact_actions { 34 } else { 0 };
        assert_eq!(front.column, front.view.width - 52 - 32 - dots);
        assert_eq!(front.key(0, 1).0, Source::Thread);
    }
}

#[test]
fn the_way_down_shows_up_in_a_thread_and_names_what_arrived() {
    let mut c = scene(1440, 700);
    load(&mut c, false, 3);
    assert_eq!((c.thread_jump(), reader(&c).bar), (None, 0));
    let wide = c.thread_front().unwrap().column;
    c.thread_result(ResultView::Thread("0".into(), talk(40)));
    assert_eq!(reader(&c).bar, BAR);
    assert_eq!(c.thread_front().unwrap().column, wide - BAR);
    // What comes at the end is followed there.
    c.thread_result(ResultView::Thread("0".into(), talk(41)));
    assert!(c.thread_jump().is_none() && !reader(&c).missed);
    let body = c.thread_body();
    c.event(Event::Move(body.x + 90, body.y + 90), 0);
    c.event(Event::Scroll(-300), 0);
    let arrow = c.thread_jump().unwrap();
    assert_eq!((arrow.width, arrow.height), (34, 34));
    assert_eq!(arrow.y + 44, body.y + body.height as i32);
    // An answer below leaves the reader where they were and names itself.
    let stood = c.thread_front().unwrap().row_y(20);
    c.thread_result(ResultView::Thread("0".into(), talk(42)));
    assert_eq!(c.thread_front().unwrap().row_y(20), stood);
    let pill = c.thread_jump().unwrap();
    assert!(reader(&c).missed && pill.width > 34);
    // The press goes to the end, and the keyboard leaves with the button.
    press(&mut c, pill);
    assert!(c.thread_jump().is_none() && !reader(&c).missed);
    assert_eq!(c.thread_below(), 0);
    assert!(!c.typing());
    c.thread_field_focus();
    c.event(Event::Text("ok".into()), 0);
    assert_eq!(c.thread_caption(), "ok");
    // Nothing new: the round arrow again. The keyboard finds it after the
    // header's buttons and what the messages have to press.
    c.event(Event::Move(body.x + 90, body.y + 90), 0);
    c.event(Event::Scroll(-300), 0);
    assert_eq!(c.thread_jump().unwrap().width, 34);
    assert!(c.tab_into_thread(false));
    let rows = c.thread_row_stops().len();
    assert!(rows > 0);
    for _ in 0..rows + 2 {
        c.event(Event::Tab { reverse: false }, 0);
    }
    assert_eq!(c.panel.stop, Some(Hit::Latest));
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.thread_jump().is_none() && c.panel.stop.is_none());
}

#[test]
fn the_threads_thumb_is_held_and_a_press_past_it_turns_a_page() {
    let mut c = scene(1440, 700);
    load(&mut c, false, 3);
    assert!(c.thread_scroll_bar().is_none());
    c.thread_result(ResultView::Thread("0".into(), talk(60)));
    let bar = c.thread_scroll_bar().unwrap();
    let (thumb, track) = (bar.thumb(), bar.track());
    assert_eq!(track.x + BAR as i32, c.thread_rect().x + 480);
    let x = thumb.x + 4;
    c.event(Event::Move(x, thumb.y + 5), 0);
    c.event(Event::Down, 0);
    // It holds beside the panel too, and lets go with the button.
    c.event(Event::Move(x - 600, track.y + 5), 0);
    assert_eq!(reader(&c).timeline.offset(), 0);
    c.event(Event::Up, 0);
    c.event(Event::Move(x, track.y + 200), 0);
    assert_eq!(reader(&c).timeline.offset(), 0);
    c.event(Event::Move(x, track.y + track.height as i32 - 2), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    let page = i64::from(track.height * 7 / 8);
    assert_eq!(reader(&c).timeline.offset() as i64, page);
}

#[test]
fn a_press_on_the_first_messages_words_leaves_the_channel_alone() {
    let mut c = scene(1440, 900);
    load(&mut c, false, 3);
    let (x, y) = c.thread_front().unwrap().words(0);
    press(&mut c, Rect::new(x, y, 20, 20));
    assert!(c.panel.open && c.take_action().is_none());
}
