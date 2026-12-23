//! Text off scale 1, until masks baked at device sizes take its place: the
//! web's Outfit, unpacked from its WOFF2 files by tools/bake-outfit.mjs and
//! rasterized by swash at the device size. The baked cut still gives every
//! advance, so widths, line breaks and carets stay those of scale 1; only
//! the ink comes from here. [glyph] is the one way in.
use crate::paint::{Color, Rect, Surface};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source},
    shape::ShapeContext,
    text::Script,
    zeno::{Format, Vector},
};

use super::fallback::OUTFIT;

/// Keeps these masks apart from other makers' in the atlas.
const TAG: u64 = 0x5465_7874 << 32;

/// A glyph's coverage at one device size and pen phase, placed from the
/// pen and the baseline in device pixels.
struct Ink {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    alpha: Vec<u8>,
}

struct Fonts {
    faces: [FontRef<'static>; 2],
    context: ScaleContext,
    shaper: ShapeContext,
    inks: HashMap<u64, Option<Rc<Ink>>>,
}

/// The CSS size and weight the cut `source` was baked at.
fn face(source: u32) -> (f32, f32) {
    let (half, weight) = super::FACES[source as usize];
    (f32::from(half) / 2., f32::from(weight))
}

thread_local! {
    static FONTS: RefCell<Option<Fonts>> = const { RefCell::new(None) };
}

/// Draws the baked character `ch` of `font`'s cut with its pen at `pen` in
/// 1/64 logical pixels, on the line `at`, at the surface's scale. The
/// pen lands on the nearest quarter of a device pixel and the baseline on a
/// whole one, as the browser places text.
pub(super) fn glyph(
    surface: &mut Surface,
    pen: i64,
    at: super::Stand,
    ch: char,
    font: super::Font,
    color: Color,
) {
    // A character the bake lacks, a tab or a line break among them, takes
    // its space, which has no ink.
    if ch == ' ' || !((' '..='~').contains(&ch) || super::extended_index(ch).is_some()) {
        return;
    }
    let scale = f64::from(surface.scale());
    let (size, weight) = face(font.source);
    let px = f64::from(size) * scale;
    let quarter = (pen as f64 * scale / 16.).round() as i64;
    let (x, phase) = (quarter >> 2, (quarter & 3) as u32);
    // The whole size: 16.5 px has the baseline of 16 px.
    let baseline = at.row(size as u32, surface.scale());
    let tabular = font.tabular && ch.is_ascii_digit();
    let key = u64::from(ch)
        | u64::from(phase) << 21
        | u64::from(tabular) << 23
        | u64::from(font.source) << 24
        | ((px * 64.).round() as u64) << 32;
    let Some(ink) = ink(key, ch, px as f32, weight, tabular, phase) else {
        return;
    };
    let clamp = |v: i64| v.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
    let rect = Rect::new(
        clamp(x + i64::from(ink.left)),
        clamp(baseline - i64::from(ink.top)),
        ink.width,
        ink.height,
    );
    surface.device_mask(rect, (TAG, key), color, || ink.alpha.clone());
}

/// The device row under the baseline of `size` px text whose box size + 4 px
/// tall is at `y`: the bake's row, scaled, so that runs of two sizes that
/// share a baseline at scale 1 share it at every scale. On a surface nudged
/// `by` device pixels down, the row nearest to that much lower.
pub(super) fn row(y: i32, size: u32, scale: f64, by: f64) -> i64 {
    ((f64::from(y) + f64::from(super::baseline(size))) * scale + by).round() as i64
}

/// The rasterized glyph `key` names, made once per thread.
fn ink(key: u64, ch: char, px: f32, weight: f32, tabular: bool, phase: u32) -> Option<Rc<Ink>> {
    FONTS.with_borrow_mut(|slot| {
        let fonts = slot.get_or_insert_with(|| Fonts {
            faces: OUTFIT.map(|data| FontRef::from_index(data, 0).expect("Outfit")),
            context: ScaleContext::new(),
            shaper: ShapeContext::new(),
            inks: HashMap::new(),
        });
        if let Some(ink) = fonts.inks.get(&key) {
            return ink.clone();
        }
        // Text of many sizes and scales over a long session stays bounded.
        if fonts.inks.len() >= 8192 {
            fonts.inks.clear();
        }
        let ink = rasterize(fonts, ch, px, weight, tabular, phase).map(Rc::new);
        fonts.inks.insert(key, ink.clone());
        ink
    })
}

/// The glyph the web draws for `ch`: from the Latin subset first, then the
/// rest, as the browser's unicode-range picks, and with `tabular` the
/// digit CSS `font-variant-numeric: tabular-nums` substitutes.
fn lookup(fonts: &mut Fonts, ch: char, tabular: bool) -> Option<(FontRef<'static>, u16)> {
    let (face, id) = fonts.faces.iter().find_map(|face| {
        let id = face.charmap().map(ch);
        (id != 0).then_some((*face, id))
    })?;
    if !tabular {
        return Some((face, id));
    }
    let mut shaper = fonts
        .shaper
        .builder(face)
        .script(Script::Latin)
        .features(&[("tnum", 1)])
        .build();
    shaper.add_str(ch.encode_utf8(&mut [0; 4]));
    let mut figure = id;
    shaper.shape_with(|cluster| {
        if let Some(g) = cluster.glyphs.first() {
            figure = g.id;
        }
    });
    Some((face, figure))
}

fn rasterize(
    fonts: &mut Fonts,
    ch: char,
    px: f32,
    weight: f32,
    tabular: bool,
    phase: u32,
) -> Option<Ink> {
    let (face, id) = lookup(fonts, ch, tabular)?;
    let mut scaler = fonts
        .context
        .builder(face)
        .size(px)
        .hint(false)
        .variations(&[(*b"wght", weight)])
        .build();
    let image = Render::new(&[Source::Outline])
        .format(Format::Alpha)
        .offset(Vector::new(phase as f32 / 4., 0.))
        .render(&mut scaler, id)?;
    let p = image.placement;
    Some(Ink {
        left: p.left,
        top: p.top,
        width: p.width,
        height: p.height,
        alpha: image.data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each cut's advances, from the font at its size and weight, match
    /// the baked ones, tabular figures included: the conversion kept the
    /// outlines and [face] names the cuts right.
    #[test]
    fn the_font_matches_every_baked_cut() {
        let mut fonts = Fonts {
            faces: OUTFIT.map(|data| FontRef::from_index(data, 0).unwrap()),
            context: ScaleContext::new(),
            shaper: ShapeContext::new(),
            inks: HashMap::new(),
        };
        for (source, cut) in super::super::CUTS.iter().enumerate() {
            let (size, weight) = face(source as u32);
            let plain = super::super::CHARACTERS.chars().map(|ch| (ch, false));
            for (ch, tabular) in plain.chain(('0'..='9').map(|ch| (ch, true))) {
                let (font, id) = lookup(&mut fonts, ch, tabular).expect("in the font");
                let coords: Vec<_> = font
                    .variations()
                    .normalized_coords(&[(*b"wght", weight)])
                    .collect();
                let advance = font.glyph_metrics(&coords).scale(size).advance_width(id);
                let glyph = if tabular {
                    &cut.figures[ch as usize - '0' as usize]
                } else {
                    &cut.glyphs[super::super::index(ch)]
                };
                let baked = f32::from(glyph.advance) / 64.;
                assert!(
                    (advance - baked).abs() <= 0.02,
                    "{ch:?} in cut {source}: {advance} by the font, {baked} baked"
                );
            }
        }
    }

    /// Rasterized at 1×, each cut carries the ink of its masks, which come
    /// from the browser's page text, within 6 %: text at the device size
    /// reads as heavy as the web's. On 21 December the cuts ranged from
    /// 0.949 (13 px at 550 and 600) to 1.025 (10 px at 700).
    #[test]
    fn device_ink_weighs_as_the_baked_masks() {
        let mut fonts = Fonts {
            faces: OUTFIT.map(|data| FontRef::from_index(data, 0).unwrap()),
            context: ScaleContext::new(),
            shaper: ShapeContext::new(),
            inks: HashMap::new(),
        };
        let mut worst = (1., 0);
        for (source, cut) in super::super::CUTS.iter().enumerate() {
            let (size, weight) = face(source as u32);
            let (mut ours, mut baked) = (0u64, 0u64);
            for ch in super::super::CHARACTERS.chars().filter(|c| *c != ' ') {
                let ink = rasterize(&mut fonts, ch, size, weight, false, 0).unwrap();
                ours += ink.alpha.iter().map(|&a| u64::from(a)).sum::<u64>();
                let place = cut.place(&cut.glyphs[super::super::index(ch)], 0);
                baked += place.mask(cut).iter().map(|&a| u64::from(a)).sum::<u64>();
            }
            let ratio = ours as f64 / baked as f64;
            println!("cut {source}, {size} px at {weight}: {ratio:.3} of the baked ink");
            if (ratio - 1.).abs() > (worst.0 - 1f64).abs() {
                worst = (ratio, source);
            }
        }
        assert!(
            (worst.0 - 1.).abs() <= 0.06,
            "cut {} has {:.3} of the baked ink",
            worst.1,
            worst.0
        );
    }

    /// Rows with any ink, as a top and an end, in device pixels.
    fn ink_rows(s: &Surface) -> Option<(i32, i32)> {
        rows_over(s, 0)
    }

    /// Rows with a pixel of more than `alpha`, as a top and an end.
    fn rows_over(s: &Surface, alpha: u8) -> Option<(i32, i32)> {
        let width = s.device_width() as usize * 4;
        let rows: Vec<_> = s
            .pixels()
            .chunks_exact(width)
            .enumerate()
            .filter(|(_, row)| row.as_chunks::<4>().0.iter().any(|p| p[3] > alpha))
            .map(|(y, _)| y as i32)
            .collect();
        Some((*rows.first()?, rows.last()? + 1))
    }

    /// Every baked cut as text.rs resolves it, and every eighth with
    /// tabular figures.
    fn every_font() -> impl Iterator<Item = (u32, super::super::Font)> {
        (0..2 * super::super::FACES.len() as u32)
            .filter(|n| n % 2 == 0 || n % 16 == 1)
            .map(|n| {
                let source = n / 2;
                let (half, _) = super::super::FACES[source as usize];
                let font = super::super::Font {
                    source,
                    cut: &super::super::CUTS[source as usize],
                    size: u32::from(half) / 2,
                    tabular: n % 2 == 1,
                    track: 0,
                };
                (source, font)
            })
    }

    fn draw(s: &mut Surface, x: i32, y: i32, text: &str, font: super::super::Font) {
        let white = Color::rgb(255, 255, 255);
        super::super::draw_with(s, i64::from(x) << 6, y.into(), text, font, white);
    }

    /// At scales 1.5 and 2 each letter's ink ends where the bake's ends at
    /// 1, that much further down: the baseline is the bake's. Its top may
    /// sit a logical pixel apart, since the bake's tops fill whole rows
    /// where the outline's do not: a 13 px capital is 9.1 px tall and takes
    /// ten solid rows there. The rows compared are those of solid ink. At
    /// 1.5 the baseline lands on the nearest device pixel, up to half of
    /// one from 1.5 times the row it has at 1.
    #[test]
    fn device_text_keeps_the_baked_baseline() {
        let mut off = Vec::new();
        for (source, font) in every_font() {
            for text in ["H", "x", "g", "y", "É", "ą", "|", "0", "7"] {
                let mut one = Surface::new(48, 48);
                draw(&mut one, 2, 3, text, font);
                let Some((top, end)) = rows_over(&one, 96) else {
                    panic!("{text:?} in cut {source} drew nothing");
                };
                for scale in [1.5, 2.] {
                    let mut device = Surface::scaled(48, 48, scale);
                    draw(&mut device, 2, 3, text, font);
                    let Some((top2, end2)) = rows_over(&device, 96) else {
                        panic!("{text:?} in cut {source} drew nothing at {scale}");
                    };
                    let apart =
                        |a: i32, b: i32| (f64::from(a) - f64::from(scale) * f64::from(b)).abs();
                    let half = if scale == 2. { 0. } else { 0.5 };
                    if apart(top2, top) > 2. + half || apart(end2, end) > 1. + half {
                        off.push(format!(
                            "{text:?} in cut {source}: rows {top}..{end} at 1, {top2}..{end2} at {scale}"
                        ));
                    }
                }
            }
        }
        assert!(off.is_empty(), "{}", off.join("\n"));
    }

    /// Two cuts set on one baseline at scale 1, the smaller drawn lower by
    /// the difference of their baselines, stay on one at every scale.
    #[test]
    fn device_text_of_two_sizes_shares_a_baseline() {
        let body = super::super::Face::new(15, 400).font();
        let line = |font: super::super::Font| {
            let (half, _) = super::super::FACES[font.source as usize];
            super::super::baseline(u32::from(half) / 2)
        };
        for (source, font) in every_font() {
            for scale in [1., 1.25, 1.5, 2.] {
                // H stands on the baseline: its ink ends there.
                let end = |font, y| {
                    let mut s = Surface::scaled(48, 64, scale);
                    draw(&mut s, 2, y, "H", font);
                    ink_rows(&s).unwrap().1
                };
                let lower = 10 + line(body) - line(font);
                assert_eq!(
                    end(font, lower),
                    end(body, 10),
                    "cut {source} beside 15 px at {scale}"
                );
            }
        }
    }

    /// On a [LineBox](super::super::LineBox) every cut ends its ink on the
    /// row of the line's own size, and text of the system's fonts moves as
    /// far as the baked text beside it.
    #[test]
    fn device_text_stands_on_its_line_box() {
        use super::super::{LineBox, Stand};
        let white = Color::rgb(255, 255, 255);
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for y in 3..7 {
                let line = LineBox::centred_in(11, 1430, y, 18);
                let Stand { y: top, nudge } = line.stand(11, scale, 0.);
                let stands = row(top, 11, scale.into(), 0.) as i32 + nudge;
                for (source, font) in every_font() {
                    let mut s = Surface::scaled(48, 64, scale);
                    super::super::draw_with(&mut s, 128, line, "H", font, white);
                    let end = ink_rows(&s).unwrap().1;
                    assert_eq!(end, stands, "cut {source} from {y} at {scale}");
                }
                let first = |at: LineBox| {
                    let mut s = Surface::scaled_recorder(48, 64, scale, 8192);
                    super::super::draw(&mut s, 2, at, "\u{5d0}", 11, white);
                    s.commands()[0].rect.y
                };
                assert_eq!(first(line), first(top.into()) + nudge, "{y} at {scale}");
            }
        }
    }

    /// The system's fonts stand on the baseline of the Outfit letters beside
    /// them, whatever their own measures, and code on the row its face has
    /// in a line of its own.
    #[test]
    fn system_text_stands_on_its_line() {
        use super::super::{LineBox, draw, fallback, mono};
        let white = Color::rgb(255, 255, 255);
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for size in [12, 13, 15, 16, 22] {
                let line = LineBox::centred(size, 4, 40);
                let foot = |paint: &dyn Fn(&mut Surface)| {
                    let mut s = Surface::scaled(64, 64, scale);
                    paint(&mut s);
                    ink_rows(&s).unwrap().1
                };
                // The Cyrillic En, which Outfit lacks, has flat feet too.
                let system = foot(&|s| draw(s, 8, line, "\u{41d}", size, white));
                let outfit = foot(&|s| draw(s, 8, line, "H", size, white));
                assert_eq!(system, outfit, "{size} px at {scale}");
                let face = fallback::fixed();
                let at = line.stand_fixed(size, scale, 0., (face.ascent, face.descent));
                let code = foot(&|s| mono::draw(s, 8, line, "H", size, white));
                assert_eq!(i64::from(code), at.row(size, scale), "{size} px at {scale}");
                // In a sentence code is on the baseline of the words.
                let words = LineBox::centred(16, 4, 40);
                let word = foot(&|s| draw(s, 8, words, "H", 16, white));
                let code = foot(&|s| mono::draw_beside(s, 8 << 6, words, "H", size, white));
                assert_eq!(code, word, "{size} px in 16 at {scale}");
            }
        }
    }

    /// Tabs and line breaks take a space and other controls nothing, at
    /// every scale, as the bake has them.
    #[test]
    fn device_text_spaces_tabs_and_hides_controls() {
        let white = Color::rgb(255, 255, 255);
        let rects = |text: &str| {
            let mut s = Surface::scaled_recorder(200, 40, 1.5, 8192);
            super::super::draw(&mut s, 0, 0, text, 15, white);
            s.commands().iter().map(|c| c.rect).collect::<Vec<_>>()
        };
        assert!(rects("\t\r\u{7}\u{1b}\u{7f}\0").is_empty());
        assert_eq!(rects("a\tb"), rects("a b"));
        assert_eq!(rects("a\u{7}\u{1b}b"), rects("ab"));
    }

    #[test]
    fn device_text_lands_on_device_pixels_with_scale_1_layout() {
        const TEXT: &str = "Zażółć gęślą jaźń 0123";
        for ((source, font), scale) in every_font().flat_map(|f| [1.25, 1.5, 2.].map(|s| (f, s))) {
            let mut cpu = Surface::scaled(260, 48, scale);
            let mut rec = Surface::scaled_recorder(260, 48, scale, 8192);
            for s in [&mut cpu, &mut rec] {
                draw(s, 3, 2, TEXT, font);
            }
            // Recorded masks replay onto the CPU picture exactly.
            let mut replay = Surface::scaled(260, 48, scale);
            let (atlas, stride, _) = rec.atlas();
            for c in rec.commands() {
                let (x, y) = c.mask.unwrap();
                let mut bytes = Vec::new();
                for row in y..y + c.rect.height {
                    let at = (row * stride + x) as usize;
                    bytes.extend_from_slice(&atlas[at..at + c.rect.width as usize]);
                }
                replay.device_mask(c.rect, (0, 0), c.color, || bytes);
            }
            assert!(cpu.pixels() == replay.pixels(), "cut {source} at {scale}");
            // The ink spans the scaled width of the text, nothing more.
            let width = super::super::measured(TEXT, font);
            let right = rec
                .commands()
                .iter()
                .map(|c| c.rect.x + c.rect.width as i32)
                .max()
                .unwrap();
            let left = rec.commands().iter().map(|c| c.rect.x).min().unwrap();
            let start = (3. * f64::from(scale)) as i32;
            let end = ((3 + width) as f64 * f64::from(scale)).round() as i32;
            assert!(
                left >= start - 1 && right <= end + 2,
                "cut {source} at {scale}: {left}..{right} for {start}..{end}"
            );
        }
    }
}
