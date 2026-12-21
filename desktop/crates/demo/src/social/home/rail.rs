//! The messages side's rail, drawn as the web's DmRail: the server column
//! with the conversations tile lit, a header that names the side and starts a
//! conversation, the find field, Friends as a channel row, and one row per
//! conversation with its face, last message, time, and unread count or call.
//! Over its own footer row stands the server rail's footer, as the web's
//! `RailVoiceDock`: your own activity's row and the call's dock.
use super::*;
use crate::shell::SideKey;
use stellarr_ui::text::{draw_heavy, draw_weighted, heavy_width};

/// The rail's left edge and width, the same as the server side's.
const X: i32 = 68;
const W: i32 = 248;
const FIND_Y: i32 = 60;
const FRIENDS_Y: i32 = 100;
const CAPTION_Y: i32 = 148;
/// Conversation rows: 44 px apart by the web's 2 px gap.
pub(super) const ROWS_Y: i32 = 176;
pub(super) const ROW_STEP: i32 = 46;

/// The web's unread pill: 18 px tall, 11 px heavy figures, 99+ at most.
/// `line` is the line-height it inherits, in percent.
fn pill(s: &mut Surface, end: i32, y: i32, n: u64, line: u32) -> i32 {
    let t = if n > 99 { "99+".into() } else { n.to_string() };
    let w = heavy_width(&t, 11).max(8) + 10;
    let x = end - w as i32;
    s.rounded(Rect::new(x, y, w, 18), 9, BRAND);
    draw_heavy(
        s,
        x + (w - heavy_width(&t, 11)) as i32 / 2,
        y + centred_in(11, 11 * line, 18),
        &t,
        11,
        ON_BRAND,
    );
    x
}

