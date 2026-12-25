use super::super::tests::{ADMIN, MEMBER, opened};
use super::*;
use stellarr_client::from_json;

fn room(id: &str) -> Sort {
    Sort::Room(id.into())
}
fn section(id: &str) -> Sort {
    Sort::Section(id.into())
}
/// Two loose text channels, a section with a voice channel listed before its
/// text one, and an empty section.
fn sortable(s: &mut ChatScene) {
    let c = s.sheet.context.as_mut().unwrap();
    c.menu.channels = from_json(
        r#"[{"id":"c1","name":"ogólny","topic":"","kind":"text"},
            {"id":"c3","name":"memy","topic":"","kind":"text"},
            {"sectionId":"g1","id":"c2","name":"Przy ognisku","topic":"","kind":"voice"},
            {"sectionId":"g1","id":"c5","name":"czat","topic":"","kind":"text"}]"#,
    );
    c.menu.sections = from_json(r#"[{"id":"g1","name":"Głosowe"},{"id":"g2","name":"Gry"}]"#);
}
fn order_of(s: &ChatScene) -> Arc<Layout> {
    Arc::new(shown(s.sheet.context.as_ref().unwrap()))
}
/// What the pane lists, from top to bottom.
fn listed(s: &ChatScene) -> Vec<Sort> {
    s.sheet_frame().sorts.into_iter().map(|(_, k)| k).collect()
}
fn place(s: &ChatScene, sort: &Sort) -> Rect {
    let f = s.sheet_frame();
    f.sorts.iter().find(|(_, k)| k == sort).unwrap().0
}
/// Holds a handle with the pointer so that its row would land right over the
/// row `to`, or right under it.
fn hold(s: &mut ChatScene, from: &Sort, to: &Sort, under: bool) {
    let grip = Hit::Grip(from.clone());
    let (g, _) = s.sheet_frame().rect(&grip).expect("handle on screen");
    let (own, to) = (place(s, from), place(s, to));
    let edge = to.y + if under { to.height as i32 } else { 0 };
    // Taken out, it leaves its own room to what is under it.
    let lands = edge - if edge > own.y { own.height as i32 } else { 0 };
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(g.x + 80, g.y + 6 + lands - own.y), 0);
}
fn carry(s: &mut ChatScene, from: &Sort, to: &Sort, under: bool) {
    hold(s, from, to, under);
    s.event(Event::Up, 0);
}
/// Which channel or section the app is asked to move, and where to.
fn moved(s: &mut ChatScene) -> Option<(usize, Target)> {
    match s.take_action() {
        Some(Action::Chat(0, Op::Admin(Request::Order(Some(change))))) => {
            Some((change.index, change.target))
        }
        None => None,
        other => panic!("unexpected {other:?}"),
    }
}
/// The server answers a move with the order the sheet already shows.
fn answer(s: &mut ChatScene) {
    let order = order_of(s);
    s.chat_result(0, ResultView::Admin(Panel::Order(order)));
    assert!(s.sheet.queue.is_empty());
}
fn key(s: &mut ChatScene, keys: &[Key]) {
    for key in keys {
        s.event(Event::Key(*key), 0);
    }
}
fn space(s: &mut ChatScene) {
    s.event(Event::Text(" ".into()), 0);
}

