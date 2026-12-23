//! The Friends page under its header, the web's `.fr-body`: one body that
//! scrolls as a whole, the search and the caption with the rows. Everything
//! has a full place in it; a control is the part of that place in view.
use super::*;
use crate::controls::{self, Look, Place};
use home::bottom;
use stellarr_ui::motion::FAST;

/// A person's row, and the 2 px that part it from the next.
pub(in crate::social) const ROW: i32 = 44;
const STEP: i32 = ROW + 2;
/// `.group-caption`'s line and the 4 px under it.
const CAPTION: i32 = 22;
/// The padding under the last row.
const FOOT: i32 = 32;
/// `--measure`, the widest the add form grows, and `.fr-empty-detail`'s 52
/// characters.
const MEASURE: i32 = 709;
const DETAIL: u32 = 478;

/// Where the add form's parts stand, from the top of the body.
struct Form {
    help: Vec<&'static str>,
    input: Rect,
    send: Rect,
    answer: Vec<String>,
}
/// An empty list: its sticker, its words and the way out.
struct Empty {
    art: Rect,
    moment: Moment,
    title: (i32, &'static str),
    detail: (i32, Vec<String>),
    action: Option<(Button, Rect, &'static str)>,
    end: i32,
}

/// A button with words in the lists, `size="sm"`.
fn worded(look: Look, t: &str) -> controls::Button<'_> {
    let b = controls::Button::new(look, t).small();
    match look {
        Look::Primary => b.icon("userAdd", 15),
        _ => b,
    }
}
/// The actions of a row in reading order, each with its width; a mark alone
/// is `side` wide, `.fr-act`.
fn acts(row: &home::Row, phone: bool, side: i32) -> Vec<(Button, i32, &'static str)> {
    let id = &row.user.id;
    let wide = |b, t| (b, Place::Room.width(&worded(Look::Plain, t)) as i32, t);
    match row.kind {
        Kind::Friend(_) => {
            let mut out = vec![(Button::Run(Op::Open(id.clone())), side, "thread")];
            if !phone {
                out.push((Button::CallPerson(id.clone()), side, "phone"));
            }
            out.push((Button::Menu(id.clone()), side, "dots"));
            out
        }
        Kind::Incoming(r) => vec![
            (Button::Run(Op::Accept(r.into())), side, "tick"),
            (Button::Run(Op::Dismiss(r.into())), side, "x"),
        ],
        Kind::Outgoing(r) => vec![wide(
            Button::Run(Op::Dismiss(r.into())),
            web!("friends.cancel"),
        )],
        Kind::Blocked => vec![wide(
            Button::Run(Op::Unblock(id.clone())),
            web!("common.unblock"),
        )],
    }
}

impl ChatScene {
    /// The part of the room the body scrolls in.
    pub(in crate::social) fn page_view(&self) -> Rect {
        let (x, end) = self.room_span();
        let top = self.head_height();
        let foot = self.geometry.h as i32;
        Rect::new(x, top, (end - x).max(0) as u32, (foot - top).max(0) as u32)
    }
    /// The body's own top and its sides inside the padding. A scroll bar
    /// takes its room from the right, as the browser's does.
    fn page_box(&self, bar: bool) -> (i32, i32, i32) {
        let (x, end) = self.room_span();
        let (top, pad) = if self.phone() { (16, 16) } else { (20, 20) };
        (
            self.head_height() + top,
            x + pad,
            end - pad - if bar { home::BAR } else { 0 },
        )
    }
    fn search_height(&self) -> i32 {
        if self.phone() { 44 } else { 32 }
    }
    /// How tall the lists' buttons are, and how wide those without words.
    fn act_side(&self) -> i32 {
        self.screen().button(32) as i32
    }
    /// The first row's top before any scrolling, under the search and the
    /// caption.
    fn rows_top(&self) -> i32 {
        self.page_box(false).0 + self.search_height() + 32 + CAPTION
    }
    /// Where the body ends, with its padding, laid out with or without a
    /// scroll bar beside it.
    fn page_end(&self, bar: bool) -> i32 {
        let p = &self.social;
        let end = if p.home.tab == Tab::Add {
            let form = self.form(bar);
            let under = form.answer.len() as i32;
            bottom(form.input).max(bottom(form.send)) + if under > 0 { 12 + 21 * under } else { 0 }
        } else if let n @ 1.. = p.matches().len() as i32 {
            self.rows_top() + STEP * n - 2
        } else {
            self.empty(bar).end
        };
        end + FOOT
    }
    fn page_bar(&self) -> bool {
        self.page_end(false) > bottom(self.page_view())
    }
    /// How far the body can go: until its last row and the padding under it
    /// are in view.
    pub(in crate::social) fn page_max(&self) -> i32 {
        (self.page_end(self.page_bar()) - bottom(self.page_view())).max(0)
    }
    /// How far it is, within its reach as people come and go.
    pub(in crate::social) fn page_scroll(&self) -> i32 {
        self.social.home.page.clamp(0, self.page_max())
    }
    /// The body's controls at their full places in reading order: those that
    /// show, or with `whole` every one.
    fn page_items(&self, whole: bool) -> Controls {
        let p = &self.social;
        let view = self.page_view();
        let bar = self.page_bar();
        let (top, ix, iend) = self.page_box(bar);
        let up = self.page_scroll();
        let mut out = Controls::new();
        let mut put = |b: Button, r: Rect, t: &'static str| {
            let r = Rect::new(r.x, r.y - up, r.width, r.height);
            if whole || r.intersection(view).is_some() {
                out.push((b, r, t))
            }
        };
        if p.home.tab == Tab::Add {
            let form = self.form(bar);
            put(Button::Input, form.input, "");
            put(Button::Submit, form.send, web!("friends.sendInvite"));
            return out;
        }
        let width = (iend - ix).max(0) as u32;
        put(
            Button::Input,
            Rect::new(ix, top, width, self.search_height() as u32),
            "",
        );
        let rows = p.people();
        if rows.is_empty() {
            if let Some((b, r, t)) = self.empty(bar).action
                && !p.home.waiting
            {
                put(b, r, t)
            }
            return out;
        }
        let side = self.act_side();
        for (i, row) in rows.iter().enumerate() {
            let y = self.rows_top() + STEP * i as i32;
            if !whole && (y + ROW <= view.y + up || y >= bottom(view) + up) {
                continue;
            }
            let acts = acts(row, self.phone(), side);
            let mut x = iend - 8 - acts.iter().map(|(_, w, _)| w + 4).sum::<i32>() + 4;
            put(
                Button::Profile(row.user.id.clone()),
                Rect::new(ix + 8, y, (x - 12 - ix - 8).max(0) as u32, ROW as u32),
                "",
            );
            for (b, w, t) in acts {
                let y = y + (ROW - side) / 2;
                put(b, Rect::new(x, y, w as u32, side as u32), t);
                x += w + 4;
            }
        }
        out
    }
    /// The body's controls, cut to what shows of them, or with `whole` where
    /// the keyboard can take them.
    pub(super) fn page_controls(&self, out: &mut Controls, whole: bool) {
        let view = self.page_view();
        out.extend(self.page_items(whole).into_iter().filter_map(|(b, r, t)| {
            let r = if whole { r } else { r.intersection(view)? };
            Some((b, r, t))
        }));
    }
    /// A control's full place in the body, in view or not.
    pub(in crate::social) fn page_place(&self, b: &Button) -> Option<Rect> {
        self.page_items(true)
            .into_iter()
            .find(|(c, ..)| c == b)
            .map(|(_, r, _)| r)
    }

