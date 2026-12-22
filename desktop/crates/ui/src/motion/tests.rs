use super::*;
use crate::paint::{Rect, Surface};

const LINE: Timing = Timing::new(100, Curve::Linear);

fn window() -> Surface {
    Surface::new(8, 8)
}

#[test]
fn curves_follow_css() {
    for (curve, x, y) in [
        (Curve::Linear, 0.3, 0.3),
        (EASE, 0.5, 0.8024),
        (EASE_IN, 0.5, 0.3154),
        (EASE_OUT, 0.5, 0.6846),
        (EASE_IN_OUT, 0.5, 0.5),
        (STANDARD, 0.2, 0.5),
        (STANDARD, 0.5, 0.8778),
        (Curve::Steps(4), 0.24, 0.),
        (Curve::Steps(4), 0.26, 0.25),
        (Curve::Steps(4), 1., 1.),
    ] {
        let at = curve.at(x);
        assert!((at - y).abs() < 0.001, "{curve:?} at {x}: {at}");
    }
}

#[test]
fn a_value_eases_to_its_target_and_rests() {
    let mut s = window();
    let mut at = |now, target: f32| {
        s.frame(now, Reduce::Off);
        (s.ease("x", 1, target, LINE), s.next_frame())
    };
    // New to the window: at its target, with nothing to wait for.
    assert_eq!(at(0, 0.), (0., None));
    assert_eq!(at(1000, 1.), (0., Some(1000)));
    assert_eq!(at(1050, 1.), (0.5, Some(1050)));
    assert_eq!(at(1100, 1.), (1., None));
    assert_eq!(at(5000, 1.), (1., None));
}

#[test]
fn going_back_takes_as_long_as_was_spent_coming() {
    let mut s = window();
    let mut at = |now, target: f32| {
        s.frame(now, Reduce::Off);
        s.ease("x", 1, target, LINE)
    };
    at(0, 0.);
    at(0, 1.);
    assert_eq!(at(25, 1.), 0.25);
    assert_eq!(at(25, 0.), 0.25);
    assert!((at(35, 0.) - 0.15).abs() < 1e-5);
    // Turned a third time, it takes what is left: 85 ms for 0.85.
    assert!((at(35, 1.) - 0.15).abs() < 1e-5);
    assert!((at(45, 1.) - 0.25).abs() < 1e-5);
    assert!(at(119, 1.) < 1.);
    assert_eq!(at(120, 1.), 1.);
    // A target other than the way back takes the whole time.
    at(120, 0.);
    let there = at(170, 0.);
    assert_eq!((there, at(170, 2.)), (0.5, 0.5));
    assert_eq!(at(220, 2.), 1.25);
    assert_eq!(at(270, 2.), 2.);
}

#[test]
fn a_delay_holds_the_start_and_wakes_once() {
    let mut s = window();
    let late = LINE.after(50);
    let mut at = |now, target: f32| {
        s.frame(now, Reduce::Off);
        (s.ease("x", 1, target, late), s.next_frame())
    };
    at(0, 0.);
    assert_eq!(at(10, 1.), (0., Some(60)));
    assert_eq!(at(60, 1.), (0., Some(60)));
    assert_eq!(at(110, 1.), (0.5, Some(110)));
    assert_eq!(at(160, 1.), (1., None));
}

#[test]
fn an_element_comes_in_from_its_starting_style() {
    let mut s = window();
    let mut at = |now, id: u32| {
        s.frame(now, Reduce::Off);
        s.ease_in("card", id, Pose::faded(0.).moved(0., 8.), Pose::REST, LINE)
    };
    assert_eq!(at(0, 1), Pose::faded(0.).moved(0., 8.));
    assert_eq!(at(50, 1), Pose::faded(0.5).moved(0., 4.));
    assert_eq!(at(100, 1), Pose::REST);
    // Another element comes in anew, and the first one, gone for a frame,
    // does too.
    assert_eq!(at(100, 2).opacity, 0.);
    assert_eq!(at(200, 1).opacity, 0.);
}

#[test]
fn a_surface_without_a_clock_shows_everything_at_rest() {
    const IN: Keyframes<f32> = Keyframes::new(100, EASE, 1., &[(0., 0.), (1., 1.)]);
    let mut s = window();
    assert_eq!(s.ease("x", 1, 0.3, LINE), 0.3);
    assert_eq!(s.ease_in("y", 1, 0., 1., LINE), 1.);
    assert_eq!(s.play("z", 1, &IN), 1.);
    assert_eq!(s.next_frame(), None);
}

