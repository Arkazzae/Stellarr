//! Use the system's fonts only for unbaked graphemes and code. They are found
//! at the first of those, unless [find_fonts] looked for them ahead.
//! Keep glyph data in memory on the rendering thread, never persist fonts.
use super::Stand;
use crate::paint::{Color, Rect, Surface};
use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache,
    fontdb::{Database, Style, Weight},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::OsStr,
    path::PathBuf,
    sync::{Mutex, PoisonError},
    thread::{Builder, JoinHandle},
};

/// Which of the system's faces a run is set in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Cut {
    Prose,
    Code,
    /// The heavier cut of the face code has, for a name that is a code.
    Strong,
}

struct Run {
    shaped: Shaped,
    last_fit: Option<(u32, usize)>,
    /// What was shaped, kept to shape again off scale 1.
    text: String,
    cut: Cut,
    /// The run at one display scale other than 1, shaped at the device size
    /// so its ink is sharp there.
    device: Option<(u32, Shaped)>,
}

/// Text shaped at one size, with the picture of it last drawn.
struct Shaped {
    buffer: Buffer,
    /// In 1/64 px.
    advance: u64,
    /// The row of the picture under its baseline.
    row: i32,
    /// The picture in one color, with the pen at one quarter of a pixel.
    image: Option<((Color, u8), Vec<u8>)>,
}
impl Shaped {
    fn new(system: &mut FontSystem, text: &str, cut: Cut, metrics: Metrics) -> Self {
        let mut buffer = Buffer::new(system, metrics);
        let attrs = attrs(system, text, cut);
        buffer.set_text(system, text, &attrs, Shaping::Advanced);
        let (advance, row) = buffer.layout_runs().next().map_or((0, 0), |r| {
            ((r.line_w * 64.).round() as u64, r.line_y as i32)
        });
        Self {
            buffer,
            advance,
            row,
            image: None,
        }
    }
}
struct Fonts {
    system: FontSystem,
    cache: SwashCache,
    runs: HashMap<u32, HashMap<String, Run>>,
    count: usize,
    fixed: Option<Fixed>,
}

/// The measures of the fixed-width face, in ems.
#[derive(Clone, Copy)]
pub(super) struct Fixed {
    pub advance: f64,
    pub ascent: f64,
    pub descent: f64,
}

/// The fixed-width families the web names in its `--font-mono`, then those
/// Linux desktops come with, which its `monospace` stands for there.
const FIXED: [&str; 7] = [
    "SF Mono",
    "Cascadia Mono",
    "Menlo",
    "Consolas",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
    "Liberation Mono",
];

/// The first of [FIXED] a system has as an upright regular face.
fn fixed_family(db: &Database) -> Option<&'static str> {
    FIXED.into_iter().find(|&name| {
        db.faces().any(|face| {
            face.weight == Weight::NORMAL
                && face.style == Style::Normal
                && face.families.iter().any(|(family, _)| family == name)
        })
    })
}

