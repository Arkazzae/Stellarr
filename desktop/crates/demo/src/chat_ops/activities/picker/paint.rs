//! The picker as the web paints it: the sheet over the scrim, the deeper
//! column of the categories and the cards.
use super::layout::*;
use super::*;
use crate::controls::{Button, Kit, Look, Place, State, Well};
use crate::dialog;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{Face, centred, centred_in, in_input};

const CLEAR: Color = Color::rgba(0, 0, 0, 0);

/// One frame of the picker: what the pointer and the keyboard are on.
struct Frame<'a> {
    p: &'a Picker,
    l: &'a Layout,
    hover: Option<Target>,
    keyed: Option<Target>,
}
impl Frame<'_> {
    fn hot(&self, t: Target) -> bool {
        self.hover == Some(t)
    }
    fn state(&self, t: Target) -> State {
        State {
            hot: self.hot(t),
            down: self.hot(t) && self.p.pressed == Some(t),
            focus: self.keyed == Some(t),
            off: false,
        }
    }
}
/// Lines of `size` px at `ratio` hundredths from `y` on, in `ink`.
fn block(
    s: &mut Surface,
    (x, y): (i32, i32),
    lines: &[String],
    (face, ratio): (Face, u32),
    ink: Color,
) {
    let size = face.size();
    let within = centred_in(size, size * ratio, tall(1, size, ratio));
    for (i, line) in lines.iter().enumerate() {
        face.draw(s, x, y + line_y(i, size, ratio) + within, line, ink);
    }
}
/// The same, each line in the middle of `r`.
fn middle(
    s: &mut Surface,
    r: Rect,
    y: i32,
    lines: &[String],
    (face, ratio): (Face, u32),
    ink: Color,
) {
    for (i, line) in lines.iter().enumerate() {
        let x = r.x + (r.width as i32 - face.width(line) as i32) / 2;
        let y = y + line_y(i, face.size(), ratio);
        block(s, (x, y), std::slice::from_ref(line), (face, ratio), ink);
    }
}
/// `border: 1px dashed`, its corners whole.
fn dashed(s: &mut Surface, r: Rect, radius: u32, color: Color) {
    let (w, h, k) = (r.width as i32, r.height as i32, radius as i32);
    for (x, y) in [(0, 0), (w - k, 0), (0, h - k), (w - k, h - k)] {
        let corner = Rect::new(r.x + x, r.y + y, radius, radius);
        s.with_clip(corner, |s| s.border(r, radius, 1, color));
    }
    for x in (k + 3..w - k - 2).step_by(6) {
        s.fill(Rect::new(r.x + x, r.y, 3, 1), color);
        s.fill(Rect::new(r.x + x, r.y + h - 1, 3, 1), color);
    }
    for y in (k + 3..h - k - 2).step_by(6) {
        s.fill(Rect::new(r.x, r.y + y, 1, 3), color);
        s.fill(Rect::new(r.x + w - 1, r.y + y, 1, 3), color);
    }
}

