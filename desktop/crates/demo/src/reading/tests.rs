use super::*;
use stellarr_ui::motion::Reduce;

fn scene() -> ChatScene {
    ChatScene::connected(
        1280,
        800,
        "Klub".into(),
        "Ja".into(),
        vec!["ogólny".into(), "wypady".into()],
    )
}

/// One message a minute. Neighbours by different people are separate blocks.
struct History {
    ids: Vec<String>,
    at: Vec<String>,
    by: Vec<String>,
}
impl History {
    fn new(n: usize) -> Self {
        Self::by(&(0..n).map(|i| ["u0", "u1"][i % 2]).collect::<Vec<_>>())
    }
    fn by(authors: &[&str]) -> Self {
        Self {
            ids: (0..authors.len()).map(|i| i.to_string()).collect(),
            at: (0..authors.len())
                .map(|i| format!("2026-07-14T{:02}:{:02}:00Z", 6 + i / 60, i % 60))
                .collect(),
            by: authors.iter().map(|a| a.to_string()).collect(),
        }
    }
    fn message(&self, i: usize) -> Message<'_> {
        Message {
            raw: None,
            id: &self.ids[i],
            name: &self.by[i],
            author_id: &self.by[i],
            created_at: &self.at[i],
            content: "Cześć",
            edited: false,
            own: self.by[i] == "ja",
            reply: None,
            likes: 0,
            liked: false,
        }
    }
    fn rows(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = Message<'_>> {
        range.map(|i| self.message(i))
    }
}

fn line(c: &ChatScene) -> Option<&str> {
    c.room()
        .messages
        .iter()
        .filter_map(|row| row.remote.as_ref())
        .find(|m| m.unread)
        .map(|m| m.id.as_str())
}
fn heights(c: &ChatScene) -> Vec<Tall> {
    let t = &c.room().timeline;
    (0..t.len()).map(|i| t.tall(i)).collect()
}
/// Where a message's own words are in the view.
fn words(c: &ChatScene, i: usize) -> i64 {
    let room = c.room();
    let (row, style) = (&room.messages[i], c.appearance.style);
    row.origin(&room.timeline, i, style) + i64::from(row.head(style))
}
fn offset(c: &ChatScene) -> u64 {
    c.room().timeline.offset()
}
fn click(c: &mut ChatScene, x: i32, y: i32) {
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
}

#[test]
fn unread_line_goes_above_the_first_block_after_the_mark() {
    let mut c = scene();
    let h = History::by(&["u0", "u1", "u1", "ja", "u2", "u2", "system", "u3"]);
    c.snapshot(0, h.rows(0..8), false);
    let plain = heights(&c);
    assert!(c.room().messages[2].grouped && c.room().messages[5].grouped);
    // The mark falls inside a block: the line waits for the next one. The
    // reader's own block clears it, the next block by someone else takes it.
    c.unread_from(0, Some("2".into()));
    c.snapshot(0, h.rows(0..8), false);
    assert_eq!(line(&c), Some("4"));
    let unread = plain[4] + Tall::px(UNREAD_LINE);
    assert_eq!(heights(&c)[4], unread.grown_parts(UNREAD_REST));
    assert_eq!(c.room().messages[4].divider_inset() % DAY_LINE, UNREAD_LINE);
    // Server notices do not count.
    c.unread_from(0, Some("5".into()));
    c.snapshot(0, h.rows(0..8), false);
    assert_eq!(line(&c), Some("7"));
    assert_eq!(heights(&c)[4], plain[4]);
    c.snapshot(0, h.rows(0..7), false);
    assert_eq!(line(&c), None);
    // The first unread message is deleted: the worker moves the boundary
    // and the block that is left takes the line.
    c.unread_from(0, Some("4".into()));
    c.snapshot(0, h.rows(0..8), false);
    assert_eq!(line(&c), Some("4"));
    c.unread_from(0, Some("5".into()));
    c.snapshot(0, h.rows(0..4).chain(h.rows(5..8)), false);
    assert_eq!(line(&c), Some("5"));
    assert!(!c.room().messages[4].grouped);
    // A reply of the reader's own after it reads everything above.
    let reply = History::by(&["u0", "u1", "u1", "ja", "u2", "u2", "system", "u3", "ja"]);
    c.snapshot(0, reply.rows(0..9), false);
    assert_eq!(line(&c), None);
    assert_eq!(&heights(&c)[..8], &plain[..]);
    // Nothing after the mark.
    c.unread_from(0, None);
    c.snapshot(0, h.rows(0..8), false);
    assert_eq!(line(&c), None);
}

