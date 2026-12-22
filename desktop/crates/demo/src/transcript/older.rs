//! `.tr-older`: the button over the first message while the server has
//! older history, inside the transcript as on the web rather than in the
//! room's header.
use super::*;
use stellarr_ui::text::LineBox;

/// The button, 12 px on 1.6 with 6 px inside, and the 12 px under it.
pub(crate) const OLDER_BAND: u32 = 43;
/// What they are over that, in 1/64 px.
pub(crate) const OLDER_REST: i32 = 12;
const BUTTON: u32 = 31;

/// What the button says, while a page is on its way too.
pub(crate) fn older_words(busy: bool) -> &'static str {
    if busy {
        web!("message.loadingOlder")
    } else {
        web!("message.loadOlder")
    }
}
/// The button at `top`, in the middle of the strip `v`.
pub(crate) fn older_button(v: Rect, top: i32, busy: bool) -> Rect {
    let w = (width(older_words(busy), 12) + 20).min(v.width);
    Rect::new(v.x + (v.width - w) as i32 / 2, top, w, BUTTON)
}

impl ChatScene {
    pub(crate) fn older_name(&self) -> &'static str {
        older_words(self.older_pending())
    }
    /// The button, centred over the first row that carries the band.
    pub(crate) fn older_rect(&self) -> Option<Rect> {
        if !self.room().messages.first().is_some_and(|r| r.band) {
            return None;
        }
        let v = self.channel_front().strip();
        // Under the space that would end a block before it.
        let top = self.channel_front().row_top(0) + self.appearance.style.block as i32;
        Some(older_button(v, top, self.older_pending()))
    }
    /// Puts the band on the first row while older history exists and takes
    /// it off any other, keeping what is on screen where it was.
    pub(crate) fn fit_older_band(&mut self) {
        let older = !self.no_text() && self.live.as_ref().is_some_and(|l| l.older);
        let style = self.appearance.style;
        let room = &mut self.rooms[self.active];
        for j in 0..room.messages.len() {
            let want = older && j == 0;
            if room.messages[j].band != want {
                room.set_lead(j, style, |row| row.band = want);
            }
        }
    }
    pub(crate) fn paint_older(&self, s: &mut Surface) {
        let on = |f: Option<Control>| f == Some(Control::Older);
        if let Some(r) = self.older_rect() {
            let held = (on(self.focus.hovered), on(self.focus.focused));
            self.paint_older_button(s, r, self.older_pending(), held);
        }
    }
    /// `.tr-older` at `r`: muted, washed under the pointer, faded while a
    /// page is on its way. `held` says whether the pointer and the keyboard
    /// are on it.
    pub(crate) fn paint_older_button(
        &self,
        s: &mut Surface,
        r: Rect,
        busy: bool,
        (hot, focused): (bool, bool),
    ) {
        let hot = hot && !busy;
        if hot {
            s.rounded(r, 6, OVER);
        }
        if focused {
            self.rail_focus_ring(s, r, 6, 2, false);
        }
        let label = older_words(busy);
        let x = r.x + (r.width as i32 - width(label, 12) as i32) / 2;
        let ink = match (busy, hot) {
            (true, _) => DIM,
            (false, true) => INK,
            _ => BODY,
        };
        draw(s, x, LineBox::centred(12, r.y, r.height), label, 12, ink);
    }
}
