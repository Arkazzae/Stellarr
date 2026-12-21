//! Lazily initialize system font discovery only for unbaked graphemes.
//! Keep glyph data in memory on the rendering thread, never persist fonts.
use super::Stand;
use crate::paint::{Color, Rect, Surface};
use cosmic_text::{Attrs, Buffer, FontSystem, Metrics, Shaping, SwashCache};
use std::{cell::RefCell, collections::HashMap, ffi::OsStr, path::PathBuf};

struct Run {
    buffer: Buffer,
    advance: u64,
    last_fit: Option<(u32, usize)>,
    image: Option<(Color, Vec<u8>)>,
    /// What was shaped, kept to shape again off scale 1.
    text: String,
    mono: bool,
    /// The run shaped and drawn at the device size, for one scale.
    device: Option<Device>,
}

/// A run at a display scale other than 1, shaped at the device size so its
/// ink is sharp there.
struct Device {
    scale: u32,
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
fn with_faces(
    system: FontSystem,
    add: impl FnOnce(&mut cosmic_text::fontdb::Database),
) -> FontSystem {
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
        Self {
            system,
            cache: SwashCache::new(),
            runs: HashMap::new(),
            count: 0,
        }
    }
}

pub(super) fn render(
    value: &str,
    size: u32,
    target: Option<(&mut Surface, i32, Stand, Color)>,
) -> u64 {
    render_family(value, size, target, false)
}
pub(super) fn render_family(
    value: &str,
    size: u32,
    target: Option<(&mut Surface, i32, Stand, Color)>,
    mono: bool,
) -> u64 {
    with_run(value, size, mono, false, |run, system, cache, h| {
        if let Some((s, x, at, color)) = target {
            run.paint(s, x, at, color, (system, cache), h);
        }
        run.advance
    })
}

