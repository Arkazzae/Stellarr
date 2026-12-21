//! Motion and focus for the rail and the room header, after the web's
//! transitions: highlights fade in and out over 90 ms, column tiles sink in
//! 100 ms, the channel menu rises in 110 ms, and keyboard focus draws the
//! web's outlines. Everything settles at once with reduced motion, and an
//! idle rail asks for no frames.
use super::*;
use stellarr_ui::animation::{Handoff, standard};

/// `--dur-fast`, for backgrounds and colours.
pub(crate) const FAST_MS: u64 = 90;
/// A tile pressing onto its edge.
const PRESS_MS: u64 = 100;
/// `ctxIn`, the channel menu's entrance.
const MENU_MS: u64 = 110;

pub(in crate::shell) struct Motion {
    now: u64,
    /// The control under the pointer: buttons, tiles and seats.
    hover: Handoff<Control>,
    /// The rail row it belongs to, so a row stays lit while the pointer is
    /// on its cog or thread toggle, as the web's `.channel:hover`.
    row: Handoff<Control>,
    /// A column tile held down.
    press: Handoff<Control>,
    /// The channel menu's highlighted item.
    item: Handoff<u8>,
    /// When the channel menu opened.
    menu: Option<u64>,
    /// The messages rail's item under the pointer, and one held down.
    side: Handoff<SideKey>,
    side_press: Handoff<SideKey>,
    /// The web's `:focus-visible`: keys show focus, the pointer hides it.
    keyboard: bool,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            now: 0,
            hover: Handoff::new(FAST_MS),
            row: Handoff::new(FAST_MS),
            press: Handoff::new(PRESS_MS),
            item: Handoff::new(FAST_MS),
            menu: None,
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
        VoiceCog(i) => Voice(i),
        RailSettings(Some(i)) => Group(i),
        RailActivityClose => RailActivity,
        other => other,
    }
}

impl ChatScene {
    /// Follows the pointer, a held tile and the channel menu; true while a
    /// highlight is still moving.
    pub(in crate::shell) fn rail_motion_tick(&mut self, now: u64) -> bool {
        let hovered = self.shell_hover();
        let held = self.focus.pressed.filter(|&c| hovered == Some(c));
        let item = self.channel_menu_lit();
        let open = self.shell.channel_menu.is_some();
        let (side, side_held) = self.dm_rail_hot();
        let reduce = self.images.reduce;
        let m = &mut self.shell.motion;
        m.now = m.now.max(now);
        let mut awake = m.hover.follow(hovered.as_ref(), now);
        awake |= m.row.follow(hovered.map(rail_row_of).as_ref(), now);
        awake |= m.press.follow(held.as_ref(), now);
        awake |= m.item.follow(item.as_ref(), now);
        awake |= m.side.follow(side.as_ref(), now);
        awake |= m.side_press.follow(side_held.as_ref(), now);
        match (open, m.menu) {
            (true, None) => m.menu = Some(now),
            (false, Some(_)) => m.menu = None,
            _ => {}
        }
        awake |= m.menu.is_some_and(|t| now < t + MENU_MS);
        if reduce {
            m.hover.finish();
            m.row.finish();
            m.press.finish();
            m.item.finish();
            m.side.finish();
            m.side_press.finish();
            m.menu = None;
            return false;
        }
        awake
    }
    /// Keys show focus outlines and the pointer hides them, as the web's
    /// `:focus-visible` does.
    pub(in crate::shell) fn rail_note_input(&mut self, e: &Event) {
        match e {
            Event::Down | Event::Secondary => self.shell.motion.keyboard = false,
            Event::Tab { .. } | Event::Key(_) => self.shell.motion.keyboard = true,
            _ => {}
        }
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
    pub(in crate::shell) fn menu_item_level(&self, k: u8) -> u8 {
        byte(self.shell.motion.item.level(&k))
    }
    /// The channel menu's entrance, from 0 to 1.
    pub(in crate::shell) fn menu_rise(&self) -> f32 {
        let m = &self.shell.motion;
        m.menu.map_or(1.0, |t| {
            standard(m.now.saturating_sub(t) as f32 / MENU_MS as f32)
        })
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
    /// `--accent-quiet`, the outline of most focused controls: the accent
    /// 18% (30% on light themes) toward black in oklab.
    fn rail_accent_quiet(&self) -> Color {
        let black = Color::rgb(0, 0, 0);
        mix(
            self.rail_tone(BRAND),
            black,
            if self.appearance.light() { 97 } else { 61 },
        )
    }
    /// The web's `--elev-pop`, 0 4px 14px at 0.45 or 0.14 on light themes,
    /// at `level` out of 255 while its card fades in.
    pub(crate) fn rail_pop_shadow(&self, s: &mut Surface, r: Rect, radius: u32, level: u8) {
        let a: u32 = if self.appearance.light() { 36 } else { 115 };
        let a = (a * u32::from(level) / 255) as u8;
        s.shadow(r, radius, 4, 14, Color::rgba(0, 0, 0, a));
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
            self.rail_accent_quiet()
        };
        s.border(ring, (radius as i32 + out).max(0) as u32, 2, color);
    }
    /// Each rail control's outline as the web draws it: the channel rows'
    /// inside the row, the toggles' and seats' just outside, the rest the
    /// page's default two pixels out.
    pub(crate) fn rail_focus(&self, s: &mut Surface, c: Control, r: Rect) {
        if self.shell_focus() != Some(c) || self.dragging_rail() {
            return;
        }
        let rail = self.geometry.rail;
        match c {
            Channel(_) | Voice(_) => {
                let mut main = Rect::new(r.x, r.y, r.width, r.height.min(32));
                if matches!(c, Channel(_)) && self.thread_controls() {
                    main.width = main.width.saturating_sub(30);
                }
                s.with_clip(rail, |s| self.rail_focus_ring(s, main, 6, -2, true));
            }
            ThreadList(_) => {
                let b = Rect::new(r.x + 5, r.y + 6, 20, 20);
                s.with_clip(rail, |s| self.rail_focus_ring(s, b, 6, 1, true));
            }
            Occupant(..) => s.with_clip(rail, |s| self.rail_focus_ring(s, r, 6, 1, true)),
            Group(_) | VoiceGroup => {
                let caption = Rect::new(r.x, r.y + 2, r.width, 22);
                s.with_clip(rail, |s| self.rail_focus_ring(s, caption, 6, 2, false));
            }
            RailSettings(Some(_)) | ThreadRow(..) | ChannelCog(_) | VoiceCog(_) | Level(_) => {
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
            Invite | Manage | RailSettings(None) => self.rail_focus_ring(s, r, 16, 2, false),
            AccountMenu => self.rail_focus_ring(s, r, 8, 2, false),
            // Your own activity's row and its cross, inside their edge.
            RailActivity => self.rail_focus_ring(s, r, 10, -2, true),
            RailActivityClose => self.rail_focus_ring(s, r, 6, -2, true),
            Launch(_) | RailMenu(_) => {}
            _ => self.rail_focus_ring(s, r, 6, 2, false),
        }
    }
}

#[cfg(test)]
mod tests;
