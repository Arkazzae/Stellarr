use super::*;
use crate::motion::Pose;

const WHITE: Color = Color::rgb(255, 255, 255);

fn pixel(surface: &Surface, x: usize, y: usize) -> [u8; 4] {
    surface.pixels().as_chunks::<4>().0[y * surface.width() as usize + x]
}

#[test]
fn straight_alpha_preserves_color_and_composes_over_transparency() {
    let mut surface = Surface::new(1, 1);
    let rect = Rect::new(0, 0, 1, 1);
    surface.clear(Color::rgba(7, 9, 13, 0));
    surface.fill(rect, Color::rgba(0, 0, 255, 128));
    assert_eq!(surface.pixels(), [0, 0, 255, 128]);
    surface.fill(rect, Color::rgba(255, 0, 0, 128));
    assert_eq!(surface.pixels(), [170, 0, 85, 192]);
    surface.clear(WHITE);
    surface.fill(rect, Color::rgba(255, 0, 0, 128));
    assert_eq!(surface.pixels(), [255, 127, 127, 255]);
}

#[test]
fn clipped_mask_keeps_stride_and_multiplies_alpha() {
    let mut surface = Surface::new(2, 1);
    let rect = Rect::new(-1, -1, 4, 2);
    surface.mask(rect, &[255; 7], WHITE);
    assert_eq!(surface.pixels(), [0; 8]);
    surface.mask(
        rect,
        &[0, 0, 0, 0, 255, 128, 0, 255],
        Color::rgba(28, 67, 45, 128),
    );
    assert_eq!(surface.pixels(), [28, 67, 45, 64, 0, 0, 0, 0]);
}

#[test]
fn huge_coordinates_and_empty_bounds_do_not_wrap() {
    let huge = Rect::new(i32::MIN, i32::MIN, u32::MAX, u32::MAX);
    assert_eq!(huge.intersection(Rect::new(i32::MAX, 0, 1, 1)), None);
    let mut surface = Surface::new(3, 2);
    surface.rounded(huge, u32::MAX, WHITE);
    surface.border(huge, u32::MAX, 1, Color::rgb(0, 0, 0));
    surface.with_clip(Rect::new(3, 0, 1, 2), |s| s.clear(Color::default()));
    assert_eq!(surface.pixels(), [255; 24]);
    Surface::new(0, u32::MAX).fill(huge, WHITE);
}

#[test]
fn rounded_stroke_has_symmetric_antialiasing_and_a_clear_center() {
    let mut surface = Surface::new(10, 10);
    let rect = Rect::new(0, 0, 10, 10);
    surface.border(rect, 5, 1, WHITE);
    assert_eq!(pixel(&surface, 0, 0)[3], 0);
    assert_eq!(pixel(&surface, 5, 5)[3], 0);
    assert!((1..255).contains(&pixel(&surface, 2, 0)[3]));
    let mut sum = 0;
    for y in 0..10 {
        for x in 0..10 {
            let rgba = pixel(&surface, x, y);
            assert_eq!(rgba, pixel(&surface, 9 - x, 9 - y));
            sum += rgba[3] as u32;
        }
    }
    let area = sum as f64 / 255.0;
    assert!((area - 9.0 * std::f64::consts::PI).abs() < 0.1);
}

#[test]
fn thin_strokes_match_outer_minus_inner_coverage() {
    for radius in [0, 1, 5, 9, u32::MAX] {
        for t in [1, 4, 9, 10] {
            let rect = Rect::new(0, 0, 23, 20);
            let mut ring = Surface::new(23, 20);
            let mut outer = Surface::new(23, 20);
            let mut inner = Surface::new(23, 20);
            ring.border(rect, radius, t, WHITE);
            outer.rounded(rect, radius, WHITE);
            inner.rounded(
                Rect::new(t as i32, t as i32, 23 - 2 * t, 20 - 2 * t),
                radius.saturating_sub(t),
                WHITE,
            );
            for i in (3..ring.pixels().len()).step_by(4) {
                assert_eq!(ring.pixels()[i], outer.pixels()[i] - inner.pixels()[i]);
            }
        }
    }
}

#[test]
fn nested_damage_repaint_matches_full_frame() {
    fn draw(s: &mut Surface) {
        s.clear(Color::rgb(10, 20, 30));
        let rect = Rect::new(-2, 1, 14, 11);
        s.rounded(rect, 5, Color::rgba(20, 200, 60, 170));
        s.border(rect, 5, 1, WHITE);
        s.with_clip(Rect::new(1, 2, 9, 5), |s| {
            s.mask(rect, &[100; 154], WHITE);
        });
    }
    let mut full = Surface::new(15, 13);
    draw(&mut full);
    let mut tiled = Surface::new(15, 13);
    for x in (0..15).step_by(3) {
        for y in (0..13).step_by(4) {
            tiled.with_clip(Rect::new(x, y, 3, 4), draw);
        }
    }
    assert_eq!(tiled.pixels(), full.pixels());
}

