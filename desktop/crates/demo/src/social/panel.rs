//! The column beside the room: friends' activity, or a person's profile as
//! `DmProfilePanel` draws it. Below its breakpoint the profile is a drawer.
//! Row menus and confirmation cards sit above everything else.
use super::*;
use beside::Side;
use friends::{DANGER, button_face, custom, presence};
use home::Tab;
use stellarr_client::social::User;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox};

type Controls = Vec<(Button, Rect, &'static str)>;
/// The confirm dialog: the title at the web's 700 but 16 px, as its 20 px
/// would need taller lines, and the foot buttons, `.foot` at 14 px 550.
fn ask_title() -> Face {
    Face::new(16, 700)
}
fn ask_button() -> Face {
    Face::new(14, 550)
}
/// `--roster-w`, the profile's and the activity column's width.
pub(super) const COLUMN: i32 = 264;
const SCRIM: Color = Color::rgba(0, 0, 0, 140);

impl ChatScene {
    /// Friends keeps activity beside the lists from 1200 px. A conversation
    /// keeps the profile as a track from 1024 px, open by default from 1440.
    pub(super) fn column_open(&self) -> bool {
        let p = &self.social;
        let w = self.geometry.w;
        if p.security.is_some() {
            return false;
        }
        if self.call_has_room() {
            w >= 1024 && self.call_side() == Some(Side::Profile)
        } else if p.conversation.is_some() {
            w >= 1024 && p.friends.wide.unwrap_or(w >= 1440)
        } else {
            w >= 1200
        }
    }
    pub(super) fn drawer_width(&self) -> i32 {
        let w = self.geometry.w as i32;
        if self.phone() {
            (w * 3 / 5).max(232).min(w)
        } else {
            COLUMN
        }
    }
    /// The person in the column or drawer, if one is shown.
    pub(super) fn shown_person(&self) -> Option<&User> {
        let p = &self.social;
        match (&p.home.profile, p.current()) {
            (Some(id), _) => p.user(id),
            (None, Some(c)) if self.profile_width() > 0 || self.floating() => {
                Some(p.user(&c.peer.id).unwrap_or(&c.peer))
            }
            _ => None,
        }
    }
    pub(super) fn overlay_open(&self) -> bool {
        let p = &self.social;
        p.security.is_none()
            && (p.friends.ask.is_some()
                || p.friends.menu.is_some()
                || self.floating()
                || self.chat_drawer())
    }
    fn side_rect(&self) -> Rect {
        let w = self.geometry.w as i32;
        let h = self.geometry.h.saturating_sub(self.voice_inset());
        let width = if self.floating() {
            self.drawer_width()
        } else {
            self.profile_width()
        };
        Rect::new(w - width, 0, width as u32, h)
    }
    /// The profile's action rows: in a conversation the encryption rows
    /// first, as `DmEncryptionRows` sits above the relationship on web.
    fn profile_rows(&self, u: &User) -> Vec<room::Row> {
        let p = &self.social;
        let friend = p.list.friends.iter().any(|f| f.user.id == u.id);
        let blocked = p.list.blocked.iter().any(|b| b.id == u.id);
        let in_dm = p.current().is_some_and(|c| c.peer.id == u.id);
        let mut rows = if in_dm {
            self.encryption_rows()
        } else {
            Vec::new()
        };
        let mut row = |button, label| {
            rows.push(room::Row {
                button,
                label,
                detail: String::new(),
                tone: DIM,
                switch: None,
            })
        };
        if in_dm {
            row(Button::FullProfile, web!("dm.fullProfile"));
        }
        if p.conversation.is_none() && !blocked {
            row(Button::Run(Op::Open(u.id.clone())), web!("common.message"));
        }
        if friend {
            row(
                Button::Ask(Op::Remove(u.id.clone())),
                web!("common.removeFriend"),
            );
        }
        if blocked {
            row(
                Button::Run(Op::Unblock(u.id.clone())),
                web!("common.unblock"),
            );
        } else {
            row(Button::Ask(Op::Block(u.id.clone())), web!("common.block"));
        }
        rows
    }
    /// A short panel shows a smaller face beside the name, so the actions
    /// stay in reach.
    fn compact(&self) -> bool {
        self.side_rect().height < 560
    }
    fn row_height(&self, row: &room::Row) -> i32 {
        if row.detail.is_empty() {
            return 32;
        }
        let w = self.side_rect().width as i32 - 56 - if row.switch.is_some() { 44 } else { 0 };
        20 + 20 + 17 * wrap(&row.detail, 12, w.max(40) as u32).count() as i32
    }
    /// Below the handle: the status, the facts and the first action row.
    fn person_layout(&self, u: &User) -> (i32, i32) {
        let r = self.side_rect();
        let mut y = if self.compact() { 124 } else { 212 };
        if let Some(status) = custom(u) {
            y += 8 + 20 * wrap(status, 13, r.width.saturating_sub(32)).count() as i32;
        }
        let facts = y;
        if self.friends_since(u).is_some() {
            y += 64;
        }
        (facts, y + 12)
    }
    fn friends_since(&self, u: &User) -> Option<String> {
        let since = self
            .social
            .list
            .friends
            .iter()
            .find(|f| f.user.id == u.id)?
            .since
            .as_deref()?;
        stellarr_client::chat_ops::agenda::clock::profile_date(since)
    }
    /// Controls of the column or drawer, close button first.
    pub(super) fn panel_controls(&self, out: &mut Controls) {
        let r = self.side_rect();
        if r.width == 0 {
            return;
        }
        let right = r.x + r.width as i32;
        let Some(u) = self.shown_person() else {
            self.activity_controls(out, r);
            return;
        };
        out.push((Button::HideProfile, Rect::new(right - 40, 10, 32, 32), "x"));
        if let Some(url) = &u.avatar_url {
            let face = if self.compact() { 48 } else { 80 };
            out.push((
                Button::Avatar(url.clone(), u.display_name.clone()),
                Rect::new(r.x + 16, if self.compact() { 64 } else { 72 }, face, face),
                "",
            ));
        }
        let (_, mut y) = self.person_layout(u);
        let bottom = r.y + r.height as i32;
        for row in self.profile_rows(u) {
            let h = self.row_height(&row);
            if y + h <= bottom {
                out.push((
                    row.button,
                    Rect::new(r.x + 8, y, r.width - 16, h as u32),
                    row.label,
                ));
            }
            y += h + 2;
        }
    }
    fn activity(&self) -> Vec<&User> {
        let p = &self.social;
        let mut list: Vec<&User> = p
            .list
            .friends
            .iter()
            .map(|f| &f.user)
            .filter(|u| {
                home::online(u)
                    && u.id != self.shell.me_id
                    && !p.list.blocked.iter().any(|b| b.id == u.id)
            })
            .collect();
        list.sort_by_cached_key(|u| u.display_name.to_lowercase());
        list
    }
    fn activity_controls(&self, out: &mut Controls, r: Rect) {
        let bottom = r.y + r.height as i32;
        for (i, u) in self.activity().into_iter().enumerate() {
            let y = 52 + 12 + 46 * i as i32;
            if y + 44 > bottom {
                break;
            }
            out.push((
                Button::Profile(u.id.clone()),
                Rect::new(r.x + 8, y, r.width - 56, 44),
                "",
            ));
            out.push((
                Button::Run(Op::Open(u.id.clone())),
                Rect::new(r.x + r.width as i32 - 44, y + 6, 32, 32),
                "thread",
            ));
        }
    }
    /// Overlay controls in hit order, with the scrim last. None when nothing
    /// covers the room.
    pub(super) fn overlay_controls(&self) -> Option<Controls> {
        let p = &self.social;
        if !self.overlay_open() {
            return None;
        }
        let w = self.geometry.w;
        let h = self.geometry.h;
        let mut out = Controls::new();
        if let Some(op) = &p.friends.ask {
            let (_, cancel, agree) = self.ask_layout();
            out.push((Button::Dismiss, cancel, web!("common.cancel")));
            out.push((
                Button::Agree,
                agree,
                if matches!(op, Op::Block(_)) {
                    web!("common.block")
                } else {
                    web!("common.remove")
                },
            ));
        } else if let Some(id) = &p.friends.menu {
            let anchor = self
                .social_layer()
                .into_iter()
                .find(|(b, ..)| matches!(b, Button::Menu(m) if m == id))?;
            let items = self.menu_items(id);
            let item = if self.phone() { 44 } else { 32 };
            let height = 8 + item * items.len() as i32;
            let r = anchor.1;
            let below = r.y + r.height as i32 + 4;
            let y = if below + height <= h as i32 - 8 {
                below
            } else {
                (r.y - 4 - height).max(8)
            };
            let x = (r.x + r.width as i32 - 200).max(8);
            for (i, (b, text)) in items.into_iter().enumerate() {
                out.push((
                    b,
                    Rect::new(x + 4, y + 4 + item * i as i32, 192, item as u32),
                    text,
                ));
            }
        } else if self.chat_drawer() {
            self.chat_controls(&mut out);
            if self.side_width() > 0 {
                let (x, _) = self.dm_rail_span();
                let mut rail = Controls::new();
                self.rail_controls(&mut rail);
                rail.retain(|(_, r, _)| r.x >= x);
                out.extend(rail);
            }
            let scrim = self.chat_scrim().into_iter();
            out.extend(scrim.map(|r| (Button::Scrim, r, "")));
            return Some(out);
        } else {
            self.panel_controls(&mut out);
        }
        out.push((Button::Scrim, Rect::new(0, 0, w, h), ""));
        Some(out)
    }
    fn menu_items(&self, id: &str) -> Vec<(Button, &'static str)> {
        let mut items = Vec::new();
        if self.phone() {
            items.push((Button::CallPerson(id.into()), web!("common.call")));
        }
        items.push((
            Button::Ask(Op::Remove(id.into())),
            web!("common.removeFriend"),
        ));
        items.push((Button::Ask(Op::Block(id.into())), web!("common.block")));
        items
    }
    fn ask_layout(&self) -> (Rect, Rect, Rect) {
        let w = self.geometry.w as i32;
        let h = self.geometry.h as i32;
        let cw = (w - 32).min(420);
        let (title, detail) = self.ask_copy();
        let lines = ask_title().line_count(title, (cw - 40) as u32) as i32
            + wrap(detail, 14, (cw - 40) as u32).count() as i32;
        let ch = 20 + lines * 22 + 12 + 56 + 20 + 36 + 20;
        let card = Rect::new((w - cw) / 2, ((h - ch) / 2).max(8), cw as u32, ch as u32);
        let bottom = card.y + ch - 20 - 36;
        let face = ask_button();
        let agree_w = face
            .width(web!("common.block"))
            .max(face.width(web!("common.remove"))) as i32
            + 32;
        let cancel_w = face.width(web!("common.cancel")) as i32 + 32;
        let right = card.x + cw - 20;
        (
            card,
            Rect::new(right - agree_w - 8 - cancel_w, bottom, cancel_w as u32, 36),
            Rect::new(right - agree_w, bottom, agree_w as u32, 36),
        )
    }
    fn ask_copy(&self) -> (&'static str, &'static str) {
        match self.social.friends.ask {
            Some(Op::Block(_)) => (web!("confirm.blockTitle"), web!("confirm.blockDescription")),
            _ => (
                web!("confirm.removeFriendTitle"),
                web!("confirm.removeFriendDescription"),
            ),
        }
    }
    /// The column beside the room, never a drawer.
    pub(super) fn draw_column(&self, s: &mut Surface) {
        if self.profile_width() > 0 {
            self.draw_panel(s, self.side_rect(), &self.social_layer());
        }
    }
    fn draw_panel(&self, s: &mut Surface, r: Rect, controls: &Controls) {
        let right = r.x + r.width as i32;
        s.fill(r, PANEL);
        s.fill(Rect::new(r.x, r.y, 1, r.height), LINE);
        s.fill(Rect::new(r.x, 51, r.width, 1), LINE);
        let person = self.shown_person();
        let (glyph, title) = if person.is_some() {
            ("user", web!("common.profile"))
        } else {
            ("users", web!("friends.activeNow"))
        };
        let tx = if person.is_some() {
            icon(s, glyph, r.x + 16, 17, 18, DIM);
            r.x + 44
        } else {
            r.x + 16
        };
        let y = LineBox::in_head(18, 2250, 0, 52);
        label(s, tx, y, right - 48, title, 18, INK);
        if let Some(u) = person {
            let status_top = if self.compact() {
                self.social_avatar(s, r.x + 16, 64, 48, u);
                label(s, r.x + 76, 66, right - 16, &u.display_name, 20, INK);
                let handle = format!("@{}", u.username);
                label(s, r.x + 76, 93, right - 16, &handle, 13, DIM);
                134
            } else {
                self.social_avatar(s, r.x + 16, 72, 80, u);
                label(s, r.x + 16, 164, right - 16, &u.display_name, 20, INK);
                let handle = format!("@{}", u.username);
                label(s, r.x + 16, 193, right - 16, &handle, 13, DIM);
                222
            };
            if let Some(status) = custom(u) {
                for (i, line) in wrap(status, 13, r.width.saturating_sub(32)).enumerate() {
                    draw(s, r.x + 16, status_top + 20 * i as i32, line, 13, BODY);
                }
            }
            let (facts, rows) = self.person_layout(u);
            if let Some(date) = self.friends_since(u) {
                s.fill(Rect::new(r.x + 16, facts + 4, r.width - 32, 1), LINE);
                draw(s, r.x + 16, facts + 21, web!("dm.friendsSince"), 12, DIM);
                label(s, r.x + 16, facts + 39, right - 16, &date, 13, INK);
            }
            s.fill(Rect::new(r.x + 16, rows - 8, r.width - 32, 1), LINE);
        } else if self.activity().is_empty() {
            for (i, line) in wrap(
                web!("friends.activityEmpty"),
                13,
                r.width.saturating_sub(32),
            )
            .enumerate()
            {
                draw(s, r.x + 16, 69 + i as i32 * 20, line, 13, DIM);
            }
        }
        for (b, cr, t) in controls {
            if cr.x >= r.x && cr.x < right {
                self.draw_profile_row(s, b, *cr, t);
            }
        }
    }
    fn draw_profile_row(&self, s: &mut Surface, b: &Button, r: Rect, t: &str) {
        let p = &self.social;
        let hot = p.hover.as_ref() == Some(b) || p.home.focus.as_ref() == Some(b);
        let focus = p.home.focus.as_ref() == Some(b);
        match b {
            Button::HideProfile => {
                if hot {
                    s.rounded(r, 8, OVER)
                }
                icon(s, "x", r.x + 8, r.y + 8, 17, if hot { INK } else { BODY });
            }
            Button::Avatar(..) => {
                if hot {
                    s.border(r, 40, 2, LILAC)
                }
            }
            Button::Profile(id) => {
                let Some(u) = self.social.user(id) else {
                    return;
                };
                let lit = hot
                    || p.hover
                        .as_ref()
                        .is_some_and(|h| matches!(h, Button::Run(Op::Open(o)) if o == id));
                let row = Rect::new(r.x, r.y, r.width + 48, 44);
                if lit {
                    s.rounded(row, 8, OVER)
                }
                if focus {
                    s.border(row, 8, 1, LILAC)
                }
                self.social_avatar(s, r.x + 8, r.y + 6, 32, u);
                view::label_face(
                    s,
                    r.x + 52,
                    r.y + 4,
                    r.x + r.width as i32,
                    &u.display_name,
                    Face::new(14, 500),
                    INK,
                );
                label(
                    s,
                    r.x + 52,
                    r.y + 24,
                    r.x + r.width as i32,
                    custom(u).unwrap_or(presence(u)),
                    12,
                    DIM,
                );
            }
            Button::Run(Op::Open(_)) if t == "thread" => {
                if hot {
                    s.rounded(r, 8, LINE)
                }
                icon(
                    s,
                    "thread",
                    r.x + 8,
                    r.y + 8,
                    16,
                    if hot { INK } else { DIM },
                );
            }
            _ => {
                let row = self.shown_person().and_then(|u| {
                    self.profile_rows(u)
                        .into_iter()
                        .find(|row| &row.button == b)
                });
                let danger = matches!(b, Button::Ask(Op::Block(_)));
                if hot {
                    s.rounded(
                        r,
                        8,
                        if danger {
                            Color::rgba(229, 72, 77, 40)
                        } else {
                            OVER
                        },
                    )
                }
                if focus {
                    s.border(r, 8, 1, LILAC)
                }
                let glyph = match b {
                    Button::Ask(Op::Remove(_)) => "userMinus",
                    Button::FullProfile => "user",
                    Button::Run(Op::Open(_)) => "thread",
                    Button::Run(Op::Safety(_) | Op::Review(..)) => "key",
                    Button::History => "history",
                    Button::Run(Op::Prepare) => "lock",
                    Button::Disable if row.as_ref().is_some_and(|r| r.switch.is_some()) => "lock",
                    Button::Disable => "unlock",
                    _ => "ban",
                };
                let ink = match (danger, hot) {
                    (true, true) => RED,
                    (_, true) => INK,
                    _ => BODY,
                };
                let right = r.x + r.width as i32 - 8;
                let Some(row) = row.filter(|row| !row.detail.is_empty()) else {
                    icon(s, glyph, r.x + 8, r.y + 8, 16, if hot { ink } else { DIM });
                    label(s, r.x + 32, r.y + centred(13, r.height), right, t, 13, ink);
                    return;
                };
                icon(s, glyph, r.x + 8, r.y + 10, 16, if hot { ink } else { DIM });
                let end = right - if row.switch.is_some() { 44 } else { 0 };
                // `.pp-row.two .pp-row-label` is 500.
                view::label_face(s, r.x + 32, r.y + 10, end, t, Face::new(13, 500), ink);
                let w = (end - r.x - 32).max(40) as u32;
                for (i, line) in wrap(&row.detail, 12, w).enumerate() {
                    draw(s, r.x + 32, r.y + 31 + 17 * i as i32, line, 12, row.tone);
                }
                if let Some(on) = row.switch {
                    // `Switch` from the primitives: a 36 by 20 track.
                    let track = Rect::new(right - 36, r.y + 10, 36, 20);
                    s.rounded(track, 10, if on { BRAND } else { LINE });
                    let knob = if on { track.x + 18 } else { track.x + 2 };
                    s.rounded(Rect::new(knob, track.y + 2, 16, 16), 8, INK);
                }
            }
        }
    }
    /// Scrim, drawer, menu and confirmation card, above the room.
    pub(super) fn draw_overlays(&self, s: &mut Surface) {
        let p = &self.social;
        let Some(controls) = self.overlay_controls() else {
            return;
        };
        let h = self.geometry.h.saturating_sub(self.voice_inset());
        if p.friends.ask.is_none() && self.chat_drawer() {
            return;
        }
        if p.friends.ask.is_some() || self.floating() {
            s.fill(Rect::new(0, 0, self.geometry.w, h), SCRIM);
        }
        if p.friends.ask.is_none() && p.friends.menu.is_none() {
            self.draw_panel(s, self.side_rect(), &controls);
            return;
        }
        if let Some(op) = &p.friends.ask {
            let (card, ..) = self.ask_layout();
            s.rounded(card, 12, OVER);
            s.border(card, 12, 1, LINE);
            let (title, detail) = self.ask_copy();
            let (x, end) = (card.x + 20, card.x + card.width as i32 - 20);
            let mut y = card.y + 20;
            let head = ask_title();
            for line in head.wrap(title, (end - x) as u32) {
                head.draw(s, x, y + 1, line, INK);
                y += 22;
            }
            for line in wrap(detail, 14, (end - x) as u32) {
                draw(s, x, y + 2, line, 14, BODY);
                y += 22;
            }
            y += 12;
            let subject = Rect::new(x, y, (end - x) as u32, 56);
            s.rounded(subject, 8, FIELD);
            let (Op::Block(id) | Op::Remove(id)) = op else {
                return;
            };
            if let Some(u) = p.user(id) {
                view::avatar(self, s, x + 12, y + 12, 32, &u.id, None);
                let name = Face::new(14, 600);
                view::label_face(s, x + 56, y + 8, end - 12, &u.display_name, name, INK);
                label(
                    s,
                    x + 56,
                    y + 29,
                    end - 12,
                    &format!("@{}", u.username),
                    13,
                    DIM,
                );
            }
        } else if let Some((_, first, _)) = controls.first() {
            let items = controls.len() as i32 - 1;
            let item = first.height as i32;
            let menu = Rect::new(first.x - 4, first.y - 4, 200, (8 + item * items) as u32);
            s.rounded(menu, 10, OVER);
            s.border(menu, 10, 1, LINE);
        }
        for (b, r, t) in &controls {
            let hot = p.hover.as_ref() == Some(b) || p.home.focus.as_ref() == Some(b);
            match b {
                Button::Scrim => {}
                Button::Agree => button_face(s, *r, t, DANGER, hot, ask_button()),
                Button::Dismiss => button_face(s, *r, t, OVER, hot, ask_button()),
                _ => {
                    let danger = matches!(b, Button::Ask(Op::Block(_)));
                    if hot {
                        s.rounded(
                            *r,
                            6,
                            if danger {
                                Color::rgba(229, 72, 77, 40)
                            } else {
                                LINE
                            },
                        )
                    }
                    let ink = if danger && hot {
                        RED
                    } else if hot {
                        INK
                    } else {
                        BODY
                    };
                    let mut x = r.x + 8;
                    if matches!(b, Button::CallPerson(_)) {
                        icon(s, "phone", x, r.y + (r.height as i32 - 15) / 2, 15, ink);
                        x += 23;
                    }
                    label(
                        s,
                        x,
                        r.y + centred(13, r.height),
                        r.x + r.width as i32 - 8,
                        t,
                        13,
                        ink,
                    );
                }
            }
        }
    }
    /// Actions of the Friends room, its column and overlays. True when handled.
    /// A row in the friends lists, or "Pełny profil" in a conversation's
    /// profile, opens the person's card beside it, as web's `MiniProfile`.
    /// Focus stays on the row for when the card closes.
    pub(super) fn open_person_card(&mut self, b: &Button) -> bool {
        let p = &self.social;
        let id = match b {
            Button::Profile(id) if p.conversation.is_none() => id,
            Button::FullProfile => match p.current() {
                Some(c) => &c.peer.id,
                None => return true,
            },
            _ => return false,
        };
        let Some(u) = p.user(id) else { return true };
        let person = stellarr_client::Member {
            username: u.username.clone(),
            id: u.id.clone(),
            display_name: u.display_name.clone(),
            presence: u.presence.clone(),
            avatar_url: u.avatar_url.clone(),
            banner_url: None,
            custom_status: u.custom_status.clone(),
            pronouns: u.pronouns.clone(),
            bio: u.bio.clone(),
        };
        // The same person can be listed twice, in a tab and in the activity
        // column; the card hangs off the one that was pressed.
        let matches: Vec<Rect> = self
            .social_buttons()
            .into_iter()
            .filter(|(c, ..)| c == b)
            .map(|(_, r, _)| r)
            .collect();
        let pointer = self.pointer;
        let anchor = matches
            .iter()
            .find(|r| pointer.is_some_and(|(x, y)| r.contains(x, y)))
            .or(matches.first())
            .copied();
        if let Some(anchor) = anchor {
            self.social.hover = None;
            self.social.friends.menu = None;
            self.show_person(person, anchor);
        }
        true
    }
    pub(super) fn friends_nav(&mut self, b: &Button) -> bool {
        let w = self.geometry.w;
        let wide = self.profile_width() > 0;
        let in_dm = self.social.conversation.is_some();
        let beside = self.call_has_room() && self.social.friends.ask.is_none();
        let p = &mut self.social;
        match b {
            Button::Menu(id) => {
                p.friends.menu = if p.friends.menu.as_ref() == Some(id) {
                    None
                } else {
                    Some(id.clone())
                };
            }
            Button::Ask(op) => {
                p.friends.menu = None;
                p.friends.ask = Some(op.clone());
            }
            Button::Chat => {
                p.home.drawer = false;
                self.toggle_side(Side::Chat);
                self.social.hover = None;
                return true;
            }
            Button::HideChat => {
                self.close_side();
                self.social.hover = None;
                return true;
            }
            Button::Who | Button::HideProfile if beside => {
                self.toggle_side(Side::Profile);
                self.social.hover = None;
                return true;
            }
            Button::Scrim if beside => {
                self.close_side();
                self.social.hover = None;
                return true;
            }
            Button::Dismiss | Button::Scrim => {
                if p.friends.ask.take().is_none() && p.friends.menu.take().is_none() {
                    p.home.profile = None;
                }
            }
            Button::ClearSearch => {
                p.home.query = Draft::default();
                p.scroll = 0;
            }
            Button::Invite => {
                p.home.tab = Tab::Add;
                p.home.profile = None;
                p.scroll = 0;
            }
            Button::HideProfile if in_dm && wide => p.friends.wide = Some(false),
            Button::Profile(_) | Button::Who if in_dm && w >= 1024 => {
                p.friends.wide = Some(!p.friends.wide.unwrap_or(w >= 1440));
            }
            Button::Profile(_) | Button::Who if in_dm => {
                p.home.profile = match (&p.home.profile, p.current()) {
                    (Some(_), _) => None,
                    (None, c) => c.map(|c| c.peer.id.clone()),
                };
            }
            _ => return false,
        }
        p.hover = None;
        true
    }
    /// After a list refresh, drop menus, questions, profiles and focus whose
    /// subject left the lists.
    pub(super) fn friends_synced(&mut self) {
        let p = &mut self.social;
        let friend = |id: &str| p.list.friends.iter().any(|f| f.user.id == id);
        if p.friends.menu.as_deref().is_some_and(|id| !friend(id)) {
            p.friends.menu = None;
        }
        let alive = match &p.friends.ask {
            Some(Op::Remove(id)) => friend(id),
            Some(Op::Block(id)) => {
                p.user(id).is_some() && !p.list.blocked.iter().any(|u| &u.id == id)
            }
            _ => true,
        };
        if !alive {
            p.friends.ask = None;
        }
        if p.home
            .profile
            .as_deref()
            .is_some_and(|id| p.user(id).is_none())
        {
            p.home.profile = None;
        }
        if let Some(focus) = self.social.home.focus.clone()
            && !self.social_buttons().iter().any(|(b, ..)| *b == focus)
        {
            self.social.home.focus = None;
        }
    }
}
