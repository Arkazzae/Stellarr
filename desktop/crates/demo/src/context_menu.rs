//! The web's `ContextMenu` (`.ctx`): the few things to do with what is under
//! the pointer. It opens there, and under 768 px it is a sheet at the foot
//! of the window, near the thumb. Each menu keeps its own entries, cursor
//! and input; where its card and rows lie, how they look and how the card
//! comes in is the same for all of them, and is here.
use super::*;
use crate::appearance::Tones;
use crate::appearance::rows::{px, snap};
use std::hash::Hash;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Keyframes, Pose, STANDARD};
use stellarr_ui::text::{Face, LineBox};

/// In a window narrower than this a menu is a sheet.
const SHEET_UNDER: u32 = 768;
/// The least room a card leaves to the window's edges.
const MARGIN: i32 = 8;
/// The sheet's distance from them.
const SHEET_MARGIN: i32 = 12;
/// An entry's icon, and the least a menu may be wide.
const ICON: u32 = 15;
const NARROWEST: u32 = 188;
const WIDEST: u32 = 260;
/// How much of an entry that is off shows, as of any control.
const OFF: f32 = 0.45;

/// `.ctx-title`: 12/600.
pub(crate) fn title_face() -> Face {
    Face::new(12, 600)
}

/// `ctxIn`. A menu closes at once.
const IN: Keyframes<Pose> = Keyframes::new(
    110,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).scaled(0.97)), (1., Pose::REST)],
)
.calm(Calm::None);
/// `ctxMobileIn`, for the sheet.
const SHEET_IN: Keyframes<Pose> = Keyframes::new(
    110,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 8.)), (1., Pose::REST)],
)
.calm(Calm::None);

/// What follows what in a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// `.ctx-title`.
    Title,
    /// `.ctx-item`.
    Item,
    /// `.ctx-sep` and the room round it.
    Rule,
    /// A control of the menu's own, this many pixels high.
    Own(u32),
}
impl Part {
    /// Its height in 1/64 px: words are 1.6 of their size high.
    fn height(self, touch: bool) -> i32 {
        match self {
            Part::Title => px(10) + 1228,
            Part::Item if touch => px(44),
            Part::Item => px(14) + 1433,
            Part::Rule => px(11),
            Part::Own(h) => px(h as i32),
        }
    }
}

/// How much of its size a card has as it begins to come in, in hundredths.
/// The web measures it then, so one opened against an edge reaches over the
/// pointer by the rest.
const MEASURED: i32 = 97;
/// Where a card `size` 1/64 px long begins, in 1/64 px, when it is raised
/// `at` in a window that ends at `end`: there, or before it where it would
/// cross that edge. No part of it lies past the window.
fn beginning(at: i32, size: i32, end: i32) -> i32 {
    let seen = MEASURED * size;
    let begins = if 100 * px(at + MARGIN) + seen > 100 * px(end) {
        (100 * px(at) - seen).div_euclid(100).max(px(MARGIN))
    } else {
        px(at)
    };
    begins.min(px(end) - size)
}
/// How many pixels a card `long` ones long reaches over what it was raised
/// at, away from an edge of the window.
#[cfg(test)]
pub(crate) fn reach(long: u32) -> i32 {
    ((100 - MEASURED) * long as i32 + 50) / 100
}

/// Where a menu lies.
pub(crate) struct Place {
    pub card: Rect,
    /// Each part's row. One that is scrolled away lies past the card.
    pub rows: Vec<Rect>,
    /// What each row is laid past the pixel its top is drawn on, in 1/64 px.
    rests: Vec<i32>,
    /// How far the rows are scrolled up, and how far they can be.
    scroll: i32,
    most: i32,
}

