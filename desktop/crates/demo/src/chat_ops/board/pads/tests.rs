use super::*;
use Control::{MicToggle, Tune};
use stellarr_client::{
    live::{Changes, Page, Read, Target},
    voice::{Update, board::Rules, fixture},
};

fn board(n: usize) -> Board {
    Board {
        can_play: true,
        can_manage: false,
        settings: Rules {
            everyone_can_play: true,
            rate_limited: true,
        },
        sounds: (0..n)
            .map(|i| Sound {
                id: format!("s{i}"),
                name: format!("Dźwięk {i}"),
                glyph: "🔔".into(),
                url: "/assets/a".into(),
                duration_seconds: 2.,
                trim_start_seconds: 0.,
                trim_end_seconds: 1.,
            })
            .collect(),
    }
}
/// A signed-in window in a channel's call, the server's sounds read.
fn call(w: u32, h: u32, board: Board) -> ChatScene {
    let rooms = (0..40).map(|i| format!("kanał-{i}")).collect();
    let mut s = ChatScene::connected(w, h, "Stellarr".into(), "QA".into(), rooms);
    let mut v = fixture();
    v.select(Some(0));
    v.update(Update::Connected(1));
    s.voice = Some(v);
    s.resize(w, h);
    s.take_sounds(Ok(board));
    s
}
/// The same with the call's view in the room.
fn stage(w: u32, h: u32, board: Board) -> ChatScene {
    let mut s = call(w, h, board);
    s.media_action(Control::Media);
    assert!(s.stage_panel());
    s
}
const BAR: Control = Tune(24, true);
const DOCK: Control = Control::Call(Call::Board);
const MORE: Control = Control::Call(Call::Menu(CallMenu::More));

fn place(s: &ChatScene, c: Control) -> Rect {
    let list: Vec<(Control, Rect)> = if s.stage_shown() {
        s.media_buttons().iter().map(|b| (b.0, b.1)).collect()
    } else {
        s.controls()
    };
    let found = list.iter().find(|b| b.0 == c);
    found.unwrap_or_else(|| panic!("no {c:?}")).1
}
fn middle(r: Rect) -> (i32, i32) {
    (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
}
fn press(s: &mut ChatScene, (x, y): (i32, i32)) {
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        s.event(e, 0);
    }
}
fn open(s: &mut ChatScene, c: Control) {
    let at = middle(place(s, c));
    press(s, at);
    assert!(s.board_open(), "{c:?} opens it");
}
fn part(s: &ChatScene, part: Part) -> Rect {
    let l = s.board_layout().expect("open");
    l.rect(part).unwrap_or_else(|| panic!("no {part:?}"))
}
fn key(s: &mut ChatScene, key: Key) {
    s.event(Event::Key(key), 0);
}
fn waits(s: &ChatScene) -> bool {
    s.voice.as_ref().unwrap().board_cooldown() > 0
}
fn drawn(s: &ChatScene) -> Surface {
    let mut to = Surface::new(s.geometry.w, s.geometry.h);
    s.draw(&mut to);
    to
}

#[test]
fn the_dock_opens_it_over_itself_and_nothing_else_changes() {
    let mut s = call(1280, 800, board(5));
    let at = middle(place(&s, DOCK));
    open(&mut s, DOCK);
    let (panel, rail) = (s.board_panel().unwrap(), s.geometry.rail);
    // Inside the rail's edge, 6 px over the line the dock begins with.
    assert_eq!((panel.x, panel.width), (rail.x, rail.width - 1));
    assert_eq!(panel.y + panel.height as i32, s.footer_top() + 7);
    let with = drawn(&s);
    // Its button puts it away again.
    press(&mut s, at);
    assert!(!s.board_open());
    // The room looks the same without it: no sheet and no dimming.
    let without = drawn(&s);
    let from = (rail.x as u32 + rail.width + 40) as usize * 4;
    let row = 1280 * 4;
    assert!((0..800).all(|y| {
        let range = y * row + from..(y + 1) * row;
        with.pixels()[range.clone()] == without.pixels()[range]
    }));
}