#[test]
fn keyframes_run_once_loop_and_go_back() {
    const ONCE: Keyframes<f32> =
        Keyframes::new(100, Curve::Linear, 9., &[(0., 0.), (0.5, 10.), (1., 0.)]);
    let at = |frames: &Keyframes<f32>, ms| frames.at(ms, Reduce::Off);
    assert_eq!(at(&ONCE, 25), (5., Next::Frame));
    assert_eq!(at(&ONCE, 50), (10., Next::Frame));
    assert_eq!(at(&ONCE, 100), (9., Next::Never));
    let spin = ONCE.forever();
    assert_eq!(at(&spin, 1025), (5., Next::Frame));
    // As the typing dots: part of the way in when they appear.
    assert_eq!(at(&spin.after(-25), 0), (5., Next::Frame));
    const RISE: Keyframes<f32> = Keyframes::new(100, Curve::Linear, 9., &[(0., 0.), (1., 1.)]);
    let swing = RISE.forever().alternate();
    assert_eq!(at(&swing, 25).0, 0.25);
    assert_eq!(at(&swing, 125).0, 0.75);
    // Before its delay is over an element looks as without the animation,
    // or, filled both ways, as at its start, and holds its end.
    assert_eq!(at(&RISE.after(40), 10), (9., Next::In(30)));
    assert_eq!(at(&RISE.both().after(40), 10), (0., Next::In(30)));
    assert_eq!(at(&RISE.both(), 100), (1., Next::Never));
    assert_eq!(at(&spin.every(33), 25), (5., Next::In(33)));
}

#[test]
fn nothing_is_drawn_again_while_keyframes_hold_a_value() {
    // The web's `jumpFlash`: held for most of its time, then gone.
    const HELD: Keyframes<f32> =
        Keyframes::new(1200, Curve::Linear, 0., &[(0., 1.), (0.75, 1.), (1., 0.)]);
    let at = |frames: &Keyframes<f32>, ms| frames.at(ms, Reduce::Off);
    assert_eq!(at(&HELD, 0), (1., Next::In(900)));
    assert_eq!(at(&HELD, 500), (1., Next::In(400)));
    assert_eq!(at(&HELD, 900), (1., Next::Frame));
    assert_eq!(at(&HELD, 1050), (0.5, Next::Frame));
    // The way back holds at its end.
    let swing = HELD.forever().alternate();
    assert_eq!(at(&swing, 1350), (0.5, Next::Frame));
    assert_eq!(at(&swing, 1600), (1., Next::In(800)));
    assert_eq!(at(&HELD.every(33), 890), (1., Next::In(33)));
}

#[test]
fn a_loop_keeps_its_time_while_drawn() {
    const SPIN: Keyframes<f32> =
        Keyframes::new(1000, Curve::Linear, 0., &[(0., 0.), (1., 360.)]).forever();
    let mut s = window();
    s.frame(500, Reduce::Off);
    assert_eq!(s.play("spin", "a", &SPIN), 0.);
    s.frame(750, Reduce::Off);
    assert_eq!(s.play("spin", "a", &SPIN), 90.);
    assert_eq!(s.play("spin", "b", &SPIN), 0.);
    assert_eq!(s.play_from(250, &SPIN), 180.);
    assert_eq!(s.next_frame(), Some(750));
    // Nothing drawn, nothing to wait for.
    s.frame(800, Reduce::Off);
    assert_eq!(s.next_frame(), None);
}

#[test]
fn reduced_motion_does_what_the_web_does() {
    const PULSE: Keyframes<f32> =
        Keyframes::new(100, Curve::Linear, 1., &[(0., 0.), (1., 0.5)]).forever();
    let still = |frames: &Keyframes<f32>, reduce| frames.at(50, reduce);
    // The account's setting stops every loop; the system's changes only
    // the rules that say so.
    assert_eq!(still(&PULSE, Reduce::Setting), (1., Next::Never));
    assert_eq!(still(&PULSE, Reduce::System), (0.25, Next::Frame));
    assert_eq!(
        still(&PULSE.calm(Calm::None), Reduce::System),
        (1., Next::Never)
    );
    let slow = PULSE.calm(Calm::Slower(200));
    assert_eq!(still(&slow, Reduce::System), (0.125, Next::Frame));
    assert_eq!(still(&PULSE.both(), Reduce::Setting), (0.5, Next::Never));
    let mut s = window();
    for (reduce, timing, moved) in [
        (Reduce::Setting, LINE, false),
        (Reduce::System, LINE, true),
        (Reduce::System, LINE.calm(Calm::None), false),
    ] {
        s.frame(0, reduce);
        s.frame(1, reduce);
        s.ease("x", 1, 0., timing);
        s.frame(2, reduce);
        let value = s.ease("x", 1, 1., timing);
        assert_eq!(value == 0., moved, "{reduce:?} {timing:?}");
        assert_eq!(s.next_frame().is_some(), moved);
    }
    // Turned on in the middle of one, it lands.
    s.frame(10, Reduce::Off);
    s.ease("y", 1, 0., LINE);
    s.frame(20, Reduce::Off);
    s.ease("y", 1, 1., LINE);
    s.frame(30, Reduce::Setting);
    assert_eq!(s.ease("y", 1, 1., LINE), 1.);
}