#[test]
fn unread_line_stays_on_its_message_while_the_window_slides() {
    let mut c = scene();
    let h = History::new(1001);
    c.unread_from(0, Some("990".into()));
    c.snapshot(0, h.rows(0..1000), false);
    assert_eq!(line(&c), Some("990"));
    c.scroll_by(-900);
    let first = c.room().timeline.visible().start;
    let y = c.room().timeline.row_y(first);
    // The oldest message leaves the 1000-message window as one arrives.
    c.snapshot(0, h.rows(1..1001), false);
    assert_eq!(line(&c), Some("990"));
    assert!(c.room().messages[989].remote.as_ref().unwrap().unread);
    assert_eq!(c.room().timeline.row_y(first - 1), y);
    assert!(c.missed());
    // The boundary itself left the window: the worker names the first
    // loaded message and the line goes above the first block.
    c.unread_from(0, Some("1".into()));
    c.snapshot(0, h.rows(1..1001), false);
    assert_eq!(line(&c), Some("1"));
}

/// Chrome's places: the day keeps as far from the sides as the messages, the
/// unread line 20 px on a phone too, and the 49.19 px of the first day carry
/// the rules over the second one's messages to 27.28 and 67.67.
#[test]
fn a_new_day_and_the_unread_line_under_it_keep_their_own_sides() {
    let mut h = History::by(&["u0", "u1", "u0", "u1", "u0", "u1"]);
    for at in &mut h.at[4..] {
        *at = at.replace("-14T", "-15T");
    }
    for (w, day, unread) in [(420, 16, 20), (768, 20, 20), (1280, 20, 20)] {
        let mut c = scene();
        c.resize(w, 800);
        c.unread_from(0, Some("4".into()));
        c.snapshot(0, h.rows(0..6), false);
        let (mut s, front) = (Surface::new(w, 800), c.channel_front());
        c.paint_row(&mut s, &front, 4, &c.marks(front.list()), false);
        let (v, first) = (front.strip(), &front.messages[4]);
        let top = front.row_top(4) + first.block_lead(front.style) as i32;
        let pixels = s.pixels().as_chunks::<4>().0;
        // What is painted from one side nearly to the other: the two lines.
        let lines = (0..first.divider_inset() as i32).filter_map(|y| {
            let from = (top + y) as usize * w as usize + v.x as usize;
            let line = &pixels[from..from + v.width as usize];
            let left = line.iter().position(|p| *p != line[0])?;
            let right = line.iter().rev().position(|p| *p != line[0])?;
            (left + right < 80).then_some((y, left, right))
        });
        assert_eq!(
            lines.collect::<Vec<_>>(),
            [(27, day, day), (68, unread, unread)],
            "{w}"
        );
    }
}

#[test]
fn the_webs_space_lies_over_the_first_message_and_under_the_last() {
    for (w, over, under) in [(1280, 24, 4), (420, 16, 2)] {
        let mut c = scene();
        c.resize(w, 800);
        c.snapshot(0, History::new(80).rows(0..60), false);
        let (v, field) = (c.geometry.viewport, c.geometry.field);
        let half = c.appearance.style.block as i32;
        let end = v.y + v.height as i32;
        assert_eq!(field.y - end, under);
        assert_eq!(end - c.row_y(60), 8 + half);
        c.scroll_by(i64::MIN);
        // A row brings the end of the block before it, which the first lacks.
        assert_eq!(c.row_y(0) + half, v.y + over);
        // A history that fits stands at the bottom.
        c.focus.focused = Some(Control::Channel(1));
        c.activate(Control::Channel(1));
        c.snapshot(1, History::new(80).rows(0..1), false);
        assert_eq!(end - c.row_y(1), 8 + half);
    }
}