    fn form(&self, bar: bool) -> Form {
        let (top, ix, iend) = self.page_box(bar);
        let width = (iend - ix).clamp(0, MEASURE);
        let help: Vec<_> = wrap(web!("friends.addHelp"), 14, width as u32).collect();
        // The title's line, 8 px, the help and 16 px.
        let y = top + 29 + 21 * help.len() as i32 + 16;
        let send = controls::Button::new(Look::Primary, web!("friends.sendInvite"));
        let send = Place::Room.width(&send) as i32;
        let tall = if self.phone() { 44 } else { 40 };
        let high = self.screen().button(36);
        let (input, send) = if self.geometry.w < 480 {
            (
                Rect::new(ix, y, width as u32, 44),
                Rect::new(ix, y + 52, width as u32, 44),
            )
        } else if width >= 220 + 8 + send {
            // The shorter of the two stands in the middle of the other.
            let mid = |of: u32| y + (tall.max(high) - of) as i32 / 2;
            (
                Rect::new(ix, mid(tall), (width - send - 8) as u32, tall),
                Rect::new(ix + width - send, mid(high), send as u32, high),
            )
        } else {
            (
                Rect::new(ix, y, width as u32, tall),
                Rect::new(ix, y + tall as i32 + 8, send as u32, high),
            )
        };
        let answer = (self.social.friends.answer.as_ref()).map_or(vec![], |(answer, who)| {
            wrap(&invite_text(*answer, who), 14, width as u32)
                .map(str::to_owned)
                .collect()
        });
        Form {
            help,
            input,
            send,
            answer,
        }
    }
    pub(in crate::social) fn empty_words(&self) -> (&'static str, String, Moment) {
        let p = &self.social;
        let typed = p.home.query.body.trim();
        if !typed.is_empty() && p.home.tab != Tab::Pending {
            let detail = match p.home.tab {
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
            };
            return (web!("friends.queryEmptyTitle"), detail, Moment::Search);
        }
        let (title, detail, moment) = match p.home.tab {
            Tab::Online if !p.list.friends.is_empty() => (
                web!("friends.onlineEmptyTitle"),
                web!("friends.onlineEmpty"),
                Moment::Offline,
            ),
            Tab::Pending => (
                web!("friends.pendingEmptyTitle"),
                web!("friends.pendingEmpty"),
                Moment::Pending,
            ),
            Tab::Blocked => (
                web!("friends.blockedEmptyTitle"),
                web!("friends.blockedEmpty"),
                Moment::Blocked,
            ),
            _ => (
                web!("friends.allEmptyTitle"),
                web!("friends.allEmpty"),
                Moment::Invite,
            ),
        };
        (title, detail.into(), moment)
    }
    /// `.fr-empty`: in the middle of what the page has left, and never less
    /// than its own height, which the page then scrolls to.
    fn empty(&self, bar: bool) -> Empty {
        let p = &self.social;
        let (_, ix, iend) = self.page_box(bar);
        let (title, detail, moment) = self.empty_words();
        let space = (iend - ix - 48).max(0) as u32;
        let detail: Vec<_> = wrap(&detail, 14, space.min(DETAIL))
            .map(str::to_owned)
            .collect();
        let action = if !p.home.query.body.trim().is_empty() && p.home.tab != Tab::Pending {
            Some((
                Button::ClearSearch,
                web!("friends.clearSearch"),
                Look::Plain,
            ))
        } else if p.home.tab != Tab::Blocked {
            Some((Button::Invite, web!("friends.addFriend"), Look::Primary))
        } else {
            None
        };
        // The sticker trimmed of its own margin (81 px and 12 under it), the
        // title, the detail and the button, 4 px apart.
        let tall = self.act_side();
        let under = action.as_ref().map_or(0, |_| 16 + tall);
        let height = 97 + 24 + 4 + 21 * detail.len() as i32 + under;
        let top = self.rows_top() + 4;
        let room = bottom(self.page_view()) - FOOT - top;
        let full = room.max(height + 48).max(168);
        let mut y = top + (full - height) / 2;
        let middle = (ix + iend) / 2;
        let art = Rect::new(middle - 48, y - 6, 96, 96);
        y += 97;
        let title = (y, title);
        y += 28;
        let words = (y, detail);
        y += 21 * words.1.len() as i32 + 16;
        let action = action.map(|(b, t, look)| {
            let w = Place::Room.width(&worded(look, t)) as i32;
            (b, Rect::new(middle - w / 2, y, w as u32, tall as u32), t)
        });
        Empty {
            art,
            moment,
            title,
            detail: words,
            action,
            end: top + full,
        }
    }

