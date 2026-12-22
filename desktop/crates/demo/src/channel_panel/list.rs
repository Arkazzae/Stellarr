//! The channel panel beside the transcript, laid out as the web ChannelPanel:
//! a 52 px strip of tabs, one scrolling body per tab and the index notices.
//! Rows are wrapped once per change in `reflow_panel`, never while painting.
use super::*;
use crate::controls::{Button, Look, Place, State};
use materials::Item;
use std::hash::Hash;
use std::ops::Range;
use stellarr_ui::motion::{BASE, FAST, Pose};

pub(super) const HEAD: i32 = 52;
const SEARCH_DELAY: u64 = 250;
const SEARCH_PAGE: u8 = 50;
const MATERIAL_PAGE: u8 = 60;
const FILE_ROW: i32 = 67;
/// Rows of tiles over and under the view whose pictures are fetched ahead.
const TILES_AHEAD: i32 = 3;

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

/// One block of the body, in content coordinates: x from the panel's left
/// edge, y from the top of the scrolling body.
pub(super) struct Slot {
    pub(super) kind: Kind,
    pub(super) rect: Rect,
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

fn notice(slots: &mut Vec<Slot>, y: &mut i32, x: i32, w: i32, text: &'static str, centred: bool) {
    let (side, top, bottom) = if centred { (12, 18, 18) } else { (4, 4, 0) };
    let lines = lines(text, 13, w - 2 * side, usize::MAX);
    let h = top + 20 * lines.len() as i32 + bottom;
    slots.push(Slot {
        kind: Kind::Notice(text, centred),
        rect: Rect::new(x, *y, w as u32, h as u32),
        lines,
    });
    *y += h;
}

fn retry_width() -> i32 {
    (width(web!("room.retry"), 12) as i32 + 16).max(32)
}

/// The web IndexError (12 px, with a retry button) or the pinned tab's
/// plain error line (13 px).
fn error(
    slots: &mut Vec<Slot>,
    y: &mut i32,
    x: i32,
    w: i32,
    text: &'static str,
    retry: bool,
    button: i32,
) {
    let (size, leading) = if retry { (12, 17) } else { (13, 20) };
    let room = w - 20 - if retry { retry_width() + 8 } else { 0 };
    let lines = lines(text, size, room, usize::MAX);
    let body = leading * lines.len() as i32;
    let h = 16 + if retry { body.max(button) } else { body };
    slots.push(Slot {
        kind: Kind::Error(text, retry),
        rect: Rect::new(x, *y, w as u32, h as u32),
        lines,
    });
    *y += h;
}

impl ChannelPanel {
    /// The pictures of the media's tiles near a view `tall` high, by path,
    /// and whether each is on it. A video's poster comes with its message.
    pub(crate) fn tile_pictures(&self, tall: u32) -> impl Iterator<Item = (&str, bool)> {
        let tab = self.open && !self.reading() && self.tab == 2;
        let slots = tab.then_some(&self.layout.slots).into_iter().flatten();
        let (top, end) = (self.scroll as i32, (self.scroll + tall) as i32);
        slots.filter_map(move |slot| {
            let Kind::Item(i) = slot.kind else {
                return None;
            };
            let Some(Item::Tile { preview, .. }) = self.items.get(i) else {
                return None;
            };
            let path = preview.as_deref().filter(|p| !p.ends_with("/poster"))?;
            let r = slot.rect;
            let within = |by: i32| bottom(r) > top - by && r.y < end + by;
            within(TILES_AHEAD * r.height as i32).then(|| (path, within(0)))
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
    pub(crate) fn query_rect(&self) -> Rect {
        let r = self.panel_rect();
        Rect::new(
            r.x + 12,
            r.y + HEAD + 12,
            r.width.saturating_sub(24),
            self.panel_button().max(36) as u32,
        )
    }
    pub(crate) fn panel_body(&self) -> Rect {
        let r = self.panel_rect();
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
        let r = self.panel_rect();
        let b = self.panel_target_size();
        Rect::new(right(r) - 8 - b, r.y + (HEAD - b) / 2, b as u32, b as u32)
    }
    /// Tab rectangles and whether the selected one shows its label. On touch
    /// the label goes when the strip would reach the close button.
    pub(crate) fn tab_rects(&self) -> ([Rect; TABS], bool) {
        let r = self.panel_rect();
        let (h, narrow) = if self.shell.coarse {
            (44, 44)
        } else {
            (30, 32)
        };
        let label = tabs()[self.panel.tab].0;
        let wide = (7 + 14 + 4 + width(label, 13) as i32 + 7).max(narrow);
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

    pub(crate) fn reflow_panel(&mut self) {
        if !self.panel.open || self.panel.reading() {
            return;
        }
        let w = self.panel_rect().width as i32;
        let button = self.panel_button();
        let unpin = self.panel.tab == 1 && self.suggestions.allowed("manageMessages");
        let body = self.panel_body().height;
        let p = &mut self.panel;
        let mut slots = vec![];
        let tab = p.tab;
        let (x0, mut y) = if tab == 0 { (8, 0) } else { (12, 12) };
        let w0 = w - 2 * x0;
        let loading = p.busy && !p.more || p.due.is_some();
        let index_error = |slots: &mut Vec<Slot>, y: &mut i32, e: Option<&'static str>| {
            if let Some(e) = e {
                *y += 8;
                error(slots, y, x0 + 4, w0 - 8, e, true, button);
                *y += 8;
            }
        };
        match tab {
            0 => {
                if loading {
                    notice(&mut slots, &mut y, x0, w0, web!("common.loading"), true)
                } else if !searchable(&p.query.body) {
                    notice(
                        &mut slots,
                        &mut y,
                        x0,
                        w0,
                        web!("room.searchIndexHint"),
                        true,
                    )
                } else if p.error.is_none() && p.rows.is_empty() && !p.busy {
                    notice(&mut slots, &mut y, x0, w0, web!("room.searchEmpty"), true)
                }
                index_error(&mut slots, &mut y, p.error);
                for (i, card) in p.rows.iter().enumerate() {
                    if i > 0 {
                        y += 2
                    }
                    let lines = lines(&card.preview, 13, w0 - 24, 3);
                    let h = 10
                        + 20
                        + 3
                        + 20 * lines.len() as i32
                        + if card.detail.is_empty() { 0 } else { 19 }
                        + 10;
                    slots.push(Slot {
                        kind: Kind::Row(i),
                        rect: Rect::new(x0, y, w0 as u32, h as u32),
                        lines,
                    });
                    y += h;
                }
            }
            1 => {
                if let Some(e) = p.pin_error.or(p.error) {
                    error(&mut slots, &mut y, x0, w0, e, false, button);
                    y += 10;
                }
                if p.rows.is_empty() && p.busy {
                    let text = web!("room.loadingPins");
                    notice(&mut slots, &mut y, x0, w0, text, false)
                } else if p.rows.is_empty() && p.error.is_none() {
                    let text = web!("room.noPins");
                    notice(&mut slots, &mut y, x0, w0, text, false)
                }
                for (i, card) in p.rows.iter().enumerate() {
                    if i > 0 {
                        y += 2
                    }
                    let lines = lines(&card.preview, 13, w0 - 16 - if unpin { 36 } else { 0 }, 2);
                    let h = 8 + 20 + 2 + 20 * lines.len() as i32 + 8;
                    slots.push(Slot {
                        kind: Kind::Row(i),
                        rect: Rect::new(x0, y, w0 as u32, h as u32),
                        lines,
                    });
                    y += h;
                }
            }
            _ => {
                if p.items.is_empty() {
                    if loading {
                        notice(&mut slots, &mut y, x0, w0, web!("common.loading"), false)
                    } else if p.error.is_none() {
                        let text = if tab == 2 {
                            web!("room.noMediaInChannel")
                        } else {
                            web!("room.noLinksInChannel")
                        };
                        notice(&mut slots, &mut y, x0, w0, text, false)
                    }
                }
                let size = (w0 - 10) / 3;
                let mut tiles = 0;
                for (i, _) in p.items.iter().enumerate().filter(|(_, i)| i.tile()) {
                    let (col, row) = (tiles % 3, tiles / 3);
                    slots.push(Slot {
                        kind: Kind::Item(i),
                        rect: Rect::new(
                            x0 + col * (size + 5),
                            y + row * (size + 5),
                            size.max(0) as u32,
                            size.max(0) as u32,
                        ),
                        lines: vec![],
                    });
                    tiles += 1;
                }
                if tiles > 0 {
                    y += (tiles + 2) / 3 * (size + 5) - 5
                }
                let mut first = true;
                for (i, _) in p.items.iter().enumerate().filter(|(_, i)| !i.tile()) {
                    if first && tab == 2 {
                        y += 16;
                        slots.push(Slot {
                            kind: Kind::Caption,
                            rect: Rect::new(x0 + 4, y, (w0 - 8) as u32, 16),
                            lines: vec![],
                        });
                        y += 22;
                    } else if !first {
                        y += 2
                    }
                    first = false;
                    slots.push(Slot {
                        kind: Kind::Item(i),
                        rect: Rect::new(x0, y, w0 as u32, FILE_ROW as u32),
                        lines: vec![],
                    });
                    y += FILE_ROW;
                }
                index_error(&mut slots, &mut y, p.error);
            }
        }
        if matches!(tab, 0 | 2 | 3) && (p.next.is_some() || p.busy && p.more) {
            y += 10;
            slots.push(Slot {
                kind: Kind::More,
                rect: Rect::new(x0, y, w0 as u32, button as u32),
                lines: vec![],
            });
            y += button;
        }
        y += 12;
        p.layout = Layout {
            slots,
            height: y as u32,
        };
        p.scroll = p.scroll.min(p.layout.height.saturating_sub(body));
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
                Kind::Item(i) => out.push(Target::Item(i)),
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
            x: self.panel_rect().x + slot.rect.x,
            y: body.y + slot.rect.y - self.panel.scroll as i32,
            ..slot.rect
        }
    }
    fn unpin_rect(row: Rect) -> Rect {
        Rect::new(
            right(row) - 36,
            row.y + (row.height as i32 - 32) / 2,
            32,
            32,
        )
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
                    (Kind::Row(i), Target::Unpin(j)) if i == j => Some(Self::unpin_rect(r)),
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
        let (x, y) = p.pointer.filter(|_| p.open && !p.reading())?;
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
                Item::Tile { when, .. } => when,
                _ => return None,
            },
            _ => return None,
        };
        Some((self.panel_target_rect(t)?, words))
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
                Kind::Row(i) if unpin && Self::unpin_rect(s).contains(x, y) => {
                    Some(Target::Unpin(i))
                }
                Kind::Row(i) => Some(Target::Row(i)),
                Kind::Item(i) => Some(Target::Item(i)),
                Kind::Error(_, true) if self.retry_rect(s).contains(x, y) => Some(Target::Retry),
                Kind::More => Some(Target::More),
                _ => None,
            };
        }
        None
    }
    pub(super) fn reveal_panel_target(&mut self, t: Target) {
        let body = self.panel_body();
        let Some(r) = self.panel_target_rect(t) else {
            return;
        };
        if !matches!(t, Target::Tab(_) | Target::Close | Target::Query) {
            let p = &mut self.panel;
            if r.y < body.y {
                p.scroll = p.scroll.saturating_sub((body.y - r.y) as u32)
            } else if bottom(r) > bottom(body) {
                p.scroll += (bottom(r) - bottom(body)) as u32
            }
        }
    }
}

