//! The channel panel beside the transcript, laid out as the web ChannelPanel:
//! a 52 px strip of tabs, one scrolling body per tab and the index notices.
//! Rows are wrapped once per change in `reflow_panel`, never while painting.
use super::*;
use crate::chat_ops::{Carried, ClipPart, beside_tall, plays, saves::stop_words};
use crate::controls::{Button, Look, Place, State};
use crate::shell::{BAR, Bar, Turned, into_view, pull};
use materials::Item;
use std::hash::Hash;
use std::ops::Range;
use stellarr_client::chat_ops::Attachment;
use stellarr_ui::motion::{BASE, Calm, FAST, Pose};
use stellarr_ui::text::LineBox;

pub(super) const HEAD: i32 = 52;
/// `.cp-tab.on`.
const TAB: Face = Face::new(13, 600);
const SEARCH_DELAY: u64 = 250;
const SEARCH_PAGE: u8 = 50;
const MATERIAL_PAGE: u8 = 60;
/// `.cp-row` in hundredths of a pixel: the padding, a 13 px line of 1.35 and
/// two of 12 px at 1.4.
const FILE_ROW: i32 = 1600 + META[0] + 2 * META[1];
const META: [i32; 2] = [1755, 1680];
/// The square at the head of such a row, and the round sign of a video.
const SQUARE: i32 = 38;
const PLAY: i32 = 28;
/// Over and under a sound's card: its own margin, then `.cp-audio-origin`
/// with one line, in hundredths of a pixel.
const SOUND_TOP: i32 = 6;
const ORIGIN: [i32; 3] = [400, 1760, 800];
const ORIGIN_FACE: Face = Face::new(11, 400);
/// A line of `.cp-empty`, of a line beside the search and of a refusal.
const EMPTY_LINE: i32 = 2015;
const HINT_LINE: i32 = 1950;
/// `.group-caption` over the files.
const CAPTION: Face = Face::new(11, 600).tracking(80);
const CAPTION_LINE: i32 = 1760;
const REFUSED: Face = Face::new(13, 400);
const REFUSED_LINE: i32 = 1950;
/// `.cp-index-error`, and the button in it.
const FAILED: Face = Face::new(12, 400);
const FAILED_LINE: i32 = 1740;
const RETRY: Face = Face::new(12, 600);
/// The lines of a pinned or a found message, and their heads: 13 px at 1.6
/// for the names, 15 px for what a pin is of.
const TEXT_LINE: i32 = 1950;
const HEAD_LINE: i32 = 2080;
const TAG: Face = Face::new(15, 400);
const TAG_LINE: i32 = 2400;
/// How far over and under the view the pictures of tiles and links are
/// fetched ahead.
const PICTURES_AHEAD: i32 = 300;

/// Hundredths of a pixel, as the browser puts a box on whole ones.
const fn px(hundredths: i32) -> i32 {
    (hundredths + 50) / 100
}
fn right(r: Rect) -> i32 {
    r.x + r.width as i32
}
fn bottom(r: Rect) -> i32 {
    r.y + r.height as i32
}
/// The ground under what the pointer is on, which comes and goes in
/// `--dur-fast`. `name` and `id` say whose it is, as [Surface::ease] has it.
fn wash(s: &mut Surface, name: &str, id: impl Hash, r: Rect, radius: u32, on: bool) {
    let ground = if on { OVER } else { Color::default() };
    let ground = s.ease(name, id, ground, FAST);
    s.rounded(r, radius, ground)
}

