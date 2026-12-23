use super::*;
use crate::motion::Pose;
use crate::paint::{Color, Colours, Fit, Yuv};

const WINDOW: Rect = Rect::new(0, 0, 320, 240);
const SCRIM: Color = Color::rgba(10, 10, 12, 140);
const SHEET: Backdrop = Backdrop {
    blur: 12.,
    saturate: 0.9,
};
const CONFIRM: Backdrop = Backdrop {
    blur: 8.,
    saturate: 0.9,
};

/// A dark window with an orange block in one corner and a blue one in the
/// other, both cut by its edges.
fn room(s: &mut Surface) {
    s.clear(Color::rgb(24, 26, 33));
    s.fill(Rect::new(0, 0, 100, 120), Color::rgb(240, 120, 20));
    s.fill(Rect::new(200, 220, 120, 20), Color::rgb(40, 90, 250));
}

fn dialog(s: &mut Surface, how: Backdrop, opacity: f32) {
    s.group(Pose::faded(opacity), WINDOW, |s| {
        s.backdrop(WINDOW, 0, how);
        s.fill(WINDOW, SCRIM);
    });
}

fn at(s: &Surface, x: u32, y: u32) -> [u8; 4] {
    s.pixels().as_chunks::<4>().0[(y * s.device_width() + x) as usize]
}

/// The room under each dialog as Chrome 159 draws it on a GPU, at a few
/// pixels: the corners, across an edge and past it, along the window's
/// edges and where nothing is near.
#[test]
fn a_window_behind_a_dialog_looks_as_in_chrome() {
    #[rustfmt::skip]
    let chrome: [(f32, Backdrop, f32, [[u32; 5]; 12]); 6] = [
        (1., SHEET, 1., [
            [0, 0, 109, 60, 21], [50, 40, 109, 60, 21], [90, 40, 89, 51, 21], [99, 40, 64, 39, 21],
            [104, 40, 49, 32, 21], [120, 40, 20, 19, 21], [100, 120, 37, 27, 21], [0, 126, 43, 29, 21],
            [319, 239, 24, 43, 104], [260, 214, 19, 26, 51], [200, 230, 20, 29, 59], [160, 160, 16, 17, 21],
        ]),
        (1., CONFIRM, 1., [
            [0, 0, 109, 60, 21], [50, 40, 109, 60, 21], [90, 40, 98, 55, 21], [99, 40, 65, 39, 21],
            [104, 40, 42, 29, 21], [120, 40, 16, 17, 21], [100, 120, 37, 27, 21], [0, 126, 35, 26, 22],
            [319, 239, 25, 45, 112], [260, 214, 18, 24, 44], [200, 230, 20, 30, 65], [160, 160, 16, 17, 21],
        ]),
        (1., SHEET, 0.5, [
            [0, 0, 174, 90, 21], [50, 40, 174, 90, 21], [90, 40, 164, 85, 21], [99, 40, 152, 79, 21],
            [104, 40, 37, 29, 27], [120, 40, 22, 22, 27], [100, 120, 31, 27, 27], [0, 126, 34, 28, 27],
            [319, 239, 32, 66, 177], [260, 214, 21, 26, 42], [200, 230, 30, 59, 154], [160, 160, 20, 21, 27],
        ]),
        (1.5, SHEET, 1., [
            [0, 0, 109, 60, 21], [75, 60, 109, 60, 21], [135, 60, 88, 51, 21], [148, 60, 65, 40, 21],
            [156, 60, 49, 33, 21], [180, 60, 20, 19, 21], [150, 180, 38, 27, 21], [0, 189, 44, 30, 21],
            [478, 358, 24, 42, 103], [390, 321, 19, 26, 51], [300, 345, 20, 28, 58], [240, 240, 16, 17, 21],
        ]),
        (1.5, CONFIRM, 1., [
            [0, 0, 109, 60, 21], [75, 60, 109, 60, 21], [135, 60, 97, 55, 21], [148, 60, 67, 41, 21],
            [156, 60, 44, 30, 21], [180, 60, 17, 17, 21], [150, 180, 37, 27, 21], [0, 189, 36, 26, 21],
            [478, 358, 25, 45, 111], [390, 321, 18, 23, 44], [300, 345, 20, 30, 64], [240, 240, 16, 17, 21],
        ]),
        (1.5, SHEET, 0.5, [
            [0, 0, 174, 90, 21], [75, 60, 174, 90, 21], [135, 60, 164, 85, 21], [148, 60, 152, 80, 21],
            [156, 60, 37, 30, 27], [180, 60, 22, 22, 27], [150, 180, 31, 27, 27], [0, 189, 34, 28, 27],
            [478, 358, 32, 66, 176], [390, 321, 21, 26, 42], [300, 345, 30, 59, 154], [240, 240, 20, 21, 27],
        ]),
    ];
    for (scale, how, opacity, pixels) in chrome {
        let mut s = Surface::scaled(WINDOW.width, WINDOW.height, scale);
        room(&mut s);
        dialog(&mut s, how, opacity);
        for [x, y, r, g, b] in pixels {
            let got = at(&s, x, y);
            let delta = [r, g, b]
                .into_iter()
                .zip(got)
                .map(|(want, got)| want.abs_diff(got.into()))
                .max();
            assert!(
                delta <= Some(2),
                "{how:?} at {scale}, opacity {opacity}, ({x}, {y}): {got:?}, Chrome {:?}",
                [r, g, b]
            );
        }
    }
}

