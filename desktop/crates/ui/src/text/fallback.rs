//! Lazily initialize system font discovery only for unbaked graphemes.
//! Keep glyph data in memory on the rendering thread, never persist fonts.
use crate::paint::{Color, Rect, Surface};
use cosmic_text::{Attrs, Buffer, FontSystem, Metrics, Shaping, SwashCache};
use std::{cell::RefCell, collections::HashMap};

struct Run {
    buffer: Buffer,
    advance: u64,
    image: Option<(Color, Vec<u8>)>,
}
struct Fonts {
    system: FontSystem,
    cache: SwashCache,
    runs: HashMap<u32, HashMap<String, Run>>,
    count: usize,
}
thread_local! {
    static FONTS:RefCell<Fonts>=RefCell::new(Fonts{system:FontSystem::new(),cache:SwashCache::new(),runs:HashMap::new(),count:0});
}
pub(super) fn render(
    value: &str,
    size: u32,
    target: Option<(&mut Surface, i32, i32, Color)>,
) -> u64 {
    render_family(value, size, target, false)
}
pub(super) fn render_family(
    value: &str,
    size: u32,
    target: Option<(&mut Surface, i32, i32, Color)>,
    mono: bool,
) -> u64 {
    let size = match size {
        12..=16 | 18..=20 | 25 | 28 => size,
        _ => 14,
    };
    let h = size + 4;
    FONTS.with_borrow_mut(|fonts| {
        let Fonts {
            system,
            cache,
            runs,
            count,
        } = fonts;
        if *count >= 1024 {
            runs.clear();
            *cache = SwashCache::new();
            *count = 0;
        }
        let map = runs.entry(size + u32::from(mono) * 256).or_default();
        if !map.contains_key(value) {
            let mut buffer = Buffer::new(system, Metrics::new(size as f32, h as f32));
            let attrs = if mono {
                Attrs::new().family(cosmic_text::Family::Monospace)
            } else {
                Attrs::new()
            };
            buffer.set_text(system, value, &attrs, Shaping::Advanced);
            let advance = buffer
                .layout_runs()
                .next()
                .map_or(0, |r| (r.line_w * 64.).round() as u64);
            map.insert(
                value.into(),
                Run {
                    buffer,
                    advance,
                    image: None,
                },
            );
            *count += 1;
        }
        let run = map.get_mut(value).unwrap();
        if let Some((s, x, y, color)) = target {
            let w = run.advance.div_ceil(64).min(2044) as u32 + 4;
            if run.image.as_ref().is_none_or(|(c, _)| *c != color) {
                let mut data = vec![0; (w * h * 4) as usize];
                let ink = cosmic_text::Color::rgba(color.r, color.g, color.b, color.a);
                run.buffer.draw(system, cache, ink, |dx, dy, _, _, c| {
                    let px = (dx + 2) as u32;
                    if px < w && (dy as u32) < h && c.a() != 0 {
                        let i = 4 * (dy as usize * w as usize + px as usize);
                        data[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
                    }
                });
                run.image = Some((color, data));
            }
            s.bitmap(
                Rect::new(x.saturating_sub(2), y, w, h),
                w,
                h,
                &run.image.as_ref().unwrap().1,
                false,
            );
        }
        run.advance
    })
}