/// Something in the panel that takes the pointer or the keyboard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Target {
    Tab(usize),
    Close,
    Query,
    Row(usize),
    Unpin(usize),
    Item(usize),
    /// A part of the player of a sound among the items. A voice note's
    /// download is the link under its card.
    Sound(usize, ClipPart),
    Retry,
    More,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Notice(&'static str, bool),
    Error(&'static str, bool),
    Caption,
    Row(usize),
    Item(usize),
    More,
}

/// A target without its place in the list, and the id of what is there.
pub(super) type Press = (Target, Option<String>);

/// One block of the body, in content coordinates: x from the panel's left
/// edge, y from the top of the scrolling body.
pub(super) struct Slot {
    pub(super) kind: Kind,
    pub(super) rect: Rect,
    /// From its corner to the square of a file or a link, or to the sign of a
    /// video.
    pub(super) mark: (i32, i32),
    pub(super) lines: Vec<Range<usize>>,
}

#[derive(Default)]
pub(super) struct Layout {
    pub(super) slots: Vec<Slot>,
    pub(super) height: u32,
}

/// The web minimum counts UTF-16 units of the trimmed query.
pub(super) fn searchable(query: &str) -> bool {
    query.trim().encode_utf16().count() >= 2
}

/// The first page of a tab, if the tab has something to ask for.
pub(super) fn first_page(tab: usize, query: &str) -> Option<Op> {
    Some(match tab {
        1 => Op::Pins,
        0 if !searchable(query) => return None,
        _ => Op::Index {
            kind: match tab {
                2 => "media",
                3 => "links",
                _ => "all",
            },
            query: if tab == 0 {
                query.trim().into()
            } else {
                String::new()
            },
            cursor: None,
            limit: if tab == 0 { SEARCH_PAGE } else { MATERIAL_PAGE },
        },
    })
}

/// Wrapped lines of `text` as byte ranges. A clamped last line runs to the
/// end of the text so painting cuts it with an ellipsis.
fn lines(text: &str, size: u32, width: i32, max: usize) -> Vec<Range<usize>> {
    let base = text.as_ptr() as usize;
    let mut out: Vec<Range<usize>> = vec![];
    for line in wrap(text, size, width.max(1) as u32) {
        if out.len() == max {
            if let Some(last) = out.last_mut() {
                last.end = text.len()
            }
            break;
        }
        let start = line.as_ptr() as usize - base;
        out.push(start..start + line.len());
    }
    out
}

/// The body's blocks, one under another. Their heights add up in hundredths
/// of a pixel, as the browser's do, and land on whole ones.
struct Flow {
    slots: Vec<Slot>,
    y: i32,
    /// How tall a button is.
    button: i32,
}
impl Flow {
    fn gap(&mut self, pixels: i32) {
        self.y += 100 * pixels
    }
    /// A block `w` wide and `h` hundredths tall.
    fn put(&mut self, kind: Kind, x: i32, w: i32, h: i32, lines: Vec<Range<usize>>) {
        let (top, end) = (px(self.y), px(self.y + h));
        self.slots.push(Slot {
            kind,
            rect: Rect::new(x, top, w.max(0) as u32, (end - top) as u32),
            mark: (8, px(self.y + (h - 100 * SQUARE) / 2) - top),
            lines,
        });
        self.y += h;
    }
    fn notice(&mut self, x: i32, w: i32, text: &'static str, centred: bool) {
        let (side, around, line) = if centred {
            (12, 3600, HINT_LINE)
        } else {
            (4, 400, EMPTY_LINE)
        };
        let lines = lines(text, 13, w - 2 * side, usize::MAX);
        let h = around + line * lines.len() as i32;
        self.put(Kind::Notice(text, centred), x, w, h, lines);
    }
    /// The web's `IndexError`, with a retry button, or the pinned tab's
    /// plain line.
    fn error(&mut self, x: i32, w: i32, text: &'static str, retry: bool) {
        let (size, line, room) = if retry {
            (12, FAILED_LINE, w - 20 - retry_width() - 8)
        } else {
            (13, REFUSED_LINE, w - 20)
        };
        let lines = lines(text, size, room, usize::MAX);
        let body = line * lines.len() as i32;
        let least = if retry { 100 * self.button } else { 0 };
        self.put(
            Kind::Error(text, retry),
            x,
            w,
            1600 + body.max(least),
            lines,
        );
    }
    /// The same between the lists and what follows them.
    fn index_error(&mut self, x: i32, w: i32, text: Option<&'static str>) {
        if let Some(text) = text {
            self.gap(8);
            self.error(x + 4, w - 8, text, true);
            self.gap(8);
        }
    }
}

fn retry_width() -> i32 {
    (RETRY.width(web!("room.retry")) as i32 + 16).max(32)
}

impl Card {
    /// How tall a pin's head is: a word for what it is of is drawn at the
    /// size of the text around the panel.
    fn head_line(&self) -> i32 {
        if self.tag.is_some() {
            TAG_LINE
        } else {
            HEAD_LINE
        }
    }
}

/// `.cp-dur`: a video's length in the corner of its tile, a dark chip in
/// both themes.
fn paint_length(s: &mut Surface, tile: Rect, length: &str) {
    const FACE: Face = Face::new(11, 500).tabular();
    // The line is 17.6 px, and the tile's own border is over the corner.
    let (w, h) = (FACE.width(length) + 10, 20);
    let (x, y) = (right(tile) - 5 - w as i32, bottom(tile) - 5 - h as i32);
    s.rounded(Rect::new(x, y, w, h), 6, Color::rgba(10, 10, 10, 204));
    let ink = Color::rgba(250, 250, 250, 255);
    FACE.draw(s, x + 5, FACE.line_in(1760, y, h), length, ink);
}

impl ChannelPanel {
    /// Whether `t` shows that it has the keyboard.
    pub(crate) fn keyed(&self, t: Target) -> bool {
        self.keyboard && self.focused && self.focus == Some(t)
    }
    /// The sounds the media tab lists while it is open.
    pub(crate) fn sounds(&self) -> impl Iterator<Item = &Attachment> {
        let tab = self.open && !self.reading() && self.tab == 2;
        let items = tab.then_some(&self.items).into_iter().flatten();
        items.filter_map(Item::sound)
    }
    /// The pictures of the media's tiles and of the links near a view `tall`
    /// high, by path, what stands in for each and whether it is on the view.
    pub(crate) fn listed_pictures(
        &self,
        tall: u32,
    ) -> impl Iterator<Item = (&str, Option<&str>, bool)> {
        let tab = self.open && !self.reading() && matches!(self.tab, 2 | 3);
        let slots = tab.then_some(&self.layout.slots).into_iter().flatten();
        let (top, end) = (self.scroll as i32, (self.scroll + tall) as i32);
        slots.filter_map(move |slot| {
            let Kind::Item(i) = slot.kind else {
                return None;
            };
            let (path, blur) = match self.items.get(i)? {
                Item::Tile { preview, blur, .. } => (preview.as_deref()?, blur.as_deref()),
                Item::Link { thumb, .. } => (thumb.as_deref()?, None),
                _ => return None,
            };
            let r = slot.rect;
            let within = |by: i32| bottom(r) > top - by && r.y < end + by;
            within(PICTURES_AHEAD).then(|| (path, blur, within(0)))
        })
    }
}

impl ChatScene {
    fn panel_button(&self) -> i32 {
        if self.geometry.w < 768 { 44 } else { 32 }
    }
    fn panel_target_size(&self) -> i32 {
        if self.shell.coarse { 44 } else { 32 }
    }
    /// `.cp-inner`: as wide as the panel, and after the line that a docked
    /// one has beside the room.
    fn panel_inner(&self) -> Rect {
        let r = self.panel_rect();
        let line = i32::from(self.panel.docked(self.geometry.w));
        Rect { x: r.x + line, ..r }
    }
    /// The size of the search field's text: the web's 13 px, and the 16 of
    /// every field in a window under 768 px.
    fn query_face(&self) -> Face {
        let size = if self.geometry.w < 768 { 16 } else { 13 };
        Face::new(size, 400)
    }
    /// The button goes down in the search, or is held on from there.
    fn point_query(&mut self, x: i32, drag: bool) {
        let (field, face) = (self.query_rect(), self.query_face());
        let query = &mut self.panel.query;
        let into = x - query_left(field) + query_shift(query, field, face);
        query.point_along(&mut self.clicks, face, into, drag)
    }
    pub(crate) fn query_rect(&self) -> Rect {
        let r = self.panel_inner();
        Rect::new(
            r.x + 12,
            r.y + HEAD + 12,
            r.width.saturating_sub(24),
            self.panel_button().max(36) as u32,
        )
    }
    pub(crate) fn panel_body(&self) -> Rect {
        let r = self.panel_inner();
        let top = r.y
            + HEAD
            + if self.panel.tab == 0 {
                24 + self.query_rect().height as i32
            } else {
                0
            };
        Rect::new(r.x, top, r.width, (bottom(r) - top).max(0) as u32)
    }
    pub(crate) fn close_rect(&self) -> Rect {
        let r = self.panel_inner();
        let b = self.panel_target_size();
        Rect::new(right(r) - 8 - b, r.y + (HEAD - b) / 2, b as u32, b as u32)
    }
    /// Tab rectangles and whether the selected one shows its label. On touch
    /// the label goes when the strip would reach the close button.
    pub(crate) fn tab_rects(&self) -> ([Rect; TABS], bool) {
        let r = self.panel_inner();
        let (h, narrow) = if self.shell.coarse {
            (44, 44)
        } else {
            (30, 32)
        };
        let label = tabs()[self.panel.tab].0;
        let wide = (7 + 14 + 4 + TAB.width(label) as i32 + 7).max(narrow);
        let room = self.close_rect().x - 6 - (r.x + 10);
        let labelled = (TABS as i32 - 1) * (narrow + 2) + wide <= room;
        let mut x = r.x + 10;
        let mut out = [Rect::default(); TABS];
        for (n, rect) in out.iter_mut().enumerate() {
            let w = if n == self.panel.tab && labelled {
                wide
            } else {
                narrow
            };
            *rect = Rect::new(x, r.y + (HEAD - h) / 2, w as u32, h as u32);
            x += w + 2;
        }
        (out, labelled)
    }

    /// The scrollbar takes its 8 px from the rows once they overflow.
    pub(crate) fn reflow_panel(&mut self) {
        if !self.panel.open || self.panel.reading() {
            return;
        }
        let body = self.panel_body().height;
        let mut layout = self.lay_panel(0);
        if layout.height > body {
            layout = self.lay_panel(BAR as i32)
        }
        let p = &mut self.panel;
        p.scroll = p.scroll.min(layout.height.saturating_sub(body));
        p.layout = layout;
        let targets = self.panel_targets();
        let p = &mut self.panel;
        if p.focus.is_some_and(|t| !targets.contains(&t)) {
            p.focus = Some(if p.tab == 0 {
                Target::Query
            } else {
                Target::Tab(p.tab)
            })
        }
    }
    /// The open tab's rows, with `bar` pixels at their right left free.
    fn lay_panel(&self, bar: i32) -> Layout {
        let w = self.panel_rect().width as i32 - bar;
        let button = self.panel_button();
        let unpin = self.panel.tab == 1 && self.suggestions.allowed("manageMessages");
        let p = &self.panel;
        let tab = p.tab;
        let (x, top) = if tab == 0 { (8, 0) } else { (12, 1200) };
        let w = w - 2 * x;
        let mut flow = Flow {
            slots: vec![],
            y: top,
            button,
        };
        let loading = p.busy && !p.more || p.due.is_some();
        match tab {
            0 => {
                if loading {
                    flow.notice(x, w, web!("common.loading"), true)
                } else if !searchable(&p.query.body) {
                    flow.notice(x, w, web!("room.searchIndexHint"), true)
                } else if p.error.is_none() && p.rows.is_empty() && !p.busy {
                    flow.notice(x, w, web!("room.searchEmpty"), true)
                }
                flow.index_error(x, w, p.error);
                for (i, card) in p.rows.iter().enumerate() {
                    if i > 0 {
                        flow.gap(2)
                    }
                    let lines = lines(&card.preview, 13, w - 24, 3);
                    let detail = if card.detail.is_empty() {
                        0
                    } else {
                        300 + 1595
                    };
                    let text = TEXT_LINE * lines.len() as i32;
                    let h = 2000 + HEAD_LINE + 300 + text + detail;
                    flow.put(Kind::Row(i), x, w, h, lines);
                }
            }
            1 => {
                if let Some(e) = p.pin_error.or(p.error) {
                    flow.error(x, w, e, false);
                    flow.gap(10);
                }
                if p.rows.is_empty() && p.busy {
                    flow.notice(x, w, web!("room.loadingPins"), false)
                } else if p.rows.is_empty() && p.error.is_none() {
                    flow.notice(x, w, web!("room.noPins"), false)
                }
                for (i, card) in p.rows.iter().enumerate() {
                    if i > 0 {
                        flow.gap(2)
                    }
                    let room = w - 16 - if unpin { self.unpin_room() } else { 0 };
                    let lines = lines(&card.preview, 13, room, 2);
                    let text = TEXT_LINE * lines.len() as i32;
                    let h = 1600 + card.head_line() + 200 + text;
                    flow.put(Kind::Row(i), x, w, h, lines);
                }
            }
            _ => {
                let hint = match tab {
                    _ if loading => web!("common.loading"),
                    2 => web!("room.noMediaInChannel"),
                    _ => web!("room.noLinksInChannel"),
                };
                if p.items.is_empty() && (loading || p.error.is_none()) {
                    flow.notice(x, w, hint, false)
                }
                // Three columns 5 px apart, in hundredths of a pixel.
                let side = 100 * (w - 10) / 3;
                let mut tiles = 0;
                for (i, _) in p.items.iter().enumerate().filter(|(_, i)| i.tile()) {
                    let at = |n: i32| n * (side + 500);
                    let (left, top) = (100 * x + at(tiles % 3), flow.y + at(tiles / 3));
                    let (l, t) = (px(left), px(top));
                    let (r, b) = (px(left + side), px(top + side));
                    let mark = |edge: i32| px(edge + (side - 100 * PLAY) / 2) - px(edge);
                    flow.slots.push(Slot {
                        kind: Kind::Item(i),
                        rect: Rect::new(l, t, (r - l).max(0) as u32, (b - t).max(0) as u32),
                        mark: (mark(left), mark(top)),
                        lines: vec![],
                    });
                    tiles += 1;
                }
                if tiles > 0 {
                    flow.y += (tiles + 2) / 3 * (side + 500) - 500
                }
                let mut first = true;
                for (i, _) in p.items.iter().enumerate().filter(|(_, i)| !i.tile()) {
                    if first && tab == 2 {
                        flow.gap(16);
                        flow.put(Kind::Caption, x + 12, w - 24, CAPTION_LINE, vec![]);
                        flow.gap(6);
                    } else if !first {
                        flow.gap(2)
                    }
                    first = false;
                    let tall = p.items[i].sound().map_or(FILE_ROW, |f| {
                        let card = beside_tall(f, self.appearance.style) as i32;
                        100 * (SOUND_TOP + card) + ORIGIN.iter().sum::<i32>()
                    });
                    flow.put(Kind::Item(i), x, w, tall, vec![]);
                }
                flow.index_error(x, w, p.error);
            }
        }
        if tab != 1 && (p.next.is_some() || p.busy && p.more) {
            flow.gap(10);
            flow.put(Kind::More, x, w, 100 * button, vec![]);
        }
        flow.gap(12);
        Layout {
            slots: flow.slots,
            height: px(flow.y) as u32,
        }
    }
    pub(crate) fn scroll_side_panel(&mut self, at: i32) {
        self.panel.scroll = at as u32
    }
    /// None while everything fits.
    fn panel_scroll_bar(&self) -> Option<Bar> {
        Bar {
            view: self.panel_body(),
            tall: self.panel.layout.height as i32,
            at: self.panel.scroll as i32,
        }
        .over()
    }
    fn paint_panel_scroll_bar(&self, s: &mut Surface) {
        let Some(bar) = self.panel_scroll_bar() else {
            return;
        };
        let (x, y) = self.panel.pointer.unwrap_or((-1, -1));
        let over = bar.thumb().contains(x, y) && !self.under_layer(x, y);
        let ink = if self.panel.grab.is_some() || over {
            self.appearance.tones.line_strong
        } else {
            LINE
        };
        s.fill(bar.mark(), ink)
    }

    /// Keyboard order: the selected tab, the close button, the search field
    /// and the body's controls in reading order.
    pub(crate) fn panel_targets(&self) -> Vec<Target> {
        let p = &self.panel;
        let unpin = p.tab == 1 && self.suggestions.allowed("manageMessages");
        let mut out = vec![Target::Tab(p.tab), Target::Close];
        if p.tab == 0 {
            out.push(Target::Query)
        }
        for slot in &p.layout.slots {
            match slot.kind {
                Kind::Row(i) => {
                    out.push(Target::Row(i));
                    if unpin {
                        out.push(Target::Unpin(i))
                    }
                }
                Kind::Item(i) => match p.items.get(i).and_then(Item::sound) {
                    Some(f) => {
                        let parts = self.sound_places(i, self.slot_rect(slot));
                        let still = !self.clip_seekable(f);
                        let parts = parts.into_iter().map(|(part, _)| part);
                        let parts = parts.filter(|part| !(still && *part == ClipPart::Seek));
                        out.extend(parts.map(|part| Target::Sound(i, part)))
                    }
                    None => out.push(Target::Item(i)),
                },
                Kind::Error(_, true) => out.push(Target::Retry),
                Kind::More => out.push(Target::More),
                _ => {}
            }
        }
        out
    }

    fn slot_rect(&self, slot: &Slot) -> Rect {
        let body = self.panel_body();
        Rect {
            x: self.panel_inner().x + slot.rect.x,
            y: body.y + slot.rect.y - self.panel.scroll as i32,
            ..slot.rect
        }
    }
    /// The card of a sound in the slot at `at`.
    fn sound_card(&self, f: &Attachment, at: Rect) -> Rect {
        let tall = beside_tall(f, self.appearance.style);
        Rect::new(at.x, at.y + SOUND_TOP, at.width.min(420), tall)
    }
    /// The words under it, and where a voice note's **Pobierz** follows them.
    fn sound_origin(&self, i: usize, at: Rect) -> Option<(Rect, Option<Rect>)> {
        let Some(Item::Sound { of, when }) = self.panel.items.get(i) else {
            return None;
        };
        let card = self.sound_card(of.file(), at);
        let (x, y) = (at.x + 8, bottom(card) + px(ORIGIN[0]));
        let link = ORIGIN_FACE.width(web!("common.download")) as i32;
        let link = of.file().is_voice_message.then_some(link);
        let room = at.width as i32 - 16 - link.map_or(0, |w| w + 8);
        let words = (ORIGIN_FACE.width(when) as i32).min(room.max(0));
        let line = |x: i32, w: i32| Rect::new(x, y, w as u32, px(ORIGIN[1]) as u32);
        Some((line(x, words), link.map(|w| line(x + words + 8, w))))
    }
    /// What of sound `i`, whose slot is at `at`, takes the pointer.
    fn sound_places(&self, i: usize, at: Rect) -> Vec<(ClipPart, Rect)> {
        let Some(f) = self.panel.items.get(i).and_then(Item::sound) else {
            return vec![];
        };
        let mut places = self.clip_parts_beside(f, self.sound_card(f, at));
        let link = self.sound_origin(i, at).and_then(|(_, link)| link);
        places.extend(link.map(|r| (ClipPart::Download, r)));
        places
    }
    fn sound_beside(&self, i: usize) -> Option<&Carried> {
        match self.panel.items.get(i)? {
            Item::Sound { of, .. } => Some(of),
            _ => None,
        }
    }
    /// The download of a sound in the media under the pointer or the
    /// keyboard, with its file.
    pub(crate) fn sound_save_spot(&self) -> Option<(Rect, &str)> {
        let keyed = self.panel.focus.filter(|t| self.panel.keyed(*t));
        let t = keyed.or(self.panel_hover())?;
        let Target::Sound(i, ClipPart::Download) = t else {
            return None;
        };
        let r = self.panel_target_rect(t)?;
        Some((r, &self.sound_beside(i)?.file().id))
    }
    /// The media tab's sounds on the view, or within `ahead` pixels of it.
    pub(crate) fn sounds_beside(&self, ahead: i32) -> impl Iterator<Item = &Attachment> {
        let p = &self.panel;
        let tab = p.open && !p.reading() && p.tab == 2 && !self.social.open;
        let body = self.panel_body();
        let slots = tab.then_some(&p.layout.slots).into_iter().flatten();
        slots.filter_map(move |slot| {
            let Kind::Item(i) = slot.kind else {
                return None;
            };
            let r = self.slot_rect(slot);
            let near = bottom(r) > body.y - ahead && r.y < bottom(body) + ahead;
            p.items.get(i).filter(|_| near)?.sound()
        })
    }
    /// What a pin's button takes from its words: the gap of 2 px, its own
    /// size and its margin.
    fn unpin_room(&self) -> i32 {
        2 + self.panel_target_size() + 4
    }
    fn unpin_rect(&self, row: Rect) -> Rect {
        let b = self.panel_target_size();
        let y = row.y + (row.height as i32 - b) / 2;
        Rect::new(right(row) - 4 - b, y, b as u32, b as u32)
    }
    fn retry_rect(&self, error: Rect) -> Rect {
        let w = retry_width();
        let h = self.panel_button();
        Rect::new(
            right(error) - 10 - w,
            error.y + (error.height as i32 - h) / 2,
            w as u32,
            h as u32,
        )
    }
    /// Screen rectangle of a target, also for focus rings and scrolling.
    pub(crate) fn panel_target_rect(&self, t: Target) -> Option<Rect> {
        match t {
            Target::Tab(n) => Some(self.tab_rects().0[n]),
            Target::Close => Some(self.close_rect()),
            Target::Query => Some(self.query_rect()),
            _ => self.panel.layout.slots.iter().find_map(|slot| {
                let r = self.slot_rect(slot);
                match (slot.kind, t) {
                    (Kind::Row(i), Target::Row(j)) | (Kind::Item(i), Target::Item(j)) if i == j => {
                        Some(r)
                    }
                    (Kind::Row(i), Target::Unpin(j)) if i == j => Some(self.unpin_rect(r)),
                    (Kind::Item(i), Target::Sound(j, part)) if i == j => {
                        let mut places = self.sound_places(i, r).into_iter();
                        places.find(|(p, _)| *p == part).map(|(_, r)| r)
                    }
                    (Kind::Error(_, true), Target::Retry) => Some(self.retry_rect(r)),
                    (Kind::More, Target::More) => Some(r),
                    _ => None,
                }
            }),
        }
    }
    /// What the pointer is on in the panel's lists, which lights it.
    pub(crate) fn panel_hover(&self) -> Option<Target> {
        let p = &self.panel;
        let (x, y) = (p.pointer).filter(|_| p.open && !p.reading() && p.grab.is_none())?;
        self.panel_target_at(x, y)
    }
    /// Over the panel or its thread, which have a pointer of their own.
    pub(crate) fn panel_cursor(&self) -> Option<Cursor> {
        let p = &self.panel;
        let behind = self.shell.drawer || self.overlay() || self.room_in_call();
        let (x, y) = p.pointer.filter(|_| p.open && !behind)?;
        let covered = self.emoji.is_open() || self.under_layer(x, y);
        if covered || !self.panel_rect().contains(x, y) {
            return None;
        }
        if p.reader.is_some() {
            return Some(self.thread_cursor(x, y));
        }
        let picture = |i| matches!(p.items.get(i), Some(Item::Tile { video: false, .. }));
        Some(match self.panel_target_at(x, y) {
            Some(Target::Query) => Cursor::Text,
            Some(Target::Item(i)) if picture(i) => Cursor::ZoomIn,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        })
    }
    /// The panel's `title` under the pointer: what a tab or an icon is, where
    /// a pinned message leads and whose a picture is.
    pub(crate) fn panel_title(&self) -> Option<(Rect, &str)> {
        let t = self.panel_hover()?;
        let words = match t {
            Target::Tab(i) => tabs()[i].0,
            Target::Close => web!("room.closePanel"),
            Target::Row(_) if self.panel.tab == 1 => web!("room.goToMessage"),
            Target::Unpin(_) => web!("room.unpin"),
            Target::Item(i) => match self.panel.items.get(i)? {
                Item::Tile { asset, .. } | Item::File { asset, .. } if self.save_runs(asset) => {
                    stop_words()
                }
                Item::Tile { when, .. } => when,
                _ => return None,
            },
            _ => return None,
        };
        let r = self.panel_target_rect(t)?;
        let head = matches!(t, Target::Tab(_) | Target::Close);
        // Of what is scrolled half out of the list, the half that shows.
        let r = if head {
            r
        } else {
            r.intersection(self.panel_body())?
        };
        Some((r, words))
    }
    pub(crate) fn panel_target_at(&self, x: i32, y: i32) -> Option<Target> {
        let r = self.panel_rect();
        if !r.contains(x, y) {
            return None;
        }
        if y < r.y + HEAD {
            if self.close_rect().contains(x, y) {
                return Some(Target::Close);
            }
            let (tabs, _) = self.tab_rects();
            return tabs.iter().position(|t| t.contains(x, y)).map(Target::Tab);
        }
        if self.panel.tab == 0 && self.query_rect().contains(x, y) {
            return Some(Target::Query);
        }
        if !self.panel_body().contains(x, y) {
            return None;
        }
        let unpin = self.panel.tab == 1 && self.suggestions.allowed("manageMessages");
        for slot in &self.panel.layout.slots {
            let s = self.slot_rect(slot);
            if !s.contains(x, y) {
                continue;
            }
            return match slot.kind {
                Kind::Row(i) if unpin && self.unpin_rect(s).contains(x, y) => {
                    Some(Target::Unpin(i))
                }
                Kind::Row(i) => Some(Target::Row(i)),
                Kind::Item(i) if self.sound_beside(i).is_some() => {
                    let mut places = self.sound_places(i, s).into_iter();
                    let hit = places.find(|(_, r)| r.contains(x, y));
                    hit.map(|(part, _)| Target::Sound(i, part))
                }
                Kind::Item(i) => Some(Target::Item(i)),
                Kind::Error(_, true) if self.retry_rect(s).contains(x, y) => Some(Target::Retry),
                Kind::More => Some(Target::More),
                _ => None,
            };
        }
        None
    }
    /// Scrolls the panel as `into` says for a box of the screen.
    pub(super) fn reveal_panel_target(&mut self, t: Target, into: fn(i32, i32, i32, i32) -> i32) {
        let body = self.panel_body();
        let Some(r) = self.panel_target_rect(t) else {
            return;
        };
        if !matches!(t, Target::Tab(_) | Target::Close | Target::Query) {
            let by = into(body.y, body.height as i32, r.y, r.height as i32);
            let p = &mut self.panel;
            let end = p.layout.height.saturating_sub(body.height);
            p.scroll = p.scroll.saturating_add_signed(by).min(end)
        }
    }
}

impl ChatScene {
    /// What a press on `t` is on, wherever the list moves it meanwhile.
    fn panel_press(&self, t: Target) -> Press {
        let row = |i: usize| self.panel.rows.get(i).map(|r| r.id.clone());
        let item = |i: usize| self.panel.items.get(i).map(Item::key);
        match t {
            Target::Row(i) => (Target::Row(0), row(i)),
            Target::Unpin(i) => (Target::Unpin(0), row(i)),
            Target::Item(i) => (Target::Item(0), item(i)),
            Target::Sound(i, part) => (Target::Sound(0, part), item(i)),
            t => (t, None),
        }
    }
    /// Rows of a pinned, search or material page. A refresh replaces the
    /// list in place; a next page is appended without repeats.
    pub(super) fn panel_rows(&mut self, mut rows: Vec<Wire>, next: Option<Op>) {
        let server = self.shell.servers.get(self.shell.server);
        let server = server.map_or("", String::as_str);
        let p = &mut self.panel;
        p.more = false;
        if std::mem::take(&mut p.refresh) {
            p.rows.clear()
        }
        if p.tab == 1 {
            rows.retain(|m| m.pinned_at.is_some());
            rows.sort_by(|a, b| b.pinned_at.cmp(&a.pinned_at).then_with(|| a.id.cmp(&b.id)));
            p.unpin = None;
        }
        let mut ids = p
            .rows
            .iter()
            .map(|r| r.id.clone())
            .collect::<std::collections::HashSet<_>>();
        let fresh = rows.into_iter().filter(|m| ids.insert(m.id.clone()));
        if p.tab == 1 {
            p.rows.extend(fresh.map(|m| Card::pinned(m, server)))
        } else {
            p.rows.extend(fresh.map(Card::found))
        }
        p.next = next;
        self.rebuild_materials();
        self.reflow_panel();
    }
    pub(super) fn rebuild_materials(&mut self) {
        let p = &self.panel;
        if !p.open || p.reading() || !matches!(p.tab, 2 | 3) {
            return;
        }
        let indexed = p.rows.iter().filter_map(|r| r.raw.as_ref());
        let loaded = self.rooms[self.active]
            .messages
            .iter()
            .filter_map(|r| r.remote.as_ref()?.raw.as_ref());
        let items = if p.tab == 2 {
            materials::media(indexed, loaded)
        } else {
            materials::links(indexed, loaded, self.gifs.active_provider())
        };
        self.panel.items = items;
    }
    /// The loaded transcript changed: media and links include it, as on the web.
    pub(crate) fn panel_transcript(&mut self) {
        let p = &self.panel;
        if p.open && !p.reading() && p.channel != self.active {
            self.switch_panel_channel(self.active)
        }
        if self.panel.open && matches!(self.panel.tab, 2 | 3) {
            self.rebuild_materials();
            self.reflow_panel();
        }
    }
    /// A message in the active channel changed or went away. Pins are read
    /// again; every tab drops a removed message at once.
    pub(super) fn invalidate_panel(&mut self, removed: Option<&str>) {
        let p = &mut self.panel;
        if !p.open || p.reading() {
            return;
        }
        if p.tab == 1 {
            p.catalogue_dirty = true;
        }
        let Some(id) = removed else { return };
        if p.tab == 1 {
            p.busy = false;
        }
        if p.unpin.as_deref() == Some(id) {
            p.unpin = None
        }
        let assets: Vec<String> = p
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Tile { message, asset, .. } if message == id => {
                    Some(format!("/assets/{asset}"))
                }
                _ => None,
            })
            .collect();
        p.rows.retain(|r| r.id != id);
        if self
            .images
            .gallery
            .as_ref()
            .is_some_and(|g| g.thread.is_none() && assets.iter().any(|a| g.shows(a)))
        {
            self.images.gallery = None
        }
        self.rebuild_materials();
        self.reflow_panel();
    }
    /// The docked panel stays open across a channel switch and reads the
    /// same tab again once the new channel is current.
    pub(crate) fn switch_panel_channel(&mut self, channel: usize) {
        let p = &mut self.panel;
        p.channel = channel;
        p.token = p.token.wrapping_add(1);
        p.busy = false;
        p.more = false;
        p.refresh = false;
        p.due = None;
        p.rows.clear();
        p.items.clear();
        p.next = None;
        p.error = None;
        p.pin_error = None;
        p.unpin = None;
        p.down = None;
        p.scroll = 0;
        p.catalogue_dirty = true;
        self.reflow_panel();
    }
    /// The worker answers an unpin with Done or an error; the pinned list
    /// itself follows from the live update.
    /// A pin refused from a message's toolbar or menu: the pinned list says
    /// why, opened first when it is not on screen.
    pub(crate) fn show_pin_failure(&mut self) {
        if !(self.panel.open && !self.panel.reading() && self.panel.tab == 1) {
            self.open_channel_panel(1);
        }
        self.panel.pin_error = Some(web!("message.pinFailed"));
        self.reflow_panel();
    }
    pub(crate) fn panel_unpin_result(&mut self, i: usize, result: &ResultView) -> bool {
        if i != self.active
            || self.panel.unpin.is_none()
            || !matches!(result, ResultView::Done | ResultView::Error(_))
        {
            return false;
        }
        let id = self.panel.unpin.take().unwrap();
        if matches!(result, ResultView::Error(_)) {
            if self.panel.open && !self.panel.reading() {
                self.panel.pin_error = Some(web!("message.pinFailed"));
                if self.panel.tab != 1
                    && let Some(a) = self.panel.load(self.active, 1)
                {
                    self.action = Some(a)
                }
            }
        } else if self.panel.tab == 1 {
            self.panel.rows.retain(|r| r.id != id);
        }
        self.reflow_panel();
        true
    }
    pub fn search_deadline(&self) -> Option<u64> {
        self.panel.due.filter(|_| self.panel.open)
    }
    /// The debounced search, sent by the session when its time comes.
    pub fn poll_search(&mut self, now: u64) -> Option<(usize, u64, Op)> {
        let p = &self.panel;
        if !p.open || p.reading() || p.tab != 0 || p.due.is_none_or(|d| now < d) {
            return None;
        }
        let Some(Action::Lookup(i, token, Some(op))) = self.panel.load(self.active, 0) else {
            return None;
        };
        self.reflow_panel();
        Some((i, token, op))
    }
    fn query_changed(&mut self, before: &str, now: u64) {
        let p = &mut self.panel;
        if p.query.body == before {
            return;
        }
        p.token = p.token.wrapping_add(1);
        p.busy = false;
        p.more = false;
        p.rows.clear();
        p.next = None;
        p.error = None;
        p.scroll = 0;
        p.due = searchable(&p.query.body).then_some(now + SEARCH_DELAY);
        self.reflow_panel();
    }
    fn find_wire(&self, id: &str) -> Option<Arc<Wire>> {
        self.panel
            .rows
            .iter()
            .filter_map(|r| r.raw.as_ref())
            .chain(
                self.room()
                    .messages
                    .iter()
                    .filter_map(|r| r.remote.as_ref()?.raw.as_ref()),
            )
            .find(|m| m.id == id)
            .cloned()
    }
    fn open_material(&mut self, i: usize) {
        match self.panel.items.get(i) {
            Some(Item::Link { href, .. }) => self.action = Some(Action::OpenWeb(href.clone())),
            Some(Item::Tile {
                video: false,
                asset,
                ..
            }) => {
                let source = format!("/assets/{asset}");
                let items = self
                    .panel
                    .items
                    .iter()
                    .filter_map(|i| match i {
                        Item::Tile {
                            video: false,
                            asset,
                            name,
                            ..
                        } => Some((format!("/assets/{asset}"), name.clone())),
                        _ => None,
                    })
                    .collect();
                self.gallery(items, &source);
            }
            Some(
                Item::Tile {
                    message,
                    file,
                    asset,
                    ..
                }
                | Item::File {
                    message,
                    file,
                    asset,
                    ..
                },
            ) => {
                let (message, file, asset) = (message.clone(), *file, asset.clone());
                let m = self.find_wire(&message);
                let f = m.as_ref().and_then(|m| m.attachments.get(file));
                match f.filter(|f| plays(f).is_some()) {
                    Some(f) => self.video_gallery(Carried::of(&message, file, f)),
                    None => self.start_save(&message, &asset),
                }
            }
            Some(Item::Sound { .. }) | None => {}
        }
    }

    /// Closes from Escape or the close button; the keyboard goes back to
    /// the header toggle that opened the panel.
    fn dismiss_panel(&mut self, keyboard: bool) {
        self.close_channel_panel();
        if keyboard {
            self.focus.focused = Some(Control::History)
        }
    }
    pub(super) fn panel_activate(&mut self, t: Target) {
        let active = self.active;
        let p = &mut self.panel;
        match t {
            Target::Tab(n) => {
                // The search field takes the focus when it appears.
                p.focus = Some(if n == 0 && n != p.tab {
                    Target::Query
                } else {
                    Target::Tab(n)
                });
                if n != p.tab {
                    if let Some(a) = p.load(active, n) {
                        self.action = Some(a)
                    }
                    self.reflow_panel()
                }
            }
            Target::Close => {
                let keyboard = p.keyboard;
                self.dismiss_panel(keyboard)
            }
            Target::Query => p.focus = Some(Target::Query),
            Target::Retry => {
                if let Some(a) = p.load(active, p.tab) {
                    self.action = Some(a)
                }
                self.reflow_panel()
            }
            Target::Sound(i, part) => {
                if let Some(of) = self.sound_beside(i).cloned() {
                    self.clip_press(&of, part)
                }
            }
            _ if p.busy => {}
            Target::More => {
                if let Some(op) = p.next.clone() {
                    let a = p.request(active, Some(op));
                    p.more = true;
                    self.action = Some(a);
                    self.reflow_panel()
                }
            }
            Target::Row(i) => {
                let Some(row) = p.rows.get(i) else { return };
                let id = row.id.clone();
                self.jump_to(active, id)
            }
            Target::Unpin(i) => {
                if p.unpin.is_some() || !self.suggestions.allowed("manageMessages") {
                    return;
                }
                let Some(row) = p.rows.get(i) else { return };
                let id = row.id.clone();
                p.unpin = Some(id.clone());
                p.pin_error = None;
                self.action = Some(Action::Chat(active, Op::Pin(id, false)));
                self.reflow_panel()
            }
            Target::Item(i) => self.open_material(i),
        }
    }
}

