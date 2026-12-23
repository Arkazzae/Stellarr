//! Motion and focus for the rail and the room header, after the web's
//! transitions: highlights fade in and out over 90 ms, column tiles sink in
//! 100 ms, and keyboard focus draws the web's outlines. Everything settles
//! at once with reduced motion, and an idle rail asks for no frames.
use super::*;
use std::hash::Hash;
use stellarr_ui::animation::Handoff;
use stellarr_ui::motion::Timing;

/// `--dur-fast`, for backgrounds and colours.
pub(crate) const FAST_MS: u64 = 90;
/// A tile pressing onto its edge.
const PRESS_MS: u64 = 100;

pub(in crate::shell) struct Motion {
    /// The control under the pointer: buttons, tiles and seats.
    hover: Handoff<Control>,
    /// The rail row it belongs to, so a row stays lit while the pointer is
    /// on its cog or thread toggle, as the web's `.channel:hover`.
    row: Handoff<Control>,
    /// A column tile held down.
    press: Handoff<Control>,
    /// The messages rail's item under the pointer, and one held down.
    side: Handoff<SideKey>,
    side_press: Handoff<SideKey>,
    /// The web's `:focus-visible`: keys show focus, the pointer hides it.
    keyboard: bool,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            hover: Handoff::new(FAST_MS),
            row: Handoff::new(FAST_MS),
            press: Handoff::new(PRESS_MS),
            side: Handoff::new(FAST_MS),
            side_press: Handoff::new(PRESS_MS),
            keyboard: false,
        }
    }
}