impl Place {
    /// A menu of `parts` raised `at`, whose widest one takes `wide` pixels,
    /// in a window of this size. It opens away from an edge it would cross.
    pub fn new(
        (vw, vh): (u32, u32),
        coarse: bool,
        at: (i32, i32),
        wide: u32,
        parts: impl IntoIterator<Item = Part>,
    ) -> Self {
        let sheet = vw < SHEET_UNDER;
        let (vw, vh) = (vw as i32, vh as i32);
        let pad = if sheet { 8 } else { 5 };
        // The rows' edges from the card's top, all in 1/64 px, which land on
        // the pixels nearest to them as in the browser.
        let mut end = px(pad);
        let edges: Vec<_> = parts
            .into_iter()
            .map(|part| {
                let top = end;
                end += part.height(sheet || coarse);
                (top, end)
            })
            .collect();
        let whole = end + px(pad);
        let (x, y, w, h) = if sheet {
            let most = (vh * 7 / 10).min(vh - 2 * SHEET_MARGIN).max(0);
            let (w, h) = ((vw - 2 * SHEET_MARGIN).max(0), whole.min(px(most)));
            (px(SHEET_MARGIN), px(vh - SHEET_MARGIN) - h, w, h)
        } else {
            let w = (wide + 2 * pad as u32).clamp(NARROWEST, WIDEST) as i32;
            let h = whole.min(px((vh - 2 * MARGIN).max(0)));
            let (x, y) = (beginning(at.0, px(w), vw), beginning(at.1, h, vh));
            (x, y, w, h)
        };
        let across = |y: i32, end: i32, x: i32, w: i32| {
            let top = snap(y);
            Rect::new(x, top, w.max(0) as u32, (snap(end) - top) as u32)
        };
        let (left, inner) = (snap(x), w - 2 * pad);
        let (rows, rests) = edges
            .into_iter()
            .map(|(top, end)| {
                let row = across(y + top, y + end, left + pad, inner);
                (row, y + top - px(row.y))
            })
            .unzip();
        Self {
            card: across(y, y + h, left, w),
            rows,
            rests,
            scroll: 0,
            most: snap(whole - h),
        }
    }
    /// The same menu with its rows scrolled up by `scroll`, or as far as
    /// they go.
    pub fn scrolled(mut self, scroll: i32) -> Self {
        let to = scroll.clamp(0, self.most);
        let by = self.scroll - to;
        self.rows.iter_mut().for_each(|r| r.y += by);
        self.scroll = to;
        self
    }
    /// How far to scroll for `by` more.
    pub fn after(&self, by: i32) -> i32 {
        (self.scroll + by).clamp(0, self.most)
    }
    /// How far to scroll for all of row `k` to show.
    pub fn showing(&self, k: usize) -> i32 {
        let bottom = |r: &Rect| r.y + r.height as i32;
        match self.rows.get(k) {
            Some(r) if r.y < self.card.y => self.after(r.y - self.card.y),
            Some(r) => self.after((bottom(r) - bottom(&self.card)).max(0)),
            None => self.scroll,
        }
    }
    /// `entry` as it stands in row `k`.
    pub fn entry<'a>(&self, k: usize, entry: Entry<'a>) -> Entry<'a> {
        Entry {
            rest: self.rests[k],
            ..entry
        }
    }
    /// The row at a point of the card.
    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let inside = self.card.contains(x, y);
        let mut rows = self.rows.iter();
        rows.position(|r| r.contains(x, y)).filter(|_| inside)
    }
}

/// One of a menu's entries.
#[derive(Clone, Copy, Default)]
pub(crate) struct Entry<'a> {
    pub icon: Option<&'a str>,
    pub label: &'a str,
    /// A short fact on the right.
    pub detail: Option<&'a str>,
    /// An icon on the right, where the entry opens something more.
    pub more: Option<&'a str>,
    pub danger: bool,
    /// It has nothing to act on now, so it is grey and takes no press.
    pub off: bool,
    /// What its row is laid past the pixel it is drawn from, in 1/64 px, see
    /// [Place::entry].
    pub rest: i32,
}
impl Entry<'_> {
    /// How much room it takes.
    pub fn width(&self) -> u32 {
        let front = self.icon.map_or(0, |_| ICON + 10);
        let detail = self.detail.map_or(0, |d| 12 + width(d, 12));
        let more = self.more.map_or(0, |_| 12 + ICON);
        18 + front + width(self.label, 14) + detail + more
    }
    /// The pixel its icons begin on in its row `r`: they lie in the middle of
    /// what the row is laid out as, not of what is drawn.
    fn icons(&self, r: Rect) -> i32 {
        let tall = Part::Item.height(r.height == 44);
        snap(px(r.y) + self.rest + (tall - px(ICON as i32)) / 2)
    }
}

