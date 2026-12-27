//! How files reach the chips besides the picker: held over the window,
//! where the web's drop overlay names the channel, and pasted into a field
//! that takes files. With a thread open, its field takes them, as the web's
//! composer moves into the thread.
use super::*;
use stellarr_client::chat_ops::uploads::Source;
use stellarr_ui::motion::{Keyframes, Pose, STANDARD};

/// `--veil`, the same in both schemes.
const VEIL: Color = Color::rgba(10, 10, 10, 191);
/// `bob 1.4s var(--ease-standard) infinite`, on the tray.
const BOB: Keyframes<Pose> = Keyframes::new(
    1400,
    STANDARD,
    Pose::REST,
    &[
        (0., Pose::REST),
        (0.5, Pose::REST.moved(0., -6.)),
        (1., Pose::REST),
    ],
)
.forever();

/// The card's title.
const TITLE: Face = Face::new(16, 550);
/// `border:2px dashed` with `--radius-lg`.
const EDGE: u32 = 2;
const RADIUS: u32 = 14;

/// Where the dashes of a card `w` by `h` stand: the middle of each, and how
/// far it is turned. Chromium starts after the upper left corner, goes round
/// by the edge's middle with dashes of three widths, and shares what is left
/// among gaps of about two widths.
fn dashes(w: u32, h: u32) -> Vec<(f32, f32, f32)> {
    use std::f32::consts::FRAC_PI_2;
    let edge = EDGE as f32;
    let (dash, gap) = (3. * edge, 2. * edge);
    let (x0, y0) = (edge / 2., edge / 2.);
    let (x1, y1) = (w as f32 - x0, h as f32 - y0);
    let r = RADIUS as f32 - edge / 2.;
    let (across, down, arc) = (x1 - x0 - 2. * r, y1 - y0 - 2. * r, r * FRAC_PI_2);
    let whole = 2. * (across + down) + 4. * arc;
    let left = |n: f32| (whole - n * dash) / n;
    let few = (whole / (dash + gap)).floor();
    let n = if (left(few) - gap).abs() < (left(few + 1.) - gap).abs() {
        few
    } else {
        few + 1.
    };
    let step = whole / n;
    // Each side from its beginning, the way it goes, and the centre of the
    // corner after it.
    let sides = [
        (x0 + r, y0, across, 0., (x1 - r, y0 + r)),
        (x1, y0 + r, down, 90., (x1 - r, y1 - r)),
        (x1 - r, y1, across, 180., (x0 + r, y1 - r)),
        (x0, y1 - r, down, 270., (x0 + r, y0 + r)),
    ];
    let place = |i: usize| {
        let mut at = i as f32 * step + dash / 2.;
        for (x, y, long, turn, (cx, cy)) in sides {
            let (sin, cos) = f32::to_radians(turn).sin_cos();
            if at < long {
                return (x + cos * at, y + sin * at, turn);
            }
            at -= long;
            if at < arc {
                let turn = turn + (at / r).to_degrees();
                let (sin, cos) = turn.to_radians().sin_cos();
                return (cx + r * sin, cy - r * cos, turn);
            }
            at -= arc;
        }
        (x0 + r, y0, 0.)
    };
    (0..n as usize).map(place).collect()
}

/// Draws that edge inside `r`.
fn dashed(s: &mut Surface, r: Rect, ink: Color) {
    const DASH: u32 = 3 * EDGE;
    for (x, y, turn) in dashes(r.width, r.height) {
        let (x, y) = (r.x as f32 + x, r.y as f32 + y);
        let (long, wide) = if turn % 180. == 90. {
            (EDGE, DASH)
        } else {
            (DASH, EDGE)
        };
        let (left, top) = (x - long as f32 / 2., y - wide as f32 / 2.);
        let at = Rect::new(left.round() as i32, top.round() as i32, long, wide);
        if turn % 90. == 0. {
            s.fill(at, ink)
        } else {
            let off = (left - at.x as f32, top - at.y as f32);
            let pose = Pose::REST.moved(off.0, off.1).turned(turn);
            s.group(pose, at, |s| s.fill(at, ink))
        }
    }
}

