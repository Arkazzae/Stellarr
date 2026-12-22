//! The column beside the room: a person's profile as `DmProfilePanel` draws
//! it, or on Friends who is around (`friends/nearby.rs`). Below its
//! breakpoint the profile is a drawer, as the rail is. Row menus and
//! confirmation cards sit above everything else.
use super::*;
use beside::Side;
use home::Tab;
use stellarr_client::social::User;

type Controls = Vec<(Button, Rect, &'static str)>;
/// `--roster-w`, the profile's and the activity column's width.
pub(super) const COLUMN: i32 = 264;
/// A person of the messages side as a card shows them.
pub(super) fn person_of(u: &User) -> stellarr_client::Member {
    stellarr_client::Member {
        username: u.username.clone(),
        id: u.id.clone(),
        display_name: u.display_name.clone(),
        presence: u.presence.clone(),
        avatar_url: u.avatar_url.clone(),
        banner_url: u.banner_url.clone(),
        custom_status: u.custom_status.clone(),
        pronouns: u.pronouns.clone(),
        bio: u.bio.clone(),
    }
}
impl ChatScene {
    /// Friends keeps activity beside the lists from 1200 px. A conversation
    /// keeps the profile as a track from 1024 px, open by default from 1440.
    pub(super) fn column_open(&self) -> bool {
        let p = &self.social;
        let w = self.geometry.w;
        if self.cinema_here() {
            return false;
        }
        if self.call_has_room() {
            w >= 1024 && self.call_side() == Some(Side::Profile)
        } else if p.conversation.is_some() {
            w >= 1024 && self.shell.layout.dm_profile.unwrap_or(w >= 1440)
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
        p.friends.ask.is_some()
            || p.friends.menu.is_some()
            || self.floating()
            || self.rail_only()
            || self.chat_drawer()
    }
    pub(super) fn side_rect(&self) -> Rect {
        let w = self.geometry.w as i32;
        let h = self.geometry.h;
        let width = if self.floating() {
            self.drawer_width()
        } else {
            self.profile_width()
        };
        Rect::new(w - width, 0, width as u32, h)
    }
    /// The profile's action rows: in a conversation the encryption rows
    /// first, as `DmEncryptionRows` sits above the relationship on web.
    pub(super) fn profile_rows(&self, u: &User) -> Vec<room::Row> {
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
    pub(super) fn friends_since(&self, u: &User) -> Option<String> {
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
        match self.shown_person() {
            Some(u) => self.person_controls(u, out),
            None => self.nearby_controls(out, false),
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
        if let Some(q) = self.ask_question() {
            self.question_controls(&q, &mut out);
        } else if p.friends.menu.is_some() {
            // No scrim: a press beside the menu still lands on the page.
            self.menu_controls(&mut out);
            out.extend(self.social_layer());
            return Some(out);
        } else if self.rail_only() {
            self.rail_controls(&mut out);
        } else {
            if self.chat_drawer() {
                self.chat_controls(&mut out);
            } else {
                self.panel_controls(&mut out);
            }
            if self.side_width() > 0 {
                let (x, _) = self.dm_rail_span();
                let mut rail = Controls::new();
                self.rail_controls(&mut rail);
                rail.retain(|(_, r, _)| r.x >= x);
                out.extend(rail);
            }
            let scrim = self.drawer_scrim().into_iter();
            out.extend(scrim.map(|r| (Button::Scrim, r, "")));
            return Some(out);
        }
        out.push((Button::Scrim, Rect::new(0, 0, w, h), ""));
        Some(out)
    }
    /// The question under way about a person.
    pub(super) fn ask_question(&self) -> Option<question::Question<'_>> {
        let p = &self.social;
        let (id, danger, title, detail, agree) = match p.friends.ask.as_ref()? {
            Op::Block(id) => (
                id,
                true,
                web!("confirm.blockTitle"),
                web!("confirm.blockDescription"),
                web!("common.block"),
            ),
            Op::Remove(id) => (
                id,
                true,
                web!("confirm.removeFriendTitle"),
                web!("confirm.removeFriendDescription"),
                web!("common.remove"),
            ),
            // Theirs still waits: web only puts such a request off.
            Op::Disable(_, id, Some(e)) if e.state == "requested" => (
                id,
                false,
                tr!(
                    "Odmówić szyfrowania?",
                    "Decline encryption?",
                    "Verschlüsselung ablehnen?"
                ),
                tr!(
                    "Rozmowa zostanie bez szyfrowania.",
                    "The conversation stays unencrypted.",
                    "Der Chat bleibt unverschlüsselt."
                ),
                tr!(
                    "Odmów szyfrowania",
                    "Decline encryption",
                    "Verschlüsselung ablehnen"
                ),
            ),
            Op::Disable(_, id, _) => (
                id,
                false,
                web!("e2ee.disable.title"),
                web!("e2ee.disable.detail"),
                web!("e2ee.disable.confirm"),
            ),
            _ => return None,
        };
        Some(question::Question {
            title,
            detail,
            subject: p.user(id),
            agree: (Button::Agree, agree),
            danger,
            cancel: Button::Dismiss,
        })
    }
    /// The wheel over a card or a person's profile. An open card keeps it
    /// from everything it lies over.
    pub(super) fn slide_event(&mut self, event: &Event) -> bool {
        let Event::Scroll(delta) = event else {
            return false;
        };
        if self.social.security.is_some() {
            self.dialog_wheel(*delta);
            return true;
        }
        if self.social.friends.ask.is_some() {
            self.question_wheel(*delta);
            return true;
        }
        self.social.friends.menu.is_none() && self.person_wheel(*delta)
    }
    /// The column beside the room, never a drawer.
    pub(super) fn draw_column(&self, s: &mut Surface) {
        match self.shown_person() {
            Some(u) if self.profile_width() > 0 => self.draw_person(s, u),
            Some(_) => {}
            None => self.draw_nearby(s),
        }
    }
    /// Scrim, drawer, menu and confirmation card, above the room.
    pub(super) fn draw_overlays(&self, s: &mut Surface) {
        self.draw_rail_drawer(s);
        let p = &self.social;
        if !self.overlay_open() {
            return;
        }
        let h = self.geometry.h;
        if p.friends.ask.is_none() && self.chat_drawer() {
            return;
        }
        let whole = Rect::new(0, 0, self.geometry.w, h);
        if self.floating() {
            for r in self.drawer_scrim() {
                s.fill(r, self.appearance.tones.scrim);
            }
        }
        if p.friends.menu.is_some() {
            self.draw_menu(s)
        } else if self.floating()
            && !self.rail_only()
            && let Some(u) = self.shown_person()
        {
            self.draw_person(s, u)
        }
        // A question lies over the drawer it was asked from.
        if let Some(q) = self.ask_question() {
            s.backdrop(whole, 0, crate::dialog::NEAR);
            s.fill(whole, self.appearance.tones.scrim_strong);
            self.draw_question(s, &q);
        }
    }
    /// Somebody the friends lists know, as the card shows a person.
    pub(crate) fn known_person(&self, id: &str) -> Option<stellarr_client::Member> {
        self.social.user(id).map(person_of)
    }
    /// A row in the friends lists, or "Pełny profil" in a conversation's
    /// profile, opens the person's card beside it, as web's `MiniProfile`.
    /// Focus stays on the row for when the card closes.
    pub(super) fn open_person_card(&mut self, b: &Button) -> bool {
        let p = &self.social;
        let id = match b {
            Button::Profile(id) | Button::Near(id) if p.conversation.is_none() => id,
            Button::FullProfile => match p.current() {
                Some(c) => &c.peer.id,
                None => return true,
            },
            _ => return false,
        };
        let Some(u) = p.user(id) else { return true };
        let person = person_of(u);
        // The same person can be listed twice, in a tab and in the activity
        // column; the card hangs off the one that was pressed.
        let matches: Vec<Rect> = self
            .social_buttons()
            .into_iter()
            .filter(|(c, ..)| c == b)
            .map(|(_, r, _)| r)
            .collect();
        let pointer = self.pointer;
        let pressed = |r: &Rect| pointer.is_some_and(|(x, y)| r.contains(x, y));
        if !matches.is_empty() {
            let nth = matches.iter().position(pressed).unwrap_or(0);
            self.social.card_on = Some((b.clone(), nth));
            self.social.hover = None;
            self.social.friends.menu = None;
            self.show_person(person, roster::Anchor::Social);
        }
        true
    }
    /// Actions of the Friends room and of what lies over it. True when
    /// handled.
    pub(super) fn friends_nav(&mut self, b: &Button) -> bool {
        let w = self.geometry.w;
        let wide = self.profile_width() > 0;
        let in_dm = self.social.conversation.is_some();
        // The conversations' drawer lies over what stands beside a call.
        let ask = self.social.friends.ask.is_some();
        let beside = self.call_has_room() && !ask && !self.rail_only();
        let p = &mut self.social;
        match b {
            Button::Menu(id) => {
                let keyed = p.home.focus.is_some();
                let open = p.friends.menu.as_ref() != Some(id);
                p.friends.menu = open.then(|| id.clone());
                // Keys go on in the menu they opened.
                let mut items = vec![];
                self.menu_controls(&mut items);
                let p = &mut self.social;
                p.home.focus = items.into_iter().next().map(|i| i.0).filter(|_| keyed);
            }
            Button::Ask(op) => {
                p.friends.menu = None;
                p.friends.ask = Some(op.clone());
                p.home.focus = None;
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
                if p.friends.ask.take().is_none() && p.home.profile.take().is_none() {
                    p.home.drawer = false;
                }
            }
            Button::ClearSearch => p.home.query = Draft::default(),
            Button::Invite => {
                p.home.tab = Tab::Add;
                p.home.strip = None;
            }
            Button::HideProfile if in_dm && wide => {
                self.shell.layout.dm_profile = Some(false);
                self.keep_layout()
            }
            Button::Profile(_) | Button::Who if in_dm && w >= 1024 => {
                let open = self.shell.layout.dm_profile.unwrap_or(w >= 1440);
                self.shell.layout.dm_profile = Some(!open);
                self.keep_layout()
            }
            Button::Profile(_) | Button::Who if in_dm => {
                p.home.profile = match (&p.home.profile, p.current()) {
                    (Some(_), _) => None,
                    (None, c) => c.map(|c| c.peer.id.clone()),
                };
            }
            _ => return false,
        }
        self.settle();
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
            Some(Op::Disable(id, _, state)) => p
                .current()
                .is_some_and(|c| c.id == *id && c.encryption == *state),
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
            && !self.stops(&self.social_buttons()).contains(&focus)
        {
            self.social.home.focus = None;
        }
        self.settle();
    }
}
