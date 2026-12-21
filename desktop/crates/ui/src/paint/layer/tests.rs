use super::*;
use crate::{motion::Reduce, paint::Color};

const CARD: Rect = Rect::new(20, 20, 60, 40);

fn card(s: &mut Surface) {
    s.shadow(CARD, 8, 4, 12, Color::rgba(0, 0, 0, 120));
    s.rounded(CARD, 8, Color::rgb(40, 44, 52));
    crate::text::draw(s, 26, 28, "Kanał", 14, Color::rgb(230, 231, 235));
}

fn drawn(scale: f32, draw: impl FnOnce(&mut Surface)) -> Surface {
    let mut s = Surface::scaled(100, 80, scale);
    s.clear(Color::rgb(24, 26, 33));
    draw(&mut s);
    s
}

fn at(s: &Surface, x: u32, y: u32) -> [u8; 4] {
    s.pixels().as_chunks::<4>().0[(y * s.device_width() + x) as usize]
}

#[test]
fn at_rest_a_group_draws_as_if_it_were_not_there() {
    for scale in [1., 1.25, 1.5, 2.] {
        let plain = drawn(scale, card);
        let grouped = drawn(scale, |s| s.group(Pose::REST, CARD, card));
        assert!(plain.pixels() == grouped.pixels(), "at {scale}");
    }
    let mut list = Surface::recorder(100, 80);
    list.group(Pose::REST, CARD, card);
    assert!(list.layers().is_empty() && !list.commands().is_empty());
}

#[test]
fn a_faded_group_lets_through_what_is_behind_it_once() {
    let s = drawn(1., |s| {
        s.group(Pose::faded(0.5), CARD, |s| {
            s.fill(CARD, Color::rgb(255, 0, 0));
            s.fill(Rect::new(30, 30, 20, 20), Color::rgb(0, 200, 0));
        })
    });
    // Half of what is on top, with nothing of the red under it.
    assert_eq!(at(&s, 40, 40), [12, 113, 17, 255]);
    assert_eq!(at(&s, 25, 25), [140, 13, 17, 255]);
    assert_eq!(at(&s, 5, 5), [24, 26, 33, 255]);
}

#[test]
fn a_group_moves_and_scales_about_its_origin() {
    let red = Color::rgb(255, 0, 0);
    for scale in [1., 1.5, 2.] {
        // Whole device pixels: the same picture, elsewhere.
        let there = Rect::new(CARD.x + 4, CARD.y - 6, CARD.width, CARD.height);
        let moved = Pose::REST.moved(4., -6.);
        let a = drawn(scale, |s| s.group(moved, CARD, |s| s.fill(CARD, red)));
        let b = drawn(scale, |s| s.fill(there, red));
        assert!(a.pixels() == b.pixels(), "at {scale}");
        // To half its size about the middle, then the top left.
        for (origin, there) in [
            ((0.5, 0.5), Rect::new(35, 30, 30, 20)),
            ((0., 0.), Rect::new(20, 20, 30, 20)),
        ] {
            let half = Pose::REST.scaled(0.5);
            let a = drawn(scale, |s| {
                s.group_about(half, CARD, origin, |s| s.fill(CARD, red))
            });
            let b = drawn(scale, |s| s.fill(there, red));
            let differ = a.pixels().iter().zip(b.pixels()).filter(|(a, b)| a != b);
            // Only where an edge falls between pixels.
            assert!(differ.count() < 1000, "at {scale} about {origin:?}");
            let middle = |s: &Surface| {
                let (x, y) = (there.x as u32 + 15, there.y as u32 + 10);
                at(s, (x as f32 * scale) as u32, (y as f32 * scale) as u32)
            };
            assert_eq!(middle(&a), middle(&b));
        }
    }
}

#[test]
fn a_quarter_turn_is_exact() {
    let square = Rect::new(20, 20, 40, 40);
    let bar = Rect::new(20, 20, 40, 10);
    let red = Color::rgb(255, 0, 0);
    let a = drawn(1., |s| {
        s.group(Pose::REST.turned(90.), square, |s| s.fill(bar, red))
    });
    let b = drawn(1., |s| s.fill(Rect::new(50, 20, 10, 40), red));
    assert!(a.pixels() == b.pixels());
}

#[test]
fn a_group_stays_inside_the_clip_around_it() {
    let clip = Rect::new(0, 0, 100, 30);
    let s = drawn(1., |s| {
        s.with_clip(clip, |s| {
            s.group(Pose::faded(0.5).moved(0., 5.), CARD, |s| {
                s.fill(CARD, Color::rgb(255, 0, 0))
            })
        })
    });
    assert_eq!(at(&s, 40, 24), [24, 26, 33, 255]);
    assert_eq!(at(&s, 40, 29), [140, 13, 17, 255]);
    assert_eq!(at(&s, 40, 30), [24, 26, 33, 255]);
}

#[test]
fn nothing_of_an_invisible_group_is_drawn_but_its_motion_goes_on() {
    let bare = drawn(1., |_| {});
    for pose in [Pose::faded(0.), Pose::REST.scaled(0.)] {
        let mut s = drawn(1., |_| {});
        s.frame(0, Reduce::Off);
        s.group(pose, CARD, |s| {
            card(s);
            s.wake(40);
        });
        assert!(s.pixels() == bare.pixels());
        assert_eq!(s.next_frame(), Some(40));
        let mut list = Surface::recorder(100, 80);
        list.group(pose, CARD, card);
        assert!(list.commands().is_empty() && list.layers().is_empty());
    }
}

#[test]
fn a_recorder_lists_groups_inner_ones_first() {
    let mut list = Surface::recorder(100, 80);
    let red = Color::rgb(255, 0, 0);
    list.fill(Rect::new(0, 0, 100, 80), red);
    list.group(Pose::faded(0.5), CARD, |s| {
        s.fill(CARD, red);
        for x in [20, 50] {
            let part = Rect::new(x, 20, 10, 10);
            s.group(Pose::faded(0.5).moved(0., 30.), part, |s| s.fill(part, red));
        }
        // Moved out of the window: nothing of it is left.
        s.group(Pose::REST.moved(500., 0.), CARD, |s| s.fill(CARD, red));
    });
    let commands: Vec<_> = list.layers().iter().map(|l| l.commands.clone()).collect();
    assert_eq!(commands, [2..3, 3..4, 1..4]);
    let within: Vec<_> = list.layers().iter().map(|l| l.within).collect();
    assert_eq!(within, [Some(2), Some(2), None]);
    assert_eq!(list.commands().len(), 4);
    // The outer one covers its own card and where the inner ones went.
    let area = list.layers()[2].area;
    assert!(
        area.y == 20 && area.y + area.height as i32 >= 60,
        "{area:?}"
    );
    list.reset();
    assert!(list.layers().is_empty());
}
