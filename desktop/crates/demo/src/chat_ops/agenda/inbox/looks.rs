//! The card's measures on the web, and what a press does while it waits.
use super::tests::{marked, notice, open, page, press, settled};
use super::*;

fn scene(w: u32, h: u32) -> ChatScene {
    ChatScene::connected(w, h, "S".into(), "Me".into(), vec!["general".into()])
}
fn rect(c: &ChatScene, spot: Spot) -> Rect {
    c.inbox_layout().unwrap().rect(spot).unwrap()
}
fn sent(c: &mut ChatScene) -> Option<Request> {
    match c.take_action()? {
        Action::Chat(_, Op::Agenda(request)) => Some(request),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_notice_stands_as_tall_as_on_the_web() {
    let mut c = scene(1280, 800);
    let items = vec![
        notice("a", 2, false, Some("channel")),
        notice("b", 1, true, None),
    ];
    open(&mut c, items, 1, None);
    let l = c.inbox_layout().unwrap();
    let (first, last) = (l.rows[0].frame, l.rows[1].frame);
    // 11 + 17.55 + 3 + 18 + 7 + 24 + 12 and its line; the last one has none
    // and its foot is a line of 11 px text.
    assert_eq!((first.height, last.height), (94, 83));
    assert_eq!(first.y - l.frame.y, 49 + 43);
    assert_eq!((l.frame.width, l.frame.height), (390, 49 + 220));
    let tick = l.rect(Spot::Tick(0)).unwrap();
    let bin = l.rect(Spot::Trash(0)).unwrap();
    assert_eq!((tick.x - first.x, tick.y - first.y), (324, 8));
    assert_eq!((bin.x - tick.x, bin.width), (28, 26));
    assert!(l.rect(Spot::Tick(1)).is_none());
    // The pill stands beside the source and the time.
    let chip = &l.rows[0].chip.as_ref().unwrap().rect;
    assert_eq!(chip.height, 24);
    assert_eq!(chip.x, snap(l.pen(15 + 8) + l.rows[0].meta.wide));
    c.draw(&mut Surface::new(1280, 800));
}

/// Chrome's places beside the bell of the friends' header, which stands a
/// quarter of a pixel under a whole one.
#[test]
fn the_inbox_adds_its_rows_and_words_up_in_parts_of_a_pixel() {
    let mut c = scene(1280, 800);
    c.open_social();
    let rows = (0..10).map(|i| {
        let mut n = notice("a", 20 - i, false, Some("channel"));
        let from = n.source.as_mut().unwrap();
        (from.package_name, from.module_name) = ("Stellarr".into(), "Ola Kowalska".into());
        n
    });
    open(&mut c, rows.collect(), 10, None);
    let l = c.inbox_layout().unwrap();
    let near = |at: i32, web: f32| (at as f32 / 64. - web).abs() < 0.1;
    assert!(near(l.rest, -0.25), "{}", l.rest);
    // The time of a notice, 134.594 px into the card.
    let ago = l.rows[0].ago_pen(&l) - l.pen(0);
    assert!(near(ago, 134.594), "{ago}");
    // Nine rows of 93.547 px, and the tenth's title: 916.469.
    assert_eq!(snap(l.rows[9].body_at), 916);
    c.draw(&mut Surface::new(1280, 800));
}

#[test]
fn on_a_phone_mark_all_is_a_tick_in_a_taller_header() {
    let mut c = scene(420, 800);
    open(&mut c, vec![notice("a", 2, false, None)], 1, None);
    let l = c.inbox_layout().unwrap();
    let all = l.rect(Spot::MarkAll).unwrap();
    assert_eq!((l.head, all.width, all.height), (61, 44, 44));
    assert_eq!(l.rect(Spot::Close).unwrap().y - l.frame.y, 14);
    c.draw(&mut Surface::new(420, 800));
    press(&mut c, Spot::MarkAll);
    assert_eq!(marked(&mut c).1, Request::ReadAll);
}

#[test]
fn what_does_not_fit_scrolls_under_the_header_and_beside_a_bar() {
    let mut c = scene(1280, 400);
    let items = (0..12).map(|i| notice(&format!("n{i}"), 20 - i, true, None));
    open(&mut c, items.collect(), 0, None);
    let l = c.inbox_layout().unwrap();
    let bar = l.bar.expect("it does not fit");
    assert_eq!((l.frame.y, l.frame.height, l.wide), (12, 376, 382));
    assert_eq!(bar.track().x, l.frame.x + 382);
    assert_eq!(l.rows[0].frame.width, 382);
    // The thumb is dragged to the end, and the tabs have gone under.
    let thumb = bar.thumb();
    for e in [
        Event::Move(thumb.x + 4, thumb.y + 2),
        Event::Down,
        Event::Move(thumb.x + 4, 900),
        Event::Up,
    ] {
        c.event(e, 0);
    }
    let l = c.inbox_layout().unwrap();
    let last = l.rows[11].frame;
    assert_eq!(
        last.y + last.height as i32,
        l.frame.y + l.frame.height as i32
    );
    let tab = l.rect(Spot::Tab(true)).unwrap();
    assert_ne!(l.hit(tab.x + 4, l.frame.y + 20), Some(Spot::Tab(true)));
    c.draw(&mut Surface::new(1280, 400));
    // Tab brings back what it goes to.
    c.event(Event::Tab { reverse: false }, 0);
    c.event(Event::Tab { reverse: false }, 0);
    let l = c.inbox_layout().unwrap();
    assert_eq!(c.inbox_ref().unwrap().focus, Some(Spot::Tab(false)));
    assert!(l.list.y <= l.rect(Spot::Tab(false)).unwrap().y);
}

#[test]
fn a_failed_read_says_so_and_reads_again() {
    let mut c = scene(1280, 800);
    c.open_notifications();
    assert_eq!(sent(&mut c), Some(Request::Inbox(None)));
    assert!(c.inbox_layout().unwrap().skeleton.is_some());
    c.chat_result(0, ResultView::Error("x"));
    let l = c.inbox_layout().unwrap();
    assert!(l.skeleton.is_none() && !l.error.is_empty());
    c.draw(&mut Surface::new(1280, 800));
    press(&mut c, Spot::Retry);
    assert_eq!(sent(&mut c), Some(Request::Inbox(None)));
    let l = c.inbox_layout().unwrap();
    assert!(l.skeleton.is_some() && l.error.is_empty());
    let found = page(vec![notice("a", 1, true, None)], 0, None);
    c.chat_result(0, ResultView::Agenda(View::Inbox(found)));
    // From here on the inbox opens with its rows and asks for nothing.
    c.event(Event::Key(Key::Escape), 0);
    c.open_notifications();
    assert!(c.take_action().is_none() && !c.tools.busy);
    assert_eq!(c.inbox_ref().unwrap().items.len(), 1);
}

/// As on the web, no press waits for the answer to the one before, and what
/// was asked for still counts once the card is closed.
#[test]
fn presses_go_out_at_once_and_count_after_the_card_closed() {
    let mut c = scene(1280, 800);
    let items = (0..3).map(|i| notice(&format!("n{i}"), 9 - i, false, None));
    open(&mut c, items.collect(), 3, None);
    press(&mut c, Spot::Tick(0));
    press(&mut c, Spot::Trash(1));
    press(&mut c, Spot::Trash(1));
    c.keep_notices();
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.inbox_open());
    let (first, read) = marked(&mut c);
    assert_eq!(read, Request::Read("n0".into()));
    let (second, bin) = marked(&mut c);
    assert_eq!(bin, Request::DeleteNotice("n1".into()));
    assert!(c.take_action().is_none());
    settled(&mut c, second, View::Changed("", Request::Inbox(None)));
    let done = notice("n0", 9, true, None);
    settled(&mut c, first, View::Notification(Box::new(done)));
    let kept = c.notices.as_ref().unwrap();
    assert_eq!((kept.items.len(), kept.unread_count), (2, 1));
    assert_eq!(c.inbox_unread, 1);
}

#[test]
fn a_refused_mark_says_so_and_changes_no_row() {
    let mut c = scene(1280, 800);
    open(&mut c, vec![notice("a", 1, false, None)], 1, None);
    press(&mut c, Spot::Tick(0));
    let (tag, _) = marked(&mut c);
    let refused = ResultView::Error("x");
    c.chat_result(0, ResultView::Tagged(tag, Box::new(refused)));
    let l = c.inbox_layout().unwrap();
    assert!(!l.error.is_empty() && l.rect(Spot::Retry).is_some());
    assert!(c.inbox_ref().unwrap().items[0].read_at.is_none());
    // The tick is the way to try again, too.
    press(&mut c, Spot::Tick(0));
    assert_eq!(marked(&mut c).1, Request::Read("a".into()));
}

/// What the break took the answer of goes out again at the next press, and
/// an answer that was only late still counts.
#[test]
fn a_mark_without_an_answer_goes_out_again_after_a_reconnect() {
    let mut c = scene(1280, 800);
    let items = (0..2).map(|i| notice(&format!("n{i}"), 9 - i, false, None));
    open(&mut c, items.collect(), 2, None);
    let read = Request::Read("n0".into());
    press(&mut c, Spot::Tick(0));
    let (lost, asked) = marked(&mut c);
    assert_eq!(asked, read);
    press(&mut c, Spot::Trash(1));
    let (late, _) = marked(&mut c);
    // Until then the same press waits for its answer.
    press(&mut c, Spot::Tick(0));
    assert!(c.take_action().is_none());
    c.invalidate(stellarr_client::live::Changes {
        inbox: true,
        account_queue: true,
        ..Default::default()
    });
    press(&mut c, Spot::Tick(0));
    let (again, asked) = marked(&mut c);
    assert!(asked == read && again != lost);
    press(&mut c, Spot::Tick(0));
    assert!(c.take_action().is_none());
    settled(&mut c, late, View::Changed("", Request::Inbox(None)));
    let done = notice("n0", 9, true, None);
    settled(&mut c, again, View::Notification(Box::new(done)));
    let inbox = c.inbox_ref().unwrap();
    assert_eq!((inbox.items.len(), inbox.unread), (1, 0));
    assert!(inbox.items[0].read_at.is_some());
}

/// Going to another server ends this one's requests, so the notice is
/// marked read first.
#[test]
fn an_event_elsewhere_opens_once_its_notice_is_on_its_way() {
    let mut c = scene(1280, 800);
    let mut there = notice("a", 1, false, Some("event"));
    there.target.as_mut().unwrap().server_index = Some(c.shell.server + 1);
    open(&mut c, vec![there], 1, None);
    press(&mut c, Spot::Row(0));
    assert_eq!(marked(&mut c).1, Request::Read("a".into()));
    let there = c.shell.server + 1;
    assert_eq!(c.take_action(), Some(Action::Server(there)));
}

#[test]
fn an_invitation_is_accepted_without_being_read_first() {
    let mut c = scene(1280, 800);
    let items = (0..2).map(|i| notice(&format!("n{i}"), 9 - i, false, Some("server-invite")));
    open(&mut c, items.collect(), 2, None);
    press(&mut c, Spot::Row(0));
    let joins = |a: Option<Action>| matches!(a, Some(Action::Chat(_, Op::Servers(_))));
    assert!(joins(c.take_action()));
    // While one is accepted, no other takes a press.
    press(&mut c, Spot::Row(1));
    let l = c.inbox_layout().unwrap();
    assert!(l.rows.iter().all(|r| r.chip.as_ref().unwrap().off));
    c.draw(&mut Surface::new(1280, 800));
    c.chat_result(0, ResultView::Error("x"));
    assert!(c.take_action().is_none());
    assert_eq!(c.tools.error, web!("notifications.inviteJoinFailed"));
    // Its own button is the way to try again.
    let l = c.inbox_layout().unwrap();
    assert!(l.rect(Spot::Retry).is_none() && l.refusal.is_some());
    press(&mut c, Spot::Row(0));
    assert!(joins(c.take_action()));
    assert!(rect(&c, Spot::Row(0)).height > 0);
}