#[test]
fn scrolling_uses_only_original_pixels_inside_the_clip() {
    let rect = Rect::new(-1, 1, 8, 6);
    for clip in [
        Rect::new(0, 0, 7, 8),
        Rect::new(2, 2, 3, 4),
        Rect::new(7, 1, 1, 1),
    ] {
        for delta in [i32::MIN, -6, -3, -1, 0, 1, 3, 6, i32::MAX] {
            let mut s = Surface::new(7, 8);
            for (i, byte) in s.pixels.iter_mut().enumerate() {
                *byte = i as u8;
            }
            let original = s.pixels.clone();
            let damage = s.with_clip(clip, |s| s.scroll_y(rect, delta));
            let inside = |x: i32, y: i64| {
                (1..7).contains(&y)
                    && x >= clip.x
                    && x < clip.x + clip.width as i32
                    && y >= clip.y as i64
                    && y < clip.y as i64 + clip.height as i64
            };
            for y in 0..8 {
                for x in 0..7 {
                    let source = y as i64 - delta as i64;
                    let moved = inside(x, y as i64) && inside(x, source);
                    let exposed = inside(x, y as i64) && !moved;
                    assert_eq!(
                        damage.is_some_and(|d| d.intersection(Rect::new(x, y, 1, 1)).is_some()),
                        exposed
                    );
                    let row = if moved { source as usize } else { y as usize };
                    let start = 4 * (row * 7 + x as usize);
                    assert_eq!(
                        pixel(&s, x as usize, y as usize),
                        original[start..start + 4]
                    );
                }
            }
        }
    }
}

#[test]
fn recorded_shapes_retain_clipped_geometry() {
    let mut s = Surface::recorder(300, 100);
    let rect = Rect::new(-4, 3, 20, 20);
    s.with_clip(Rect::new(0, 0, 10, 10), |s| {
        s.border(rect, 12, 2, Color::rgb(10, 5, 0))
    });
    let cmd = s.commands()[0];
    assert_eq!(cmd.rect, rect);
    assert_eq!(cmd.clip, Rect::new(0, 3, 10, 7));
    assert_eq!((cmd.radius, cmd.stroke), (10, Some(2)));
    assert!(s.pixels().is_empty());
}

#[test]
fn recorder_caches_every_baked_glyph_and_matches_masks() {
    let mut rec = Surface::recorder(4000, 300);
    let mut cpu = Surface::new(4000, 300);
    let mut replay = Surface::new(4000, 300);
    let draw = |s: &mut Surface| {
        for (i, size) in [12, 13, 14, 15, 16, 18, 19, 20, 25, 28]
            .into_iter()
            .enumerate()
        {
            crate::text::draw(
                s,
                -4,
                30 * i as i32,
                include_str!("../text/characters.txt"),
                size,
                Color::rgb(120, 20, 40),
            );
        }
    };
    draw(&mut rec);
    draw(&mut cpu);
    let revision = rec.atlas_revision();
    assert!(revision > 600);
    let old = rec.commands().to_vec();
    rec.reset();
    draw(&mut rec);
    assert_eq!(revision, rec.atlas_revision());
    assert_eq!(old, rec.commands());
    let (atlas, stride, _) = rec.atlas();
    for cmd in rec.commands() {
        let (x, y) = cmd.mask.unwrap();
        let mut bytes = Vec::new();
        for row in y..y + cmd.rect.height {
            let offset = (row * stride + x) as usize;
            bytes.extend_from_slice(&atlas[offset..offset + cmd.rect.width as usize]);
        }
        replay.mask(cmd.rect, &bytes, cmd.color);
    }
    assert!(cpu.pixels() == replay.pixels());
}

#[test]
fn a_repack_empties_every_slot_filled_before_it() {
    let mut s = Surface::recorder(64, 32);
    let draw = |s: &mut Surface| crate::text::draw(s, 0, 0, "Ab", 16, WHITE);
    draw(&mut s);
    s.reset();
    draw(&mut s);
    assert_eq!(s.glyph_lookups(), 2, "a packing keeps its hits");
    s.mask(Rect::new(0, 0, 1, 1), &[7], WHITE);
    s.reset();
    // The repacked atlas puts a frame's own mask where the letters were.
    s.mask(Rect::new(0, 0, 30, 20), &[9; 600], WHITE);
    draw(&mut s);
    assert_eq!(
        s.glyph_lookups(),
        4,
        "slots from before the repack never hit"
    );
    let (atlas, stride, _) = s.atlas();
    for c in &s.commands()[1..] {
        let (x, y) = c.mask.unwrap();
        assert!(x >= 30 || y >= 20);
        let row = (y * stride + x) as usize;
        assert!(
            atlas[row..row + c.rect.width as usize]
                .iter()
                .any(|&a| a != 9)
        );
    }
}