/// Chrome's places at 1280 by 800, for a server with these first channels.
#[test]
fn rows_stand_as_in_the_browser() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Channels);
    let c = s.sheet.context.as_mut().unwrap();
    c.menu.channels = from_json(
        r#"[{"id":"a","name":"ogólny","topic":"","kind":"text"},
            {"id":"b","name":"rozmowa","topic":"","kind":"voice"},
            {"sectionId":"g1","id":"c","name":"announcements","topic":"","kind":"text"},
            {"sectionId":"g1","id":"d","name":"qa-markdown","topic":"","kind":"text"},
            {"sectionId":"g2","id":"e","name":"backend-rust","topic":"","kind":"text"},
            {"sectionId":"g2","id":"f","name":"frontend-vite","topic":"","kind":"text"}]"#,
    );
    c.menu.sections =
        from_json(r#"[{"id":"g1","name":"Information"},{"id":"g2","name":"Engineering"}]"#);
    let f = s.sheet_frame();
    let tops: Vec<_> = f.sorts.iter().map(|(r, _)| r.y).collect();
    assert_eq!(tops, [186, 256, 327, 399, 470, 545, 617, 688]);
    let grip = |sort: Sort| f.rect(&Hit::Grip(sort)).unwrap().0;
    let (loose, held) = (grip(room("a")), grip(room("c")));
    assert_eq!((loose.x, held.x, grip(section("g1")).x), (388, 412, 388));
    let (edit, _) = f.rect(&Hit::Act(Act::EditChannel("a".into()))).unwrap();
    assert_eq!((edit.y, edit.x + edit.width as i32), (205, 1130));
    // What a button says takes the nearest pixel of its own: in Chrome it is
    // drawn at 213, 283, 355, 427, 497, 573, 645 and 715.
    let mut paper = Surface::new(1280, 800);
    let mut label = |hit: Hit| {
        let (r, _) = f.rect(&hit).unwrap();
        let part = f.paint.iter().find_map(|p| match p {
            Paint::Own(at, part) if *at == r => Some(part),
            _ => None,
        });
        part.unwrap().draw(&s, &mut paper, r, State::default());
        let row = |y: i32| {
            let from = 4 * (1280 * y as usize + r.x as usize + 8);
            &paper.pixels()[from..from + 4 * (r.width as usize - 16)]
        };
        let blank = row(r.y + 2).to_vec();
        (r.y + 2..).find(|y| row(*y) != blank).unwrap()
    };
    let rooms = ["a", "b", "c", "d", "e", "f"];
    let tops = rooms.map(|id| label(Hit::Act(Act::EditChannel(id.into()))));
    let from_first = tops.map(|y| y - tops[0]);
    assert_eq!(from_first, [0, 70, 214, 284, 432, 502]);
}

#[test]
fn a_dropped_row_takes_the_nearest_place_of_its_kind() {
    let mut s = opened(1280, 1000, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    // Each group lists its text channels before its voice ones, as the rail.
    let [c1, c2, c3, c5] = ["c1", "c2", "c3", "c5"].map(room);
    let (g1, g2) = (section("g1"), section("g2"));
    let rows = [&c1, &c3, &g1, &c5, &c2, &g2].map(Clone::clone);
    assert_eq!(listed(&s), rows);

    carry(&mut s, &c3, &c1, false);
    let before = |other| Target::Beside {
        other,
        after: false,
    };
    assert_eq!(moved(&mut s), Some((1, before(0))));
    // It is there before the server says so.
    assert_eq!(listed(&s)[..2], [c3.clone(), c1.clone()]);
    answer(&mut s);

    // Into a section that has no channel yet, and out of one.
    carry(&mut s, &c1, &g2, true);
    assert_eq!(moved(&mut s), Some((1, Target::Section(Some("g2".into())))));
    answer(&mut s);
    let rows = [&c3, &g1, &c5, &c2, &g2, &c1].map(Clone::clone);
    assert_eq!(listed(&s), rows);
    carry(&mut s, &c5, &c3, true);
    let after = Target::Beside {
        other: 0,
        after: true,
    };
    assert_eq!(moved(&mut s), Some((2, after)));
    assert_eq!(listed(&s)[..2], [c3.clone(), c5.clone()]);
    answer(&mut s);
    // A voice channel stays under the text ones wherever it is held.
    carry(&mut s, &c2, &c3, false);
    assert_eq!(moved(&mut s).unwrap().1, Target::Section(None));
    assert_eq!(listed(&s)[..3], [c3.clone(), c5.clone(), c2.clone()]);
    answer(&mut s);
    // A section moves with its channels.
    carry(&mut s, &g2, &g1, false);
    let first = Target::SectionBeside {
        other: 0,
        after: false,
    };
    assert_eq!(moved(&mut s), Some((1, first)));
    assert_eq!(listed(&s)[3..], [g2.clone(), c1.clone(), g1.clone()]);
    answer(&mut s);

    // Nothing goes out for a drop where the row already is, a click on a
    // handle, or a drag called off.
    carry(&mut s, &c3, &c3, false);
    assert_eq!(moved(&mut s), None);
    let (g, _) = s.sheet_frame().rect(&Hit::Grip(c3.clone())).unwrap();
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Down, 0);
    s.event(Event::Up, 0);
    assert_eq!(moved(&mut s), None);
    hold(&mut s, &c3, &g1, true);
    assert!(s.carries());
    key(&mut s, &[Key::Escape]);
    assert!(s.sheet.open && s.sheet.drag.is_none());
    s.event(Event::Up, 0);
    assert_eq!(moved(&mut s), None);
    // A finger lifts it by holding still, before it moves.
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Lift, 0);
    assert!(s.carries());
    s.event(Event::Leave, 0);
    s.event(Event::Up, 0);
    assert!(!s.carries() && moved(&mut s).is_none());
}

