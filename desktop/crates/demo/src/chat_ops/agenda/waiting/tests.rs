use super::*;
use crate::accessibility::Snapshot;
use crate::language::{Locale, sign_in};
use stellarr_client::chat_ops::{ResultView, agenda::Destination};

const NOW: &str = "2026-11-26T12:00:00Z";
const TOMORROW: &str = "2026-11-27T08:00:00Z";
const LATER: &str = "2026-11-28T08:00:00Z";

fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}
fn row(id: &str, send_at: &str, channel: Option<usize>) -> Scheduled {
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
            channel_id: Some("c".into()),
            server_id: Some("s1".into()),
            elsewhere: false,
            channel_index: channel,
        },
    }
}
fn scene() -> ChatScene {
    ChatScene::connected(
        1280,
        800,
        "S".into(),
        "Me".into(),
        vec!["general".into(), "random".into()],
    )
}
fn show(c: &ChatScene) -> Option<Rect> {
    c.controls()
        .into_iter()
        .find(|p| p.0 == Control::ShowScheduled)
        .map(|p| p.1)
}

#[test]
fn the_bar_counts_what_waits_for_this_channel() {
    sign_in(Locale::Pl);
    let mut c = scene();
    // Read yet: no bar.
    assert_eq!(c.waiting_here(), None);
    let mut thread = row("t", TOMORROW, Some(0));
    thread.reply_to_message_id = Some("root".into());
    let mut failed = row("f", "2026-11-26T09:00:00Z", Some(0));
    failed.state = "failed".into();
    let mut direct = row("d", NOW, None);
    direct.target.kind = "conversation".into();
    direct.target.conversation_id = Some("dm".into());
    let mut away = row("e", NOW, None);
    away.target.elsewhere = true;
    c.take_scheduled(vec![
        row("a", LATER, Some(0)),
        thread,
        failed,
        row("x", NOW, Some(1)),
        direct,
        away,
    ]);
    // Pending ones only, the thread's reply among them, as the web's
    // channel place counts them.
    let w = c.waiting_here().unwrap();
    assert_eq!(
        w,
        Waiting {
            count: 2,
            next: Some(at(TOMORROW))
        }
    );
    let zone = TimeZone::get("Europe/Warsaw").unwrap();
    let place = web!("scheduled.bar.place.channel");
    assert_eq!(
        w.words(place, at(NOW), &zone),
        ("2 zaplanowane".into(), "na tym kanale, jutro o 9:00".into())
    );
    let one = Waiting {
        count: 1,
        next: None,
    };
    assert_eq!(
        one.words(web!("scheduled.bar.place.thread"), at(NOW), &zone),
        ("1 zaplanowana".into(), "w tym wątku".into())
    );
    let many = Waiting { count: 5, ..one };
    assert_eq!(many.words("", at(NOW), &zone).0, "5 zaplanowanych");
    sign_in(Locale::De);
    assert_eq!(one.words("", at(NOW), &zone).0, "1 geplante Nachricht");
    assert_eq!(many.words("", at(NOW), &zone).0, "5 geplante Nachrichten");
    sign_in(Locale::Pl);
    // Another channel has its own.
    c.active = 1;
    assert_eq!(c.waiting_here().map(|w| w.count), Some(1));
}

#[test]
fn the_bar_makes_room_over_the_field_and_goes_with_the_last() {
    let mut c = scene();
    let base = c.geometry.viewport.height;
    assert!(show(&c).is_none());
    c.take_scheduled(vec![row("a", TOMORROW, Some(0))]);
    assert_eq!(c.geometry.viewport.height, base - 35);
    let g = &c.geometry;
    let bar = frame(g.field);
    // On the box, inset as the web's margin, its last pixel over the border.
    assert_eq!((bar.x, bar.width), (g.field.x + 14, g.field.width - 28));
    assert_eq!(bar.y + bar.height as i32, g.field.y + 1);
    assert!(bar.y >= g.viewport.y + g.viewport.height as i32);
    let button = show(&c).unwrap();
    // Its line lies round what it holds.
    assert_eq!(button.x + button.width as i32, bar.x + bar.width as i32 - 7);
    assert_eq!((button.y, button.height), (bar.y + 4, 30));
    // A reply's bar stands over it, as the web stacks them.
    c.rooms[0].mode = Some(Mode::Reply("1".into(), "Ala · hej".into()));
    c.relayout();
    assert_eq!(c.geometry.viewport.height, base - 35 - 46);
    let cancel = c
        .controls()
        .into_iter()
        .find(|p| p.0 == Control::Cancel)
        .unwrap()
        .1;
    assert!(cancel.y + (cancel.height as i32) < frame(c.geometry.field).y);
    assert!(c.format_rects().iter().all(|(_, r)| r.y + 32 < cancel.y));
    // It is read after the reply's cancel, before the field's own.
    let order = crate::accessibility::reading_order(&c);
    let pair = [Control::Cancel, Control::ShowScheduled];
    assert!(order.windows(2).any(|w| w == pair));
    let list = c.controls();
    let place = |k| list.iter().position(|p| p.0 == k).unwrap();
    assert!(place(Control::ShowScheduled) < place(Control::Attach));
    // Sent or deleted elsewhere: the bar goes and the room comes back.
    c.take_scheduled(vec![]);
    assert_eq!(c.geometry.viewport.height, base - 46);
    assert!(show(&c).is_none());
    c.rooms[0].cancel();
    c.relayout();
    // What waits on another channel leaves this one's field alone.
    c.take_scheduled(vec![row("x", TOMORROW, Some(1))]);
    assert_eq!(c.geometry.viewport.height, base);
    assert!(show(&c).is_none());
}