#[test]
fn every_baked_mask_fits_the_atlas_at_once() {
    let masks: Vec<_> = crate::text::every_letter()
        .chain(crate::icons::every_mask())
        .filter(|m| m.0 > 0)
        .collect();
    // In the order they were baked, and out of order, as a session meets
    // them: no session at scale 1 can ask for more letters than these.
    for step in [1, 7919] {
        let mut s = Surface::recorder(64, 64);
        for i in 0..masks.len() {
            let (w, h, alpha) = masks[i * step % masks.len()];
            s.glyph(Rect::new(0, 0, w, h), i as u32, alpha, WHITE);
        }
        assert!(!s.atlas_overflowed(), "no room for {} masks", masks.len());
        assert_eq!(s.atlas_revision(), masks.len() as u64);
    }
}

/// What the GPU makes of a draw list of fills and masks, in device pixels.
pub(super) fn replayed(list: &Surface) -> Surface {
    let mut replay = Surface::new(list.device_width(), list.device_height());
    let (atlas, stride, _) = list.atlas();
    for c in list.commands() {
        let Some((x, y)) = c.mask else {
            assert_eq!((c.radius, c.stroke, c.picture), (0, None, None));
            replay.with_clip(c.clip, |s| s.fill(c.rect, c.color));
            continue;
        };
        let bytes: Vec<u8> = (y..y + c.rect.height)
            .flat_map(|row| &atlas[(row * stride + x) as usize..][..c.rect.width as usize])
            .copied()
            .collect();
        replay.with_clip(c.clip, |s| s.mask(c.rect, &bytes, c.color));
    }
    replay
}

/// Takes the atlas's room but for its last 16 rows, with masks that show
/// nothing.
pub(super) fn crowd(s: &mut Surface) {
    let Some(rows) = s.recording.is_some().then(|| s.atlas().2) else {
        return;
    };
    let blocks = rows / 1024;
    for i in 0..blocks {
        block(s, i.into(), if i + 1 == blocks { 1008 } else { 1024 });
    }
}
/// A mask across the atlas, `tall` rows of it, that shows nothing.
pub(super) fn block(s: &mut Surface, id: u64, tall: u32) {
    let rect = Rect::new(0, 0, 2048, tall);
    s.device_mask(rect, (0, id), WHITE, || vec![0; 2048 * tall as usize]);
}

#[test]
fn a_full_atlas_costs_no_frame_a_mask() {
    let words = |s: &mut Surface| {
        s.fill(Rect::new(0, 0, 300, 200), Color::rgb(20, 30, 40));
        for (i, size) in [11, 13, 15, 18, 24, 30].into_iter().enumerate() {
            let face = crate::text::Face::new(size, 600);
            let ink = Color::rgba(200, 220, 240, 255 - 40 * i as u8);
            let y = 6 + 32 * i as i32;
            face.draw(s, 4, y, "Zażółć gęślą jaźń 0123456789, ÄÖÜß", ink);
            crate::icons::draw(s, "caret", 270, y, 18, WHITE);
        }
    };
    let both = |s: &mut Surface| {
        crowd(s);
        words(s)
    };
    let fills = |s: &Surface| s.commands().iter().filter(|c| c.mask.is_none()).count();
    // From the largest texture side every GPU has to one with room to spare.
    for (scale, largest) in [(1., 2048), (1., 8192), (1.5, 2048), (1.5, 8192)] {
        let at = format!("at {scale} within {largest}");
        let mut cpu = Surface::scaled(300, 200, scale);
        words(&mut cpu);
        let mut s = Surface::scaled_recorder(300, 200, scale, largest);
        let mut frame = |paint: &dyn Fn(&mut Surface), what: &str| {
            s.draw_frame(paint);
            assert!(replayed(&s).pixels() == cpu.pixels(), "{what} {at}");
            (fills(&s), s.atlas_revision())
        };
        let (_, cold) = frame(&words, "a cold atlas");
        assert_eq!(frame(&words, "a warm atlas"), (1, cold));
        // Earlier frames left no room: the frame starts the atlas over and
        // the next ones find everything in it.
        let mut full = Surface::scaled_recorder(300, 200, scale, largest);
        full.draw_frame(crowd);
        assert!(!full.atlas_overflowed(), "{at}");
        full.draw_frame(words);
        assert!(
            replayed(&full).pixels() == cpu.pixels(),
            "a full atlas {at}"
        );
        assert!(!full.atlas_overflowed(), "{at}");
        assert_eq!(fills(&full), 1, "{at}");
        let packed = full.atlas_revision();
        full.draw_frame(words);
        assert_eq!(full.atlas_revision(), packed, "{at}");
        // One frame alone needs more than the atlas has: what finds no room
        // is drawn as fills.
        let (spilled, _) = frame(&both, "a frame too large");
        assert!(spilled > 1000, "{spilled} fills {at}");
        assert_eq!(frame(&words, "the frame after").0, 1);
    }
}