#[test]
fn the_bar_opens_it_at_its_button_and_the_call_stays() {
    let mut s = stage(1600, 900, board(5));
    open(&mut s, BAR);
    let (panel, button) = (s.board_panel().unwrap(), place(&s, BAR));
    assert_eq!(panel.width, 288);
    assert_eq!(panel.x + 144, button.x + button.width as i32 / 2);
    assert_eq!(panel.y + panel.height as i32, button.y - 9);
    assert!(s.stage_panel() && !s.tools.is_open());
    // A press beside it closes it and counts where it landed.
    let muted = s.voice.as_ref().unwrap().muted;
    let mic = middle(place(&s, MicToggle));
    press(&mut s, mic);
    assert!(!s.board_open() && s.stage_panel());
    assert_ne!(s.voice.as_ref().unwrap().muted, muted);
    // Escape gives the keyboard back to the button.
    open(&mut s, BAR);
    key(&mut s, Key::Escape);
    assert!(!s.board_open() && s.stage_panel());
    assert_eq!(s.shell.media_focus, Some(BAR));
}

#[test]
fn a_tile_under_it_draws_nothing_at_its_corners() {
    let mut s = stage(1600, 900, board(5));
    open(&mut s, BAR);
    let p = s.board_panel().unwrap();
    let list = s.media_buttons();
    let mut tiles = list.iter().filter(|b| matches!(b.0, Control::Tile(_)));
    assert!(tiles.any(|b| b.1.contains(p.x, p.y)));
    let corner = |s: &ChatScene| {
        let at = 4 * (1600 * (p.y + 1) + p.x + 1) as usize;
        drawn(s).pixels()[at..at + 3].to_vec()
    };
    s.event(Event::Leave, 0);
    let rest = corner(&s);
    let (x, y) = middle(part(&s, Part::Pad(0)));
    s.event(Event::Move(x, y), 0);
    assert_eq!(corner(&s), rest);
}

#[test]
fn a_narrow_call_has_it_inside_more_with_a_way_back() {
    let mut s = stage(680, 680, board(20));
    let more = middle(place(&s, MORE));
    press(&mut s, more);
    let row = middle(place(&s, Control::Call(Call::More(0))));
    press(&mut s, row);
    let l = s.board_layout().unwrap();
    assert!(l.hung.inside && l.panel.height <= 440);
    let small: Vec<_> = l
        .parts
        .iter()
        .filter(|(p, r)| !matches!(p, Part::Find | Part::Volume | Part::Manage) && r.height < 44)
        .collect();
    assert!(small.is_empty(), "{small:?}");
    // The whole menu scrolls to its last pad.
    let at = middle(l.panel);
    s.event(Event::Move(at.0, at.1), 0);
    s.event(Event::Scroll(4000), 0);
    let last = part(&s, Part::Pad(19));
    assert!(last.y + last.height as i32 <= l.panel.y + l.panel.height as i32);
    s.event(Event::Scroll(-4000), 0);
    let back = middle(part(&s, Part::Back));
    press(&mut s, back);
    assert!(s.shell.pop.menu == Some(CallMenu::More) && s.stage_panel());
    // More's button closes the menu from its second view too.
    press(&mut s, row);
    assert!(s.board_open());
    press(&mut s, more);
    assert!(s.shell.pop.menu.is_none());
}

#[test]
fn what_lies_under_it_takes_no_press_and_no_wheel() {
    let mut s = call(1280, 500, board(5));
    s.shell.rail_y = 40;
    open(&mut s, DOCK);
    let (active, scrolled) = (s.active, s.shell.rail_y);
    let at = middle(part(&s, Part::Pad(0)));
    press(&mut s, at);
    assert!(waits(&s) && s.board_open());
    s.event(Event::Wheel(120), 0);
    s.event(Event::Secondary, 0);
    let l = s.board_layout().unwrap();
    press(&mut s, (l.panel.x + 20, l.panel.y + 12));
    assert!(s.board_open() && s.shell.menu.is_none());
    assert_eq!((s.active, s.shell.rail_y), (active, scrolled));
    // Over the call's view it lies on a tile, which must not come forward.
    let mut s = stage(1600, 900, board(5));
    let tiles = s.media_buttons();
    open(&mut s, BAR);
    let at = middle(part(&s, Part::Pad(2)));
    press(&mut s, at);
    assert!(waits(&s) && s.board_open());
    s.event(Event::Key(Key::Escape), 0);
    let same = |a: &[(Control, Rect, &str)]| a.iter().map(|b| (b.0, b.1)).collect::<Vec<_>>();
    assert_eq!(same(&s.media_buttons()), same(&tiles));
}

