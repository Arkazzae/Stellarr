//! Keep joining, visual order and hit geometry together for RTL prose.
//! Logical strings, byte offsets and the monospace source grid stay intact.
use super::{Color, Stand, Surface, fallback, units, width};
use std::{cell::RefCell, collections::HashMap, ops::Range};

/// The shaping engine determines the actual bidi levels. This gate keeps
/// ordinary Latin labels and single emoji on the existing atlas path.
pub fn directional(value: &str) -> bool {
    value.chars().any(|c| {
        matches!(c as u32,
        0x590..=0x8ff | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069 |
        0xfb1d..=0xfdff | 0xfe70..=0xfefe | 0x10800..=0x10fff | 0x1e800..=0x1eeff)
    }) && !value.contains(['\n', '\r'])
}

// Bound each shaping job independently of input length. Never cut a
// grapheme in half. The fallback handles an individual oversized cluster.
fn chunk(text: &str) -> &str {
    if text.len() <= fallback::MAX_BYTES {
        return text;
    }
    let mut cursor = unicode_segmentation::GraphemeCursor::new(
        text.floor_char_boundary(fallback::MAX_BYTES),
        text.len(),
        true,
    );
    let end = cursor
        .prev_boundary(text, 0)
        .expect("entire string provided")
        .filter(|&i| i > 0)
        .unwrap_or_else(|| units(text).next().unwrap().1.len());
    &text[..end]
}

pub(super) fn render(
    mut text: &str,
    size: u32,
    mut target: Option<(&mut Surface, i32, Stand, Color)>,
) -> u32 {
    let mut pen = 32u64;
    while !text.is_empty() {
        let run = chunk(text);
        let at = target.as_mut().map(|(s, x, at, color)| {
            (
                &mut **s,
                x.saturating_add((pen / 64).min(i32::MAX as u64) as i32),
                *at,
                *color,
            )
        });
        pen = pen.saturating_add(fallback::directional(run, size, at, |_| {}));
        text = &text[run.len()..];
    }
    (pen / 64).min(u32::MAX.into()) as u32
}

/// Largest fitting prefix approximated on grapheme boundaries, measured
/// with the same contextual shaping used for drawing. Always make progress.
pub fn fitting_prefix(value: &str, size: u32, limit: u32) -> usize {
    remembered(value, size, limit, || {
        if value.len() <= fallback::MAX_BYTES
            && value.len() as u64 * u64::from(size) <= 5 * u64::from(limit)
            && directional(value)
        {
            // Shaped whole, so the answer is about all of it.
            let end = fallback::directional_fit(value, size, limit, || {
                measure_prefix(value, size, limit).0
            });
            return (end, value.len());
        }
        measure_prefix(value, size, limit)
    })
}

/// Where right-to-left lines break, kept so that wrapping the same text
/// again, as the chat and the composer do on every frame, shapes nothing,
/// and typing shapes no line before the change. Long text would
/// otherwise shape anew each time: its prefixes outgrow the shaping
/// cache, which then empties.
///
/// Breaking a paragraph asks about each rest of it in turn. The answer
/// for a rest depends only on its first bytes, those measuring it read:
/// about two lines' worth. Each answer is kept with those bytes and found
/// again by them, wherever the rest now starts and whatever follows.
#[derive(Default)]
struct Fits {
    /// By size, width and a hash of the rest's first [LEAD] bytes.
    lines: HashMap<(u32, u32, u64), Vec<Known>>,
    /// Text and answers kept, in bytes, roughly.
    bytes: usize,
}
struct Known {
    /// The bytes the answer depends on.
    read: Box<str>,
    /// Whether they were all of the rest, which then had to end there.
    whole: bool,
    end: usize,
}
const FITS_BYTES: usize = 4 << 20;
const LEAD: usize = 32;
thread_local! {
    static FITS: RefCell<Fits> = RefCell::default();
}

/// Forgets every fit, with the shaped runs they came from.
pub(super) fn forget_fits() {
    FITS.with_borrow_mut(|fits| *fits = Fits::default());
}