#[test]
fn a_frame_names_only_the_atlas_rows_it_wrote() {
    let mut s = Surface::recorder(64, 64);
    crate::text::draw(&mut s, 0, 0, "Ab", 16, WHITE);
    let first = s.atlas_rows();
    assert_eq!(first.0, 0);
    let end = first.1.last().unwrap().end;
    assert_eq!(first.1.len(), 1, "shelves side by side are one piece");
    assert_eq!(first.1[0], 0..end);
    s.reset();
    crate::text::draw(&mut s, 0, 0, "Ab", 16, WHITE);
    assert!(s.atlas_rows().1.is_empty());
    let revision = s.atlas_revision();
    s.reset();
    s.mask(Rect::new(0, 0, 2048, 3), &[9; 2048 * 3], WHITE);
    let (over, rows) = s.atlas_rows();
    assert_eq!((over, rows.len()), (revision, 1));
    assert_eq!(rows[0], end..end + 4);
}

#[test]
fn reset_reclaims_custom_mask_space() {
    let mut surface = Surface::recorder(512, 512);
    let alpha = vec![200; 512 * 512];
    for _ in 0..3 {
        surface.reset();
        surface.mask(Rect::new(0, 0, 512, 512), &alpha, Color::rgb(1, 2, 3));
        assert_eq!(surface.commands()[0].mask, Some((0, 0)));
    }
}

#[test]
fn glyph_hits_reuse_only_masks_and_expire_on_repack() {
    let mut s = Surface::recorder(96, 48);
    let draw = |s: &mut Surface, ink| {
        // Two letters on whole pixels share a phase, and so a mask.
        s.with_palette([ink; 16], |s| {
            for x in [0, 20] {
                crate::text::draw(s, x, 0, "A", 16, Color::rgb(20, 30, 40).role(1))
            }
        });
    };
    let blue = Color::rgba(0, 0, 255, 170);
    let green = Color::rgb(0, 255, 0);
    draw(&mut s, blue);
    let first = s.commands()[0];
    assert_eq!(first.color, blue);
    assert_eq!(s.commands()[1].mask, first.mask);
    s.mask(Rect::new(0, 0, 1, 1), &[100], green);
    s.reset();
    s.mask(Rect::new(0, 0, 20, 20), &[120; 400], green);
    draw(&mut s, green);
    assert_ne!(s.commands()[1].mask, first.mask);
    assert_eq!(s.commands()[1].color, green);
    assert_eq!(s.commands()[1].mask, s.commands()[2].mask);
}

#[test]
fn same_static_bytes_with_distinct_geometry_collide_but_never_alias() {
    static MASK: &[u8] = &[0, 40, 130, 255];
    let mut surface = Surface::recorder(32, 32);
    let ink = Color::rgb(7, 61, 93);
    for width in [1, 2, 1, 2] {
        surface.glyph(Rect::new(0, 0, width, 4 / width), 0, MASK, ink);
    }
    let commands = surface.commands();
    assert_ne!(commands[0].mask, commands[1].mask);
    assert_eq!(commands[0].mask, commands[2].mask);
    assert_eq!(commands[1].mask, commands[3].mask);
    assert_eq!(surface.atlas_revision(), 2);
}

