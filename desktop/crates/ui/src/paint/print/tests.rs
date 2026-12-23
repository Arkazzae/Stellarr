use super::*;
use crate::motion::{Pose, Reduce};
use crate::paint::tests::{block, crowd, replayed};
use crate::paint::{Backdrop, Colours, Fit, Picture, Yuv};

const CARD: Rect = Rect::new(20, 10, 60, 50);

/// A sprite of the frame's own, each pixel another.
fn sprite(seed: u8) -> Vec<u8> {
    (0..8 * 8 * 4).map(|i| i as u8 ^ seed).collect()
}

const BLUR: Backdrop = Backdrop {
    blur: 2.,
    saturate: 0.9,
};

/// Text, a sprite, a kept picture, a video, groups in a group and blurs.
fn card(s: &mut Surface) {
    s.backdrop(CARD, 8, BLUR);
    s.rounded(CARD, 8, Color::rgb(40, 44, 52));
    crate::text::draw(s, 26, 18, "Kanał", 14, Color::rgb(230, 231, 235));
    s.bitmap(Rect::new(24, 34, 8, 8), 8, 8, &sprite(3), false);
    let kept = Picture {
        id: 7,
        version: 1,
        width: 8,
        height: 8,
        rgba: &sprite(5),
    };
    s.kept_bitmap(Rect::new(34, 34, 8, 8), kept, true);
    s.group(Pose::faded(0.5), CARD, |s| {
        s.cover(Rect::new(44, 34, 8, 8), 8, 8, &sprite(9), 2);
        s.group(Pose::REST.moved(1., 2.), CARD, |s| {
            s.backdrop(Rect::new(30, 20, 20, 20), 4, BLUR);
            s.fill(CARD, Color::rgb(9, 9, 9))
        });
    });
    let video = Yuv {
        width: 4,
        height: 4,
        stream: 1,
        serial: 1,
        colours: Colours::default(),
        data: vec![90; 24].into(),
    };
    s.video(Rect::new(54, 34, 8, 8), &video, Fit::Cover, 0);
}

/// What lies under the card, more of it in every frame.
fn room(s: &mut Surface, rows: i32) {
    s.clear(Color::rgb(24, 26, 33));
    for i in 0..rows {
        s.bitmap(
            Rect::new(0, 9 * i, 8, 8),
            8,
            8,
            &sprite(100 + i as u8),
            false,
        );
        let row = Pose::faded(0.3);
        s.group(row, CARD, |s| {
            s.fill(Rect::new(0, 9 * i, 90, 8), Color::rgb(1, 2, 3))
        });
    }
}

fn window(scale: f32) -> Surface {
    Surface::scaled_recorder(100, 80, scale, 8192)
}

/// A frame at `now` with the card in it, `faded` so much.
fn frame(s: &mut Surface, now: u64, open: bool, faded: f32) {
    s.frame(now, Reduce::Off);
    s.reset();
    room(s, 1 + now as i32);
    let pose = Pose::faded(faded).moved(0., 8. * (1. - faded));
    s.group(pose, CARD, |s| s.again("card", 1, open, card));
}

fn same(a: &Surface, b: &Surface) {
    assert_eq!(a.commands(), b.commands());
    assert_eq!(a.layers(), b.layers());
    assert!(a.sprites() == b.sprites());
    let videos = |s: &Surface| -> Vec<_> {
        let of = |v: &Video| (v.command, v.frame.serial, v.rect, v.dest);
        s.videos().iter().map(of).collect()
    };
    assert_eq!(videos(a), videos(b));
    // How far the sprites under one reach is only known roughly again.
    let behinds = |s: &Surface| -> Vec<_> {
        let of = |b: &Behind| Behind {
            sprites: 0,
            ..b.clone()
        };
        s.backdrops().iter().map(of).collect()
    };
    assert_eq!(behinds(a), behinds(b));
    for (a, b) in a.backdrops().iter().zip(b.backdrops()) {
        assert!(a.sprites >= b.sprites);
    }
}

