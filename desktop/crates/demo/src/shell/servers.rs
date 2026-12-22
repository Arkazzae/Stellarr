//! The server column as the web draws it: the conversations tile with its
//! unread count, server tiles standing on their edge, and the launcher whose
//! tiles rise from the foot of the column. Names show as tooltips on hover.
use super::motion::{fade, mix};
use super::*;
use crate::appearance::blend;
use stellarr_ui::animation::standard;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Curve, Keyframes};
use stellarr_ui::text::{Face, LineBox};

/// The launcher opens while the pointer or focus is on its tile or items. A
/// click pins it so that a second click closes it; the pointer leaving or
/// Escape closes it, as on the web.
#[derive(Default)]
pub(in crate::shell) struct Launcher {
    pinned: bool,
    shut: bool,
    hover: bool,
    focus: bool,
    opened: Option<u64>,
    now: u64,
}
/// A name shows once the pointer has rested this long, as the browser's own
/// tooltips do.
pub(super) const NAMED: Keyframes<f32> =
    Keyframes::new(1, Curve::Linear, 1., &[(0., 0.), (1., 1.)])
        .after(500)
        .both();
const RISE_MS: u64 = 180;
const STAGGER_MS: u64 = 40;
const ITEMS: u8 = 3;

fn launcher_control(c: Option<Control>) -> bool {
    matches!(c, Some(Directory | Launch(_)))
}

impl ChatScene {
    /// `--accent-soft` over the column. The tile's edge lies under it, so it
    /// is mixed here instead of painted see-through.
    fn accent_soft(&self) -> Color {
        let soft = self.appearance.tones.accent_soft;
        let full = Color::rgb(soft.r, soft.g, soft.b);
        mix(self.rail_tone(CANVAS), full, soft.a)
    }
    /// `--rail-edge`: the raised surface mixed 30% toward a strong line,
    /// which is see-through on the dark scheme and makes the edge a little
    /// so too.
    pub(in crate::shell) fn rail_edge(&self) -> Color {
        let line = self.appearance.tones.line_strong;
        let solid = 0.7 + 0.3 * f32::from(line.a) / 255.;
        let c = blend(self.rail_tone(PANEL), (70. / solid).round() as u8, line);
        Color::rgba(c.r, c.g, c.b, (solid * 255.).round() as u8)
    }
    pub(crate) fn launcher_open(&self) -> bool {
        self.live.is_some()
            && !self.shell.launcher.shut
            && (launcher_control(self.shell_hover()) || launcher_control(self.shell_focus()))
    }
    /// Unread private messages summed across conversations, the web's badge.
    pub(crate) fn direct_unread(&self) -> u64 {
        self.social
            .list
            .conversations
            .iter()
            .map(|c| c.unread)
            .sum()
    }
    /// Launcher items stack upwards from the tile, eight pixels apart. Each
    /// hit area also covers the gap below it so the card stays open while
    /// the pointer crosses from the tile.
    pub(crate) fn launcher_controls(&self, tile: Rect, mut visit: impl FnMut(Control, Rect)) {
        if !self.launcher_open() {
            return;
        }
        for k in 0..ITEMS {
            let y = tile.y - 52 * (i32::from(k) + 1);
            visit(Launch(k), Rect::new(tile.x, y, 46, 52));
        }
    }
    pub(crate) fn launch_item(k: u8) -> (&'static str, &'static str, Option<&'static str>) {
        match k {
            0 => (
                "plus",
                web!("shell.createServer"),
                Some(web!("shell.newSpace")),
            ),
            1 => (
                "search",
                web!("shell.findServers"),
                Some(web!("shell.browsePublic")),
            ),
            _ => ("game", web!("activities.solo"), None),
        }
    }
    pub(in crate::shell) fn toggle_launcher(&mut self) {
        let open = self.launcher_open();
        let l = &mut self.shell.launcher;
        if open && l.pinned {
            l.pinned = false;
            l.shut = true;
        } else {
            l.pinned = true;
            l.shut = false;
        }
    }
    pub(in crate::shell) fn launch_item_run(&mut self, k: u8) {
        self.shell.launcher.shut = true;
        self.shell.launcher.pinned = false;
        self.shell.drawer = false;
        self.focus_launcher();
        match k {
            0 => self.open_server_create(),
            1 => self.open_server_discovery(),
            _ => {
                self.dm_drawer(false);
                self.open_personal_activities()
            }
        }
    }
    /// The keyboard back on the launcher's tile. The messages side shows the
    /// focus it keeps, so there only the keyboard's own moves.
    fn focus_launcher(&mut self) {
        if !self.social.open {
            self.focus.focused = Some(Directory);
        } else if launcher_control(self.shell_focus()) {
            self.dm_footer_focus(Some(Directory));
        }
    }
    /// Escape closes an open launcher and returns focus to its tile.
    pub(crate) fn launcher_event(&mut self, e: &Event) -> bool {
        if !matches!(e, Event::Key(Key::Escape)) || !self.launcher_open() {
            return false;
        }
        self.shell.launcher.shut = true;
        self.shell.launcher.pinned = false;
        if launcher_control(self.shell_focus()) {
            self.focus_launcher();
        }
        true
    }
    /// Follows the pointer and focus in and out of the launcher; true while
    /// its tiles are still rising.
    pub(in crate::shell) fn launcher_tick(&mut self, now: u64) -> bool {
        let hover = launcher_control(self.shell_hover());
        let focus = launcher_control(self.shell_focus());
        let l = &mut self.shell.launcher;
        if hover && !l.hover || focus && !l.focus {
            l.shut = false;
        }
        if !hover && l.hover {
            l.shut = true;
            l.pinned = false;
        }
        if !hover && !focus {
            l.shut = false;
            l.pinned = false;
        }
        (l.hover, l.focus, l.now) = (hover, focus, now);
        let open = self.launcher_open();
        let l = &mut self.shell.launcher;
        match (open, l.opened) {
            (true, None) => l.opened = Some(now),
            (false, Some(_)) => l.opened = None,
            _ => {}
        }
        open && !self.images.reduce
            && l.opened
                .is_some_and(|t| now < t + RISE_MS + STAGGER_MS * u64::from(ITEMS - 1))
    }

