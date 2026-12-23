mod access;
use super::*;
use crate::appearance::Tones;
use crate::composer::POP_IN;
pub(crate) use access::EmojiStop;
use stellarr_client::images::emoji::Catalog;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{Face, LineBox, draw_run, mono, run_advance};
type Control = (Button, Rect, &'static str);

/// Chrome lays a page out in 64ths of a pixel and rounds each edge when it
/// paints. The tiles' width is rarely whole, so they are laid out the same.
const PX: i32 = 64;
const fn px(v: i32) -> i32 {
    (v + PX / 2).div_euclid(PX)
}
/// A section's caption: 11 px at 1.6 between 8 px and 6.
const HEAD: i32 = 14 * PX + 1126;
/// The web's scrollbar takes this much of the room.
const BAR: u32 = 8;
/// How far a category stands back until the pointer is on it.
const BACK: f32 = 0.62;

fn heading(group: usize) -> &'static str {
    match group {
        0 => web!("emoji.server"),
        1 => web!("emoji.smileys"),
        2 => web!("emoji.people"),
        3 => web!("emoji.nature"),
        4 => web!("emoji.food"),
        5 => web!("emoji.activity"),
        6 => web!("emoji.travel"),
        7 => web!("emoji.objects"),
        8 => web!("emoji.symbols"),
        9 => web!("emoji.flags"),
        RECENT => web!("emoji.recent"),
        _ => web!("emoji.results"),
    }
}

/// Where a grid stands and what else the web's `.emo-pick` goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub rect: Rect,
    /// The window's size: its media queries set the columns.
    pub window: (u32, u32),
    /// `pointer: coarse`: every target is 44 px.
    pub touch: bool,
    /// A field's or a message's grid leaves its foot out on a phone held
    /// sideways, where it would take a fifth of the height.
    pub floats: bool,
}
impl Place {
    /// `useColumns`.
    pub fn columns(&self) -> usize {
        match self.window.0 {
            0..=359 => 5,
            360..=559 => 6,
            _ => 9,
        }
    }
    fn foot(&self) -> u32 {
        match self {
            Self {
                window: (0..=767, 0..=520),
                floats: true,
                ..
            } => 0,
            Self { touch: true, .. } => 44,
            _ => 42,
        }
    }
    /// A category's button is this wide and high.
    fn mark(&self) -> u32 {
        if self.touch { 44 } else { 30 }
    }
    /// Under 768 px and on touch the search is written at 16 px.
    fn field(&self) -> Face {
        Face::new(
            if self.touch || self.window.0 < 768 {
                16
            } else {
                14
            },
            400,
        )
    }
}

/// What the grid is painted with beside the palette's roles.
pub(crate) struct Ink {
    pub tones: Tones,
    /// The panel's own colour, over a mark that stands back.
    pub veil: Color,
    /// Whether the search's caret shows while it blinks.
    pub lit: bool,
}

/// Where an emoji stands: a character on a line as tall as it is large, or a
/// picture from the server.
struct Seat {
    size: u32,
    /// The middle of the line across, in 64ths.
    middle: i32,
    line: LineBox,
    /// The corner of a picture of 24 px.
    picture: (i32, i32),
}
impl Seat {
    fn draw(&self, s: &mut Surface, glyph: &str, ink: Color) {
        let left = i64::from(self.middle) - run_advance(glyph, self.size) as i64 / 2;
        draw_run(s, left, self.line, glyph, self.size, ink)
    }
}

/// A section's caption and tiles, in 64ths from the top of the list.
#[derive(Clone, Copy, Debug)]
struct Section {
    group: usize,
    top: i32,
    end: i32,
}
/// A tile: what it shows, its column, and its top in 64ths.
#[derive(Clone, Copy, Debug)]
struct Tile {
    id: usize,
    col: usize,
    top: i32,
    section: usize,
}

