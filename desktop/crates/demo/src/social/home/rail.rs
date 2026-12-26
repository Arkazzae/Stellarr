//! The messages side's rail, drawn as the web's DmRail: the server column
//! with the conversations tile lit, a header that names the side and starts a
//! conversation, the find field, Friends as a channel row, and one row per
//! conversation with its face, last message, time, and unread count or call.
//! Over its own footer row stands the server rail's footer, as the web's
//! `RailVoiceDock`: your own activity's row and the call's dock.
use super::*;
use crate::shell::{SideKey, mix};
use lines::{About, line_text};
use stellarr_ui::text::{Face, LineBox};

/// Under the header line and the 12 px over the scrolling part.
const FIND_Y: i32 = 64;
/// Conversation rows: 44 px apart by the web's 2 px gap.
const ROW: i32 = 44;
const ROW_STEP: i32 = ROW + 2;
/// The room under the last row.
const FOOT: i32 = 12;

/// The face in a conversation's row, the lock before its name, which the
/// taller line of an unread row lifts, and the call at the end of its line.
pub(super) fn row_face(r: Rect) -> Rect {
    Rect::new(r.x + 8, r.y + 6, 32, 32)
}
pub(super) fn lock_mark(r: Rect, unread: bool) -> Rect {
    Rect::new(r.x + 52, r.y + if unread { 6 } else { 7 }, 13, 13)
}
pub(super) fn call_mark(r: Rect) -> Rect {
    Rect::new(r.x + r.width as i32 - 22, r.y + 25, 14, 14)
}

/// A button of the server column as the server side has it.
fn column_tile(b: &Button) -> Option<Control> {
    match b {
        Button::Exit => Some(Control::Social),
        Button::Server(i) => Some(Control::Server(*i)),
        Button::Footer(c @ (Control::Directory | Control::Launch(_))) => Some(*c),
        _ => None,
    }
}