impl ChatScene {
    /// Rows of a pinned, search or material page. A refresh replaces the
    /// list in place; a next page is appended without repeats.
    pub(super) fn panel_rows(&mut self, mut rows: Vec<Wire>, next: Option<Op>) {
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
        let empty = if p.tab == 1 {
            web!("room.emptyMessage")
        } else {
            web!("room.searchAttachment")
        };
        let mut ids = p
            .rows
            .iter()
            .map(|r| r.id.clone())
            .collect::<std::collections::HashSet<_>>();
        p.rows.extend(
            rows.into_iter()
                .filter(|m| ids.insert(m.id.clone()))
                .map(|m| Card::message(m, &p.searched, empty)),
        );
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
        p.down = None;
        let assets: Vec<String> = p
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Tile {
                    message,
                    asset,
                    video: false,
                    ..
                } if message == id => Some(format!("/assets/{asset}")),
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
        use chat_ops::cards::Hit as CardHit;
        let (message, hit) = match self.panel.items.get(i) {
            Some(Item::Link { href, .. }) => {
                let href = href.clone();
                self.confirm_link(href);
                return;
            }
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
                return;
            }
            Some(Item::Tile { message, file, .. }) => (message.clone(), CardHit::Download(*file)),
            Some(Item::File {
                message,
                file,
                voice,
                ..
            }) => (
                message.clone(),
                if *voice {
                    CardHit::Listen(*file)
                } else {
                    CardHit::Download(*file)
                },
            ),
            None => return,
        };
        if let Some(m) = self.find_wire(&message) {
            self.row_detail(m, RowTarget::CardAction(hit), false)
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
                // A pointer on the search tab lands in its field, as the web
                // input takes focus when it appears.
                p.focus = Some(if n == 0 && !p.keyboard {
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
    pub(crate) fn channel_panel_event(&mut self, e: &Event, now: u64) -> bool {
        // A drawer and its dimmer lie over a thread that lies over the room.
        if !self.panel.open || self.shell.drawer || self.overlay() || self.room_in_call() {
            return false;
        }
        let r = self.panel_rect();
        if self.panel.reader.is_some() {
            return self.thread_event(e, r);
        }
        if let Event::Move(x, y) = e {
            self.panel.pointer = Some((*x, *y));
        }
        let pointer = self.panel.pointer;
        let inside = pointer.is_some_and(|(x, y)| r.contains(x, y));
        let at = pointer.and_then(|(x, y)| self.panel_target_at(x, y));
        match e {
            Event::Leave | Event::Blur => {
                self.panel.pointer = None;
                self.panel.down = None;
                return false;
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
                let p = &mut self.panel;
                p.focused = true;
                p.keyboard = false;
                p.down = at;
                self.focus = Focus::default();
                if at == Some(Target::Query) {
                    let field = self.query_rect();
                    let p = &mut self.panel;
                    p.focus = Some(Target::Query);
                    let (x, _) = pointer.unwrap();
                    let shift = query_shift(&p.query, field);
                    p.query.anchor = None;
                    p.query.caret = caret_at(
                        &p.query.body,
                        13,
                        (x - query_left(field) + shift).max(0) as u32,
                    );
                } else if let Some(t) = at {
                    self.panel.focus = Some(t)
                }
                return true;
            }
            Event::Up => {
                let down = self.panel.down.take();
                if !inside && down.is_none() {
                    return false;
                }
                if let Some(t) = down
                    && at == Some(t)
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
                // While the room holds the keyboard its own layers close
                // first, as the web composer handles Escape before the panel.
                let room = !self.panel.focused
                    && (self.suggesting()
                        || self.shell.format
                        || self.shell.search
                        || self.room().mode.is_some());
                if room {
                    return false;
                }
                let keyboard = self.panel.focused;
                self.dismiss_panel(keyboard);
                return true;
            }
            _ if !self.panel.focused => return false,
            _ => {}
        }
        self.panel.keyboard = true;
        let focus = self.panel.focus;
        let before = self.panel.query.body.clone();
        let targets = self.panel_targets();
        let list = targets
            .iter()
            .position(|t| !matches!(t, Target::Tab(_) | Target::Close | Target::Query));
        let step = |by: isize| {
            let n = targets.len() as isize;
            let at = focus
                .and_then(|f| targets.iter().position(|t| *t == f))
                .map_or(if by > 0 { -1 } else { 0 }, |i| i as isize);
            targets[(at + by).rem_euclid(n) as usize]
        };
        let mut moved = None;
        match (e, focus) {
            (Event::Drop(_), _) => return false,
            (Event::Tab { reverse }, _) => {
                // The docked panel is one stop in the shell's ring, as the
                // web aside follows the room in the page.
                let at = focus.and_then(|f| targets.iter().position(|t| *t == f));
                let edge = if *reverse { 0 } else { targets.len() - 1 };
                if at == Some(edge) && self.panel.docked(self.geometry.w) {
                    self.blur_panel();
                    self.focus.focused = self.next(None, *reverse);
                    return true;
                }
                moved = Some(step(if *reverse { -1 } else { 1 }))
            }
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
            _ => {}
        }
        if let Some(t) = moved
            && self.panel.open
            && !self.panel.reading()
        {
            self.panel.focus = Some(t);
            self.reveal_panel_target(t);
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
fn query_shift(q: &Draft, field: Rect) -> i32 {
    let room = right(field) - 10 - query_left(field);
    (caret_x(&q.body, 13, q.caret) as i32 - room + 2).max(0)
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
        let away = s.ease("panel.away", (), if p.open { 0. } else { 1. }, BASE);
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
                s.fill(Rect::new(r.x, r.y, 1, r.height), LINE)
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
                    draw(s, ix + 18, y, name, 13, color)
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
            s.fill(Rect::new(r.x, r.y + HEAD - 1, r.width, 1), LINE);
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
        let y = field.y + in_input(13, field.height);
        s.with_clip(text, |s| {
            if p.query.body.is_empty() {
                draw(s, left, y, web!("room.searchPlaceholder"), 13, DIM)
            } else {
                let origin = left - query_shift(&p.query, field);
                let sel = p.query.selection();
                if !sel.is_empty() {
                    let a = caret_x(&p.query.body, 13, sel.start) as i32;
                    let b = caret_x(&p.query.body, 13, sel.end) as i32;
                    s.fill(Rect::new(origin + a, y, (b - a) as u32, 16), SOFT)
                }
                draw(s, origin, y, &p.query.body, 13, INK)
            }
            if active {
                let x = left - query_shift(&p.query, field)
                    + caret_x(&p.query.body, 13, p.query.caret) as i32;
                s.fill(Rect::new(x, y, 1, 16), LILAC)
            }
        });
    }
    fn paint_slot(&self, s: &mut Surface, slot: &Slot, at: Rect, hover: Option<Target>) {
        let p = &self.panel;
        let keyboard = p.keyboard && p.focused;
        let focused = |t: Target| keyboard && p.focus == Some(t);
        match slot.kind {
            Kind::Notice(text, middle) => {
                let (top, side) = if middle { (19, 12) } else { (6, 4) };
                for (k, line) in slot.lines.iter().enumerate() {
                    let value = &text[line.clone()];
                    let x = if middle {
                        at.x + (at.width as i32 - width(value, 13) as i32) / 2
                    } else {
                        at.x + side
                    };
                    draw(s, x, at.y + top + 20 * k as i32, value, 13, DIM)
                }
            }
            Kind::Error(text, retry) => {
                s.rounded(at, 6, Color::rgba(255, 131, 136, 36));
                let (size, leading) = if retry { (12, 17) } else { (13, 20) };
                let end = right(at) - 10 - if retry { retry_width() + 8 } else { 0 };
                let body = leading * slot.lines.len() as i32;
                let top = at.y + (at.height as i32 - body) / 2;
                for (k, line) in slot.lines.iter().enumerate() {
                    room_header::elide(
                        s,
                        at.x + 10,
                        top + 1 + leading * k as i32,
                        end,
                        &text[line.clone()],
                        size,
                        RED,
                    )
                }
                if retry {
                    let b = self.retry_rect(at);
                    if hover == Some(Target::Retry) {
                        s.rounded(b, 6, OVER)
                    }
                    let label = web!("room.retry");
                    draw(
                        s,
                        b.x + (b.width as i32 - width(label, 12) as i32) / 2,
                        LineBox::centred_in(12, 12 * 145, b.y, b.height),
                        label,
                        12,
                        RED,
                    );
                    if focused(Target::Retry) {
                        s.border(b, 6, 2, LILAC)
                    }
                }
            }
            Kind::Caption => {
                let caption = web!("room.files").to_uppercase();
                draw(s, at.x, at.y + centred(12, at.height), &caption, 12, DIM)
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
                draw(
                    s,
                    at.x + (at.width as i32 - width(label, 13) as i32) / 2,
                    LineBox::centred(13, at.y, at.height),
                    label,
                    13,
                    ink,
                );
                if focused(Target::More) {
                    s.border(at, 6, 2, LILAC)
                }
            }
            Kind::Row(i) => self.paint_list_entry(s, slot, at, i, hover),
            Kind::Item(i) => self.paint_panel_item(s, at, i, hover),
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
        let end = right(at) - pad - if unpin { 36 } else { 0 };
        let x = at.x + pad;
        // Both heads stand on the 13 px name's baseline.
        let line = LineBox::below(13, 2080, top, 0);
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
            let face = Face::new(11, 600);
            let tag = card.tag.map(|t| (t, face.width(t) as i32 + 12));
            let room = end - x - stamp - 6 - tag.map_or(0, |(_, w)| w + 6);
            let own = bold.width(&card.author) as i32;
            name(s, x + room.max(0));
            let mut cursor = x + own.min(room.max(0)) + 6;
            if let Some((tag, w)) = tag {
                s.rounded(Rect::new(cursor, top + 3, w as u32, 18), 5, SOFT);
                face.draw(s, cursor + 6, line, tag, LILAC);
                cursor += w + 6;
            }
            if !card.stamp.is_empty() {
                room_header::elide_face(s, (cursor, line, end), &card.stamp, small, DIM)
            }
        }
        // In hundredths of a pixel: the 20.8 px head, the gap, then lines
        // of 1.5.
        let gap = if search { 300 } else { 200 };
        let first = 2080 + gap;
        for (k, line) in slot.lines.iter().enumerate() {
            let y = LineBox::below(13, 1950, top, first + 1950 * k as i32);
            let value = &card.preview[line.clone()];
            room_header::elide(s, x, y, end, value, 13, BODY);
            let a = card.highlight.start.max(line.start).min(line.end);
            let b = card.highlight.end.min(line.end).max(a);
            if a < b {
                let dx = width(&card.preview[line.start..a], 13) as i32;
                let w = width(&card.preview[a..b], 13);
                let mark = Rect::new(x + dx, y.top(13, s.scale()), w, 16);
                s.with_clip(mark, |s| {
                    s.fill(mark, BRAND);
                    draw(s, x, y, value, 13, ON_BRAND);
                })
            }
        }
        if search && !card.detail.is_empty() {
            let after = first + 1950 * slot.lines.len() as i32 + gap;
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
            let b = Self::unpin_rect(at);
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
    fn paint_panel_item(&self, s: &mut Surface, at: Rect, i: usize, hover: Option<Target>) {
        let p = &self.panel;
        let Some(item) = p.items.get(i) else { return };
        let hot = hover == Some(Target::Item(i));
        let focused = p.keyboard && p.focused && p.focus == Some(Target::Item(i));
        match item {
            Item::Tile {
                message,
                file,
                preview,
                video,
                asset,
                ..
            } => {
                let id = (message.as_str(), *file);
                s.rounded(at, 6, OVER);
                if let Some(path) = preview
                    && !self.paint_kept(s, path, at, 6)
                {
                    self.draw_preview_image(s, path, at, false)
                }
                if *video {
                    let scrim = if hot {
                        Color::rgba(10, 10, 10, 31)
                    } else {
                        Color::rgba(0, 0, 0, 64)
                    };
                    let scrim = s.ease("panel.tile.scrim", id, scrim, BASE);
                    s.rounded(at, 6, scrim);
                    let c = Rect::new(
                        at.x + (at.width as i32 - 28) / 2,
                        at.y + (at.height as i32 - 28) / 2,
                        28,
                        28,
                    );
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
                // A video is saved by a press; the picture has no line for
                // how that goes.
                if let Some((words, ink)) = self.save_words(asset) {
                    let foot = at.y + at.height as i32 - 22;
                    let band = Rect::new(at.x, foot, at.width, 22);
                    s.fill(band, Color::rgba(10, 10, 10, 191));
                    let (x, end) = (at.x + 6, right(at) - 6);
                    let ink = if ink == DIM { embeds::ON_VEIL } else { ink };
                    room_header::elide(s, x, foot + centred(11, 22), end, &words, 11, ink);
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
                voice,
                when,
                asset,
                ..
            } => {
                wash(s, "panel.file", (message.as_str(), *file), at, 10, hot);
                let b = Rect::new(at.x + 8, at.y + (at.height as i32 - 38) / 2, 38, 38);
                s.rounded(b, 6, OVER);
                s.border(b, 6, 1, LINE);
                if *voice {
                    icon(s, "play", b.x + 11, b.y + 11, 16, BODY)
                } else {
                    draw(
                        s,
                        b.x + (38 - width(ext, 12) as i32) / 2,
                        b.y + centred(12, b.height),
                        ext,
                        12,
                        BODY,
                    )
                }
                let (last, ink) = self.save_words(asset).unwrap_or((when.clone(), DIM));
                self.paint_meta(s, at, name, size, (last.as_str(), ink));
                if focused {
                    s.border(at, 10, 2, LILAC)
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
                let b = Rect::new(at.x + 8, at.y + (at.height as i32 - 38) / 2, 38, 38);
                s.rounded(b, 6, OVER);
                if let Some(path) = thumb {
                    self.draw_preview_image(s, path, b, false)
                } else {
                    icon(s, "link", b.x + 12, b.y + 12, 14, DIM)
                }
                s.border(b, 6, 1, LINE);
                self.paint_meta(s, at, title, domain, (when.as_str(), DIM));
                if focused {
                    s.border(at, 10, 2, LILAC)
                }
            }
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
        let x = at.x + 8 + 38 + 10;
        let end = right(at) - 8;
        let y = at.y + 8;
        room_header::elide(s, x, y, end, first, 13, INK);
        room_header::elide(s, x, y + 18, end, second, 12, DIM);
        room_header::elide(s, x, y + 35, end, third, 12, ink);
    }
}
