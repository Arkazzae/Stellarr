use super::*;
use stellarr_client::social::User;
use stellarr_ui::icons::draw as icon;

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
    query: Draft,
    recent: Draft,
    rail_scroll: i32,
    mouse: i32,
}
type Controls = Vec<(Button, Rect, &'static str)>;
pub(super) struct Row<'a> {
    user: &'a User,
    actions: Vec<(&'static str, Op)>,
}
fn online(u: &User) -> bool {
    !matches!(u.presence.as_str(), "offline" | "" | "invisible")
}
fn status(u: &User) -> &str {
    u.custom_status
        .as_deref()
        .filter(|v| !v.is_empty())
        .unwrap_or(match u.presence.as_str() {
            "online" => tr!("Dostępny", "Available", "Verfügbar"),
            "idle" => web!("account.presence.idleLabel"),
            "dnd" => web!("account.presence.dndLabel"),
            _ => "Offline",
        })
}
fn contains(u: &User, q: &str) -> bool {
    q.is_empty()
        || u.username.to_lowercase().contains(q)
        || u.display_name.to_lowercase().contains(q)
}
impl Panel {
    fn user(&self, id: &str) -> Option<&User> {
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
                for u in self
                    .list
                    .friends
                    .iter()
                    .map(|f| &f.user)
                    .filter(|u| self.home.tab == Tab::All || online(u))
                {
                    rows.push(Row {
                        user: u,
                        actions: vec![("send", Op::Open(u.id.clone()))],
                    });
                }
            }
            Tab::Pending => {
                for r in &self.list.requests {
                    let incoming = r.direction == "incoming";
                    let mut actions = vec![];
                    if incoming {
                        actions.push(("check", Op::Accept(r.id.clone())))
                    }
                    actions.push(("x", Op::Dismiss(r.id.clone())));
                    rows.push(Row {
                        user: &r.user,
                        actions,
                    });
                }
            }
            Tab::Blocked => {
                for u in &self.list.blocked {
                    rows.push(Row {
                        user: u,
                        actions: vec![("unlock", Op::Unblock(u.id.clone()))],
                    })
                }
            }
            Tab::Add => {}
        }
        rows.retain(|r| contains(r.user, &q));
        if matches!(self.home.tab, Tab::All | Tab::Online) {
            rows.sort_by_cached_key(|r| r.user.display_name.to_lowercase())
        }
        rows
    }
    fn badge(&self) -> usize {
        self.list
            .requests
            .iter()
            .filter(|r| r.direction == "incoming")
            .count()
    }
    fn selected(&self) -> Option<&User> {
        self.home
            .profile
            .as_ref()
            .and_then(|id| self.user(id))
            .or_else(|| {
                self.current()
                    .map(|c| self.user(&c.peer.id).unwrap_or(&c.peer))
            })
    }
}
fn badge(s: &mut Surface, right: i32, y: i32, n: u64) {
    if n == 0 {
        return;
    }
    let t = if n > 99 { "99+".into() } else { n.to_string() };
    let w = width(&t, 12).max(10) + 10;
    s.rounded(Rect::new(right - w as i32, y, w, 20), 10, BRAND);
    draw(s, right - w as i32 + 5, y + 2, &t, 12, ON_BRAND);
}
impl ChatScene {
    pub(super) fn side_width(&self) -> i32 {
        if self.geometry.w >= 792 && self.social.security.is_none() {
            SIDE
        } else {
            0
        }
    }
    pub(super) fn profile_width(&self) -> i32 {
        if self.geometry.w >= 1110 && self.social.security.is_none() {
            260
        } else {
            0
        }
    }
    fn rail_only(&self) -> bool {
        let p = &self.social;
        self.side_width() == 0 && p.home.drawer
    }
    fn floating(&self) -> bool {
        self.profile_width() == 0 && self.social.home.profile.is_some()
    }
    fn social_avatar(&self, s: &mut Surface, x: i32, y: i32, size: u32, u: &User) {
        view::avatar(self, s, x, y, size, &u.id, None);
        let x = x + size as i32 - 12;
        let y = y + size as i32 - 12;
        let color = match u.presence.as_str() {
            "online" => MINT,
            "idle" => rgb(255, 195, 86),
            "dnd" => RED,
            _ => DIM,
        };
        s.rounded(Rect::new(x, y, 14, 14), 7, PANEL);
        s.rounded(Rect::new(x + 2, y + 2, 10, 10), 5, color);
    }
    fn person_row(&self, s: &mut Surface, r: Rect, u: &User, detail: &str) {
        self.social_avatar(s, r.x + 6, r.y + 6, 32, u);
        let right = r.x + r.width as i32 - 5;
        label(s, r.x + 49, r.y + 3, right, &u.display_name, 14, INK);
        label(s, r.x + 49, r.y + 23, right, detail, 12, DIM);
    }
    fn rail_controls(&self, out: &mut Controls) {
        let p = &self.social;
        let h = self.geometry.h.saturating_sub(self.voice_inset()) as i32;
        out.push((Button::Exit, Rect::new(10, 10, 46, 46), "home"));
        for i in 0..self.shell.servers.len() {
            let y = 72 + 56 * i as i32 - self.shell.server_y;
            if y >= 66 && y + 46 < h {
                out.push((Button::Server(i), Rect::new(10, y, 46, 46), ""))
            }
        }
        out.push((
            if p.conversation.is_some() {
                Button::Run(Op::Refresh)
            } else {
                Button::Friends
            },
            Rect::new(78, 10, 228, 38),
            "users",
        ));
        out.push((Button::Find, Rect::new(78, 64, 228, 32), ""));
        for (i, c) in p.recent().iter().enumerate() {
            let y = 132 + 46 * i as i32 - p.home.rail_scroll;
            if y >= 130 && y + 44 <= h - 54 {
                out.push((
                    Button::Run(Op::Read(c.id.clone(), None)),
                    Rect::new(78, y, 228, 44),
                    "",
                ))
            }
        }
        if p.conversation.is_none() {
            out.push((
                Button::Renew,
                Rect::new(78, h - 45, 135, 34),
                tr!("Kopia E2EE", "E2EE backup", "E2EE-Sicherung"),
            ))
        }
        out.push((
            Button::ExitRail,
            Rect::new(268, h - 45, 38, 34),
            "arrowLeft",
        ));
    }
    fn profile_controls(&self, out: &mut Controls) {
        let p = &self.social;
        let right = self.geometry.w as i32;
        if p.home.profile.is_some() {
            out.push((Button::HideProfile, Rect::new(right - 47, 10, 34, 34), "x"))
        }
        if let Some(u) = p.selected() {
            if let Some(url) = &u.avatar_url {
                out.push((
                    Button::Avatar(url.clone(), u.display_name.clone()),
                    Rect::new(if self.floating() { 20 } else { right - 240 }, 38, 78, 78),
                    "",
                ))
            }
            let x = if self.floating() { 18 } else { right - 244 };
            let y = (self.geometry.h.saturating_sub(self.voice_inset()) as i32 - 56).min(388);
            if p.list.friends.iter().any(|f| f.user.id == u.id) {
                out.push((
                    Button::Run(Op::Remove(u.id.clone())),
                    Rect::new(x, y, 112, 32),
                    tr!("Usuń znaj.", "Unfriend", "Entfernen"),
                ));
            }
            let blocked = p.list.blocked.iter().any(|b| b.id == u.id);
            out.push((
                Button::Run(if blocked {
                    Op::Unblock(u.id.clone())
                } else {
                    Op::Block(u.id.clone())
                }),
                Rect::new(x + 120, y, 100, 32),
                if blocked {
                    web!("common.unblock")
                } else {
                    tr!("Blokuj", "Block", "Sperren")
                },
            ));
        }
    }
    pub(super) fn home_controls(&self, out: &mut Controls) -> bool {
        let p = &self.social;
        let BoxArea {
            x,
            width: w,
            end,
            bottom,
        } = self.social_area();
        if self.floating() {
            out.clear();
            self.profile_controls(out);
            return true;
        }
        if self.rail_only() {
            out.clear();
            self.rail_controls(out);
            return true;
        }
        if self.side_width() > 0 {
            self.rail_controls(out)
        }
        if self.profile_width() > 0 {
            self.profile_controls(out)
        }
        if let Some(c) = p.current() {
            if self.side_width() == 0 {
                out[0] = (Button::Drawer, Rect::new(x, 14, 35, 34), "sidebar");
                out.push((Button::Back, Rect::new(x + 38, 14, 34, 34), "arrowLeft"))
            }
            if self.profile_width() == 0 {
                out.push((
                    Button::Profile(c.peer.id.clone()),
                    Rect::new(end - 76, 14, 34, 34),
                    "user",
                ));
                out[1] = (Button::Refresh, Rect::new(end - 38, 14, 38, 34), "refresh")
            }
            return false;
        }
        out.drain(0..2);
        if self.side_width() == 0 {
            out.push((Button::Drawer, Rect::new(x, 10, 34, 34), "sidebar"));
            out.push((Button::Back, Rect::new(end - 34, 10, 34, 34), "x"));
            out.push((Button::Renew, Rect::new(end - 112, 10, 34, 34), "key"))
        }
        out.push((
            Button::Refresh,
            Rect::new(
                end - if self.side_width() == 0 { 73 } else { 34 },
                10,
                34,
                34,
            ),
            "refresh",
        ));
        let small = w < 510;
        let mut left = x;
        for (tab, name, short, size) in [
            (Tab::Online, "Online", "Online", 80),
            (Tab::All, web!("friends.tabAll"), web!("friends.tabAll"), 86),
            (Tab::Pending, web!("friends.tabPending"), "clock", 112),
            (Tab::Blocked, web!("friends.tabBlocked"), "ban", 114),
            (Tab::Add, web!("friends.addFriend"), "userAdd", 148),
        ] {
            let size = if small {
                if tab == Tab::All {
                    72
                } else if tab == Tab::Online {
                    61
                } else {
                    ((w - 148) / 3).min(68)
                }
            } else {
                size * w.min(640) / 560
            };
            out.push((
                Button::Tab(tab),
                Rect::new(left, 58, size, 32),
                if small { short } else { name },
            ));
            left += size as i32 + 4;
        }
        if p.home.tab == Tab::Add {
            out.push((Button::Input, Rect::new(x, 148, w - 94, 40), ""));
            out.push((
                Button::Submit,
                Rect::new(end - 88, 148, 88, 40),
                web!("invite.button"),
            ));
        } else {
            out.push((Button::Input, Rect::new(x, 102, w, 32), ""));
            for (i, row) in p.people().into_iter().enumerate() {
                let y = 162 + 52 * i as i32 - p.scroll;
                if y < 155 || y + 44 > bottom + 47 {
                    continue;
                }
                let mut right = end;
                for (name, op) in row.actions {
                    right -= 40;
                    out.push((Button::Run(op), Rect::new(right, y + 5, 34, 34), name))
                }
                out.push((
                    Button::Profile(row.user.id.clone()),
                    Rect::new(x, y, (right - x) as u32, 44),
                    "",
                ));
            }
        }
        true
    }
}
impl ChatScene {
    pub(super) fn nav_button(&self, s: &mut Surface, b: &Button, r: Rect, t: &str) -> bool {
        let p = &self.social;
        if p.security.is_some() {
            return false;
        }
        if matches!(b, Button::Avatar(..)) {
            if p.hover.as_ref() == Some(b) || p.home.focus.as_ref() == Some(b) {
                s.border(r, 39, 2, LILAC)
            }
            return true;
        }
        let nav = self.rail_only()
            || self.floating()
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
                    r.y + 12,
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
                let y = r.y + if search { 6 } else { 10 };
                let focused = p.home.find == (*b == Button::Find);
                let at = width(&field.body[..field.caret], 14) as i32;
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
                            14,
                            DIM,
                        )
                    } else {
                        draw(s, start, y, &field.body, 14, INK)
                    }
                    if focused {
                        s.fill(Rect::new(start + at, y, 1, 19), LILAC)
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
                    self.person_row(s, r, u, detail);
                    s.fill(Rect::new(r.x, r.y + 47, r.width, 1), LINE);
                }
            }
            _ if t == "users" => {
                icon(s, "users", r.x + 10, r.y + 9, 20, color);
                draw(s, r.x + 42, r.y + 8, web!("friends.title"), 15, INK);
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
                    r.y + (r.height as i32 - 18) / 2,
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
        let BoxArea { x, end, bottom, .. } = self.social_area();
        let h = self.geometry.h.saturating_sub(self.voice_inset());
        let right = self.geometry.w as i32;
        if !self.floating() && (self.side_width() > 0 || self.rail_only()) {
            s.fill(Rect::new(0, 0, 68, h), CANVAS);
            s.fill(Rect::new(68, 0, 248, h), PANEL);
            draw(
                s,
                84,
                108,
                tr!("OSTATNIE ROZMOWY", "RECENT CHATS", "LETZTE CHATS"),
                11,
                DIM,
            );
            if p.recent().is_empty() {
                draw(
                    s,
                    84,
                    144,
                    tr!("Brak rozmów", "No chats", "Keine Chats"),
                    13,
                    DIM,
                )
            }
        }
        if !self.rail_only() && (self.profile_width() > 0 || self.floating()) {
            let x = if self.floating() { 0 } else { right - 260 };
            s.fill(Rect::new(x, 0, (right - x) as u32, h), PANEL);
            if let Some(u) = p.selected() {
                s.fill(Rect::new(x, 0, (right - x) as u32, 85), SOFT);
                self.social_avatar(s, x + 20, 38, 78, u);
                let x = x + 18;
                label(s, x, 124, right - 12, &u.display_name, 18, INK);
                label(s, x, 150, right - 12, &format!("@{}", u.username), 13, DIM);
                let max = (h as i32 - 66).min(386);
                s.with_clip(
                    Rect::new(x, 174, (right - x - 12) as u32, (max - 174).max(0) as u32),
                    |s| {
                        let mut y = 174;
                        for text in [Some(status(u)), u.pronouns.as_deref(), u.bio.as_deref()]
                            .into_iter()
                            .flatten()
                        {
                            for line in wrap(text, 14, (right - x - 20) as u32) {
                                draw(s, x, y, line, 14, BODY);
                                y += 20
                            }
                            y += 8;
                        }
                    },
                )
            } else {
                draw(s, x + 16, 20, web!("friends.activeNow"), 17, INK);
                let mut y = 68;
                for u in p.list.friends.iter().map(|f| &f.user).filter(|u| online(u)) {
                    if y + 44 > h as i32 {
                        break;
                    }
                    self.person_row(s, Rect::new(x + 10, y, 239, 44), u, status(u));
                    y += 50;
                }
                if y == 68 {
                    draw(
                        s,
                        x + 16,
                        74,
                        tr!(
                            "Nikt nie jest teraz online.",
                            "Nobody is online right now.",
                            "Niemand ist gerade online."
                        ),
                        13,
                        DIM,
                    )
                }
            }
        }
        if p.conversation.is_some() && !self.floating() && !self.rail_only() {
            return false;
        }
        if !self.floating() && !self.rail_only() {
            let left = x + if self.side_width() == 0 { 43 } else { 6 };
            icon(s, "users", left, 16, 20, LILAC);
            label(s, left + 29, 14, end - 115, web!("friends.title"), 17, INK);
            badge(
                s,
                end - if self.side_width() == 0 { 120 } else { 52 },
                17,
                p.badge() as u64,
            );
            if p.home.tab == Tab::Add {
                label(
                    s,
                    x,
                    107,
                    end,
                    tr!(
                        "Wpisz nazwę użytkownika, aby wysłać zaproszenie.",
                        "Enter a username to send a request.",
                        "Für eine Anfrage Benutzernamen eingeben."
                    ),
                    14,
                    BODY,
                );
            } else {
                let count = p.people().len();
                let title = match p.home.tab {
                    Tab::Pending => tr!("ZAPROSZENIA", "REQUESTS", "ANFRAGEN"),
                    Tab::Blocked => tr!("ZABLOKOWANI", "BLOCKED", "BLOCKIERT"),
                    Tab::All => tr!("WSZYSCY", "ALL", "ALLE"),
                    _ => "ONLINE",
                };
                draw(s, x + 2, 142, &format!("{title}  ·  {count}"), 11, DIM);
                if count == 0 && !p.pending {
                    let mid = (bottom / 2 + 68).max(164);
                    if bottom > 340 {
                        use stellarr_client::social::Moment;
                        let art = if !p.home.query.body.is_empty() {
                            Moment::Search
                        } else {
                            match p.home.tab {
                                Tab::Pending => Moment::Pending,
                                Tab::Blocked => Moment::Blocked,
                                Tab::Online if !p.list.friends.is_empty() => Moment::Offline,
                                _ => Moment::Invite,
                            }
                        };
                        let (w, h, pixels) = art.rgba();
                        s.bitmap(
                            Rect::new((x + end) / 2 - 52, mid - 110, 104, 104),
                            w,
                            h,
                            pixels,
                            false,
                        );
                    }
                    let msg = if !p.home.query.body.is_empty() {
                        tr!(
                            "Brak wyników wyszukiwania",
                            "No search results",
                            "Keine Suchergebnisse"
                        )
                    } else {
                        match p.home.tab {
                            Tab::Pending => tr!(
                                "Brak oczekujących zaproszeń",
                                "No pending requests",
                                "Keine offenen Anfragen"
                            ),
                            Tab::Blocked => tr!(
                                "Nie masz zablokowanych osób",
                                "Nobody blocked",
                                "Niemand blockiert"
                            ),
                            Tab::Online if !p.list.friends.is_empty() => tr!(
                                "Znajomi są teraz offline",
                                "Your friends are offline",
                                "Deine Freunde sind offline"
                            ),
                            _ => tr!(
                                "Zaproś znajomych, aby zacząć",
                                "Invite friends to get started",
                                "Lade zuerst Freunde ein"
                            ),
                        }
                    };
                    draw(
                        s,
                        ((x + end - width(msg, 15) as i32) / 2).max(x),
                        mid,
                        msg,
                        15,
                        BODY,
                    );
                }
            }
        }
        for (b, r, t) in self.social_buttons() {
            self.nav_button(s, &b, r, t);
        }
        let msg = if p.pending {
            tr!("Łączenie…", "Connecting…", "Verbinde…")
        } else {
            p.notice
        };
        if !msg.is_empty() {
            let x = if self.floating() || self.rail_only() {
                10
            } else {
                x
            };
            label(s, x, h as i32 - 23, right - 10, msg, 13, LILAC)
        }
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
        let p = &mut self.social;
        match event {
            Event::Move(x, _) => {
                p.home.mouse = x;
                p.home.focus = None;
            }
            Event::Tab { reverse } if !controls.is_empty() => {
                let i = controls
                    .iter()
                    .position(|(b, ..)| Some(b) == p.home.focus.as_ref());
                let n = controls.len();
                let next = if reverse {
                    (i.unwrap_or(0) + n - 1) % n
                } else {
                    i.map_or(0, |i| (i + 1) % n)
                };
                let b = controls[next].0.clone();
                p.home.find = b == Button::Find;
                p.home.focus = Some(b);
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
                    p.home.rail_scroll = (p.home.rail_scroll + d.signum() as i32 * 46).clamp(
                        0,
                        46 * (p.recent().len() as i32 - ((h - 186) / 46).max(1)).max(0),
                    )
                }
                p.hover = None;
                return None;
            }
            Event::Text(_) | Event::Key(_)
                if p.security.is_none()
                    && !p.pending
                    && !matches!(event, Event::Key(Key::Enter | Key::Escape)) =>
            {
                if floating || drawer && !p.home.find {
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
                if floating || drawer && !p.home.find {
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
                } else if p.conversation.is_none() && matches!(p.home.tab, Tab::All | Tab::Online) {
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
    pub(super) fn navigate(&mut self, b: &Button) -> bool {
        let p = &mut self.social;
        p.home.focus = None;
        if p.security.is_some() {
            return false;
        }
        if matches!(
            b,
            Button::Server(_)
                | Button::Exit
                | Button::ExitRail
                | Button::Run(Op::Read(_, None) | Op::Refresh | Op::Remove(_) | Op::Block(_))
        ) && p.conversation.is_some()
            && (!p.field.body.is_empty() || !p.files.is_empty())
        {
            p.notice = tr!(
                "Najpierw wyczyść szkic.",
                "Clear the draft first.",
                "Erst den Entwurf löschen."
            );
            return true;
        }
        p.home.find = false;
        match b {
            Button::Drawer => p.home.drawer = true,
            Button::Friends => {
                p.home.drawer = false;
                p.home.tab = Tab::Online;
                p.scroll = 0;
            }
            Button::ExitRail if p.home.drawer => p.home.drawer = false,
            Button::Exit | Button::ExitRail | Button::Server(_) => {
                let unread = p.unread;
                *p = Panel {
                    unread,
                    list: std::mem::take(&mut p.list),
                    ringing: std::mem::take(&mut p.ringing),
                    ..Default::default()
                };
                self.focus.focused = Some(Control::Input);
                if let Button::Server(i) = b {
                    self.activate(Control::Server(*i));
                    return true;
                }
            }
            Button::HideProfile => p.home.profile = None,
            Button::Profile(id) => p.home.profile = Some(id.clone()),
            Button::Tab(t) => {
                p.home.tab = *t;
                p.home.profile = None;
                p.home.query = Draft::default();
                p.scroll = 0;
            }
            Button::Find => p.home.find = true,
            Button::Input => {}
            _ => return false,
        }
        p.confirm = None;
        p.notice = "";
        p.hover = None;
        true
    }
}
