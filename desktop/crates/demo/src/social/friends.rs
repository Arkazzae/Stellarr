//! The Friends room, laid out like `FriendsView` on web: a header with the
//! lists as tabs, the page under it, who is around beside it, and a friend's
//! row menu.
use super::*;
use crate::chat_ops::confirm::Confirm;
use home::{Kind, Tab, glow};
use stellarr_client::social::{Invite, Moment, User};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::{Face, LineBox};

mod menu;
pub(crate) use menu::anchored;
mod nearby;
mod page;
#[cfg(test)]
mod tests;

type Controls = Vec<(Button, Rect, &'static str)>;

/// Friends-room state that outlives a tab switch, as `useAddFriend` does.
#[derive(Default)]
pub(super) struct Friends {
    pub add: Draft,
    pub answer: Option<(Invite, String)>,
    pub menu: Option<String>,
    pub ask: Option<Confirm<Op>>,
    /// What the keyboard was on before the question.
    pub back: Option<Button>,
    pub call: Option<String>,
    /// The person whose locked conversation refused a call, for the notice
    /// under the header.
    pub refused: Option<String>,
    /// Request lines answered with "not now": their card becomes a line.
    pub dismissed: Vec<String>,
    /// What was pressed in the lists and is not answered yet, the oldest
    /// first. The server answers one after another.
    pub asked: Vec<Op>,
}
impl Friends {
    /// Takes the oldest request off when `view` is its answer.
    pub fn answered(&mut self, view: &View) -> Option<Op> {
        if matches!(view, View::Conversation(..)) {
            // It opens whatever waited: what was asked before it is over.
            let opens = |op: &Op| matches!(op, Op::Open(_) | Op::Read(..));
            let at = self.asked.iter().position(opens);
            let upto = at.map_or(self.asked.len(), |i| i + 1);
            return self.asked.drain(..upto).next_back().filter(opens);
        }
        let fits = match (self.asked.first()?, view) {
            (_, View::Error(_)) | (Op::Invite(_), View::Invited(..)) => true,
            (Op::Invite(_) | Op::Open(_) | Op::Read(..), _) => false,
            (_, answer) => matches!(answer, View::List(_)),
        };
        fits.then(|| self.asked.remove(0))
    }
    /// Whether another conversation was asked for since: that one opens.
    pub fn opening(&self) -> bool {
        (self.asked.iter()).any(|op| matches!(op, Op::Open(_) | Op::Read(..)))
    }
}
const TABS: [Tab; 4] = [Tab::Online, Tab::All, Tab::Pending, Tab::Blocked];
pub(super) fn tab_name(tab: Tab) -> &'static str {
    match tab {
        Tab::Online => web!("friends.tabOnline"),
        Tab::All => web!("friends.tabAll"),
        Tab::Pending => web!("friends.tabPending"),
        _ => web!("friends.tabBlocked"),
    }
}
pub(super) fn presence(u: &User) -> &'static str {
    match u.presence.as_str() {
        "online" => web!("presence.online"),
        "idle" => web!("presence.idle"),
        "dnd" => web!("presence.dnd"),
        _ => web!("presence.offline"),
    }
}
pub(super) fn custom(u: &User) -> Option<&str> {
    u.custom_status
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
}
/// The words of the button that adds a friend.
const ADD: Face = Face::new(13, 600);
/// `.badge`: 11 px figures at 600.
fn count_face() -> Face {
    Face::new(11, 600).tabular()
}
fn count_width(n: u64) -> i32 {
    count_face().width(&n.min(99).to_string()).max(8) as i32 + 10
}
pub(super) fn pill_width(n: u64) -> u32 {
    count_width(n) as u32 + if n > 99 { 8 } else { 0 }
}
/// `line` is the line-height it inherits, in percent.
pub(super) fn pill(s: &mut Surface, x: i32, y: i32, n: u64, line: u32) {
    let t = if n > 99 { "99+".into() } else { n.to_string() };
    let w = pill_width(n);
    s.rounded(Rect::new(x, y, w, 18), 9, BRAND);
    let face = count_face();
    face.draw(
        s,
        x + (w as i32 - face.width(&t) as i32) / 2,
        LineBox::centred_in(11, 11 * line, y, 18),
        &t,
        ON_BRAND,
    );
}
/// `.fr-tab`, at 600 while it is the one shown.
fn tab_face(on: bool) -> Face {
    Face::new(13, if on { 600 } else { 400 })
}
/// What stands between two parts of the header, and what its ends keep.
const APART: i32 = 12;