#[test]
fn arrivals_below_name_the_way_back_until_the_end_is_reached() {
    let mut c = scene();
    let h = History::new(80);
    c.snapshot(0, h.rows(0..60), false);
    assert!(c.at_bottom() && c.latest_rect().is_none() && !c.missed());
    c.scroll_by(-1000);
    let bare = c.latest_rect().unwrap();
    assert_eq!((bare.width, bare.height), (34, 34));
    let v = c.geometry.viewport;
    assert_eq!(bare.y + 34 + 10, v.y + v.height as i32);
    let first = c.room().timeline.visible().start;
    let y = c.room().timeline.row_y(first);
    c.snapshot(0, h.rows(0..61), false);
    assert!(c.missed());
    assert_eq!(c.room().timeline.row_y(first), y);
    let pill = c.latest_rect().unwrap();
    assert_eq!(pill.height, 30);
    assert_eq!(pill.width, jump_face().width(web!("message.unread")) + 42);
    c.draw(&mut Surface::new(1280, 800));
    click(&mut c, pill.x + 20, pill.y + 15);
    assert!(c.at_bottom() && !c.missed() && c.latest_rect().is_none());
    // Within reach of the end a new message is followed, and nothing else
    // that changes is.
    c.scroll_by(-40);
    assert!(c.latest_rect().is_none());
    c.snapshot(0, h.rows(0..61), true);
    assert_eq!(c.below(), 40);
    c.snapshot(0, h.rows(0..62), false);
    assert!(c.room().following());
    assert!(!c.missed());
    // Scrolling down by hand clears it as well.
    c.scroll_by(-1000);
    c.snapshot(0, h.rows(0..63), false);
    assert!(c.missed());
    c.scroll_by(i64::MAX);
    assert!(!c.missed());
    // An older page or a deleted newest message is not an arrival.
    c.scroll_by(-1000);
    c.snapshot(0, h.rows(0..62), false);
    c.snapshot(0, h.rows(0..62), true);
    assert!(!c.missed());
    // Another channel opens at its end, which is not an arrival either.
    c.focus.focused = Some(Control::Channel(1));
    c.activate(Control::Channel(1));
    c.snapshot(1, h.rows(0..80), false);
    assert!(c.at_bottom() && !c.missed());
}

#[test]
fn the_way_back_is_a_control_named_for_what_it_does() {
    let mut c = scene();
    let h = History::new(60);
    c.snapshot(0, h.rows(0..60), false);
    c.scroll_by(-1000);
    let r = c.latest_rect().unwrap();
    assert!(c.controls().contains(&(Control::Latest, r)));
    c.event(Event::Move(r.x + 5, r.y + 5), 0);
    assert_eq!(c.focus.hovered, Some(Control::Latest));
    c.focus.focused = Some(Control::Latest);
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.at_bottom());
    assert_eq!(c.focus.focused, None, "it went with the button");
}

#[test]
fn the_words_in_view_stay_while_the_lines_over_them_change() {
    let mut c = scene();
    let h = History::new(120);
    // The first message carries the older-history button and the day.
    c.snapshot(0, h.rows(60..120), true);
    c.scroll_by(i64::MIN);
    for from in [30, 0] {
        let y = words(&c, 0);
        c.snapshot(0, h.rows(from..120), from > 0);
        assert_eq!(words(&c, 30), y);
        c.scroll_by(i64::MIN);
    }
    // The unread line comes and goes over the message at the top.
    c.scroll_by(1500);
    let first = c.room().timeline.visible().start;
    let y = words(&c, first);
    for mark in [Some(first - 1), Some(first), None] {
        c.unread_from(0, mark.map(|i| i.to_string()));
        c.snapshot(0, h.rows(0..120), false);
        assert_eq!(line(&c).is_some(), mark.is_some());
        assert_eq!(words(&c, first), y);
    }
    // Everything in view and the messages next to it go at once.
    let left = c.room().timeline.max_offset() - offset(&c);
    let seen = c.room().timeline.visible();
    c.snapshot(
        0,
        h.rows(0..seen.start - 1).chain(h.rows(seen.end + 1..120)),
        false,
    );
    assert_eq!(c.room().timeline.max_offset() - offset(&c), left);
}

#[test]
fn a_page_with_nothing_in_common_opens_at_its_end() {
    let mut c = scene();
    let h = History::new(120);
    c.snapshot(0, h.rows(0..60), false);
    c.scroll_by(-1000);
    c.snapshot(0, h.rows(60..120), false);
    assert_eq!(c.below(), 0);
    assert!(!c.missed());
}

/// Ticks a scene as its window would, until it lands.
fn glide(c: &mut ChatScene, from: u64) -> u64 {
    (from..from + 3000)
        .step_by(10)
        .find(|&t| !c.smooth_tick(t))
        .expect("the glide lands")
}

#[test]
fn the_way_back_glides_to_an_end_that_moves() {
    let mut c = scene();
    let h = History::new(80);
    c.snapshot(0, h.rows(0..60), false);
    c.scroll_by(-900);
    smooth_scrolling(true);
    c.catch_up();
    assert_eq!(c.below(), 900);
    // 900 px take 30 frames of the browser's clock.
    c.smooth_tick(0);
    assert!(c.smooth_tick(250));
    let left = c.below();
    assert!((1..200).contains(&left), "{left}");
    // What arrives meanwhile is where it goes, and it sets off anew.
    c.snapshot(0, h.rows(0..70), false);
    assert!(c.below() > left);
    assert!(glide(&mut c, 260) > 500);
    assert_eq!(c.below(), 0);
    // The reader's own scroll takes over where the glide has got to.
    c.scroll_by(-900);
    c.catch_up();
    c.smooth_tick(2000);
    c.smooth_tick(2100);
    let at = offset(&c);
    let v = c.geometry.viewport;
    c.event(Event::Move(v.x + 100, v.y + 100), 2100);
    c.event(Event::Scroll(-10), 2100);
    assert!(!c.smooth_tick(2200));
    assert_eq!(offset(&c), at - 10);
    // Reduced motion lands at once.
    c.images.reduce = true;
    c.catch_up();
    assert_eq!(c.below(), 0);
    smooth_scrolling(false);
}