#[test]
fn cover_crops_about_the_middle_and_rounds_the_corners() {
    // Four columns, one row: a square takes the second column alone.
    let columns = [
        [200, 0, 0, 255],
        [0, 200, 0, 255],
        [0, 0, 200, 255],
        [9, 9, 9, 255],
    ];
    let rgba: Vec<u8> = columns.concat();
    let mut s = Surface::new(40, 20);
    s.clear(WHITE);
    assert!(s.cover(Rect::new(10, 0, 20, 20), 4, 1, &rgba, 0));
    assert_eq!(pixel(&s, 20, 10), [0, 200, 0, 255]);
    assert_eq!(pixel(&s, 10, 0), [0, 200, 0, 255]);
    assert_eq!(pixel(&s, 9, 10), [255, 255, 255, 255]);
    // Wide, it keeps the middle two columns at full height, and one goes
    // over into the other between their middles.
    s.clear(WHITE);
    assert!(s.cover(Rect::new(0, 0, 40, 20), 4, 1, &rgba, 8));
    assert_eq!(pixel(&s, 9, 10), [0, 200, 0, 255]);
    assert_eq!(pixel(&s, 30, 10), [0, 0, 200, 255]);
    assert_eq!(pixel(&s, 20, 10), [0, 95, 105, 255]);
    // The corners are cut as a rounded rectangle cuts them.
    let mut shape = Surface::new(40, 20);
    shape.clear(WHITE);
    shape.rounded(Rect::new(0, 0, 40, 20), 8, Color::rgb(0, 200, 0));
    for (x, y) in [(0, 0), (1, 1), (2, 0), (0, 3), (5, 1)] {
        assert_eq!(pixel(&s, x, y), pixel(&shape, x, y), "({x}, {y})");
    }
    assert_eq!(pixel(&s, 39, 19), [255, 255, 255, 255]);
    // Recorded, only the cropped part is copied and the radius travels.
    let mut rec = Surface::recorder(40, 20);
    assert!(rec.cover(Rect::new(0, 0, 40, 20), 4, 1, &rgba, 8));
    assert_eq!(rec.sprites(), [columns[1], columns[2]].concat());
    let cmd = rec.commands().last().copied().unwrap();
    assert_eq!(cmd.picture.map(|p| (p.width, p.height)), Some((2, 1)));
    assert_eq!((cmd.radius, cmd.stroke), (1, Some(8)));
    assert!(!rec.cover(Rect::new(0, 0, 40, 20), 4, 2, &rgba, 8));
    // Taller than the rectangle, the middle rows are kept whole.
    let mut rec = Surface::recorder(40, 20);
    assert!(rec.cover(Rect::new(0, 0, 10, 20), 1, 4, &rgba, 0));
    assert_eq!(rec.sprites(), [columns[1], columns[2]].concat());
    // A cut of a column or so is let go, so the rows stay whole.
    let wide = vec![7; 128 * 4];
    let mut rec = Surface::recorder(200, 20);
    assert!(rec.cover(Rect::new(0, 0, 127, 1), 128, 1, &wide, 0));
    assert_eq!(rec.sprites().len(), 128 * 4);
}

/// The browser's way to a shadow: the shape itself, blurred by the normal
/// curve in both directions.
fn blurred(shape: &Surface, sigma: f64) -> Vec<f64> {
    let (w, h) = (
        shape.device_width() as usize,
        shape.device_height() as usize,
    );
    let reach = (4. * sigma).ceil() as isize;
    let curve: Vec<f64> = (-reach..=reach)
        .map(|d| (-(d as f64 / sigma).powi(2) / 2.).exp())
        .collect();
    let total: f64 = curve.iter().sum();
    let along = |from: &[f64], step: usize| -> Vec<f64> {
        let end = from.len() as isize;
        (0..end)
            .map(|at| {
                let sum = curve.iter().zip(-reach..).map(|(c, d)| {
                    let at = at + d * step as isize;
                    // The shapes keep clear of the picture's edges.
                    if (0..end).contains(&at) {
                        c * from[at as usize]
                    } else {
                        0.
                    }
                });
                sum.sum::<f64>() / total
            })
            .collect()
    };
    let shape: Vec<f64> = shape.pixels().chunks(4).map(|p| f64::from(p[0])).collect();
    assert_eq!(shape.len(), w * h);
    along(&along(&shape, 1), w)
}

#[test]
fn a_shadow_is_its_box_blurred_by_half_the_blur() {
    let black = Color::rgb(0, 0, 0);
    // A sheet's corner, a menu, a pill and a knob, with how far each may be
    // from the exact blur.
    for (scale, r, radius, blur, most) in [
        (1., Rect::new(100, 80, 120, 90), 18, 40, 1.),
        (1., Rect::new(60, 60, 90, 50), 14, 24, 1.),
        (1.5, Rect::new(40, 40, 60, 34), 10, 14, 1.),
        (1., Rect::new(50, 50, 80, 32), 16, 24, 1.),
        (1., Rect::new(30, 30, 60, 40), 0, 14, 1.),
        (2., Rect::new(20, 20, 16, 16), 8, 3, 3.),
    ] {
        let (w, h) = (2 * r.x as u32 + r.width, 2 * r.y as u32 + r.height);
        let mut shape = Surface::scaled(w, h, scale);
        shape.clear(black);
        shape.rounded(r, radius, WHITE);
        let exact = blurred(&shape, f64::from(blur as f32 * scale / 2.));
        let mut shadow = Surface::scaled(w, h, scale);
        shadow.clear(black);
        shadow.shadow(r, radius, 0, blur, WHITE);
        let off = (shadow.pixels().chunks(4).zip(&exact))
            .map(|(p, e)| (f64::from(p[0]) - e).abs())
            .fold(0., f64::max);
        assert!(off <= most, "{r:?} blurred by {blur}: {off:.2} off");
    }
}