impl ChatScene {
    /// Whether the rail is on screen: beside the room, or as the drawer.
    pub(crate) fn dm_rail_shown(&self) -> bool {
        self.side_width() > 0 || self.rail_only()
    }
    /// The rail's left edge and width, for the footer it shares.
    pub(crate) fn dm_rail_span(&self) -> (i32, u32) {
        (X, W as u32)
    }
    /// Where the shared footer ends: on this rail's own footer row.
    pub(crate) fn dm_footer_bottom(&self) -> i32 {
        self.geometry.h.saturating_sub(self.voice_inset()) as i32 - 54
    }
    /// Whether something covers the rail and the call in its footer: a
    /// step's card, a composer tool, the scheduled list or an open picture.
    pub(crate) fn dm_rail_covered(&self) -> bool {
        let p = &self.social;
        p.security.is_some()
            || p.extra.open()
            || self.conversation_list_open()
            || self.gallery_open()
    }
    /// The footer's control under the pointer and the one the keyboard is
    /// on, which this side keeps as its own buttons.
    pub(crate) fn dm_footer_hot(&self) -> (Option<Control>, Option<Control>) {
        let p = &self.social;
        let footer = |b: Option<&Button>| match b {
            Some(Button::Footer(c)) => Some(*c),
            _ => None,
        };
        (footer(p.hover.as_ref()), footer(p.home.focus.as_ref()))
    }
    /// The dock's open panel: its rows, then its background, which takes any
    /// other press inside it.
    pub(in crate::social) fn dm_pop_controls(&self) -> Controls {
        if self.shell.media_open {
            return vec![];
        }
        self.pop_buttons()
            .into_iter()
            .map(|(c, r, _)| (Button::Footer(c), r, ""))
            .collect()
    }
    /// A footer control pressed, as on the server rail.
    pub(in crate::social) fn dm_footer_press(&mut self, c: Control) {
        self.activate(c);
    }
    /// Your own activity's row pressed here: this side never shows an
    /// activity, so the row leaves for the server side as the rail's back
    /// button does, the open conversation's draft kept for it. False while
    /// a security step holds the panel.
    pub(crate) fn dm_activity_press(&mut self) -> bool {
        self.social.home.drawer = false;
        self.navigate(&Button::ExitRail);
        !self.social.open
    }
    /// Between the header and the footer: the part of the rail that scrolls,
    /// the find field and Friends with the conversations, as on the web. It
    /// gives the shared footer its room while that is there.
    pub(super) fn rail_view(&self) -> Rect {
        let bottom = self.dm_footer_bottom() - self.footer_height() as i32;
        Rect::new(X, 52, W as u32, (bottom - 52).max(0) as u32)
    }
    /// How far the list is scrolled, within its reach as the footer comes
    /// and goes.
    fn dm_rail_scroll(&self) -> i32 {
        self.social.home.rail_scroll.min(self.rail_max_scroll())
    }
    /// How far the scrolling part can move: until its last row, and 6 px
    /// below it, reach the footer.
    pub(super) fn rail_max_scroll(&self) -> i32 {
        let p = &self.social;
        let view = self.rail_view();
        let n = p.recent().len() as i32;
        let end = if n == 0 {
            ROWS_Y + 48
        } else {
            ROWS_Y + ROW_STEP * n + 6
        };
        (end - view.y - view.height as i32).max(0)
    }
    /// A scrolling item's full place; the control is the part in view.
    fn rail_place(&self, b: &Button) -> Option<Rect> {
        let p = &self.social;
        let y = match b {
            Button::Find => FIND_Y,
            Button::Friends | Button::Run(Op::Refresh) => FRIENDS_Y,
            Button::Run(Op::Read(id, None)) => {
                let i = p.recent().iter().position(|c| &c.id == id)?;
                ROWS_Y + ROW_STEP * i as i32
            }
            _ => return None,
        };
        let height = if matches!(b, Button::Run(Op::Read(..))) {
            44
        } else {
            32
        };
        Some(Rect::new(
            X + 8,
            y - self.dm_rail_scroll(),
            W as u32 - 16,
            height,
        ))
    }
    fn side_key(&self, b: &Button) -> Option<SideKey> {
        Some(match b {
            Button::Exit => SideKey::Exit,
            Button::Server(i) => SideKey::Server(*i),
            Button::NewChat => SideKey::NewChat,
            Button::Find => SideKey::Find,
            Button::Friends | Button::Run(Op::Refresh) => SideKey::Friends,
            Button::Run(Op::Read(id, None)) => {
                SideKey::Row(self.social.recent().iter().position(|c| &c.id == id)?)
            }
            _ => return None,
        })
    }
    /// The rail item under the pointer, and the one held down on it.
    pub(crate) fn dm_rail_hot(&self) -> (Option<SideKey>, Option<SideKey>) {
        let p = &self.social;
        if !p.open {
            return (None, None);
        }
        let hover = p.hover.as_ref().and_then(|b| self.side_key(b));
        let held = p
            .pressed
            .as_ref()
            .filter(|&b| p.hover.as_ref() == Some(b))
            .and_then(|b| self.side_key(b));
        (hover, held)
    }
    pub(super) fn rail_controls(&self, out: &mut Controls) {
        let p = &self.social;
        let h = self.geometry.h.saturating_sub(self.voice_inset()) as i32;
        // The column keeps the server side's places, so switching sides
        // leaves every tile where it was.
        out.push((Button::Exit, Rect::new(11, 12, 46, 46), "home"));
        for i in 0..self.shell.servers.len() {
            let y = 79 + 56 * i as i32 - self.shell.server_y;
            if y >= 73 && y + 46 < h {
                out.push((Button::Server(i), Rect::new(11, y, 46, 46), ""))
            }
        }
        out.push((
            Button::NewChat,
            Rect::new(X + W - 44, 10, 32, 32),
            web!("dm.newConversation"),
        ));
        let friends = if p.conversation.is_some() {
            Button::Run(Op::Refresh)
        } else {
            Button::Friends
        };
        let rows = p
            .recent()
            .iter()
            .map(|c| (Button::Run(Op::Read(c.id.clone(), None)), ""))
            .collect::<Vec<_>>();
        let view = self.rail_view();
        for (b, t) in [(Button::Find, ""), (friends, "users")]
            .into_iter()
            .chain(rows)
        {
            if let Some(r) = self.rail_place(&b).and_then(|r| r.intersection(view)) {
                out.push((b, r, t))
            }
        }
        // Your own activity's row and the call's dock, the server rail's.
        let mut footer = vec![];
        self.rail_activity_controls(&mut footer);
        self.dock_controls(&mut footer);
        out.extend(footer.into_iter().map(|(c, r)| (Button::Footer(c), r, "")));
        if p.conversation.is_none() {
            out.push((
                Button::Renew,
                Rect::new(X + 10, h - 45, 135, 34),
                tr!("Kopia E2EE", "E2EE backup", "E2EE-Sicherung"),
            ))
        }
        out.push((
            Button::ExitRail,
            Rect::new(X + W - 48, h - 45, 38, 34),
            "arrowLeft",
        ));
    }
    /// The column and the rail's ground, header, caption and empty line.
    pub(super) fn paint_dm_rail(&self, s: &mut Surface) {
        let p = &self.social;
        let h = self.geometry.h.saturating_sub(self.voice_inset());
        let end = X + W;
        s.fill(Rect::new(0, 0, X as u32, h), CANVAS);
        s.fill(Rect::new(X, 0, W as u32, h), PANEL);
        s.fill(Rect::new(X - 1, 0, 1, h), LINE);
        s.fill(Rect::new(end - 1, 0, 1, h), LINE);
        s.fill(Rect::new((X - 28) / 2, 68, 28, 1), LINE);
        label(s, X + 10, 14, end - 48, web!("dm.messages"), 20, INK);
        s.fill(Rect::new(X, 51, W as u32, 1), LINE);
        let top = -self.dm_rail_scroll();
        s.with_clip(self.rail_view(), |s| {
            Self::spaced(
                s,
                X + 16,
                CAPTION_Y + 7 + top,
                end - 16,
                &web!("shell.privateMessages").to_uppercase(),
                DIM,
            );
            if !p.recent().is_empty() {
                return;
            }
            let typed = p.home.recent.body.trim();
            let line = if p.list.conversations.is_empty() {
                web!("shell.noConversations").to_owned()
            } else {
                tr_fmt!(
                    "Żadna rozmowa nie pasuje do „{}”.",
                    "No conversation matches “{}”.",
                    "Keine Unterhaltung passt zu „{}“.",
                    typed
                )
            };
            let mut y = ROWS_Y + 5 + top;
            for part in wrap(&line, 14, W as u32 - 32) {
                draw(s, X + 16, y, part, 14, DIM);
                y += 21;
            }
        });
        self.paint_rail_activity(s);
        self.paint_dock(s);
    }
    /// Paints a rail button the web's way. None leaves it to the shared
    /// painter: the footer buttons are the native rail's own.
    pub(super) fn paint_rail_button(&self, s: &mut Surface, b: &Button, r: Rect) -> Option<bool> {
        // The footer paints with the rail (`paint_dm_rail`), the dock's
        // panel over everything.
        if let Button::Footer(_) = b {
            return Some(true);
        }
        let p = &self.social;
        let in_rail = !self.floating() && (self.side_width() > 0 || self.rail_only());
        if !in_rail || r.x >= X + W {
            return None;
        }
        let focused = p.home.focus.as_ref() == Some(b);
        let key = self.side_key(b);
        let hot = key.map_or(0, |k| self.side_hover(k));
        let pressed = key.map_or(0, |k| self.side_press(k));
        // A scrolling item paints at its full place, cut to the view.
        if r.x == X + 8
            && let Some(full) = self.rail_place(b)
        {
            let mut done = None;
            s.with_clip(self.rail_view(), |s| {
                done = self.paint_rail_item(s, b, full, hot, focused);
            });
            return done;
        }
        match b {
            Button::Exit => {
                self.column_tile(s, r, true, hot, pressed);
                let shift = i32::from(pressed) * 3 / 255;
                icon(s, "thread", r.x + 13, r.y + 13 + shift, 20, INK);
                let count = self.direct_unread();
                if count > 0 {
                    Self::column_badge(s, r, &count.to_string());
                }
            }
            Button::Server(i) => {
                self.column_tile(s, r, false, hot, pressed);
                self.server_face(s, r, *i, hot, pressed);
            }
            Button::NewChat => {
                self.rail_wash(s, r, 16, OVER, hot);
                icon(
                    s,
                    "edit",
                    r.x + 8,
                    r.y + 8,
                    16,
                    self.rail_lit(BODY, INK, hot),
                );
            }
            _ => return None,
        }
        if focused {
            let tile = Rect::new(r.x, r.y + i32::from(pressed) * 3 / 255, r.width, r.height);
            self.rail_ring(s, tile, 16, 2, false);
        }
        Some(true)
    }
    /// Find, Friends and the conversations, painted at their full place.
    fn paint_rail_item(
        &self,
        s: &mut Surface,
        b: &Button,
        r: Rect,
        hot: u8,
        focused: bool,
    ) -> Option<bool> {
        let p = &self.social;
        match b {
            Button::Find => self.paint_find(s, r, hot),
            Button::Friends | Button::Run(Op::Refresh) => {
                let on = p.conversation.is_none();
                if on {
                    s.rounded(r, 6, ROOM);
                } else {
                    self.rail_wash(s, r, 6, OVER, hot);
                }
                let ink = self.rail_lit(BODY, INK, if on { 255 } else { hot });
                icon(s, "users", r.x + 8, r.y + 8, 16, if on { INK } else { DIM });
                let pending = p.badge() as u64;
                let mut end = r.x + r.width as i32 - 8;
                if pending > 0 {
                    end = pill(s, end, r.y + 7, pending, 160) - 8;
                }
                let y = r.y + centred(13, r.height);
                label(s, r.x + 32, y, end, web!("friends.title"), 13, ink);
            }
            Button::Run(Op::Read(id, None)) => self.paint_conversation(s, r, id, hot),
            _ => return None,
        }
        // Friends is a channel row with its outline inside; the field and
        // the conversations take the page's, two pixels out.
        if focused {
            match b {
                Button::Friends | Button::Run(Op::Refresh) => self.rail_ring(s, r, 6, -2, true),
                _ => self.rail_ring(s, r, 6, 2, false),
            }
        }
        Some(true)
    }
    fn paint_find(&self, s: &mut Surface, r: Rect, hot: u8) {
        let p = &self.social;
        let field = &p.home.recent;
        s.rounded(r, 6, FIELD);
        if p.home.find {
            s.border(r, 6, 1, BRAND);
        } else if hot > 0 {
            s.border(r, 6, 1, crate::shell::fade(self.rail_tone(LINE), hot));
        }
        icon(s, "search", r.x + 8, r.y + 8, 15, DIM);
        let x = r.x + 32;
        let right = r.x + r.width as i32 - 8;
        let at = caret_x(&field.body, 14, field.caret) as i32;
        let start = x - (x + at + 4 - right).max(0);
        let y = r.y + in_input(14, r.height);
        s.with_clip(
            Rect::new(x, r.y, (right - x).max(0) as u32, r.height),
            |s| {
                if field.body.is_empty() {
                    draw(s, x, y, web!("shell.findConversation"), 14, DIM)
                } else {
                    draw(s, start, y, &field.body, 14, INK)
                }
                if p.home.find {
                    s.fill(Rect::new(start + at, y, 1, 18), LILAC)
                }
            },
        );
    }
    /// Whether a conversation has a call going: the peer ringing, or the
    /// call you are in.
    fn dm_in_call(&self, id: &str) -> bool {
        self.voice.as_ref().and_then(|v| v.direct()) == Some(id)
            || self
                .social
                .ringing
                .get(id)
                .is_some_and(|(_, caller)| caller.is_some())
    }
    /// The second line: the call, the last message, or an invitation to
    /// write the first one.
    fn preview(&self, c: &Conversation, call: bool) -> String {
        if call {
            return web!("dm.callPreview").into();
        }
        let Some(m) = &c.last_message else {
            return web!("dm.firstMessage").into();
        };
        if m.system.is_some() {
            return tr!(
                "Zmiana zabezpieczeń rozmowy",
                "Chat security changed",
                "Chat-Sicherheit geändert"
            )
            .into();
        }
        if m.encrypted.is_some() && !m.decrypted {
            return web!("e2ee.preview.sealed").into();
        }
        // One line in the rail: a pasted paragraph must not decide its height.
        let flat = m.content.split_whitespace().collect::<Vec<_>>().join(" ");
        if flat.is_empty() {
            web!("dm.attachment").into()
        } else if m.author.id == self.shell.me_id {
            tr_fmt!("Ty: {}", "You: {}", "Sie: {}", flat)
        } else {
            flat
        }
    }
    fn paint_conversation(&self, s: &mut Surface, r: Rect, id: &str, hot: u8) {
        let p = &self.social;
        let Some(c) = p.list.conversations.iter().find(|c| c.id == id) else {
            return;
        };
        let user = p.user(&c.peer.id).unwrap_or(&c.peer);
        let current = p.current().is_some_and(|cur| cur.id == id);
        let ground = if current {
            self.rail_tone(ROOM)
        } else {
            self.rail_lit(PANEL, OVER, hot)
        };
        if current {
            s.rounded(r, 6, ground);
        } else {
            self.rail_wash(s, r, 6, OVER, hot);
        }
        let face = Rect::new(r.x + 8, r.y + 6, 32, 32);
        view::avatar(self, s, face.x, face.y, 32, &user.id, None);
        let color = match user.presence.as_str() {
            "online" => Some(MINT),
            "idle" => Some(rgb(255, 195, 86)),
            "dnd" => Some(RED),
            "offline" | "invisible" | "" => Some(DIM),
            _ => None,
        };
        if let Some(color) = color {
            s.rounded(Rect::new(face.x + 21, face.y + 21, 14, 14), 7, ground);
            s.rounded(Rect::new(face.x + 23, face.y + 23, 10, 10), 5, color);
        }
        let unread = c.unread > 0;
        let call = self.dm_in_call(id);
        let x = r.x + 52;
        let right = r.x + r.width as i32 - 8;
        // The name line: the lock, the name, the time at its end. The unread
        // pill makes the line under it taller and lifts it by a pixel.
        let top = r.y + if unread { 3 } else { 4 };
        let time = c
            .last_message
            .as_ref()
            .map(|m| stellarr_client::social::short_ago(&m.created_at))
            .unwrap_or_default();
        let mut name_end = right;
        if !time.is_empty() {
            let w = width(&time, 12) as i32;
            // `.dm-line` centres the time's line box on the name's, which
            // puts its baseline a pixel above the name's.
            draw(s, right - w, top + 1, &time, 12, DIM);
            name_end = right - w - 8;
        }
        let mut name_x = x;
        if c.encryption.as_ref().is_some_and(|e| e.state == "on") {
            icon(s, "lock", x, r.y + 6, 13, DIM);
            name_x += 17;
        }
        // `.dm-name`: 14 px at 500, or 600 while unread.
        let ink = self.rail_lit(BODY, INK, if unread || current { 255 } else { hot });
        let weight = if unread { 600 } else { 500 };
        s.with_clip(
            Rect::new(name_x, r.y, (name_end - name_x).max(0) as u32, 26),
            |s| draw_weighted(s, name_x, top, &user.display_name, 14, weight, ink),
        );
        // The preview line ends in the count, or the call when all is read.
        let mut line_end = right;
        if unread {
            line_end = pill(s, right, r.y + 23, c.unread, 130) - 6;
        } else if call {
            icon(s, "phone", right - 14, r.y + 25, 14, MINT);
            line_end = right - 20;
        }
        let preview = self.preview(c, call);
        label(
            s,
            x,
            r.y + 24,
            line_end,
            &preview,
            12,
            if unread { BODY } else { DIM },
        );
    }
}

#[cfg(test)]
mod tests;