#[test]
fn jumps_centre_the_block_and_wash_it_until_it_fades() {
    let mut c = scene();
    let mut people = (0..60).map(|i| ["u0", "u1"][i % 2]).collect::<Vec<_>>();
    (people[21], people[22]) = ("u0", "u2");
    let h = History::by(&people);
    c.snapshot(0, h.rows(0..60), false);
    assert!(c.room().messages[21].grouped);
    c.jump_to(0, "21".into());
    let style = c.appearance.style;
    let t = &c.room().timeline;
    let top = t.row_y(20) + i64::from(c.room().messages[20].day_inset(style));
    let height = t.row_y(22) + i64::from(style.block) - top;
    let view = i64::from(c.geometry.viewport.height);
    assert!((top - (view - height) / 2).abs() <= 1);
    assert_eq!(c.flash(20), Some("20"));
    assert_eq!(c.flash(21), Some("20"));
    assert!(c.flash(19).is_none() && c.flash(22).is_none());
    // The wash holds for 840 ms from the first frame that shows it.
    let mut s = Surface::new(1280, 800);
    let mut wash = |c: &mut ChatScene, now| {
        c.tick(now);
        s.frame(now, Reduce::Off);
        let alpha = c.wash(&mut s).map_or(0, |(_, ink)| ink.a);
        (alpha, s.next_frame())
    };
    let (full, _) = wash(&mut c, 1000);
    assert!(full > 0);
    assert_eq!(wash(&mut c, 1800), (full, Some(1840)));
    let (fading, _) = wash(&mut c, 1900);
    assert!((1..full).contains(&fading));
    assert_eq!(wash(&mut c, 2200), (0, None));
    assert!(c.flash(20).is_none());
    // Reduced motion: the jump lands without the wash.
    c.images.reduce = true;
    c.jump_to(0, "5".into());
    assert!(c.flash(5).is_none());
    assert!(c.room().timeline.visible().contains(&5));
    // Nothing older to load.
    c.jump_to(0, "missing".into());
    assert_eq!(c.live.as_ref().unwrap().notice, outside());
}

#[test]
fn jumps_load_older_pages_and_are_dropped_when_the_channel_changes() {
    let mut c = scene();
    let h = History::new(80);
    c.snapshot(0, h.rows(40..80), true);
    assert!(c.next_history_page().is_none());
    c.jump_to(0, "10".into());
    let (_, first) = c.next_history_page().unwrap();
    assert_ne!(first & PAGE_TOKEN, 0);
    c.snapshot(0, h.rows(20..80), true);
    c.lookup_result(0, first, ResultView::Done);
    let (_, second) = c.next_history_page().unwrap();
    c.snapshot(0, h.rows(0..80), false);
    assert!(c.flash(10).is_some());
    c.lookup_result(0, second, ResultView::Done);
    assert!(c.next_history_page().is_none());
    assert!(c.live.as_ref().unwrap().notice.is_empty());

    let mut c = scene();
    c.snapshot(0, h.rows(40..80), true);
    c.jump_to(0, "10".into());
    let (_, stale) = c.next_history_page().unwrap();
    c.focus.focused = Some(Control::Channel(1));
    c.activate(Control::Channel(1));
    assert_eq!(c.take_action(), Some(Action::Select(1)));
    c.lookup_result(0, stale, ResultView::Done);
    c.snapshot(1, h.rows(0..80), false);
    assert!(c.flash(10).is_none() && c.at_bottom());
    assert!(c.live.as_ref().unwrap().notice.is_empty());
    // A jump into another channel waits for its history.
    c.jump_to(0, "50".into());
    assert_eq!(c.take_action(), Some(Action::Select(0)));
    c.snapshot(0, h.rows(40..80), false);
    assert!(c.flash(10).is_some());
}