#[test]
fn a_sharp_edge_turns_into_the_normal_curve() {
    // White on the left half: at a distance d the blur is 255 times the
    // normal distribution's tail beyond d.
    for (scale, blur) in [
        (1., 8.),
        (1., 12.),
        (1.5, 8.),
        (1.5, 12.),
        (2., 12.),
        (2., 14.),
    ] {
        let mut s = Surface::scaled(400, 40, scale);
        s.clear(Color::rgb(0, 0, 0));
        s.fill(Rect::new(0, 0, 200, 40), Color::rgb(255, 255, 255));
        let how = Backdrop { blur, saturate: 1. };
        s.backdrop(Rect::new(0, 0, 400, 40), 0, how);
        let sigma = f64::from(blur * scale);
        let middle = (200. * scale) as i32;
        for d in (-70..70).step_by(3) {
            // The tail, summed from the pixel's middle outwards.
            let from = (f64::from(d) + 0.5) / sigma;
            let step = (6. - from).max(0.) / 2000.;
            let tail: f64 = (0..2000)
                .map(|i| from + (f64::from(i) + 0.5) * step)
                .map(|t| (-0.5 * t * t).exp() * step)
                .sum::<f64>()
                / std::f64::consts::TAU.sqrt();
            let got = at(&s, (middle + d) as u32, (20. * scale) as u32);
            let want = 255. * tail;
            assert!(
                (f64::from(got[0]) - want).abs() <= 2.,
                "blur {blur} at {scale}, {d} from the edge: {got:?}, not {want:.1}"
            );
        }
    }
}

#[test]
fn half_way_in_the_blurred_picture_is_half_of_what_shows() {
    let drawn = |draw: &dyn Fn(&mut Surface)| {
        let mut s = Surface::new(WINDOW.width, WINDOW.height);
        room(&mut s);
        draw(&mut s);
        s
    };
    let card = Rect::new(80, 60, 60, 80);
    let whole = |s: &mut Surface| {
        s.backdrop(WINDOW, 0, SHEET);
        s.fill(WINDOW, SCRIM);
        s.fill(card, Color::rgb(0, 160, 0));
    };
    let sharp = drawn(&|_| ());
    let open = drawn(&whole);
    let half = drawn(&|s| s.group(Pose::faded(0.5), WINDOW, whole));
    for (i, half) in half.pixels().iter().enumerate() {
        let want = (u32::from(sharp.pixels()[i]) + u32::from(open.pixels()[i])) as f32 / 2.;
        let off = (f32::from(*half) - want).abs();
        assert!(off <= 1., "byte {i}: {half}, not {want}");
    }
    // Nothing of the blur shows through the card.
    assert_eq!(at(&open, 100, 100), [0, 160, 0, 255]);
    // At rest there is no group, and the same is drawn.
    let rest = drawn(&|s| s.group(Pose::REST, WINDOW, whole));
    assert!(rest.pixels() == open.pixels());
}

#[test]
fn a_dialog_comes_and_goes_without_a_jump() {
    for scale in [1., 1.5] {
        let drawn = |pose: Option<Pose>| {
            let mut s = Surface::scaled(WINDOW.width, WINDOW.height, scale);
            room(&mut s);
            if let Some(pose) = pose {
                s.group(pose, WINDOW, |s| {
                    s.backdrop(WINDOW, 0, SHEET);
                    s.fill(WINDOW, SCRIM);
                    s.fill(Rect::new(80, 60, 60, 80), Color::rgb(0, 160, 0));
                });
            }
            s
        };
        let apart = |a: &Surface, b: &Surface| {
            let pixels = a.pixels().iter().zip(b.pixels());
            pixels.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
        };
        let (none, open) = (drawn(None), drawn(Some(Pose::REST)));
        // The last frame of the way in lies in a group, the next one does
        // not; and the last of the way out is followed by none at all.
        assert!(apart(&drawn(Some(Pose::faded(0.998))), &open) <= 1);
        assert!(apart(&drawn(Some(Pose::faded(0.002))), &none) <= 1);
        // One that also moves is a hundredth of a pixel from its place.
        let near = Pose::faded(0.998).moved(0., 0.012);
        assert!(apart(&drawn(Some(near)), &open) <= 4);
    }
}

