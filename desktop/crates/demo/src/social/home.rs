use super::*;
use stellarr_client::social::User;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox};
mod rail;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Online,
    All,
    Pending,
    Blocked,
    Add,
}
#[derive(Default)]
pub(super) struct Home {
    pub tab: Tab,
    pub drawer: bool,
    pub profile: Option<String>,
    pub find: bool,
    pub focus: Option<Button>,
    pub(super) query: Draft,
    pub(super) recent: Draft,
    rail_scroll: i32,
    mouse: i32,
}
type Controls = Vec<(Button, Rect, &'static str)>;
#[derive(Clone, Copy)]
pub(super) enum Kind<'a> {
    Friend(Option<&'a str>),
    Incoming(&'a str),
    Outgoing(&'a str),
    Blocked,
}
pub(super) struct Row<'a> {
    pub user: &'a User,
    pub kind: Kind<'a>,
    pub sent: Option<&'a str>,
}
pub(super) fn online(u: &User) -> bool {
    !crate::face::away(&u.presence)
}
fn status(u: &User) -> &str {
    u.custom_status
        .as_deref()
        .filter(|v| !v.is_empty())
        .unwrap_or(match u.presence.as_str() {
            "idle" => web!("presence.idle"),
            "dnd" => web!("presence.dnd"),
            _ if online(u) => web!("presence.online"),
            _ => web!("presence.offline"),
        })
}
fn contains(u: &User, q: &str) -> bool {
    q.is_empty()
        || u.username.to_lowercase().contains(q)
        || u.display_name.to_lowercase().contains(q)
}
impl Panel {
    pub(super) fn user(&self, id: &str) -> Option<&User> {
        self.list
            .friends
            .iter()
            .map(|f| &f.user)
            .chain(self.list.conversations.iter().map(|c| &c.peer))
            .chain(self.list.requests.iter().map(|r| &r.user))
            .chain(self.list.blocked.iter())
            .find(|u| u.id == id)
    }
    fn recent(&self) -> Vec<&Conversation> {
        let q = self
            .home
            .recent
            .body
            .trim()
            .trim_start_matches('@')
            .to_lowercase();
        self.list
            .conversations
            .iter()
            .filter(|c| contains(&c.peer, &q))
            .collect()
    }
    pub(super) fn people(&self) -> Vec<Row<'_>> {
        let q = self
            .home
            .query
            .body
            .trim()
            .trim_start_matches('@')
            .to_lowercase();
        let mut rows = Vec::new();
        match self.home.tab {
            Tab::Online | Tab::All => {
                for f in &self.list.friends {
                    if self.home.tab == Tab::All || online(&f.user) {
                        rows.push(Row {
                            user: &f.user,
                            kind: Kind::Friend(f.since.as_deref()),
                            sent: None,
                        })
                    }
                }
            }
            // As on web, the search does not narrow the requests.
            Tab::Pending => {
                for r in &self.list.requests {
                    rows.push(Row {
                        user: &r.user,
                        kind: if r.direction == "incoming" {
                            Kind::Incoming(&r.id)
                        } else {
                            Kind::Outgoing(&r.id)
                        },
                        sent: r.sent_at.as_deref(),
                    });
                }
            }
            Tab::Blocked => {
                for u in &self.list.blocked {
                    rows.push(Row {
                        user: u,
                        kind: Kind::Blocked,
                        sent: None,
                    })
                }
            }
            Tab::Add => {}
        }
        if self.home.tab != Tab::Pending {
            rows.retain(|r| contains(r.user, &q));
        }
        if matches!(self.home.tab, Tab::All | Tab::Online) {
            rows.sort_by_cached_key(|r| r.user.display_name.to_lowercase())
        }
        rows
    }
    pub(super) fn badge(&self) -> usize {
        self.list
            .requests
            .iter()
            .filter(|r| r.direction == "incoming")
            .count()
    }
}
fn badge(s: &mut Surface, right: i32, y: i32, n: u64) {
    if n == 0 {
        return;
    }
    let t = if n > 99 { "99+".into() } else { n.to_string() };
    // `.ch-unread`: 11 px figures at 600.
    let face = Face::new(11, 600).tabular();
    let w = face.width(&t).max(10) + 10;
    s.rounded(Rect::new(right - w as i32, y, w, 20), 10, BRAND);
    let y = LineBox::centred(11, y, 20);
    face.draw(s, right - w as i32 + 5, y, &t, ON_BRAND);
}
impl ChatScene {
    pub(super) fn side_width(&self) -> i32 {
        // The web's rail stops being a drawer at 768 px, on both sides.
        if self.geometry.w >= 768 && self.social.security.is_none() {
            SIDE
        } else {
            0
        }
    }
    pub(super) fn profile_width(&self) -> i32 {
        if self.column_open() { panel::COLUMN } else { 0 }
    }
    pub(super) fn rail_only(&self) -> bool {
        let p = &self.social;
        self.side_width() == 0 && p.home.drawer
    }
    /// The profile as a drawer over the room.
    pub(super) fn floating(&self) -> bool {
        let shown = if self.call_has_room() {
            self.call_side() == Some(beside::Side::Profile)
        } else {
            self.social.home.profile.is_some()
        };
        self.profile_width() == 0 && shown && self.social.security.is_none()
    }
    pub(super) fn social_avatar(&self, s: &mut Surface, x: i32, y: i32, size: u32, u: &User) {
        let at = Rect::new(x, y, size, size);
        self.person_face(s, at, &u.id, Some(&u.presence), PANEL)
    }
    /// The name is 500, 600 on a conversation with unread messages.
    fn person_row(&self, s: &mut Surface, r: Rect, u: &User, detail: &str, weight: u16) {
        self.social_avatar(s, r.x + 6, r.y + 6, 32, u);
        let right = r.x + r.width as i32 - 5;
        let name = Face::new(14, weight);
        view::label_face(s, r.x + 49, r.y + 4, right, &u.display_name, name, INK);
        label(s, r.x + 49, r.y + 24, right, detail, 12, DIM);
    }
    pub(super) fn home_controls(&self, out: &mut Controls) -> bool {
        let p = &self.social;
        if self.rail_only() {
            out.clear();
            self.rail_controls(out);
            return true;
        }
        if self.side_width() > 0 {
            self.rail_controls(out)
        }
        if p.current().is_some() {
            // `DmRoom` has no back or refresh button: Escape and the rail's
            // Friends row lead back.
            out.drain(0..2);
            self.room_head_controls(out);
            if self.profile_width() > 0 {
                self.panel_controls(out)
            }
            // The conversation beside its call; in a drawer it comes with
            // what lies over the room (`overlay_controls`).
            if self.talk_place() == beside::Place::Column {
                self.chat_controls(out)
            }
            return self.talk_place() != beside::Place::Room;
        }
        out.drain(0..2);
        self.friends_controls(out);
        self.panel_controls(out);
        true
    }
}
impl ChatScene {
    pub(super) fn nav_button(&self, s: &mut Surface, b: &Button, r: Rect, t: &str) -> bool {
        let p = &self.social;
        if p.security.is_some() {
            return false;
        }
        if let Some(done) = self.paint_rail_button(s, b, r) {
            return done;
        }
        if matches!(b, Button::Avatar(..)) {
            if p.hover.as_ref() == Some(b) || p.home.focus.as_ref() == Some(b) {
                s.border(r, 39, 2, LILAC)
            }
            return true;
        }
        let nav = self.rail_only()
            || p.conversation.is_none()
            || r.x < self.side_width()
            || r.x >= self.geometry.w as i32 - self.profile_width()
            || matches!(b, Button::Drawer | Button::Profile(_))
            || matches!(t, "refresh" | "arrowLeft");
        if !nav {
            return false;
        }
        let hot = p.hover.as_ref() == Some(b) || p.home.focus.as_ref() == Some(b);
        let active = matches!(b,Button::Tab(tab) if *tab==p.home.tab)
            || matches!(b,Button::Run(Op::Read(id,None)) if p.current().is_some_and(|c|&c.id==id))
            || t == "users" && p.conversation.is_none();
        let primary = matches!(b, Button::Tab(Tab::Add) | Button::Submit | Button::Exit);
        let bg = if primary {
            BRAND
        } else if active {
            SOFT
        } else if hot {
            LINE
        } else if r.x < self.side_width() || self.rail_only() {
            PANEL
        } else {
            FIELD
        };
        let color = if primary {
            ON_BRAND
        } else if hot || active {
            INK
        } else {
            BODY
        };
        s.rounded(r, if r.width == 46 { 15 } else { 8 }, bg);
        if hot {
            s.border(r, 8, 1, LILAC)
        }
        let right = r.x + r.width as i32;
        match b {
            Button::Server(i) => {
                let name = &self.shell.servers[*i];
                s.rounded(r, 14, if hot { BRAND } else { ROOM });
                let initials: String = name
                    .split_whitespace()
                    .filter_map(|w| w.chars().next())
                    .take(2)
                    .collect();
                draw(
                    s,
                    r.x + (46 - width(&initials, 16) as i32) / 2,
                    r.y + centred(16, r.height),
                    &initials,
                    16,
                    INK,
                );
            }
            Button::Input | Button::Find => {
                let search = *b == Button::Find || p.home.tab != Tab::Add;
                let field = if *b == Button::Find {
                    &p.home.recent
                } else if search {
                    &p.home.query
                } else {
                    &p.field
                };
                s.rounded(r, 7, if *b == Button::Find { ROOM } else { PANEL });
                if search {
                    icon(s, "search", r.x + 9, r.y + 8, 16, DIM)
                }
                let x = r.x + if search { 33 } else { 10 };
                let focused = p.home.find == (*b == Button::Find);
                // `.dm-find input` and `.fr-find input` are 13 px, the add
                // form's 14.
                let size = if search { 13 } else { 14 };
                let y = r.y + in_input(size, r.height);
                let at = caret_x(&field.body, size, field.caret) as i32;
                let start = x - (x + at + 12 - right).max(0);
                s.with_clip(Rect::new(x, r.y, (right - x - 6) as u32, r.height), |s| {
                    if field.body.is_empty() {
                        draw(
                            s,
                            x,
                            y,
                            if *b == Button::Find {
                                web!("shell.findConversation")
                            } else if search {
                                tr!("Szukaj znajomych", "Search friends", "Freunde suchen")
                            } else {
                                web!("friends.username")
                            },
                            size,
                            DIM,
                        )
                    } else {
                        draw(s, start, y, &field.body, size, INK)
                    }
                    if focused {
                        s.fill(
                            Rect::new(start + at, y, 1, if search { 16 } else { 18 }),
                            LILAC,
                        )
                    }
                });
                if focused {
                    s.border(r, 7, 1, BRAND)
                }
            }
            Button::Run(Op::Read(id, None)) => {
                if let Some(c) = p.list.conversations.iter().find(|c| &c.id == id) {
                    let ringing = p
                        .ringing
                        .get(id)
                        .is_some_and(|(_, caller)| caller.as_ref() == Some(&c.peer.id));
                    let user = p.user(&c.peer.id).unwrap_or(&c.peer);
                    self.person_row(
                        s,
                        Rect::new(r.x, r.y, r.width - 40, 44),
                        user,
                        if ringing {
                            tr!("Dzwoni…", "Ringing…", "Klingelt…")
                        } else if c.plain() {
                            status(user)
                        } else {
                            tr!("Rozmowa E2EE", "E2EE chat", "E2EE-Chat")
                        },
                        if c.unread > 0 { 600 } else { 500 },
                    );
                    if c.unread > 0 {
                        badge(s, right - 6, r.y + 12, c.unread)
                    } else if !c.plain() {
                        icon(s, "lock", right - 28, r.y + 14, 16, LILAC)
                    }
                }
            }
            Button::Profile(id) if t.is_empty() => {
                if let Some(u) = p.user(id) {
                    let detail = match p.home.tab {
                        Tab::Blocked => tr!("Zablokowano", "Blocked", "Blockiert"),
                        Tab::Pending => {
                            if p.list
                                .requests
                                .iter()
                                .any(|r| &r.user.id == id && r.direction == "incoming")
                            {
                                tr!(
                                    "Otrzymane zaproszenie",
                                    "Request received",
                                    "Anfrage erhalten"
                                )
                            } else {
                                tr!("Wysłano zaproszenie", "Request sent", "Anfrage gesendet")
                            }
                        }
                        _ => status(u),
                    };
                    self.person_row(s, r, u, detail, 500);
                    s.fill(Rect::new(r.x, r.y + 47, r.width, 1), LINE);
                }
            }
            _ if t == "users" => {
                icon(s, "users", r.x + 10, r.y + 9, 20, color);
                let y = r.y + centred(13, r.height);
                draw(s, r.x + 42, y, web!("friends.title"), 13, INK);
                badge(s, right - 8, r.y + 9, p.badge() as u64);
            }
            _ if matches!(
                t,
                "x" | "check"
                    | "search"
                    | "user"
                    | "send"
                    | "home"
                    | "refresh"
                    | "sidebar"
                    | "userAdd"
                    | "ban"
                    | "clock"
                    | "arrowLeft"
                    | "key"
                    | "unlock"
            ) =>
            {
                icon(
                    s,
                    t,
                    r.x + (r.width as i32 - 18) / 2,
                    r.y + (r.height as i32 - 18) / 2,
                    18,
                    color,
                );
                if t == "clock" {
                    badge(s, right, r.y - 7, p.badge() as u64)
                }
            }
            _ => {
                let color = if matches!(b, Button::Run(Op::Block(_) | Op::Remove(_))) {
                    RED
                } else {
                    color
                };
                draw(
                    s,
                    r.x + (r.width as i32 - width(t, 13) as i32) / 2,
                    r.y + centred(13, r.height),
                    t,
                    13,
                    color,
                )
            }
        }
        true
    }
    pub(super) fn draw_home(&self, s: &mut Surface) -> bool {
        let p = &self.social;
        let h = self.geometry.h.saturating_sub(self.voice_inset());
        let right = self.geometry.w as i32;
        if self.side_width() > 0 || self.rail_only() {
            self.paint_dm_rail(s);
        }
        if !self.rail_only() {
            self.draw_column(s);
        }
        if p.conversation.is_some() && !self.rail_only() {
            return false;
        }
        if !self.rail_only() {
            self.draw_friends(s);
        }
        for (b, r, t) in self.social_layer() {
            if !self.friends_button(s, &b, r, t) && r.x < right - self.profile_width() {
                self.nav_button(s, &b, r, t);
            }
        }
        let msg = if p.pending {
            tr!("Łączenie…", "Connecting…", "Verbinde…")
        } else {
            p.notice
        };
        if !msg.is_empty() {
            let x = if self.rail_only() {
                10
            } else {
                self.room_span().0 + 20
            };
            label(s, x, h as i32 - 22, right - 10, msg, 13, LILAC)
        }
        self.draw_overlays(s);
        true
    }
}
impl ChatScene {
    pub(super) fn home_event(
        &mut self,
        event: Event,
        controls: &[(Button, Rect, &'static str)],
    ) -> Option<Event> {
        let side = self.side_width();
        let drawer = self.rail_only();
        let floating = self.floating();
        let h = self.geometry.h.saturating_sub(self.voice_inset()) as i32;
        let most = self.rail_max_scroll();
        let composing = self.dm_composing();
        let keys = self.field_has_keys();
        let beside = self.chat_open();
        if matches!(event, Event::Key(Key::Escape))
            && self.call_side().is_some()
            && self.overlay_open()
            && self.social.friends.ask.is_none()
            && !self.social.pending
        {
            // The drawer over the call; a column stays, as on web.
            self.close_side();
            self.social.home.focus = None;
            return None;
        }
        let p = &mut self.social;
        match event {
            Event::Move(x, _) => {
                p.home.mouse = x;
                p.home.focus = None;
            }
            // A press beside the drawer only closes it, as on the web.
            Event::Down if drawer && p.hover.is_none() && p.home.mouse >= rail::END => {
                p.home.drawer = false;
                p.home.find = false;
                p.home.focus = None;
                return None;
            }
            Event::Tab { reverse } if !controls.is_empty() => {
                // The dock's open panel takes presses on its background,
                // which is no stop for the keyboard.
                let pop = Button::Footer(Control::Call(crate::shell::Call::Pop));
                let stops: Vec<_> = controls.iter().filter(|(b, ..)| *b != pop).collect();
                let buttons: Vec<_> = stops.iter().map(|(b, ..)| b).collect();
                let stops: Vec<_> = super::keys::field_order(&buttons, composing)
                    .into_iter()
                    .map(|i| stops[i])
                    .collect();
                // Beside a call the field holds the keyboard by itself.
                let held = (beside && keys).then_some(&Button::Input);
                let from = p.home.focus.as_ref().or(held);
                let i = stops.iter().position(|(b, ..)| Some(b) == from);
                let n = stops.len();
                if n == 0 {
                    return None;
                }
                let next = if reverse {
                    (i.unwrap_or(0) + n - 1) % n
                } else {
                    i.map_or(0, |i| (i + 1) % n)
                };
                let b = stops[next].0.clone();
                p.home.find = b == Button::Find;
                let field = b == Button::Input;
                p.home.focus = Some(b);
                self.give_field_keys(field);
                return None;
            }
            Event::Key(Key::Escape)
                if p.security.is_none()
                    && !p.pending
                    && (p.friends.ask.is_some() || p.friends.menu.is_some()) =>
            {
                if p.friends.ask.take().is_none() {
                    p.friends.menu = None;
                }
                return None;
            }
            Event::Key(key @ (Key::Left | Key::Right | Key::Home | Key::End))
                if p.security.is_none()
                    && !p.pending
                    && matches!(p.home.focus, Some(Button::Tab(t)) if t != Tab::Add) =>
            {
                // The tablist: arrows move and select, as `FriendsTabList`.
                const TABS: [Tab; 4] = [Tab::Online, Tab::All, Tab::Pending, Tab::Blocked];
                let from = TABS
                    .iter()
                    .position(|t| Some(&Button::Tab(*t)) == p.home.focus.as_ref());
                let from = from.unwrap_or(0);
                let to = match key {
                    Key::Left => (from + 3) % 4,
                    Key::Right => (from + 1) % 4,
                    Key::Home => 0,
                    _ => 3,
                };
                p.home.tab = TABS[to];
                p.home.focus = Some(Button::Tab(TABS[to]));
                p.home.profile = None;
                p.home.query = Draft::default();
                p.scroll = 0;
                return None;
            }
            Event::Key(Key::Escape) if p.security.is_none() && !p.pending => {
                p.home.focus = None;
                if p.home.find {
                    p.home.find = false;
                    return None;
                }
                if p.home.profile.take().is_some() || drawer {
                    p.home.drawer = false;
                    p.confirm = None;
                    p.notice = "";
                    return None;
                }
                if p.conversation.is_none() && !p.home.query.body.is_empty() {
                    p.home.query = Draft::default();
                    return None;
                }
            }
            Event::Scroll(d)
                if p.security.is_none() && (drawer || p.home.mouse < side) && !floating =>
            {
                if p.home.mouse < 68 {
                    self.shell.server_y = (self.shell.server_y + d.signum() as i32 * 56).clamp(
                        0,
                        56 * (self.shell.servers.len() as i32 - ((h - 72) / 56).max(1)).max(0),
                    )
                } else {
                    p.home.rail_scroll = (p.home.rail_scroll.min(most)
                        + d.signum() as i32 * rail::ROW_STEP)
                        .clamp(0, most)
                }
                p.hover = None;
                return None;
            }
            Event::Text(_) | Event::Key(_)
                if p.security.is_none()
                    && !p.pending
                    && !matches!(event, Event::Key(Key::Enter | Key::Escape)) =>
            {
                if floating
                    || drawer && !p.home.find
                    || !keys && !p.home.find
                    || p.friends.ask.is_some()
                    || p.friends.menu.is_some()
                {
                    return None;
                }
                if !p.home.find && p.conversation.is_none() && p.home.tab == Tab::Add {
                    let f = &mut p.friends.add;
                    match event {
                        Event::Text(t) if f.body.len() + t.len() <= 128 => {
                            f.insert(&t.replace(['\n', '\r'], " "))
                        }
                        Event::Key(key) => f.edit(key),
                        _ => {}
                    }
                    p.friends.answer = None;
                    p.home.focus = None;
                    return None;
                }
                if p.home.find || p.conversation.is_none() && p.home.tab != Tab::Add {
                    let f = if p.home.find {
                        &mut p.home.recent
                    } else {
                        &mut p.home.query
                    };
                    match event {
                        Event::Text(t) if f.body.len() + t.len() <= 128 => {
                            f.insert(&t.replace(['\n', '\r'], " "))
                        }
                        Event::Key(key) => f.edit(key),
                        _ => {}
                    }
                    if p.home.find {
                        p.home.rail_scroll = 0
                    } else {
                        p.scroll = 0
                    }
                    p.home.focus = None;
                    p.hover = None;
                    return None;
                }
                p.home.focus = None;
            }
            Event::Key(Key::Enter) if p.security.is_none() && p.home.focus.is_none() => {
                if floating || (drawer || !keys) && !p.home.find {
                    return None;
                }
                if p.home.find {
                    p.home.focus = p
                        .recent()
                        .first()
                        .map(|c| Button::Run(Op::Read(c.id.clone(), None)));
                    p.home.find = false;
                    p.home.drawer = false;
                    p.home.recent = Draft::default();
                    p.home.focus.as_ref()?;
                } else if p.conversation.is_none()
                    && matches!(p.home.tab, Tab::All | Tab::Online)
                    && !p.home.query.body.trim().is_empty()
                {
                    // Enter in a typed search opens the first match; a bare
                    // Enter never opens anyone.
                    p.home.focus = p
                        .people()
                        .first()
                        .map(|r| Button::Run(Op::Open(r.user.id.clone())));
                }
            }
            _ => {}
        }
        Some(event)
    }
    /// Leaves for the server side, the open conversation's draft kept for
    /// it. False while a security step holds the panel.
    pub(super) fn leave_direct(&mut self) -> bool {
        let p = &mut self.social;
        if p.security.is_some() {
            return false;
        }
        p.park_dm_draft();
        *p = Panel {
            list: std::mem::take(&mut p.list),
            ringing: std::mem::take(&mut p.ringing),
            parked: std::mem::take(&mut p.parked),
            ..Default::default()
        };
        self.focus.focused = Some(Control::Input);
        true
    }
    pub(super) fn navigate(&mut self, b: &Button) -> bool {
        let p = &mut self.social;
        p.home.focus = None;
        if p.security.is_some() {
            return false;
        }
        p.home.find = false;
        match b {
            Button::Drawer => {
                p.home.drawer = true;
                self.close_side();
                let p = &mut self.social;
                (p.confirm, p.notice, p.hover) = (None, "", None);
                return true;
            }
            Button::Friends => {
                p.home.drawer = false;
                p.home.tab = Tab::Online;
                p.scroll = 0;
            }
            // The lit conversations tile and the header's new conversation
            // both lead to Friends; the second opens everyone with the
            // search ready for a name, as on the web.
            Button::Exit | Button::NewChat => {
                p.home.drawer = false;
                p.home.profile = None;
                p.scroll = 0;
                if *b == Button::NewChat {
                    p.home.tab = Tab::All;
                    p.home.query = Draft::default();
                } else {
                    p.home.tab = Tab::Online;
                }
                if p.conversation.is_some() {
                    return false;
                }
            }
            Button::Server(i) => {
                self.leave_direct();
                self.activate(Control::Server(*i));
                return true;
            }
            Button::HideProfile => p.home.profile = None,
            Button::Profile(id) => p.home.profile = Some(id.clone()),
            Button::Tab(t) => {
                p.friends.menu = None;
                p.home.tab = *t;
                p.home.profile = None;
                p.home.query = Draft::default();
                p.scroll = 0;
            }
            Button::Find => p.home.find = true,
            Button::Input => {
                self.give_field_keys(true);
                let p = &mut self.social;
                (p.confirm, p.notice, p.hover) = (None, "", None);
                return true;
            }
            _ => return false,
        }
        p.confirm = None;
        p.notice = "";
        p.hover = None;
        true
    }
}
