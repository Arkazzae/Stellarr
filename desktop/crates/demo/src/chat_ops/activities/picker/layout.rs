//! Where everything of the picker stands, after the web's `.act-pick`: the
//! categories' column with the cards beside it, or on a phone the categories
//! in a row over one card to a row.
use super::*;
use crate::controls::{Button, Look, Place};
use crate::lines::{Exact, px};
use crate::shell::{mark_in, thumb_in};
use stellarr_ui::text::Face;

/// `.act-pick-nav` with its line.
const COLUMN: u32 = 252;
/// The browser's scroll bar, and the mark in the middle of its thumb.
const BAR: u32 = 8;
/// `.dlg-row`'s padding over and under, and a face of `--av-md` in it.
const OWNER: u32 = 16;
pub(super) const OWNER_FACE: u32 = 40;
/// `.act-top-row`'s mark, its padding with its border, and its gap.
const TOP_MARK: u32 = 36;
const TOP_GAP: i32 = 11;

pub(super) fn title_face() -> Face {
    Face::new(16, 650)
}
pub(super) fn banner_title() -> Face {
    Face::new(13, 600)
}
pub(super) fn full_face() -> Face {
    Face::new(12, 600)
}
pub(super) fn missing_face() -> Face {
    Face::new(14, 600)
}
/// `.sv-item`, smaller on a phone.
pub(super) fn group_face(small: bool, chosen: bool) -> Face {
    Face::new(if small { 13 } else { 14 }, if chosen { 550 } else { 450 })
}
pub(super) fn count_face() -> Face {
    Face::regular(12).tabular()
}
pub(super) fn pill_face(pill: Pill) -> Face {
    Face::new(12, if pill == Pill::Solo { 650 } else { 550 })
}
/// How wide `text` is, in hundredths of a pixel.
fn advance(face: Face, text: &str) -> i32 {
    (face.run_advance(text) * 100).div_ceil(64) as i32
}
/// The words of `text` by line, at most `space` wide.
fn lines(face: Face, text: &str, space: u32) -> Vec<String> {
    let lines = face.wrap(text, space).filter(|l| !l.is_empty());
    lines.map(str::to_owned).collect()
}
/// `n` lines of `size` px at `ratio` hundredths, in whole pixels.
pub(super) fn tall(n: usize, size: u32, ratio: u32) -> u32 {
    (n as u32 * size * ratio + 50) / 100
}
/// The top of line `i` of them.
pub(super) fn line_y(i: usize, size: u32, ratio: u32) -> i32 {
    tall(i, size, ratio) as i32
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pill {
    Launching,
    Live,
    Players,
    Solo,
}
/// One card's parts, in screen coordinates. A cover is a fraction of a pixel
/// tall and so is a line, so what stands under them is between two pixels.
pub(super) struct Card {
    pub(super) index: usize,
    pub(super) rect: Rect,
    pub(super) art: Rect,
    /// The row of its mark and name.
    pub(super) head: Exact,
    pub(super) description: Vec<String>,
    pub(super) pills: Vec<(Pill, Exact, String)>,
    /// Where the category's word stands, after the pills.
    pub(super) category: Option<(Exact, &'static str)>,
    /// Why it cannot run here, from its hundredth of a pixel on.
    pub(super) unsupported: Option<(i32, Vec<String>)>,
    pub(super) reason: Option<(i32, Vec<String>)>,
}
pub(super) type TopButton = (Target, Rect, &'static str, Look);
pub(super) struct Top {
    pub(super) row: Rect,
    /// The words over the row, and their top.
    pub(super) caption: Option<(i32, &'static str)>,
    pub(super) install: String,
    pub(super) name: String,
    pub(super) detail: Vec<String>,
    /// Where the words beside the mark end.
    pub(super) end: i32,
    pub(super) buttons: Vec<TopButton>,
    /// "Full", or why joining cannot work here, and where it starts.
    pub(super) note: Option<(String, i32, i32)>,
}
/// What happened to the list, and when it tries again.
pub(super) struct Banner {
    pub(super) rect: Rect,
    pub(super) title: Vec<String>,
    pub(super) detail: Vec<String>,
    /// "Try now"; none while there is no connection to try over.
    pub(super) retry: Option<Rect>,
}
pub(super) struct Empty {
    pub(super) rect: Rect,
    pub(super) title: (i32, Vec<String>),
    pub(super) detail: (i32, Vec<String>),
    /// The owner's row and its button, for everyone but the owner.
    pub(super) owner: Option<(Rect, Rect)>,
    /// The owner's own way to the instance's panel.
    pub(super) cockpit: Option<Rect>,
}
pub(super) struct Missing {
    pub(super) rect: Rect,
    pub(super) icon_y: i32,
    pub(super) words: (i32, Vec<String>),
    pub(super) clear: Rect,
}
/// What scrolls in the main column.
#[derive(Default)]
pub(super) struct Content {
    pub(super) banner: Option<Banner>,
    pub(super) top: Option<Top>,
    pub(super) cards: Vec<Card>,
    pub(super) skeleton: Vec<Exact>,
    pub(super) empty: Option<Empty>,
    pub(super) missing: Option<Missing>,
    pub(super) note: Option<(Rect, Vec<String>)>,
    height: u32,
}
/// A scroll bar's track and its thumb, as tall as the share in sight.
#[derive(Clone, Copy)]
pub(super) struct Bar {
    pub(super) track: Rect,
    pub(super) thumb: Rect,
    pub(super) most: u32,
}
impl Bar {
    fn new(view: Rect, at: u32, most: u32) -> Option<Self> {
        if most == 0 || view.height == 0 {
            return None;
        }
        let track = Rect::new(
            view.x + view.width as i32 - BAR as i32,
            view.y,
            BAR,
            view.height,
        );
        let h = view.height as i32;
        let tall = thumb_in(h, h + most as i32).clamp(18.min(h), h) as u32;
        let free = u64::from(view.height - tall);
        let y = (free * u64::from(at.min(most)) / u64::from(most)) as i32;
        Some(Self {
            track,
            thumb: Rect::new(track.x, track.y + y, BAR, tall),
            most,
        })
    }
    /// The painted mark: 3 px in the middle of the thumb, at most 48 long.
    pub(super) fn mark(&self) -> Rect {
        let t = self.thumb;
        let (down, h) = mark_in(t.height as i32);
        Rect::new(t.x + (BAR as i32 - 3) / 2, t.y + down, 3, h as u32)
    }
    /// How far it is scrolled once the thumb's top is at `y`.
    pub(super) fn at(&self, y: i32) -> u32 {
        let free = self.track.height.saturating_sub(self.thumb.height).max(1);
        let y = (y - self.track.y).clamp(0, free as i32) as u64;
        (y * u64::from(self.most) / u64::from(free)) as u32
    }
}
pub(in crate::chat_ops::activities) struct Layout {
    pub(super) small: bool,
    /// The cards are there only to read.
    pub(super) stale: bool,
    pub(in crate::chat_ops::activities) sheet: Rect,
    pub(super) nav: Rect,
    pub(super) close: Rect,
    /// The sheet's name and the lines on where it starts an activity.
    pub(super) title: (i32, i32),
    pub(super) place: Vec<String>,
    pub(super) search: Option<Rect>,
    pub(super) caption: Option<i32>,
    pub(super) groups: Vec<(usize, Rect)>,
    /// How far under its pixel each of them starts, in 64ths of one.
    pub(super) under: i32,
    /// The box the categories move in, and how far: sideways in their row
    /// on a phone, up in a column too low for them.
    pub(in crate::chat_ops::activities) strip: Option<(Rect, u32)>,
    pub(super) heading: (i32, i32),
    pub(super) hint: (i32, Vec<String>),
    pub(in crate::chat_ops::activities) body: Rect,
    pub(super) content: Content,
    /// The scroll bars of the cards and of the column.
    pub(super) bar: Option<Bar>,
    pub(super) column: Option<Bar>,
}
impl Layout {
    /// Each card with where its category word ends.
    #[cfg(test)]
    pub(in crate::chat_ops::activities) fn category_ends(&self) -> Vec<(Rect, i32)> {
        let ends = self
            .content
            .cards
            .iter()
            .filter_map(|c| c.category.map(|(at, _)| (c.rect, px(at.x + at.w))));
        ends.collect()
    }
    pub(super) fn max_scroll(&self) -> u32 {
        self.content.height.saturating_sub(self.body.height)
    }
    /// Targets in reading order, with their boxes.
    pub(in crate::chat_ops::activities) fn targets(&self) -> Vec<(Target, Rect)> {
        let c = &self.content;
        let mut out = vec![];
        out.extend(self.search.map(|r| (Target::Search, r)));
        out.extend(self.groups.iter().map(|(i, r)| (Target::Group(*i), *r)));
        out.push((Target::Close, self.close));
        let retry = c.banner.as_ref().and_then(|b| b.retry);
        out.extend(retry.map(|r| (Target::Retry, r)));
        if let Some(t) = &c.top {
            out.extend(t.buttons.iter().map(|(t, r, ..)| (*t, *r)))
        }
        if let Some(e) = &c.empty {
            out.extend(e.owner.map(|(_, r)| (Target::Write, r)));
            out.extend(e.cockpit.map(|r| (Target::Cockpit, r)));
        }
        out.extend(c.missing.as_ref().map(|m| (Target::Clear, m.clear)));
        for c in c.cards.iter().filter(|_| !self.stale) {
            out.push((Target::Card(c.index), c.rect));
            let solo = c.pills.iter().find(|(p, ..)| *p == Pill::Solo);
            out.extend(solo.map(|(_, r, _)| (Target::Solo(c.index), r.rect())));
        }
        out
    }
    /// The part of `t`'s box that is in sight.
    pub(super) fn seen(&self, t: Target, r: Rect) -> Option<Rect> {
        match t {
            Target::Close => Some(r),
            Target::Search if self.small => Some(r),
            Target::Search | Target::Group(_) => match self.strip {
                Some((row, _)) => r.intersection(row),
                None => Some(r),
            },
            _ => r.intersection(self.body),
        }
    }
    pub(super) fn hit(&self, (x, y): (i32, i32)) -> Option<Target> {
        if !self.sheet.contains(x, y) {
            return Some(Target::Close);
        }
        let on = |b: &Option<Bar>| b.is_some_and(|b| b.track.contains(x, y));
        if on(&self.bar) || on(&self.column) {
            return None;
        }
        // The Solo pill lies over its card.
        let mut over = self.targets().into_iter().rev();
        let seen = |t, r| self.seen(t, r).is_some_and(|r| r.contains(x, y));
        over.find(|(t, r)| seen(*t, *r)).map(|(t, _)| t)
    }
}

/// Lays the main column's content out from the top, 16 px apart, in
/// hundredths of a pixel.
struct Flow {
    y: i32,
    gap: i32,
    /// How tall a small button is.
    act: u32,
}
impl Flow {
    /// The top of a part `h` tall.
    fn exact(&mut self, h: i32) -> i32 {
        let at = self.y;
        self.y += h + self.gap;
        at
    }
    /// The pixel a part starts at that is `h` whole ones tall.
    fn add(&mut self, h: u32) -> i32 {
        px(self.exact(100 * h as i32))
    }
}
fn small_button(label: &str) -> u32 {
    Place::Room.width(&Button::new(Look::Plain, label).small())
}

impl ChatScene {
    pub(in crate::chat_ops::activities) fn picker_layout(&self) -> Layout {
        self.lay_picker(self.activity.picker.as_deref().unwrap())
    }
    pub(super) fn lay_picker(&self, p: &Picker) -> Layout {
        let g = &self.geometry;
        let small = g.w < 768;
        // `.am-card`: the window less 32 px on every side, inside a line.
        let sheet = if small {
            Rect::new(0, 0, g.w, g.h)
        } else {
            let w = 1120.min(g.w.saturating_sub(64));
            let h = 800.min(g.h.saturating_sub(64));
            let (x, y) = ((g.w - w) as i32 / 2, (g.h - h) as i32 / 2);
            Rect::new(x, y, w, h)
        };
        let line = u32::from(!small);
        let (left, top) = (sheet.x + line as i32, sheet.y + line as i32);
        let (inner_w, inner_h) = (
            sheet.width.saturating_sub(2 * line),
            sheet.height.saturating_sub(2 * line),
        );
        let entries = p.entries();
        let tabs = p.tabs();
        let searched = entries.len() >= SEARCH_FROM;
        let place = if p.voice() {
            tr_fmt!("Na kanale {}", "On {}", "Auf {}", p.channel)
        } else {
            web!("activities.placeSolo").to_owned()
        };
        // `.act-pick-nav`: 24 px over its content, 16 on a phone, 12 beside.
        let nav_w = if small { inner_w } else { COLUMN };
        let beside = if small { 10 + 48 } else { 10 + 10 + 1 };
        let place = lines(Face::regular(12), &place, nav_w.saturating_sub(24 + beside));
        let pad = if small { 16 } else { 24 };
        // In hundredths of a pixel, as the lines of the column add up.
        let mut y = 100 * (pad + 2 + 14 + 2) + 2080 + place.len() as i32 * 1620;
        let search = searched.then(|| {
            let h = if small || self.shell.coarse { 44 } else { 38 };
            let r = Rect::new(14, px(y), nav_w.saturating_sub(28 + line), h);
            y += 100 * (h as i32 + 4 + 2);
            r
        });
        let mut groups = vec![];
        let mut caption = None;
        let mut most = 0;
        let mut under = 0;
        let row = if small || self.shell.coarse { 44 } else { 34 };
        let count = |key: &str| entries.iter().filter(|e| Picker::in_group(e, key)).count();
        if tabs.is_empty() {
            y -= 200;
        } else if small {
            let mut x = 0;
            for (i, key) in tabs.iter().enumerate() {
                let words = group_face(true, i == p.group).width(group_name(key));
                let w = 26 + words + 8 + count_face().width(&count(key).to_string());
                groups.push((i, Rect::new(x, px(y), w, row)));
                x += w as i32 + 2;
            }
            most = ((x - 2).max(0) as u32).saturating_sub(nav_w.saturating_sub(24));
            y += 100 * row as i32;
        } else {
            caption = Some(px(y) + 12);
            y += 1200 + 1920 + 600 + 200;
            under = (y - 100 * px(y)) * 64 / 100;
            for i in 0..tabs.len() {
                groups.push((i, Rect::new(12, px(y), nav_w - 25, row)));
                y += 100 * (row as i32 + 2);
            }
            y -= 200;
        }
        let y = px(y);
        let nav_h = if small {
            y as u32 + 8
        } else {
            most = (y as u32 + 24).saturating_sub(inner_h);
            inner_h
        };
        let nav = Rect::new(left, top, nav_w, nav_h);
        let shift = p.shift.min(most) as i32;
        // The column scrolls as a whole, the row on a phone alone.
        let (dx, dy) = if small { (12 - shift, 0) } else { (0, -shift) };
        let placed =
            |r: Rect, dx: i32| Rect::new(left + r.x + dx, top + r.y + dy, r.width, r.height);
        let strip = if small {
            let first = groups.first().map(|(_, r)| r.y);
            let room = nav_w.saturating_sub(24);
            first.map(|y| (Rect::new(left + 12, top + y, room, row), most))
        } else {
            (most > 0).then_some((nav, most))
        };
        let column = if small {
            None
        } else {
            let view = Rect::new(nav.x, nav.y, nav.width - 1, nav.height);
            Bar::new(view, p.shift, most)
        };
        let narrower = if column.is_some() { BAR } else { 0 };
        let groups: Vec<_> = groups
            .into_iter()
            .map(|(i, r)| {
                let r = placed(r, dx);
                (i, Rect::new(r.x, r.y, r.width - narrower, r.height))
            })
            .collect();
        let search = search.map(|r| {
            let r = placed(r, 0);
            Rect::new(r.x, r.y, r.width - narrower, r.height)
        });
        // The main column's head: `.act-pick-head`.
        let (main_x, main_y, main_w) = if small {
            (left, top + nav_h as i32 + 1, inner_w)
        } else {
            (left + nav_w as i32, top, inner_w.saturating_sub(nav_w))
        };
        let (side, over) = if small { (16, 16) } else { (32, 28) };
        let after = if small { 16 } else { 64 };
        let (size, inset) = if small { (44, 12) } else { (36, 18) };
        let close = Rect::new(
            main_x + main_w as i32 - inset - size as i32,
            main_y + inset,
            size,
            size,
        );
        let hint = if p.voice() {
            web!("activities.hintVoice")
        } else {
            web!("activities.hintSolo")
        };
        let space = main_w.saturating_sub(side as u32 + after);
        let hint = lines(Face::regular(13), hint, space);
        let heading = (main_x + side, main_y + over);
        let hint_y = heading.1 + 25 + 4;
        // `.act-body`, down to the sheet's edge.
        let body_top = 100 * hint_y + hint.len() as i32 * 1885;
        let body_y = px(body_top);
        let bottom = top + inner_h as i32;
        let body = Rect::new(main_x, body_y, main_w, (bottom - body_y).max(0) as u32);
        let lay =
            |bar: u32, scroll: u32| self.picker_content(p, (body, body_top), (small, bar), scroll);
        let mut content = lay(0, p.scroll);
        let narrower = if content.height > body.height {
            content = lay(BAR, p.scroll);
            BAR
        } else {
            0
        };
        // One that got shorter meanwhile ends where its last row does.
        let most = content.height.saturating_sub(body.height);
        if p.scroll > most {
            content = lay(narrower, most);
        }
        let bar = Bar::new(body, p.scroll, most);
        Layout {
            small,
            stale: self.picker_stale(p),
            sheet,
            nav,
            close,
            title: (left + 22, top + pad + dy),
            place,
            search,
            caption: caption.map(|y| top + y + dy),
            groups,
            under,
            strip,
            heading,
            hint: (hint_y, hint),
            body,
            content,
            bar,
            column,
        }
    }
    /// What `body` scrolls, from its `top` in hundredths of a pixel, beside a
    /// scroll bar as wide as `bar`.
    fn picker_content(
        &self,
        p: &Picker,
        (body, top): (Rect, i32),
        (small, bar): (bool, u32),
        scroll: u32,
    ) -> Content {
        let (side, over, under) = if small { (16, 14, 20) } else { (32, 20, 28) };
        let x = body.x + side;
        let cw = body.width.saturating_sub(2 * side as u32 + bar);
        let start = top - 100 * scroll as i32;
        let mut flow = Flow {
            y: start + 100 * over,
            gap: 1600,
            act: self.screen().button(32),
        };
        let mut c = Content {
            banner: self.picker_banner(p, x, cw, &mut flow),
            top: self.top_row(p, x, cw, small, &mut flow),
            ..Content::default()
        };
        let gap = if small { 12 } else { 16 };
        let columns = if small {
            1
        } else {
            ((cw + gap) / (220 + gap)).max(1)
        };
        let gap = 100 * gap as i32;
        // The cards share the row evenly, whatever is left over by three.
        let shared = 100 * cw as i32 + gap;
        let w = (shared / columns as i32 - gap).max(0);
        let place = |at: usize, y: i32, h: i32| Exact {
            x: 100 * x + at as i32 * shared / columns as i32,
            y,
            w,
            h,
        };
        let waiting = p.library.is_none() && p.failure.is_none() && !self.activity_offline();
        if waiting {
            let h = cover(w) + 6000;
            let mut y = flow.y;
            for i in 0..3u32 {
                let (row, at) = (i / columns, (i % columns) as usize);
                if at == 0 && row > 0 {
                    flow.y += gap - flow.gap;
                }
                if at == 0 {
                    y = flow.exact(h);
                }
                c.skeleton.push(place(at, y, h));
            }
        } else if let Some(library) = &p.library {
            let shown = p.shown();
            if library.activities.is_empty() {
                c.empty = Some(empty_state(p, library, x, cw, &mut flow));
            } else if shown.is_empty() {
                c.missing = Some(missing(p, x, cw, &mut flow));
            }
            for (i, row) in shown.chunks(columns as usize).enumerate() {
                if i > 0 {
                    flow.y += gap - flow.gap;
                }
                let cards: Vec<_> = row.iter().map(|&i| self.card_size(p, i, w)).collect();
                let h = cards.iter().map(|c| c.height).max().unwrap_or(0);
                let y = flow.exact(h);
                for (at, (&index, size)) in row.iter().zip(cards).enumerate() {
                    c.cards.push(self.card(p, index, place(at, y, h), size));
                }
            }
            if !p.voice() && !library.voice_only.is_empty() {
                let words = lines(Face::regular(12), &voice_only(&library.voice_only), cw);
                let h = tall(words.len(), 12, 145);
                c.note = Some((Rect::new(x, flow.add(h), cw, h), words));
            }
        }
        // An empty column keeps its padding alone.
        let end = (flow.y - flow.gap).max(start + 100 * over);
        c.height = crate::lines::tall(start, end + 100 * under - start);
        c
    }
    fn picker_banner(&self, p: &Picker, x: i32, cw: u32, flow: &mut Flow) -> Option<Banner> {
        let offline = self.activity_offline();
        let failure = p.failure.as_ref().filter(|_| !offline);
        if !offline && failure.is_none() {
            return None;
        }
        let (title, detail) = match failure {
            None => (
                web!("activities.reconnecting"),
                web!("activities.reconnectingDetail").to_owned(),
            ),
            Some(f) => (web!("activities.serverDown"), self.retry_words(f)),
        };
        let button = failure.map(|_| small_button(web!("activities.retryNow")));
        // Its border and padding, the icon and a gap, then the button's.
        let space = cw.saturating_sub(30 + 28 + button.map_or(0, |w| w + 12));
        let title = lines(banner_title(), title, space);
        let detail = lines(Face::regular(13), &detail, space);
        let words = tall(title.len() + detail.len(), 13, 140) + 2;
        let act = flow.act;
        let h = 26 + words.max(button.map_or(16, |_| act));
        let rect = Rect::new(x, flow.add(h), cw, h);
        let retry = button.map(|w| {
            let right = x + cw as i32 - 15;
            Rect::new(right - w as i32, rect.y + (h - act) as i32 / 2, w, act)
        });
        Some(Banner {
            rect,
            title,
            detail,
            retry,
        })
    }
    /// When the list is asked for again, and the error the server gave.
    pub(super) fn retry_words(&self, f: &Failure) -> String {
        let seconds = f.retry_at.map_or(1, |t| {
            t.saturating_sub(self.activity.clock).div_ceil(1000).max(1)
        });
        if f.status == 0 {
            let words = tr_fmt!(
                "Kolejna próba za {} s.",
                "Next try in {} s.",
                "Nächster Versuch in {} s.",
                seconds
            );
            // Nothing was asked for a reason only the app knows.
            if f.reason == stellarr_client::NETWORK {
                words
            } else {
                format!("{words} {}", language::worker_message(f.reason))
            }
        } else {
            tr_fmt!(
                "Kolejna próba za {} s. Błąd {}.",
                "Next try in {} s. Error {}.",
                "Nächster Versuch in {} s. Fehler {}.",
                seconds,
                f.status
            )
        }
    }
    /// The row over the cards: what runs on the channel, to join or for its
    /// host to go back to, or your own activity in the background.
    fn top_row(&self, p: &Picker, x: i32, cw: u32, small: bool, flow: &mut Flow) -> Option<Top> {
        let a = &self.activity;
        let here = a.sessions.at(&p.place);
        let running = Some(web!("activities.runningHere"));
        let back = web!("activities.back");
        let (caption, install, name, detail, buttons, note) =
            if let Some(s) = here.filter(|_| p.change) {
                // The host came to swap what runs here: it stays one click away.
                let others = self.others_inside(p);
                let detail = if others.is_empty() {
                    web!("activities.youHost").to_owned()
                } else {
                    tr_fmt!(
                        "Prowadzisz. W środku też {}.",
                        "You host. Also inside: {}.",
                        "Sie leiten die Aktivität. Ebenfalls dabei: {}.",
                        listed(&others)
                    )
                };
                let (install, title) = (s.handle.install.clone(), s.handle.title.clone());
                let buttons = vec![(Target::Show, back, Look::Plain)];
                (running, install, title, detail, buttons, None)
            } else if p.voice() {
                let live = p.library.as_ref()?.live.as_ref()?;
                if here.is_some() {
                    return None;
                }
                let entry = p.entries().iter().find(|e| e.install == live.install);
                let name = entry.map_or(&live.name, |e| &e.name).clone();
                let why = entry.map_or(Some(web!("activities.unsupported.desktop")), |e| {
                    self.unsupported(e)
                });
                let (buttons, note) = if let Some(why) = why {
                    (vec![], Some(why))
                } else if live.full(&self.shell.me_id) {
                    (vec![], Some(web!("activities.full")))
                } else {
                    let join = (Target::Join, web!("activities.join"), Look::Primary);
                    (vec![join], None)
                };
                let detail = inside(live.participants.len());
                (running, live.install.clone(), name, detail, buttons, note)
            } else {
                let s = a.sessions.on(Side::Own)?;
                let detail = web!("activities.runningBackground").to_owned();
                let buttons = vec![
                    (Target::Stop, web!("activities.close"), Look::Plain),
                    (Target::Show, back, Look::Primary),
                ];
                let (install, title) = (s.handle.install.clone(), s.handle.title.clone());
                (None, install, title, detail, buttons, None)
            };
        let button = |label: &str, look: Look| Place::Room.width(&Button::new(look, label).small());
        let wide = |(_, label, look): &(Target, &'static str, Look)| button(label, *look) + 8;
        let mut acts = buttons.iter().map(wide).sum::<u32>().saturating_sub(8);
        let note_w = note.map_or(0, |n| full_face().width(n));
        acts = acts.max(note_w);
        let text = cw.saturating_sub(26 + TOP_MARK + TOP_GAP as u32);
        let text = if small {
            text
        } else {
            text.saturating_sub(acts + TOP_GAP as u32)
        };
        let detail = lines(Face::regular(12), &detail, text);
        let words = 18 + tall(detail.len(), 12, 130);
        // On a phone what can be done stands under it, at the right.
        let under = small && acts > 0;
        let act_h: u32 = if buttons.is_empty() { 19 } else { flow.act };
        let first = words.max(TOP_MARK).max(if under { 0 } else { act_h });
        let mut row_h = 22 + first;
        if under {
            row_h += TOP_GAP as u32 + act_h;
        }
        let head: u32 = if caption.is_some() { 27 } else { 0 };
        let y = flow.add(head + row_h);
        let row = Rect::new(x, y + head as i32, cw, row_h);
        let mid = if under {
            row.y + 11 + first as i32 + TOP_GAP + act_h as i32 / 2
        } else {
            row.y + row_h as i32 / 2
        };
        let mut right = x + cw as i32 - 13;
        let mut placed: Vec<_> = buttons
            .into_iter()
            .rev()
            .map(|(t, label, look)| {
                let w = button(label, look);
                right -= w as i32;
                let r = Rect::new(right, mid - act_h as i32 / 2, w, act_h);
                right -= 8;
                (t, r, label, look)
            })
            .collect();
        placed.reverse();
        let note = note.map(|n| (n.to_owned(), right - note_w as i32, mid - 10));
        Some(Top {
            row,
            caption: caption.map(|c| (y, c)),
            install,
            name,
            detail,
            end: row.x + 13 + TOP_MARK as i32 + TOP_GAP + text as i32,
            buttons: placed,
            note,
        })
    }
    /// A card's parts at a width, and how tall they stand, all in hundredths
    /// of a pixel.
    fn card_size(&self, p: &Picker, index: usize, w: i32) -> CardSize {
        let e = &p.entries()[index];
        let space = (w - 2800).max(0);
        let inner = space as u32 / 100;
        let mut description = lines(Face::regular(13), e.summary(), inner);
        if description.len() > 2 {
            description.truncate(2);
            description[1] = fit(&format!("{}…", description[1]), 13, inner);
        }
        // The category flows after the pills and wraps as they do.
        let mut places = vec![];
        let (mut x, mut y) = (0, 0);
        let mut put = |w: i32| {
            if x > 0 && x + w > space {
                x = 0;
                y += 3000;
            }
            places.push(Exact { x, y, w, h: 2400 });
            x += w + 600;
        };
        let pills = self.pills(p, e);
        for (pill, label) in &pills {
            put(pill_width(*pill, label));
        }
        let category = category_of(e);
        if let Some(c) = category {
            put(advance(Face::regular(12), c));
        }
        let pills_h = y + 2400;
        let unsupported = self
            .unsupported(e)
            .map(|why| lines(Face::regular(12), why, inner));
        let reason = p.refusal(&e.install).map(|why| {
            let why = language::worker_message(why);
            lines(Face::regular(12), why, inner.saturating_sub(20))
        });
        let extra = |l: &Option<Vec<String>>| l.as_ref().map_or(0, |l| under_pills(l));
        let head = if e.author.is_some() {
            NAME + AUTHOR
        } else {
            MARK
        };
        let height = cover(w)
            + 1200
            + head
            + 800
            + description.len() as i32 * 1820
            + 1200
            + pills_h
            + 1400
            + extra(&unsupported)
            + extra(&reason);
        CardSize {
            height,
            head,
            description,
            pills,
            category,
            places,
            pills_h,
            unsupported,
            reason,
        }
    }
    fn pills(&self, p: &Picker, e: &Entry) -> Vec<(Pill, String)> {
        let mut out = vec![];
        let starting = self.activity.launching.as_ref();
        if starting.is_some_and(|(_, i)| *i == e.install) {
            out.push((Pill::Launching, web!("activities.launching").to_owned()))
        }
        let live = p.library.as_ref().and_then(|l| l.live.as_ref());
        if let Some(live) = live.filter(|l| p.voice() && l.install == e.install) {
            out.push((Pill::Live, inside(live.participants.len())))
        }
        out.push((Pill::Players, players(e.min_players, e.seats)));
        if p.voice() && e.solo && !p.change {
            out.push((Pill::Solo, web!("activities.soloPill").to_owned()))
        }
        out
    }
    fn card(&self, p: &Picker, index: usize, at: Exact, size: CardSize) -> Card {
        debug_assert!(index < p.entries().len());
        let art = Exact {
            h: cover(at.w),
            ..at
        };
        let head = Exact {
            x: at.x + 1400,
            y: art.y + art.h + 1200,
            w: (at.w - 2800).max(0),
            h: size.head,
        };
        // From the bottom: why it was refused, why it cannot run, the pills.
        let mut bottom = at.y + at.h;
        let mut over = |l: Option<Vec<String>>| {
            l.map(|l| {
                bottom -= under_pills(&l);
                (bottom, l)
            })
        };
        let reason = over(size.reason);
        let unsupported = over(size.unsupported);
        let y = bottom - 1400 - size.pills_h;
        let mut places = size.places.into_iter().map(|r| Exact {
            x: head.x + r.x,
            y: y + r.y,
            ..r
        });
        let pills = size
            .pills
            .into_iter()
            .zip(&mut places)
            .map(|((pill, label), r)| (pill, r, label))
            .collect();
        let category = size.category.zip(places.next());
        Card {
            index,
            rect: at.rect(),
            art: art.rect(),
            head,
            description: size.description,
            pills,
            category: category.map(|(word, at)| (at, word)),
            unsupported,
            reason,
        }
    }
}
/// `aspect-ratio: 16 / 9`.
pub(super) const fn cover(w: i32) -> i32 {
    w * 9 / 16
}
/// A card's mark, and beside it the lines of its name and its author.
pub(super) const MARK: i32 = 3200;
pub(super) const NAME: i32 = 1950;
pub(super) const AUTHOR: i32 = 1620;
/// The lines under the pills, and the space under them.
fn under_pills(lines: &[String]) -> i32 {
    lines.len() as i32 * 1680 + 1400
}
struct CardSize {
    height: i32,
    head: i32,
    description: Vec<String>,
    pills: Vec<(Pill, String)>,
    category: Option<&'static str>,
    /// Where the pills and the category stand, from the first one's corner.
    places: Vec<Exact>,
    pills_h: i32,
    unsupported: Option<Vec<String>>,
    reason: Option<Vec<String>>,
}
/// `.act-state`: what activities are, and who can add them.
fn empty_state(p: &Picker, library: &Library, x: i32, cw: u32, flow: &mut Flow) -> Empty {
    let (title, detail) = empty_words(p, library);
    let inner = cw.saturating_sub(16);
    let title = lines(title_face(), title, inner);
    let zero = Face::regular(13).run_advance("0");
    let most = (zero * 48 / 64) as u32;
    let detail = lines(Face::regular(13), detail, inner.min(most));
    let title_y = 28 + 26 + 10;
    let detail_y = title_y + tall(title.len(), 16, 135) + 10;
    let mut y = detail_y + tall(detail.len(), 13, 150);
    let row = OWNER + OWNER_FACE.max(flow.act);
    let shows_owner = !library.viewer_is_owner && library.owner.is_some();
    let owner = shows_owner.then(|| {
        let top = y + 10 + 6;
        y = top + row;
        top
    });
    let cockpit = library.viewer_is_owner.then(|| {
        let top = y + 10;
        y = top + 36;
        top
    });
    let h = y + 28;
    let rect = Rect::new(x, flow.add(h), cw, h);
    let middle = |w: u32| x + (cw - w.min(cw)) as i32 / 2;
    let owner = owner.map(|top| {
        let w = inner.min(420);
        let r = Rect::new(middle(w), rect.y + top as i32, w, row);
        let bw = small_button(web!("activities.message"));
        let right = r.x + w as i32 - 10 - bw as i32;
        let y = r.y + (row - flow.act) as i32 / 2;
        (r, Rect::new(right, y, bw, flow.act))
    });
    let cockpit = cockpit.map(|top| {
        let w = 28 + banner_title().width(web!("activities.openCockpit"));
        Rect::new(middle(w), rect.y + top as i32, w, 36)
    });
    Empty {
        rect,
        title: (rect.y + title_y as i32, title),
        detail: (rect.y + detail_y as i32, detail),
        owner,
        cockpit,
    }
}
pub(super) fn empty_words(p: &Picker, library: &Library) -> (&'static str, &'static str) {
    let title = if p.voice() {
        web!("activities.emptyTitle")
    } else {
        web!("activities.emptySolo")
    };
    let detail = match (library.viewer_is_owner, p.voice()) {
        (true, true) => web!("activities.emptyOwner"),
        (true, false) => web!("activities.emptySoloOwner"),
        _ => web!("activities.emptyOther"),
    };
    (title, detail)
}
/// `.asset-empty`: nothing matches what is searched for.
fn missing(p: &Picker, x: i32, cw: u32, flow: &mut Flow) -> Missing {
    let words = tr_fmt!(
        "Nic nie pasuje do „{}”.",
        "Nothing matches “{}”.",
        "Keine Treffer für „{}“.",
        p.query.body.trim()
    );
    let words = lines(missing_face(), &words, cw.saturating_sub(46));
    let text = tall(words.len(), 14, 160);
    let content = 22 + 3 + 7 + text + 7 + flow.act;
    let h = 152.max(content + 46);
    let rect = Rect::new(x, flow.add(h), cw, h);
    let top = rect.y + (h - content) as i32 / 2;
    let words_y = top + 32;
    let bw = small_button(web!("activities.clearSearch"));
    Missing {
        rect,
        icon_y: top,
        words: (words_y, words),
        clear: Rect::new(
            x + (cw.saturating_sub(bw) / 2) as i32,
            words_y + text as i32 + 7,
            bw,
            flow.act,
        ),
    }
}
fn category_of(e: &Entry) -> Option<&'static str> {
    e.categories
        .as_ref()
        .and_then(|c| c.first())
        .map(|c| group_name(c))
}
fn pill_width(pill: Pill, label: &str) -> i32 {
    let icon = if pill == Pill::Players { 1800 } else { 0 };
    1800 + advance(pill_face(pill), label) + icon
}