impl ChatScene {
    /// While the room holds the keyboard its own layers close first, as the
    /// web composer handles Escape before the panel.
    pub(super) fn room_has_layers(&self) -> bool {
        self.suggesting() || self.shell.format || self.shell.search || self.room().mode.is_some()
    }
    pub(crate) fn channel_panel_event(&mut self, e: &Event, now: u64) -> bool {
        // A drawer and its dimmer lie over a thread that lies over the room.
        if !self.panel.open || self.shell.drawer || self.overlay() || self.room_in_call() {
            return false;
        }
        if self.panel.reader.is_some() {
            return self.thread_event(e);
        }
        let r = self.panel_rect();
        if let Event::Move(x, y) = e {
            self.panel.pointer = Some((*x, *y));
        }
        let pointer = self.panel.pointer;
        let bar = self.panel_scroll_bar();
        if let Some(to) = pull(bar, &mut self.panel.grab, e, pointer) {
            if let Some(to) = to {
                self.scroll_side_panel(to);
                if let (Event::Down, Some(bar), Some((_, y))) = (e, bar, pointer) {
                    self.shell.turning.hold(Turned::Panel, bar, false, y)
                }
            }
            return true;
        }
        let inside = pointer.is_some_and(|(x, y)| r.contains(x, y));
        let at = pointer.and_then(|(x, y)| self.panel_target_at(x, y));
        match e {
            Event::Leave | Event::Blur => {
                self.panel.pointer = None;
                self.panel.down = None;
                return false;
            }
            // What is selected in the search goes on wherever the pointer is.
            Event::Move(x, _) if matches!(self.panel.down, Some((Target::Query, _))) => {
                self.point_query(*x, true);
                return true;
            }
            Event::Move(..) if !inside => return false,
            Event::Move(..) => {
                self.pointer = None;
                self.focus.hovered = None;
                return true;
            }
            Event::Down if !inside => {
                self.panel.focused = false;
                self.panel.keyboard = false;
                return false;
            }
            Event::Down => {
                let down = at.map(|t| self.panel_press(t));
                let p = &mut self.panel;
                p.focused = true;
                p.keyboard = false;
                p.down = down;
                self.focus = Focus::default();
                if let (Some(Target::Query), Some((x, _))) = (at, pointer) {
                    self.panel.focus = at;
                    self.point_query(x, false);
                } else if let Some(t) = at {
                    self.panel.focus = Some(t)
                }
                // A slider goes with the pointer until it is let go.
                if let Some(Target::Sound(i, part)) = at
                    && let Some(track) = self.panel_target_rect(Target::Sound(i, part))
                    && let Some(of) = self.sound_beside(i).cloned()
                    && self.clip_grab(&of, part, track)
                {
                    self.panel.down = None;
                }
                return true;
            }
            Event::Up => {
                let down = self.panel.down.take();
                if !inside && down.is_none() {
                    return false;
                }
                if let Some(t) = at
                    && down == Some(self.panel_press(t))
                {
                    self.panel_activate(t)
                }
                return true;
            }
            Event::Scroll(d) => {
                if !inside {
                    return false;
                }
                let max = self
                    .panel
                    .layout
                    .height
                    .saturating_sub(self.panel_body().height);
                let p = &mut self.panel;
                p.scroll = (p.scroll as i64 + d).clamp(0, max as i64) as u32;
                return true;
            }
            Event::Key(Key::Escape) => {
                if !self.panel.focused && self.room_has_layers() {
                    return false;
                }
                let keyboard = self.panel.focused;
                self.dismiss_panel(keyboard);
                return true;
            }
            Event::Tab { .. } => return false,
            _ if !self.panel.focused => return false,
            _ => {}
        }
        self.panel.keyboard = true;
        let focus = self.panel.focus;
        if let (Event::Key(key), Some(Target::Sound(i, part))) = (e, focus)
            && let Some(of) = self.sound_beside(i).cloned()
            && self.clip_key(&of, part, *key)
        {
            return true;
        }
        let before = self.panel.query.body.clone();
        let targets = self.panel_targets();
        let list = targets
            .iter()
            .position(|t| !matches!(t, Target::Tab(_) | Target::Close | Target::Query));
        let mut moved = None;
        match (e, focus) {
            (Event::Drop(_), _) => return false,
            (
                Event::Key(k @ (Key::Left | Key::Right | Key::Home | Key::End)),
                Some(Target::Tab(n)),
            ) => {
                let to = match k {
                    Key::Left => (n + TABS - 1) % TABS,
                    Key::Right => (n + 1) % TABS,
                    Key::Home => 0,
                    _ => TABS - 1,
                };
                self.panel_activate(Target::Tab(to));
                moved = Some(Target::Tab(to));
            }
            (Event::Key(Key::Enter), Some(Target::Query)) => {
                if let Some(a) = self.panel.load(self.active, 0) {
                    self.action = Some(a)
                }
                self.reflow_panel();
                return true;
            }
            (Event::Key(Key::Down), Some(Target::Query) | None) => {
                if let Some(i) = list {
                    moved = Some(targets[i])
                }
            }
            (Event::Key(Key::SelectAll), Some(Target::Query)) => {
                let q = &mut self.panel.query;
                q.anchor = Some(0);
                q.caret = q.body.len();
            }
            (Event::Key(key), Some(Target::Query)) => self.panel.query.edit(*key),
            (Event::Extend(key), Some(Target::Query)) => self.panel.query.move_key(*key, true),
            (Event::Text(text), Some(Target::Query)) => {
                let input: String = text.chars().filter(|c| !c.is_control()).take(256).collect();
                self.panel.query.insert_limited(&input, 512);
            }
            (Event::Key(Key::Up | Key::Down), Some(t)) if list.is_some() => {
                let i = targets.iter().position(|x| *x == t).unwrap_or(0);
                let first = list.unwrap();
                moved = Some(if matches!(e, Event::Key(Key::Up)) {
                    if i <= first {
                        if self.panel.tab == 0 {
                            Target::Query
                        } else {
                            Target::Tab(self.panel.tab)
                        }
                    } else {
                        targets[i - 1]
                    }
                } else {
                    targets[(i + 1).min(targets.len() - 1).max(first)]
                });
            }
            (Event::Key(Key::Enter), Some(t)) => self.panel_activate(t),
            (Event::Text(text), Some(t)) if text == " " => self.panel_activate(t),
            _ => {}
        }
        if let Some(t) = moved
            && self.panel.open
            && !self.panel.reading()
        {
            self.panel.focus = Some(t);
            self.reveal_panel_target(t, into_view);
        }
        if self.panel.open && !self.panel.reading() && self.panel.tab == 0 {
            self.query_changed(&before, now);
        }
        true
    }
}

