//! The server column as the web draws it: the conversations tile with its
//! unread count, server tiles standing on their edge, and the launcher whose
//! tiles rise from the foot of the column. Names show as tooltips on hover.
use super::motion::mix;
use super::*;
use crate::appearance::blend;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::{Face, LineBox};

/// The launcher opens while the pointer or focus is on its tile or items. A
/// click pins it so that a second click closes it; Escape closes it, and so
/// does the pointer a moment after it left, as on the web.
#[derive(Default)]
pub(in crate::shell) struct Launcher {
    pinned: bool,
    shut: bool,
    hover: bool,
    focus: bool,
    /// When the pointer left it open.
    left: Option<u64>,
}
/// `CLOSE_DELAY_MS`: long enough to slip off a tile and come back.
const CLOSE_MS: u64 = 140;
impl Launcher {
    fn close(&mut self) {
        (self.pinned, self.shut, self.left) = (false, true, None);
    }
}
/// `srvTileIn`, the highest tile first.
const TILE_IN: Keyframes<Pose> = Keyframes::new(
    180,
    STANDARD,
    Pose::REST,
    &[
        (0., Pose::faded(0.).moved(0., 10.).scaled(0.92)),
        (1., Pose::REST),
    ],
)
.both()
.calm(Calm::None);
const STAGGER_MS: i32 = 40;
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
        // One the pointer was on stays until a tick has seen it leave.
        let l = &self.shell.launcher;
        let kept = l.hover || l.left.is_some();
        let on = || [self.shell_hover(), self.shell_focus()].map(launcher_control);
        self.live.is_some() && !l.shut && (kept || on().contains(&true))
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
            l.close();
        } else {
            (l.pinned, l.shut, l.left) = (true, false, None);
        }
    }
    pub(in crate::shell) fn launch_item_run(&mut self, k: u8) {
        self.shell.launcher.close();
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
    /// Escape closes an open launcher and returns focus to its tile. A press
    /// beside one the pointer has left closes it too, and still lands.
    pub(crate) fn launcher_event(&mut self, e: &Event) -> bool {
        if matches!(e, Event::Down | Event::Secondary)
            && self.shell.launcher.left.is_some()
            && !launcher_control(self.shell_hover())
        {
            self.shell.launcher.close();
        }
        if !matches!(e, Event::Key(Key::Escape)) || !self.launcher_open() {
            return false;
        }
        self.shell.launcher.close();
        if launcher_control(self.shell_focus()) {
            self.focus_launcher();
        }
        true
    }
    /// Follows the pointer and focus in and out of the launcher; true while
    /// it waits for the pointer to come back.
    pub(in crate::shell) fn launcher_tick(&mut self, now: u64) -> bool {
        let hover = launcher_control(self.shell_hover());
        let focus = launcher_control(self.shell_focus());
        let l = &mut self.shell.launcher;
        if hover && !l.hover || focus && !l.focus {
            (l.shut, l.left) = (false, None);
        }
        if !hover && l.hover && !l.shut {
            l.left = Some(now);
        }
        if !focus && l.focus {
            l.left = None;
        }
        if l.left.is_some_and(|at| now >= at + CLOSE_MS) {
            l.close();
        }
        if !hover && !focus && l.left.is_none() {
            (l.shut, l.pinned) = (false, false);
        }
        (l.hover, l.focus) = (hover, focus);
        l.left.is_some()
    }

    fn tile(&self, s: &mut Surface, c: Control, r: Rect, on: bool, open: bool) -> u8 {
        let hot = if open { 255 } else { self.rail_hover(c) };
        self.column_tile(s, r, on, hot, self.rail_press(c))
    }
    /// One column tile in a given state, for both sides of the app: the
    /// accent edge and pill when `on`, the overlay coming in with `hot`, and
    /// a press that sinks the face onto its edge, each out of 255. Hovered,
    /// the corners tighten from 16 to 14 px. Returns how far its accent has
    /// come. Both sides ask by where the tile stands, so it turns from one
    /// into the other as they change places.
    pub(crate) fn column_tile(
        &self,
        s: &mut Surface,
        r: Rect,
        on: bool,
        hot: u8,
        pressed: u8,
    ) -> u8 {
        let lit = self.rail_on(s, "rail.tile", (r.x, r.y), on, FAST);
        let sink = i32::from(pressed) * 3 / 255;
        let face = Rect::new(r.x, r.y + sink, r.width, r.height);
        let radius = 16 - (u32::from(hot) * 2 + 127) / 255;
        if sink < 3 {
            let accent = self.rail_tone(self.appearance.tones.accent_edge);
            let edge = mix(self.rail_edge(), accent, lit);
            s.rounded(Rect::new(r.x, r.y + 3, 46, 46), radius, edge);
        }
        let fill = mix(self.rail_lit(PANEL, OVER, hot), self.accent_soft(), lit);
        s.rounded(face, radius, fill);
        if on {
            s.rounded(Rect::new(-3, face.y + 8, 7, 30), 3, BRAND);
        }
        lit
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
            let lit = self.tile(s, c, r, on, false).max(self.rail_hover(c));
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
                let delay = STAGGER_MS * i32::from(ITEMS - 1 - k);
                let pose = s.play("launcher.tile", k, &TILE_IN.after(delay));
                let t = Rect::new(r.x + 1, r.y, 44, 44);
                s.group(pose, t, |s| self.paint_launch_tile(s, c, k, t));
            }
            _ => {}
        }
    }
    fn paint_launch_tile(&self, s: &mut Surface, c: Control, k: u8, t: Rect) {
        let hover = self.rail_hover(c);
        s.shadow(t, 14, 8, 22, Color::rgba(0, 0, 0, 97));
        s.rounded(Rect::new(t.x, t.y + 3, 44, 44), 14, self.rail_edge());
        s.rounded(t, 14, self.rail_lit(PANEL, OVER, hover));
        let strong = self.appearance.tones.line_strong;
        s.border(t, 14, 1, mix(self.rail_tone(LINE), strong, hover));
        let ink = self.rail_lit(BODY, INK, hover);
        // 12.5 px in, which the browser rounds up.
        icon(s, Self::launch_item(k).0, t.x + 13, t.y + 13, 19, ink);
        if self.shell_focus() == Some(c) {
            self.rail_focus_ring(s, t, 14, 2, true);
        }
    }
}

#[cfg(test)]
mod tests;