impl ChatScene {
    /// Files are held over the window, or not any more. True when the
    /// overlay changes.
    pub fn drop_hover(&mut self, over: bool) -> bool {
        let over = over && self.chips_take_drop();
        let changed = self.chips.hover != over;
        self.chips.hover = over;
        changed
    }
    /// Whether a file dropped now joins the open field's chips: the field
    /// is there, and no dialog lies over it.
    pub(crate) fn chips_take_drop(&self) -> bool {
        !self.appearance.open
            && !self.tools.is_open()
            && !self.in_popout()
            && if self.social.open {
                self.takes_files()
            } else {
                self.chip_place().is_some()
            }
    }
    /// A picture pasted into a field joins its files as `image.png`, the
    /// name a browser gives a pasted picture: `rgba` holds `width` ×
    /// `height` pixels, made a PNG as it uploads, away from the window's
    /// thread.
    pub fn paste_picture(&mut self, width: u32, height: u32, rgba: Vec<u8>) -> bool {
        if !self.pastes_files() || !self.social.open && self.chip_place().is_none() {
            return false;
        }
        let picture = Source::Picture {
            width,
            height,
            rgba: rgba.into(),
        };
        if self.social.open {
            self.social.add_file(picture);
        } else {
            self.add_chip(picture)
        }
        true
    }
    /// Whether a paste now goes to a field that takes files: the channel's,
    /// the thread's or the conversation's, with the keyboard in it. Files
    /// pasted anywhere else, the stage's own window included, are left on the
    /// clipboard, and its text pastes.
    pub fn pastes_files(&self) -> bool {
        if self.appearance.open || self.in_popout() {
            return false;
        }
        if self.social.open {
            return self.dm_pastes();
        }
        if self.panel.reading() {
            return self.thread_field_keys()
                && self.chip_place().is_some()
                && !self.tools.is_open();
        }
        self.takes_chips()
            && self.focus.focused == Some(Control::Input)
            && !self.tools.is_open()
            && !self.gifs.open()
    }
    /// Web `DropOverlay`: a veil over the window and a card naming the
    /// channel the files will join, with the server's limits under it.
    pub(crate) fn paint_drop_overlay(&self, s: &mut Surface) {
        if !self.chips.hover || !self.chips_take_drop() {
            return;
        }
        let window = Rect::new(0, 0, self.geometry.w, self.geometry.h);
        // File drags may deliver just one hover while the file manager
        // owns focus. The first frame must already show a usable target.
        s.fill(window, VEIL);
        self.paint_drop_card(s);
    }
    fn paint_drop_card(&self, s: &mut Surface) {
        let g = &self.geometry;
        let title = if self.social.open {
            tr!(
                "Upuść pliki w rozmowie",
                "Drop files in this conversation",
                "Dateien in dieser Unterhaltung ablegen"
            )
            .to_owned()
        } else if self.panel.reading() {
            tr!(
                "Upuść pliki w wątku",
                "Drop files in this thread",
                "Dateien in diesem Thread ablegen"
            )
            .to_owned()
        } else {
            tr_fmt!(
                "Upuść, aby dodać do #{}",
                "Drop to add to #{}",
                "Hier ablegen, um die Dateien zu #{} hinzuzufügen",
                self.channel(self.active)
            )
        };
        let limits = web!("drop.limits");
        // `.drop-card`: 40 px above and below, 64 px at the sides, inside
        // its edge. The lines are 25.6 and 20.8 px.
        let sides = 2 * (64 + EDGE);
        let room = g.w.saturating_sub(48);
        let text = (TITLE.width(&title))
            .max(width(limits, 13))
            .min(room.saturating_sub(sides));
        let card = Rect::new(0, 0, text + sides, 178);
        let card = Rect::new(
            (g.w as i32 - card.width as i32) / 2,
            (g.h as i32 - card.height as i32) / 2,
            card.width,
            card.height,
        );
        s.rounded(card, RADIUS, ROOM);
        dashed(s, card, self.appearance.tones.accent_quiet);
        let mid = card.x + card.width as i32 / 2;
        let mut y = card.y + 42;
        let tray = Rect::new(mid - 18, y, 36, 36);
        let pose = s.play("drop tray", (), &BOB);
        s.group(pose, tray, |s| {
            icon(s, "dropTray", tray.x, tray.y, 36, LILAC)
        });
        y += 36 + 12;
        let left = card.x + (sides / 2) as i32;
        let right = card.x + (card.width - sides / 2) as i32;
        let middle = |w: u32| (mid - w as i32 / 2).max(left);
        let line = (
            middle(TITLE.width(&title)),
            LineBox::centred(16, y, 26),
            right,
        );
        crate::room_header::elide_face(s, line, &title, TITLE, INK);
        y += 26;
        let x = middle(width(limits, 13));
        let y = LineBox::centred(13, y, 21);
        crate::room_header::elide(s, x, y, right, limits, 13, DIM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dashes_go_round_the_card_evenly_and_meet() {
        for (w, h) in [(420, 178), (333, 178), (281, 90)] {
            let all = dashes(w, h);
            let off = |a: (f32, f32, f32), b: (f32, f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
            let next = all.iter().cycle().skip(1);
            for (a, b) in all.iter().zip(next) {
                // 10 px apart along the edge, a little less over a corner.
                assert!((9.0..10.6).contains(&off(*a, *b)), "{w}: {a:?} {b:?}");
            }
            // They stand on the edge's middle on all four sides.
            let near = |a: f32, b: f32| (a - b).abs() < 0.01;
            for x in [1., w as f32 - 1.] {
                assert!(all.iter().any(|d| near(d.0, x)), "{w}: {x}");
            }
            for y in [1., h as f32 - 1.] {
                assert!(all.iter().any(|d| near(d.1, y)), "{h}: {y}");
            }
        }
    }
}
