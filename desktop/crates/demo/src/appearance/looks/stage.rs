//! `.ap-stage`, after the web's `ThemeStage.tsx`: the app in miniature, in
//! the colours, the text size and the density in use, over the wallpaper
//! where one is shown. On a phone only the room is left of it.
use super::*;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox};

const RADIUS: u32 = 14;
const RAIL: i32 = 60;
const SIDE: i32 = 176;

/// What the miniature wears: a theme's lines, and whether it shows the
/// account's wallpaper.
pub(super) struct Dress<'a> {
    pub tones: &'a Tones,
    pub wall: bool,
    /// What its place leaves out of where it begins, in 64ths of a pixel.
    pub rest: i32,
}

/// Where a line of text stands in the middle of `height` pixels from `y`,
/// which begin `rest` 64ths later.
fn line(size: u32, y: i32, height: u32, rest: i32) -> LineBox {
    let line = 160 * size;
    let over = (100 * height as i32 - line as i32) / 2;
    LineBox::below(size, line, y, over + rest * 100 / 64)
}

impl ChatScene {
    /// `dress` has to be the surface's palette too.
    pub(super) fn paint_miniature(&self, s: &mut Surface, r: Rect, dress: &Dress) {
        let phone = self.geometry.w < 768;
        let edge = r.x + 1 + if phone { 0 } else { RAIL + SIDE };
        let end = r.x + r.width as i32;
        let (rail, side) = (r.x + 1, r.x + 1 + RAIL);
        // The parts lie inside the border and keep the corners of the whole.
        let less = |n: u32| n.saturating_sub(2);
        let within = Rect::new(r.x + 1, r.y + 1, less(r.width), less(r.height));
        let inside = Rect::new(
            edge,
            within.y,
            (end - 1 - edge).max(0) as u32,
            within.height,
        );
        let picture = dress.wall && self.wallpaper_sample(s, within);
        if !picture {
            s.rounded(r, RADIUS, ROOM);
        }
        if !phone {
            if !picture {
                let left = Rect::new(r.x, r.y, (side - r.x) as u32, r.height);
                s.with_clip(left, |s| s.rounded(within, RADIUS - 1, CANVAS));
            }
            let part = Rect::new(side, within.y, SIDE as u32, within.height);
            if picture {
                self.surface(s, part, PANEL)
            } else {
                s.fill(part, PANEL)
            }
            let line = Rect::new(edge - 1, within.y, 1, within.height);
            s.border_end(line, dress.tones.line_subtle);
        }
        if picture {
            self.surface(s, inside, ROOM);
            // What the pane stands on.
            s.outside_corners(within, RADIUS - 1, PANEL);
        }
        s.border(r, RADIUS, 1, dress.tones.line_subtle);
        if !phone {
            self.paint_stage_rail(s, rail, r.y + 1);
            self.paint_stage_side(s, side, r.y + 1, dress.rest);
        }
        s.with_clip(inside, |s| self.paint_stage_room(s, inside, dress));
    }
    fn paint_stage_rail(&self, s: &mut Surface, x: i32, y: i32) {
        let face = Face::new(12, 600);
        for (i, name) in ["ST", "DS", "GM"].into_iter().enumerate() {
            let r = Rect::new(x + 12, y + 12 + 44 * i as i32, 36, 36);
            let (fill, ink) = if i == 0 {
                (BRAND, ON_BRAND)
            } else {
                (OVER, BODY)
            };
            s.rounded(r, 12, fill);
            let at = r.x + (36 - face.width(name) as i32) / 2;
            face.draw(s, at, LineBox::centred(12, r.y, 36), name, ink);
            if i == 0 {
                // Round on the right alone.
                let mark = Rect::new(x, r.y + 9, 4, 18);
                s.with_clip(mark, |s| s.rounded(Rect::new(x - 4, mark.y, 8, 18), 3, INK));
            }
        }
    }
    fn paint_stage_side(&self, s: &mut Surface, x: i32, y: i32, rest: i32) {
        let end = x + SIDE - 17;
        let top = line(15, y + 15, 24, rest);
        Face::new(15, 600).draw(s, x + 16, top, "Stellarr", INK);
        for (i, name) in [
            web!("theme.stage.general"),
            web!("theme.stage.design"),
            web!("theme.stage.random"),
            web!("theme.stage.lobby"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::new(x + 8, y + 51 + 32 * i as i32, SIDE as u32 - 17, 30);
            let (weight, ink) = match i {
                0 => (400, INK),
                1 => (550, INK),
                _ => (400, DIM),
            };
            if i == 0 {
                s.rounded(r, 8, OVER);
            }
            let line = line(14, r.y, r.height, rest);
            let left = r.x + 8;
            let mark = if i == 3 {
                icon(s, "sound", left, r.y + 8, 14, ink);
                14
            } else {
                let hash = Face::regular(14);
                hash.draw(s, left, line, "#", DIM);
                hash.width("#") as i32
            };
            let face = Face::new(14, weight);
            view::label_face(s, left + mark + 6, line, end, name, face, ink);
        }
    }
    fn paint_stage_room(&self, s: &mut Surface, r: Rect, dress: &Dress) {
        let Dress { tones, rest, .. } = *dress;
        let end = r.x + r.width as i32;
        let foot = r.y + r.height as i32;
        let head = line(15, r.y, 43, rest);
        let hash = Face::regular(15);
        hash.draw(s, r.x + 16, head, "#", DIM);
        let x = r.x + 22 + hash.width("#") as i32;
        let name = Face::new(15, 600);
        view::label_face(s, x, head, end - 16, web!("theme.stage.general"), name, INK);
        s.border_end(Rect::new(r.x, r.y + 43, r.width, 1), tones.line_subtle);

        let field = Rect::new(r.x + 14, foot - 54, r.width.saturating_sub(28), 40);
        s.rounded(field, 10, FIELD);
        s.border(field, 10, 1, tones.line_subtle);
        let line = line(14, field.y, 40, rest);
        let hint = web!("theme.stage.composer");
        let face = Face::regular(14);
        view::label_face(s, field.x + 15, line, end - 29, hint, face, DIM);

        // Kept to the foot, as a room is: what does not fit leaves above.
        let feed = Rect::new(r.x, r.y + 44, r.width, (field.y - r.y - 44).max(0) as u32);
        s.with_clip(feed, |s| {
            let words = [
                web!("theme.previewMessageOne"),
                web!("theme.previewMessageTwo"),
            ];
            let mut y = field.y - 8;
            let third = web!("theme.previewMessageThree");
            let soft = tones.accent_soft;
            let (nils, ada) = (
                ("podglad-nils", "Nils", "19:06"),
                ("podglad-ada", "Ada", "19:04"),
            );
            y = self.paint_stage_block(s, feed, y, nils, &[third], soft);
            self.paint_stage_block(s, feed, y, ada, &words, soft);
        });
    }
    /// One person's messages, ending at `foot`. Gives where they begin.
    fn paint_stage_block(
        &self,
        s: &mut Surface,
        feed: Rect,
        foot: i32,
        (id, name, time): (&str, &str, &str),
        words: &[&'static str],
        soft: Color,
    ) -> i32 {
        const HEAD: i32 = 24;
        /// The rows are the transcript's, whose faces are 40 px.
        const COLUMN: i32 = 40;
        const FACE: i32 = 32;
        let style = self.appearance.style;
        let gap = style.gap as i32;
        let pad = if self.geometry.w < 768 { 16 } else { 20 };
        let x = feed.x + pad + COLUMN + 12;
        let room = (feed.x + feed.width as i32 - pad - x).max(1) as u32;
        let face = style.face();
        // Nils answers Ada by name.
        let named = (id == "podglad-nils").then(|| style.weighing(600));
        let mention = named.map_or(0, |bold| bold.width("@Ada") + 6);
        let mut lines = vec![];
        for text in words {
            let lead = if mention > 0 {
                mention + face.width(" ")
            } else {
                0
            };
            let first = face
                .wrap_strictly(text, room.saturating_sub(lead).max(1))
                .next();
            let first = first.unwrap_or_default();
            lines.push((gap, lead as i32, first));
            let rest = text[first.len()..].trim_start();
            if !rest.is_empty() {
                lines.extend(face.wrap_strictly(rest, room).map(|line| (0, 0, line)));
            }
        }
        let gaps: i32 = lines.iter().map(|l| l.0).sum();
        let text = HEAD + gaps + style.lines(lines.len() as u32) as i32;
        let block = style.block as i32;
        let top = foot - block - text.max(FACE + 2);
        view::avatar(self, s, feed.x + pad, top + 2, FACE as u32, id, None);
        let line = LineBox::centred_in(15, 2400, top, 24);
        let bold = Face::new(15, 600);
        bold.draw(s, x, line, name, INK);
        let at = x + bold.width(name) as i32 + 8;
        let small = Face::regular(12).tabular();
        small.draw(s, at, line, time, DIM);
        let mut from = top + HEAD;
        for (n, (gap, lead, line)) in (0..).zip(lines) {
            from += gap;
            let y = from + style.lines(n) as i32;
            if let Some(bold) = named.filter(|_| lead > 0) {
                let high = style.size * 126 / 100 + 2;
                let at = y + (style.lines(1) as i32 - high as i32) / 2;
                let pill = Rect::new(x, at, mention, high);
                s.rounded(pill, 4, soft);
                bold.draw(s, x + 3, y + style.text(), "@Ada", LILAC);
            }
            face.draw(s, x + lead, y + style.text(), line, INK);
        }
        top - block
    }
}