#[test]
fn the_rest_makes_room_and_what_is_let_go_slides_home() {
    let mut s = opened(1280, 1000, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    let (c1, c3, g1) = (room("c1"), room("c3"), section("g1"));
    let (first, second) = (place(&s, &c1), place(&s, &c3));
    hold(&mut s, &c1, &c3, true);
    let f = s.sheet_frame();
    let lift = s.channel_lift(&f).unwrap();
    let top = f.tree.unwrap().y;
    let by = |r: Rect| lift.moves(r.y - top);
    assert_eq!(by(second), -(first.height as i32));
    assert_eq!(by(place(&s, &g1)), 0);
    assert_eq!(by(first), second.height as i32);
    s.event(Event::Up, 5);
    assert_eq!(listed(&s)[..2], [c3, c1.clone()]);

    // Let go beside its place, it has the rest of the way to slide.
    let own = place(&s, &c1);
    let (g, _) = s.sheet_frame().rect(&Hit::Grip(c1.clone())).unwrap();
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(g.x + 6, g.y + 6 - 20), 0);
    s.event(Event::Up, 7);
    let settling = s.sheet.settling.as_ref().unwrap();
    assert_eq!((&settling.sort, settling.from, settling.at), (&c1, -20, 7));
    assert_eq!(place(&s, &c1), own);
}

#[test]
fn the_keyboard_carries_channels_and_sections() {
    let mut s = opened(1280, 1000, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    s.sheet.focus = Some(Hit::Grip(room("c1")));
    let tree = crate::accessibility::Snapshot::new(1., None, Some(&s));
    let grip = tree.items.iter().find(|i| i.focused).unwrap();
    let kind = Some(web!("shell.reorderHandle"));
    assert_eq!(grip.node.role_description(), kind);
    // Enter is a button's, and lifts nothing.
    key(&mut s, &[Key::Enter]);
    assert!(s.sheet.drag.is_none());
    space(&mut s);
    let told = |form, position: &str, group: &str| {
        let words = [
            ("name", "ogólny"),
            ("position", position),
            ("count", "2"),
            ("group", group),
        ];
        language::filled(form, &words)
    };
    let loose = web!("srv.channels.loose");
    let lifted = told(web_form!("shell.reorderLifted"), "1", loose);
    assert_eq!(s.sheet.told, lifted);
    // Past #memy, then into the next section before #czat.
    key(&mut s, &[Key::Down]);
    let past = told(web_form!("shell.reorderMoved"), "2", loose);
    assert_eq!(s.sheet.told, past);
    key(&mut s, &[Key::Down, Key::Enter]);
    let dropped = told(web_form!("shell.reorderDropped"), "1", "Głosowe");
    assert_eq!(s.sheet.told, dropped);
    let czat = Target::Beside {
        other: 3,
        after: false,
    };
    assert_eq!(moved(&mut s), Some((0, czat)));
    answer(&mut s);
    // Down to the empty section, then it is put back.
    let before = listed(&s);
    space(&mut s);
    key(&mut s, &[Key::Down; 4]);
    key(&mut s, &[Key::Escape]);
    assert_eq!(s.sheet.told, web!("shell.reorderCancelled"));
    assert!(s.sheet.open && s.sheet.drag.is_none());
    assert_eq!(moved(&mut s), None);
    assert_eq!(listed(&s), before);
    space(&mut s);
    key(&mut s, &[Key::Down; 4]);
    space(&mut s);
    assert_eq!(moved(&mut s).unwrap().1, Target::Section(Some("g2".into())));
    answer(&mut s);
    // Sections step past each other, and Tab leaves one carried.
    s.sheet.focus = Some(Hit::Grip(section("g2")));
    space(&mut s);
    key(&mut s, &[Key::Up]);
    s.event(Event::Tab { reverse: false }, 0);
    assert_eq!(moved(&mut s), None);
    space(&mut s);
    let first = Target::SectionBeside {
        other: 0,
        after: false,
    };
    assert_eq!(moved(&mut s), Some((1, first)));
    assert_eq!(s.sheet.focus, Some(Hit::Grip(section("g2"))));
}

#[test]
fn moves_queue_and_a_failed_one_reads_the_order_again() {
    let mut s = opened(1280, 1000, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    carry(&mut s, &room("c3"), &room("c1"), false);
    assert!(moved(&mut s).is_some());
    let first = order_of(&s);
    carry(&mut s, &room("c5"), &room("c1"), true);
    assert!(moved(&mut s).is_some());
    let both = order_of(&s);
    // The answer to the first move leaves the second where it is.
    s.chat_result(0, ResultView::Admin(Panel::Order(first)));
    assert_eq!(order_of(&s), both);
    s.chat_result(
        0,
        ResultView::Error("Lista kanałów zmieniła się. Sprawdź ponownie kolejność."),
    );
    assert_eq!(s.sheet.error, web!("srv.channels.moveFailed"));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Admin(Request::Sheet)))
    ));
}

