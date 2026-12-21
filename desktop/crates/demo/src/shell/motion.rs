//! Motion for the rail and the room header, after the web's transitions:
//! highlights fade in and out over 90 ms, column tiles sink in 100 ms and
//! the channel menu rises in 110 ms. Everything settles at once with
//! reduced motion, and an idle rail asks for no frames.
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
        other => other,
    }
}

impl ChatScene {
    /// Follows the pointer, a held tile and the channel menu; true while a
    /// highlight is still moving.
    pub(in crate::shell) fn rail_motion_tick(&mut self, now: u64) -> bool {
        let hovered = self.focus.hovered;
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
    /// The web's `--elev-pop`, 0 4px 14px at 0.45 or 0.14 on light themes,
    /// at `level` out of 255 while its card fades in.
    pub(crate) fn rail_pop_shadow(&self, s: &mut Surface, r: Rect, radius: u32, level: u8) {
        let a: u32 = if self.appearance.light() { 36 } else { 115 };
        let a = (a * u32::from(level) / 255) as u8;
        s.shadow(r, radius, 4, 14, Color::rgba(0, 0, 0, a));
    }
}

#[cfg(test)]
mod tests;