#[test]
fn a_box_reads_what_is_behind_it_and_nothing_around() {
    let mut s = Surface::new(200, 100);
    s.clear(Color::rgb(255, 255, 255));
    // Black behind the box alone: it stays black to its edges.
    let dock = Rect::new(50, 30, 80, 40);
    s.fill(dock, Color::rgb(0, 0, 0));
    let how = Backdrop {
        blur: 14.,
        saturate: 1.2,
    };
    s.backdrop(dock, 18, how);
    assert_eq!(at(&s, 90, 30), [0, 0, 0, 255]);
    assert_eq!(at(&s, 50, 50), [0, 0, 0, 255]);
    assert_eq!(at(&s, 49, 50), [255, 255, 255, 255]);
    // White behind its corners as well: the rounded corner is not covered.
    let mut s = Surface::new(200, 100);
    s.clear(Color::rgb(255, 255, 255));
    s.fill(Rect::new(60, 30, 60, 40), Color::rgb(0, 0, 0));
    s.backdrop(dock, 18, how);
    assert_eq!(at(&s, 50, 30), [255, 255, 255, 255]);
    assert!(at(&s, 50, 50)[0] < 255);
}

#[test]
fn a_dialog_that_moves_in_leaves_the_strip_above_it_sharp() {
    let mut s = Surface::new(WINDOW.width, WINDOW.height);
    room(&mut s);
    let sharp = at(&s, 99, 3);
    let pose = Pose::faded(0.5).moved(0., 6.);
    s.group(pose, WINDOW, |s| s.backdrop(WINDOW, 0, SHEET));
    assert_eq!(at(&s, 99, 3), sharp);
    // Below, the picture behind stays in its place: only the box moves.
    let mut still = Surface::new(WINDOW.width, WINDOW.height);
    room(&mut still);
    still.group(Pose::faded(0.5), WINDOW, |s| s.backdrop(WINDOW, 0, SHEET));
    for (x, y) in [(99, 60), (110, 60), (50, 100), (50, 125), (260, 200)] {
        for (a, b) in at(&s, x, y).into_iter().zip(at(&still, x, y)) {
            assert!(a.abs_diff(b) <= 1, "({x}, {y})");
        }
    }
}

#[test]
fn a_recorder_says_what_each_blur_shows() {
    let mut s = Surface::scaled_recorder(WINDOW.width, WINDOW.height, 1.5, 4096);
    s.reset();
    room(&mut s);
    assert!(s.backdrops().is_empty());
    let commands = s.commands().len();
    s.backdrop(WINDOW, 0, SHEET);
    dialog(&mut s, CONFIRM, 0.5);
    // One that does not show at all.
    dialog(&mut s, CONFIRM, 0.);
    let whole = Rect::new(0, 0, 480, 360);
    let [rest, group] = s.backdrops() else {
        panic!("{:?}", s.backdrops());
    };
    assert_eq!(
        (rest.command, rest.within, rest.sigma),
        (commands, None, 18.)
    );
    assert_eq!((group.within, group.sigma), (Some(0), 12.));
    for b in [rest, group] {
        assert_eq!((b.region, b.rect, b.moved), (whole, whole, [0.; 2]));
        assert_eq!(s.commands()[b.command].color, Color::default());
    }
    assert_eq!(s.layers()[0].commands.start, group.command);
    s.reset();
    assert!(s.backdrops().is_empty());
}

#[test]
fn a_packing_lasts_until_places_are_given_again() {
    let mut s = Surface::recorder(200, 100);
    let draw = |s: &mut Surface, text| {
        s.reset();
        crate::text::draw(s, 4, 4, text, 14, Color::rgb(255, 255, 255));
        s.packing()
    };
    let first = draw(&mut s, "Pokój");
    // A new letter takes a new place and leaves the others theirs.
    assert_eq!(draw(&mut s, "Kanał główny"), first);
    s.repack();
    let second = draw(&mut s, "Pokój");
    assert_ne!(second, first);
    // Another recorder's places are its own.
    assert_ne!(draw(&mut Surface::recorder(200, 100), "Pokój"), second);
}

#[test]
fn a_video_behind_is_blurred_too() {
    let (width, height) = (64, 64);
    let size = (width * height) as usize;
    // Its left half white, its right half black.
    let mut data: Vec<u8> = (0..size)
        .map(|i| if i % 64 < 32 { 235 } else { 16 })
        .collect();
    data.resize(size + 2 * size / 4, 128);
    let film = Yuv {
        width,
        height,
        stream: 1,
        serial: 1,
        colours: Colours::default(),
        data: data.into(),
    };
    let mut s = Surface::new(128, 128);
    s.clear(Color::rgb(0, 0, 0));
    assert!(s.video(Rect::new(0, 0, 128, 128), &film, Fit::Cover, 0));
    s.backdrop(Rect::new(0, 0, 128, 128), 0, CONFIRM);
    assert!(at(&s, 63, 64)[0].abs_diff(131) <= 6);
    assert!(at(&s, 0, 64)[0] >= 254);
}