fn lead(value: &str, size: u32, limit: u32) -> (u32, u32, u64) {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    value.as_bytes()[..value.len().min(LEAD)].hash(&mut hash);
    (size, limit, hash.finish())
}

fn remembered(
    value: &str,
    size: u32,
    limit: u32,
    measure: impl FnOnce() -> (usize, usize),
) -> usize {
    let key = lead(value, size, limit);
    let known = FITS.with_borrow(|fits| {
        fits.lines.get(&key)?.iter().find_map(|k| {
            let same = if k.whole {
                value == &*k.read
            } else {
                value.len() > k.read.len() && value.as_bytes().starts_with(k.read.as_bytes())
            };
            same.then_some(k.end)
        })
    });
    if let Some(end) = known {
        return end;
    }
    let (end, read) = measure();
    let read = value.floor_char_boundary(read.max(end));
    FITS.with_borrow_mut(|fits| {
        if fits.bytes > FITS_BYTES {
            *fits = Fits::default();
        }
        fits.bytes += read + 48;
        fits.lines.entry(key).or_default().push(Known {
            read: value[..read].into(),
            whole: read == value.len(),
            end,
        });
    });
    end
}

/// Where `value` fits, and how many of its first bytes deciding that
/// read: the answer holds for any text that starts with them and goes on
/// past them.
fn measure_prefix(value: &str, size: u32, limit: u32) -> (usize, usize) {
    // A grapheme ends where the next character says so: one more read.
    const NEXT: usize = 4;
    let mut consumed = 0;
    let mut remaining = limit;
    let mut seen = 0;
    while consumed < value.len() {
        let piece = chunk(&value[consumed..]);
        let run = piece.split(['\r', '\n']).next().unwrap();
        // Reaching the run's end reads what ended it: a line break, the
        // text's end, or the characters about the shaping job's bound.
        let tail = if run.len() == piece.len() && consumed + piece.len() < value.len() {
            fallback::MAX_BYTES + 2 * NEXT
        } else {
            run.len() + NEXT
        };
        let mut ends = vec![0];
        let mut low = 0;
        for (i, g) in units(run) {
            ends.push(i + g.len());
            let n = ends.len() - 1;
            if !n.is_power_of_two() && ends[n] != run.len() {
                continue;
            }
            seen = seen.max(
                consumed
                    + if ends[n] == run.len() {
                        tail
                    } else {
                        ends[n] + NEXT
                    },
            );
            let pixels = width(&run[..ends[n]], size);
            if pixels > remaining {
                let mut high = n;
                while high > low + 1 {
                    let mid = (low + high) / 2;
                    if width(&run[..ends[mid]], size) <= remaining {
                        low = mid
                    } else {
                        high = mid
                    }
                }
                return (consumed + ends[low.max(usize::from(consumed == 0))], seen);
            }
            low = n;
            if ends[n] == run.len() {
                remaining -= pixels
            }
        }
        seen = seen.max(consumed + tail);
        consumed += run.len();
        if run.len() != piece.len() {
            break;
        }
    }
    (consumed, seen)
}

pub(super) fn wrapped(line: &str, size: u32, limit: u32) -> Option<(&str, Option<&str>)> {
    let prefix = &line[..line.floor_char_boundary(fallback::MAX_BYTES)];
    let head = prefix.split(['\r', '\n']).next()?;
    if !directional(head) {
        return None;
    }
    let end = fitting_prefix(line, size, limit);
    if end == line.len() || line[end..].starts_with(['\r', '\n']) {
        let rest = &line[end..];
        let tail = rest
            .strip_prefix("\r\n")
            .or_else(|| rest.strip_prefix(['\r', '\n']));
        return Some((line[..end].trim_end_matches(' '), tail));
    }
    let split = if line[end..].starts_with(' ') {
        end
    } else {
        line[..end].rfind(' ').unwrap_or(end)
    };
    let tail = line[split..].trim_start_matches(' ');
    let tail = if tail.starts_with(['\r', '\n']) {
        tail.strip_prefix("\r\n")
            .or_else(|| tail.strip_prefix(['\r', '\n']))
    } else {
        (!tail.is_empty()).then_some(tail)
    };
    Some((line[..split].trim_end_matches(' '), tail))
}