#[test]
fn colours_mix_as_the_browser_mixes_oklch() {
    let half = |a: Color, b: Color| Color::unlane(mix(a.lane(), b.lane(), 0.5));
    let grey = half(Color::rgb(0, 0, 0), Color::rgb(255, 255, 255));
    assert_eq!(grey, Color::rgb(99, 99, 99));
    // Coming from nothing a colour keeps its own.
    let red = Color::rgb(255, 0, 0);
    assert_eq!(half(Color::default(), red), Color::rgba(255, 0, 0, 128));
    for c in [red, Color::rgb(32, 34, 41), Color::rgba(250, 60, 67, 36)] {
        assert_eq!(Color::unlane(c.lane()), c);
    }
}

#[test]
fn a_closed_overlay_is_painted_until_its_exit_ends() {
    let mut s = window();
    let mut held = Held::new();
    type Seen = (Option<(&'static str, bool)>, Option<u64>);
    fn shown(held: &Held<&'static str>, s: &mut Surface, now: u64) -> Seen {
        s.frame(now, Reduce::Off);
        let value = held.shown(s, 200).map(|(v, open)| (*v, open));
        (value, s.next_frame())
    }
    assert_eq!(shown(&held, &mut s, 0), (None, None));
    held.open("card");
    assert_eq!(shown(&held, &mut s, 10), (Some(("card", true)), None));
    held.close();
    // Gone at once for everything but painting.
    assert_eq!(held.get(), None);
    assert_eq!(shown(&held, &mut s, 20), (Some(("card", false)), Some(220)));
    held.sweep(100, 200);
    assert_eq!(
        shown(&held, &mut s, 219),
        (Some(("card", false)), Some(220))
    );
    assert_eq!(shown(&held, &mut s, 220), (None, None));
    held.sweep(220, 200);
    assert!(held.take().is_none());
    // Opened again while it leaves, it is simply open.
    held.open("one");
    held.close();
    shown(&held, &mut s, 300);
    held.open("two");
    assert_eq!(shown(&held, &mut s, 310), (Some(("two", true)), None));
}

#[test]
fn an_overlay_lingers_with_what_it_showed_last() {
    let mut s = window();
    let mut at = |now, value: Option<&'static str>| {
        s.frame(now, Reduce::Off);
        (s.linger("card", (), value, 200), s.next_frame())
    };
    assert_eq!(at(0, None), (None, None));
    assert_eq!(at(10, Some("one")), (Some(("one", true)), None));
    assert_eq!(at(20, Some("two")), (Some(("two", true)), None));
    assert_eq!(at(30, None), (Some(("two", false)), Some(230)));
    assert_eq!(at(229, None), (Some(("two", false)), Some(230)));
    assert_eq!(at(230, None), (None, None));
    // Opened again while it leaves, it is simply open.
    at(300, Some("one"));
    at(310, None);
    assert_eq!(at(320, Some("three")), (Some(("three", true)), None));
    // Without a clock there is no exit to wait for.
    assert_eq!(window().linger("card", (), None::<u8>, 200), None);
}

#[test]
fn a_place_keeps_its_elements_apart_from_anothers() {
    let mut s = window();
    let mut at = |now, place: &str, down: i32, target: f32| {
        s.frame(now, Reduce::Off);
        let outside = s.ease("x", (3, 3), 0., LINE);
        assert_eq!(outside, 0.);
        s.place(place, (0, down), |s| {
            let spot = s.spot(Rect::new(3, 3 + down, 1, 1));
            assert_eq!(spot, (3, 3));
            s.ease("x", spot, target, LINE)
        })
    };
    assert_eq!(at(0, "one", 0, 0.), 0.);
    // Scrolled meanwhile, it is still the same element.
    assert_eq!(at(10, "one", 0, 1.), 0.);
    assert_eq!(at(60, "one", -40, 1.), 0.5);
    // What another place has at that spot has not moved.
    assert_eq!(at(70, "two", 0, 0.), 0.);
    assert_eq!(at(80, "one", 0, 1.), 1.);
    // One in another is told apart by both.
    s.frame(90, Reduce::Off);
    let inner = |s: &mut Surface, target| s.place("in", (0, 0), |s| s.ease("x", 0, target, LINE));
    assert_eq!(s.place("one", (0, 0), |s| inner(s, 1.)), 1.);
    assert_eq!(s.place("two", (0, 0), |s| inner(s, 0.)), 0.);
    assert_eq!(s.spot(Rect::new(3, 3, 1, 1)), (3, 3));
}