/// The measures of the face code is drawn in, read once.
pub(super) fn fixed() -> Fixed {
    FONTS.with_borrow_mut(|slot| {
        let Fonts { system, fixed, .. } = slot.get_or_insert_with(|| COMING.fonts());
        *fixed.get_or_insert_with(|| {
            let shaped = Shaped::new(system, "0", Cut::Code, Metrics::new(16., 20.));
            let glyph = (shaped.buffer.layout_runs().next())
                .and_then(|run| run.glyphs.first().map(|g| (g.font_id, g.w / g.font_size)));
            let measured = glyph.and_then(|(id, advance)| {
                let font = system.get_font(id)?;
                let face = font.rustybuzz();
                // Windows measures a face by its own pair, unless the face
                // asks for the typographic one.
                let own = (face.tables().os2)
                    .filter(|table| cfg!(windows) && !table.use_typographic_metrics())
                    .map(|table| (table.windows_ascender(), table.windows_descender()));
                let (ascent, descent) = own.unwrap_or((face.ascender(), face.descender()));
                let em = f64::from(face.units_per_em());
                Some(Fixed {
                    advance: advance.into(),
                    ascent: f64::from(ascent) / em,
                    descent: -f64::from(descent) / em,
                })
            });
            // No face at all: the measures of the usual ones.
            measured.unwrap_or(Fixed {
                advance: 0.602,
                ascent: 0.928,
                descent: 0.236,
            })
        })
    })
}
thread_local! {
    static FONTS: RefCell<Option<Fonts>> = const { RefCell::new(None) };
}
#[cfg(test)]
thread_local! {
    static SHAPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Runs this thread has shaped.
#[cfg(test)]
pub(super) fn shaped() -> usize {
    SHAPED.get()
}

/// Release shaped strings, scratch buffers and raster images on this UI
/// thread. Keep the system font catalogue to avoid rescanning the disk.
pub fn clear_cache() {
    super::bidi::forget_fits();
    FONTS.with_borrow_mut(|slot| {
        if let Some(fonts) = slot.take() {
            let (locale, db) = fonts.system.into_locale_and_db();
            *slot = Some(Fonts::new(FontSystem::new_with_locale_and_db(locale, db)));
        }
    });
}

/// The web's Outfit, unpacked from its WOFF2 files by
/// tools/bake-outfit.mjs: drawn off scale 1 by [super::device], and the
/// face of a system that has no fonts of its own.
pub(super) static OUTFIT: [&[u8]; 2] = [
    include_bytes!("outfit-latin.ttf"),
    include_bytes!("outfit-latin-ext.ttf"),
];

/// The system's fonts while a thread looks for them.
struct Coming(Mutex<Option<JoinHandle<Option<Fonts>>>>);
static COMING: Coming = Coming(Mutex::new(None));

impl Coming {
    fn look(&self) {
        let look = || {
            FONTS.set(Some(Fonts::new(system_fonts())));
            // What the first code and the first emoji read is read here as well.
            fixed();
            let mut unseen = Surface::new(24, 24);
            let at = Stand { y: 0, nudge: 0 };
            render("🙂", 16, Some((&mut unseen, 0, at, Color::rgb(0, 0, 0))));
            FONTS.take()
        };
        let coming = Builder::new().name("fonts".into()).spawn(look).ok();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = coming;
    }

    /// The fonts the thread found, waiting for it if need be, or found now.
    fn fonts(&self) -> Fonts {
        let coming = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        let found = coming.and_then(|found| found.join().ok().flatten());
        found.unwrap_or_else(|| Fonts::new(system_fonts()))
    }
}

/// Looks for the system's fonts on a thread of its own, for an app to do when
/// it starts. On a disk not read yet that takes a second and more, for which
/// the UI thread would stand still at the first emoji or piece of code.
pub fn find_fonts() {
    COMING.look()
}

/// The system's fonts. On Linux they are found through fontconfig's
/// config, so a system without /etc/fonts/fonts.conf finds none even with
/// fonts installed; the folders fontconfig reads by default are read then.
fn system_fonts() -> FontSystem {
    let system = FontSystem::new();
    if system.db().faces().next().is_some() {
        return system;
    }
    let home = std::env::var_os("HOME");
    let data = std::env::var_os("XDG_DATA_HOME");
    with_faces(system, |db| {
        for folder in font_folders(home.as_deref(), data.as_deref()) {
            db.load_fonts_dir(folder);
        }
    })
}

/// Adds faces to a font system. It sorts out the monospaced faces, and
/// those of each script, only when made, so it is made again over the
/// larger database; added in place, code would find no monospaced face.
fn with_faces(system: FontSystem, add: impl FnOnce(&mut Database)) -> FontSystem {
    let (locale, mut db) = system.into_locale_and_db();
    add(&mut db);
    FontSystem::new_with_locale_and_db(locale, db)
}

/// The font folders fontconfig's own config names, where there is one.
fn font_folders(home: Option<&OsStr>, data: Option<&OsStr>) -> Vec<PathBuf> {
    if !cfg!(all(
        unix,
        not(any(target_os = "macos", target_os = "android"))
    )) {
        return Vec::new();
    }
    let mut folders = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ];
    let home = home.filter(|h| !h.is_empty()).map(PathBuf::from);
    let data = data
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".local/share")));
    folders.extend(data.map(|d| d.join("fonts")));
    folders.extend(home.map(|h| h.join(".fonts")));
    folders
}