impl ChatScene {
    pub(super) fn phone(&self) -> bool {
        self.geometry.w < 768
    }
    /// The room between the rail and the side column: the profile, or the
    /// chat beside its call.
    pub(crate) fn room_span(&self) -> (i32, i32) {
        (
            self.side_width(),
            self.geometry.w as i32 - self.profile_width() - self.chat_width(),
        )
    }
    /// One row, or two on a phone, where the tabs take the second.
    pub(super) fn head_height(&self) -> i32 {
        if self.phone() { 104 } else { 52 }
    }
    fn title_face() -> Face {
        Face::new(16, 550)
    }
    /// Where the header's title starts, after its glyph and a phone's way to
    /// the conversations.
    pub(super) fn title_x(&self) -> i32 {
        self.room_span().0 + if self.phone() { 78 } else { 50 }
    }
    /// What stands at the header's end: the way to add a friend.
    fn add_place(&self) -> Rect {
        let end = self.room_span().1;
        if self.phone() {
            return Rect::new(end - 12 - 44, 4, 44, 44);
        }
        let w = ADD.width(web!("friends.addFriend")) + 14 + 15 + 8 + 14;
        let tall = self.screen().button(32);
        Rect::new(end - 20 - w as i32, (52 - tall as i32) / 2, w, tall)
    }
    /// The inbox's bell before it, while there is an inbox to open.
    fn bell_rect(&self) -> Option<Rect> {
        self.live.as_ref()?;
        let add = self.add_place();
        Some(if self.phone() {
            Rect::new(add.x - 8 - 44, 4, 44, 44)
        } else {
            // `.room-header .pill-btn`.
            let side = self.screen().button(34);
            let (x, y) = (add.x - APART - side as i32, (52 - side as i32) / 2);
            Rect::new(x, y, side, side)
        })
    }
    /// The bell on this side's header, where one shows.
    pub(crate) fn dm_bell_place(&self) -> Option<Rect> {
        if self.social.conversation.is_some() {
            return self.head_bell();
        }
        self.bell_rect().filter(|_| !self.rail_only())
    }
    /// How far right of its left edge the bell begins, in 1/64 px: the button
    /// after it is as wide as its words, which end between two pixels.
    pub(crate) fn dm_bell_rest(&self) -> i32 {
        if !self.social.open || self.social.conversation.is_some() || self.phone() {
            return 0;
        }
        let words = web!("friends.addFriend");
        64 * ADD.width(words) as i32 - ADD.run_advance(words) as i32
    }
    /// Where the header's two buttons start.
    fn tools_x(&self) -> i32 {
        self.bell_rect().unwrap_or(self.add_place()).x
    }
    /// The part of the header the tabs scroll in.
    pub(super) fn strip_view(&self) -> Rect {
        let (x, end) = self.room_span();
        if self.phone() {
            return Rect::new(x + 12, 54, (end - x - 24).max(0) as u32, 44);
        }
        let title = Self::title_face().width(web!("friends.title")) as i32;
        let left = self.title_x() + title + 20;
        let right = self.tools_x() - APART;
        Rect::new(left, 10, (right - left).max(0) as u32, 32)
    }
    fn tab_width(&self, tab: Tab) -> i32 {
        let words = tab_face(self.social.home.tab == tab).width(tab_name(tab));
        let badge = match self.social.badge() {
            n @ 1.. if tab == Tab::Pending => 8 + badge_width(n),
            _ => 0,
        };
        words as i32 + 24 + badge
    }
    pub(super) fn strip_max(&self) -> i32 {
        let all: i32 = TABS.iter().map(|t| self.tab_width(*t) + 4).sum();
        (all - 4 - self.strip_view().width as i32).max(0)
    }
    /// How far the tabs are scrolled: where the pointer left them, or as
    /// little as brings the one shown or focused into view.
    pub(super) fn strip_scroll(&self) -> i32 {
        let home = &self.social.home;
        let most = self.strip_max();
        if let Some(at) = home.strip {
            return at.clamp(0, most);
        }
        let shown = match &home.focus {
            Some(Button::Tab(t)) if *t != Tab::Add => *t,
            _ => home.tab,
        };
        let mut left = 0;
        for tab in TABS {
            let w = self.tab_width(tab);
            if tab == shown {
                return (left + w - self.strip_view().width as i32).clamp(0, left.min(most));
            }
            left += w + 4;
        }
        0
    }
    /// The tabs at their full places.
    fn tabs(&self) -> [(Tab, Rect); 4] {
        let strip = self.strip_view();
        let mut x = strip.x - self.strip_scroll();
        TABS.map(|tab| {
            let w = self.tab_width(tab);
            let r = Rect::new(x, strip.y, w as u32, strip.height);
            x += w + 4;
            (tab, r)
        })
    }
    /// The page's own controls in reading order.
    pub(super) fn friends_controls(&self, out: &mut Controls) {
        if self.phone() {
            let r = Rect::new(self.room_span().0 + 12, 10, 32, 32);
            out.push((Button::Drawer, r, "list"));
        }
        let strip = self.strip_view();
        for (tab, r) in self.tabs() {
            if let Some(shown) = r.intersection(strip) {
                out.push((Button::Tab(tab), shown, tab_name(tab)))
            }
        }
        if let Some(r) = self.bell_rect() {
            out.push((Button::Footer(Control::Notifications), r, ""))
        }
        out.push((
            Button::Tab(Tab::Add),
            self.add_place(),
            web!("friends.addFriend"),
        ));
        self.page_controls(out);
    }
    pub(super) fn draw_friends(&self, s: &mut Surface) {
        self.draw_page(s);
        let (x, end) = self.room_span();
        let rule = self.appearance.tones.line_subtle;
        let y = self.head_height() - 1;
        s.border_end(Rect::new(x, y, (end - x).max(0) as u32, 1), rule);
        let title = self.title_x();
        let glyph = title - if self.phone() { 26 } else { 30 };
        icon(s, "users", glyph, 17, 18, DIM);
        // A phone's first row is as tall as its button.
        let y = if self.phone() {
            LineBox::centred_in(16, 2240, 4, 44)
        } else {
            LineBox::in_head(16, 2240, 0, 52)
        };
        let (words, face) = (web!("friends.title"), Self::title_face());
        view::label_face(s, title, y, self.tools_x() - 8, words, face, INK);
        let hot = |b: Button| self.social.hover.as_ref() == Some(&b);
        let on = |b: Button| self.social.home.focus.as_ref() == Some(&b);
        if self.phone() {
            let r = Rect::new(x + 12, 10, 32, 32);
            let lit = glow(s, "friends.drawer", (), hot(Button::Drawer));
            self.rail_wash(s, r, 6, OVER, lit);
            icon(
                s,
                "list",
                r.x + 7,
                r.y + 7,
                18,
                self.rail_lit(BODY, INK, lit),
            );
            if on(Button::Drawer) {
                self.rail_ring(s, r, 6, 2, false)
            }
        }
        if let Some(r) = self.bell_rect() {
            self.paint_bell(s, r)
        }
        let add = Button::Tab(Tab::Add);
        let r = self.add_place();
        // A toggle, so it stands flat, without the other buttons' edge.
        let lit = self.social.home.tab == Tab::Add || hot(add.clone());
        let fill = if lit {
            self.appearance.tones.accent_hover
        } else {
            BRAND
        };
        let fill = s.ease("friends.add", (), fill, FAST);
        s.rounded(r, r.height / 2, fill);
        if self.phone() {
            // 14.5 px in, which the browser rounds up.
            icon(s, "userAdd", r.x + 15, r.y + 15, 15, ON_BRAND);
        } else {
            let y = r.y + (r.height as i32 - 15) / 2;
            icon(s, "userAdd", r.x + 14, y, 15, ON_BRAND);
            let words = web!("friends.addFriend");
            let y = LineBox::in_head(13, 2080, 0, 52);
            ADD.draw(s, r.x + 37, y, words, ON_BRAND);
        }
        if on(add) {
            self.rail_ring(s, r, r.height / 2, 2, false)
        }
        self.draw_tabs(s);
    }
    fn draw_tabs(&self, s: &mut Surface) {
        let p = &self.social;
        let strip = self.strip_view();
        // The outline of a tab stands out of the strip.
        let room = Rect::new(strip.x - 4, strip.y - 4, strip.width + 8, strip.height + 8);
        for (tab, r) in self.tabs() {
            let b = Button::Tab(tab);
            let on = p.home.tab == tab;
            let lit = on || p.hover.as_ref() == Some(&b);
            let lit = glow(s, "friends.tab", tab as u8, lit);
            s.with_clip(strip, |s| {
                self.rail_wash(s, r, 6, OVER, lit);
                let y = if self.phone() {
                    LineBox::centred(13, r.y, r.height)
                } else {
                    LineBox::in_head(13, 2080, 0, 52)
                };
                let face = tab_face(on);
                let ink = self.rail_lit(BODY, INK, lit);
                face.draw(s, r.x + 12, y, tab_name(tab), ink);
                let n = p.badge();
                if tab == Tab::Pending && n > 0 {
                    // Every one of them counted, unlike a row's 99+.
                    let (face, n) = (count_face(), n.to_string());
                    let w = badge_width(p.badge());
                    let x = r.x + r.width as i32 - 12 - w;
                    let y = r.y + (r.height as i32 - 18) / 2;
                    s.rounded(Rect::new(x, y, w as u32, 18), 9, BRAND);
                    let x = x + (w - face.width(&n) as i32) / 2;
                    face.draw(s, x, LineBox::centred(11, y, 18), &n, ON_BRAND);
                }
            });
            if p.home.focus.as_ref() == Some(&b) {
                s.with_clip(room, |s| self.rail_ring(s, r, 6, 2, false))
            }
        }
    }
    /// `FriendIdentity` in the row `r`, up to `end`: the face, the name, the
    /// handle and one line of state. A friend who is away and a blocked
    /// person stand back at 60 %.
    fn identity(&self, s: &mut Surface, r: Rect, end: i32, row: &home::Row, ground: Color) {
        let away = match row.kind {
            Kind::Friend(_) => !home::online(row.user),
            Kind::Blocked => true,
            _ => false,
        };
        let pose = Pose::faded(if away { 0.6 } else { 1. });
        s.group(pose, r, |s| self.identity_parts(s, r, end, row, ground));
    }
    fn identity_parts(&self, s: &mut Surface, r: Rect, end: i32, row: &home::Row, ground: Color) {
        let u = row.user;
        let face = Rect::new(r.x + 8, r.y + 6, 32, 32);
        if matches!(row.kind, Kind::Blocked) {
            // Their presence is not ours to see.
            self.drained_face(s, face, &u.id)
        } else {
            self.person_face(s, face, &u.id, Some(&u.presence), ground)
        }
        let x = r.x + 52;
        let space = (end - x).max(0);
        let bot = u.is_bot();
        let handle = format!("@{}", u.username);
        let after = if bot {
            view::tag_width(bot::tag())
        } else {
            width(&handle, 13)
        };
        let (name_w, handle_w) = share(
            name_face().width(&u.display_name) as i32,
            after as i32,
            space,
        );
        let (y, under) = two_lines(r);
        view::label_face(s, x, y, x + name_w, &u.display_name, name_face(), INK);
        let pen = handle_pen(x, &u.display_name, name_w);
        let stop = ((pen >> 6) as i32 + handle_w + 1).min(end);
        if bot {
            view::draw_tag(s, (pen >> 6) as i32, r.y + 4, bot::tag());
        } else {
            view::label_run(s, pen, y, stop, &handle, Face::regular(13), DIM);
        }
        label(s, x, under, end, &self.state_line(row), 12, DIM);
    }
    pub(super) fn state_line(&self, row: &home::Row) -> String {
        use stellarr_client::chat_ops::agenda::clock;
        let what = match row.kind {
            Kind::Friend(since) => {
                let since = since.filter(|_| self.social.home.tab == Tab::All);
                return match since.and_then(clock::profile_date) {
                    Some(date) => tr_fmt!(
                        "Znajomi od {date}",
                        "Friends since {date}",
                        "Freunde seit {date}"
                    ),
                    None => custom(row.user).unwrap_or(presence(row.user)).into(),
                };
            }
            Kind::Blocked if row.user.is_bot() => {
                return tr!(
                    "Zablokowany (nie napiszesz do niego prywatnie)",
                    "Blocked (you cannot write to it in private)",
                    "Blockiert (Sie können ihm nicht privat schreiben)"
                )
                .into();
            }
            Kind::Blocked => return web!("friends.blockedDetail").into(),
            Kind::Incoming(_) => web!("friends.incoming"),
            Kind::Outgoing(_) => web!("friends.outgoing"),
        };
        match row.sent.and_then(clock::ago) {
            Some(when) => format!("{what} · {when}"),
            None => what.into(),
        }
    }
}
/// The name and the line under it, in the middle of a person's row.
fn two_lines(r: Rect) -> (LineBox, LineBox) {
    (
        LineBox::below(14, 1820, r.y, 410),
        LineBox::below(12, 1560, r.y, 2430),
    )
}
fn badge_width(n: usize) -> i32 {
    count_face().width(&n.to_string()).max(8) as i32 + 10
}
fn name_face() -> Face {
    Face::new(14, 500)
}
/// Where a handle starts after a name that takes `shown` px from `x`, in
/// 1/64 px: right after a whole name, which ends between two pixels.
fn handle_pen(x: i32, name: &str, shown: i32) -> i64 {
    let whole = shown >= name_face().width(name) as i32;
    let name = if whole {
        name_face().run_advance(name) as i64
    } else {
        i64::from(shown) << 6
    };
    (i64::from(x + 8) << 6) + name
}
/// How a name and the handle 8 px after it share `space`: both whole where
/// they fit, else each gives way by its length. The handle never takes more
/// than 45 % of it, nor more than 180 px.
fn share(name: i32, handle: i32, space: i32) -> (i32, i32) {
    let most = (space * 45 / 100).min(180);
    let space = (space - 8).max(0);
    if name + handle.min(most) <= space {
        return (name, handle.min(most));
    }
    let handle = (handle * space / (name + handle)).min(most);
    (space - handle, handle)
}