#[test]
fn what_is_carried_drops_when_the_list_or_the_right_to_sort_goes() {
    let mut s = opened(1280, 1000, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    let (c1, c3) = (room("c1"), room("c3"));
    hold(&mut s, &c3, &c1, false);
    // Someone deletes #memy while it is carried.
    let mut order = (*order_of(&s)).clone();
    order.rooms.retain(|r| r.id != "c3");
    s.order_read(Arc::new(order));
    assert!(s.sheet.drag.is_none());
    s.event(Event::Up, 0);
    assert_eq!(moved(&mut s), None);

    sortable(&mut s);
    hold(&mut s, &c3, &c1, false);
    // Channel management is taken away while it is carried.
    s.composer_permissions(MEMBER.iter().map(|p| (*p).to_owned()).collect());
    s.event(Event::Up, 0);
    assert!(!s.sheet.open);
    assert!(s.take_action().is_none());
}

#[test]
fn a_carried_row_scrolls_the_column_at_its_edges() {
    let mut s = opened(1280, 420, ADMIN, "owner", Pane::Channels);
    sortable(&mut s);
    let f = s.sheet_frame();
    assert!(f.max > 0, "the pane overflows the window");
    let bottom = f.body.y + f.body.height as i32;
    let (g, _) = f.rect(&Hit::Grip(room("c1"))).expect("handle on screen");
    s.event(Event::Move(g.x + 6, g.y + 6), 0);
    s.event(Event::Down, 0);
    // Held at the bottom edge, the column follows frame by frame to its end.
    s.event(Event::Move(g.x + 80, bottom - 2), 0);
    assert!(s.sheet_tick(1000), "the first frame only starts");
    assert_eq!(s.sheet.scroll, 0);
    assert!(s.sheet_tick(1016));
    let first = s.sheet.scroll;
    assert!(first > 0 && first <= 14);
    let mut now = 1016;
    while s.sheet_tick(now + 16) {
        now += 16;
    }
    assert_eq!(s.sheet.scroll, f.max);
    // Away from the edges it stays; at the top it goes back.
    let middle = f.body.y + f.body.height as i32 / 2;
    s.event(Event::Move(g.x + 80, middle), 0);
    assert!(!s.sheet_tick(now + 32));
    assert_eq!(s.sheet.scroll, f.max);
    s.event(Event::Move(g.x + 80, f.body.y + 1), 0);
    s.sheet_tick(now + 48);
    s.sheet_tick(now + 64);
    assert!(s.sheet.scroll < f.max);
    key(&mut s, &[Key::Escape]);
    assert!(s.sheet.drag.is_none() && !s.sheet_tick(now + 80));
    // Carried by the keyboard it scrolls as far as its place needs, and
    // never on its own.
    s.sheet.scroll = 0;
    s.sheet.focus = Some(Hit::Grip(room("c1")));
    space(&mut s);
    s.pointer = Some((g.x + 80, bottom - 2));
    assert!(!s.sheet_tick(now + 96));
    assert_eq!(s.sheet.scroll, 0);
    key(&mut s, &[Key::Down; 4]);
    let f = s.sheet_frame();
    let lift = s.channel_lift(&f).unwrap();
    let end = f.tree.unwrap().y + lift.top + lift.tall();
    assert_eq!(end, bottom);
}

/// The foot's note keeps 240 px beside its buttons and goes over them where
/// it would not.
#[test]
fn a_foot_breaks_as_in_the_browser() {
    let foot = |w| {
        let s = opened(w, 800, ADMIN, "owner", Pane::Channels);
        let f = s.sheet_frame();
        let at = |act| f.rect(&Hit::Act(act)).unwrap().0;
        let (one, other) = (at(Act::NewSection), at(Act::NewChannel("text")));
        assert_eq!(one.y, other.y);
        assert_eq!(one.x + one.width as i32 + 16, other.x);
        let list = f.tree.unwrap();
        assert_eq!(other.x + other.width as i32, list.x + list.width as i32);
        one.y - list.y - list.height as i32
    };
    // Two lines of the note beside them, or four over them.
    assert!((14..20).contains(&foot(1280)));
    assert!(foot(420) >= 14 + 2 * 18 + 16);
}
