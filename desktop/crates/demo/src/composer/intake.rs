//! How files reach the chips besides the picker: held over the window,
//! where the web's drop overlay names the channel, and pasted into a field
//! that takes files. With a thread open, its field takes them, as the web's
//! composer moves into the thread.
use super::*;
use stellarr_client::chat_ops::uploads::Source;
use stellarr_ui::motion::{Keyframes, Pose, STANDARD};

/// `--veil`, the same in both schemes.
const VEIL: Color = Color::rgba(10, 10, 10, 191);
/// `viewIn var(--dur-base) var(--ease-standard)`.
const VIEW_IN: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
);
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
    /// is there, and nothing but its own plus menu lies over it.
    pub(crate) fn chips_take_drop(&self) -> bool {
        self.chip_place().is_some_and(|place| {
            !self.tools.is_open()
                || self.tools.plus_menu() && self.tools.in_thread() == place.thread.is_some()
        })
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
            self.social.add_file(picture)
        } else {
            self.add_chip(picture)
        }
        true
    }
    /// Whether a paste now goes to a field that takes files: the channel's,
    /// the thread's or the conversation's, with the keyboard in it. Files
    /// pasted anywhere else are left on the clipboard, and its text pastes.
    pub fn pastes_files(&self) -> bool {
        if self.social.open {
            return !self.appearance.open && self.dm_pastes();
        }
        if self.panel.reading() {
            return self.thread_field_keys()
                && self.chip_place().is_some()
                && !self.tools.is_open();
        }
        self.takes_chips()
            && self.focus.focused == Some(Control::Input)
            && !self.tools.is_open()
            && !self.emoji.is_open()
            && !self.gifs.open()
    }
    /// Web `DropOverlay`: a veil over the window and a card naming the
    /// channel the files will join, with the server's limits under it.
    pub(crate) fn paint_drop_overlay(&self, s: &mut Surface) {
        if !self.chips.hover || !self.chips_take_drop() {
            return;
        }
        let window = Rect::new(0, 0, self.geometry.w, self.geometry.h);
        let pose = s.play("drop overlay", (), &VIEW_IN);
        s.group(pose, window, |s| {
            s.fill(window, VEIL);
            self.paint_drop_card(s);
        });
    }
    fn paint_drop_card(&self, s: &mut Surface) {
        let g = &self.geometry;
        let title = tr_fmt!(
            "Upuść, aby dodać do #{}",
            "Drop to add to #{}",
            "Hier ablegen, um die Dateien zu #{} hinzuzufügen",
            self.channel(self.active)
        );
        let limits = web!("drop.limits");
        // `.drop-card`: 40 px above and below, 64 px at the sides.
        let room = g.w.saturating_sub(48);
        let text = width(&title, 16)
            .max(width(limits, 13))
            .min(room.saturating_sub(128));
        let card = Rect::new(0, 0, text + 128, 40 + 36 + 12 + 22 + 18 + 40);
        let card = Rect::new(
            (g.w as i32 - card.width as i32) / 2,
            (g.h as i32 - card.height as i32) / 2,
            card.width,
            card.height,
        );
        s.rounded(card, 16, ROOM);
        s.border(card, 16, 2, self.appearance.tones.accent_quiet);
        let mid = card.x + card.width as i32 / 2;
        let mut y = card.y + 40;
        let tray = Rect::new(mid - 18, y, 36, 36);
        let pose = s.play("drop tray", (), &BOB);
        s.group(pose, tray, |s| {
            icon(s, "dropTray", tray.x, tray.y, 36, LILAC)
        });
        y += 36 + 12;
        let left = card.x + 64;
        let right = card.x + card.width as i32 - 64;
        let centred = |w: u32| (mid - w as i32 / 2).max(left);
        crate::room_header::elide(s, centred(width(&title, 16)), y, right, &title, 16, INK);
        y += 22;
        crate::room_header::elide(s, centred(width(limits, 13)), y + 1, right, limits, 13, DIM);
    }
}