#[test]
fn a_shadow_falls_off_without_a_step_and_records_one_command() {
    let draw = |s: &mut Surface| {
        s.clear(WHITE);
        let ink = Color::rgba(0, 0, 0, 115);
        s.shadow(Rect::new(40, 40, 40, 40), 10, 4, 14, ink);
    };
    let mut cpu = Surface::new(120, 120);
    draw(&mut cpu);
    // Darkest under the shape, as the full alpha; gone a blur and a half
    // past its edge.
    let ink = |y: i32| 255 - i32::from(pixel(&cpu, 60, y as usize)[0]);
    assert!((ink(64) - 115).abs() <= 1, "{}", ink(64));
    assert_eq!(ink(40 + 40 + 4 + 21), 0);
    // Never faster than the curve itself at its steepest.
    let steepest = (115. / (7. * std::f32::consts::TAU.sqrt())).ceil() as i32;
    for y in 64..119 {
        let step = ink(y) - ink(y + 1);
        assert!((0..=steepest).contains(&step), "{step} at {y}");
    }
    let mut gpu = Surface::recorder(120, 120);
    draw(&mut gpu);
    let [_, shadow] = gpu.commands() else {
        panic!("{:?}", gpu.commands())
    };
    assert_eq!(shadow.shadow(), Some((7., 21)));
    assert_eq!(shadow.rect, Rect::new(19, 23, 82, 82));
}

#[test]
fn a_shadow_around_its_box_is_the_same_outside_and_gone_inside() {
    let ink = Color::rgba(0, 0, 0, 128);
    for scale in [1., 1.5] {
        let glass = Rect::new(50, 40, 60, 40);
        let drawn = |draw: &dyn Fn(&mut Surface)| {
            let mut s = Surface::scaled(160, 160, scale);
            s.clear(WHITE);
            draw(&mut s);
            s
        };
        let whole = drawn(&|s| s.shadow(glass, 12, 14, 40, ink));
        let around = drawn(&|s| s.shadow_around(glass, 12, 14, 40, ink));
        let shape = drawn(&|s| s.rounded(glass, 12, Color::rgb(0, 0, 0)));
        let bytes = |s: &Surface| s.pixels().as_chunks::<4>().0.to_vec();
        let (whole, around) = (bytes(&whole), bytes(&around));
        let (mut inside, mut outside) = (0, 0);
        for ((whole, around), shape) in whole.iter().zip(&around).zip(bytes(&shape)) {
            match shape[0] {
                0 => {
                    inside += 1;
                    assert_eq!(*around, WHITE.bytes());
                }
                255 => {
                    outside += usize::from(whole[0] < 255);
                    assert_eq!(around, whole);
                }
                // The arcs' own pixels take their share of it.
                _ => assert!(whole[0] <= around[0]),
            }
        }
        assert!(inside > 0 && outside > 0);
    }
    let mut gpu = Surface::recorder(160, 160);
    gpu.shadow_around(Rect::new(50, 40, 60, 40), 12, 14, 40, ink);
    gpu.shadow(Rect::new(50, 40, 60, 40), 12, 14, 40, ink);
    let [around, whole] = gpu.commands() else {
        panic!("{:?}", gpu.commands())
    };
    assert_eq!((around.around(), whole.around()), (Some(14), None));
    assert_eq!((around.rect, around.blur), (whole.rect, whole.blur));
}

#[test]
fn a_pictures_shadow_follows_its_shape_and_is_made_once() {
    // An L: the left half, and the lower right quarter.
    let rgba: Vec<u8> = (0..40 * 40)
        .flat_map(|i| [9, 9, 9, if i % 40 < 20 || i >= 800 { 255 } else { 0 }])
        .collect();
    let picture = Picture {
        id: 1,
        version: 0,
        width: 40,
        height: 40,
        rgba: &rgba,
    };
    let draw = |s: &mut Surface, blur| {
        s.clear(WHITE);
        let black = Color::rgba(0, 0, 0, 102);
        s.drop_shadow(Rect::new(20, 20, 40, 40), &picture, 3, blur, black);
    };
    let mut cpu = Surface::new(80, 80);
    draw(&mut cpu, 4.);
    let ink = |x: usize, y: usize| 255 - i32::from(pixel(&cpu, x, y)[0]);
    // The full alpha well inside, half of it on an edge, 3 px further down
    // than the picture's own, and next to nothing two blurs away.
    assert!((ink(30, 45) - 102).abs() <= 2, "{}", ink(30, 45));
    let edge = (ink(30, 22) + ink(30, 23)) / 2;
    assert!((edge - 51).abs() <= 2, "{edge}");
    assert!(ink(30, 14) <= 3 && ink(11, 45) <= 3);
    // Nothing falls where the picture is empty, far from what it holds.
    assert!(ink(54, 28) <= 3, "{}", ink(54, 28));
    let mut gpu = Surface::recorder(80, 80);
    draw(&mut gpu, 4.);
    let made = gpu.atlas_revision();
    gpu.reset();
    draw(&mut gpu, 4.);
    assert_eq!(gpu.atlas_revision(), made);
    draw(&mut gpu, 2.);
    assert_ne!(gpu.atlas_revision(), made);
}

