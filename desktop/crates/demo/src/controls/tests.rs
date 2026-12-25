use super::tip::placed;
use super::*;
use stellarr_ui::motion::Reduce;

const WINDOW: (u32, u32) = (1000, 700);
const SCREEN: Screen = Screen::of(WINDOW.0, WINDOW.1);

fn spot<'a>(choices: &'a [Choice<'a>], field: Rect, pointer: Option<(i32, i32)>) -> Spot<'a> {
    Spot {
        field,
        choices,
        chosen: Some(1),
        screen: SCREEN,
        pointer,
    }
}
fn names<const N: usize>(labels: [&str; N]) -> [Choice<'_>; N] {
    labels.map(Choice::new)
}
fn key(select: &mut Select, at: &Spot, key: Key) -> Pick {
    select.event(&Event::Key(key), at, 0)
}
/// The colour in the middle of `r` after `draw` over `ground`.
fn painted(r: Rect, ground: Color, draw: impl FnOnce(&mut Surface)) -> [u8; 3] {
    let mut s = Surface::new(400, 120);
    s.fill(Rect::new(0, 0, 400, 120), ground);
    draw(&mut s);
    let i = 4 * ((r.y + r.height as i32 / 2) as usize * 400 + r.x as usize + 10);
    [s.pixels()[i], s.pixels()[i + 1], s.pixels()[i + 2]]
}

/// In Chrome, a message's new time and an event's end.
#[test]
fn the_clock_of_a_time_stands_where_the_browser_has_it() {
    let scene = ChatScene::connected(400, 300, "S".into(), "Me".into(), vec!["a".into()]);
    let mut kit = scene.kit(Place::Room, ROOM);
    for (field, pad, at) in [
        (Rect::new(495, 501, 196, 38), 13, (660, 512)),
        (Rect::new(734, 404, 113, 42), 11, (818, 417)),
    ] {
        for (light, ink) in [(false, WHITE), (true, rgb(0, 0, 0))] {
            kit.light = light;
            let mut s = Surface::recorder(1280, 720);
            kit.clock(&mut s, field, pad, 14);
            let drawn: Vec<_> = s.commands().iter().map(|c| (c.rect, c.color)).collect();
            let clock = Rect::new(at.0, at.1, FIELD_CLOCK, FIELD_CLOCK);
            assert_eq!(drawn, [(clock, ink)]);
        }
    }
}

#[test]
fn a_slider_gives_back_the_value_its_thumb_stands_on() {
    let r = Rect::new(40, 0, 173, 20);
    for range in [(0, 100, 5), (-24, 24, 1), (0, 100, 30)] {
        let (min, max, step) = range;
        let range = Range { min, max, step };
        let last = min + (max - min) / step * step;
        for value in (min..=max).step_by(step as usize) {
            let along = (r.width - 18) as f32 * (value - min) as f32 / (max - min) as f32;
            assert_eq!(range.at(r, r.x + 9 + along.round() as i32), value);
        }
        // Past either end, where a drag goes on.
        assert_eq!((range.at(r, -500), range.at(r, 5000)), (min, last));
        assert_eq!(range.key(max, Key::End), Some(last));
        assert_eq!(range.key(min, Key::Left), Some(min));
    }
    let shade = Range {
        min: 0,
        max: 100,
        step: 5,
    };
    assert_eq!(shade.key(40, Key::PageUp), Some(50));
    assert_eq!(shade.key(40, Key::Submit), None);
}

#[test]
fn a_list_opens_where_there_is_room_and_inside_the_window() {
    let many: Vec<_> = (0..20).map(|_| Choice::new("Microphone")).collect();
    let hit = |field: Rect, x: i32, y: i32| {
        let mut select = Select::default();
        select.show(Some(1));
        select.event(&Event::Move(x, y), &spot(&many, field, None), 0) == Pick::Used
    };
    // Below a field near the top, above one near the bottom.
    let top = Rect::new(100, 40, 300, 42);
    assert!(hit(top, 120, 100) && !hit(top, 120, 30));
    let bottom = Rect::new(100, 640, 300, 42);
    assert!(hit(bottom, 120, 600) && !hit(bottom, 120, 690));
    // Wider than a narrow field, and still 12 px from the window's edge.
    let corner = Rect::new(940, 40, 50, 42);
    assert!(hit(corner, 820, 100) && !hit(corner, 990, 100));
}

#[test]
fn the_keys_walk_a_list_past_what_cannot_be_picked() {
    let mut choices = names(["Automatic", "Speex", "Off", "RNNoise"]);
    choices[2].off = true;
    choices[0].group = Some("Browser");
    let at = spot(&choices, Rect::new(100, 40, 300, 42), None);
    let mut select = Select::default();
    assert_eq!(key(&mut select, &at, Key::Down), Pick::Used);
    assert!(select.is_open());
    // Opened on the chosen one; the next is off.
    key(&mut select, &at, Key::Down);
    assert_eq!(key(&mut select, &at, Key::Submit), Pick::Chosen(3));
    assert!(!select.is_open());

    select.show(at.chosen);
    assert_eq!(key(&mut select, &at, Key::Submit), Pick::Closed);
    select.show(at.chosen);
    key(&mut select, &at, Key::Home);
    assert_eq!(key(&mut select, &at, Key::Enter), Pick::Chosen(0));
    select.show(at.chosen);
    assert_eq!(key(&mut select, &at, Key::Escape), Pick::Closed);
    // Tab leaves an open list as it is.
    select.show(at.chosen);
    let tab = Event::Tab { reverse: false };
    assert_eq!(select.event(&tab, &at, 0), Pick::Used);
    assert!(select.is_open());
}

#[test]
fn typing_at_a_list_goes_to_the_name_and_walks_on_the_same_letter() {
    let choices = names(["Sun", "Moon", "Saturn", "Sirius"]);
    let at = spot(&choices, Rect::new(100, 40, 300, 42), None);
    let text = |t: &str| Event::Text(t.to_owned());
    let mut select = Select::default();
    // Closed, a letter picks at once.
    assert_eq!(select.event(&text("s"), &at, 0), Pick::Chosen(2));
    let mut select = Select::default();
    select.show(at.chosen);
    select.event(&text("S"), &at, 1000);
    select.event(&text("i"), &at, 1300);
    assert_eq!(key(&mut select, &at, Key::Submit), Pick::Chosen(3));
    select.show(at.chosen);
    // Two letters far apart are two beginnings.
    select.event(&text("s"), &at, 1000);
    select.event(&text("s"), &at, 2000);
    assert_eq!(key(&mut select, &at, Key::Submit), Pick::Chosen(3));
}

#[test]
fn a_finger_has_taller_rows_to_pick_from() {
    let choices = names(["Low", "Medium", "High"]);
    // 11 px under the field: rows of 35 px, or of 44.
    let picked = |touch| {
        let low = (150, 82 + 11 + 40);
        let mut at = spot(&choices, Rect::new(100, 40, 300, 42), Some(low));
        at.screen.touch = touch;
        at.chosen = Some(2);
        let mut select = Select::default();
        select.show(at.chosen);
        select.event(&Event::Down, &at, 0);
        select.event(&Event::Up, &at, 0)
    };
    assert_eq!(picked(false), Pick::Chosen(1));
    assert_eq!(picked(true), Pick::Chosen(0));
}

#[test]
fn a_press_picks_the_row_it_began_on() {
    let mut choices = names(["Low", "High"]);
    choices[0].group = Some("Quality");
    let field = Rect::new(100, 40, 300, 42);
    let press = |select: &mut Select, from: (i32, i32), to: (i32, i32)| {
        select.event(&Event::Down, &spot(&choices, field, Some(from)), 0);
        select.event(&Event::Up, &spot(&choices, field, Some(to)), 0)
    };
    let open = || {
        let mut select = Select::default();
        select.show(Some(1));
        select
    };
    // 6 px below the field: 5 px, a caption of 31 and rows of 35.
    let (caption, low, high) = ((150, 105), (150, 140), (150, 175));
    assert_eq!(press(&mut open(), low, low), Pick::Chosen(0));
    assert_eq!(press(&mut open(), low, high), Pick::Used);
    assert_eq!(press(&mut open(), caption, caption), Pick::Used);
    assert_eq!(press(&mut open(), high, high), Pick::Closed);
    assert_eq!(press(&mut open(), (150, 60), (150, 60)), Pick::Closed);
    // A press beside it closes it and still does what it would have done.
    let mut select = open();
    let outside = spot(&choices, field, Some((20, 20)));
    assert_eq!(select.event(&Event::Down, &outside, 0), Pick::Ignored);
    assert!(!select.is_open());
}

#[test]
fn a_long_list_opens_with_its_choice_in_view() {
    let labels: Vec<_> = (0..30).map(|i| format!("Device {i}")).collect();
    let choices: Vec<_> = labels.iter().map(|l| Choice::new(l)).collect();
    let field = Rect::new(100, 40, 300, 42);
    let last = Spot {
        chosen: Some(29),
        pointer: Some((150, 40 + 42 + 6 + 320 - 20)),
        ..spot(&choices, field, None)
    };
    let mut select = Select::default();
    select.show(last.chosen);
    let mut s = Surface::new(1000, 700);
    Kit::fresh(Place::Sheet, ROOM).list(&mut s, &select, &last);
    // Its row stands at the foot, under the pointer.
    select.event(&Event::Down, &last, 0);
    assert_eq!(select.event(&Event::Up, &last, 0), Pick::Closed);
    // A wheel up from there brings earlier rows under the pointer.
    select.show(last.chosen);
    assert_eq!(select.event(&Event::Wheel(-350), &last, 0), Pick::Used);
    select.event(&Event::Down, &last, 0);
    assert_eq!(select.event(&Event::Up, &last, 0), Pick::Chosen(19));
}

#[test]
fn a_note_stays_in_the_window_and_off_its_control() {
    let words = "Another setting decides this one while it is on, so it waits for that";
    for anchor in [
        Rect::new(500, 300, 40, 26),
        Rect::new(500, 4, 40, 26),
        Rect::new(970, 300, 30, 26),
        Rect::new(0, 670, 30, 26),
    ] {
        let (r, tip, up, lines) = placed(anchor, words, WINDOW);
        assert!(lines.len() > 1 && r.width <= 256);
        assert!(r.x >= 0 && r.y >= 0, "{anchor:?} {r:?}");
        assert!(foot(r) <= 700 && r.x + r.width as i32 <= 1000);
        assert_eq!(r.intersection(anchor), None);
        assert_eq!(up, anchor.y > 100);
        assert!(tip > r.x && tip < r.x + r.width as i32);
    }
}

#[test]
fn a_control_that_cannot_be_used_fades_into_what_is_under_it() {
    let r = Rect::new(20, 20, 200, 36);
    let off = State {
        off: true,
        ..State::default()
    };
    let main = Button::new(Look::Primary, "Save");
    let faces = [ROOM, PANEL, OVER].map(|ground| {
        let kit = Kit::fresh(Place::Sheet, ground);
        painted(r, ground, |s| kit.button(s, r, &main, off))
    });
    assert!(faces[0] != faces[1] && faces[1] != faces[2]);
    // In a question and in the steps to a server the main answer waits as a
    // neutral, not as an accent.
    for place in [Place::Dialog, Place::Steps] {
        let kit = Kit::fresh(place, PANEL);
        let look = |look: Look, at: State| {
            painted(r, PANEL, |s| {
                kit.button(s, r, &Button::new(look, "Save"), at)
            })
        };
        let rest = State::default();
        assert_eq!(look(Look::Primary, off), look(Look::Plain, rest));
        assert_ne!(look(Look::Primary, rest), look(Look::Plain, rest));
    }
}

#[test]
fn only_the_chosen_radio_button_has_a_dot() {
    let kit = Kit::fresh(Place::Dialog, PANEL);
    let r = Rect::new(20, 20, 16, 16);
    let accent = painted(r, PANEL, |s| s.fill(r, BRAND));
    let middle = |on| painted(r, PANEL, |s| kit.radio(s, r, on, State::default()));
    assert_eq!(middle(true), accent);
    assert_ne!(middle(false), accent);
}

#[test]
fn a_box_that_cannot_be_ticked_is_grey_and_stays_so_under_the_pointer() {
    let (colors, tones) = crate::appearance::first();
    let r = Rect::new(20, 20, 17, 17);
    // `painted` looks 10 px on: inside clear of the mark, and at the line.
    let (inside, edge) = (Rect::new(14, 23, 1, 1), Rect::new(18, 20, 1, 1));
    let off = State {
        off: true,
        ..State::default()
    };
    let held = State {
        hot: true,
        down: true,
        ..off
    };
    // Chrome's own greys over what the box stands on.
    for (light, below, fill, line, mark) in [(true, 255, 248, 209, 209), (false, 24, 48, 98, 117)] {
        let ground = rgb(below, below, below);
        let kit = Kit::of(colors, tones, light, Place::Dialog, ground);
        let look = |at, on, state| painted(at, ground, |s| kit.check(s, r, on, state));
        for (at, on, grey) in [
            (inside, false, fill),
            (edge, false, line),
            (inside, true, mark),
        ] {
            let got = look(at, on, off);
            let near = got.iter().all(|c| c.abs_diff(grey) <= 2);
            assert!(near, "light {light}, on {on}: {got:?}, not {grey}");
            assert_ne!(got, look(at, on, State::default()));
            assert_eq!(got, look(at, on, held));
        }
    }
}

#[test]
fn a_text_of_its_own_makes_the_button_wider() {
    let b = Button::new(Look::Primary, "Zapisz się");
    let own = b.face(Face::new(13, 600).and_a_half());
    assert!(Place::Room.width(&own) > Place::Room.width(&b));
}

#[test]
fn a_held_button_sinks_onto_its_edge_only_under_the_pointer() {
    let r = Rect::new(20, 20, 200, 36);
    let kit = Kit::fresh(Place::Sheet, ROOM);
    // A strip across the edge, which is all the press leaves behind.
    let strip = Rect::new(20, foot(r), 200, 3);
    let held = |hot: bool| {
        painted(strip, ROOM, |s| {
            let at = State {
                hot,
                down: true,
                ..State::default()
            };
            kit.button(s, r, &Button::new(Look::Primary, "Save"), at);
        })
    };
    let face = Rect::new(20, 30, 200, 3);
    let hovered = painted(face, ROOM, |s| {
        let at = State {
            hot: true,
            ..State::default()
        };
        kit.button(s, r, &Button::new(Look::Primary, "Save"), at);
    });
    assert_eq!(held(true), hovered);
    assert_ne!(held(false), hovered);
}

#[test]
fn the_ring_follows_the_keyboard_and_not_a_press() {
    let mut scene = ChatScene::new(1000, 700, 0);
    scene.event(Event::Tab { reverse: false }, 0);
    assert!(!scene.keyed(true), "Tab moves nothing to draw a ring round");
    scene.event(Event::Key(Key::Down), 0);
    assert!(scene.keyed(true) && !scene.keyed(false));
    scene.event(Event::Move(5, 5), 0);
    scene.event(Event::Down, 0);
    assert!(!scene.keyed(true));
}

#[test]
fn a_control_comes_to_rest_after_a_change_and_only_a_spinner_goes_on() {
    let kit = Kit::fresh(Place::Sheet, ROOM);
    let mut s = Surface::new(400, 120);
    let mut at = |now: u64, on: bool, busy: bool| {
        s.frame(now, Reduce::Off);
        let state = State {
            hot: on,
            down: on,
            ..State::default()
        };
        let save = Button::new(Look::Primary, "Save").busy(busy);
        kit.button(&mut s, Rect::new(20, 20, 200, 36), &save, state);
        kit.switch(&mut s, Rect::new(260, 20, 44, 26), on, state);
        s.next_frame()
    };
    assert_eq!(at(0, false, false), None);
    assert_eq!(at(1000, true, false), Some(1000));
    assert_eq!(at(1200, true, false), None);
    assert!(at(2000, true, true).is_some() && at(9000, true, true).is_some());
}

/// A button's words stand on the pixel nearest to their own place, not to
/// that of the box: 5.6 px down in one of 32, which a fifth less rounds up.
#[test]
fn the_words_of_a_button_between_two_pixels_take_their_own() {
    let r = Rect::new(20, 20, 200, 32);
    let kit = Kit::fresh(Place::Sheet, ROOM);
    let first = |rest: i32| {
        let b = Button {
            rest,
            ..Button::new(Look::Quiet, "Save")
        };
        let mut s = Surface::new(400, 120);
        s.fill(Rect::new(0, 0, 400, 120), ROOM);
        kit.button(&mut s, r, &b, State::default());
        let rows = s.pixels().chunks(4 * 400);
        let ground = rows.clone().next().unwrap().to_vec();
        rows.enumerate().find(|(_, row)| *row != ground).unwrap().0
    };
    assert_eq!(first(0) - first(-13), 1);
    assert_eq!(first(0), first(13));
}

#[test]
fn a_field_turns_to_the_keyboard_as_softly_as_on_the_web() {
    let c = ChatScene::connected(400, 300, "S".into(), "Ja".into(), vec!["a".into()]);
    for well in [Well::Set, Well::Joined, Well::Step, Well::Auth] {
        let mut s = Surface::recorder(400, 300);
        let mut at = |now, focus| {
            s.frame(now, Reduce::Off);
            s.reset();
            let (r, off) = (Rect::new(20, 20, 200, 40), State::default());
            let kit = c.kit(Place::Dialog, PANEL);
            kit.field(&mut s, r, well, State { focus, ..off }, false);
            let colors: Vec<_> = s.commands().iter().map(|c| c.color).collect();
            (colors, s.next_frame().is_some())
        };
        // `.set-input` has no transition of its line, all the others do.
        let soft = well != Well::Set;
        let (rest, _) = at(0, false);
        let (first, moves) = at(100, true);
        assert_eq!((first == rest, moves), (soft, soft), "{well:?}");
        let (half, _) = at(130, true);
        let (done, moves) = at(190, true);
        assert_eq!((half != done, moves), (soft, false), "{well:?}");
        assert_ne!(done, rest, "{well:?}");
    }
}

/// Under the system's wish for less motion the web stills only the controls
/// whose own rule says so: those of the account screens and of the steps to
/// a new server.
#[test]
fn less_motion_stills_only_the_controls_with_a_rule_for_it() {
    let c = ChatScene::connected(400, 300, "S".into(), "Ja".into(), vec!["a".into()]);
    let (r, off) = (Rect::new(20, 20, 200, 40), State::default());
    let moves = |draw: &dyn Fn(&mut Surface, State)| {
        let mut s = Surface::recorder(400, 300);
        let mut at = |now, state| {
            s.frame(now, Reduce::System);
            s.reset();
            draw(&mut s, state);
            s.next_frame().is_some()
        };
        assert!(!at(0, off));
        at(
            100,
            State {
                hot: true,
                down: true,
                focus: true,
                ..off
            },
        )
    };
    for (well, soft) in [
        (Well::Joined, true),
        (Well::Step, false),
        (Well::Auth, false),
    ] {
        let kit = c.kit(Place::Dialog, PANEL);
        assert_eq!(moves(&|s, at| kit.field(s, r, well, at, false)), soft);
    }
    for (place, soft) in [(Place::Dialog, true), (Place::Auth, false)] {
        let (kit, go) = (c.kit(place, PANEL), Button::new(Look::Primary, "Go"));
        assert_eq!(moves(&|s, at| kit.button(s, r, &go, at)), soft);
    }
}

/// A button one pixel wider moves its words by half a one, as in the browser.
#[test]
fn a_buttons_words_stand_in_its_very_middle() {
    let kit = Kit::fresh(Place::Sheet, ROOM);
    let middle = |width: u32| {
        let mut s = Surface::new(400, 72);
        s.fill(Rect::new(0, 0, 400, 72), ROOM);
        let b = Button::new(Look::Quiet, "Save");
        kit.button(&mut s, Rect::new(20, 20, width, 32), &b, State::default());
        let ground = i64::from(s.pixels()[0]);
        let (mut ink, mut along) = (0, 0);
        for (i, pixel) in s.pixels().chunks(4).enumerate() {
            let here = (i64::from(pixel[0]) - ground).abs();
            ink += here;
            along += here * (i % 400) as i64;
        }
        along as f64 / ink as f64
    };
    let at = [200, 201, 202].map(middle);
    for step in at.windows(2) {
        assert!((step[1] - step[0] - 0.5).abs() < 0.1, "{at:?}");
    }
}

/// The browser keeps a line of its own in a closed list, shorter than the
/// page's: a phone's letters stand a pixel lower than in a text field.
#[test]
fn the_words_of_the_browsers_list_stand_on_its_own_line() {
    let kit = Kit::fresh(Place::Sheet, ROOM);
    for (size, height, foot) in [(14, 44, 46), (16, 46, 48)] {
        let paint = |label: &str| {
            let mut s = Surface::new(400, 120);
            s.fill(Rect::new(0, 0, 400, 120), ROOM);
            let r = Rect::new(20, 20, 200, height);
            let words = (label, Face::regular(size), INK);
            kit.native(&mut s, r, words, 32, State::default());
            s
        };
        let (with, without) = (paint("H"), paint(""));
        let rows = with.pixels().chunks(1600);
        let rows = rows.zip(without.pixels().chunks(1600)).enumerate();
        let mut inked = rows.filter(|(_, (a, b))| a != b).map(|(y, _)| y);
        assert_eq!(inked.next_back(), Some(foot), "{size}");
    }
}
