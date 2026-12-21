//! The Friends room: a tablist header, the lists with their row actions and
//! empty states, and the add-friend form, laid out like `FriendsView` on web.
use super::*;
use home::{Kind, Tab};
use stellarr_client::social::{Invite, Moment, User};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox};

#[cfg(test)]
mod tests;

type Controls = Vec<(Button, Rect, &'static str)>;
pub(super) const DANGER: Color = Color::rgb(229, 72, 77);

/// Friends-room state that outlives a tab switch, as `useAddFriend` does.
#[derive(Default)]
pub(super) struct Friends {
    pub add: Draft,
    pub answer: Option<(Invite, String)>,
    pub menu: Option<String>,
    pub ask: Option<Op>,
    pub call: Option<String>,
    /// The DM profile track above 1024 px: None follows the width default.
    pub wide: Option<bool>,
    /// The person whose locked conversation refused a call, for the notice
    /// under the header.
    pub refused: Option<String>,
    /// The conversation whose call was started from the camera pill: the
    /// camera page opens once it connects.
    pub camera: Option<String>,
    /// Request lines answered with "not now": their card becomes a line.
    pub dismissed: Vec<String>,
}
pub(super) struct Head {
    pub height: i32,
    pub rows: bool,
    pub label: bool,
}
const TABS: [Tab; 4] = [Tab::Online, Tab::All, Tab::Pending, Tab::Blocked];
fn tab_name(tab: Tab) -> &'static str {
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
pub(super) fn pill(s: &mut Surface, x: i32, y: i32, n: u64) {
    let t = if n > 99 { "99+".into() } else { n.to_string() };
    let w = pill_width(n);
    s.rounded(Rect::new(x, y, w, 18), 9, BRAND);
    let face = count_face();
    face.draw(
        s,
        x + (w as i32 - face.width(&t) as i32) / 2,
        LineBox::centred(11, y, 18),
        &t,
        ON_BRAND,
    );
}
/// `.fr-tab`, at 600 while it is the one shown.
fn tab_face(on: bool) -> Face {
    Face::new(13, if on { 600 } else { 400 })
}
/// A `Button` from `@stellarr/ui`: primary, secondary or danger.
pub(super) fn button(s: &mut Surface, r: Rect, text: &str, look: Color, hot: bool) {
    button_face(s, r, text, look, hot, Face::regular(13))
}
/// `button` in the web's type: the `Button`'s own 13/600, `.dlg-foot`'s
/// 14/600 or the confirm dialog's 14/550.
pub(super) fn button_face(
    s: &mut Surface,
    r: Rect,
    text: &str,
    look: Color,
    hot: bool,
    face: Face,
) {
    let (bg, ink) = match look {
        BRAND => (if hot { LILAC } else { BRAND }, ON_BRAND),
        DANGER => (DANGER, ON_BRAND),
        _ => (if hot { LINE } else { OVER }, INK),
    };
    s.rounded(r, 8, bg);
    if look == OVER {
        s.border(r, 8, 1, LINE)
    }
    let w = face.width(text) as i32;
    let x = r.x + (r.width as i32 - w) / 2;
    view::label_face(
        s,
        x.max(r.x + 6),
        r.y + centred(face.size(), r.height),
        r.x + r.width as i32 - 6,
        text,
        face,
        ink,
    );
}
/// The search field is 13 px, the add form's 14.
pub(super) fn field(
    s: &mut Surface,
    r: Rect,
    d: &Draft,
    hint: &str,
    glyph: bool,
    focused: bool,
    size: u32,
) {
    s.rounded(r, 7, FIELD);
    s.border(r, 7, 1, if focused { BRAND } else { LINE });
    if glyph {
        icon(
            s,
            "search",
            r.x + 8,
            r.y + (r.height as i32 - 15) / 2,
            15,
            DIM,
        )
    }
    let x = r.x + if glyph { 32 } else { 12 };
    let y = r.y + in_input(size, r.height);
    let right = r.x + r.width as i32 - 8;
    let at = caret_x(&d.body, size, d.caret) as i32;
    let start = x - (x + at + 4 - right).max(0);
    s.with_clip(
        Rect::new(x, r.y, (right - x).max(0) as u32, r.height),
        |s| {
            if d.body.is_empty() {
                draw(s, x, y, hint, size, DIM)
            } else {
                draw(s, start, y, &d.body, size, INK)
            }
            if focused {
                s.fill(Rect::new(start + at, y, 1, size + 4), LILAC)
            }
        },
    );
}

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
    fn tab_width(&self, tab: Tab) -> i32 {
        let n = self.social.badge() as u64;
        tab_face(self.social.home.tab == tab).width(tab_name(tab)) as i32
            + 24
            + if tab == Tab::Pending && n > 0 {
                8 + count_width(n)
            } else {
                0
            }
    }
    fn add_width(&self) -> i32 {
        Face::new(13, 600).width(web!("friends.addFriend")) as i32 + 24 + 15 + 8
    }
    fn title_end(&self, x: i32) -> i32 {
        let pad = if self.phone() { 12 } else { 20 };
        let burger = if self.side_width() == 0 { 44 } else { 0 };
        x + pad + burger + 30 + Face::new(16, 550).width(web!("friends.title")) as i32
    }
    pub(super) fn head(&self) -> Head {
        let (x, end) = self.room_span();
        let tabs: i32 = TABS.iter().map(|t| self.tab_width(*t) + 4).sum();
        let free = end - 20 - (self.title_end(x) + 20 + tabs + 8);
        if !self.phone() && free >= self.add_width() {
            Head {
                height: 52,
                rows: false,
                label: true,
            }
        } else if !self.phone() && free >= 32 {
            Head {
                height: 52,
                rows: false,
                label: false,
            }
        } else {
            Head {
                height: 104,
                rows: true,
                label: false,
            }
        }
    }
    /// The tab strip keeps the selected or focused tab in view, as web does
    /// with `scrollIntoView` on a phone.
    fn friends_tabs(&self, head: &Head) -> (Rect, Vec<(Tab, Rect)>) {
        let (x, end) = self.room_span();
        let strip = if head.rows {
            Rect::new(x + 12, 52, (end - x - 24).max(0) as u32, 48)
        } else {
            let left = self.title_end(x) + 20;
            let right = end - 20 - if head.label { self.add_width() } else { 32 } - 8;
            Rect::new(left, 10, (right - left).max(0) as u32, 32)
        };
        let p = &self.social;
        let shown = match &p.home.focus {
            Some(Button::Tab(t)) if *t != Tab::Add => *t,
            _ => p.home.tab,
        };
        let mut left = 0;
        let mut spans = Vec::new();
        for tab in TABS {
            let w = self.tab_width(tab);
            spans.push((tab, left, w));
            left += w + 4;
        }
        let offset = spans
            .iter()
            .find(|(t, ..)| *t == shown)
            .map_or(0, |&(_, at, w)| (at + w - strip.width as i32).clamp(0, at));
        let h = if head.rows { 44 } else { 32 };
        let rects = spans
            .into_iter()
            .filter_map(|(tab, at, w)| {
                Rect::new(strip.x + at - offset, strip.y, w as u32, h)
                    .intersection(strip)
                    .map(|r| (tab, r))
            })
            .collect();
        (strip, rects)
    }
    /// Where the list starts, after the search field and the caption.
    pub(super) fn list_top(&self) -> i32 {
        let find = if self.phone() { 44 } else { 32 };
        self.body_top() + find + 32 + 20
    }
    fn body_top(&self) -> i32 {
        self.head().height + if self.phone() { 16 } else { 20 }
    }
    fn inner(&self) -> (i32, i32) {
        let (x, end) = self.room_span();
        let pad = if self.phone() { 16 } else { 20 };
        (x + pad, end - pad)
    }
    pub(super) fn list_bottom(&self) -> i32 {
        self.geometry.h.saturating_sub(self.voice_inset()) as i32 - 30
    }
    pub(super) fn friends_scroll(&mut self, delta: i64) {
        let n = self.social.people().len() as i32;
        let room = self.list_bottom() - self.list_top();
        let p = &mut self.social;
        p.scroll = (p.scroll + delta.signum() as i32 * 46).clamp(0, (n * 46 - room).max(0));
    }
    fn empty_action(&self) -> Option<(Button, &'static str, Color)> {
        let p = &self.social;
        if !p.home.query.body.trim().is_empty() && p.home.tab != Tab::Pending {
            return Some((Button::ClearSearch, web!("friends.clearSearch"), OVER));
        }
        (p.home.tab != Tab::Blocked).then_some((Button::Invite, web!("friends.addFriend"), BRAND))
    }
    fn add_form(&self) -> (Rect, Rect, i32) {
        let (ix, iend) = self.inner();
        let iw = iend - ix;
        let help = wrap(web!("friends.addHelp"), 14, iw.min(620) as u32).count() as i32;
        let y = self.body_top() + 30 + help * 21 + 16;
        let bw = Face::new(13, 600).width(web!("friends.sendInvite")) as i32 + 32;
        if iw >= 440 {
            (
                Rect::new(ix, y, (iw - bw - 8) as u32, 40),
                Rect::new(iend - bw, y, bw as u32, 40),
                y + 40,
            )
        } else {
            (
                Rect::new(ix, y, iw as u32, 44),
                Rect::new(ix, y + 52, iw as u32, 44),
                y + 96,
            )
        }
    }
    /// The room's own controls in Friends, in reading order.
    pub(super) fn friends_controls(&self, out: &mut Controls) {
        let p = &self.social;
        let (x, end) = self.room_span();
        let head = self.head();
        if self.side_width() == 0 {
            let y = if head.rows { 4 } else { 10 };
            let size = if head.rows { 44 } else { 32 };
            out.push((
                Button::Drawer,
                Rect::new(x + if head.rows { 6 } else { 20 }, y, size, size),
                "list",
            ));
        }
        for (tab, r) in self.friends_tabs(&head).1 {
            out.push((Button::Tab(tab), r, tab_name(tab)));
        }
        out.push((
            Button::Tab(Tab::Add),
            if head.rows {
                Rect::new(end - 12 - 44, 4, 44, 44)
            } else if head.label {
                Rect::new(end - 20 - self.add_width(), 10, self.add_width() as u32, 32)
            } else {
                Rect::new(end - 20 - 32, 10, 32, 32)
            },
            web!("friends.addFriend"),
        ));
        let (ix, iend) = self.inner();
        let iw = (iend - ix).max(0) as u32;
        if p.home.tab == Tab::Add {
            let (input, submit, _) = self.add_form();
            out.push((Button::Input, input, ""));
            out.push((Button::Submit, submit, web!("friends.sendInvite")));
            return;
        }
        out.push((
            Button::Input,
            Rect::new(ix, self.body_top(), iw, if self.phone() { 44 } else { 32 }),
            "",
        ));
        let rows = p.people();
        let (top, bottom) = (self.list_top(), self.list_bottom());
        if rows.is_empty() {
            if let Some((b, t, _)) = self.empty_action() {
                let (r, ..) = self.empty_layout();
                let w =
                    Face::new(13, 600).width(t) as i32 + if b == Button::Invite { 55 } else { 32 };
                out.push((b, Rect::new((ix + iend - w) / 2, r, w as u32, 32), t));
            }
            return;
        }
        let clip = Rect::new(ix, top, iw, (bottom - top).max(0) as u32);
        for (i, row) in rows.iter().enumerate() {
            let y = top + 46 * i as i32 - p.scroll;
            if y + 44 <= top || y >= bottom {
                continue;
            }
            let id = &row.user.id;
            let mut right = iend - 6;
            // Actions are laid out from the right, then follow the identity
            // so the row's wash never covers them and Tab reads left to right.
            let mut actions = Controls::new();
            let mut push = |b: Button, w: i32, t| {
                right -= w;
                if let Some(r) = Rect::new(right, y + 6, w as u32, 32).intersection(clip) {
                    actions.push((b, r, t))
                }
                right -= 4;
            };
            match row.kind {
                Kind::Friend(_) => {
                    push(Button::Menu(id.clone()), 32, "dots");
                    if !self.phone() {
                        push(Button::CallPerson(id.clone()), 32, "phone");
                    }
                    push(Button::Run(Op::Open(id.clone())), 32, "thread");
                }
                Kind::Incoming(r) => {
                    push(Button::Run(Op::Dismiss(r.into())), 32, "x");
                    push(Button::Run(Op::Accept(r.into())), 32, "tick");
                }
                Kind::Outgoing(r) => {
                    let t = web!("friends.cancel");
                    push(
                        Button::Run(Op::Dismiss(r.into())),
                        Face::new(13, 600).width(t) as i32 + 24,
                        t,
                    )
                }
                Kind::Blocked => {
                    let t = web!("common.unblock");
                    push(
                        Button::Run(Op::Unblock(id.clone())),
                        Face::new(13, 600).width(t) as i32 + 24,
                        t,
                    )
                }
            }
            if let Some(r) = Rect::new(ix, y, (right - ix).max(0) as u32, 44).intersection(clip) {
                out.push((Button::Profile(id.clone()), r, ""));
            }
            out.extend(actions.into_iter().rev());
        }
    }
    /// Sticker top, title and detail lines and the action's top.
    fn empty_layout(&self) -> (i32, &'static str, String, Option<Moment>) {
        let p = &self.social;
        let typed = p.home.query.body.trim();
        let none = p.list.friends.is_empty();
        let (title, detail, art) = if !typed.is_empty() && p.home.tab != Tab::Pending {
            (
                web!("friends.queryEmptyTitle"),
                match p.home.tab {
                    Tab::Online => tr_fmt!(
                        "Nikt w sieci nie pasuje do „{typed}”.",
                        "No one online matches “{typed}”.",
                        "Niemand online passt zu “ {typed} ”."
                    ),
                    Tab::Blocked => tr_fmt!(
                        "Nikt z zablokowanych nie pasuje do „{typed}”.",
                        "No blocked person matches “{typed}”.",
                        "Keine blockierte Person stimmt mit {typed} überein."
                    ),
                    _ => tr_fmt!(
                        "Nikt ze znajomych nie pasuje do „{typed}”.",
                        "No friend matches “{typed}”.",
                        "Kein Freund passt zu {typed}"
                    ),
                },
                Moment::Search,
            )
        } else {
            match p.home.tab {
                Tab::Online if !none => (
                    web!("friends.onlineEmptyTitle"),
                    web!("friends.onlineEmpty").into(),
                    Moment::Offline,
                ),
                Tab::Pending => (
                    web!("friends.pendingEmptyTitle"),
                    web!("friends.pendingEmpty").into(),
                    Moment::Pending,
                ),
                Tab::Blocked => (
                    web!("friends.blockedEmptyTitle"),
                    web!("friends.blockedEmpty").into(),
                    Moment::Blocked,
                ),
                _ => (
                    web!("friends.allEmptyTitle"),
                    web!("friends.allEmpty").into(),
                    Moment::Invite,
                ),
            }
        };
        let (ix, iend) = self.inner();
        let lines = wrap(&detail, 14, (iend - ix).clamp(0, 420) as u32).count() as i32;
        let room = self.list_bottom() - self.list_top() + 20;
        let art = (room >= 280).then_some(art);
        let height = if art.is_some() { 116 } else { 0 } + 28 + lines * 21 + 44;
        let top = self.list_top() - 20 + ((room - height) / 2).max(4);
        (top + height - 32, title, detail, art)
    }
    pub(super) fn draw_friends(&self, s: &mut Surface) {
        let p = &self.social;
        let (x, end) = self.room_span();
        let head = self.head();
        s.fill(
            Rect::new(x, head.height - 1, (end - x).max(0) as u32, 1),
            LINE,
        );
        let left =
            x + if head.rows { 12 } else { 20 } + if self.side_width() == 0 { 44 } else { 0 };
        let y = if head.rows { 16 } else { 17 };
        icon(s, "users", left, y, 18, DIM);
        view::label_face(
            s,
            left + 30,
            y - 2,
            end - 64,
            web!("friends.title"),
            Face::new(16, 550),
            INK,
        );
        let (ix, iend) = self.inner();
        let top = self.body_top();
        if p.home.tab == Tab::Add {
            label(s, ix, top, iend, web!("friends.addFriend"), 16, INK);
            for (i, line) in wrap(
                web!("friends.addHelp"),
                14,
                (iend - ix).clamp(0, 620) as u32,
            )
            .enumerate()
            {
                draw(s, ix, top + 30 + i as i32 * 21, line, 14, DIM);
            }
            if let Some((answer, who)) = &p.friends.answer {
                let text = invite_text(*answer, who);
                let ok = *answer == Invite::Sent;
                let mut y = self.add_form().2 + 13;
                for line in wrap(&text, 14, (iend - ix).clamp(0, 620) as u32) {
                    draw(s, ix, y, line, 14, if ok { MINT } else { RED });
                    y += 21;
                }
            }
            return;
        }
        let count = p.people().len();
        let caption = tab_name(p.home.tab).to_uppercase();
        let cy = self.list_top() - 20;
        // `.group-caption`: 11 px at 600, 0.08 em apart.
        let face = Face::new(11, 600).tracking(80);
        face.draw(s, ix + 8, cy, &format!("{caption}  ·  {count}"), DIM);
        if count > 0 || p.pending {
            return;
        }
        let (button, title, detail, art) = self.empty_layout();
        let lines: Vec<_> = wrap(&detail, 14, (iend - ix).clamp(0, 420) as u32).collect();
        let mut y = button - 40 - lines.len() as i32 * 21;
        if let Some(art) = art {
            let (w, h, pixels) = art.rgba();
            let at = Rect::new((ix + iend) / 2 - 52, y - 116, 104, 104);
            s.kept_bitmap(at, stellarr_ui::paint::Picture::fixed(w, h, pixels), false);
        }
        let center = |s: &mut Surface, y, t: &str, size, color| {
            draw(
                s,
                ((ix + iend - width(t, size) as i32) / 2).max(ix),
                y,
                t,
                size,
                color,
            )
        };
        center(s, y + 2, title, 16, BODY);
        y += 29;
        for line in lines {
            center(s, y, line, 14, DIM);
            y += 21;
        }
    }
    /// Draws one control of the Friends room. False leaves it to the caller.
    pub(super) fn friends_button(&self, s: &mut Surface, b: &Button, r: Rect, t: &str) -> bool {
        let p = &self.social;
        let (x, end) = self.room_span();
        if p.conversation.is_some() || self.rail_only() || r.x < x || r.x >= end {
            return false;
        }
        let hot = p.hover.as_ref() == Some(b) || p.home.focus.as_ref() == Some(b);
        let focus = p.home.focus.as_ref() == Some(b);
        match b {
            Button::Drawer => {
                if hot {
                    s.rounded(r, 8, OVER)
                }
                icon(
                    s,
                    "list",
                    r.x + (r.width as i32 - 18) / 2,
                    r.y + (r.height as i32 - 18) / 2,
                    18,
                    BODY,
                );
            }
            Button::Tab(Tab::Add) => {
                let on = p.home.tab == Tab::Add;
                s.rounded(r, 8, if on || hot { LILAC } else { BRAND });
                let wide = r.width > 44;
                let x = if wide {
                    r.x + 12
                } else {
                    r.x + (r.width as i32 - 15) / 2
                };
                icon(
                    s,
                    "userAdd",
                    x,
                    r.y + (r.height as i32 - 15) / 2,
                    15,
                    ON_BRAND,
                );
                if wide {
                    Face::new(13, 600).draw(s, x + 23, r.y + 7, t, ON_BRAND)
                }
            }
            Button::Tab(tab) => {
                let on = p.home.tab == *tab;
                if on || hot {
                    s.rounded(r, 8, OVER)
                }
                if focus {
                    s.border(r, 8, 1, LILAC)
                }
                let (full, _) = self.friends_tabs(&self.head());
                // A clipped tab draws from its unclipped origin.
                let w = self.tab_width(*tab);
                let x = if r.x == full.x && r.width < w as u32 {
                    r.x + r.width as i32 - w
                } else {
                    r.x
                };
                s.with_clip(r, |s| {
                    // The header's line leaves it 51 px, which puts what it
                    // centres half a pixel higher.
                    let ty = r.y + centred(13, r.height - 1);
                    let face = tab_face(on);
                    face.draw(s, x + 12, ty, t, if on || hot { INK } else { BODY });
                    let n = p.badge() as u64;
                    if *tab == Tab::Pending && n > 0 {
                        pill(
                            s,
                            x + 20 + face.width(t) as i32,
                            r.y + (r.height as i32 - 18) / 2,
                            n,
                        )
                    }
                });
            }
            Button::Input => {
                let add = p.home.tab == Tab::Add;
                let focused =
                    !p.home.find && !self.overlay_open() && (focus || p.home.focus.is_none());
                if add {
                    let bad = p
                        .friends
                        .answer
                        .as_ref()
                        .is_some_and(|(a, _)| *a != Invite::Sent);
                    field(
                        s,
                        r,
                        &p.friends.add,
                        web!("friends.usernameExample"),
                        false,
                        focused,
                        14,
                    );
                    if bad {
                        s.border(r, 7, 1, DANGER)
                    }
                } else {
                    field(
                        s,
                        r,
                        &p.home.query,
                        web!("friends.searchPlaceholder"),
                        true,
                        focused,
                        13,
                    )
                }
            }
            Button::Submit => {
                let ready = !p.friends.add.body.trim().is_empty() && !p.pending;
                let look = if ready { BRAND } else { OVER };
                button_face(s, r, t, look, hot && ready, Face::new(13, 600))
            }
            Button::Invite => {
                s.rounded(r, 8, if hot { LILAC } else { BRAND });
                icon(s, "userAdd", r.x + 12, r.y + 8, 15, ON_BRAND);
                Face::new(13, 600).draw(s, r.x + 35, r.y + centred(13, r.height), t, ON_BRAND);
            }
            Button::ClearSearch => button_face(s, r, t, OVER, hot, Face::new(13, 600)),
            Button::Profile(id) => {
                let rows = p.people();
                let Some(row) = rows.iter().find(|row| &row.user.id == id) else {
                    return true;
                };
                let full = Rect::new(r.x, r.y, (self.inner().1 - r.x).max(0) as u32, r.height);
                let top = self.list_top();
                let open = matches!(&p.friends.menu, Some(m) if m == id);
                let clip = Rect::new(
                    full.x,
                    top,
                    full.width,
                    (self.list_bottom() - top).max(0) as u32,
                );
                s.with_clip(clip, |s| {
                    let y = if r.y == top && r.height < 44 {
                        r.y + r.height as i32 - 44
                    } else {
                        r.y
                    };
                    let row_rect = Rect::new(full.x, y, full.width, 44);
                    if hot || open || self.row_hot(id) {
                        s.rounded(row_rect, 8, OVER)
                    }
                    if focus {
                        s.border(row_rect, 8, 1, LILAC)
                    }
                    self.identity(s, row_rect, (r.x + r.width as i32) - 8, row);
                });
            }
            Button::Menu(_) | Button::CallPerson(_) | Button::Run(_) => {
                let id = match b {
                    Button::Menu(id) | Button::CallPerson(id) => Some(id),
                    _ => None,
                };
                let open = id.is_some_and(|id| p.friends.menu.as_ref() == Some(id))
                    && matches!(b, Button::Menu(_));
                if matches!(t, "dots" | "phone" | "thread" | "tick" | "x") {
                    if hot || open {
                        s.rounded(r, 8, LINE)
                    }
                    if focus {
                        s.border(r, 8, 1, LILAC)
                    }
                    let color = match (t, hot) {
                        ("tick", true) => MINT,
                        ("x", true) => RED,
                        ("tick", false) => BODY,
                        (_, true) => INK,
                        _ => DIM,
                    };
                    let size = if matches!(t, "tick" | "x") { 17 } else { 16 };
                    icon(
                        s,
                        t,
                        r.x + (r.width as i32 - size) / 2,
                        r.y + (r.height as i32 - size) / 2,
                        size as u32,
                        color,
                    );
                } else {
                    button_face(s, r, t, OVER, hot, Face::new(13, 600));
                }
            }
            _ => return false,
        }
        true
    }
    /// A row lights up while its actions are under the pointer, as `:hover`
    /// covers the whole `li` on web.
    fn row_hot(&self, id: &str) -> bool {
        let p = &self.social;
        let mine = |b: &Button| match b {
            Button::Menu(u) | Button::CallPerson(u) => u == id,
            Button::Run(Op::Open(u) | Op::Unblock(u)) => u == id,
            Button::Run(Op::Accept(r) | Op::Dismiss(r)) => p
                .list
                .requests
                .iter()
                .any(|q| &q.id == r && q.user.id == id),
            _ => false,
        };
        p.hover.as_ref().is_some_and(mine) || p.home.focus.as_ref().is_some_and(mine)
    }
    /// `FriendIdentity`: face, name, handle and one line of state.
    fn identity(&self, s: &mut Surface, r: Rect, right: i32, row: &home::Row) {
        let u = row.user;
        let blocked = matches!(row.kind, Kind::Blocked);
        let offline = blocked || !home::online(u) && matches!(row.kind, Kind::Friend(_));
        if blocked {
            view::avatar(self, s, r.x + 8, r.y + 6, 32, &u.id, None);
        } else {
            self.social_avatar(s, r.x + 8, r.y + 6, 32, u);
        }
        let x = r.x + 52;
        let name = Face::new(14, 500);
        let name_w = (name.width(&u.display_name) as i32).min((right - x) * 3 / 5);
        let ink = if offline { BODY } else { INK };
        view::label_face(s, x, r.y + 4, x + name_w, &u.display_name, name, ink);
        label(
            s,
            x + name_w + 8,
            r.y + 5,
            right,
            &format!("@{}", u.username),
            13,
            DIM,
        );
        let state = match row.kind {
            Kind::Friend(Some(since)) if self.social.home.tab == Tab::All => {
                stellarr_client::chat_ops::agenda::clock::profile_date(since).map(|date| {
                    tr_fmt!(
                        "Znajomi od {date}",
                        "Friends since {date}",
                        "Freunde seit {date}"
                    )
                })
            }
            _ => None,
        };
        let state = match row.kind {
            Kind::Blocked => web!("friends.blockedDetail").to_owned(),
            Kind::Incoming(_) | Kind::Outgoing(_) => {
                let what = if matches!(row.kind, Kind::Incoming(_)) {
                    web!("friends.incoming")
                } else {
                    web!("friends.outgoing")
                };
                match row
                    .sent
                    .and_then(stellarr_client::chat_ops::agenda::clock::ago)
                {
                    Some(when) => format!("{what} · {when}"),
                    None => what.into(),
                }
            }
            Kind::Friend(_) => state.unwrap_or_else(|| custom(u).unwrap_or(presence(u)).to_owned()),
        };
        label(s, x, r.y + 24, right, &state, 12, DIM);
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