impl Fonts {
    fn new(mut system: FontSystem) -> Self {
        // A system with no fonts at all, as a minimal Linux install has,
        // would leave shaping without a face, which cosmic-text does not
        // survive. The bundled Outfit stands in, and what it lacks draws
        // as its missing-glyph box.
        if system.db().faces().next().is_none() {
            system = with_faces(system, |db| {
                for face in OUTFIT {
                    db.load_font_data(face.to_vec());
                }
            });
        }
        if let Some(family) = fixed_family(system.db()) {
            system.db_mut().set_monospace_family(family);
        }
        Self {
            system,
            cache: SwashCache::new(),
            runs: HashMap::new(),
            count: 0,
            fixed: None,
        }
    }
}

/// The families `text` is looked for in first. A character that asks to be
/// an emoji (U+FE0F, as in ❤️) comes from the colour font where the system
/// has one, as a browser takes it, and not from the first text font that
/// has an outline of it. Prose keeps its own font, which has its digits.
fn attrs(system: &FontSystem, text: &str, cut: Cut) -> Attrs<'static> {
    const COLOUR: [&str; 3] = ["Noto Color Emoji", "Segoe UI Emoji", "Apple Color Emoji"];
    let has = |name: &&str| {
        let mut faces = system.db().faces();
        faces.any(|f| f.families.iter().any(|(family, _)| family == name))
    };
    // Most pictographs, including the cat faces, have emoji presentation
    // by default. A text selector still explicitly requests an outline.
    let pictograph = |ch| {
        icu_properties::CodePointSetData::new::<icu_properties::props::EmojiPresentation>()
            .contains(ch)
    };
    if !text.starts_with(LTR)
        && !text.contains('\u{fe0e}')
        && (text.contains('\u{fe0f}') || text.chars().next().is_some_and(pictograph))
        && let Some(name) = COLOUR.into_iter().find(has)
    {
        return Attrs::new().family(Family::Name(name));
    }
    let code = Attrs::new().family(Family::Monospace);
    match cut {
        Cut::Prose => Attrs::new(),
        Cut::Code => code,
        Cut::Strong => code.weight(strong(system.db())),
    }
}
/// The weight a browser takes of the fixed-width family for the 550 that
/// names have: the lightest it has from there up, or else the regular one.
fn strong(db: &Database) -> Weight {
    let family = db.family_name(&Family::Monospace);
    let upright = db.faces().filter(|face| {
        face.style == Style::Normal && face.families.iter().any(|(name, _)| name == family)
    });
    let weights = upright.map(|face| face.weight).filter(|w| w.0 >= 550);
    weights.min_by_key(|w| w.0).unwrap_or(Weight::NORMAL)
}

/// Where a run is drawn: its pen, in 1/64 pixels, and its line.
pub(super) type Target<'a> = (&'a mut Surface, i64, Stand, Color);

pub(super) fn render(value: &str, size: u32, target: Option<Target>) -> u64 {
    render_family(value, size, target, Cut::Prose)
}
pub(super) fn render_family(value: &str, size: u32, target: Option<Target>, cut: Cut) -> u64 {
    with_run(value, size, cut, false, |run, system, cache| {
        if let Some(target) = target {
            run.paint(target, size, (system, cache));
        }
        run.shaped.advance
    })
}

pub(super) fn directional(
    value: &str,
    size: u32,
    target: Option<Target>,
    inspect: impl FnOnce(&Buffer),
) -> u64 {
    with_run(value, size, Cut::Prose, true, |run, system, cache| {
        inspect(&run.shaped.buffer);
        if let Some(target) = target {
            run.paint(target, size, (system, cache));
        }
        run.shaped.advance
    })
}