/// The `card` of the menu `name` with its rows painted in it. `id` tells one
/// opening from the next, which comes in anew.
pub(crate) fn paint_card(
    s: &mut Surface,
    tones: &Tones,
    name: &str,
    id: impl Hash,
    card: Rect,
    rows: impl FnOnce(&mut Surface),
) {
    let sheet = s.width() < SHEET_UNDER;
    let pose = s.play(name, id, if sheet { &SHEET_IN } else { &IN });
    s.group(pose, card, |s| {
        s.shadow(card, 10, 4, 14, tones.elev_pop);
        s.rounded(card, 10, PANEL);
        s.with_clip(card, rows);
    });
}
/// An entry in its row; `on` is the one the arrows and the pointer both move.
/// `id` is the entry's own among all menus.
pub(crate) fn paint_entry(
    s: &mut Surface,
    tones: &Tones,
    id: impl Hash + Copy,
    r: Rect,
    entry: &Entry,
    on: bool,
) {
    if entry.off {
        let entry = Entry {
            off: false,
            ..*entry
        };
        return s.group(Pose::faded(OFF), r, |s| {
            paint_entry(s, tones, id, r, &entry, false)
        });
    }
    let soft = tones.danger_soft;
    let (wash, ink, mark) = match (entry.danger, on) {
        (true, true) => (soft, RED, RED),
        (true, false) => (Color::default(), RED, RED),
        (false, true) => (OVER, INK, BODY),
        (false, false) => (Color::default(), BODY, DIM),
    };
    let wash = s.ease("menu entry wash", id, wash, FAST);
    let ink = s.ease("menu entry ink", id, ink, FAST);
    s.rounded(r, 6, wash);
    let top = entry.icons(r);
    let (mut x, mut end) = (r.x + 9, r.x + r.width as i32 - 9);
    if let Some(name) = entry.icon {
        icon(s, name, x, top, ICON, mark);
        x += ICON as i32 + 10;
    }
    if let Some(name) = entry.more {
        end -= ICON as i32;
        icon(s, name, end, top, ICON, DIM);
        end -= 12;
    }
    if let Some(detail) = entry.detail {
        end -= width(detail, 12) as i32;
        let line = LineBox::centred(12, r.y, r.height);
        draw(s, end, line, detail, 12, DIM);
        end -= 12;
    }
    let line = LineBox::centred(14, r.y, r.height);
    view::label(s, x, line, end, entry.label, 14, ink);
}
/// The rule between two groups, in its row.
pub(crate) fn paint_rule(s: &mut Surface, tones: &Tones, r: Rect) {
    let rule = Rect::new(r.x + 4, r.y + 5, r.width.saturating_sub(8), 1);
    s.fill(rule, tones.line_subtle);
}