impl ChatScene {
    /// Ask every frame: a closed picker leaves as it came.
    pub(in crate::chat_ops::activities) fn paint_picker(&self, s: &mut Surface) {
        let open = self.activity.picker.as_deref();
        let open = open.map(|p| (p, self.picker_layout()));
        dialog::show(
            s,
            "activity picker",
            &dialog::SHORT,
            self.appearance.tones.scrim_strong,
            open.map(|(p, l)| (l.sheet, (p, l))),
            |s, (p, l)| {
                let hover = self.pointer.filter(|_| p.swap.is_none());
                let frame = Frame {
                    p,
                    l: &l,
                    hover: hover.and_then(|xy| l.hit(xy)),
                    keyed: p.focus.filter(|_| self.keyed(true)),
                };
                self.paint_picker_sheet(s, &frame)
            },
        );
    }
    fn paint_picker_sheet(&self, s: &mut Surface, f: &Frame) {
        let (p, l) = (f.p, f.l);
        let tones = &self.appearance.tones;
        // `.act-pick-nav`: 55% of the canvas in the sheet's own colour.
        let deep = blend(self.rail_tone(CANVAS), 55, self.rail_tone(PANEL));
        let nav = l.nav;
        if l.small {
            s.fill(l.sheet, PANEL);
            s.fill(nav, deep);
            let under = nav.y + nav.height as i32;
            s.fill(Rect::new(nav.x, under, nav.width, 1), tones.line_subtle);
        } else {
            s.shadow(l.sheet, 18, 34, 90, tones.elev_modal);
            s.rounded(l.sheet, 18, PANEL);
            s.with_clip(nav, |s| s.rounded(l.sheet, 18, deep));
            let edge = nav.x + nav.width as i32 - 1;
            s.fill(Rect::new(edge, nav.y, 1, nav.height), tones.line_subtle);
            s.border(l.sheet, 18, 1, tones.line_subtle);
        }
        s.with_clip(nav, |s| self.paint_picker_nav(s, f));
        let (x, y) = l.heading;
        let tabs = p.tabs();
        let heading = tabs.get(p.group).copied().unwrap_or("all");
        let face = Face::new(20, 700);
        let end = l.close.x - 8;
        let y = y + centred_in(20, 2500, 25);
        view::label_face(s, x, y, end, group_name(heading), face, INK);
        let (y, hint) = &l.hint;
        block(s, (x, *y), hint, (Face::regular(13), 145), BODY);
        let kit = self.kit(Place::Room, PANEL);
        s.with_clip(l.body, |s| self.paint_picker_body(s, f, &kit));
        // The way out of the sheet; a press beside the sheet is one too.
        let mut close = f.state(Target::Close);
        let on = |(x, y): (i32, i32)| l.close.contains(x, y);
        close.hot &= self.pointer.is_some_and(on);
        close.down &= close.hot;
        kit.cross(s, l.close, close);
        for (bar, held) in [(&l.bar, Grip::Cards), (&l.column, Grip::Column)] {
            let Some(bar) = bar else { continue };
            let on = |(x, y): (i32, i32)| bar.thumb.contains(x, y);
            let held = p.grip.is_some_and(|(grip, _)| grip == held);
            let lit = held || p.grip.is_none() && self.pointer.is_some_and(on);
            s.fill(bar.mark(), if lit { tones.line_strong } else { LINE });
        }
    }
    fn paint_picker_nav(&self, s: &mut Surface, f: &Frame) {
        let l = f.l;
        let (x, y) = l.title;
        let title = web!("activities.title");
        title_face().draw(s, x, y + centred_in(16, 2080, 21), title, INK);
        block(s, (x, y + 23), &l.place, (Face::regular(12), 135), DIM);
        if let Some(r) = l.search {
            self.paint_picker_search(s, f, r);
        }
        if let Some(y) = l.caption {
            let words = web!("activities.categories");
            full_face().draw(s, x, y + centred(12, 19), words, DIM);
        }
        match l.strip.filter(|_| l.small) {
            // The row cuts its ends off, but not the ring over and under it.
            Some((r, _)) => {
                let row = Rect::new(r.x - 4, r.y - 4, r.width + 8, r.height + 8);
                s.with_clip(row, |s| self.paint_groups(s, f))
            }
            None => self.paint_groups(s, f),
        }
    }
    fn paint_picker_search(&self, s: &mut Surface, f: &Frame, r: Rect) {
        let p = f.p;
        let typing = p.focus == Some(Target::Search);
        let state = State {
            focus: typing,
            ..State::default()
        };
        let kit = self.kit(Place::Room, PANEL);
        kit.field(s, r, Well::Joined, state, false);
        let h = r.height as i32;
        icon(s, "search", r.x + 13, r.y + (h - 14) / 2, 14, DIM);
        let inner = Rect::new(r.x + 35, r.y, r.width.saturating_sub(48), r.height);
        let face = Face::new(if f.l.small { 16 } else { 13 }, 400);
        s.with_clip(inner, |s| {
            let y = r.y + in_input(face.size(), r.height);
            if p.query.body.is_empty() && p.preedit.is_empty() {
                face.draw(s, inner.x, y, web!("activities.search"), DIM);
            } else {
                let (before, after) = p.query.body.split_at(p.query.caret);
                let words = format!("{before}{}{after}", p.preedit);
                let caret = face.caret_x(&words, p.query.caret + p.preedit.len());
                let x = inner.x - (caret + 2).saturating_sub(inner.width) as i32;
                if typing && p.preedit.is_empty() {
                    band(s, face, &words, p.query.selection(), (x, y));
                }
                face.draw(s, x, y, &words, INK);
                if typing {
                    let caret = Rect::new(x + caret as i32, y, 1, face.size() + 4);
                    s.fill(caret, INK)
                }
            }
        });
    }
    fn paint_groups(&self, s: &mut Surface, f: &Frame) {
        let (p, l) = (f.p, f.l);
        let tabs = p.tabs();
        let ink = self.rail_tone(INK);
        // `--set-hover` and `--set-select`: 5% and 9% of the text.
        let wash = |a: u8| Color::rgba(ink.r, ink.g, ink.b, a);
        let pad = if l.small { 13 } else { 10 };
        for (i, r) in &l.groups {
            let (key, t) = (tabs[*i], Target::Group(*i));
            let on = *i == p.group;
            let hot = f.hot(t);
            let ground = wash(match (on, hot) {
                (true, _) => 23,
                (_, true) => 13,
                _ => 0,
            });
            let words = if on || hot { INK } else { BODY };
            let ground = s.ease("picker group", key, ground, FAST);
            let words = s.ease("picker group ink", key, words, FAST);
            s.rounded(*r, 8, ground);
            let of = p.entries().iter().filter(|e| Picker::in_group(e, key));
            let count = of.count().to_string();
            let right = r.x + r.width as i32 - pad;
            let from = right - count_face().width(&count) as i32;
            let face = group_face(l.small, on);
            let y = r.y + centred(face.size(), r.height);
            // The row on a phone is as wide as its words.
            let gap = if l.small { 8 } else { 11 };
            view::label_face(s, r.x + pad, y, from - gap, group_name(key), face, words);
            let y = r.y + centred(12, r.height);
            count_face().draw(s, from, y, &count, DIM);
            if f.keyed == Some(t) {
                self.kit(Place::Room, PANEL).ring(s, *r, 8);
            }
        }
    }
    fn paint_picker_body(&self, s: &mut Surface, f: &Frame, kit: &Kit) {
        let c = &f.l.content;
        let line = self.appearance.tones.line_subtle;
        if let Some(b) = &c.banner {
            s.rounded(b.rect, 10, FIELD);
            s.border(b.rect, 10, 1, line);
            let name = if b.retry.is_some() {
                "warning"
            } else {
                "refresh"
            };
            let r = b.rect;
            icon(s, name, r.x + 15, r.y + (r.height as i32 - 16) / 2, 16, DIM);
            let all = tall(b.title.len() + b.detail.len(), 13, 140) + 2;
            let (x, y) = (r.x + 43, r.y + (r.height - all) as i32 / 2);
            block(s, (x, y), &b.title, (banner_title(), 140), INK);
            let y = y + line_y(b.title.len(), 13, 140) + 2;
            block(s, (x, y), &b.detail, (Face::regular(13), 140), BODY);
            if let Some(r) = b.retry {
                let again = Button::new(Look::Plain, web!("activities.retryNow")).small();
                kit.button(s, r, &again, f.state(Target::Retry));
            }
        }
        if let Some(t) = &c.top {
            self.paint_picker_top(s, f, kit, t);
        }
        for r in &c.skeleton {
            paint_waiting(s, *r);
        }
        if let Some(e) = &c.empty {
            self.paint_picker_empty(s, f, kit, e);
        }
        if let Some(m) = &c.missing {
            let r = m.rect;
            dashed(s, r, 10, LINE);
            let x = r.x + (r.width as i32 - 22) / 2;
            icon(s, "search", x, m.icon_y, 22, LILAC);
            let (y, words) = &m.words;
            middle(s, r, *y, words, (missing_face(), 160), BODY);
            let clear = Button::new(Look::Plain, web!("activities.clearSearch")).small();
            kit.button(s, m.clear, &clear, f.state(Target::Clear));
        }
        // A list the server no longer stands behind is there to read only.
        let whole = if self.picker_stale(f.p) { 0.5 } else { 1. };
        if let Some(body) = (!c.cards.is_empty()).then_some(f.l.body) {
            s.group(Pose::faded(whole), body, |s| {
                for c in &c.cards {
                    let off = c.unsupported.is_some();
                    let seen = if off { 0.62 } else { 1. };
                    s.group(Pose::faded(seen), c.rect, |s| {
                        self.paint_activity_card(s, f, c)
                    });
                }
            });
        }
        if let Some((r, lines)) = &c.note {
            block(s, (r.x, r.y), lines, (Face::regular(12), 145), DIM);
        }
    }
    fn paint_picker_top(&self, s: &mut Surface, f: &Frame, kit: &Kit, t: &Top) {
        let r = t.row;
        if let Some((y, words)) = t.caption {
            let face = Face::new(11, 700).tracking(90);
            face.draw(s, r.x, y + centred(11, 18), words, DIM);
        }
        s.rounded(r, 10, FIELD);
        s.border(r, 10, 1, self.appearance.tones.line_subtle);
        let words = 18 + tall(t.detail.len(), 12, 130);
        let first = words.max(36);
        let top = if f.l.small {
            r.y + 11
        } else {
            r.y + (r.height - first) as i32 / 2
        };
        let y = top + (first - 36) as i32 / 2;
        self.activity_mark(s, &t.install, &t.name, r.x + 13, y, 36);
        let (x, y) = (r.x + 60, top + (first - words) as i32 / 2);
        let at = y + centred_in(14, 1820, 18);
        view::label_face(s, x, at, t.end, &t.name, Face::new(14, 550), INK);
        block(s, (x, y + 18), &t.detail, (Face::regular(12), 130), DIM);
        for (target, r, label, look) in &t.buttons {
            let button = Button::new(*look, label).small();
            kit.button(s, *r, &button, f.state(*target));
        }
        if let Some((words, x, y)) = &t.note {
            full_face().draw(s, *x, y + centred(12, 20), words, DIM);
        }
    }
    fn paint_picker_empty(&self, s: &mut Surface, f: &Frame, kit: &Kit, e: &Empty) {
        let r = e.rect;
        let x = r.x + (r.width as i32 - 26) / 2;
        icon(s, "game", x, r.y + 28, 26, LILAC);
        middle(s, r, e.title.0, &e.title.1, (title_face(), 135), INK);
        let words = (Face::regular(13), 150);
        middle(s, r, e.detail.0, &e.detail.1, words, BODY);
        let owner = f.p.library.as_ref().and_then(|l| l.owner.as_ref());
        if let (Some((r, button)), Some(owner)) = (e.owner, owner) {
            let hot = self.pointer.is_some_and(|(x, y)| r.contains(x, y));
            let ground = if hot { OVER } else { CLEAR };
            let ground = s.ease("picker owner", (), ground, FAST);
            s.rounded(r, 10, ground);
            let face = Rect::new(r.x + 10, r.y + 8, 40, 40);
            self.person_face(s, face, &owner.id, None, PANEL);
            // Two lines of `.dlg-who` in the middle of the row.
            let (x, y) = (face.x + 51, r.y + 11);
            let at = y + centred_in(14, 1820, 18);
            let bold = Face::new(14, 550);
            view::label_face(s, x, at, button.x - 11, &owner.name, bold, INK);
            let at = y + 18 + centred_in(12, 1560, 16);
            let words = web!("activities.owner");
            view::label(s, x, at, button.x - 11, words, 12, DIM);
            let write = Button::new(Look::Plain, web!("activities.message")).small();
            kit.button(s, button, &write, f.state(Target::Write));
        }
        if let Some(r) = e.cockpit {
            // `.act-link` stands on no edge.
            let ground = if f.hot(Target::Cockpit) {
                self.appearance.tones.accent_hover
            } else {
                BRAND
            };
            let ground = s.ease("picker cockpit", (), ground, FAST);
            s.rounded(r, 10, ground);
            let words = web!("activities.openCockpit");
            let y = r.y + centred(13, r.height);
            banner_title().draw(s, r.x + 14, y, words, ON_BRAND);
            if f.keyed == Some(Target::Cockpit) {
                kit.ring(s, r, 10);
            }
        }
    }
    fn paint_activity_card(&self, s: &mut Surface, f: &Frame, c: &Card) {
        let e = &f.p.entries()[c.index];
        let r = c.rect;
        let (main, solo) = (Target::Card(c.index), Target::Solo(c.index));
        let off = c.unsupported.is_some();
        // The pointer on the Solo pill is on the card too.
        let lit = !off && (f.hot(main) || f.hot(solo)) || f.keyed == Some(main);
        s.rounded(r, 14, ROOM);
        // The cover, or the icon, cropped to the card; the initials on the
        // activity's tone until one arrives.
        let art = c.art;
        let picture = e.artwork.cover.as_deref().or(e.artwork.icon.as_deref());
        if picture.is_some_and(|url| self.paint_cover(s, url, art)) {
            // `brightness(1.07)` under the pointer.
            let bright = if lit { 1f32 } else { 0. };
            let bright = s.ease("picker cover", &e.install, bright, FAST);
            if bright > 0. {
                s.fill(art, Color::rgba(255, 255, 255, (10. * bright) as u8));
            }
            s.outside_top_corners(art, 14.min(art.height), PANEL);
        } else {
            let ground = Rect::new(art.x, art.y, art.width, art.height + 14);
            let tone = oklch(0.42, 0.07, tone(&e.install));
            s.with_clip(art, |s| s.rounded(ground, 14, tone));
            let (words, face) = (initials(&e.name), Face::new(24, 700));
            let x = art.x + (art.width as i32 - face.width(&words) as i32) / 2;
            face.draw(s, x, art.y + centred(24, art.height), &words, LIGHT);
        }
        let ring = s.ease(
            "picker card",
            &e.install,
            if lit { BRAND } else { CLEAR },
            FAST,
        );
        if ring.a > 0 {
            let around = Rect::new(r.x - 2, r.y - 2, r.width + 4, r.height + 4);
            s.border(around, 16, 2, ring);
        }
        let h = c.head;
        let y = h.y + (h.height as i32 - 32) / 2;
        self.activity_mark(s, &e.install, &e.name, h.x, y, 32);
        let (x, end) = (h.x + 42, h.x + h.width as i32);
        let name = Face::new(15, 650);
        let line = if e.author.is_some() { 20 } else { h.height };
        let y = h.y + centred_in(15, 1950, line);
        view::label_face(s, x, y, end, &e.name, name, INK);
        if let Some(author) = &e.author {
            let y = h.y + 20 + centred_in(12, 1620, 16);
            view::label(s, x, y, end, &author.name, 12, DIM);
        }
        let y = h.y + h.height as i32 + 8;
        let words = (Face::regular(13), 140);
        block(s, (h.x, y), &c.description, words, BODY);
        for (pill, r, label) in &c.pills {
            let (ground, ink) = match pill {
                Pill::Launching | Pill::Live => (SOFT, LILAC),
                Pill::Solo if f.hot(solo) => (BRAND, ON_BRAND),
                Pill::Solo => (SOFT, LILAC),
                Pill::Players => (PANEL, BODY),
            };
            let (mut ground, mut ink) = (ground, ink);
            if *pill == Pill::Solo {
                ground = s.ease("picker solo", &e.install, ground, FAST);
                ink = s.ease("picker solo ink", &e.install, ink, FAST);
            }
            s.rounded(*r, 12, ground);
            let mut x = r.x + 9;
            if *pill == Pill::Players {
                icon(s, "users", x, r.y + 5, 13, ink);
                x += 18;
            }
            let y = r.y + centred(12, r.height);
            pill_face(*pill).draw(s, x, y, label, ink);
            if *pill == Pill::Solo && f.keyed == Some(solo) {
                self.rail_ring(s, *r, 12, 2, true);
            }
        }
        if let Some((x, y, word)) = c.category {
            view::label(s, x, y + centred(12, 24), end, word, 12, DIM);
        }
        let words = (Face::regular(12), 140);
        if let Some((y, lines)) = &c.unsupported {
            block(s, (h.x, *y), lines, words, DIM);
        }
        if let Some((y, lines)) = &c.reason {
            icon(s, "warning", h.x, *y + 1, 14, RED);
            block(s, (h.x + 20, *y), lines, words, RED);
        }
    }
}
/// A card of the list that is still on its way: `.act-skeleton`.
fn paint_waiting(s: &mut Surface, r: Rect) {
    s.rounded(r, 14, ROOM);
    let art = Rect::new(r.x, r.y, r.width, r.width * 9 / 16);
    let ground = Rect::new(art.x, art.y, art.width, art.height + 14);
    s.with_clip(art, |s| s.rounded(ground, 14, OVER));
    let y = art.y + art.height as i32 + 12;
    s.rounded(Rect::new(r.x + 14, y, 32, 32), 9, OVER);
    let (x, wide) = (r.x + 56, r.width.saturating_sub(70));
    s.rounded(Rect::new(x, y + 4, wide * 46 / 100, 8), 4, OVER);
    let second = Rect::new(x, y + 20, wide * 78 / 100, 8);
    s.group(Pose::faded(0.65), second, |s| s.rounded(second, 4, OVER));
}
