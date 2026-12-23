//! The row about a new version at the foot of either rail, over your own
//! activity's: what a press does, and why, on two lines. The quiet cross
//! beside it puts the row away until the app starts again.
use super::*;
use crate::shell::fade;
use stellarr_ui::{
    icons::draw as icon,
    text::{Face, LineBox},
};

/// The row: its line, 6 px, its button, 6 px.
const ROW: u32 = 59;
const BUTTON: u32 = 46;

impl ChatScene {
    /// The two lines of the row, while there is something to say.
    pub(super) fn update_row_words(&self) -> Option<(String, String)> {
        let u = &self.updates;
        let status = u.status.as_ref()?;
        let away = words::offer(&status.step).map(|offer| offer.version) == u.away;
        if status.taken_back.is_none() && u.away.is_some() && away {
            return None;
        }
        words::row(status, u.asked)
    }
    /// The rails keep room for the row while there is one.
    pub(super) fn follow_update_row(&mut self) {
        let row = self.update_row_words().is_some();
        if row != self.updates.row {
            self.updates.row = row;
            self.relayout();
            self.clamp_rail_scroll();
        }
    }
    /// The row's height now, nothing while its rail is out of sight.
    pub(crate) fn rail_update_height(&self) -> u32 {
        if self.footer_shown_at(self.geometry.w, self.social.open) {
            self.rail_update_tall()
        } else {
            0
        }
    }
    pub(crate) fn rail_update_tall(&self) -> u32 {
        if self.updates.row { ROW } else { 0 }
    }
    /// The row's button and the cross beside it, first in the rail's foot.
    fn rail_update_parts(&self) -> Option<(Rect, Rect)> {
        let (x, span) = self.rail_activity_span();
        if self.rail_update_height() == 0 || span < 80 {
            return None;
        }
        let top = self.footer_top();
        let end = x + span as i32;
        let close = Rect::new(end - 12 - 28, top + 16, 28, 28);
        let main = Rect::new(x + 6, top + 7, (close.x - 4 - x - 6) as u32, BUTTON);
        Some((main, close))
    }
    pub(crate) fn rail_update_controls(&self, list: &mut Vec<(Control, Rect)>) {
        if let Some((main, close)) = self.rail_update_parts() {
            list.push((Control::RailUpdate, main));
            list.push((Control::RailUpdateClose, close));
        }
    }
    /// For a screen reader: what the row says, and the cross's name.
    pub(crate) fn rail_update_names(&self) -> Option<(String, &'static str)> {
        let (title, detail) = self.update_row_words()?;
        Some((format!("{title}, {detail}"), later()))
    }
    /// The row pressed: what its first line says. One that says no deed leads
    /// to the settings, which tell more.
    pub(crate) fn rail_update_press(&mut self) {
        let Some(status) = &self.updates.status else {
            return;
        };
        let back = status.taken_back.is_some();
        match words::does(status) {
            Some(Does::Go | Does::Restart) if !back => self.update_pressed(),
            _ => {
                self.open_version_settings();
                if back {
                    self.update_back_seen()
                }
            }
        }
    }
    /// The cross pressed: the row goes, and the settings still have it all.
    pub(crate) fn rail_update_close(&mut self) {
        let Some(status) = &self.updates.status else {
            return;
        };
        if status.taken_back.is_some() {
            return self.update_back_seen();
        }
        self.updates.away = words::offer(&status.step).map(|offer| offer.version);
        self.updates.asked = None;
        self.follow_update_row();
    }
    /// The person was told once that a version was taken back.
    fn update_back_seen(&mut self) {
        if let Some(status) = &mut self.updates.status {
            status.taken_back = None;
        }
        self.follow_update_row();
        self.ask_updates(UpdatePress::Told);
    }
    pub(crate) fn paint_rail_update(&self, s: &mut Surface) {
        let Some(((title, detail), (main, close))) =
            self.update_row_words().zip(self.rail_update_parts())
        else {
            return;
        };
        let (x, span) = self.rail_activity_span();
        let line = Rect::new(x, self.footer_top(), span, 1);
        s.border_start(line, self.appearance.tones.line_subtle);
        let row = Control::RailUpdate;
        self.rail_wash(s, main, 10, OVER, self.rail_hover(row));
        let mark = match self.update_does() {
            Some(Does::Restart) => "refresh",
            _ => "download",
        };
        let ink = self.rail_tone(self.appearance.tones.mark);
        let mid = main.y + main.height as i32 / 2;
        icon(s, mark, main.x + 8, mid - 9, 18, ink);
        let (x, end) = (main.x + 36, main.x + main.width as i32 - 6);
        let name = Face::new(13, 600).and_a_half();
        let y = LineBox::centred(13, main.y + 5, 18);
        view::label_face(s, x, y, end, &title, name, INK);
        let y = LineBox::centred(12, main.y + 24, 17);
        view::label(s, x, y, end, &detail, 12, DIM);
        let cross = Control::RailUpdateClose;
        let hot = self.rail_hover(cross);
        self.rail_wash(s, close, 6, OVER, hot);
        let color = fade(self.rail_lit(DIM, INK, hot), 255);
        icon(s, "x", close.x + 7, close.y + 7, 14, color);
        self.rail_focus(s, row, main);
        self.rail_focus(s, cross, close);
    }
}

/// The cross's name.
fn later() -> &'static str {
    tr!("Nie teraz", "Not now", "Nicht jetzt")
}
