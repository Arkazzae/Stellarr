//! The server column as the web draws it: the conversations tile with its
//! unread count, server tiles standing on their edge, and the launcher whose
//! tiles rise from the foot of the column. Names show as tooltips on hover.
use super::*;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{draw_heavy, heavy_width};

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
const RISE_MS: u64 = 180;
const STAGGER_MS: u64 = 40;
const ITEMS: u8 = 3;

fn mix(a: Color, b: Color, p: u32) -> Color {
    let f = |x: u8, y: u8| ((x as u32 * (100 - p) + y as u32 * p + 50) / 100) as u8;
    Color::rgb(f(a.r, b.r), f(a.g, b.g), f(a.b, b.b))
}
fn fade(c: Color, a: u8) -> Color {
    Color::rgba(c.r, c.g, c.b, (u32::from(c.a) * u32::from(a) / 255) as u8)
}
// Palette slots, as in the role constants of the crate root.
const PANEL_SLOT: usize = 1;
const LINE_SLOT: usize = 3;
const INK_SLOT: usize = 4;
const BODY_SLOT: usize = 5;
const BRAND_SLOT: usize = 7;
const OVER_SLOT: usize = 10;
const CANVAS_SLOT: usize = 13;
fn launcher_control(c: Option<Control>) -> bool {
    matches!(c, Some(Directory | Launch(_)))
}

