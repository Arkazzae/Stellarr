//! Where the activity you are inside meets the call's stage. The stage
//! decides where the activity sits (`StageView::activity` puts it there) and
//! hands it one rectangle; the activity paints itself into it and takes the
//! input over it. Until an activity view takes this place, the slot shows
//! the activity's mark and name.
use super::*;
use stellarr_ui::icons::draw as icon;

impl ChatScene {
    /// Paints the activity into `r`, its part of the stage.
    pub(crate) fn paint_stage_activity(&self, s: &mut Surface, r: Rect) {
        let Some(StageActivity { name, .. }) = &self.shell.stage.activity else {
            return;
        };
        s.rounded(r, 14, ROOM);
        s.border(r, 14, 1, LINE);
        let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
        icon(s, "apps", x - 16, y - 28, 32, LILAC);
        let text = super::stage::fit(name, 14, r.width.saturating_sub(32));
        let tx = x - width(&text, 14) as i32 / 2;
        label(s, tx, y + 12, r.x + r.width as i32, &text, 14, INK);
    }

    /// Input over the activity's part of the stage, or typed while nothing
    /// else on the stage has the keyboard. True when the activity took it.
    pub(crate) fn stage_activity_event(&mut self, _event: &Event, _r: Rect) -> bool {
        false
    }
}