#[test]
fn a_pad_waits_out_the_cooldown_and_a_locked_board_plays_nothing() {
    let mut s = call(1280, 800, board(3));
    open(&mut s, DOCK);
    let at = middle(part(&s, Part::Pad(1)));
    s.event(Event::Move(at.0, at.1), 0);
    assert_eq!(s.cursor(), Cursor::Pointer);
    press(&mut s, at);
    assert!(waits(&s));
    assert_eq!(s.cursor(), Cursor::Default);
    press(&mut s, at);
    assert!(s.live.as_ref().unwrap().notice.is_empty());

    let mut locked = board(3);
    locked.can_play = false;
    let mut s = call(1280, 800, locked);
    open(&mut s, DOCK);
    let l = s.board_layout().unwrap();
    let words: Vec<_> = l.notes.iter().map(|n| n.2).collect();
    assert_eq!(words.join(" "), web!("voice.soundboardLocked"));
    let at = middle(part(&s, Part::Pad(1)));
    press(&mut s, at);
    assert!(!waits(&s));
}

/// The search is the one field of the stage's own window: the talk key types
/// there, and goes on talking in the main one.
#[test]
fn the_stages_window_types_in_the_boards_search() {
    let mut s = stage(1280, 800, board(13));
    s.media_action(Control::PopOut);
    let typing = |s: &mut ChatScene| s.with_popout(|s| s.typing()).unwrap();
    s.with_popout(|s| s.open_board());
    assert!(!typing(&mut s));
    s.popout_event(Event::Text("12".into()), 0);
    assert!(typing(&mut s) && !s.typing());
    assert!(s.with_popout(|s| s.ime_position()).unwrap().is_some());
    s.popout_event(Event::Key(Key::Escape), 0);
    assert!(!typing(&mut s) && s.windows().popout);
}

#[test]
fn a_second_press_in_the_search_takes_a_word_in_either_window() {
    let type_and_press = |s: &mut ChatScene, tell: fn(&mut ChatScene, Event)| {
        tell(s, Event::Text("raz dwa".into()));
        let r = s.with_popout(|s| part(s, Part::Find));
        let r = input(r.unwrap_or_else(|| part(s, Part::Find)));
        let x = r.x + TYPED.width("ra") as i32;
        tell(s, Event::Move(x, r.y + r.height as i32 / 2));
        for e in [Event::Down, Event::Up, Event::Down, Event::Up] {
            tell(s, e);
        }
        assert_eq!(s.shell.board.panel.search.selection(), 0..3);
    };
    let mut s = stage(1600, 900, board(13));
    open(&mut s, BAR);
    type_and_press(&mut s, |s, e| _ = s.event(e, 0));
    let mut s = stage(1280, 800, board(13));
    s.media_action(Control::PopOut);
    s.with_popout(|s| s.open_board());
    type_and_press(&mut s, |s, e| _ = s.popout_event(e, 0));
}

#[test]
fn a_long_board_is_searched_and_played_by_keyboard() {
    let mut s = call(1280, 800, board(12));
    open(&mut s, DOCK);
    assert!(s.board_layout().unwrap().rect(Part::Find).is_none());
    s.take_sounds(Ok(board(13)));
    // Typed from anywhere in the panel, with no press on the field.
    s.event(Event::Text("więk 12".into()), 0);
    assert_eq!(s.board_shown(), [12]);
    assert!(s.typing(), "the talk key types here");
    key(&mut s, Key::Down);
    key(&mut s, Key::Enter);
    assert!(waits(&s) && s.board_open());
    // Escape closes it from the field as well, to the dock's button.
    s.event(Event::Text("x".into()), 0);
    assert!(s.board_shown().is_empty());
    assert_eq!(s.board_note(0), Some(web!("voice.soundboardNoMatch")));
    key(&mut s, Key::Escape);
    assert!(!s.board_open() && s.focus.focused == Some(DOCK));
    // The next time it opens without the old search.
    open(&mut s, DOCK);
    assert_eq!(s.board_shown().len(), 13);
}