    fn tile(&self, s: &mut Surface, c: Control, r: Rect, on: bool, open: bool) {
        let hot = if open { 255 } else { self.rail_hover(c) };
        self.column_tile(s, r, on, hot, self.rail_press(c));
    }
    /// One column tile in a given state, for both sides of the app: the
    /// accent edge and pill when `on`, the overlay coming in with `hot`, and
    /// a press that sinks the face onto its edge, each out of 255. Hovered,
    /// the corners tighten from 16 to 14 px.
    pub(crate) fn column_tile(&self, s: &mut Surface, r: Rect, on: bool, hot: u8, pressed: u8) {
        let sink = i32::from(pressed) * 3 / 255;
        let face = Rect::new(r.x, r.y + sink, r.width, r.height);
        let radius = 16 - (u32::from(hot) * 2 + 127) / 255;
        if sink < 3 {
            let edge = if on {
                self.appearance.tones.accent_edge
            } else {
                self.rail_edge()
            };
            s.rounded(Rect::new(r.x, r.y + 3, 46, 46), radius, edge);
        }
        let fill = if on {
            self.accent_soft()
        } else {
            self.rail_lit(PANEL, OVER, hot)
        };
        s.rounded(face, radius, fill);
        if on {
            s.rounded(Rect::new(-3, face.y + 8, 7, 30), 3, BRAND);
        }
    }
    /// `.srv-badge`: 20 px high with 5 px of padding and a 2 px canvas ring
    /// inside, two pixels past the tile's lower right corner.
    pub(crate) fn column_badge(s: &mut Surface, r: Rect, value: &str) {
        let face = Face::new(11, 600).tabular();
        let wide = face.width(value);
        let w = (wide + 14).max(20);
        let at = Rect::new(r.x + 48 - w as i32, r.y + 28, w, 20);
        s.rounded(at, 10, CANVAS);
        s.rounded(Rect::new(at.x + 2, at.y + 2, w - 4, 16), 8, BRAND);
        let left = at.x + (w - wide) as i32 / 2;
        let y = LineBox::centred(11, at.y + 2, 16);
        face.draw(s, left, y, value, ON_BRAND);
    }
    pub(crate) fn paint_server(&self, s: &mut Surface, c: Control, r: Rect, i: usize) {
        s.with_clip(self.server_clip(), |s| {
            let on = i == self.shell.server;
            self.tile(s, c, r, on, false);
            let lit = if on { 255 } else { self.rail_hover(c) };
            self.server_face(s, r, i, lit, self.rail_press(c));
        })
    }
    /// A server's icon, or its initials when it has none, brightening with
    /// `lit` and sinking with `pressed`, out of 255.
    pub(crate) fn server_face(&self, s: &mut Surface, r: Rect, i: usize, lit: u8, pressed: u8) {
        let r = Rect::new(r.x, r.y + i32::from(pressed) * 3 / 255, 46, 46);
        if let Some(path) = self.shell.server_icons.get(&i)
            && self.draw_server_icon(s, path, r)
        {
            return;
        }
        let name = &self.shell.servers[i];
        let mark = if name.trim().is_empty() {
            "ST".into()
        } else {
            crate::chat_ops::initials(name)
        };
        // `.srv-mark`: 14 px at 700, spaced 0.01 em.
        let face = Face::new(14, 700).tracking(10);
        let x = r.x + (46 - face.width(&mark) as i32) / 2;
        let y = LineBox::centred(14, r.y, 46);
        face.draw(s, x, y, &mark, self.rail_lit(BODY, INK, lit));
    }
    /// The conversations tile, the launcher tile and the launcher's items.
    pub(crate) fn paint_column_tile(&self, s: &mut Surface, c: Control, r: Rect) {
        let hover = self.rail_hover(c);
        let shift = i32::from(self.rail_press(c)) * 3 / 255;
        match c {
            Social => {
                self.tile(s, c, r, false, false);
                let ink = self.rail_lit(BODY, INK, hover);
                icon(s, "thread", r.x + 13, r.y + 13 + shift, 20, ink);
                let count = self.direct_unread();
                if count > 0 {
                    Self::column_badge(s, r, &count.to_string());
                }
            }
            Directory => {
                let open = self.launcher_open();
                self.tile(s, c, r, false, open);
                let ink = self.rail_lit(BODY, INK, if open { 255 } else { hover });
                icon(s, "launcher", r.x + 13, r.y + 13 + shift, 20, ink);
            }
            Launch(k) => {
                let (name, ..) = Self::launch_item(k);
                let delay = STAGGER_MS * u64::from(ITEMS - 1 - k);
                // `srvTileIn`: up 10 px from 92% of its size, fading in.
                let p = self
                    .shell
                    .launcher
                    .opened
                    .filter(|_| !self.images.reduce)
                    .map_or(1.0, |t| {
                        let since = self.shell.launcher.now.saturating_sub(t + delay);
                        standard(since as f32 / RISE_MS as f32)
                    });
                let a = (p * 255.0).round() as u8;
                let lift = (10.0 * (1.0 - p)).round() as i32;
                let side = (44.0 * (0.92 + 0.08 * p)).round() as u32;
                let inset = (44 - side as i32) / 2;
                let t = Rect::new(r.x + 1 + inset, r.y + lift + inset, side, side);
                s.shadow(
                    t,
                    14,
                    8,
                    22,
                    Color::rgba(0, 0, 0, (97 * u32::from(a) / 255) as u8),
                );
                s.rounded(
                    Rect::new(t.x, t.y + 3, side, side),
                    14,
                    fade(self.rail_edge(), a),
                );
                s.rounded(t, 14, fade(self.rail_lit(PANEL, OVER, hover), a));
                let line = mix(
                    self.rail_tone(LINE),
                    self.appearance.tones.line_strong,
                    hover,
                );
                s.border(t, 14, 1, fade(line, a));
                let ink = fade(self.rail_lit(BODY, INK, hover), a);
                icon(
                    s,
                    name,
                    t.x + side as i32 / 2 - 10,
                    t.y + side as i32 / 2 - 10,
                    19,
                    ink,
                );
                if self.shell_focus() == Some(c) {
                    self.rail_focus_ring(s, t, 14, 2, true);
                }
            }
            _ => {}
        }
    }
    /// The hovered column tile's name, to its right like the web's title.
    pub(crate) fn paint_column_tip(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        let (hovered, held) = self.column_hot();
        let Some(c) = hovered else { return };
        if let VoiceMark(i) = c {
            return self.paint_voice_mark_tip(s, i);
        }
        let Some(&(_, r)) = list.iter().find(|(row, _)| *row == c) else {
            return;
        };
        let (name, hint, id) = match c {
            Server(i) => (self.shell.servers[i].as_str(), None, i),
            Social => (web!("shell.friendsAndMessages"), None, usize::MAX),
            Directory if self.launcher_open() => return,
            Directory => (web!("shell.addServerMore"), None, usize::MAX - 1),
            Launch(k) => {
                let (_, name, hint) = Self::launch_item(k);
                (name, hint, usize::MAX - 2 - usize::from(k))
            }
            _ => return,
        };
        if held || s.play("column.tip", id, &NAMED) < 1. {
            return;
        }
        let w = width(name, 13).max(hint.map_or(0, |h| width(h, 12))) + 20;
        let h = if hint.is_some() { 46 } else { 30 };
        let top = r.y + 23 - h / 2;
        let x = self.geometry.servers.width as i32 + 6;
        let room = (self.geometry.w as i32 - x - 6).max(0) as u32;
        let card = Rect::new(x, top, w.min(320).min(room), h as u32);
        self.rail_pop_shadow(s, card, 8, 255);
        s.rounded(card, 8, CANVAS);
        s.border(card, 8, 1, LINE);
        view::label(s, x + 10, top + 7, x + card.width as i32 - 8, name, 13, INK);
        if let Some(hint) = hint {
            view::label(
                s,
                x + 10,
                top + 25,
                x + card.width as i32 - 8,
                hint,
                12,
                DIM,
            );
        }
    }
}

#[cfg(test)]
mod tests;