#[test]
fn a_closed_overlay_goes_out_as_it_was_drawn_last() {
    for scale in [1., 1.5] {
        let (mut s, mut still) = (window(scale), window(scale));
        for s in [&mut s, &mut still] {
            frame(s, 0, true, 1.);
            frame(s, 1, true, 0.8);
        }
        // Under it the room goes on, so its places in the frame move.
        for (now, faded) in [(2, 0.7), (3, 1.), (4, 0.1)] {
            frame(&mut s, now, false, faded);
            frame(&mut still, now, true, faded);
            assert!(s.commands().len() > 15 && s.videos().len() == 1);
            assert_eq!(s.backdrops().len(), 2);
            same(&s, &still);
        }
        // Opened again it is drawn anew, and leaves anew.
        for s in [&mut s, &mut still] {
            frame(s, 5, true, 1.);
        }
        frame(&mut s, 6, false, 0.5);
        frame(&mut still, 6, true, 0.5);
        same(&s, &still);
    }
}

#[test]
fn a_group_that_does_not_show_hides_it_too() {
    let mut s = window(1.);
    frame(&mut s, 0, true, 1.);
    frame(&mut s, 1, false, 0.);
    let mut alone = window(1.);
    room(&mut alone, 2);
    assert_eq!(s.commands(), alone.commands());
    // It was only hidden, and shows when the group does.
    frame(&mut s, 2, false, 0.5);
    assert_eq!(s.videos().len(), 1);
}

#[test]
fn one_not_asked_for_is_forgotten() {
    let mut s = window(1.);
    frame(&mut s, 0, true, 1.);
    s.frame(1, Reduce::Off);
    s.reset();
    room(&mut s, 2);
    let alone = s.commands().len();
    s.frame(2, Reduce::Off);
    s.reset();
    room(&mut s, 2);
    s.again("card", 1, false, card);
    assert_eq!(s.commands().len(), alone);
}

#[test]
fn a_picture_whose_masks_are_gone_is_not_drawn() {
    let mut s = window(1.);
    // A packing of its own, in a window that takes over the old one's motion.
    let bare = |s: &Surface| s.commands().iter().all(|c| c.mask.is_none());
    frame(&mut s, 0, true, 1.);
    frame(&mut s, 1, false, 1.);
    assert!(!bare(&s));
    let mut other = window(1.25);
    other.follow(&s);
    frame(&mut other, 2, false, 1.);
    assert!(bare(&other));
    s.repack();
    frame(&mut s, 2, false, 1.);
    assert!(bare(&s));
}

#[test]
fn a_full_atlas_does_not_cut_an_exit_short() {
    let words = |s: &mut Surface, y: i32, text: &str, size: u32| {
        crate::text::draw(s, 2, y, text, size, Color::rgb(230, 231, 235));
    };
    for scale in [1., 1.5] {
        let mut s = window(scale);
        let mut frame = |now, open: Option<bool>, text: &str, full: bool| {
            let paint = |s: &mut Surface| {
                s.clear(Color::rgb(24, 26, 33));
                if full {
                    crowd(s);
                    for (i, tall) in [512, 256, 128, 64, 32, 16].into_iter().enumerate() {
                        block(s, 100 + i as u64, tall);
                    }
                }
                if let Some(open) = open {
                    s.again("card", 1, open, |s| words(s, 4, "Zamknij kartę", 15));
                }
                words(s, 40, text, 30);
            };
            s.frame(now, Reduce::Off);
            s.draw_frame(paint);
            let mut cpu = Surface::scaled(100, 80, scale);
            cpu.clear(Color::rgb(24, 26, 33));
            if open.is_some() {
                words(&mut cpu, 4, "Zamknij kartę", 15);
            }
            words(&mut cpu, 40, text, 30);
            assert!(replayed(&s).pixels() == cpu.pixels(), "{now} at {scale}");
            let fills = s.commands().iter().filter(|c| c.mask.is_none()).count();
            (s.atlas_overflowed(), fills > 20)
        };
        assert_eq!(frame(0, Some(true), ".", false), (false, false));
        // It leaves while others take all the room there is: they are drawn
        // as fills, and its masks stay.
        assert_eq!(frame(1, Some(false), "Inne", true), (true, true));
        assert_eq!(frame(2, Some(false), "Słowa", false), (true, true));
        // Once it is gone the atlas starts over.
        assert_eq!(frame(3, None, "Słowa", false), (false, false));
    }
}

#[test]
fn without_a_clock_only_the_open_overlay_is_drawn() {
    let mut s = window(1.);
    s.again("card", 1, true, card);
    assert!(!s.commands().is_empty());
    s.reset();
    s.again("card", 1, false, card);
    assert!(s.commands().is_empty());
    let mut cpu = Surface::new(100, 80);
    cpu.frame(0, Reduce::Off);
    cpu.again("card", 1, false, card);
    assert!(cpu.pixels().iter().all(|&b| b == 0));
}
