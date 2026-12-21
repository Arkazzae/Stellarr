//! `.tr-older`: the button over the first message while the server has
//! older history, inside the transcript as on the web rather than in the
//! room's header.
use super::*;
use stellarr_ui::text::centred;

/// The button, 12 px on 1.6 with 6 px inside, and the 12 px under it.
pub(crate) const OLDER_BAND: u32 = 43;
const BUTTON: u32 = 31;

impl ChatScene {
    pub(crate) fn older_name(&self) -> &'static str {
        self.older_label()
    }
    fn older_label(&self) -> &'static str {
        if self.older_pending() {
            web!("message.loadingOlder")
        } else {
            web!("message.loadOlder")
        }
    }
    /// The button, centred over the first row that carries the band.
    pub(crate) fn older_rect(&self) -> Option<Rect> {
        if !self.room().messages.first().is_some_and(|r| r.band) {
            return None;
        }
        let v = self.geometry.viewport;
        let w = (width(self.older_label(), 12) + 20).min(v.width);
        Some(Rect::new(
            v.x + (v.width - w) as i32 / 2,
            self.row_y(0),
            w,
            BUTTON,
        ))
    }
    /// Puts the band on the first row while older history exists and takes
    /// it off any other, keeping what is on screen where it was.
    pub(crate) fn fit_older_band(&mut self) {
        let older = !self.no_text() && self.live.as_ref().is_some_and(|l| l.older);
        let (col, style) = (self.geometry.column(), self.appearance.style);
        let room = &mut self.rooms[self.active];
        for j in 0..room.messages.len() {
            let want = older && j == 0;
            if room.messages[j].band == want {
                continue;
            }
            let before = room.timeline.height(j);
            room.messages[j].band = want;
            let after = room.messages[j].height(col, style);
            let above = room.timeline.row_y(j) < 0;
            room.timeline.set_height(j, after);
            if above {
                room.timeline
                    .scroll_by(i64::from(after) - i64::from(before));
            }
        }
    }
    /// `.tr-older`: muted, washed under the pointer, faded while a page is
    /// on its way.
    pub(crate) fn paint_older(&self, s: &mut Surface) {
        let Some(r) = self.older_rect() else { return };
        let busy = self.older_pending();
        let hot = !busy && self.focus.hovered == Some(Control::Older);
        if hot {
            s.rounded(r, 6, OVER);
        }
        if self.focus.focused == Some(Control::Older) {
            self.rail_focus_ring(s, r, 6, 0, false);
        }
        let label = self.older_label();
        let x = r.x + (r.width as i32 - width(label, 12) as i32) / 2;
        let ink = match (busy, hot) {
            (true, _) => DIM,
            (false, true) => INK,
            _ => BODY,
        };
        draw(s, x, r.y + centred(12, r.height), label, 12, ink);
    }
}
