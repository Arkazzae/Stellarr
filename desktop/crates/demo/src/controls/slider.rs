//! `.vad-range`: the settings' one slider, a round thumb on a track that is
//! the accent up to it.
use super::*;

/// The values a slider takes, in whatever unit its pane counts.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Range {
    pub min: i32,
    pub max: i32,
    pub step: i32,
}
const THUMB: i32 = 18;

impl Range {
    /// The nearest value on a step inside the range.
    fn snapped(&self, value: i32) -> i32 {
        let step = self.step.max(1);
        let steps = (value.clamp(self.min, self.max) - self.min + step / 2) / step;
        let top = (self.max - self.min) / step;
        self.min + steps.min(top) * step
    }
    /// Where a thumb's middle travels: half a thumb inside either end.
    fn travel(r: Rect, thumb: i32) -> i64 {
        i64::from(r.width as i32 - thumb).max(1)
    }
    /// The value under a pointer at `x` over a slider that fills `r`.
    pub fn at(&self, r: Rect, x: i32) -> i32 {
        self.under(r, THUMB, x)
    }
    /// The same over the browser's own, see [`Kit::range`].
    pub fn plain_at(&self, r: Rect, x: i32) -> i32 {
        self.under(r, range::THUMB as i32, x)
    }
    fn under(&self, r: Rect, thumb: i32, x: i32) -> i32 {
        let way = Self::travel(r, thumb);
        let along = i64::from(x - r.x - thumb / 2).clamp(0, way);
        let span = i64::from(self.max - self.min);
        self.snapped(self.min + ((along * span + way / 2) / way) as i32)
    }
    /// What a key makes of `value`, as in Chrome: an arrow moves it a step, a
    /// page a tenth of the range. None for a key that is not the slider's.
    pub fn key(&self, value: i32, key: Key) -> Option<i32> {
        let page = ((self.max - self.min) / 10).max(self.step);
        Some(self.snapped(match key {
            Key::Left | Key::Down => value - self.step,
            Key::Right | Key::Up => value + self.step,
            Key::PageDown => value - page,
            Key::PageUp => value + page,
            Key::Home => self.min,
            Key::End => self.max,
            _ => return None,
        }))
    }
}

impl Kit<'_> {
    /// A slider along the middle of `r`, which is what takes the pointer:
    /// 20 px high, or 44 on a phone.
    pub fn slider(&self, s: &mut Surface, r: Rect, range: Range, value: i32, at: State) {
        let keep = if at.off { 50 } else { 100 };
        let fade = |c: Color| wash(self.ground, self.real(c), keep);
        let span = i64::from(range.max - range.min).max(1);
        let along = i64::from(value.clamp(range.min, range.max) - range.min);
        let middle = r.y + r.height as i32 / 2;
        let track = Rect::new(r.x, middle - 3, r.width, 6);
        s.rounded(track, 3, fade(wash(self.ground, self.real(INK), 9)));
        let filled = (i64::from(r.width) * along / span) as u32;
        let part = Rect::new(r.x, track.y, filled, 6);
        s.with_clip(part, |s| s.rounded(track, 3, fade(BRAND)));
        let x = r.x + (Range::travel(r, THUMB) * along / span) as i32;
        let thumb = Rect::new(x, middle - THUMB / 2, THUMB as u32, THUMB as u32);
        let round = THUMB as u32 / 2;
        if at.focus && !at.off {
            s.rounded(grown(thumb, 3), round + 3, self.tones.accent_quiet);
        } else {
            // Over the track as well as the ground, so it stays see-through.
            let halo = if at.hot && !at.off { 64 } else { 0 };
            let halo = glass(self.real(BRAND), halo);
            let halo = s.ease("slider halo", (r.x, r.y), halo, FAST);
            s.rounded(grown(thumb, 5), round + 5, halo);
            let shade = if at.off { 90 } else { 179 };
            s.shadow(thumb, round, 1, 3, glass(self.real(CANVAS), shade));
        }
        s.rounded(thumb, round, fade(INK));
    }
}