#[test]
fn the_bars_clock_and_words_stand_inside_its_line() {
    let bar = Rect::new(100, 200, 400, 36);
    let mut s = Surface::recorder(800, 600);
    paint(
        &mut s,
        bar,
        show_button(bar),
        ("2 zaplanowane", "na tym kanale, jutro o 9:00"),
        false,
        false,
        LINE,
    );
    let at = |s: &Surface, color| -> Vec<Rect> {
        let own = s.commands().iter().filter(|c| c.color == color);
        own.map(|c| c.rect).collect()
    };
    let mut want = Surface::recorder(800, 600);
    stellarr_ui::icons::draw(&mut want, "clock", 113, 211, 15, LILAC);
    assert_eq!(at(&s, LILAC), at(&want, LILAC));
    let line = LineBox::centred(13, 201, 35);
    strong().draw(&mut want, 136, line, "2 zaplanowane", INK);
    assert_eq!(at(&s, INK), at(&want, INK));
}

#[test]
fn show_opens_the_channels_list() {
    sign_in(Locale::Pl);
    let mut c = scene();
    c.take_scheduled(vec![row("a", TOMORROW, Some(0))]);
    let tree = Snapshot::new(1., None, Some(&c));
    let item = tree
        .items
        .iter()
        .find(|i| i.node.label() == Some("Pokaż"))
        .expect("named for assistive technology");
    assert!(
        item.node
            .description()
            .is_some_and(|d| d.starts_with("1 zaplanowana na tym kanale, "))
    );
    let r = show(&c).unwrap();
    for e in [Event::Move(r.x + 3, r.y + 3), Event::Down, Event::Up] {
        c.event(e, 0);
    }
    assert!(c.tools.is_open());
    // The list shows the author's list at hand, read from nowhere; the bar
    // stays under it.
    assert!(c.take_action().is_none());
    assert_eq!(
        c.queue().map(|q| (q.loading, q.rows.len())),
        Some((false, 1))
    );
    assert!(c.waiting_here().is_some());
    // The hub's rows reach both.
    c.hear_scheduled(stellarr_client::live::Queued::Removed("a".into()));
    assert_eq!(c.queue().map(|q| q.rows.len()), Some(0));
    assert_eq!(c.waiting_here(), None);
}

#[test]
fn show_wears_its_ring_for_the_keyboard_and_not_under_the_list() {
    let mut c = scene();
    c.take_scheduled(vec![row("a", TOMORROW, Some(0))]);
    // The accent is the clock's and the ring's alone.
    let ringed = |c: &ChatScene| {
        let mut s = Surface::recorder(1280, 800);
        c.paint_waiting(&mut s, &c.controls());
        s.commands().iter().filter(|c| c.color == LILAC).count() > 1
    };
    let r = show(&c).unwrap();
    for e in [Event::Move(r.x + 3, r.y + 3), Event::Down] {
        c.event(e, 0);
    }
    assert_eq!(c.focus.focused, Some(Control::ShowScheduled));
    assert!(!ringed(&c), "a press");
    c.event(Event::Up, 0);
    assert!(c.tools.is_open() && !ringed(&c));
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.tools.is_open() && ringed(&c), "back from the list");
    c.event(Event::Key(Key::Enter), 0);
    assert!(c.tools.is_open() && !ringed(&c));
}

#[test]
fn a_message_that_did_not_go_out_is_found_in_the_inbox_tab() {
    use stellarr_client::chat_ops::agenda::Inbox;
    sign_in(Locale::Pl);
    let mut c = scene();
    let mut failed = row("f", "2026-11-26T09:00:00Z", Some(0));
    failed.state = "failed".into();
    c.take_scheduled(vec![failed]);
    // Nothing waits, so the field has no bar...
    assert_eq!(c.waiting_here(), None);
    assert!(show(&c).is_none());
    // ...and the inbox's tab counts and lists the failed one.
    c.open_notifications();
    c.take_action();
    c.chat_result(
        0,
        ResultView::Agenda(View::Inbox(Inbox {
            items: vec![],
            unread_count: 0,
            next_before_sequence: None,
        })),
    );
    let inbox = c.tools.agenda.as_deref().and_then(|s| s.inbox.as_deref());
    let inbox = inbox.expect("the inbox is open");
    assert_eq!(super::super::inbox::tabs(inbox, 0, 0)[1].2, Some(1));
    let listed = inbox.queue.as_ref().map(|q| q.rows[0].id.as_str());
    assert_eq!(listed, Some("f"));
}

#[test]
#[ignore = "writes preview images"]
fn preview_waiting_bar() {
    use std::io::Write;
    let Some(dir) = std::env::var_os("STELLARR_PREVIEW_DIR") else {
        return;
    };
    sign_in(Locale::Pl);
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
    let ahead = |days: i64| {
        let now = Timestamp::now().as_millisecond();
        Timestamp::from_millisecond(now + days * 86_400_000)
            .unwrap()
            .to_string()
    };
    let (soon, later) = (ahead(1), ahead(3));
    for (w, h) in [(1280, 800), (420, 760)] {
        let mut c = ChatScene::connected(w, h, "S".into(), "Me".into(), vec!["general".into()]);
        c.take_scheduled(vec![row("a", &soon, Some(0)), row("b", &later, Some(0))]);
        save(&c, "waiting");
        c.rooms[0].mode = Some(Mode::Reply("1".into(), "Ala · Kto bierze teleskop?".into()));
        c.relayout();
        c.focus.focused = Some(Control::ShowScheduled);
        save(&c, "waiting-reply");
    }
}
