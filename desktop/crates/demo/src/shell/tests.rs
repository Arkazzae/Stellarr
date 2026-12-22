use super::*;

fn scene(w: u32) -> ChatScene {
    ChatScene::connected(
        w,
        720,
        "Klub Nocny".into(),
        "Ja".into(),
        vec!["ogólny".into()],
    )
}
fn view(c: &ChatScene) -> (i32, i32, u32, u32) {
    let v = c.geometry.view;
    (v.x, v.y, v.width, v.height)
}
/// The width the web's grid leaves the room, just under and over each of its
/// breakpoints.
#[test]
fn the_view_is_what_the_columns_leave() {
    let mut c = scene(1280);
    for (w, folded, open) in [
        (320, 320, 320),
        (767, 767, 767),
        (768, 452, 452),
        (1023, 707, 707),
        (1024, 648, 444),
        (1280, 904, 700),
        (1440, 1064, 860),
    ] {
        let x = if w < 768 { 0 } else { 316 };
        for (shown, width) in [(false, folded), (true, open)] {
            c.resize(w, 720);
            c.show_roster(shown);
            c.relayout();
            assert_eq!(view(&c), (x, TOP, width, 720 - TOP as u32), "{w} {shown}");
        }
    }
    // A docked panel takes its width from the room; one over it does not.
    c.show_roster(false);
    c.open_channel_panel(1);
    assert_eq!(c.geometry.view.width, 1064 - 320);
    assert_eq!(c.panel_rect().x, c.geometry.end());
    c.resize(1279, 720);
    assert_eq!(c.geometry.view.width, 903);
}
/// The rail beside a room ends in a line of 1 px, which a drawer has not.
#[test]
fn the_rails_header_keeps_12_px_to_its_edge() {
    for (w, apart) in [(1280, 13), (420, 12)] {
        let c = scene(w);
        let (rail, r) = (c.geometry.rail, c.header_button(0));
        let end = rail.x + rail.width as i32;
        assert_eq!(end - r.x - r.width as i32, apart, "{w}");
    }
}
#[test]
fn a_view_goes_without_the_members_and_its_header_and_a_lone_one_without_columns() {
    let mut g = Geometry::new(1440, 900, Members::Gone, false, 0);
    let view = Rect::new(316, TOP, 1124, 900 - TOP as u32);
    assert_eq!((g.view, g.roster.width), (view, 0));
    g.without_header();
    assert_eq!(g.view, Rect::new(316, 0, 1124, 900));
    assert_eq!(Geometry::alone(960, 600).view, Rect::new(0, 0, 960, 600));
}