    /// The body under the header, cut at its edges.
    pub(super) fn draw_page(&self, s: &mut Surface) {
        let view = self.page_view();
        s.with_clip(view, |s| {
            if self.social.home.tab == Tab::Add {
                self.draw_form(s)
            } else {
                self.draw_lists(s)
            }
            for (b, r, t) in self.page_items(false) {
                self.page_item(s, &b, r, t)
            }
        });
        self.paint_side_bar(s, home::List::Page);
    }
    fn draw_form(&self, s: &mut Surface) {
        let bar = self.page_bar();
        let (top, ix, iend) = self.page_box(bar);
        let y = top - self.page_scroll();
        let form = self.form(bar);
        let title = LineBox::below(16, 2080, y, 0);
        label(s, ix, title, iend, web!("friends.addFriend"), 16, INK);
        for (i, line) in form.help.iter().enumerate() {
            let y = LineBox::below(14, 2100, y, 2880 + 2100 * i as i32);
            draw(s, ix, y, line, 14, DIM);
        }
        let ok = matches!(self.social.friends.answer, Some((Invite::Sent, _)));
        let y = bottom(form.input).max(bottom(form.send)) - self.page_scroll();
        for (i, line) in form.answer.iter().enumerate() {
            let y = LineBox::below(14, 2100, y, 1180 + 2100 * i as i32);
            draw(s, ix, y, line, 14, if ok { MINT } else { RED });
        }
    }
    fn draw_lists(&self, s: &mut Surface) {
        let p = &self.social;
        let view = self.page_view();
        let bar = self.page_bar();
        let (_, ix, iend) = self.page_box(bar);
        let up = self.page_scroll();
        let rows = p.people();
        let top = self.rows_top() - up;
        // `.group-caption`: 11 px at 600, 0.08 em apart, the count's dot 4 px
        // from either side.
        let face = Face::new(11, 600).tracking(80);
        let count = rows.len().to_string();
        let mut x = ix + 8;
        let y = LineBox::below(11, 1760, top - CAPTION, 0);
        for part in [tab_name(p.home.tab).to_uppercase().as_str(), "·", &count] {
            face.draw(s, x, y, part, DIM);
            x += face.width(part) as i32 + 4;
        }
        for (i, row) in rows.iter().enumerate() {
            let r = Rect::new(
                ix,
                top + STEP * i as i32,
                (iend - ix).max(0) as u32,
                ROW as u32,
            );
            if r.intersection(view).is_none() {
                continue;
            }
            let lit = glow(s, "friends.row", &row.user.id, self.rests_on(r, view));
            self.rail_wash(s, r, 10, OVER, lit);
            let acts = acts(row, self.phone(), self.act_side());
            let end = iend - 8 - acts.iter().map(|(_, w, _)| w + 4).sum::<i32>() + 4 - 12;
            self.identity(s, r, end, row, self.rail_lit(ROOM, OVER, lit));
        }
        // Before the first answer there is nothing to say about the lists.
        if !rows.is_empty() || p.home.waiting {
            return;
        }
        let empty = self.empty(bar);
        let (w, h, pixels) = empty.moment.rgba();
        s.kept_bitmap(
            Rect::new(empty.art.x, empty.art.y - up, 96, 96),
            stellarr_ui::paint::Picture::fixed(w, h, pixels),
            false,
        );
        let mut center = |y: i32, t: &str, size: u32| {
            let x = (ix + iend - width(t, size) as i32) / 2;
            // Both at 1.5 of their size.
            let y = LineBox::below(size, 150 * size, y - up, 0);
            draw(s, x.max(ix), y, t, size, BODY)
        };
        center(empty.title.0, empty.title.1, 16);
        for (i, line) in empty.detail.1.iter().enumerate() {
            center(empty.detail.0 + 21 * i as i32, line, 14);
        }
    }
    /// One control of the body at its full place.
    fn page_item(&self, s: &mut Surface, b: &Button, r: Rect, t: &str) {
        let p = &self.social;
        let hot = self.rests_on(r, self.page_view());
        let focus = p.home.focus.as_ref() == Some(b);
        let kit = self.kit(Place::Room, ROOM);
        let at = controls::State {
            hot,
            down: p.pressed.as_ref() == Some(b),
            focus,
            off: false,
        };
        match b {
            Button::Input if p.home.tab == Tab::Add => {
                let refused = p.friends.answer.as_ref();
                let refused = refused.is_some_and(|(a, _)| *a != Invite::Sent);
                let edge = if refused {
                    self.appearance.tones.danger_line
                } else if hot {
                    self.appearance.tones.line_strong
                } else {
                    LINE
                };
                let look = home::Look {
                    hint: web!("friends.usernameExample"),
                    edge: Some(s.ease("friends.add.edge", (), edge, FAST)),
                    keys: p.home.typing,
                };
                let line = home::SideLine::name(&p.friends.add, self.side_ime(b), r, self.phone());
                self.side_field(s, r, &line, &look);
            }
            Button::Input => {
                let lit = glow(s, "friends.find", (), hot);
                let hint = web!("friends.searchPlaceholder");
                let line = home::SideLine::search(&p.home.query, self.side_ime(b), r);
                self.side_search(s, r, &line, hint, lit, p.home.typing);
            }
            Button::Submit => {
                let sending = p.friends.asked.iter().any(|op| matches!(op, Op::Invite(_)));
                let off = p.friends.add.body.trim().is_empty() || sending;
                let button = controls::Button::new(Look::Primary, t);
                // `.fr-add-form`: 45 % while there is nobody to send it to.
                let pose = Pose::faded(if off { 0.45 } else { 1. });
                s.group(pose, r, |s| {
                    kit.button(s, r, &button, controls::State { off, ..at })
                });
                return;
            }
            Button::Invite => return kit.button(s, r, &worded(Look::Primary, t), at),
            Button::ClearSearch => return kit.button(s, r, &worded(Look::Plain, t), at),
            Button::Menu(id)
            | Button::CallPerson(id)
            | Button::Run(Op::Open(id) | Op::Accept(id) | Op::Dismiss(id))
                if matches!(t, "dots" | "phone" | "thread" | "tick" | "x") =>
            {
                let open = t == "dots" && p.friends.menu.as_ref() == Some(id);
                let lit = glow(s, "friends.act", (t, id), hot || open);
                self.rail_wash(s, r, 6, self.appearance.tones.surface_pop, lit);
                let color = match t {
                    "tick" => self.rail_lit(BODY, MINT, lit),
                    "x" => self.rail_lit(DIM, RED, lit),
                    _ => self.rail_lit(DIM, INK, lit),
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
            }
            Button::Run(_) => {
                // The caption's 17.6 px leave the rows 0.4 px over `CAPTION`.
                let rest = -26;
                let button = controls::Button {
                    rest,
                    ..worded(Look::Plain, t)
                };
                return kit.button(s, r, &button, at);
            }
            _ => {}
        }
        if focus {
            let radius = match b {
                Button::Profile(_) => 10,
                Button::Input => return,
                _ => 6,
            };
            self.rail_ring(s, r, radius, 2, false);
        }
    }
}
