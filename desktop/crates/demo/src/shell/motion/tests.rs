use super::*;

fn scene() -> ChatScene {
    let mut s = ChatScene::connected(
        1280,
        800,
        "Test".into(),
        "Ja".into(),
        vec!["one".into(), "two".into()],
    );
    s.channels(vec![Default::default(); 2]);
    s.servers(vec!["Test".into(), "Klub Nocny".into()], 0);
    s.composer_permissions(vec!["manageChannels".into()]);
    s
}
fn rect(s: &ChatScene, c: Control) -> Rect {
    s.controls()
        .into_iter()
        .find(|(row, _)| *row == c)
        .unwrap()
        .1
}
fn point(s: &mut ChatScene, c: Control, now: u64) {
    let r = rect(s, c);
    s.event(Event::Move(r.x + r.width as i32 / 2, r.y + 10), now);
}

#[test]
fn a_row_fades_in_while_the_last_one_fades_out() {
    let mut s = scene();
    point(&mut s, Channel(1), 1000);
    assert!(s.rail_tick(1000));
    assert_eq!(s.rail_row(Channel(1)), 0);
    assert!(s.rail_tick(1045));
    let rising = s.rail_row(Channel(1));
    assert!(rising > 0 && rising < 255, "{rising}");
    assert!(!s.rail_tick(1090));
    assert_eq!(s.rail_row(Channel(1)), 255);
    point(&mut s, Channel(0), 2000);
    assert!(s.rail_tick(2000));
    assert_eq!(s.rail_row(Channel(1)), 255);
    s.rail_tick(2045);
    let (out, coming) = (s.rail_row(Channel(1)), s.rail_row(Channel(0)));
    assert!(out > 0 && out < 255 && coming > 0 && coming < 255);
    assert!(!s.rail_tick(2090));
    assert_eq!((s.rail_row(Channel(1)), s.rail_row(Channel(0))), (0, 255));
}

#[test]
fn a_row_stays_lit_while_the_pointer_is_on_its_cog() {
    let mut s = scene();
    point(&mut s, Channel(1), 0);
    s.rail_tick(0);
    s.rail_tick(500);
    let cog = rect(&s, ChannelCog(1));
    s.event(Event::Move(cog.x + 5, cog.y + 5), 600);
    assert_eq!(s.focus.hovered, Some(ChannelCog(1)));
    s.rail_tick(600);
    s.rail_tick(645);
    assert_eq!(s.rail_row(Channel(1)), 255);
    let cog = s.rail_hover(ChannelCog(1));
    assert!(cog > 0 && cog < 255, "{cog}");
}

#[test]
fn an_idle_rail_asks_for_no_frames() {
    let mut s = scene();
    point(&mut s, Server(1), 0);
    s.rail_tick(0);
    s.event(Event::Leave, 50);
    s.rail_tick(50);
    assert!(!s.rail_tick(1000));
    for now in (1016..2000).step_by(16) {
        assert!(!s.rail_tick(now));
    }
}

#[test]
fn reduced_motion_lands_at_once() {
    let mut s = scene();
    s.images.reduce = true;
    point(&mut s, Channel(1), 0);
    assert!(!s.rail_tick(0));
    assert_eq!(s.rail_row(Channel(1)), 255);
    let r = rect(&s, Server(1));
    s.event(Event::Move(r.x + 10, r.y + 10), 10);
    s.event(Event::Down, 10);
    assert!(!s.rail_tick(10));
    assert_eq!(s.rail_press(Server(1)), 255);
}

#[test]
fn a_tile_sinks_while_held_and_rises_when_let_go() {
    let mut s = scene();
    let r = rect(&s, Server(1));
    s.event(Event::Move(r.x + 10, r.y + 10), 0);
    s.event(Event::Down, 0);
    s.rail_tick(0);
    s.rail_tick(50);
    let held = s.rail_press(Server(1));
    assert!(held > 0 && held < 255, "{held}");
    assert!(!s.rail_tick(100));
    assert_eq!(s.rail_press(Server(1)), 255);
    s.event(Event::Up, 200);
    assert!(s.rail_tick(200));
    assert!(!s.rail_tick(300));
    assert_eq!(s.rail_press(Server(1)), 0);
}