fn query_left(field: Rect) -> i32 {
    field.x + 10 + 16 + 8
}
/// Horizontal scroll of the search field that keeps the caret in view.
fn query_shift(q: &Draft, field: Rect, face: Face) -> i32 {
    let room = right(field) - 10 - query_left(field);
    (face.caret_x(&q.body, q.caret) as i32 - room + 2).max(0)
}

impl ChatScene {
    /// The panel beside the room, or under 1280 px over it: there the list
    /// slides in and out, while a thread is there and gone at once.
    pub(crate) fn paint_channel_panel(&self, s: &mut Surface) {
        if self.room_in_call() {
            return;
        }
        let p = &self.panel;
        if p.reading() || self.geometry.w >= 1280 {
            if p.open {
                self.paint_panel(s)
            }
            return;
        }
        let to = if p.open { 0. } else { 1. };
        let away = s.ease("panel.away", (), to, BASE.calm(Calm::None));
        if away < 1. {
            let r = self.panel_rect();
            let pose = Pose::REST.moved(away * r.width as f32, 0.);
            s.group(pose, r, |s| self.paint_panel(s));
        }
    }
    fn paint_panel(&self, s: &mut Surface) {
        let p = &self.panel;
        let r = self.panel_rect();
        let docked = p.docked(self.geometry.w);
        // A thread spread over the room from 1280 px is a column too.
        if self.geometry.w < 1280 {
            self.drawer_shadow(s, r);
        }
        if let Some(reader) = &p.reader {
            self.paint_thread(s, r, reader);
            return;
        }
        let hover = self.panel_hover();
        let ring = |s: &mut Surface, t: Target, rect: Rect, radius: u32| {
            if p.keyboard && p.focused && p.focus == Some(t) {
                s.border(rect, radius, 2, LILAC)
            }
        };
        s.with_clip(r, |s| {
            if docked {
                self.surface(s, r, PANEL);
                s.border_start(Rect::new(r.x, r.y, 1, r.height), LINE)
            } else {
                s.fill(r, PANEL)
            }
            let (tabs_at, labelled) = self.tab_rects();
            for (n, (name, glyph)) in tabs().iter().enumerate() {
                let t = tabs_at[n];
                let on = n == p.tab;
                let lit = on || hover == Some(Target::Tab(n));
                wash(s, "panel.tab", n, t, 6, lit);
                let color = if lit { INK } else { BODY };
                let color = s.ease("panel.tab.ink", n, color, FAST);
                let ix = if on && labelled {
                    t.x + 7
                } else {
                    t.x + (t.width as i32 - 14) / 2
                };
                icon(s, glyph, ix, t.y + (t.height as i32 - 14) / 2, 14, color);
                if on && labelled {
                    // Centred in the head above its line, not in the tab.
                    let y = LineBox::in_head(13, 13 * 160, r.y, HEAD as u32);
                    TAB.draw(s, ix + 18, y, name, color)
                }
                ring(s, Target::Tab(n), t, 6);
            }
            let state = State {
                hot: hover == Some(Target::Close),
                focus: p.keyboard && p.focused && p.focus == Some(Target::Close),
                ..State::default()
            };
            let cross = Button::new(Look::Quiet, "").icon("x", 16);
            self.kit(Place::Room, PANEL)
                .button(s, self.close_rect(), &cross, state);
            let under = Rect::new(self.panel_inner().x, r.y + HEAD - 1, r.width, 1);
            s.border_end(under, self.appearance.tones.line_subtle);
            if p.tab == 0 {
                self.paint_query(s);
            }
            let body = self.panel_body();
            s.with_clip(body, |s| {
                for slot in &p.layout.slots {
                    let at = self.slot_rect(slot);
                    if bottom(at) < body.y || at.y > bottom(body) {
                        continue;
                    }
                    self.paint_slot(s, slot, at, hover);
                }
            });
            self.paint_panel_scroll_bar(s);
        });
    }
    fn paint_query(&self, s: &mut Surface) {
        let p = &self.panel;
        let field = self.query_rect();
        let active = p.focused && p.focus == Some(Target::Query);
        let tones = &self.appearance.tones;
        let (ground, line) = if active {
            (OVER, tones.line_strong)
        } else {
            (FIELD, tones.line_subtle)
        };
        let ground = s.ease("panel.field", (), ground, FAST);
        let line = s.ease("panel.field.line", (), line, FAST);
        s.rounded(field, 6, ground);
        s.border(field, 6, 1, line);
        icon(
            s,
            "search",
            field.x + 10,
            field.y + (field.height as i32 - 16) / 2,
            16,
            if active { BODY } else { DIM },
        );
        let left = query_left(field);
        let text = Rect::new(
            left,
            field.y,
            (right(field) - 10 - left).max(0) as u32,
            field.height,
        );
        let face = self.query_face();
        let y = field.y + in_input(face.size(), field.height);
        let tall = face.size() + 3;
        s.with_clip(text, |s| {
            if p.query.body.is_empty() {
                face.draw(s, left, y, web!("room.searchPlaceholder"), DIM)
            } else {
                let origin = left - query_shift(&p.query, field, face);
                let sel = p.query.selection();
                if !sel.is_empty() {
                    let a = face.caret_x(&p.query.body, sel.start) as i32;
                    let b = face.caret_x(&p.query.body, sel.end) as i32;
                    s.fill(Rect::new(origin + a, y, (b - a) as u32, tall), SOFT)
                }
                face.draw(s, origin, y, &p.query.body, INK)
            }
            if active && self.caret_lit(s) {
                let x = left - query_shift(&p.query, field, face)
                    + face.caret_left(&p.query.body, p.query.caret) as i32;
                s.fill(Rect::new(x, y, 1, tall), INK)
            }
        });
    }
    fn paint_slot(&self, s: &mut Surface, slot: &Slot, at: Rect, hover: Option<Target>) {
        let p = &self.panel;
        let keyboard = p.keyboard && p.focused;
        let focused = |t: Target| keyboard && p.focus == Some(t);
        match slot.kind {
            Kind::Notice(text, middle) => {
                let (top, tall, side) = if middle {
                    (1800, HINT_LINE, 12)
                } else {
                    (400, EMPTY_LINE, 4)
                };
                for (k, line) in slot.lines.iter().enumerate() {
                    let value = &text[line.clone()];
                    let x = if middle {
                        at.x + (at.width as i32 - width(value, 13) as i32) / 2
                    } else {
                        at.x + side
                    };
                    let y = LineBox::below(13, tall as u32, at.y, top + tall * k as i32);
                    draw(s, x, y, value, 13, DIM)
                }
            }
            Kind::Error(text, retry) => {
                s.rounded(at, 6, self.appearance.tones.danger_soft);
                let (face, tall) = if retry {
                    (FAILED, FAILED_LINE)
                } else {
                    (REFUSED, REFUSED_LINE)
                };
                // Beside the button the lines stand in the middle.
                let body = tall * slot.lines.len() as i32;
                let top = (100 * at.height as i32 - body) / 2;
                for (k, line) in slot.lines.iter().enumerate() {
                    let y = face.line_below(tall as u32, at.y, top + tall * k as i32);
                    face.draw(s, at.x + 10, y, &text[line.clone()], RED);
                }
                if retry {
                    let b = self.retry_rect(at);
                    if hover == Some(Target::Retry) {
                        s.rounded(b, 6, OVER)
                    }
                    let label = web!("room.retry");
                    let x = b.x + (b.width as i32 - RETRY.width(label) as i32) / 2;
                    let y = RETRY.line_in(FAILED_LINE as u32, b.y, b.height);
                    RETRY.draw(s, x, y, label, RED);
                    if focused(Target::Retry) {
                        s.border(b, 6, 2, LILAC)
                    }
                }
            }
            Kind::Caption => {
                let caption = web!("room.files").to_uppercase();
                let y = CAPTION.line_below(CAPTION_LINE as u32, at.y, 0);
                CAPTION.draw(s, at.x, y, &caption, DIM);
            }
            Kind::More => {
                let busy = p.busy && p.more;
                let lit = hover == Some(Target::More) && !busy;
                wash(s, "panel.more", (), at, 6, lit);
                let ink = if lit { INK } else { BODY };
                let ink = s.ease("panel.more.ink", (), ink, FAST);
                let label = if busy {
                    web!("common.loading")
                } else {
                    web!("room.loadOlderIndex")
                };
                let face = Face::new(13, 550);
                let x = at.x + (at.width as i32 - face.width(label) as i32) / 2;
                face.draw(s, x, face.line_in(2080, at.y, at.height), label, ink);
                if focused(Target::More) {
                    s.border(at, 6, 2, LILAC)
                }
            }
            Kind::Row(i) => self.paint_list_entry(s, slot, at, i, hover),
            Kind::Item(i) => self.paint_panel_item(s, slot, at, i, hover),
        }
    }
    fn paint_list_entry(
        &self,
        s: &mut Surface,
        slot: &Slot,
        at: Rect,
        i: usize,
        hover: Option<Target>,
    ) {
        let p = &self.panel;
        let Some(card) = p.rows.get(i) else { return };
        let keyboard = p.keyboard && p.focused;
        let hot = matches!(hover, Some(Target::Row(j) | Target::Unpin(j)) if j == i);
        let near = keyboard && matches!(p.focus, Some(Target::Row(j) | Target::Unpin(j)) if j == i);
        wash(s, "panel.row", (p.tab, card.id.as_str()), at, 6, hot);
        let search = p.tab == 0;
        let pad = if search { 12 } else { 8 };
        let top = at.y + if search { 10 } else { 8 };
        let unpin = p.tab == 1 && self.suggestions.allowed("manageMessages");
        let end = right(at) - pad - if unpin { self.unpin_room() } else { 0 };
        let x = at.x + pad;
        // A head stands on one baseline: the name's, or that of the larger
        // word for what a pin is of.
        let head = if search { HEAD_LINE } else { card.head_line() };
        let line = if head == TAG_LINE {
            TAG.line_below(TAG_LINE as u32, top, 0)
        } else {
            LineBox::below(13, HEAD_LINE as u32, top, 0)
        };
        let small = Face::new(11, 400).tabular();
        let bold = Face::new(13, 600);
        let stamp = small.width(&card.stamp) as i32;
        let name = |s: &mut Surface, end: i32| {
            room_header::elide_face(s, (x, line, end), &card.author, bold, INK)
        };
        if search {
            small.draw(s, end - stamp, line, &card.stamp, DIM);
            name(s, end - stamp - 10);
        } else {
            let tag = card.tag.map(|t| (t, TAG.width(t) as i32));
            let room = end - x - stamp - 6 - tag.map_or(0, |(_, w)| w + 6);
            let own = bold.width(&card.author) as i32;
            name(s, x + room.max(0));
            let mut cursor = x + own.min(room.max(0)) + 6;
            if let Some((tag, w)) = tag {
                TAG.draw(s, cursor, line, tag, INK);
                cursor += w + 6;
            }
            if !card.stamp.is_empty() {
                room_header::elide_face(s, (cursor, line, end), &card.stamp, small, DIM)
            }
        }
        // In hundredths of a pixel: the head, the gap, then the lines.
        let gap = if search { 300 } else { 200 };
        let first = head + gap;
        for (k, line) in slot.lines.iter().enumerate() {
            let y = LineBox::below(13, TEXT_LINE as u32, top, first + TEXT_LINE * k as i32);
            room_header::elide(s, x, y, end, &card.preview[line.clone()], 13, BODY);
        }
        if search && !card.detail.is_empty() {
            let after = first + TEXT_LINE * slot.lines.len() as i32 + gap;
            let y = LineBox::below(11, 1595, top, after);
            room_header::elide(s, x, y, end, &card.detail, 11, DIM)
        }
        if unpin {
            let shown = hot || near || self.shell.coarse;
            let shown = if shown { 1f32 } else { 0. };
            let shown = s.ease("panel.unpin", card.id.as_str(), shown, FAST);
            let state = State {
                hot: hover == Some(Target::Unpin(i)),
                focus: keyboard && p.focus == Some(Target::Unpin(i)),
                ..State::default()
            };
            let pin = Button::new(Look::Quiet, "").icon("pin", 16);
            let b = self.unpin_rect(at);
            if shown > 0. {
                s.group(Pose::faded(shown), b, |s| {
                    self.kit(Place::Room, PANEL).button(s, b, &pin, state)
                });
            }
        }
        if keyboard && p.focus == Some(Target::Row(i)) {
            s.border(at, 6, 2, LILAC)
        }
    }
    fn paint_panel_item(
        &self,
        s: &mut Surface,
        slot: &Slot,
        at: Rect,
        i: usize,
        hover: Option<Target>,
    ) {
        let p = &self.panel;
        let mark = |side: i32| {
            let (x, y) = slot.mark;
            Rect::new(at.x + x, at.y + y, side as u32, side as u32)
        };
        let Some(item) = p.items.get(i) else { return };
        let hot = hover == Some(Target::Item(i));
        let focused = p.keyboard && p.focused && p.focus == Some(Target::Item(i));
        match item {
            Item::Tile {
                message,
                file,
                name,
                preview,
                video,
                length,
                asset,
                ..
            } => {
                let id = (message.as_str(), *file);
                s.rounded(at, 6, OVER);
                if let Some(path) = preview {
                    // The web has the name of a picture there, none of a film.
                    let name: &str = if *video { "" } else { name };
                    self.paint_listed_picture(s, path, at, name)
                }
                if *video {
                    let scrim = if hot {
                        Color::rgba(10, 10, 10, 31)
                    } else {
                        Color::rgba(0, 0, 0, 64)
                    };
                    let scrim = s.ease("panel.tile.scrim", id, scrim, BASE);
                    s.rounded(at, 6, scrim);
                    let c = mark(PLAY);
                    let disc = if hot {
                        BRAND
                    } else {
                        Color::rgba(10, 10, 10, 191)
                    };
                    let disc = s.ease("panel.tile.disc", id, disc, BASE);
                    s.rounded(c, 14, disc);
                    let ink = if hot { ON_BRAND } else { INK };
                    icon(s, "play", c.x + 7, c.y + 7, 14, ink);
                }
                if let Some(length) = length {
                    paint_length(s, at, length)
                }
                // A video that does not play here is saved by a press; the
                // picture has no line for how that goes.
                if let Some((words, ink)) = self.save_words(asset) {
                    let foot = at.y + at.height as i32 - 22;
                    let band = Rect::new(at.x, foot, at.width, 22);
                    s.fill(band, Color::rgba(10, 10, 10, 191));
                    let (x, end) = (at.x + 6, right(at) - 6);
                    let ink = if ink == DIM { embeds::ON_VEIL } else { ink };
                    room_header::elide(s, x, LineBox::centred(11, foot, 22), end, &words, 11, ink);
                }
                let tones = &self.appearance.tones;
                let line = if hot {
                    tones.line_strong
                } else {
                    tones.line_subtle
                };
                let line = s.ease("panel.tile.line", id, line, FAST);
                s.border(at, 6, 1, line);
                if focused {
                    s.border(at, 6, 2, LILAC)
                }
            }
            Item::File {
                message,
                file,
                name,
                ext,
                size,
                when,
                asset,
            } => {
                wash(s, "panel.file", (message.as_str(), *file), at, 10, hot);
                let b = mark(SQUARE);
                s.rounded(b, 6, OVER);
                s.border(b, 6, 1, self.appearance.tones.line_subtle);
                // The letter's own space follows the last one too.
                let face = Face::new(10, 700).tracking(40);
                let x = b.x + (SQUARE - face.width(ext) as i32) / 2;
                face.draw(s, x, face.line_in(1600, b.y, b.height), ext, BODY);
                let (last, ink) = self.save_words(asset).unwrap_or((when.clone(), DIM));
                self.paint_meta(s, at, name, size, (last.as_str(), ink));
                if focused {
                    s.border(at, 10, 2, LILAC)
                }
            }
            Item::Sound { of, when } => {
                let card = self.sound_card(of.file(), at);
                self.draw_clip_beside(s, of.file(), i, card);
                let Some((words, link)) = self.sound_origin(i, at) else {
                    return;
                };
                let y = ORIGIN_FACE.line_below(ORIGIN[1] as u32, bottom(card), ORIGIN[0]);
                room_header::elide_face(s, (words.x, y, right(words)), when, ORIGIN_FACE, DIM);
                if let Some(r) = link {
                    ORIGIN_FACE.draw(s, r.x, y, web!("common.download"), LILAC);
                    if p.keyed(Target::Sound(i, ClipPart::Download)) {
                        self.rail_ring(s, r, 0, 2, false)
                    }
                }
            }
            Item::Link {
                href,
                title,
                domain,
                thumb,
                when,
            } => {
                wash(s, "panel.link", href.as_str(), at, 10, hot);
                let b = mark(SQUARE);
                s.rounded(b, 6, OVER);
                if let Some(path) = thumb {
                    self.paint_listed_picture(s, path, b, "")
                } else {
                    icon(s, "link", b.x + 12, b.y + 12, 14, DIM)
                }
                s.border(b, 6, 1, self.appearance.tones.line_subtle);
                self.paint_meta(s, at, title, domain, (when.as_str(), DIM));
                if focused {
                    s.border(at, 10, 2, LILAC)
                }
            }
        }
    }
    /// The picture at `path`, or what stands in for it, inside the line round
    /// the tile or the link's square `at`. `name` is what the web calls it.
    fn paint_listed_picture(&self, s: &mut Surface, path: &str, at: Rect, name: &str) {
        let (w, h) = (at.width.saturating_sub(2), at.height.saturating_sub(2));
        let r = Rect::new(at.x + 1, at.y + 1, w, h);
        if self.paint_kept(s, path, r, 5) {
            return;
        }
        if let Some(poster) = self.kept_picture(path) {
            s.kept_cover(r, poster, 5);
        } else if self.images.stills.absent(path) {
            crate::images::absent::paint(s, r, 5, name);
        }
    }
    fn paint_meta(
        &self,
        s: &mut Surface,
        at: Rect,
        first: &str,
        second: &str,
        (third, ink): (&str, Color),
    ) {
        let x = at.x + 8 + SQUARE + 10;
        let end = right(at) - 8;
        let [name, line] = META;
        let bold = Face::new(13, 550);
        let y = bold.line_below(name as u32, at.y, 800);
        room_header::elide_face(s, (x, y, end), first, bold, INK);
        for (k, (value, ink)) in [(second, DIM), (third, ink)].into_iter().enumerate() {
            let top = 800 + name + line * k as i32;
            let y = LineBox::below(12, line as u32, at.y, top);
            room_header::elide(s, x, y, end, value, 12, ink);
        }
    }
}
