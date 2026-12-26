use super::*;
use crate::chat_ops::ActivityLayer;
use stellarr_client::chat_ops::{Op, activities, servers::Request};
use stellarr_client::social::{Conversation, User};
use stellarr_ui::motion::Reduce;

fn scene() -> ChatScene {
    let mut s = ChatScene::connected(
        1280,
        800,
        "Test".into(),
        "Ja".into(),
        vec!["one".into(), "two".into()],
    );
    s.servers(vec!["Test".into(), "Klub Nocny".into()], 0);
    s
}
fn rect(s: &ChatScene, c: Control) -> Option<Rect> {
    s.controls()
        .into_iter()
        .find(|(row, _)| *row == c)
        .map(|(_, r)| r)
}
fn hover(s: &mut ChatScene, c: Control, now: u64) {
    let r = rect(s, c).unwrap();
    s.event(Event::Move(r.x + 20, r.y + 20), now);
    s.tick(now);
}
fn click(s: &mut ChatScene, c: Control, now: u64) {
    hover(s, c, now);
    s.event(Event::Down, now);
    s.event(Event::Up, now);
    s.tick(now);
}

#[test]
fn column_reads_conversations_servers_then_launcher() {
    let s = scene();
    let order: Vec<_> = s
        .controls()
        .into_iter()
        .map(|(c, _)| c)
        .filter(|c| matches!(c, Social | Server(_) | Directory | Launch(_)))
        .collect();
    assert_eq!(order, [Social, Server(0), Server(1), Directory]);
    assert_eq!(rect(&s, Social), Some(Rect::new(11, 12, 46, 46)));
    assert_eq!(rect(&s, Server(1)), Some(Rect::new(11, 135, 46, 46)));
    assert_eq!(rect(&s, Directory), Some(Rect::new(11, 738, 46, 46)));
}

#[test]
fn launcher_rises_on_hover_and_closes_when_the_pointer_leaves() {
    let mut s = scene();
    hover(&mut s, Directory, 0);
    assert!(s.launcher_open());
    let items: Vec<_> = s
        .controls()
        .into_iter()
        .filter(|(c, _)| matches!(c, Launch(_)))
        .collect();
    assert_eq!(
        items,
        [
            (Launch(0), Rect::new(11, 686, 46, 52)),
            (Launch(1), Rect::new(11, 634, 46, 52)),
            (Launch(2), Rect::new(11, 582, 46, 52)),
        ]
    );
    let rise = |canvas: &mut Surface, now, reduce| {
        canvas.frame(now, reduce);
        for &(c, r) in &items {
            s.paint_column_tile(canvas, c, r)
        }
        canvas.next_frame()
    };
    let mut canvas = Surface::new(1280, 800);
    let blank = canvas.pixels().to_vec();
    assert_eq!(rise(&mut canvas, 0, Reduce::Off), Some(0));
    assert!(canvas.pixels() == blank, "the tiles fade in");
    // The lowest starts 80 ms after the highest and takes 180.
    assert_eq!(rise(&mut canvas, 259, Reduce::Off), Some(259));
    assert_eq!(rise(&mut canvas, 260, Reduce::Off), None);
    let mut still = Surface::new(1280, 800);
    let next = rise(&mut still, 0, Reduce::System);
    assert_eq!(next, None, "reduced motion skips the rise");
    // Crossing the gap above the tile lands on the first item, not on a server.
    s.event(Event::Move(30, 732), 1000);
    s.tick(1000);
    assert_eq!(s.focus.hovered, Some(Launch(0)));
    assert!(s.launcher_open());
    // It waits a moment for a pointer that only slipped off.
    let away = |s: &mut ChatScene, now| {
        s.event(Event::Move(600, 400), now);
        s.tick(now);
        assert!(s.launcher_open() && s.tick(now + 139) && s.launcher_open());
    };
    away(&mut s, 1000);
    hover(&mut s, Launch(0), 1139);
    s.tick(2000);
    assert!(s.launcher_open());
    away(&mut s, 3000);
    s.tick(3140);
    assert!(!s.launcher_open());
    assert!(rect(&s, Launch(0)).is_none());
    // A press beside it does not wait.
    hover(&mut s, Directory, 4000);
    away(&mut s, 5000);
    s.event(Event::Down, 5139);
    assert!(!s.launcher_open());
}