// A single width per shaped run covers repeated measurement and painting.
// Prefix shaping can itself evict the run, so release the borrow first.
pub(super) fn directional_fit(
    value: &str,
    size: u32,
    limit: u32,
    measure: impl FnOnce() -> usize,
) -> usize {
    debug_assert!(value.len() <= MAX_BYTES);
    let known = with_run(value, size, Cut::Prose, true, |run, _, _| {
        if (run.shaped.advance + 32) / 64 <= u64::from(limit) {
            Some(value.len())
        } else {
            run.last_fit
                .filter(|(w, _)| *w == limit)
                .map(|(_, end)| end)
        }
    });
    known.unwrap_or_else(|| {
        let end = measure();
        with_run(value, size, Cut::Prose, true, |run, _, _| {
            run.last_fit = Some((limit, end))
        });
        end
    })
}

// LTR isolation matches the web message container, including lines whose
// first strong character is Arabic followed by a Latin name or number.
pub(super) const LTR: &str = "\u{200e}";
pub(super) const MAX_BYTES: usize = 1024;
fn with_run<T>(
    value: &str,
    size: u32,
    cut: Cut,
    directional: bool,
    f: impl FnOnce(&mut Run, &mut FontSystem, &mut SwashCache) -> T,
) -> T {
    // Pathological single clusters must not become unbounded cache keys.
    let value = if value.len() > MAX_BYTES {
        "�"
    } else {
        value
    };
    // The baked sizes' range, and the web's 40 px cheer of emoji: other
    // sizes no longer fall back to 14 px.
    let size = if size == 40 { 40 } else { size.clamp(10, 28) };
    let h = size + 4;
    FONTS.with_borrow_mut(|slot| {
        let fonts = slot.get_or_insert_with(|| COMING.fonts());
        let Fonts {
            system,
            cache,
            runs,
            count,
            ..
        } = fonts;
        if *count >= 1024 {
            runs.clear();
            *cache = SwashCache::new();
            *count = 0;
        }
        let map = runs
            .entry(size + cut as u32 * 256 + u32::from(directional) * 1024)
            .or_default();
        if !map.contains_key(value) {
            #[cfg(test)]
            SHAPED.set(SHAPED.get() + 1);
            let source = if directional {
                format!("{LTR}{value}")
            } else {
                value.to_owned()
            };
            let shaped = Shaped::new(system, &source, cut, Metrics::new(size as f32, h as f32));
            let advance = shaped.advance;
            map.insert(
                value.into(),
                Run {
                    shaped,
                    last_fit: None,
                    text: source,
                    cut,
                    device: None,
                },
            );
            // Charge for shaped text and potential RGBA coverage. Cap the
            // combined cache even when every line contains different text.
            *count += 1 + value.len() / 16 + (advance.div_ceil(64) as usize * h as usize) / 1024;
        }
        f(map.get_mut(value).unwrap(), system, cache)
    })
}
impl Run {
    /// Draws the run at the display's scale, its baseline on the device row
    /// where text of `size` px on that line has it, as the browser puts every
    /// font of a line on one baseline.
    fn paint(
        &mut self,
        (s, pen, at, color): Target,
        size: u32,
        (system, cache): (&mut FontSystem, &mut SwashCache),
    ) {
        let scale = s.scale();
        let shaped = if scale == 1. {
            &mut self.shaped
        } else {
            let made = self.device.take().filter(|(of, _)| *of == scale.to_bits());
            let (_, shaped) = self.device.insert(made.unwrap_or_else(|| {
                let one = self.shaped.buffer.metrics();
                let metrics = Metrics::new(one.font_size * scale, one.line_height * scale);
                let shaped = Shaped::new(system, &self.text, self.cut, metrics);
                (scale.to_bits(), shaped)
            }));
            shaped
        };
        let whole = |v: i64| v.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
        // Code lands on quarters of a pixel, as Outfit does. Other text may
        // hold pictures, which have whole pixels only.
        let quarter = if self.cut != Cut::Prose {
            (pen as f64 * f64::from(scale) / 16.).round() as i64
        } else {
            let pixel = (pen + 32) >> 6;
            (pixel as f64 * f64::from(scale)).round() as i64 * 4
        };
        let phase = (quarter & 3) as u8;
        let pad = (2. * scale).round() as u32;
        let height = (shaped.buffer.metrics().line_height).ceil() as u32;
        let width = shaped.advance.div_ceil(64) as u32 + 2 * pad;
        let top = whole(at.row(size, scale) - i64::from(shaped.row));
        for start in (0..width).step_by(2048) {
            let w = (width - start).min(2048);
            let left = whole((quarter >> 2) - i64::from(pad) + i64::from(start));
            if left >= s.device_width() as i32 {
                break;
            }
            if left.saturating_add(w as i32) <= 0 {
                continue;
            }
            let key = (color, phase);
            if width > 2048 || shaped.image.as_ref().is_none_or(|(k, _)| *k != key) {
                let mut data = vec![0; (w * height * 4) as usize];
                let ink = cosmic_text::Color::rgba(color.r, color.g, color.b, color.a);
                let mut dot = |dx: i32, dy: i32, c: cosmic_text::Color| {
                    let px = (dx + pad as i32 - start as i32) as u32;
                    if px < w && (dy as u32) < height && c.a() != 0 {
                        let i = 4 * (dy as usize * w as usize + px as usize);
                        data[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
                    }
                };
                for run in shaped.buffer.layout_runs() {
                    for glyph in run.glyphs {
                        let glyph = glyph.physical((f32::from(phase) / 4., 0.), 1.);
                        let (x, y) = (glyph.x, run.line_y as i32 + glyph.y);
                        cache.with_pixels(system, glyph.cache_key, ink, |dx, dy, c| {
                            dot(x + dx, y + dy, c)
                        });
                    }
                }
                shaped.image = Some((key, data));
            }
            let rect = Rect::new(left, top, w, height);
            let data = &shaped.image.as_ref().unwrap().1;
            s.device_bitmap(rect, w, height, data, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fonts looked for ahead, on another thread, set text as those found at
    /// its first use. They wait in a place of the test's own, where no other
    /// test takes them.
    #[test]
    fn fonts_found_ahead_are_the_same() {
        let widths = |fonts| {
            FONTS.set(Some(fonts));
            let code = render_family("let 🙂", 16, None, Cut::Code);
            (code, render("🙂", 16, None), fixed().advance)
        };
        let coming = Coming(Mutex::new(None));
        coming.look();
        let ahead = coming.fonts();
        // Fonts found only now have set nothing yet.
        assert!(ahead.count > 0 && ahead.fixed.is_some());
        assert_eq!(widths(ahead), widths(Fonts::new(system_fonts())));
    }

    /// Without fontconfig's config the folders it would name are read: the
    /// system's, the user's data folder's, and the old one in home.
    #[test]
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
    fn fonts_are_found_without_fontconfig_config() {
        let home = Some(OsStr::new("/home/a"));
        let common = ["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from);
        assert_eq!(
            font_folders(home, None),
            [
                &common[..],
                &["/home/a/.local/share/fonts".into(), "/home/a/.fonts".into()]
            ]
            .concat()
        );
        assert_eq!(
            font_folders(home, Some(OsStr::new("/data"))),
            [
                &common[..],
                &["/data/fonts".into(), "/home/a/.fonts".into()]
            ]
            .concat()
        );
        assert_eq!(font_folders(None, Some(OsStr::new(""))), common);
    }

    /// With no fonts on the system, shaping falls back to the bundled
    /// Outfit and draws, where it would otherwise panic.
    #[test]
    fn shaping_survives_a_system_without_fonts() {
        let empty = cosmic_text::fontdb::Database::new();
        let mut fonts = Fonts::new(FontSystem::new_with_locale_and_db("en".into(), empty));
        assert!(fonts.system.db().faces().next().is_some());
        let mut buffer = Buffer::new(&mut fonts.system, Metrics::new(15., 19.));
        let attrs = Attrs::new();
        for text in ["ŧ", "Ж漢", "\u{200e}שלום", "🦀"] {
            buffer.set_text(&mut fonts.system, text, &attrs, Shaping::Advanced);
            let width = buffer.layout_runs().next().map_or(0., |r| r.line_w);
            assert!(width > 0., "{text:?} took no room");
        }
        let mono = Attrs::new().family(Family::Monospace);
        buffer.set_text(&mut fonts.system, "x", &mono, Shaping::Advanced);
        assert!(buffer.layout_runs().next().is_some_and(|r| r.line_w > 0.));
    }

    /// ❤️ is a red heart where the system has colour emoji, though a text
    /// font has an outline of it; ❤ alone and prose keep the text font.
    #[test]
    fn a_character_that_asks_to_be_an_emoji_gets_the_colour_font() {
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_font_data(OUTFIT[0].to_vec());
        fn family(db: &cosmic_text::fontdb::Database, text: &str, cut: Cut) -> Family<'static> {
            let system = FontSystem::new_with_locale_and_db("en".into(), db.clone());
            attrs(&system, text, cut).family
        }
        assert_eq!(family(&db, "❤\u{fe0f}", Cut::Prose), Family::SansSerif);
        let mut face = db.faces().next().unwrap().clone();
        face.families[0].0 = "Noto Color Emoji".into();
        db.push_face_info(face);
        for cut in [Cut::Prose, Cut::Code] {
            let colour = Family::Name("Noto Color Emoji");
            for text in ["❤\u{fe0f}", "😸", "😺", "🐱", "🐈", "😻", "🐈‍⬛"] {
                assert_eq!(family(&db, text, cut), colour);
            }
            assert_ne!(family(&db, "🐈\u{fe0e}", cut), colour);
        }
        assert_eq!(family(&db, "❤", Cut::Prose), Family::SansSerif);
        let prose = format!("{LTR}שלום 5 ❤\u{fe0f}");
        assert_eq!(family(&db, &prose, Cut::Prose), Family::SansSerif);
    }

    /// The browser's search from 550: upwards first, and no heavier than it
    /// has to be.
    #[test]
    fn a_name_that_is_a_code_takes_the_lightest_heavy_cut() {
        let mut db = Database::new();
        db.load_font_data(OUTFIT[0].to_vec());
        db.set_monospace_family("Code");
        let one = db.faces().next().unwrap().clone();
        let mut add = |name: &str, weight: u16, style| {
            let mut face = one.clone();
            face.families[0].0 = name.into();
            (face.weight, face.style) = (Weight(weight), style);
            db.push_face_info(face);
            strong(&db)
        };
        assert_eq!(add("Code", 400, Style::Normal), Weight::NORMAL);
        assert_eq!(add("Other", 700, Style::Normal), Weight::NORMAL);
        assert_eq!(add("Code", 600, Style::Italic), Weight::NORMAL);
        assert_eq!(add("Code", 900, Style::Normal), Weight(900));
        assert_eq!(add("Code", 700, Style::Normal), Weight(700));
    }

    #[test]
    fn reset_releases_text_and_rasters_and_allows_redraw() {
        let mut surface = Surface::new(240, 32);
        let text = "סודי 123";
        let w = directional(
            text,
            16,
            Some((
                &mut surface,
                0,
                Stand { y: 0, nudge: 0 },
                Color::rgb(255, 255, 255),
            )),
            |_| {},
        );
        FONTS.with_borrow(|slot| {
            assert!(
                slot.as_ref()
                    .unwrap()
                    .runs
                    .values()
                    .filter_map(|map| map.get(text))
                    .any(|run| run.shaped.image.is_some())
            );
        });
        clear_cache();
        FONTS.with_borrow(|slot| {
            let fonts = slot.as_ref().unwrap();
            assert!(fonts.runs.is_empty());
            assert_eq!(fonts.count, 0);
        });
        assert_eq!(directional(text, 16, None, |_| {}), w);
    }
}