/// `a` moved toward `b` by `level` out of 255, channel by channel.
pub(crate) fn mix(a: Color, b: Color, level: u8) -> Color {
    let p = u32::from(level);
    let f = |x: u8, y: u8| ((u32::from(x) * (255 - p) + u32::from(y) * p + 127) / 255) as u8;
    Color::rgba(f(a.r, b.r), f(a.g, b.g), f(a.b, b.b), f(a.a, b.a))
}
/// `c` at `level` out of 255 of its own alpha.
pub(crate) fn fade(c: Color, level: u8) -> Color {
    Color::rgba(
        c.r,
        c.g,
        c.b,
        (u32::from(c.a) * u32::from(level) / 255) as u8,
    )
}
/// The messages rail's items, for their highlights: its column tiles, the
/// new conversation button, the find field, Friends and the conversation
/// rows by their place in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SideKey {
    Exit,
    Server(usize),
    NewChat,
    Find,
    Friends,
    Row(usize),
}
fn byte(level: f32) -> u8 {
    (level.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The row a hovered rail control lights.
fn rail_row_of(c: Control) -> Control {
    match c {
        ThreadList(i) | ChannelCog(i) => Channel(i),
        VoiceCog(i) | VoiceMark(i) => Voice(i),
        RailSettings(Some(i)) => Group(i),
        RailUpdateClose => RailUpdate,
        RailActivityClose => RailActivity,
        other => other,
    }
}

impl ChatScene {
    /// Follows the pointer and a held tile; true while a highlight is still
    /// moving.
    pub(in crate::shell) fn rail_motion_tick(&mut self, now: u64) -> bool {
        let hovered = self.shell_hover();
        let held = self.shell_held();
        let (side, side_held) = self.dm_rail_hot();
        let reduce = self.images.reduce;
        let m = &mut self.shell.motion;
        let mut awake = m.hover.follow(hovered.as_ref(), now);
        awake |= m.row.follow(hovered.map(rail_row_of).as_ref(), now);
        awake |= m.press.follow(held.as_ref(), now);
        awake |= m.side.follow(side.as_ref(), now);
        awake |= m.side_press.follow(side_held.as_ref(), now);
        if reduce {
            m.hover.finish();
            m.row.finish();
            m.press.finish();
            m.side.finish();
            m.side_press.finish();
            return false;
        }
        awake
    }
    /// Keys show focus outlines and the pointer hides them, as the web's
    /// `:focus-visible` does.
    pub(crate) fn note_input(&mut self, e: &Event) {
        match e {
            Event::Down | Event::Secondary => self.rail_keyboard(false),
            Event::Tab { .. } | Event::Key(_) => self.rail_keyboard(true),
            _ => {}
        }
    }
    pub(in crate::shell) fn rail_keyboard(&mut self, keys: bool) {
        self.shell.motion.keyboard = keys;
    }
    /// Whether the keyboard was used last: `:focus-visible` for whatever
    /// has the focus.
    pub(crate) fn keyboard_led(&self) -> bool {
        self.shell.motion.keyboard
    }
    /// The shell control under the pointer. The messages side keeps its
    /// own pointer and keyboard, and of the shell's controls has only its
    /// rail's footer.
    pub(crate) fn shell_hover(&self) -> Option<Control> {
        if self.social.open {
            self.dm_footer_hot().0
        } else {
            self.focus.hovered
        }
    }
    /// The server column's tile under the pointer, on either side.
    pub(in crate::shell) fn column_hot(&self) -> Option<Control> {
        if self.social.open {
            self.dm_column_hot()
        } else {
            self.focus.hovered
        }
    }
    /// The shell control held down with the pointer still on it, the same way.
    pub(crate) fn shell_held(&self) -> Option<Control> {
        let held = if self.social.open {
            self.dm_footer_held()
        } else {
            self.focus.pressed
        };
        held.filter(|&c| self.shell_hover() == Some(c))
    }
    /// The shell control the keyboard is on, the same way.
    pub(crate) fn shell_focus(&self) -> Option<Control> {
        if self.social.open {
            self.dm_footer_hot().1
        } else {
            self.focus.focused
        }
    }
    /// How far `c` is lit by the pointer, out of 255.
    pub(crate) fn rail_hover(&self, c: Control) -> u8 {
        byte(self.shell.motion.hover.level(&c))
    }
    /// How far a rail row is lit by the pointer on it or on its buttons.
    pub(crate) fn rail_row(&self, row: Control) -> u8 {
        byte(self.shell.motion.row.level(&row))
    }
    /// How far `id` of the rail has turned into the open one, out of 255.
    pub(crate) fn rail_on(
        &self,
        s: &mut Surface,
        name: &str,
        id: impl Hash,
        on: bool,
        tint: Timing,
    ) -> u8 {
        byte(s.ease(name, id, if on { 1. } else { 0. }, tint))
    }
    /// How far a column tile has sunk onto its edge.
    pub(crate) fn rail_press(&self, c: Control) -> u8 {
        byte(self.shell.motion.press.level(&c))
    }
    /// How far a messages rail item is lit by the pointer.
    pub(crate) fn side_hover(&self, k: SideKey) -> u8 {
        byte(self.shell.motion.side.level(&k))
    }
    /// How far a messages rail tile has sunk onto its edge.
    pub(crate) fn side_press(&self, k: SideKey) -> u8 {
        byte(self.shell.motion.side_press.level(&k))
    }
    /// A palette role as this scene paints it, so it can be mixed.
    pub(crate) fn rail_tone(&self, c: Color) -> Color {
        c.role_slot()
            .map_or(c, |i| self.appearance.colors[usize::from(i)])
    }
    /// `base` turning into `lit` as a highlight comes in, as painted.
    pub(crate) fn rail_lit(&self, base: Color, lit: Color, level: u8) -> Color {
        match level {
            0 => self.rail_tone(base),
            255 => self.rail_tone(lit),
            _ => mix(self.rail_tone(base), self.rail_tone(lit), level),
        }
    }
    /// A background at `level`, or none while it is fully out.
    pub(crate) fn rail_wash(&self, s: &mut Surface, r: Rect, radius: u32, c: Color, level: u8) {
        match level {
            0 => {}
            255 => s.rounded(r, radius, c),
            _ => s.rounded(r, radius, fade(self.rail_tone(c), level)),
        }
    }
    /// The web's `--elev-pop` at `level` out of 255 while its card fades in.
    pub(crate) fn rail_pop_shadow(&self, s: &mut Surface, r: Rect, radius: u32, level: u8) {
        s.shadow(
            r,
            radius,
            4,
            14,
            fade(self.appearance.tones.elev_pop, level),
        );
    }
    /// Whether the keyboard moved the focus last, as `:focus-visible` reads.
    pub(crate) fn focus_visible(&self) -> bool {
        self.shell.motion.keyboard
    }
    /// A focus outline while focus is visible: two pixels `offset` outside
    /// the shape, inside it when negative, following its radius. `accent`
    /// takes the accent itself instead of `--accent-quiet`. The messages
    /// side shows the focus it keeps, which only keys set.
    pub(crate) fn rail_focus_ring(
        &self,
        s: &mut Surface,
        r: Rect,
        radius: u32,
        offset: i32,
        accent: bool,
    ) {
        if self.shell.motion.keyboard || self.social.open {
            self.rail_ring(s, r, radius, offset, accent);
        }
    }
    /// The outline itself, for sides that keep their own focus.
    pub(crate) fn rail_ring(
        &self,
        s: &mut Surface,
        r: Rect,
        radius: u32,
        offset: i32,
        accent: bool,
    ) {
        let out = offset + 2;
        let ring = Rect::new(
            r.x - out,
            r.y - out,
            (r.width as i32 + 2 * out).max(0) as u32,
            (r.height as i32 + 2 * out).max(0) as u32,
        );
        let color = if accent {
            self.rail_tone(BRAND)
        } else {
            self.appearance.tones.accent_quiet
        };
        s.border(ring, (radius as i32 + out).max(0) as u32, 2, color);
    }
    /// The page's default outline round `r` while the keyboard is on `c`. A
    /// dialog has the keyboard to itself; the list of events leaves it on
    /// its row.
    pub(crate) fn rail_focus_in(&self, s: &mut Surface, c: Control, r: Rect, radius: u32) {
        let taken = self.tools.is_open() && !self.events_listed();
        if self.shell_focus() == Some(c) && !taken {
            self.rail_focus_ring(s, r, radius, 2, false);
        }
    }
    /// Each rail control's outline as the web draws it: the channel rows'
    /// inside the row, the toggles' and seats' just outside, the rest the
    /// page's default two pixels out.
    pub(crate) fn rail_focus(&self, s: &mut Surface, c: Control, r: Rect) {
        // What the pointer carries has no outline, what keys carry keeps it.
        let hidden = self.dragging_rail() && self.carried_by_keys() != Some(c);
        if self.shell_focus() != Some(c) || hidden {
            return;
        }
        let rail = self.geometry.rail;
        match c {
            Events | Channel(_) | Voice(_) => {
                let main = self.row_main(c, r);
                s.with_clip(rail, |s| self.rail_focus_ring(s, main, 6, -2, true));
            }
            ThreadList(_) | Occupant(..) => {
                s.with_clip(rail, |s| self.rail_focus_ring(s, r, 6, 1, true))
            }
            VoiceMark(_) => s.with_clip(rail, |s| self.rail_focus_ring(s, r, 7, 1, true)),
            Group(_) | VoiceGroup => {
                let caption = self.rail_sizes().caption_box(r);
                s.with_clip(rail, |s| self.rail_focus_ring(s, caption, 6, 2, false));
            }
            RailSettings(Some(_)) | ThreadRow(..) | ChannelCog(_) | VoiceCog(_) => {
                s.with_clip(rail, |s| self.rail_focus_ring(s, r, 6, 2, false))
            }
            Server(_) => s.with_clip(self.server_clip(), |s| {
                let shift = i32::from(self.rail_press(c)) * 3 / 255;
                let tile = Rect::new(r.x, r.y + shift, 46, 46);
                self.rail_focus_ring(s, tile, 16, 2, false)
            }),
            Social | Directory => {
                self.rail_focus_ring(s, Rect::new(r.x, r.y, 46, 46), 16, 2, false)
            }
            Invite | Manage | RailSettings(None) => {
                self.rail_focus_ring(s, r, r.width / 2, 2, false)
            }
            AccountMenu => self.rail_focus_ring(s, r, 10, 2, false),
            // A new version's row, your own activity's and their crosses,
            // inside their edge.
            RailUpdate | RailActivity => self.rail_focus_ring(s, r, 10, -2, true),
            RailUpdateClose | RailActivityClose => self.rail_focus_ring(s, r, 6, -2, true),
            Launch(_) | RailMenu(_) => {}
            _ => self.rail_focus_ring(s, r, 6, 2, false),
        }
    }
}

#[cfg(test)]
mod tests;