impl ChatScene {
    /// The width inside its edge line, which it has beside the room only.
    fn rail_inside(&self) -> i32 {
        self.dm_rail_span().1 as i32 - i32::from(!self.phone())
    }
    /// Whether the rail is on screen: beside the room, or as the drawer.
    pub(crate) fn dm_rail_shown(&self) -> bool {
        self.side_width() > 0 || self.rail_only()
    }
    /// The rail's left edge and width, the server side's.
    pub(crate) fn dm_rail_span(&self) -> (i32, u32) {
        (self.geometry.rail.x, self.geometry.rail.width)
    }
    /// Where the shared footer ends: on this rail's own footer row.
    pub(crate) fn dm_footer_bottom(&self) -> i32 {
        self.geometry.h as i32 - 78
    }
    /// Whether something covers the rail and the call in its footer: a
    /// step's card, a composer tool, a dialog such as the scheduled list, an
    /// open picture or the settings. Beside a call the first two leave the
    /// call's own bar in view. The inbox is no dialog: what lies beside it
    /// stays in reach.
    pub(crate) fn dm_rail_covered(&self) -> bool {
        let p = &self.social;
        p.security.is_some() && !self.call_has_room()
            || self.tools.is_open() && !self.inbox_open()
            || self.sheet.open
            || self.gallery_open()
            || self.appearance.open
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
    /// The footer's control held down.
    pub(crate) fn dm_footer_held(&self) -> Option<Control> {
        match self.social.pressed {
            Some(Button::Footer(c)) => Some(c),
            _ => None,
        }
    }
    /// The server column's tile under the pointer, as the server side names
    /// it.
    pub(crate) fn dm_column_hot(&self) -> Option<Control> {
        self.social.hover.as_ref().and_then(column_tile)
    }
    /// Where the server column's tile `c` is on this side.
    pub(crate) fn dm_tile_place(&self, c: Control) -> Option<Rect> {
        if let Control::Server(i) = c {
            return Some(self.server_place(i));
        }
        let mut rail = Controls::new();
        self.rail_controls(&mut rail);
        let tile = rail.iter().find(|(b, ..)| column_tile(b) == Some(c))?;
        Some(tile.1)
    }
    /// The keyboard on one of the footer's controls, or on nothing.
    pub(crate) fn dm_footer_focus(&mut self, c: Option<Control>) {
        let home = &mut self.social.home;
        home.focus = c.map(Button::Footer);
        home.find = false;
    }
    /// The dock's open panel: its rows, then its background, which takes any
    /// other press inside it.
    pub(in crate::social) fn dm_pop_controls(&self) -> Controls {
        if self.stage_shown() {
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
    /// The rail as a drawer, brought in or put away.
    pub(crate) fn dm_drawer(&mut self, open: bool) {
        self.social.home.drawer = open;
    }
    /// The conversation open here; none among friends.
    pub(crate) fn dm_open_id(&self) -> Option<&str> {
        Some(self.social.conversation.as_ref()?.0.as_str())
    }
    /// Between the header and the footer: the part of the rail that scrolls,
    /// the find field and Friends with the conversations, as on the web. It
    /// gives the shared footer its room while that is there.
    pub(in crate::social) fn rail_view(&self) -> Rect {
        let bottom = self.dm_footer_bottom() - self.footer_height() as i32;
        let (x, width) = (self.dm_rail_span().0, self.rail_inside() as u32);
        Rect::new(x, 52, width, (bottom - 52).max(0) as u32)
    }
    /// How far the list is scrolled, within its reach as the footer comes
    /// and goes.
    pub(in crate::social) fn dm_rail_scroll(&self) -> i32 {
        let home = &self.social.home;
        home.rail_scroll.clamp(0, self.rail_max_scroll())
    }
    fn find_height(&self) -> i32 {
        if self.phone() { 44 } else { 32 }
    }
    /// The Friends row, 8 px under the search.
    fn friends_y(&self) -> i32 {
        FIND_Y + self.find_height() + 8
    }
    /// The first conversation, under the caption.
    fn rows_y(&self) -> i32 {
        self.friends_y() + self.rail_sizes().row as i32 + 38
    }
    /// The words in place of the conversations when there are none to show.
    pub(in crate::social) fn rail_note(&self) -> Option<String> {
        let p = &self.social;
        if !p.recent().is_empty() || p.home.waiting {
            return None;
        }
        let typed = p.home.recent.body.trim();
        Some(if p.list.conversations.is_empty() {
            web!("shell.noConversations").to_owned()
        } else {
            tr_fmt!(
                "Żadna rozmowa nie pasuje do „{typed}”.",
                "No conversation matches “{typed}”.",
                "Keine Konversation stimmt mit „ {typed} überein."
            )
        })
    }
    /// Those words in lines as wide as a rail without a scroll bar has them.
    fn rail_empty(&self) -> Vec<String> {
        let Some(words) = self.rail_note() else {
            return vec![];
        };
        wrap(&words, 13, self.rail_inside() as u32 - 32)
            .map(str::to_owned)
            .collect()
    }
    /// How far the scrolling part can move: until its last row and the
    /// padding under it reach the footer.
    pub(super) fn rail_max_scroll(&self) -> i32 {
        let view = self.rail_view();
        let end = match self.social.recent().len() as i32 {
            0 => 12 + (self.rail_empty().len() as i32 * 39 + 1) / 2,
            n => ROW_STEP * n - 2,
        };
        (self.rows_y() + end + FOOT - bottom(view)).max(0)
    }
    /// A scrolling item's full place; the control is the part in view.
    pub(in crate::social) fn rail_place(&self, b: &Button) -> Option<Rect> {
        let p = &self.social;
        let (y, height) = match b {
            Button::Find => (FIND_Y, self.find_height()),
            Button::Friends => (self.friends_y(), self.rail_sizes().row as i32),
            Button::Run(Op::Read(id, None)) => {
                let i = p.recent().iter().position(|c| &c.id == id)?;
                (self.rows_y() + ROW_STEP * i as i32, ROW)
            }
            _ => return None,
        };
        // The scroll bar takes its room from the items, as a browser's.
        let bar = if self.rail_max_scroll() > 0 { BAR } else { 0 };
        let y = y - self.dm_rail_scroll();
        let width = self.rail_inside() - 16 - bar;
        let x = self.dm_rail_span().0 + 8;
        Some(Rect::new(x, y, width as u32, height as u32))
    }
    /// A server's tile where the server side has it, in view or not.
    pub(super) fn server_place(&self, i: usize) -> Rect {
        let x = (self.dm_rail_span().0 - 46) / 2 - self.servers_shift();
        Rect::new(x, 79 + 56 * i as i32 - self.shell.server_y, 46, 46)
    }
    /// The launcher's tile where the server side has it, in the band the
    /// servers leave free at the foot of their column.
    fn launcher_place(&self) -> Option<Rect> {
        self.live.as_ref()?;
        let x = (self.dm_rail_span().0 - 46) / 2;
        Some(Rect::new(x, bottom(self.server_clip()) + 10, 46, 46))
    }
    fn side_key(&self, b: &Button) -> Option<SideKey> {
        Some(match b {
            Button::Exit => SideKey::Exit,
            Button::Server(i) => SideKey::Server(*i),
            Button::NewChat => SideKey::NewChat,
            Button::Find => SideKey::Find,
            Button::Friends => SideKey::Friends,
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
    /// The rail's controls.
    pub(in crate::social) fn rail_controls(&self, out: &mut Controls) {
        let p = &self.social;
        let x = self.dm_rail_span().0;
        // The column keeps the server side's places, so switching sides
        // leaves every tile where it was.
        let tile = (x - 46) / 2;
        out.push((Button::Exit, Rect::new(tile, 12, 46, 46), "home"));
        // The open launcher's items stand over the servers' tiles.
        let mut launcher = Controls::new();
        let mut free = self.server_clip();
        if let Some(tile) = self.launcher_place() {
            self.launcher_controls(tile, |c, r| {
                free.height = free.height.min((r.y - free.y).max(0) as u32);
                launcher.push((Button::Footer(c), r, ""))
            });
            launcher.push((Button::Footer(Control::Directory), tile, ""));
        }
        for i in 0..self.shell.servers.len() {
            let r = self.server_place(i);
            if let Some(r) = r.intersection(free) {
                out.push((Button::Server(i), r, ""))
            }
        }
        out.extend(launcher);
        // `.rail-act`, in the middle of the header.
        let side = self.screen().button(32);
        let left = x + self.rail_inside() - 12 - side as i32;
        out.push((
            Button::NewChat,
            Rect::new(left, (52 - side as i32) / 2, side, side),
            web!("dm.newConversation"),
        ));
        let rows = (p.recent().into_iter()).map(|c| Button::Run(Op::Read(c.id.clone(), None)));
        let view = self.rail_view();
        for b in [Button::Find, Button::Friends].into_iter().chain(rows) {
            let place = self.rail_place(&b);
            if let Some(r) = place.and_then(|r| r.intersection(view)) {
                let t = if b == Button::Friends { "users" } else { "" };
                out.push((b, r, t))
            }
        }
        // The new version's row, your own activity's and the call's dock, the
        // server rail's.
        let mut footer = vec![];
        self.rail_update_controls(&mut footer);
        self.rail_activity_controls(&mut footer);
        self.dock_controls(&mut footer);
        self.account_controls(&mut footer);
        out.extend(footer.into_iter().map(|(c, r)| (Button::Footer(c), r, "")));
    }
    /// The column and the rail's ground, header, caption and empty line.
    pub(in crate::social) fn paint_dm_rail(&self, s: &mut Surface) {
        // The times on the rows go on by the minute.
        if let Some(now) = s.now() {
            s.wake(now + 60_000)
        }
        let h = self.geometry.h;
        let (x, width) = self.dm_rail_span();
        let end = x + width as i32;
        // Both columns are one drawer under 768 px: a shadow in place of the
        // line at its edge.
        let drawer = self.phone();
        if drawer {
            self.drawer_shadow(s, Rect::new(0, 0, end as u32, h));
        }
        let columns = [
            (Rect::new(0, 0, x as u32, h), CANVAS),
            (Rect::new(x, 0, width, h), PANEL),
        ];
        for (r, color) in columns {
            if drawer {
                s.fill(r, color)
            } else {
                self.surface(s, r, color)
            }
        }
        s.border_end(Rect::new(x - 1, 0, 1, h), LINE);
        if !drawer {
            s.border_end(Rect::new(end - 1, 0, 1, h), LINE);
        }
        s.fill(Rect::new((x - 28) / 2, 68, 28, 1), LINE);
        let y = LineBox::in_head(20, 2500, 0, 52);
        label(s, x + 10, y, end - 48, web!("dm.messages"), 20, INK);
        let inside = self.rail_inside() as u32;
        let rule = self.appearance.tones.line_subtle;
        s.border_end(Rect::new(x, 51, inside, 1), rule);
        let view = self.rail_view();
        let top = self.rows_y() - self.dm_rail_scroll();
        s.with_clip(view, |s| {
            // `.group-caption`: 11 px at 600, 0.08 em apart.
            let caption = web!("shell.privateMessages").to_uppercase();
            let face = Face::new(11, 600).tracking(80);
            let y = LineBox::below(11, 1760, top - 22, 0);
            face.draw(s, x + 16, y, &caption, DIM);
            for (i, line) in self.rail_empty().iter().enumerate() {
                let y = LineBox::below(13, 1950, top, 400 + 1950 * i as i32);
                draw(s, x + 16, y, line, 13, DIM);
            }
        });
        self.paint_side_bar(s, List::Rail);
        self.paint_servers_here(s);
        self.paint_side_bar(s, List::Servers);
        // Before the items it opens, whose shadows fall on it (`.srv-menu`).
        if let Some(r) = self.launcher_place() {
            self.paint_column_tile(s, Control::Directory, r);
            self.rail_focus(s, Control::Directory, r);
        }
        self.paint_rail_update(s);
        self.paint_rail_activity(s);
        self.paint_dock(s);
        self.paint_account(s);
    }
    /// The servers' tiles, those under the open launcher's items too.
    fn paint_servers_here(&self, s: &mut Surface) {
        s.with_clip(self.server_clip(), |s| {
            for i in 0..self.shell.servers.len() {
                let r = self.server_place(i);
                if r.intersection(self.server_clip()).is_none() {
                    continue;
                }
                let key = SideKey::Server(i);
                let (hot, pressed) = (self.side_hover(key), self.side_press(key));
                self.column_tile(s, r, false, hot, pressed);
                self.server_face(s, r, i, hot, pressed);
                if self.social.home.focus == Some(Button::Server(i)) {
                    self.tile_ring(s, r, pressed)
                }
            }
        });
    }
    /// Paints a button of the two columns, and says whether it is theirs.
    pub(super) fn rail_button(&self, s: &mut Surface, b: &Button, r: Rect) -> bool {
        // The servers, the launcher's tile and the footer paint with the
        // rail (`paint_dm_rail`), the dock's panel over everything.
        if let Button::Footer(c) = b {
            if matches!(c, Control::Launch(_)) {
                self.paint_column_tile(s, *c, r);
                self.rail_focus(s, *c, r);
            }
            return true;
        }
        if let Button::Server(_) = b {
            return true;
        }
        let p = &self.social;
        let (x, width) = self.dm_rail_span();
        if r.x >= x + width as i32 {
            return false;
        }
        let focused = p.home.focus.as_ref() == Some(b);
        let key = self.side_key(b);
        let hot = key.map_or(0, |k| self.side_hover(k));
        let pressed = key.map_or(0, |k| self.side_press(k));
        // A scrolling item paints at its full place, cut to the view.
        if r.x == x + 8
            && let Some(full) = self.rail_place(b)
        {
            s.with_clip(self.rail_view(), |s| {
                self.paint_rail_item(s, b, full, hot, focused)
            });
            return true;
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
            Button::NewChat => {
                self.rail_wash(s, r, 16, OVER, hot);
                let ink = self.rail_lit(DIM, INK, hot);
                let inset = (r.width as i32 - 16) / 2;
                icon(s, "edit", r.x + inset, r.y + inset, 16, ink);
            }
            _ => return false,
        }
        if focused {
            self.tile_ring(s, r, pressed)
        }
        true
    }
    /// The outline of a column's tile, which sinks with it.
    fn tile_ring(&self, s: &mut Surface, r: Rect, pressed: u8) {
        let tile = Rect::new(r.x, r.y + i32::from(pressed) * 3 / 255, r.width, r.height);
        self.rail_ring(s, tile, 16, 2, false);
    }
    /// Find, Friends and the conversations, painted at their full place.
    fn paint_rail_item(&self, s: &mut Surface, b: &Button, r: Rect, hot: u8, focused: bool) {
        let p = &self.social;
        match b {
            Button::Find => {
                let hint = web!("shell.findConversation");
                let line = SideLine::search(&p.home.recent, self.side_ime(b), r);
                self.side_search(s, r, &line, hint, hot, p.home.find);
                return;
            }
            Button::Friends => {
                let on = p.conversation.is_none();
                let lit = self.rail_on(s, "dm.rail.on", "", on, FAST);
                self.paint_open(s, r, lit, hot);
                let ink = self.rail_lit(BODY, INK, lit.max(hot));
                let mid = |tall: i32| r.y + (r.height as i32 - tall) / 2;
                icon(s, "users", r.x + 8, mid(16), 16, if on { INK } else { DIM });
                let pending = p.badge() as u64;
                let mut end = r.x + r.width as i32 - 8;
                if pending > 0 {
                    end -= friends::pill_width(pending) as i32;
                    friends::pill(s, end, mid(18), pending, 160);
                    end -= 8;
                }
                let y = LineBox::centred(13, r.y, r.height);
                label(s, r.x + 32, y, end, web!("friends.title"), 13, ink);
            }
            Button::Run(Op::Read(id, None)) => self.paint_conversation(s, r, id, hot),
            _ => {}
        }
        // Friends is a channel row with its outline inside; the field and
        // the conversations take the page's, two pixels out.
        if focused {
            match b {
                Button::Friends => self.rail_ring(s, r, 6, -2, true),
                _ => self.rail_ring(s, r, 6, 2, false),
            }
        }
    }
    /// Whether somebody is in a conversation's call, you among them.
    pub(in crate::social) fn dm_in_call(&self, id: &str) -> bool {
        let here = self.voice.as_ref().and_then(|v| v.direct());
        here == Some(id) || self.social.calls.contains_key(id)
    }
    /// The second line: the call, the last message, or an invitation to
    /// write the first one.
    pub(in crate::social) fn preview(&self, c: &Conversation, call: bool) -> String {
        let last = c.last_message.as_ref();
        let own = last.is_some_and(|m| m.author.id == self.shell.me_id);
        let said = match last {
            _ if call => web!("dm.callPreview"),
            None => return web!("dm.firstMessage").into(),
            Some(m) => {
                if let Some(line) = &m.system {
                    let kind = line.get("kind").and_then(|k| k.as_str());
                    let state = c.encryption.as_ref().map(|e| e.state.as_str());
                    // A line speaks for itself, already about the reader.
                    let about = About {
                        actor: &m.author.display_name,
                        peer: &c.peer.display_name,
                        own,
                        live: state == Some("requested"),
                    };
                    return kind
                        .and_then(|kind| line_text(kind, &about))
                        .unwrap_or_else(|| {
                            tr!(
                                "Zmiana zabezpieczeń rozmowy",
                                "Chat security changed",
                                "Chat-Sicherheit geändert"
                            )
                            .into()
                        });
                }
                if m.encrypted.is_some() && !m.decrypted {
                    web!("e2ee.preview.sealed")
                } else {
                    m.content.as_str()
                }
            }
        };
        // One line in the rail: a pasted paragraph must not decide its height.
        let flat = said.split_whitespace().collect::<Vec<_>>().join(" ");
        if flat.is_empty() {
            web!("dm.attachment").into()
        } else if own {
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
        let on = self.rail_on(s, "dm.rail.on", id, current, FAST);
        self.paint_open(s, r, on, hot);
        let ground = mix(self.rail_lit(PANEL, OVER, hot), self.rail_tone(ROOM), on);
        let face = row_face(r);
        let bot = c.bot().is_some();
        let presence = (!bot).then_some(user.presence.as_str());
        self.person_face(s, face, &user.id, presence, ground);
        let unread = c.unread > 0;
        let call = self.dm_in_call(id);
        let x = r.x + 52;
        let right = r.x + r.width as i32 - 8;
        // The name line: the lock, the name, the time at its end. The unread
        // pill makes the line under it taller and lifts it by 1.2 px.
        let top = if unread { 290 } else { 410 };
        let time = (c.last_message.as_ref())
            .map(|m| stellarr_client::social::short_ago(&m.created_at))
            .unwrap_or_default();
        let mut name_end = right;
        if !time.is_empty() {
            let face = Face::regular(12).tabular();
            let left = right - face.width(&time) as i32;
            // `.dm-line` centres the time's line box on the name's, which
            // puts its baseline a pixel above the name's.
            let y = LineBox::below(12, 1560, r.y, top + 130);
            face.draw(s, left, y, &time, DIM);
            name_end = left - 12;
        }
        let mut name_x = x;
        if self.wears_lock(c) {
            let at = lock_mark(r, unread);
            icon(s, "lock", at.x, at.y, at.width, DIM);
            name_x += 21;
        }
        // `.dm-name`: 14 px at 500, or 600 while unread, when it has an ink
        // of its own that is there at once.
        let ink = self.rail_lit(BODY, INK, if unread { 255 } else { on.max(hot) });
        let face = Face::new(14, if unread { 600 } else { 500 });
        let y = LineBox::below(14, 1820, r.y, top);
        let mut name = std::borrow::Cow::from(&user.display_name);
        if bot {
            // The name gives way to the label after it.
            let tag = view::tag_width(bot::tag()) as i32 + 8;
            let room = (name_end - name_x - tag).max(0) as u32;
            name = crate::shell::ellipsize_face(&name, face, room).into();
            let at = name_x + face.width(&name) as i32 + 8;
            view::draw_tag(s, at, r.y + if unread { 3 } else { 4 }, bot::tag());
        }
        view::label_face(s, name_x, y, name_end, &name, face, ink);
        // The preview line ends in the count, or the call when all is read.
        let mut line_end = right;
        if unread {
            line_end -= friends::pill_width(c.unread) as i32;
            friends::pill(s, line_end, r.y + 23, c.unread, 130);
            line_end -= 4;
        } else if call {
            let at = call_mark(r);
            icon(s, "phone", at.x, at.y, at.width, MINT);
            line_end = right - 18;
        }
        let preview = self.preview(c, call);
        let y = LineBox::below(12, 1560, r.y, 2430);
        let ink = if unread { BODY } else { DIM };
        label(s, x, y, line_end, &preview, 12, ink);
    }
}
#[cfg(test)]
mod tests;
