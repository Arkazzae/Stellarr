use super::*;

fn view(c: &ChatScene) -> (i32, i32, u32, u32) {
    let v = c.geometry.view;
    (v.x, v.y, v.width, v.height)
}
/// The width the web's grid leaves the room, just under and over each of its
/// breakpoints.
#[test]
fn the_view_is_what_the_columns_leave() {
    let mut c = ChatScene::connected(
        1280,
        720,
        "Klub Nocny".into(),
        "Ja".into(),
        vec!["ogólny".into()],
    );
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
            c.shell.roster = Some(shown);
            c.relayout();
            assert_eq!(view(&c), (x, TOP, width, 720 - TOP as u32), "{w} {shown}");
        }
    }
    // A docked panel takes its width from the room; one over it does not.
    c.shell.roster = Some(false);
    c.open_channel_panel(1);
    assert_eq!(c.geometry.view.width, 1064 - 320);
    assert_eq!(c.panel_rect().x, c.geometry.end());
    c.resize(1279, 720);
    c.shell.roster = Some(false);
    c.relayout();
    assert_eq!(c.geometry.view.width, 903);
}
#[test]
fn a_view_without_the_members_has_no_header_and_a_lone_one_no_columns() {
    let g = Geometry::new(1440, 900, Members::Gone, false, false);
    assert_eq!((g.view, g.roster.width), (Rect::new(316, 0, 1124, 900), 0));
    assert_eq!(Geometry::alone(960, 600).view, Rect::new(0, 0, 960, 600));
}