#[test]
fn older_history_is_asked_for_near_the_top_once_per_oldest_message() {
    let mut c = scene();
    let h = History::new(120);
    c.snapshot(0, h.rows(60..120), true);
    assert!(c.next_history_page().is_none());
    c.scroll_by(i64::MIN);
    let (_, page) = c.next_history_page().unwrap();
    assert!(c.loading_older());
    c.scroll_by(10);
    assert!(c.next_history_page().is_none());
    c.lookup_result(0, page, ResultView::Error("Brak starszych wiadomości."));
    assert!(!c.loading_older() && c.next_history_page().is_none());
    // Coming back into the margin asks again.
    c.scroll_by(i64::MAX);
    c.scroll_by(i64::MIN);
    let (_, page) = c.next_history_page().unwrap();
    // The page lands above without moving what the reader sees.
    let first = c.room().timeline.visible().start;
    let y = words(&c, first);
    c.snapshot(0, h.rows(30..120), true);
    assert_eq!(words(&c, first + 30), y);
    c.lookup_result(0, page, ResultView::Done);
    assert!(c.next_history_page().is_none());
    // At the top the margin asks; once that page failed, the button over
    // the first message asks again without leaving the top first.
    c.scroll_by(i64::MIN);
    let (_, page) = c.next_history_page().unwrap();
    c.lookup_result(0, page, ResultView::Error("Brak starszych wiadomości."));
    assert!(c.next_history_page().is_none());
    let older = c.older_rect().unwrap();
    click(&mut c, older.x + 5, older.y + 5);
    let (_, page) = c.next_history_page().unwrap();
    c.snapshot(0, h.rows(0..120), false);
    c.lookup_result(0, page, ResultView::Done);
    // The start of the channel: nothing more is asked for and the button goes.
    c.scroll_by(i64::MAX);
    c.scroll_by(i64::MIN);
    assert!(c.next_history_page().is_none());
    assert!(!c.controls().iter().any(|p| p.0 == Control::Older));
}

#[test]
fn reply_line_goes_to_the_message_it_answers() {
    let mut c = scene();
    let h = History::new(34);
    let wire = std::sync::Arc::new(stellarr_client::Message {
        id: "33".into(),
        content: "Odpowiedź".into(),
        reply_to: Some(stellarr_client::Quote {
            id: "5".into(),
            author_name: "u1".into(),
            preview: "Cześć".into(),
        }),
        ..Default::default()
    });
    c.snapshot(
        0,
        h.rows(0..33).chain([Message {
            raw: Some(&wire),
            content: "Odpowiedź",
            reply: Some("Cześć"),
            ..h.message(33)
        }]),
        false,
    );
    let row = &c.room().messages[33];
    let y = c.row_y(33) + row.head_top(c.appearance.style) as i32 + 12;
    let x = c.geometry.viewport.x + c.geometry.padding() + 70;
    // Beside its words the line leads nowhere.
    click(&mut c, x + 300, y);
    assert!(c.flash(5).is_none());
    // On them it lights, though the pointer stays on the same row.
    let mut s = Surface::new(c.geometry.w, c.geometry.h);
    c.draw(&mut s);
    assert_eq!(c.cursor(), Cursor::Default);
    assert!(c.event(Event::Move(x, y), 0));
    c.draw(&mut s);
    assert!(!c.event(Event::Move(x + 1, y), 0));
    assert_eq!(c.cursor(), Cursor::Pointer);
    click(&mut c, x, y);
    assert!(c.flash(5).is_some());
    assert!(c.room().timeline.visible().contains(&5));
}

#[test]
#[ignore = "writes synthetic reading previews to STELLARR_PREVIEW_DIR"]
fn preview_reading() {
    use std::io::Write;
    let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
    let h = History::new(61);
    for (w, ht) in [(420, 720), (1280, 800)] {
        let mut c = scene();
        c.resize(w, ht);
        c.unread_from(0, Some("52".into()));
        c.snapshot(0, h.rows(0..60), false);
        c.scroll_by(-260);
        c.snapshot(0, h.rows(0..61), false);
        let mut shots = vec![("unread", Surface::new(w, ht))];
        c.draw(&mut shots[0].1);
        c.jump_to(0, "40".into());
        shots.push(("jump", Surface::new(w, ht)));
        shots[1].1.frame(0, Reduce::Off);
        c.draw(&mut shots[1].1);
        for (name, surface) in shots {
            let mut out = std::io::BufWriter::new(
                std::fs::File::create(dir.join(format!("reading-{name}-{w}.ppm"))).unwrap(),
            );
            write!(out, "P6\n{w} {ht}\n255\n").unwrap();
            for p in surface.pixels().as_chunks::<4>().0 {
                out.write_all(&p[..3]).unwrap()
            }
        }
    }
}