// A shaped glyph can cover several graphemes (e.g. lam-alef), or several
// glyphs can belong to one grapheme. Keep only legal editing boundaries.
fn cells(text: &str, size: u32, mut visit: impl FnMut(Range<usize>, u32, u32)) {
    let mut offset = 0;
    let mut pen = 0u64;
    while offset < text.len() {
        let run = chunk(&text[offset..]);
        let mut starts: Vec<_> = units(run).map(|(i, _)| i).collect();
        starts.push(run.len());
        let mut spans = vec![None::<(f32, f32, bool)>; starts.len() - 1];
        let advance = fallback::directional(run, size, None, |buf| {
            let Some(line) = buf.layout_runs().next() else {
                return;
            };
            for g in line.glyphs {
                let start = g.start.saturating_sub(fallback::LTR.len());
                let end = g.end.saturating_sub(fallback::LTR.len());
                if start >= end {
                    continue;
                }
                let a = starts.partition_point(|&i| i <= start) - 1;
                let b = starts.partition_point(|&i| i < end).min(spans.len());
                let step = g.w / (b - a) as f32;
                let rtl = g.level.is_rtl();
                for (i, slot) in spans.iter_mut().enumerate().take(b).skip(a) {
                    let x = g.x + step * if rtl { b - 1 - i } else { i - a } as f32;
                    let span = slot.get_or_insert((x, x + step, rtl));
                    span.0 = span.0.min(x);
                    span.1 = span.1.max(x + step);
                }
            }
        });
        let px = |v: f32| ((pen + (v * 64.).round() as u64 + 32) / 64).min(u32::MAX.into()) as u32;
        for (i, span) in spans.into_iter().enumerate() {
            if let Some((a, b, rtl)) = span {
                let (x, y) = if rtl { (px(b), px(a)) } else { (px(a), px(b)) };
                visit(offset + starts[i]..offset + starts[i + 1], x, y);
            }
        }
        pen += advance;
        offset += run.len();
    }
}

pub(super) fn hit(text: &str, size: u32, x: u32) -> usize {
    let mut best = (u32::MAX, 0);
    cells(text, size, |range, a, b| {
        for (pos, px) in [(range.start, a), (range.end, b)] {
            if x.abs_diff(px) < best.0 {
                best = (x.abs_diff(px), pos)
            }
        }
    });
    best.1
}

pub fn caret_x(text: &str, size: u32, index: usize) -> u32 {
    let mut pos = 0;
    cells(text, size, |r, a, b| {
        if r.start == index {
            pos = a
        } else if r.end == index {
            pos = b
        }
    });
    pos
}

pub fn selection(text: &str, size: u32, range: Range<usize>, mut paint: impl FnMut(Range<u32>)) {
    cells(text, size, |r, a, b| {
        if range.start < r.end && range.end > r.start && a != b {
            paint(a.min(b)..a.max(b))
        }
    })
}