impl Panel {
    /// Why nobody was invited by the name on the page of invitations.
    pub(super) fn invite_refusal(&self) -> Option<std::borrow::Cow<'static, str>> {
        let here = self.conversation.is_none() && self.home.tab == Tab::Add;
        let answer = self.friends.answer.as_ref().filter(|_| here);
        let (answer, who) = answer.filter(|(answer, _)| *answer != Invite::Sent)?;
        Some(invite_text(*answer, who).into())
    }
}
pub(super) fn invite_text(answer: Invite, who: &str) -> String {
    let who = format!("@{}", who.trim().trim_start_matches('@'));
    match answer {
        Invite::Sent => tr_fmt!(
            "Zaproszenie do {who} zostało wysłane.",
            "The invite to {who} was sent.",
            "Die Einladung zu {who} wurde gesendet."
        ),
        Invite::Unknown => tr_fmt!(
            "Nie znaleziono nikogo o nazwie {who}. Sprawdź pisownię: nazwa użytkownika to nie to samo co nazwa wyświetlana.",
            "No one was found with the username {who}. Check the spelling: a username is not the same as a display name.",
            "Mit dem Benutzernamen {who} wurde niemand gefunden. Überprüfen Sie die Schreibweisen: Ein Benutzername ist nicht derselbe wie ein Anzeigename."
        ),
        Invite::AlreadyFriends => tr_fmt!(
            "{who} jest już na Twojej liście znajomych.",
            "{who} is already on your friends list.",
            "{who} steht bereits auf Ihrer Freundesliste."
        ),
        Invite::AlreadySent => tr_fmt!(
            "Zaproszenie do {who} już czeka na odpowiedź.",
            "An invite to {who} is already waiting for a response.",
            "Eine Einladung zu {who} wartet bereits auf eine Antwort."
        ),
        Invite::Own => web!("friends.addSelf").into(),
        Invite::Blocked => tr_fmt!(
            "{who} jest zablokowany. Odblokuj tę osobę, zanim wyślesz zaproszenie.",
            "{who} is blocked. Unblock them before sending an invite.",
            "{who} ist blockiert. Entsperren Sie sie, bevor Sie eine Einladung senden."
        ),
    }
}