#[test]
fn a_part_of_a_picture_drawn_again_lands_on_the_same_pixels() {
    let rgba: Vec<u8> = (0..25u8)
        .flat_map(|i| [i * 10, 255 - i * 10, i, 255])
        .collect();
    let (box_, part) = (Rect::new(1, 1, 3, 3), Rect::new(1, 2, 2, 9));
    let over = Color::rgb(9, 9, 9);
    // One to one, cut to its box, and stretched to twice its size.
    for (scale, whole) in [(1.5, Rect::new(2, 2, 5, 5)), (4., Rect::new(4, 4, 10, 10))] {
        let mut once = Surface::scaled(8, 8, scale);
        once.with_clip(box_, |s| s.device_bitmap(whole, 5, 5, &rgba, false));
        let mut again = Surface::scaled(8, 8, scale);
        again.with_clip(box_, |s| s.device_bitmap(whole, 5, 5, &rgba, false));
        again.fill(Rect::new(0, 0, 8, 8), over);
        assert!(again.bitmap_part(box_, whole, (5, 5), &rgba, part));
        let width = once.device_width();
        let times = whole.width / 5;
        let landed = Rect::new(
            whole.x + times as i32,
            whole.y + 2 * times as i32,
            2 * times,
            3 * times,
        )
        .intersection(once.device(box_))
        .unwrap();
        for y in 0..width as i32 {
            for x in 0..width as i32 {
                let at = (y as u32 * width + x as u32) as usize;
                let of = |s: &Surface| s.pixels().as_chunks::<4>().0[at];
                if landed.intersection(Rect::new(x, y, 1, 1)).is_none() {
                    assert_eq!(of(&again), [9, 9, 9, 255], "({x}, {y})");
                } else if times == 1 {
                    assert_eq!(of(&again), of(&once), "({x}, {y})");
                } else {
                    assert_ne!(of(&again), [9, 9, 9, 255], "({x}, {y})");
                }
            }
        }
        assert!(!again.bitmap_part(box_, whole, (5, 5), &rgba[4..], part));
    }
}

#[test]
fn a_picture_at_the_display_pixels_lands_one_to_one_and_is_cut_to_its_box() {
    // At 150 % a box of 3 logical pixels at x = 1 lands on 4 device ones
    // (2 to 6); a picture made for it at 5 × 5 is one larger each way.
    let rgba: Vec<u8> = (0..25u8)
        .flat_map(|i| [i * 10, 255 - i * 10, i, 255])
        .collect();
    let back = Color::rgb(1, 2, 3);
    let draw = |s: &mut Surface| {
        s.clear(back);
        assert!(s.bitmap_at_pixels(Rect::new(1, 1, 3, 3), 5, 5, &rgba));
    };
    let mut cpu = Surface::scaled(8, 8, 1.5);
    draw(&mut cpu);
    let width = cpu.device_width() as usize;
    for y in 0..width {
        for x in 0..width {
            let inside = (2..6).contains(&x) && (2..6).contains(&y);
            let want = if inside {
                let i = 4 * ((y - 2) * 5 + x - 2);
                [rgba[i], rgba[i + 1], rgba[i + 2], 255]
            } else {
                [1, 2, 3, 255]
            };
            assert_eq!(
                cpu.pixels().as_chunks::<4>().0[y * width + x],
                want,
                "({x}, {y})"
            );
        }
    }
    // Recorded, it samples the same pixels one to one inside the same cut.
    let mut rec = Surface::scaled_recorder(8, 8, 1.5, 4096);
    draw(&mut rec);
    let image = rec.commands().iter().find(|c| c.picture.is_some()).unwrap();
    assert_eq!(image.rect, Rect::new(2, 2, 5, 5));
    assert_eq!(image.clip, Rect::new(2, 2, 4, 4));
    let source = image.picture.unwrap();
    assert_eq!((source.width, source.height), (5, 5));
}

#[test]
fn outside_corners_stay_in_the_atlas_and_draw_as_the_cpu_does() {
    for scale in [1., 1.5] {
        let draw = |s: &mut Surface| {
            s.outside_corners(Rect::new(4, 4, 50, 30), 12, Color::rgb(30, 40, 50))
        };
        let mut rec = Surface::scaled_recorder(64, 48, scale, 8192);
        let mut cpu = Surface::scaled(64, 48, scale);
        draw(&mut rec);
        draw(&mut cpu);
        let revision = rec.atlas_revision();
        // Frame after frame they come from where the first one packed them.
        for _ in 0..2 {
            rec.reset();
            draw(&mut rec);
            assert_eq!(rec.atlas_revision(), revision, "at {scale}");
            assert!(rec.atlas_rows().1.is_empty(), "at {scale}");
        }
        let (w, h) = (cpu.device_width(), cpu.device_height());
        let mut replay = Surface::new(w, h);
        let (atlas, stride, _) = rec.atlas();
        for cmd in rec.commands() {
            let (x, y) = cmd.mask.unwrap();
            let mut bytes = Vec::new();
            for row in y..y + cmd.rect.height {
                let offset = (row * stride + x) as usize;
                bytes.extend_from_slice(&atlas[offset..offset + cmd.rect.width as usize]);
            }
            replay.mask(cmd.rect, &bytes, cmd.color);
        }
        assert_eq!(rec.commands().len(), 4);
        assert!(cpu.pixels() == replay.pixels(), "at {scale}");
    }
}