#[test]
fn the_volume_comes_out_of_the_head() {
    let mut s = call(1280, 800, board(3));
    open(&mut s, DOCK);
    let volume = |s: &ChatScene| s.voice.as_ref().unwrap().board_volume();
    let before = s.board_panel().unwrap().height;
    let at = middle(part(&s, Part::Level));
    press(&mut s, at);
    assert!(s.board_panel().unwrap().height > before);
    s.event(Event::Tab { reverse: false }, 0);
    key(&mut s, Key::Left);
    assert_eq!(volume(&s), 95);
    // Dragged, also past its end and off the panel.
    let r = part(&s, Part::Volume);
    let (x, y) = middle(r);
    s.event(Event::Move(x, y), 0);
    s.event(Event::Down, 0);
    assert_eq!(volume(&s), 50);
    s.event(Event::Move(r.x + 600, y - 300), 0);
    s.event(Event::Up, 0);
    assert!(volume(&s) == 100 && s.board_open());
    // The panel grew upwards, and its head with it.
    let at = middle(part(&s, Part::Level));
    press(&mut s, at);
    assert_eq!(s.board_panel().unwrap().height, before);
}

#[test]
fn managers_go_on_to_the_servers_sounds() {
    let manager = |n| Board {
        can_manage: true,
        ..board(n)
    };
    let mut s = call(1280, 800, board(3));
    open(&mut s, DOCK);
    assert!(s.board_layout().unwrap().rect(Part::Manage).is_none());
    for mut s in [call(1280, 800, manager(3)), stage(1600, 900, manager(0))] {
        s.composer_permissions(vec!["administrator".into()]);
        let shown = s.stage_shown();
        open(&mut s, if shown { BAR } else { DOCK });
        let at = middle(part(&s, Part::Manage));
        press(&mut s, at);
        assert!(!s.board_open() && s.stage_shown() == shown);
        assert!(matches!(
            s.sheet_target(),
            Some((_, sheet::Pane::Sounds, ..))
        ));
    }
}

#[test]
fn a_finger_scrolls_the_pads_and_a_tap_plays_one() {
    let mut s = call(1280, 800, board(30));
    s.pointer_coarse(true);
    open(&mut s, DOCK);
    let (x, y) = middle(part(&s, Part::Pad(8)));
    s.event(Event::Move(x, y), 0);
    s.event(Event::Scroll(60), 0);
    assert!(!waits(&s));
    let now = part(&s, Part::Pad(8));
    assert_eq!(middle(now), (x, y - 60));
    assert!(now.height >= 44);
    press(&mut s, (x, y - 60));
    assert!(waits(&s));
}

#[test]
fn a_resting_mouse_is_told_the_whole_name_of_a_cut_pad() {
    let mut sounds = board(3);
    let name = "Bardzo długa nazwa dźwięku, której pad nie mieści";
    sounds.sounds[1].name = name.into();
    let mut s = call(1280, 800, sounds);
    open(&mut s, DOCK);
    let told = |s: &ChatScene| {
        let l = s.board_layout().unwrap();
        s.board_title(&l).map(|(.., words)| words.to_owned())
    };
    let (x, y) = middle(part(&s, Part::Pad(1)));
    s.event(Event::Move(x, y), 0);
    assert_eq!(told(&s).as_deref(), Some(name));
    // Not over a press, and not to a finger.
    s.event(Event::Down, 0);
    assert_eq!(told(&s), None);
    s.event(Event::Up, 0);
    s.pointer_coarse(true);
    assert_eq!(told(&s), None);
}

#[test]
fn it_opens_in_the_window_its_button_is_in() {
    let mut s = stage(1600, 900, board(3));
    s.media_action(Control::PopOut);
    let at = s.with_popout(|c| middle(place(c, BAR))).unwrap();
    for e in [Event::Move(at.0, at.1), Event::Down, Event::Up] {
        s.popout_event(e, 0);
    }
    assert!(s.with_popout(|c| c.board_panel().is_some()).unwrap());
    assert!(!s.board_open() && s.board_panel().is_none());
    // The main window's keys and presses are not the panel's.
    key(&mut s, Key::Escape);
    s.tick(10);
    assert!(s.with_popout(|c| c.board_open()).unwrap());
    // Its pads take an arrow with Ctrl as one without.
    s.with_popout(|c| c.shell.board.panel.focus = Some(Part::Pad(0)));
    s.popout_event(Event::Key(Key::Far(Far::WordRight)), 0);
    let on = s.with_popout(|c| c.shell.board.panel.focus).unwrap();
    assert!(on == Some(Part::Pad(1)));
    let at = s.with_popout(|c| middle(part(c, Part::Pad(0)))).unwrap();
    for e in [Event::Move(at.0, at.1), Event::Down, Event::Up] {
        s.popout_event(e, 0);
    }
    assert!(waits(&s));
    s.popout_event(Event::Key(Key::Escape), 0);
    assert!(
        s.with_popout(|c| !c.board_open() && c.stage_panel())
            .unwrap()
    );
}