/// Resolve logical byte ranges in left-to-right screen order. A caller can
/// split each range into styles, walking RTL styles from last to first.
/// Each resulting substring still contains its original logical text.
pub fn visual_runs(text: &str, size: u32) -> Vec<(Range<usize>, bool)> {
    let mut runs: Vec<(u32, Range<usize>, bool)> = Vec::new();
    cells(text, size, |range, a, b| {
        let rtl = a > b;
        if let Some((x, prev, dir)) = runs.last_mut()
            && *dir == rtl
            && prev.end == range.start
        {
            prev.end = range.end;
            *x = (*x).min(a.min(b));
        } else {
            runs.push((a.min(b), range, rtl));
        }
    });
    runs.sort_by_key(|r| r.0);
    runs.into_iter()
        .map(|(_, range, dir)| (range, dir))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{caret_at, draw, wrap};

    #[test]
    fn a_byte_order_mark_is_not_right_to_left() {
        // U+FEFF ends the Arabic presentation forms' block but has no
        // direction; the ligatures before it are Arabic.
        assert!(!directional("\u{feff}Hello"));
        assert!(directional("\u{fefb}"));
        assert!(directional("\u{fe70}"));
    }

    #[test]
    fn hebrew_carets_and_mixed_numbers_follow_visual_order() {
        let text = "שלום";
        assert_eq!(caret_x(text, 18, text.len()), 0);
        assert!(caret_x(text, 18, 0) > caret_x(text, 18, 2));
        for (i, _) in units(text) {
            assert_eq!(caret_at(text, 18, caret_x(text, 18, i)), i);
        }
        let mixed = "abc שלום 123";
        let runs = visual_runs(mixed, 18);
        let numbers = runs
            .iter()
            .position(|(r, rtl)| !rtl && mixed[r.clone()].contains("123"))
            .unwrap();
        let hebrew = runs
            .iter()
            .position(|(r, rtl)| *rtl && mixed[r.clone()].contains("שלום"))
            .unwrap();
        assert!(numbers < hebrew);
        let marks = "שָׁלוֹם لَا 👩‍💻";
        for x in 0..=width(marks, 16) {
            let at = caret_at(marks, 16, x);
            assert!(at == marks.len() || units(marks).any(|(i, _)| i == at));
        }
    }

    #[test]
    fn remembered_prefix_tracks_size_and_limit() {
        let value = "See you at 19:30 — غداً نلتقي في الحديقة";
        for size in [15, 20, 15] {
            for w in [225, 225, 256, 1024, 225, 15, 0] {
                let end = fitting_prefix(value, size, w);
                assert!(width(&value[..end], size) <= w || units(&value[..end]).count() == 1);
                fallback::clear_cache();
                assert_eq!(fitting_prefix(value, size, w), end);
            }
        }
    }

    #[test]
    fn wrap_handles_hard_breaks_long_clusters_and_controls() {
        assert_eq!(
            wrap("שלום   \r\nمرحبا\n", 15, 500).collect::<Vec<_>>(),
            ["שלום", "مرحبا", ""]
        );
        for source in [
            "مرحباً بكم في النادي، كيف حالكم اليوم؟",
            "שלום 123 · abc",
            "a\u{2067}א\u{202e}123\u{2069}",
            "لا".repeat(1400).as_str(),
        ] {
            for w in [0, 13, 135, 220] {
                let mut joined = String::new();
                for line in wrap(source, 15, w) {
                    assert!(
                        width(line, 15) <= w || units(line).count() == 1,
                        "{line:?} at {w}"
                    );
                    joined.push_str(line);
                }
                assert_eq!(joined.replace(' ', ""), source.replace(' ', ""));
            }
        }
        let oversized = format!("א{}ב", "\u{05b0}".repeat(8192));
        assert_eq!(wrap(&oversized, 15, 0).count(), 2);
    }

    /// Arabic and Hebrew prose, `bytes` long, in one paragraph. The words
    /// come in a fixed order that does not repeat, as a real paste's do
    /// not, so no line can borrow the answer of an earlier one that
    /// happens to read the same.
    fn prose(bytes: usize) -> String {
        let words = [
            "مرحباً",
            "بكم",
            "في",
            "النادي،",
            "كيف",
            "حالكم",
            "اليوم؟",
            "שלום",
            "לכולם,",
            "מה",
            "שלומכם",
            "היום?",
            "نلتقي",
            "غداً",
            "في",
            "الحديقة",
            "19:30",
        ];
        let mut text = String::new();
        let mut seed = 0x2545_f491_u32;
        loop {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let word = words[(seed >> 16) as usize % words.len()];
            if text.len() + word.len() + 1 > bytes {
                break;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(word);
        }
        text
    }

    /// Wrapping as the chat does every frame, and breaking lines as the
    /// composer does: each rest of a paragraph fitted in turn.
    fn composer_lines(text: &str, width: u32) -> usize {
        let mut lines = 0;
        for paragraph in text.split('\n') {
            let mut start = 0;
            while start < paragraph.len() {
                start += fitting_prefix(&paragraph[start..], 15, width);
                lines += 1;
            }
        }
        lines
    }

    #[test]
    fn wrapping_long_text_again_shapes_nothing() {
        let text = format!("{}\n{}", prose(12 * 1024), prose(300));
        for width in [380, 700] {
            let chat = wrap(&text, 15, width).map(str::len).collect::<Vec<_>>();
            let composer = composer_lines(&text, width);
            let shaped = fallback::shaped();
            assert_eq!(
                wrap(&text, 15, width).map(str::len).collect::<Vec<_>>(),
                chat
            );
            assert_eq!(composer_lines(&text, width), composer);
            assert_eq!(fallback::shaped(), shaped);
        }
    }

    /// Where each line of each paragraph starts, as the composer breaks
    /// them.
    fn composer_starts(text: &str, width: u32) -> Vec<usize> {
        let mut starts = Vec::new();
        let mut offset = 0;
        for paragraph in text.split('\n') {
            let mut start = 0;
            while start < paragraph.len() {
                starts.push(offset + start);
                start += fitting_prefix(&paragraph[start..], 15, width);
            }
            offset += paragraph.len() + 1;
        }
        starts
    }

    /// Text that repeats itself starts many lines alike, so most answers
    /// come from lines measured elsewhere: each must still be the one a
    /// fresh measure gives, after edits too.
    #[test]
    fn answers_borrowed_from_alike_lines_hold() {
        let sentence = "مرحباً بكم في النادي، كيف حالكم اليوم؟ שלום לכולם, מה שלומכם היום? 19:30 ";
        let text = sentence.repeat(6 * 1024 / sentence.len());
        let middle = text.floor_char_boundary(text.len() / 2);
        let edits = [
            text.clone(),
            format!("{text}ש"),
            format!("{}ש{}", &text[..middle], &text[middle..]),
            format!("{} 12345 {}", &text[..middle], &text[middle..]),
            text.replacen("שלום", "שלוםשלוםשלום", 3),
            format!("ש{text}"),
            text[..text.floor_char_boundary(text.len() - 40)].to_string(),
        ];
        for width in [120, 380, 700] {
            forget_fits();
            fallback::clear_cache();
            let warm: Vec<_> = edits
                .iter()
                .map(|t| {
                    let chat = wrap(t, 15, width).map(str::len).collect::<Vec<_>>();
                    (composer_starts(t, width), chat)
                })
                .collect();
            for (i, t) in edits.iter().enumerate() {
                forget_fits();
                fallback::clear_cache();
                let chat = wrap(t, 15, width).map(str::len).collect::<Vec<_>>();
                assert_eq!(
                    (composer_starts(t, width), chat),
                    warm[i],
                    "text {i} at {width}"
                );
            }
        }
    }

    #[test]
    fn typing_shapes_no_line_before_the_change() {
        let text = prose(12 * 1024);
        let middle = text.floor_char_boundary(text.len() / 2);
        let edits = [
            format!("{text}ש"),
            format!("{} שלום {}", &text[..middle], &text[middle..]),
            format!("ש{text}"),
        ];
        for width in [380, 700] {
            forget_fits();
            fallback::clear_cache();
            let before = fallback::shaped();
            composer_starts(&text, width);
            let first = fallback::shaped() - before;
            for (i, edited) in edits.iter().enumerate() {
                let before = fallback::shaped();
                let starts = composer_starts(edited, width);
                let shaped = fallback::shaped() - before;
                // A change shapes the lines about it and those after it,
                // whose breaks move until they fall in step again, which
                // in prose may be never; the lines before it shape nothing.
                // At the end that leaves the last lines, in the middle at
                // most the later half, and at the start only the answers
                // are checked.
                let most = [first / 10, first * 6 / 10];
                if let Some(&most) = most.get(i) {
                    assert!(shaped < most, "edit {i} at {width}: {shaped} of {first}");
                }
                forget_fits();
                fallback::clear_cache();
                assert_eq!(
                    composer_starts(edited, width),
                    starts,
                    "edit {i} at {width}"
                );
                composer_starts(&text, width);
            }
        }
    }

    #[test]
    fn a_fit_follows_new_text_at_the_same_address() {
        // The same length in the same buffer: the same end address.
        let mut text = "ש".repeat(400);
        let hebrew = fitting_prefix(&text, 15, 300);
        text.replace_range(.., &"شش ".repeat(160));
        assert_eq!(text.len(), 800);
        let arabic = fitting_prefix(&text, 15, 300);
        forget_fits();
        fallback::clear_cache();
        assert_eq!(fitting_prefix(&text, 15, 300), arabic);
        text.replace_range(.., &"ש".repeat(400));
        assert_eq!(fitting_prefix(&text, 15, 300), hebrew);
    }

    #[test]
    #[ignore = "timing; run with --release --nocapture"]
    fn right_to_left_wrapping_cost() {
        use std::time::Instant;
        let message = (0..10).map(|_| prose(90)).collect::<Vec<_>>().join("\n");
        let cases = [
            ("message, 10 lines", message),
            ("paste, 10 KB", prose(10 * 1024)),
            ("paste, 32 KB", prose(32 * 1024)),
        ];
        let time = |f: &dyn Fn() -> usize| {
            let started = Instant::now();
            let lines = f();
            (lines, started.elapsed())
        };
        let again = |f: &dyn Fn() -> usize| (0..3).map(|_| time(f).1).min().unwrap();
        for (name, text) in &cases {
            for width in [380, 700] {
                fallback::clear_cache();
                let chat = || wrap(text, 15, width).count();
                let (lines, first) = time(&chat);
                let repeat = again(&chat);
                fallback::clear_cache();
                let composer = || composer_lines(text, width);
                let (_, composer_first) = time(&composer);
                let composer_repeat = again(&composer);
                // One more letter typed at the end, then one in the middle:
                // new text, as after a keystroke in the composer.
                let typed = format!("{text}ש");
                let (_, keystroke) = time(&|| composer_lines(&typed, width));
                let middle = text.floor_char_boundary(text.len() / 2);
                let typed = format!("{}ש{}", &text[..middle], &text[middle..]);
                let (_, inside) = time(&|| composer_lines(&typed, width));
                println!(
                    "{name} at {width} px, {lines} lines: chat wrap first {first:.2?}, again \
                     {repeat:.2?}; composer first {composer_first:.2?}, again {composer_repeat:.2?}, \
                     after a keystroke at the end {keystroke:.2?}, in the middle {inside:.2?}"
                );
            }
        }
    }

    #[test]
    fn clipped_and_tiled_rgba_matches_recording() {
        for value in [
            "السلام عليكم".to_string(),
            "עברית 123 mixed".into(),
            "ش".repeat(400),
        ] {
            let mut cpu = Surface::new(2800, 32);
            let mut recorded = Surface::recorder(2800, 32);
            let mut replay = Surface::new(2800, 32);
            for s in [&mut cpu, &mut recorded] {
                draw(s, -3, 1, &value, 18, Color::rgb(235, 236, 237));
            }
            assert!(cpu.pixels().iter().any(|&v| v != 0));
            for cmd in recorded.commands() {
                let src = cmd.picture.unwrap();
                let start = 4 * (src.x as usize + 2048 * src.y as usize);
                let bytes = (src.width * src.height * 4) as usize;
                assert!(replay.bitmap(
                    cmd.rect,
                    src.width,
                    src.height,
                    &recorded.sprites()[start..start + bytes],
                    false
                ));
            }
            assert!(cpu.pixels() == replay.pixels());
        }
    }
}
