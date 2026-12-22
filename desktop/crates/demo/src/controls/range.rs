//! The browser's own range input as Chrome draws it in the accent, where the
//! web gives a slider no look of its own. The settings' one is in `slider`.
use super::*;

/// How much lighter a press makes the accent, and the pointer darker.
const SHADE: f32 = 0.11;
const TRACK: u32 = 8;
/// The thumb, which runs the whole width of the field; the track stops a
/// pixel inside either end.
pub(super) const THUMB: u32 = 16;

/// `c` with its lightness moved by `by`, its hue and saturation as they are
/// in HSL.
fn shaded(c: Color, by: f32) -> Color {
    let part = [c.r, c.g, c.b].map(|v| f32::from(v) / 255.);
    let most = part[0].max(part[1]).max(part[2]);
    let least = part[0].min(part[1]).min(part[2]);
    let from = (most + least) / 2.;
    let to = (from + by).clamp(0., 1.);
    let spread = |light: f32| (1. - (2. * light - 1.).abs()).max(0.001);
    let more = spread(to) / spread(from);
    let [r, g, b] = part.map(|v| ((to + (v - from) * more) * 255.).round() as u8);
    Color::rgb(r, g, b)
}

/// Where the thumb of a range in `r` stands, `share` of its way along.
fn thumb(r: Rect, share: f32) -> Rect {
    let way = r.width.saturating_sub(THUMB) as f32;
    let along = (way * share.clamp(0., 1.)).round() as i32;
    let top = r.y + r.height as i32 / 2 - THUMB as i32 / 2;
    Rect::new(r.x + along, top, THUMB, THUMB)
}

/// What one state paints a range with.
struct Look {
    done: Color,
    thumb: Color,
    rest: Color,
    line: Color,
}

impl Kit<'_> {
    /// A range input filling `r`, `share` of its way along. Its bar answers
    /// to the pointer anywhere on the field, its thumb only to `pointer` on
    /// it, and nothing of it fades.
    pub fn range(
        &self,
        s: &mut Surface,
        r: Rect,
        share: f32,
        pointer: Option<(i32, i32)>,
        at: State,
    ) {
        let thumb = thumb(r, share);
        let look = self.range_look(
            at,
            pointer.is_some_and(|(x, y)| at.hot && thumb.contains(x, y)),
        );
        let top = thumb.y + (THUMB - TRACK) as i32 / 2;
        let track = Rect::new(r.x + 1, top, r.width.saturating_sub(2), TRACK);
        s.rounded(track, TRACK / 2, look.rest);
        let along = (thumb.x + THUMB as i32 / 2 - track.x) as u32;
        let done = Rect::new(track.x, track.y, along, TRACK);
        s.with_clip(done, |s| s.rounded(track, TRACK / 2, look.done));
        s.border(track, TRACK / 2, 1, look.line);
        s.rounded(thumb, THUMB / 2, look.thumb);
        if at.focus && !at.off {
            self.ring(s, r, 0);
        }
    }
    /// The greys are the same in either scheme but where it cannot be used.
    fn range_look(&self, at: State, on_thumb: bool) -> Look {
        let grey = |v: u8, a: u8| Color::rgba(v, v, v, a);
        if at.off {
            let (ink, rest, line) = if self.light {
                (203, grey(239, 77), grey(118, 77))
            } else {
                (117, grey(54, 255), grey(98, 255))
            };
            return Look {
                done: grey(ink, 255),
                thumb: grey(ink, 255),
                rest,
                line,
            };
        }
        let accent = self.real(BRAND);
        let (done, thumb, rest, line) = match (at.down, at.hot) {
            (true, _) => (SHADE, SHADE, 245, 141),
            (_, true) => (-SHADE, if on_thumb { -SHADE } else { 0. }, 229, 79),
            _ => (0., 0., 239, 118),
        };
        Look {
            done: shaded(accent, done),
            thumb: shaded(accent, thumb),
            rest: grey(rest, 255),
            line: grey(line, 128),
        }
    }
}

impl ChatScene {
    /// After a move of the pointer: whether it came onto a slider of the
    /// dock or the stage, onto its thumb, or left either. The menus and the
    /// cards paint every move themselves.
    pub(crate) fn range_pointed(&mut self) -> bool {
        let on = |field: Option<(Rect, f32)>| {
            let ((r, share), (x, y)) = field.zip(self.pointer)?;
            r.contains(x, y).then(|| thumb(r, share).contains(x, y))
        };
        let now = on(self.board_range()).or_else(|| on(self.share_range()));
        std::mem::replace(&mut self.shell.ranged, now) != now
    }
}

#[test]
fn the_accent_shades_as_chrome_shades_it() {
    // Read off the web's pictures, dark and light.
    for (rest, hot, held) in [
        ([111, 101, 209], [71, 58, 196], [151, 144, 222]),
        ([75, 68, 144], [55, 50, 106], [99, 91, 177]),
    ] {
        for (by, want) in [(-SHADE, hot), (SHADE, held)] {
            let got = shaded(Color::rgb(rest[0], rest[1], rest[2]), by);
            let near = [got.r, got.g, got.b]
                .iter()
                .zip(want)
                .all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(near, "{got:?} for {want:?}");
        }
    }
}

#[test]
fn a_range_stands_as_chrome_lays_it_out() {
    // A field of 200 px at the shares its pictures were taken at.
    let r = Rect::new(10, 10, 200, 16);
    for (share, x) in [(0., 10), (0.35, 74), (0.5, 102), (1., 194)] {
        assert_eq!(thumb(r, share), Rect::new(x, 10, 16, 16), "{share}");
    }
    let kit = Kit::fresh(Place::Room, PANEL);
    let paint = |pointer, at| {
        let mut s = Surface::new(220, 36);
        kit.range(&mut s, r, 0.5, pointer, at);
        let pixels = s.pixels().to_vec();
        move |x: usize, y: usize| <[u8; 3]>::try_from(&pixels[(y * 220 + x) * 4..][..3]).unwrap()
    };
    let hot = State {
        hot: true,
        ..State::default()
    };
    let rest = paint(None, State::default());
    let accent = rest(110, 18);
    let brand = kit.real(BRAND);
    assert_eq!(accent, [brand.r, brand.g, brand.b]);
    assert_eq!((rest(60, 18), rest(180, 18)), (accent, [239; 3]));
    // On the track only the bar darkens; on the thumb both do.
    let track = paint(Some((180, 18)), hot);
    assert_eq!((track(110, 18), track(180, 18)), (accent, [229; 3]));
    assert_ne!(track(60, 18), accent);
    let on = paint(Some((110, 18)), hot);
    assert_eq!(on(110, 18), on(60, 18));
    assert_eq!(on(60, 18), track(60, 18));
    // What cannot be used is grey and still filled up to its thumb.
    let off = paint(None, State { off: true, ..hot });
    assert_eq!((off(60, 18), off(180, 18)), ([117; 3], [54; 3]));
}