impl ChatScene {
    pub(crate) fn paint_context_menu(
        &self,
        s: &mut Surface,
        name: &str,
        id: impl Hash,
        card: Rect,
        rows: impl FnOnce(&mut Surface),
    ) {
        paint_card(s, &self.appearance.tones, name, id, card, rows)
    }
    pub(crate) fn paint_context_entry(
        &self,
        s: &mut Surface,
        id: impl Hash + Copy,
        r: Rect,
        entry: &Entry,
        on: bool,
    ) {
        paint_entry(s, &self.appearance.tones, id, r, entry, on)
    }
    pub(crate) fn paint_context_rule(&self, s: &mut Surface, r: Rect) {
        paint_rule(s, &self.appearance.tones, r)
    }
    /// The menu's name over its entries, in its row.
    pub(crate) fn paint_context_title(&self, s: &mut Surface, r: Rect, title: &str) {
        let line = LineBox::centred(12, r.y + 6, 19);
        title_face().draw(s, r.x + 9, line, title, DIM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Part::*;

    fn place(window: (u32, u32), at: (i32, i32)) -> Place {
        Place::new(window, false, at, 200, [Item, Item, Rule, Item])
    }

    #[test]
    fn it_opens_at_the_pointer_and_away_from_the_edges() {
        let p = place((1280, 800), (300, 200));
        // 3 × 36.4 + 11 + 2 × 5.
        assert_eq!(p.card, Rect::new(300, 200, 210, 130));
        let rows: Vec<_> = p.rows.iter().map(|r| (r.y - 200, r.height)).collect();
        assert_eq!(rows, [(5, 36), (41, 37), (78, 11), (89, 36)]);
        assert_eq!(p.rows[0].x, 305);
        assert_eq!(p.rows[0].width, 200);
        let p = place((1280, 800), (1200, 700));
        assert_eq!((p.card.x, p.card.y), (996, 574));
        assert_eq!(place((1280, 800), (100, 790)).card.x, 100);
        // In the corner itself it keeps inside the window.
        let r = place((1280, 800), (1279, 799)).card;
        assert_eq!((r.x + 210, r.y + r.height as i32), (1280, 800));
    }

    #[test]
    fn over_the_pointer_it_stands_where_the_web_puts_what_it_measured() {
        // Chrome's: a message's menu at 384.453, 213.953 high, and a
        // person's at 962.625, 188 wide.
        let parts = [Item, Item, Item, Rule, Item, Rule, Item];
        let p = Place::new((1280, 800), false, (468, 592), 176, parts);
        assert_eq!(p.card, Rect::new(468, 384, 188, 214));
        let rows: Vec<_> = p.rows.iter().map(|r| r.y).collect();
        assert_eq!(rows, [389, 426, 462, 499, 510, 546, 557]);
        // Its icons at 400.141, 436.531, 472.922, 520.313 and 567.703.
        let icons = [0, 1, 2, 4, 6].map(|k| p.entry(k, Entry::default()).icons(p.rows[k]));
        assert_eq!(icons, [400, 437, 473, 520, 568]);
        let p = Place::new((1280, 800), false, (1145, 195), 162, parts);
        assert_eq!((p.card.x, p.card.y), (963, 195));
    }

    #[test]
    fn under_768_px_it_is_a_sheet_at_the_foot() {
        let p = place((767, 800), (300, 200));
        // 3 × 44 + 11 + 2 × 8, 12 px from the edges.
        assert_eq!(p.card, Rect::new(12, 629, 743, 159));
        assert_eq!(p.rows[0], Rect::new(20, 637, 727, 44));
        // The odd pixel of a finger's row is over the icon.
        assert_eq!(p.entry(0, Entry::default()).icons(p.rows[0]), 652);
        assert_eq!(place((768, 800), (300, 200)).card.x, 300);
    }

    #[test]
    fn what_does_not_fit_scrolls_to_the_lit_entry() {
        // 70 % of the window at most.
        let long = |scroll| Place::new((400, 300), false, (0, 0), 0, [Item; 10]).scrolled(scroll);
        let p = long(0);
        assert_eq!(p.card, Rect::new(12, 78, 376, 210));
        assert_eq!(p.showing(0), 0);
        let to = p.showing(6);
        assert!(to > 0);
        let p = long(to);
        let last = p.rows[6];
        assert_eq!(last.y + last.height as i32, 288);
        assert_eq!(p.showing(6), to);
        assert!(p.row_at(200, last.y + 1) == Some(6));
        assert_eq!(p.row_at(200, 60), None, "past the card");
        // To its ends and no further.
        assert_eq!(p.after(-1000), 0);
        assert_eq!(p.after(1000), 456 - 210);
        assert_eq!(long(1000).showing(0), 8);
    }

    #[test]
    fn a_menu_comes_in_as_the_web_animates_it() {
        use stellarr_ui::motion::Reduce;
        let half = STANDARD.at(0.5);
        // A card grows in its place, a sheet comes up from below.
        for (w, h) in [(1280, 800), (420, 720)] {
            let c = ChatScene::new(w, h, 1);
            let card = place((w, h), (30, 30)).card;
            let mut s = Surface::recorder(w, h);
            let mut frame = |id: u8, now, reduce| {
                s.frame(now, reduce);
                s.reset();
                c.paint_context_menu(&mut s, "test", id, card, |_| {});
                let layer = s.layers().first();
                (layer.map(|l| (l.opacity, l.back[0])), s.next_frame())
            };
            assert_eq!(frame(1, 0, Reduce::Off).1, Some(0));
            let (layer, next) = frame(1, 55, Reduce::Off);
            let (opacity, back) = layer.unwrap();
            assert_eq!((opacity, next), (half, Some(55)));
            assert_eq!(back > 1., w == 1280);
            assert_eq!(frame(1, 110, Reduce::Off), (None, None));
            // Its own rule stills it when the system asks for less motion.
            assert_eq!(frame(2, 200, Reduce::System), (None, None));
        }
    }
}