#[test]
fn a_screen_reader_has_the_panel_beside_its_button() {
    use crate::accessibility::{Snapshot, Target};
    use accesskit::Role;
    for (mut s, button) in [
        (call(1280, 800, board(13)), DOCK),
        (stage(1600, 900, board(13)), BAR),
    ] {
        open(&mut s, button);
        let at = middle(part(&s, Part::Level));
        press(&mut s, at);
        let tree = Snapshot::new(1., None, Some(&s));
        let expanded = |i: &&crate::accessibility::Item| {
            *i.target() == Target::Shell(button) && i.node.is_expanded() == Some(true)
        };
        assert_eq!(tree.items.iter().filter(expanded).count(), 1);
        let find = |tree: &Snapshot, part| {
            let mut items = tree.items.iter();
            items.position(|i| *i.target() == Target::Board(part))
        };
        let slider = &tree.items[find(&tree, Part::Volume).unwrap()].node;
        assert_eq!(slider.role(), Role::Slider);
        assert_eq!(slider.numeric_value(), Some(100.));
        let pad = find(&tree, Part::Pad(3)).unwrap();
        assert_eq!(tree.items[pad].node.label(), Some("Dźwięk 3"));
        // Focused and pressed as a reader does, it plays; then all wait.
        assert!(tree.items[pad].focus(None, Some(&mut s)));
        key(&mut s, Key::Enter);
        assert!(waits(&s));
        let tree = Snapshot::new(1., None, Some(&s));
        let pad = &tree.items[find(&tree, Part::Pad(3)).unwrap()];
        assert!(pad.focused && pad.node.is_disabled());
    }
}

#[test]
fn it_goes_with_its_call_and_under_what_opens_over_it() {
    let mut s = call(1280, 800, board(3));
    open(&mut s, DOCK);
    s.open_user_settings();
    s.tick(10);
    assert!(s.shell.pop.menu.is_none());
    let mut s = stage(1600, 900, board(3));
    open(&mut s, BAR);
    s.leave_voice();
    s.tick(10);
    assert!(s.shell.pop.menu.is_none());
}

#[test]
fn the_sounds_are_read_once_a_call_when_it_opens_and_when_they_change() {
    let ids = ["here".to_string()];
    let wanted = |s: &ChatScene| -> Vec<Read> {
        s.reads("me", "server", &ids, false)
            .into_iter()
            .filter(|r| r.target == Target::Soundboard)
            .collect()
    };
    let answer = |s: &mut ChatScene, result| {
        let read = wanted(s).pop().expect("a read is due");
        s.refresh_sent(Changes::default(), false);
        assert!(wanted(s).is_empty(), "asked once");
        s.refreshed(&ids, read, result);
    };
    let mut s = call(1280, 800, board(0));
    s.shell.board = Soundboard::default();
    // A failed read waits for the next opening.
    answer(&mut s, Err("Brak połączenia."));
    assert_eq!(s.board_note(0), Some(web!("soundboard.loadFailed")));
    open(&mut s, DOCK);
    answer(&mut s, Ok(Page::Soundboard(board(2))));
    s.event(Event::Tab { reverse: false }, 0);
    s.event(Event::Tab { reverse: true }, 0);
    assert_eq!(s.shell.board.panel.focus, Some(Part::Pad(1)));
    // Changed on the server while it is open: the keyboard stays on the
    // sound it was on.
    s.invalidate(Changes {
        board: true,
        ..Default::default()
    });
    let mut new = board(2);
    new.sounds.reverse();
    answer(&mut s, Ok(Page::Soundboard(new)));
    assert_eq!(s.shell.board.panel.focus, Some(Part::Pad(0)));
    // Closed, a change waits until it opens again.
    key(&mut s, Key::Escape);
    s.invalidate(Changes {
        board: true,
        ..Default::default()
    });
    assert!(wanted(&s).is_empty());
}