/// As the web's `usePanels`: a column the person arranges from 1024 px, a
/// drawer of its own below, and the panels that share the room's edge.
#[test]
fn the_members_column_and_the_drawers_keep_apart() {
    let mut c = scene(1440);
    let width = |c: &ChatScene| {
        let r = c.geometry.roster;
        if c.roster_shown() { r.width } else { 0 }
    };
    assert_eq!(width(&c), 264);
    c.activate(Control::Roster);
    // The choice holds at every width beside the room, and the drawer
    // starts shut whatever it says.
    for (w, shown) in [(1024, 60), (1023, 0), (1440, 60)] {
        c.resize(w, 720);
        assert_eq!(width(&c), shown, "{w}");
    }
    c.activate(Control::Roster);
    c.resize(1100, 720);
    assert_eq!(width(&c), 264);
    // The channel panel over the room folds the list to its faces, and the
    // list asked back takes the panel away.
    c.open_channel_panel(1);
    assert_eq!(width(&c), 60);
    c.activate(Control::Roster);
    assert_eq!((width(&c), c.panel.open), (264, false));
    // Beside the room from 1280 they stand together.
    c.resize(1280, 720);
    c.open_channel_panel(1);
    assert_eq!((width(&c), c.panel.open), (264, true));
    // Below 768 the rail's drawer takes the place of either.
    c.resize(700, 720);
    c.activate(Control::Menu);
    assert!(c.shell.drawer && !c.panel.open);
    c.show_roster(true);
    assert!(!c.shell.drawer && c.overlay());
    c.activate(Control::Menu);
    assert!(c.shell.drawer && !c.overlay());
    // Opening a channel puts every drawer away.
    c.show_roster(true);
    c.activate(Control::Channel(0));
    assert!(!c.shell.drawer && !c.overlay());
    // The column's choice is untouched by the drawer.
    c.resize(1440, 720);
    assert_eq!(width(&c), 264);
}
/// The web's `openModal`: what lies over the room goes for good, and what
/// stands beside it stays.
#[test]
fn a_window_over_the_app_puts_the_drawers_away() {
    for (w, stays) in [(1100, false), (1280, true)] {
        let mut c = scene(w);
        c.open_channel_panel(1);
        c.activate(Control::Admin);
        assert!(c.appearance.open);
        assert_eq!(c.panel.open, stays, "{w}");
    }
    let mut c = scene(700);
    c.show_roster(true);
    c.activate(Control::Admin);
    assert!(!c.overlay());
}
#[test]
fn the_members_choice_outlives_the_app() {
    let dir = std::env::temp_dir().join(format!("stellarr-layout-{}", std::process::id()));
    let file = dir.join("layout-v1.json");
    let start = || {
        let mut c = scene(1440);
        c.kept_layout(Some(file.clone()));
        c
    };
    let mut c = start();
    assert_eq!(c.geometry.roster.width, 264);
    c.activate(Control::Roster);
    assert_eq!(start().geometry.roster.width, 60);
    // The drawer below 1024 is no choice of the column's.
    c.resize(800, 720);
    c.activate(Control::Roster);
    assert_eq!(start().geometry.roster.width, 60);
    std::fs::write(&file, b"{not json").unwrap();
    assert_eq!(start().geometry.roster.width, 264);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn drawers_and_the_room_come_and_go_as_long_as_the_web_has_them() {
    use stellarr_ui::motion::Reduce;
    let rail: fn(&mut ChatScene, bool) = |c, open| c.shell.drawer = open;
    let people: fn(&mut ChatScene, bool) = |c, open| c.show_roster(open);
    for (w, slide) in [(600, rail), (600, people), (900, people)] {
        let mut c = ChatScene::connected(w, 800, "Test".into(), "Ja".into(), vec!["a".into()]);
        c.steady_caret();
        let mut s = Surface::new(w, 800);
        let mut shot = |c: &ChatScene, now| {
            s.frame(now, Reduce::Off);
            c.draw(&mut s);
            (s.pixels().to_vec(), s.next_frame().is_some())
        };
        // The room fades up when it is first there.
        let (first, moving) = shot(&c, 1000);
        assert!(moving);
        let (shut, moving) = shot(&c, 1200);
        assert!(first != shut && !moving);

        slide(&mut c, true);
        assert!(shot(&c, 2000).0 == shut, "{w}");
        let (half, moving) = shot(&c, 2070);
        assert!(half != shut && moving);
        let (open, moving) = shot(&c, 2140);
        assert!(open != half && !moving);
        slide(&mut c, false);
        assert!(shot(&c, 3000).0 == open, "it leaves from where it stands");
        assert!(shot(&c, 3070).1);
        assert!(shot(&c, 3140) == (shut, false));
    }
}

/// From 768 to 1023 px the web's channels stand over the dimmer of the
/// members' drawer, and its servers under it.
#[test]
fn the_members_drawer_leaves_the_rail_lit_and_at_hand() {
    let mut c = ChatScene::connected(900, 800, "Test".into(), "Ja".into(), vec!["a".into()]);
    let mut s = Surface::new(900, 800);
    let mut at = |c: &ChatScene, x: usize, y: usize| {
        c.draw(&mut s);
        s.pixels()[(y * 900 + x) * 4..][..3].to_vec()
    };
    let places = [(200, 600), (6, 400), (450, 300)];
    let lit = places.map(|(x, y)| at(&c, x, y));
    c.activate(Control::Roster);
    assert!(c.overlay());
    let now = places.map(|(x, y)| at(&c, x, y));
    assert_eq!(now[0], lit[0]);
    assert!(now[1] != lit[1] && now[2] != lit[2]);

    let mut under = |x, y| {
        c.event(Event::Move(x, y), 0);
        c.hit()
    };
    for (x, y) in [(450, 300), (6, 400), (34, 35)] {
        assert_eq!(under(x, y), Some(Control::Close), "{x}");
    }
    assert_eq!(
        under(200, 600),
        None,
        "the rail's own ground closes nothing"
    );
    assert!(c.rail_shown());
    let reached = c.controls();
    let (_, row) = reached
        .iter()
        .find(|(b, _)| *b == Control::Channel(0))
        .expect("the channels are at hand");
    c.event(Event::Move(row.x + 20, row.y + 8), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    assert!(!c.overlay(), "opening a channel puts the drawer away");
}

/// As the web's inert room behind its dimmer.
#[test]
fn a_covered_room_keeps_its_buttons_and_gives_none_of_them_away() {
    let mut c = ChatScene::connected(600, 800, "Test".into(), "Ja".into(), vec!["a".into()]);
    let bare = c.room_controls();
    for wanted in [Control::Menu, Control::Notifications, Control::Input] {
        assert!(bare.iter().any(|(b, _)| *b == wanted), "{wanted:?}");
    }
    for (w, cover) in [
        (600, Control::Menu),
        (600, Control::Roster),
        (900, Control::Roster),
    ] {
        c.resize(w, 800);
        let bare = c.room_controls();
        c.activate(cover);
        assert!(c.shell.drawer || c.overlay());
        assert!(c.room_controls() == bare, "{cover:?}");
        let reached = c.controls();
        let slipped = |b: &Control| {
            !matches!(b, Control::Roster) && reached.iter().any(|(reached, _)| reached == b)
        };
        assert!(!bare.iter().any(|(b, _)| slipped(b)), "{cover:?}");
        c.activate(cover);
    }
}