#[test]
fn what_is_nudged_is_the_same_picture_some_device_pixels_away() {
    let back = Color::rgb(1, 2, 3);
    let draw = |s: &mut Surface| {
        let r = Rect::new(9, 9, 32, 32);
        s.rounded(r, 16, Color::rgb(200, 90, 20));
        s.border(r, 16, 2, Color::rgb(20, 90, 200));
        s.with_clip(Rect::new(9, 9, 20, 11), |s| {
            s.fill(r, Color::rgb(90, 200, 20))
        });
        // About its own middle, which is nudged with it.
        s.group(Pose::faded(0.5).scaled(0.7), r, |s| {
            s.rounded(r, 6, Color::rgb(240, 240, 240))
        });
    };
    let by = (-1i32, 2i32);
    let paint = |(x, y): (i32, i32)| {
        let mut s = Surface::scaled(50, 50, 1.5);
        s.clear(back);
        s.nudged((x.into(), y.into()), draw);
        // Only what was drawn in there.
        assert_eq!(s.device(Rect::new(2, 2, 2, 2)), Rect::new(3, 3, 3, 3));
        s
    };
    let (at, off) = (paint((0, 0)), paint(by));
    let width = at.device_width() as i32;
    let pixel = |s: &Surface, x: i32, y: i32| {
        if (0..width).contains(&x) && (0..width).contains(&y) {
            s.pixels().as_chunks::<4>().0[(y * width + x) as usize]
        } else {
            [1, 2, 3, 255]
        }
    };
    for (x, y) in (0..width * width).map(|i| (i % width, i / width)) {
        let (a, b) = (pixel(&off, x, y), pixel(&at, x - by.0, y - by.1));
        // The group's edges are mixed at another place, give or take one.
        assert!(
            a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1),
            "({x}, {y}): {a:?} for {b:?}"
        );
    }
}

#[test]
fn a_part_of_a_pixel_counts_before_an_edge_goes_to_the_nearest_one() {
    let mut s = Surface::scaled(50, 50, 1.5);
    // From 4.5 to 12 device pixels both ways.
    let mut at = |x, y| s.nudged((x, y), |s| s.device(Rect::new(3, 3, 5, 5)));
    assert_eq!(at(0., 0.), Rect::new(5, 5, 7, 7));
    assert_eq!(at(0.5, -0.25), Rect::new(5, 4, 8, 8));
}

#[test]
fn a_border_on_one_side_is_as_thick_as_the_browsers_wherever_it_falls() {
    let color = Color::rgb(200, 90, 20);
    // The first device row and how many, of a line on row 6 and on row 7.
    for (scale, start, end) in [
        (1., [(6, 1), (7, 1)], [(6, 1), (7, 1)]),
        (1.25, [(8, 1), (9, 1)], [(8, 1), (9, 1)]),
        (1.5, [(9, 1), (11, 1)], [(10, 1), (11, 1)]),
        (1.75, [(11, 1), (12, 1)], [(11, 1), (13, 1)]),
        (2., [(12, 2), (14, 2)], [(12, 2), (14, 2)]),
    ] {
        for (ends, wanted) in [(false, start), (true, end)] {
            for (at, (first, thick)) in (6..).zip(wanted) {
                let drawn = |r: Rect| {
                    let mut s = Surface::scaled_recorder(40, 40, scale, 4096);
                    if ends {
                        s.border_end(r, color)
                    } else {
                        s.border_start(r, color)
                    }
                    assert_eq!(s.commands().len(), 1);
                    s.commands()[0].rect
                };
                let whole = Surface::scaled(40, 40, scale).device(Rect::new(4, 4, 20, 20));
                let lying = Rect::new(whole.x, first, whole.width, thick);
                let standing = Rect::new(first, whole.y, thick, whole.height);
                assert_eq!(drawn(Rect::new(4, at, 20, 1)), lying, "{ends} at {scale}");
                assert_eq!(
                    drawn(Rect::new(at, 4, 1, 20)),
                    standing,
                    "{ends} at {scale}"
                );
            }
        }
    }
}