impl ChatScene {
    fn tone(&self, slot: usize) -> Color {
        self.appearance.colors[slot]
    }
    /// `--accent-edge`: the accent 40% toward black in oklab, about half its
    /// sRGB value.
    pub(in crate::shell) fn accent_edge(&self) -> Color {
        mix(self.tone(BRAND_SLOT), Color::rgb(0, 0, 0), 52)
    }
    /// `--accent-soft` over the column: the accent at 14% on the canvas.
    fn accent_soft(&self) -> Color {
        mix(self.tone(CANVAS_SLOT), self.tone(BRAND_SLOT), 14)
    }
    /// `--rail-edge`: the raised surface mixed 30% toward a strong line.
    pub(in crate::shell) fn rail_edge(&self) -> Color {
        let strong = mix(self.tone(LINE_SLOT), self.tone(INK_SLOT), 10);
        mix(self.tone(PANEL_SLOT), strong, 30)
    }
    pub(crate) fn launcher_open(&self) -> bool {
        self.live.is_some()
            && !self.shell.launcher.shut
            && (launcher_control(self.focus.hovered) || launcher_control(self.focus.focused))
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
    pub(in crate::shell) fn launcher_controls(
        &self,
        tile: Rect,
        mut visit: impl FnMut(Control, Rect),
    ) {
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
        self.focus.focused = Some(Directory);
        match k {
            0 => self.open_server_create(),
            1 => self.open_server_discovery(),
            _ => self.open_personal_activities(),
        }
    }
    /// Escape closes an open launcher and returns focus to its tile.
    pub(in crate::shell) fn launcher_event(&mut self, e: &Event) -> bool {
        if !matches!(e, Event::Key(Key::Escape)) || !self.launcher_open() {
            return false;
        }
        self.shell.launcher.shut = true;
        self.shell.launcher.pinned = false;
        if launcher_control(self.focus.focused) {
            self.focus.focused = Some(Directory);
        }
        true
    }
    /// Follows the pointer and focus in and out of the launcher; true while
    /// its tiles are still rising.
    pub(in crate::shell) fn launcher_tick(&mut self, now: u64) -> bool {
        let hover = launcher_control(self.focus.hovered);
        let focus = launcher_control(self.focus.focused);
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
        let hover = self.focus.hovered == Some(c);
        let pressed = hover && self.focus.pressed == Some(c);
        self.column_tile(s, r, on, hover || open, pressed);
    }
    /// One column tile in a given state, for both sides of the app: the
    /// accent edge and pill when `on`, the overlay when `hot`, and a press
    /// that sinks the face onto its edge.
    pub(crate) fn column_tile(&self, s: &mut Surface, r: Rect, on: bool, hot: bool, pressed: bool) {
        let r = if pressed {
            Rect::new(r.x, r.y + 3, r.width, r.height)
        } else {
            r
        };
        let radius = if hot { 14 } else { 16 };
        if !pressed {
            let edge = if on {
                self.accent_edge()
            } else {
                self.rail_edge()
            };
            s.rounded(Rect::new(r.x, r.y + 3, 46, 46), radius, edge);
        }
        let fill = if on {
            self.accent_soft()
        } else if hot {
            OVER
        } else {
            PANEL
        };
        s.rounded(r, radius, fill);
        if on {
            s.rounded(Rect::new(-3, r.y + 8, 7, 30), 3, BRAND);
        }
    }
    /// `.srv-badge`: a 20 px content box with 5 px padding and a 2 px canvas
    /// ring, two pixels past the tile's lower right corner.
    pub(crate) fn column_badge(s: &mut Surface, r: Rect, value: &str) {
        let w = heavy_width(value, 11).max(20) + 10;
        let x = r.x + 46 - w as i32;
        let y = r.y + 26;
        s.rounded(Rect::new(x - 2, y - 2, w + 4, 24), 12, CANVAS);
        s.rounded(Rect::new(x, y, w, 20), 10, BRAND);
        draw_heavy(
            s,
            x + (w - heavy_width(value, 11)) as i32 / 2,
            y + 3,
            value,
            11,
            ON_BRAND,
        );
    }
    pub(crate) fn paint_server(&self, s: &mut Surface, c: Control, r: Rect, i: usize) {
        s.with_clip(self.server_clip(), |s| {
            let on = i == self.shell.server;
            let hover = self.focus.hovered == Some(c);
            let pressed = hover && self.focus.pressed == Some(c);
            self.tile(s, c, r, on, false);
            self.server_face(s, r, i, on || hover, pressed);
        })
    }
    /// A server's icon, or its initials when it has none.
    pub(crate) fn server_face(&self, s: &mut Surface, r: Rect, i: usize, lit: bool, pressed: bool) {
        let r = if pressed {
            Rect::new(r.x, r.y + 3, 46, 46)
        } else {
            r
        };
        if let Some(path) = self.shell.server_icons.get(&i)
            && self.draw_server_icon(s, path, r)
        {
            return;
        }
        let mark = self.shell.servers[i]
            .split_whitespace()
            .filter_map(|s| s.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        draw_heavy(
            s,
            r.x + (46 - heavy_width(&mark, 14) as i32) / 2,
            r.y + 14,
            &mark,
            14,
            if lit { INK } else { BODY },
        );
    }
    /// The conversations tile, the launcher tile and the launcher's items.
    pub(crate) fn paint_column_tile(&self, s: &mut Surface, c: Control, r: Rect) {
        let hover = self.focus.hovered == Some(c);
        let shift = if hover && self.focus.pressed == Some(c) {
            3
        } else {
            0
        };
        match c {
            Social => {
                self.tile(s, c, r, false, false);
                let ink = if hover { INK } else { BODY };
                icon(s, "thread", r.x + 13, r.y + 13 + shift, 20, ink);
                let count = self.direct_unread();
                if count > 0 {
                    Self::column_badge(s, r, &count.to_string());
                } else if self.social.unread {
                    s.rounded(Rect::new(r.x + 34, r.y + 34, 14, 14), 7, CANVAS);
                    s.rounded(Rect::new(r.x + 36, r.y + 36, 10, 10), 5, BRAND);
                }
            }
            Directory => {
                let open = self.launcher_open();
                self.tile(s, c, r, false, open);
                let ink = if hover || open { INK } else { BODY };
                icon(s, "launcher", r.x + 13, r.y + 13 + shift, 20, ink);
            }
            Launch(k) => {
                let (name, ..) = Self::launch_item(k);
                let delay = STAGGER_MS * u64::from(ITEMS - 1 - k);
                let p = self
                    .shell
                    .launcher
                    .opened
                    .filter(|_| !self.images.reduce)
                    .map_or(255, |t| {
                        let since = self.shell.launcher.now.saturating_sub(t + delay);
                        (since.min(RISE_MS) * 255 / RISE_MS) as u32
                    });
                let a = p as u8;
                let lift = (10 * (255 - p) / 255) as i32;
                let t = Rect::new(r.x + 1, r.y + lift, 44, 44);
                let ink = if hover { INK_SLOT } else { BODY_SLOT };
                s.rounded(
                    Rect::new(t.x, t.y + 10, 44, 44),
                    16,
                    Color::rgba(0, 0, 0, (97 * p / 255) as u8),
                );
                s.rounded(
                    Rect::new(t.x, t.y + 3, 44, 44),
                    14,
                    fade(self.rail_edge(), a),
                );
                let fill = self.tone(if hover { OVER_SLOT } else { PANEL_SLOT });
                s.rounded(t, 14, fade(fill, a));
                let line = mix(
                    self.tone(LINE_SLOT),
                    self.tone(INK_SLOT),
                    if hover { 10 } else { 0 },
                );
                s.border(t, 14, 1, fade(line, a));
                icon(s, name, t.x + 12, t.y + 12, 19, fade(self.tone(ink), a));
                if self.focus.focused == Some(c) {
                    s.border(Rect::new(t.x - 4, t.y - 4, 52, 52), 17, 2, BRAND);
                }
            }
            _ => {}
        }
    }
    /// The hovered column tile's name, to its right like the web's title.
    pub(crate) fn paint_column_tip(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        let Some(c) = self.focus.hovered else { return };
        let Some(&(_, r)) = list.iter().find(|(row, _)| *row == c) else {
            return;
        };
        let (name, hint) = match c {
            Server(i) => (self.shell.servers[i].as_str(), None),
            Social => (web!("shell.friendsAndMessages"), None),
            Directory => (web!("shell.addServerMore"), None),
            Launch(k) => {
                let (_, name, hint) = Self::launch_item(k);
                (name, hint)
            }
            _ => return,
        };
        let w = width(name, 13).max(hint.map_or(0, |h| width(h, 12))) + 20;
        let h = if hint.is_some() { 46 } else { 30 };
        let top = r.y + 23 - h / 2;
        let x = self.geometry.servers.width as i32 + 6;
        let room = (self.geometry.w as i32 - x - 6).max(0) as u32;
        let card = Rect::new(x, top, w.min(320).min(room), h as u32);
        s.rounded(
            Rect::new(card.x, card.y + 4, card.width, card.height),
            8,
            Color::rgba(0, 0, 0, 90),
        );
        s.rounded(card, 8, CANVAS);
        s.border(card, 8, 1, LINE);
        view::label(s, x + 10, top + 6, x + card.width as i32 - 8, name, 13, INK);
        if let Some(hint) = hint {
            view::label(
                s,
                x + 10,
                top + 24,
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