pub(super) fn directional(
    value: &str,
    size: u32,
    target: Option<(&mut Surface, i32, Stand, Color)>,
    inspect: impl FnOnce(&Buffer),
) -> u64 {
    with_run(value, size, false, true, |run, system, cache, h| {
        inspect(&run.buffer);
        if let Some((s, x, at, color)) = target {
            run.paint(s, x, at, color, (system, cache), h);
        }
        run.advance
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
    let known = with_run(value, size, false, true, |run, _, _, _| {
        if (run.advance + 32) / 64 <= u64::from(limit) {
            Some(value.len())
        } else {
            run.last_fit
                .filter(|(w, _)| *w == limit)
                .map(|(_, end)| end)
        }
    });
    known.unwrap_or_else(|| {
        let end = measure();
        with_run(value, size, false, true, |run, _, _, _| {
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
    mono: bool,
    directional: bool,
    f: impl FnOnce(&mut Run, &mut FontSystem, &mut SwashCache, u32) -> T,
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
        let fonts = slot.get_or_insert_with(|| Fonts::new(system_fonts()));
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
        let map = runs
            .entry(size + u32::from(mono) * 256 + u32::from(directional) * 512)
            .or_default();
        if !map.contains_key(value) {
            #[cfg(test)]
            SHAPED.set(SHAPED.get() + 1);
            let mut buffer = Buffer::new(system, Metrics::new(size as f32, h as f32));
            let attrs = if mono {
                Attrs::new().family(cosmic_text::Family::Monospace)
            } else {
                Attrs::new()
            };
            let source = if directional {
                format!("{LTR}{value}")
            } else {
                value.to_owned()
            };
            buffer.set_text(system, &source, &attrs, Shaping::Advanced);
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
                    last_fit: None,
                    text: source,
                    mono,
                    device: None,
                },
            );
            // Charge for shaped text and potential RGBA coverage. Cap the
            // combined cache even when every line contains different text.
            *count += 1 + value.len() / 16 + (advance.div_ceil(64) as usize * h as usize) / 1024;
        }
        f(map.get_mut(value).unwrap(), system, cache, h)
    })
}
impl Run {
    fn paint(
        &mut self,
        s: &mut Surface,
        x: i32,
        at: Stand,
        color: Color,
        fonts: (&mut FontSystem, &mut SwashCache),
        h: u32,
    ) {
        if s.scale() != 1. {
            return self.paint_device(s, x, at, color, fonts, h);
        }
        let (system, cache) = fonts;
        let width = self.advance.div_ceil(64) as u32 + 4;
        for start in (0..width).step_by(2048) {
            let w = (width - start).min(2048);
            let left = x.saturating_sub(2).saturating_add(start as i32);
            if left >= s.width() as i32 {
                break;
            }
            if left.saturating_add(w as i32) <= 0 {
                continue;
            }
            if width > 2048 || self.image.as_ref().is_none_or(|(c, _)| *c != color) {
                let mut data = vec![0; (w * h * 4) as usize];
                let ink = cosmic_text::Color::rgba(color.r, color.g, color.b, color.a);
                self.buffer.draw(system, cache, ink, |dx, dy, _, _, c| {
                    let px = (dx + 2 - start as i32) as u32;
                    if px < w && (dy as u32) < h && c.a() != 0 {
                        let i = 4 * (dy as usize * w as usize + px as usize);
                        data[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
                    }
                });
                self.image = Some((color, data));
            }
            s.bitmap(
                Rect::new(left, at.y, w, h),
                w,
                h,
                &self.image.as_ref().unwrap().1,
                false,
            );
        }
    }
}

impl Run {
    /// [Run::paint] off scale 1: the run shaped again at the device size,
    /// its pen at the device pixel nearest the logical one.
    fn paint_device(
        &mut self,
        s: &mut Surface,
        x: i32,
        Stand { y, nudge }: Stand,
        color: Color,
        (system, cache): (&mut FontSystem, &mut SwashCache),
        h: u32,
    ) {
        let scale = s.scale();
        if self
            .device
            .as_ref()
            .is_none_or(|d| d.scale != scale.to_bits())
        {
            let metrics = self.buffer.metrics();
            let mut buffer = Buffer::new(
                system,
                Metrics::new(metrics.font_size * scale, metrics.line_height * scale),
            );
            let attrs = if self.mono {
                Attrs::new().family(cosmic_text::Family::Monospace)
            } else {
                Attrs::new()
            };
            buffer.set_text(system, &self.text, &attrs, Shaping::Advanced);
            let advance = buffer
                .layout_runs()
                .next()
                .map_or(0, |r| (r.line_w * 64.).round() as u64);
            self.device = Some(Device {
                scale: scale.to_bits(),
                buffer,
                advance,
                image: None,
            });
        }
        let device = self.device.as_mut().unwrap();
        let at = |v: i32| (f64::from(v) * f64::from(scale)).round() as i64;
        let pad = (2. * scale).round() as u32;
        let height = (h as f32 * scale).ceil() as u32;
        let width = device.advance.div_ceil(64) as u32 + 2 * pad;
        let top = (at(y) + i64::from(nudge)).clamp(i32::MIN.into(), i32::MAX.into()) as i32;
        for start in (0..width).step_by(2048) {
            let w = (width - start).min(2048);
            let left = (at(x) - i64::from(pad) + i64::from(start))
                .clamp(i32::MIN.into(), i32::MAX.into()) as i32;
            if left >= s.device_width() as i32 {
                break;
            }
            if left.saturating_add(w as i32) <= 0 {
                continue;
            }
            if width > 2048 || device.image.as_ref().is_none_or(|(c, _)| *c != color) {
                let mut data = vec![0; (w * height * 4) as usize];
                let ink = cosmic_text::Color::rgba(color.r, color.g, color.b, color.a);
                device.buffer.draw(system, cache, ink, |dx, dy, _, _, c| {
                    let px = (dx + pad as i32 - start as i32) as u32;
                    if px < w && (dy as u32) < height && c.a() != 0 {
                        let i = 4 * (dy as usize * w as usize + px as usize);
                        data[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
                    }
                });
                device.image = Some((color, data));
            }
            s.device_bitmap(
                Rect::new(left, top, w, height),
                w,
                height,
                &device.image.as_ref().unwrap().1,
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let mono = Attrs::new().family(cosmic_text::Family::Monospace);
        buffer.set_text(&mut fonts.system, "x", &mono, Shaping::Advanced);
        assert!(buffer.layout_runs().next().is_some_and(|r| r.line_w > 0.));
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
                    .any(|map| map[text].image.is_some())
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
