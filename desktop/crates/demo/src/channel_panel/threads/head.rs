//! The thread panel's head: its name, and the buttons that spread it over
//! the room and close it.
use super::*;
use stellarr_ui::motion::FAST;

impl ChatScene {
    /// Spread and close: 32 px and 44 for a finger, 2 px apart and 10 px
    /// from the panel's edge.
    pub(super) fn thread_head_buttons(&self, r: Rect) -> [(Hit, Rect); 2] {
        let side = if self.shell.coarse { 44 } else { 32 };
        let last = r.x + r.width as i32 - 10 - side;
        let at = |x| Rect::new(x, r.y + (TOP - side) / 2, side as u32, side as u32);
        [(Hit::Expand, at(last - 2 - side)), (Hit::Close, at(last))]
    }
    /// `.thread-panel-head`.
    pub(super) fn paint_thread_head(&self, s: &mut Surface, r: Rect, t: &Reader) {
        // A column has a line of its own beside the room, a drawer has none.
        let edge = u32::from(self.geometry.w >= 1280);
        let rule = self.appearance.tones.line_subtle;
        let under = Rect::new(r.x + edge as i32, r.y + TOP - 1, r.width - edge, 1);
        s.fill(under, rule);
        let buttons = self.thread_head_buttons(r);
        let y = LineBox::in_head(14, 2240, r.y, TOP as u32);
        let (x, end) = (r.x + edge as i32 + 16, buttons[0].1.x - 12);
        let name = web!("room.thread");
        view::label_face(s, x, y, end, name, Face::new(14, 600), INK);
        for (n, (_, b)) in buttons.into_iter().enumerate() {
            let over = self.panel.pointer.is_some_and(|(x, y)| b.contains(x, y));
            let lit = s.ease("thread.head", n, if over { 1f32 } else { 0. }, FAST);
            let lit = (lit * 255.).round() as u8;
            self.rail_wash(s, b, 6, OVER, lit);
            let glyph = match n {
                0 if t.expanded => "collapse",
                0 => "expand",
                _ => "x",
            };
            let inset = (b.width as i32 - 16) / 2;
            let ink = self.rail_lit(DIM, INK, lit);
            icon(s, glyph, b.x + inset, b.y + inset, 16, ink);
        }
    }
}