pub(super) struct Grid {
    pub(super) place: Place,
    search: Rect,
    /// The categories; no wide while a search leaves nothing to go to.
    rail: Rect,
    /// The rail's sections and their marks.
    marks: Vec<(usize, &'static str)>,
    /// The list, its scrollbar's room included.
    body: Rect,
    foot: Rect,
    /// The first column's left edge and a tile's size, in 64ths.
    left: i32,
    tile: (i32, i32),
    cells: Vec<Tile>,
    sections: Vec<Section>,
    /// The recents' cells stand after every other, each for the table's
    /// or the server's cell it repeats, so a cell is never in two places.
    first_recent: usize,
    recent: Vec<usize>,
    pub(super) buttons: Vec<Control>,
    offset: i32,
    max: i32,
    rail_offset: i32,
    rail_max: i32,
}
impl Grid {
    pub(super) fn new(p: &Panel, place: Place) -> Self {
        let t = &p.extra;
        let Rect {
            x,
            y,
            width: w,
            height: h,
        } = place.rect;
        let cols = place.columns();
        let searching = !t.written().body.trim().is_empty();
        let (bar, foot) = (if place.touch { 44 } else { 36 }, place.foot());
        let search = Rect::new(x + 10, y + 10, w.saturating_sub(20), bar);
        let body_h = h.saturating_sub(16 + bar + foot);
        let foot = Rect::new(x, y + (h - foot.min(h)) as i32, w, foot);
        let rail_w = match (searching, place.touch) {
            (true, _) => 0,
            (_, true) => 52,
            _ => 40,
        };
        let rail = Rect::new(x, search.y + bar as i32 + 6, rail_w, body_h);
        let body = Rect::new(x + rail_w as i32, rail.y, w.saturating_sub(rail_w), body_h);

        let first_recent = EMOJI.len() + t.emoji.len();
        let mut recent = vec![];
        let mut lists: Vec<(usize, Vec<usize>)> = vec![];
        if searching {
            lists.push((RESULTS, t.items().into_iter().map(|(i, _)| i).collect()));
        } else {
            // A recent the server since deleted drops out; two full rows at
            // most, never a ragged third.
            recent = t.recent.iter().filter_map(|v| t.cell_of(v)).collect();
            recent.truncate(cols * 2);
            lists.push((
                RECENT,
                (first_recent..first_recent + recent.len()).collect(),
            ));
            lists.push((0, (EMOJI.len()..first_recent).collect()));
            for g in 1..GROUPS.len() {
                let of = |(i, row): (usize, &(_, _, _, usize))| (row.3 == g).then_some(i);
                lists.push((g, EMOJI.iter().enumerate().filter_map(of).collect()));
            }
        }
        lists.retain(|(_, items)| !items.is_empty());

        let (before, after) = if place.window.0 < 360 { (4, 4) } else { (8, 6) };
        let fit = |bar: u32| {
            let room = body.width.saturating_sub(before + after + bar) as i32 * PX;
            let wide = ((room - (cols as i32 - 1) * PX) / cols as i32).max(PX);
            let least = if place.touch { 44 * PX } else { 0 };
            (wide, wide.max(least))
        };
        let rows = |n: usize| n.div_ceil(cols) as i32;
        let tall = |tile: (i32, i32)| {
            let list = |(_, items): &(_, Vec<_>)| HEAD + rows(items.len()) * (tile.1 + PX) - PX;
            px(lists.iter().map(list).sum::<i32>() + 8 * PX) - body.height as i32
        };
        // The scrollbar takes its room only from a list that needs one.
        let mut tile = fit(0);
        if tall(tile) > 0 {
            tile = fit(BAR);
        }
        let max = if lists.is_empty() {
            0
        } else {
            tall(tile).max(0)
        };
        let mut sections = Vec::with_capacity(lists.len());
        let mut cells = Vec::with_capacity(first_recent + recent.len());
        let mut pos = 0;
        for (k, (group, items)) in lists.iter().enumerate() {
            let top = pos;
            pos += HEAD;
            cells.extend(items.iter().enumerate().map(|(j, &id)| Tile {
                id,
                col: j % cols,
                top: pos + (j / cols) as i32 * (tile.1 + PX),
                section: k,
            }));
            pos += rows(items.len()) * (tile.1 + PX) - PX;
            sections.push(Section {
                group: *group,
                top,
                end: pos,
            });
        }

        // The rail lists the sections there are, from the top.
        let marks: Vec<(usize, &'static str)> = (!recent.is_empty())
            .then_some((RECENT, RECENT_MARK))
            .into_iter()
            .chain(
                GROUPS
                    .iter()
                    .enumerate()
                    .filter(|&(g, _)| g != 0 || !t.emoji.is_empty())
                    .map(|(g, &glyph)| (g, glyph)),
            )
            .collect();
        let rail_max = if searching {
            0
        } else {
            (marks.len() as i32 * (place.mark() as i32 + 2) + 6 - body_h as i32).max(0)
        };
        let mut grid = Self {
            place,
            search,
            rail,
            marks,
            body,
            foot,
            left: (body.x + before as i32) * PX,
            tile,
            cells,
            sections,
            first_recent,
            recent,
            buttons: vec![],
            offset: (t.scroll as i32).clamp(0, max),
            max,
            rail_offset: t.rail.clamp(0, rail_max),
            rail_max,
        };
        let mut buttons = vec![(Button::Input, search, "")];
        if !t.text.body.is_empty() {
            buttons.insert(0, (Button::Cancel, grid.clear(), "x"));
        }
        if !searching {
            for (k, &(g, glyph)) in grid.marks.iter().enumerate() {
                if let Some(r) = grid.category(k).intersection(rail) {
                    buttons.push((Button::Category(g), r, glyph));
                }
            }
        }
        for cell in grid.shown() {
            // A tile under its section's caption is not there to press.
            let head = grid.head(&grid.sections[cell.section]);
            let open = Rect::new(
                body.x,
                head.y + head.height as i32,
                body.width,
                (body.y + body.height as i32 - head.y - head.height as i32).max(0) as u32,
            );
            if let Some(r) = grid.rect(cell).intersection(open) {
                buttons.push((Button::Item(cell.id), r, ""));
            }
        }
        if foot.height > 0
            && let Some(i) = grid.named(p)
            && let Some(code) = t.emoji.get(grid.cell(i).wrapping_sub(EMOJI.len()))
        {
            buttons.push((Button::Preview(code.clone()), foot, "image"));
        }
        grid.buttons = buttons;
        grid
    }
    /// The rail's `k`th button.
    fn category(&self, k: usize) -> Rect {
        let d = self.place.mark();
        Rect::new(
            self.rail.x + (self.rail.width - d) as i32 / 2,
            self.rail.y + 4 + k as i32 * (d as i32 + 2) - self.rail_offset,
            d,
            d,
        )
    }
    /// The disc that empties the search.
    fn clear(&self) -> Rect {
        let (f, d) = (self.search, if self.place.touch { 44 } else { 20 });
        let end = f.x + f.width as i32 - if self.place.touch { 1 } else { 11 };
        Rect::new(end - d, f.y + (f.height as i32 - d) / 2, d as u32, d as u32)
    }
    /// The table's or the server's cell that cell `i` shows.
    pub(super) fn cell(&self, i: usize) -> usize {
        match i.checked_sub(self.first_recent) {
            Some(k) => self.recent.get(k).copied().unwrap_or(i),
            None => i,
        }
    }
    /// The one tile Tab stops at, `aria-selected`.
    fn cursor(&self, p: &Panel) -> Option<usize> {
        let last = self.cells.len().checked_sub(1)?;
        Some(self.cells[p.extra.cursor.min(last)].id)
    }
    /// What the foot names: the tile under the pointer, or the marked one.
    fn named(&self, p: &Panel) -> Option<usize> {
        match p.hover {
            Some(Button::Item(i)) if self.cells.iter().any(|c| c.id == i) => Some(i),
            _ => self.cursor(p),
        }
    }
    /// The tiles in sight.
    fn shown(&self) -> &[Tile] {
        let (top, bottom) = (
            self.offset * PX,
            (self.offset + self.body.height as i32) * PX,
        );
        let first = self
            .cells
            .partition_point(|c| c.top + self.tile.1 <= top - PX);
        let end = self.cells.partition_point(|c| c.top < bottom + PX);
        &self.cells[first..end.max(first)]
    }
    /// A tile on the window, its edges rounded one by one.
    fn rect(&self, cell: &Tile) -> Rect {
        let left = self.left + cell.col as i32 * (self.tile.0 + PX);
        let (x, y) = (px(left), px(cell.top));
        Rect::new(
            x,
            self.body.y + y - self.offset,
            (px(left + self.tile.0) - x) as u32,
            (px(cell.top + self.tile.1) - y) as u32,
        )
    }
    /// The middle of what a tile holds: the characters on their baseline as
    /// the browser rounds it, not by the tile's own rounded edges.
    fn seat(&self, cell: &Tile) -> Seat {
        const SIZE: i32 = 21;
        const PICTURE: i32 = 24 * PX;
        let left = self.left + cell.col as i32 * (self.tile.0 + PX);
        let top = cell.top - self.offset * PX;
        let over = 2 * top + self.tile.1 - SIZE * PX;
        Seat {
            size: SIZE as u32,
            middle: left + self.tile.0 / 2,
            line: LineBox::below(
                SIZE as u32,
                100 * SIZE as u32,
                self.body.y,
                (100 * over).div_euclid(2 * PX),
            ),
            picture: (
                px(left + (self.tile.0 - PICTURE) / 2),
                self.body.y + px(top + (self.tile.1 - PICTURE) / 2),
            ),
        }
    }
    /// A caption on the window: it stays at the top while its section's
    /// tiles go by, and leaves with the last of them.
    fn head(&self, section: &Section) -> Rect {
        let top = px(section.top).max(self.offset.min(px(section.end - HEAD)));
        let across = self.place.columns() as i32 * (self.tile.0 + PX) - PX;
        Rect::new(
            px(self.left),
            self.body.y + top - self.offset,
            px(across) as u32,
            px(HEAD) as u32,
        )
    }
    /// What the pointer rests on now.
    fn point(&self, p: &mut Panel) {
        let Some((x, y)) = p.extra.at else {
            p.hover = None;
            return;
        };
        p.hover = if self.place.rect.contains(x, y) {
            self.buttons
                .iter()
                .find(|(_, r, _)| r.contains(x, y))
                .map(|(b, _, _)| b.clone())
        } else {
            Some(Button::Back)
        };
    }
    fn scroll(&self, p: &mut Panel, pos: i32) {
        p.extra.scroll = pos.clamp(0, self.max) as usize;
        p.extra.glide = 0;
    }
    /// Marks the tile at `at` and brings it into sight, under its caption.
    fn mark(&self, p: &mut Panel, at: usize) {
        let Some(cell) = self.cells.get(at) else {
            return;
        };
        p.extra.cursor = at;
        p.home.focus = Some(Button::Item(cell.id));
        let end = px(cell.top + self.tile.1) - self.body.height as i32;
        self.scroll(p, self.offset.max(end).min(px(cell.top - HEAD)));
    }
    /// `onGridKeyDown`: the arrows go by a tile or a row across sections,
    /// and Up from the first row leaves for the search.
    fn arrow(&self, p: &mut Panel, key: Key) -> bool {
        let Some(last) = self.cells.len().checked_sub(1) else {
            return false;
        };
        let cols = self.place.columns();
        let at = p.extra.cursor.min(last);
        let to = match (key, &p.home.focus) {
            (Key::Down, None) => 0,
            (_, None) => return false,
            (_, Some(Button::Item(_))) => match key {
                Key::Left => at.saturating_sub(1),
                Key::Right => at + 1,
                Key::Down => at + cols,
                Key::Up if at < cols => {
                    p.home.focus = None;
                    return true;
                }
                Key::Up => at - cols,
                Key::Home => 0,
                Key::End => last,
                _ => return false,
            },
            _ => return false,
        };
        self.mark(p, to.min(last));
        true
    }
    /// What Tab goes through: the search, which is `None`, its ×, the
    /// categories and the one marked tile, then the picture of a server's
    /// emoji in the foot.
    fn stops(&self, p: &Panel) -> Vec<Option<Button>> {
        let find = |want: fn(&Button) -> bool| {
            let of = move |(b, ..): &&Control| want(b);
            self.buttons
                .iter()
                .filter(of)
                .map(|(b, ..)| Some(b.clone()))
        };
        let mut stops = vec![None];
        stops.extend(find(|b| *b == Button::Cancel));
        if self.rail.width > 0 {
            stops.extend(self.marks.iter().map(|m| Some(Button::Category(m.0))));
        }
        stops.extend(self.cursor(p).map(|i| Some(Button::Item(i))));
        stops.extend(find(|b| matches!(b, Button::Preview(_))));
        stops
    }
    fn tab(&self, p: &mut Panel, reverse: bool) {
        let mut stops = self.stops(p);
        let at = stops.iter().position(|b| *b == p.home.focus).unwrap_or(0);
        let n = stops.len();
        let next = stops.swap_remove((at + if reverse { n - 1 } else { 1 }) % n);
        match next {
            Some(Button::Item(_)) => self.mark(p, p.extra.cursor.min(self.cells.len() - 1)),
            Some(Button::Category(g)) => self.go_to(p, g),
            other => p.home.focus = other,
        }
    }
    /// The keys on a category, brought into the rail's sight.
    fn go_to(&self, p: &mut Panel, group: usize) {
        if let Some(k) = self.marks.iter().position(|m| m.0 == group) {
            let r = self.category(k);
            let below = r.y + r.height as i32 - self.rail.y - self.rail.height as i32;
            let by = below.max(0) - (self.rail.y - r.y).max(0);
            p.extra.rail = self.rail_offset + by;
        }
        p.home.focus = Some(Button::Category(group));
    }
    /// Carries out what the grid does itself; the rest is the host's.
    fn press(&self, p: &mut Panel, b: Button) -> Option<Button> {
        match b {
            Button::Input => p.home.focus = None,
            Button::Cancel => {
                p.extra.text = Draft::default();
                p.home.focus = None;
                self.top(p);
            }
            Button::Category(g) => {
                let to = self.sections.iter().find(|s| s.group == g);
                self.scroll(p, to.map_or(0, |s| px(s.top)));
                p.extra.glide = p.extra.scroll as i32 - self.offset;
                p.home.focus = Some(Button::Category(g));
            }
            other => return Some(other),
        }
        None
    }
    /// The search changed: the first tile is marked, from the top.
    fn top(&self, p: &mut Panel) {
        p.extra.cursor = 0;
        self.scroll(p, 0);
    }
    /// The button goes down in the search, or is held on from there.
    fn point_words(&self, p: &mut Panel, clicks: &mut Clicks, drag: bool) {
        let (x, _) = p.extra.at.unwrap_or_default();
        let (left, start) = self.words(p);
        let (words, face) = (&mut p.extra.text, self.place.field());
        words.point_along(clicks, face, x - left + start, drag)
    }
    pub(super) fn event(&self, p: &mut Panel, e: &Event, clicks: &mut Clicks) -> Option<Button> {
        let search = p.home.focus.is_none() && !p.extra.away;
        if search || !matches!(e, Event::Preedit(_)) {
            let before = p.extra.ime.clone();
            let kept = crate::editor::heard_composing(&mut p.extra.ime, e);
            if p.extra.ime != before {
                self.top(p);
            }
            if kept {
                return None;
            }
        }
        match e {
            Event::Move(x, y) => {
                p.extra.at = Some((*x, *y));
                self.point(p);
                if p.pressed == Some(Button::Input) {
                    self.point_words(p, clicks, true)
                }
            }
            Event::Down => {
                p.extra.keys = false;
                p.pressed = p.hover.clone();
                match &p.hover {
                    Some(Button::Input) => {
                        self.point_words(p, clicks, false);
                        p.home.focus = None;
                        p.extra.away = false;
                    }
                    Some(Button::Item(i)) => {
                        if let Some(at) = self.cells.iter().position(|c| c.id == *i) {
                            p.extra.cursor = at
                        }
                    }
                    Some(Button::Category(_) | Button::Cancel) => p.extra.away = false,
                    _ => {}
                }
            }
            Event::Up => {
                let b = p.pressed.take().filter(|b| p.hover.as_ref() == Some(b))?;
                return self.press(p, b);
            }
            Event::Scroll(delta) => {
                // A list at its end keeps the wheel (`overscroll-behavior`).
                let delta = (*delta).clamp(-1 << 20, 1 << 20) as i32;
                let on_rail = |(x, y): (i32, i32)| self.rail.contains(x, y);
                if p.extra.at.is_some_and(on_rail) {
                    p.extra.rail = (self.rail_offset + delta).clamp(0, self.rail_max);
                } else {
                    self.scroll(p, self.offset + delta);
                }
                // Another tile came under a pointer that stayed.
                Self::new(p, self.place).point(p);
            }
            Event::Blur | Event::Leave => {
                p.pressed = None;
                p.hover = None;
                p.extra.at = None;
            }
            Event::Key(Key::Escape) => return Some(Button::Back),
            Event::Tab { reverse } => {
                p.extra.keys = true;
                self.tab(p, *reverse);
            }
            Event::Key(Key::Enter | Key::Submit) => {
                return match p.home.focus.clone() {
                    None => self.cells.first().map(|c| Button::Item(c.id)),
                    Some(b) => self.press(p, b),
                };
            }
            Event::Text(text) if text == " " && p.home.focus.is_some() => {
                let b = p.home.focus.clone()?;
                return self.press(p, b);
            }
            Event::Key(key) | Event::Extend(key) => {
                p.extra.keys = true;
                let extend = matches!(e, Event::Extend(_));
                let used = !extend && self.arrow(p, key.near());
                if !used && p.home.focus.is_none() {
                    let before = p.extra.text.body.len();
                    let one = Rect::default();
                    p.extra.text.key_at(one, Hand::ONE, *key, extend);
                    if p.extra.text.body.len() != before {
                        self.top(p);
                    }
                }
            }
            Event::Text(text) => {
                p.home.focus = None;
                p.extra.text.insert(&text.replace(['\n', '\r'], " "));
                self.top(p);
            }
            _ => {}
        }
        None
    }
    /// Keeps the tiles in sight where they are after `p` changed over them,
    /// as Chrome anchors a list it has scrolled.
    pub(super) fn hold(&self, p: &mut Panel) {
        let Some(old) = self.shown().iter().find(|c| c.id < self.first_recent) else {
            return;
        };
        let next = Self::new(p, self.place);
        if self.offset > 0
            && let Some(new) = next.cells.iter().find(|c| c.id == old.id)
        {
            next.scroll(p, self.offset + px(new.top) - px(old.top));
        }
    }
    /// Where the search's words start, and how much of them is out of sight
    /// to the left so that the caret shows.
    fn words(&self, p: &Panel) -> (i32, i32) {
        let t = p.extra.written();
        let caret = self.place.field().caret_x(&t.body, t.caret) as i32;
        let room = self.field_end(p) - self.search.x - 34;
        (self.search.x + 34, (caret + 1 - room).max(0))
    }
    fn field_end(&self, p: &Panel) -> i32 {
        if p.extra.written().body.is_empty() {
            self.search.x + self.search.width as i32 - 11
        } else {
            self.clear().x - 8
        }
    }
    /// The caret in the search, for the input method's window.
    pub(super) fn caret(&self, p: &Panel) -> (i32, i32) {
        let t = p.extra.written();
        let (x, start) = self.words(p);
        let caret = self.place.field().caret_x(&t.body, t.caret) as i32;
        (x - start + caret, self.search.y + self.search.height as i32)
    }
    pub(super) fn draw(mut self, s: &mut Surface, p: &Panel, ink: &Ink, icons: &Catalog) {
        let (r, tones, id) = (self.place.rect, &ink.tones, &p.extra.nonce);
        let way = crate::smooth::scripted(p.extra.glide);
        let offset = s.ease("emoji.scroll", id, self.offset as f32, way);
        self.offset = offset.round() as i32;
        let pose = if self.place.floats {
            s.play("emoji.in", id, &POP_IN)
        } else {
            Pose::REST
        };
        s.group(pose, r, |s| {
            s.shadow(r, 14, 4, 14, tones.elev_pop);
            s.rounded(r, 14, PANEL);
            self.draw_search(s, p, ink);
            // A search has no rail.
            if self.rail.width > 0 {
                s.with_clip(self.rail, |s| self.draw_rail(s, p, ink));
            }
            s.with_clip(self.body, |s| self.draw_list(s, p, tones, icons));
            if self.foot.height > 0 {
                self.draw_foot(s, p, tones, icons);
            }
        });
    }
    /// Whether `b` is under a pointer that can rest on things, and whether
    /// it is held down.
    fn touched(&self, p: &Panel, b: &Button) -> (bool, bool) {
        let on = p.hover.as_ref() == Some(b);
        (on && !self.place.touch, on && p.pressed.as_ref() == Some(b))
    }
    /// Keys show where they are; the pointer does not.
    fn ringed(&self, p: &Panel, b: &Button) -> bool {
        p.extra.keys && !p.extra.away && p.home.focus.as_ref() == Some(b)
    }
    fn draw_search(&self, s: &mut Surface, p: &Panel, ink: &Ink) {
        let (tones, lit) = (&ink.tones, ink.lit);
        let (f, (t, own)) = (self.search, p.extra.text.composing(&p.extra.ime));
        let keys = p.home.focus.is_none() && !p.extra.away;
        let (back, edge) = if keys {
            (OVER, tones.line_strong)
        } else {
            (FIELD, tones.line_subtle)
        };
        let back = s.ease("emoji.search.back", (), back, FAST);
        s.rounded(f, 6, back);
        let edge = s.ease("emoji.search.edge", (), edge, FAST);
        s.border(f, 6, 1, edge);
        icon(
            s,
            "search",
            f.x + 11,
            f.y + (f.height - 15).div_ceil(2) as i32,
            15,
            DIM,
        );
        let face = self.place.field();
        let (x, start) = self.words(p);
        let y = f.y + in_input(face.size(), f.height);
        let room = (self.field_end(p) - x).max(0) as u32;
        s.with_clip(Rect::new(x, f.y, room, f.height), |s| {
            if t.body.is_empty() {
                face.draw(s, x, y, web!("emoji.search"), DIM)
            }
            if keys && own.is_empty() {
                band(s, face, &t.body, t.selection(), (x - start, y));
            }
            face.draw(s, x - start, y, &t.body, INK);
            if !own.is_empty() {
                let [from, to] = [own.start, own.end].map(|at| face.caret_x(&t.body, at));
                let under = y + face.size() as i32 + 3;
                let left = x - start + from.min(to) as i32;
                s.fill(Rect::new(left, under, from.abs_diff(to), 1), LILAC);
            }
            if keys && lit {
                let caret = face.caret_left(&t.body, t.caret) as i32;
                s.fill(Rect::new(x - start + caret, y, 1, face.size() + 4), INK)
            }
        });
        if !t.body.is_empty() {
            let c = self.clear();
            let (back, ink) = if p.hover == Some(Button::Cancel) {
                (OVER, INK)
            } else {
                (Color::default(), DIM)
            };
            let back = s.ease("emoji.clear.back", (), back, FAST);
            let ink = s.ease("emoji.clear.ink", (), ink, FAST);
            s.rounded(c, c.width / 2, back);
            if self.ringed(p, &Button::Cancel) {
                ring(s, c, c.width / 2, tones);
            }
            icon(
                s,
                "x",
                c.x + (c.width - 13).div_ceil(2) as i32,
                c.y + (c.height - 13).div_ceil(2) as i32,
                13,
                ink,
            );
        }
    }
    fn draw_rail(&self, s: &mut Surface, p: &Panel, ink: &Ink) {
        let line = self.rail.x + self.rail.width as i32 - 1;
        for (k, &(g, glyph)) in self.marks.iter().enumerate() {
            let (r, b) = (self.category(k), Button::Category(g));
            let (hot, held) = self.touched(p, &b);
            let (back, level) = if hot || held {
                (OVER, 1.)
            } else {
                (Color::default(), BACK)
            };
            let back = s.ease("emoji.mark.back", g, back, FAST);
            s.rounded(r, 6, back);
            // In the middle of what the rail's line leaves.
            let seat = Seat {
                size: 16,
                middle: self.rail.x * PX + (self.rail.width as i32 - 1) * PX / 2,
                line: LineBox::centred_in(16, 1600, r.y, r.height),
                picture: (0, 0),
            };
            seat.draw(s, glyph, INK);
            // The panel is all there is under it, so its colour over the
            // button is the button's own opacity.
            let level = s.ease("emoji.mark.level", g, level, FAST);
            let veil = ((1. - level) * 255.).round() as u8;
            let Color {
                r: red,
                g: green,
                b: blue,
                ..
            } = ink.veil;
            s.fill(r, Color::rgba(red, green, blue, veil));
            if self.ringed(p, &b) {
                ring(s, r, 6, &ink.tones);
            }
        }
        s.border_end(
            Rect::new(line, self.rail.y, 1, self.rail.height),
            ink.tones.line_subtle,
        );
    }
    /// What cell `i` shows, in `r`.
    fn glyph(&self, s: &mut Surface, p: &Panel, i: usize, r: Rect, seat: Seat, icons: &Catalog) {
        let i = self.cell(i);
        let (x, y) = seat.picture;
        if let Some(row) = EMOJI.get(i) {
            seat.draw(s, row.0, INK);
        } else if let Some(name) = p.extra.emoji.get(i - EMOJI.len())
            && !images::draw_emoji(s, icons, name, Rect::new(x, y, 24, 24))
        {
            label(s, r.x, y + 5, r.x + r.width as i32, name, 12, BODY)
        }
    }
    fn draw_list(&self, s: &mut Surface, p: &Panel, tones: &Tones, icons: &Catalog) {
        let (body, cursor) = (self.body, self.cursor(p));
        if self.cells.is_empty() {
            let face = Face::regular(13);
            let room = body.width.saturating_sub(24 + 14);
            let lines = face.wrap(web!("emoji.noResults"), room);
            for (i, line) in lines.enumerate() {
                // 13 px at 1.55.
                let y = LineBox::below(13, 2015, body.y + 24, 2015 * i as i32);
                let x = px(self.left) + 12;
                face.draw(s, x, y, line, DIM);
            }
            return;
        }
        let mut raised = vec![];
        for cell in self.shown() {
            let (r, b) = (self.rect(cell), Button::Item(cell.id));
            let marked = cursor == Some(cell.id);
            let (hot, held) = self.touched(p, &b);
            let size = match (hot, held) {
                (_, true) => 0.94,
                (true, _) => 1.18,
                _ => 1.,
            };
            let size = s.ease("emoji.tile.size", cell.id, size, FAST);
            let on = marked || hot || held;
            let back = if on { OVER } else { Color::default() };
            let back = s.ease("emoji.tile.back", cell.id, back, FAST);
            let tile = move |s: &mut Surface| {
                s.rounded(r, 6, back);
                if marked {
                    s.border(r, 6, 1, tones.accent_quiet)
                }
                self.glyph(s, p, cell.id, r, self.seat(cell), icons);
                if self.ringed(p, &b) {
                    ring(s, r, 6, tones)
                }
            };
            if size == 1. {
                tile(s)
            } else {
                raised.push((size, r, tile))
            }
        }
        // One that grows lies over its neighbours.
        for (size, r, tile) in raised {
            s.group(Pose::REST.scaled(size), r, tile);
        }
        for section in &self.sections {
            let r = self.head(section);
            if r.intersection(body).is_some() {
                s.fill(r, PANEL);
                Face::new(11, 700).tracking(90).draw(
                    s,
                    r.x + 2,
                    LineBox::centred(11, r.y + 8, 18),
                    &heading(section.group).to_uppercase(),
                    DIM,
                );
            }
        }
        if self.max > 0 {
            // A short mark in the middle of the thumb.
            let track = body.height as i32;
            let thumb = crate::shell::thumb_in(track, self.max + track).max(1);
            let top = (track - thumb) * self.offset / self.max;
            let (down, long) = crate::shell::mark_in(thumb);
            let x = body.x + body.width as i32 - BAR as i32 + 3;
            let y = body.y + top + down;
            s.fill(Rect::new(x, y, 3, long as u32), LINE);
        }
    }
    fn draw_foot(&self, s: &mut Surface, p: &Panel, tones: &Tones, icons: &Catalog) {
        let (r, f) = (self.place.rect, self.foot);
        let end = r.x + r.width as i32 - 12;
        s.with_clip(f, |s| s.rounded(r, 14, ROOM));
        s.border_start(Rect::new(f.x, f.y, f.width, 1), tones.line_subtle);
        // Everything is centred in what the rule leaves, the pictures half a
        // pixel down.
        let (y, h) = (f.y + 1, f.height);
        let words = LineBox::centred(13, y, h - 1);
        let Some(i) = self.named(p) else {
            let text = web!("emoji.choose");
            return label(s, r.x + 12, words, end, text, 13, DIM);
        };
        let own = self.cell(i);
        let code = self.code(p, i);
        let wide = EMOJI.get(own).map_or(24, |row| width(row.0, 22));
        let seat = Seat {
            size: 22,
            middle: (2 * (r.x + 12) + wide as i32) * PX / 2,
            line: LineBox::centred_in(22, 2200, y, h - 1),
            picture: (r.x + 12, y + (h as i32 - 24) / 2),
        };
        self.glyph(s, p, i, Rect::new(r.x + 12, y, wide, h), seat, icons);
        let mut limit = end;
        if own >= EMOJI.len() {
            let (tag, face) = (web!("emoji.fromServer"), Face::regular(11));
            let pill = face.width(tag) + 14;
            limit -= pill as i32 + 10;
            let at = Rect::new(end - pill as i32, y + (h as i32 - 22) / 2, pill, 22);
            s.rounded(at, 11, OVER);
            face.draw(s, at.x + 7, LineBox::centred(11, at.y, 22), tag, DIM);
        }
        let x = r.x + 22 + wide as i32;
        elide_mono(s, x, words, limit, &code);
    }
}
/// The page's outline of what the keys are on: two pixels, two away.
fn ring(s: &mut Surface, r: Rect, radius: u32, tones: &Tones) {
    let out = Rect::new(r.x - 4, r.y - 4, r.width + 8, r.height + 8);
    s.border(out, radius + 4, 2, tones.accent_quiet);
}
/// A shortcode in the foot, cut with an ellipsis where it would cross `end`.
fn elide_mono(s: &mut Surface, x: i32, y: LineBox, end: i32, code: &str) {
    let room = (end - x).max(0) as u32;
    if mono::width(code, 13) <= room {
        return mono::draw(s, x, y, code, 13, INK);
    }
    let dots = mono::width("…", 13);
    let mut cut = mono::caret_at(code, 13, room.saturating_sub(dots));
    while cut > 0 && mono::width(&code[..cut], 13) + dots > room {
        cut = code[..cut].char_indices().next_back().map_or(0, |(i, _)| i);
    }
    mono::draw(s, x, y, &format!("{}…", &code[..cut]), 13, INK);
}

#[cfg(test)]
mod tests;