#[test]
fn launcher_click_pins_and_second_click_closes() {
    let mut s = scene();
    click(&mut s, Directory, 0);
    assert!(s.launcher_open());
    click(&mut s, Directory, 10);
    assert!(!s.launcher_open(), "a pinned card toggles closed");
    // Leaving and coming back opens it again.
    s.event(Event::Move(600, 400), 20);
    s.tick(20);
    s.focus.focused = None;
    s.tick(20);
    hover(&mut s, Directory, 30);
    assert!(s.launcher_open());
}

#[test]
fn launcher_opens_on_focus_and_escape_returns_to_the_tile() {
    let mut s = scene();
    s.focus.focused = Some(Directory);
    s.tick(0);
    assert!(s.launcher_open());
    crate::accessibility::read_control(&mut s, Launch(0));
    s.tick(0);
    assert!(s.launcher_open());
    s.event(Event::Key(Key::Escape), 0);
    s.tick(0);
    assert!(!s.launcher_open());
    assert_eq!(s.focus.focused, Some(Directory));
    assert!(!s.tools.is_open(), "Escape only closed the card");
}

#[test]
fn launcher_items_open_create_discover_and_activities() {
    let mut s = scene();
    hover(&mut s, Directory, 0);
    s.activate(Launch(1));
    assert!(!s.launcher_open());
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Servers(Request::Discover)))
    ));
    s.tools = Default::default();
    s.activate(Launch(2));
    assert!(matches!(
        s.take_action(),
        Some(Action::Chat(0, Op::Activity(activities::Request::List(place)))) if place == "personal"
    ));
    let layer = s.activity_layer();
    assert!(matches!(layer, ActivityLayer::Alone), "its picker is open");
    s.tools = Default::default();
    s.activate(Launch(0));
    assert_eq!(
        s.sheet_target().map(|t| t.0),
        Some(crate::chat_ops::sheet::Scope::NewServer)
    );
    assert!(s.take_action().is_none(), "create asks for a name first");
}

#[test]
fn conversations_badge_sums_unread_messages() {
    let mut s = scene();
    assert_eq!(s.direct_unread(), 0);
    for (id, unread) in [("a", 2), ("b", 0), ("c", 5)] {
        s.social.list.conversations.push(Conversation {
            id: id.into(),
            peer: User::default(),
            unread,
            encryption: None,
            last_message: None,
            held: false,
            program: None,
        });
    }
    assert_eq!(s.direct_unread(), 7);
    let mut quiet = Surface::new(1280, 800);
    scene().draw(&mut quiet);
    let mut loud = Surface::new(1280, 800);
    s.draw(&mut loud);
    // The badge sits on the tile's lower right corner.
    let at = |surface: &Surface| surface.pixels()[(52 * 1280 + 50) * 4..][..3].to_vec();
    assert_ne!(at(&quiet), at(&loud));
}

/// What Chrome paints of the column in the default theme: the canvas, the
/// open server's face and edge, and another server's.
#[test]
fn server_tiles_have_the_webs_faces_and_edges() {
    let dark = [
        (9, 9, 11),
        (23, 21, 39),
        (52, 47, 104),
        (24, 24, 27),
        (32, 32, 34),
    ];
    let light = [
        (246, 247, 249),
        (229, 229, 243),
        (33, 29, 70),
        (242, 243, 247),
        (217, 219, 225),
    ];
    for (light, want) in [(false, dark), (true, light)] {
        let mut s = scene();
        s.receive_theme(Some(stellarr_client::chat_ops::appearance::Theme {
            system: false,
            light,
            ..Default::default()
        }));
        let mut surface = Surface::new(1280, 800);
        s.draw(&mut surface);
        let places = [(5, 400), (20, 95), (34, 126), (20, 150), (34, 182)];
        for ((x, y), (r, g, b)) in places.into_iter().zip(want) {
            let at = (y * 1280 + x) * 4;
            let got = &surface.pixels()[at..at + 3];
            let near = got.iter().zip([r, g, b]).all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(near, "{x},{y} light {light}: {got:?}, not {:?}", (r, g, b));
        }
    }
}
