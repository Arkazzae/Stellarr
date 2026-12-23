//! The frame of a settings window, after the web's `SettingsShell` and
//! `styles/components/settings.css`: the sheet, the side panel with whose
//! settings these are and the list of panes, the head that names the open
//! pane, and the column the pane scrolls in. A phone has the list as a strip
//! of tabs under the head.
//!
//! A window lays itself out with [`SettingsShell::of`] and paints with
//! [`ChatScene::paint_settings_sheet`] and what follows it; what its rows do
//! stays its own.
use super::*;
use crate::appearance::blend;
use crate::appearance::rows::{Words, px, snap};
use crate::controls::{Place, State};
use crate::shell::Bar;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{Face, LineBox};

mod save_bar;
pub(crate) use save_bar::{SaveBar, SavePlace, flashed};

/// The web's three layouts. A window's width alone chooses between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size {
    Phone,
    Tablet,
    Desk,
}

/// The scrollbar's width, which `scrollbar-gutter: stable` keeps free.
const GUTTER: u32 = 8;
/// `.sv-bar-txt`: the pane's name and the sentence under it, 3 px apart.
const NAME: Words = Words::new(20, 600, 125, INK).tight(-10);
const SENTENCE: Words = Words::new(13, 400, 135, DIM);
const PHONE_NAME: Words = Words::new(18, 600, 125, INK).tight(-10);
const PHONE_SENTENCE: Words = Words::new(12, 400, 135, DIM);
/// `.sv-bar`: 26 px over the words, 18 under them and the line of its edge.
const HEAD: i32 = px(26 + 3 + 18 + 1) + NAME.line() + SENTENCE.line();
/// The same on a phone, where the way out is taller than the words, and the
/// strip of tabs under it with its own line.
const PHONE_HEAD: i32 = 69;
const STRIP: i32 = 58;
/// The least a control takes where a finger is the main pointer, the web's
/// `pointer: coarse`.
pub(crate) const FINGER: u32 = 44;
/// `.sv-brand-txt`: whose settings these are, beside a face of 36 px.
const OWNER: Words = Words::new(15, 600, 125, INK);
const OWNER_NOTE: Words = Words::new(12, 400, 130, DIM);
const OWNER_TALL: i32 = OWNER.line() + px(1) + OWNER_NOTE.line();
/// `.sv-item`.
const ROW: u32 = 34;
/// `.sv-cap`: 6 px over the rows it names.
const CAPTION: Words = Words::new(12, 600, 160, DIM);

/// Where everything of the frame stands.
#[derive(Clone, Debug)]
pub(crate) struct SettingsShell {
    size: Size,
    /// A finger is the main pointer.
    touch: bool,
    pub sheet: Rect,
    /// Inside the sheet's border, which a phone's does not have.
    inner: Rect,
    /// The side panel's width with its line; none on a phone.
    pub side: u32,
    /// What the list of panes scrolls in.
    pub nav: Rect,
    /// Where the list begins, in 64ths of a pixel.
    begins: i32,
    /// Whether whose settings these are has a face or a mark.
    marked: bool,
    /// The one action at the foot of the list, where there is one.
    pub foot: Option<Rect>,
    pub cross: Rect,
    /// What the pane scrolls in, with its scrollbar at the right end.
    pub view: Rect,
    /// The pane's column: where it begins and its width.
    pub x: i32,
    pub width: u32,
    /// The pane's own top and what it leaves free under its last row.
    lead: i32,
    tail: i32,
}

/// The list of panes as laid out.
#[derive(Clone, Debug, Default)]
pub(crate) struct PaneList {
    pub captions: Vec<(&'static str, LineBox)>,
    pub rows: Vec<Rect>,
    /// How far under a row's whole pixel it begins, in 64ths.
    pub rest: Vec<i32>,
    /// How far it scrolls, and how far it is scrolled.
    pub most: i32,
    pub at: i32,
}

/// How a row of the list warns of what it does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Danger {
    #[default]
    No,
    /// Red once it is pointed at, as logging out is.
    Pointed,
    /// Red all the time: it deletes what the settings belong to.
    Always,
}

/// What a row of the list shows.
#[derive(Clone, Copy, Default)]
pub(crate) struct PaneTab<'a> {
    pub label: &'a str,
    pub icon: &'a str,
    /// Its pane is the open one.
    pub on: bool,
    pub danger: Danger,
    /// Its place in [`PaneList::rest`].
    pub rest: i32,
}

impl SettingsShell {
    /// The frame in a window of `w` by `h`. `foot` says whether the list has
    /// an action at its end.
    pub fn of(w: u32, h: u32, foot: bool) -> Self {
        let size = match w {
            0..=767 => Size::Phone,
            768..=1023 => Size::Tablet,
            _ => Size::Desk,
        };
        let (wide, high) = match size {
            Size::Phone => (w, h),
            Size::Tablet => (w - 32, h.saturating_sub(32)),
            Size::Desk => ((w - 48).min(1120), h.saturating_sub(48).min(800)),
        };
        let sheet = Rect::new(
            (w - wide).div_ceil(2) as i32,
            (h - high).div_ceil(2) as i32,
            wide,
            high,
        );
        if size == Size::Phone {
            return Self::phone_sized(sheet, foot, w > h);
        }
        let inner = Rect::new(
            sheet.x + 1,
            sheet.y + 1,
            wide - 2,
            sheet.height.saturating_sub(2),
        );
        let (side, pad, lead, tail) = match size {
            Size::Tablet => (220, 24, 20, 48),
            _ => (252, 40, 6, 56),
        };
        let right = inner.x + inner.width as i32;
        let below = 64 + if foot { 55 } else { 0 };
        let head = snap(px(inner.y) + HEAD) - inner.y;
        let main = inner.width.saturating_sub(side);
        Self {
            size,
            touch: false,
            sheet,
            inner,
            side,
            nav: Rect::new(
                inner.x,
                inner.y + 64,
                side - 1,
                inner.height.saturating_sub(below),
            ),
            begins: px(inner.y + 64),
            marked: true,
            foot: foot.then(|| {
                let y = inner.y + inner.height as i32 - 46;
                Rect::new(inner.x + 12, y, side - 25, ROW)
            }),
            cross: Rect::new(right - 54, inner.y + 16, 36, 36),
            view: Rect::new(
                inner.x + side as i32,
                inner.y + head,
                main,
                inner.height.saturating_sub(head as u32),
            ),
            x: inner.x + (side + pad) as i32,
            width: main.saturating_sub(2 * pad + GUTTER),
            lead,
            tail,
        }
    }
    fn phone_sized(sheet: Rect, foot: bool, lying: bool) -> Self {
        let right = sheet.x + sheet.width as i32;
        let strip = sheet.y + PHONE_HEAD;
        let top = PHONE_HEAD + STRIP;
        let end = if foot { 57 } else { 0 };
        Self {
            size: Size::Phone,
            touch: false,
            sheet,
            inner: sheet,
            side: 0,
            nav: Rect::new(
                sheet.x,
                strip,
                sheet.width.saturating_sub(end),
                STRIP as u32 - 1,
            ),
            begins: px(strip),
            marked: true,
            foot: foot.then(|| Rect::new(right - 52, strip + 5, 44, 44)),
            cross: Rect::new(right - 52, sheet.y + 12, 44, 44),
            view: Rect::new(
                sheet.x,
                sheet.y + top,
                sheet.width,
                sheet.height.saturating_sub(top as u32),
            ),
            x: sheet.x + 16,
            width: sheet.width.saturating_sub(32 + GUTTER),
            lead: if lying { 14 } else { 18 },
            tail: 36,
        }
    }
    /// A channel's or a category's settings, which have a name and no mark:
    /// the list begins where the two lines end.
    pub fn unmarked(self) -> Self {
        if self.phone() {
            return Self { tail: 18, ..self };
        }
        let begins = self.begins - px(36) + OWNER_TALL;
        let nav = self.nav;
        let y = snap(begins);
        Self {
            nav: Rect::new(nav.x, y, nav.width, nav.height + (nav.y - y) as u32),
            begins,
            marked: false,
            ..self
        }
    }
    /// Where a finger is the main pointer its rows are as tall as a phone's.
    pub fn touched(self, touch: bool) -> Self {
        if !touch || self.phone() {
            return Self { touch, ..self };
        }
        let more = FINGER - ROW;
        let foot = self.foot.map(|r| {
            let y = r.y - more as i32;
            Rect::new(r.x, y, r.width, FINGER)
        });
        let nav = Rect {
            height: self.nav.height.saturating_sub(foot.map_or(0, |_| more)),
            ..self.nav
        };
        Self {
            touch,
            nav,
            foot,
            ..self
        }
    }
    /// How tall a row of the list beside the pane is.
    fn row(&self) -> u32 {
        if self.touch { FINGER } else { ROW }
    }
    pub fn phone(&self) -> bool {
        self.size == Size::Phone
    }
    /// Where the pane's first section begins, in 64ths of a pixel: the head
    /// ends between two pixels.
    pub fn top(&self) -> i32 {
        match self.size {
            Size::Phone => px(self.view.y + self.lead),
            _ => px(self.inner.y + self.lead) + HEAD,
        }
    }
    /// How far a pane that ends at `end`, in 64ths, scrolls. `bar` says
    /// whether the save bar floats over its foot.
    pub fn most(&self, end: i32, bar: bool) -> i32 {
        let tail = match (bar, self.size) {
            (false, _) => self.tail,
            (true, Size::Phone) => 168,
            (true, _) => 104,
        };
        (snap(end + px(tail)) - self.view.y - self.view.height as i32).max(0)
    }
    /// Draws what stands inside the sheet's border, which may be thinner
    /// than a pixel: the way out from the right end, the action under the
    /// list from the foot, and all the rest from the upper left corner.
    pub fn within<T>(&self, s: &mut Surface, r: Rect, draw: impl FnOnce(&mut Surface) -> T) -> T {
        if self.phone() {
            return draw(s);
        }
        s.inside((r == self.cross, self.foot == Some(r)), draw)
    }
    /// The face or the mark of whose settings these are.
    pub fn owner(&self) -> Option<Rect> {
        let at = |i: Rect| Rect::new(i.x + 20, i.y + 20, 36, 36);
        (self.marked && !self.phone()).then(|| at(self.inner))
    }
    /// The list of panes, scrolled by `at`: every caption with the names
    /// under it and whether each is the open one. The rows come in the same
    /// order.
    pub fn list<'a, N>(
        &self,
        groups: impl IntoIterator<Item = (&'static str, N)>,
        at: i32,
    ) -> PaneList
    where
        N: IntoIterator<Item = (&'a str, bool)>,
    {
        let nav = self.nav;
        let mut list = PaneList::default();
        let mut pos = if self.phone() {
            px(8)
        } else {
            self.begins - px(nav.y)
        };
        for (caption, names) in groups {
            if !self.phone() {
                pos += px(if list.captions.is_empty() { 10 } else { 18 });
                list.captions.push((caption, CAPTION.at(px(nav.y) + pos)));
                pos += CAPTION.line() + px(6);
            }
            for (name, on) in names {
                if self.phone() {
                    let long = tab_face(true, on).run_advance(name) as i32 + px(52);
                    let (from, to) = (snap(pos), snap(pos + long));
                    let tab = Rect::new(nav.x + from, nav.y + 5, (to - from) as u32, 44);
                    list.rows.push(tab);
                    list.rest.push(0);
                    pos += long + px(4);
                } else {
                    let y = nav.y + snap(pos);
                    list.rows.push(Rect::new(
                        nav.x + 12,
                        y,
                        nav.width.saturating_sub(24),
                        self.row(),
                    ));
                    list.rest.push(pos - px(snap(pos)));
                    pos += px(self.row() as i32);
                }
            }
        }
        // The gap after the last tab makes way for the strip's own padding.
        let (end, room) = if self.phone() {
            (snap(pos + px(4)), nav.width)
        } else {
            (snap(pos + px(16)), nav.height)
        };
        list.most = (end - room as i32).max(0);
        list.at = at.clamp(0, list.most);
        for row in &mut list.rows {
            if self.phone() {
                row.x -= list.at
            } else {
                row.y -= list.at;
                if list.most > 0 {
                    row.width = row.width.saturating_sub(GUTTER)
                }
            }
        }
        for caption in &mut list.captions {
            caption.1 = caption.1.raised(list.at)
        }
        list
    }
    /// How far the list is scrolled once `row` is in view, as little as
    /// that takes.
    pub fn reveal(&self, list: &PaneList, row: Rect) -> i32 {
        let nav = self.nav;
        let (start, end) = if self.phone() {
            let from = row.x - nav.x;
            (from, from + row.width as i32 - nav.width as i32)
        } else {
            let from = row.y - nav.y;
            (from, from + row.height as i32 - nav.height as i32)
        };
        (list.at + start.min(0) + end.max(0)).clamp(0, list.most)
    }
    /// The scrollbar beside the list. A strip of tabs shows none.
    pub fn list_bar(&self, list: &PaneList) -> Option<Bar> {
        (list.most > 0 && !self.phone()).then(|| Bar {
            view: self.nav,
            tall: self.nav.height as i32 + list.most,
            at: list.at,
        })
    }
    /// The scrollbar beside a pane that scrolls `most` and is at `at`.
    pub fn pane_bar(&self, most: i32, at: i32) -> Option<Bar> {
        (most > 0 && self.view.height > 0).then(|| Bar {
            view: self.view,
            tall: self.view.height as i32 + most,
            at,
        })
    }
}

/// `.sv-item`: 13 px in the strip, 550 on the open pane.
fn tab_face(phone: bool, on: bool) -> Face {
    Face::new(if phone { 13 } else { 14 }, if on { 550 } else { 450 })
}

/// What scrolls in the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scroller {
    List,
    Pane,
    /// A textarea in the pane.
    Field,
}
/// What the pointer made of the scrollbars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dragged {
    No,
    Used,
    /// This one is to be scrolled so far.
    To(Scroller, i32),
}
/// The thumb the pointer holds, and how far below its top.
#[derive(Default)]
pub(crate) struct Grip(Option<(Scroller, i32)>);
impl Grip {
    /// Drags a thumb and turns a page on a press past it. Ask before the
    /// controls: a thumb that is held has the pointer to itself.
    pub fn hear(
        &mut self,
        e: &Event,
        pointer: Option<(i32, i32)>,
        bar: impl Fn(Scroller) -> Option<Bar>,
    ) -> Dragged {
        if let Some((what, grab)) = self.0 {
            return match e {
                Event::Move(_, y) => {
                    bar(what).map_or(Dragged::Used, |b| Dragged::To(what, b.under(y - grab)))
                }
                // Out of the window it still holds.
                Event::Leave => Dragged::Used,
                Event::Up | Event::Down | Event::Blur => {
                    self.0 = None;
                    if matches!(e, Event::Up) {
                        Dragged::Used
                    } else {
                        Dragged::No
                    }
                }
                _ => Dragged::No,
            };
        }
        let (Event::Down, Some((x, y))) = (e, pointer) else {
            return Dragged::No;
        };
        for what in [Scroller::Field, Scroller::List, Scroller::Pane] {
            let Some(b) = bar(what).filter(|b| b.track().contains(x, y)) else {
                continue;
            };
            let thumb = b.thumb();
            if !thumb.contains(x, y) {
                return Dragged::To(what, b.paged(y));
            }
            self.0 = Some((what, y - thumb.y));
            return Dragged::Used;
        }
        Dragged::No
    }
    fn holds(&self, what: Scroller) -> bool {
        self.0.is_some_and(|(held, _)| held == what)
    }
}

impl ChatScene {
    /// The sheet with the pane's `name` and `about` in its head. Its lower
    /// edge comes in over the first 24 px the pane is `scrolled`.
    pub(crate) fn paint_settings_sheet(
        &self,
        s: &mut Surface,
        shell: &SettingsShell,
        (name, about): (&str, &str),
        scrolled: i32,
    ) {
        let a = &self.appearance;
        let tones = &a.tones;
        let (sheet, inner, nav) = (shell.sheet, shell.inner, shell.nav);
        if shell.phone() {
            s.fill(sheet, PANEL);
            let line = nav.y + nav.height as i32;
            s.border_start(Rect::new(sheet.x, line, sheet.width, 1), tones.line_subtle);
            if shell.foot.is_some() {
                let x = nav.x + nav.width as i32;
                s.border_start(Rect::new(x, nav.y, 1, nav.height), tones.line_subtle);
            }
        } else {
            s.shadow(sheet, 18, 34, 90, tones.elev_modal);
            s.rounded(sheet, 18, PANEL);
            // The canvas mixed into the sheet makes the panel deeper.
            let ground = blend(a.colors[13], 55, a.colors[1]);
            let side = Rect::new(inner.x, inner.y, shell.side, inner.height);
            s.with_clip(side, |s| {
                let round = Rect::new(side.x, side.y, side.width + 18, side.height);
                s.rounded(round, 17, ground)
            });
            let x = side.x + side.width as i32 - 1;
            shell.within(s, shell.nav, |s| {
                s.border_end(Rect::new(x, side.y, 1, side.height), tones.line_subtle)
            });
            if let Some(foot) = shell.foot {
                let line = Rect::new(side.x, foot.y - 9, side.width - 1, 1);
                shell.within(s, foot, |s| s.border_start(line, tones.line_subtle));
            }
            s.border(sheet, 18, 1, LINE);
        }
        shell.within(s, shell.view, |s| {
            self.paint_settings_head(s, shell, (name, about), scrolled)
        });
    }
    fn paint_settings_head(
        &self,
        s: &mut Surface,
        shell: &SettingsShell,
        (name, about): (&str, &str),
        scrolled: i32,
    ) {
        let (inner, tones) = (shell.inner, &self.appearance.tones);
        let right = inner.x + inner.width as i32;
        let (title, sentence, x, y, gap) = if shell.phone() {
            let words = PHONE_NAME.line() + px(3) + PHONE_SENTENCE.line();
            let y = px(inner.y) + (px(PHONE_HEAD - 1) - words) / 2;
            (PHONE_NAME, PHONE_SENTENCE, inner.x + 16, y, 10)
        } else {
            let x = inner.x + shell.side as i32 + 40;
            (NAME, SENTENCE, x, px(inner.y + 26), 16)
        };
        let end = shell.cross.x - gap;
        view::label_face(s, x, title.at(y), end, name, title.face(), INK);
        let y = y + title.line() + px(3);
        view::label_face(s, x, sentence.at(y), end, about, sentence.face(), DIM);
        if scrolled > 0 {
            let c = tones.line_subtle;
            let shown = i32::from(c.a) * scrolled.min(24) / 24;
            let y = if shell.phone() {
                inner.y + PHONE_HEAD - 1
            } else {
                shell.view.y - 1
            };
            let x = inner.x + shell.side as i32;
            s.border_start(
                Rect::new(x, y, (right - x) as u32, 1),
                Color::rgba(c.r, c.g, c.b, shown as u8),
            );
        }
    }
    /// Whose settings these are, beside the mark [`SettingsShell::owner`]
    /// has the place of. A phone leaves both out.
    pub(crate) fn paint_settings_owner(
        &self,
        s: &mut Surface,
        shell: &SettingsShell,
        name: &str,
        note: &str,
    ) {
        if shell.phone() {
            return;
        }
        let inner = shell.inner;
        let (x, y) = match shell.owner() {
            Some(mark) => (mark.x + 46, px(mark.y) + (px(36) - OWNER_TALL) / 2),
            None => (inner.x + 20, px(inner.y + 20)),
        };
        let end = inner.x + shell.side as i32 - 21;
        view::label_face(s, x, OWNER.at(y), end, name, OWNER.face(), INK);
        let y = y + OWNER.line() + px(1);
        view::label_face(s, x, OWNER_NOTE.at(y), end, note, OWNER_NOTE.face(), DIM);
    }
    pub(crate) fn paint_settings_captions(
        &self,
        s: &mut Surface,
        shell: &SettingsShell,
        list: &PaneList,
    ) {
        s.with_clip(shell.nav, |s| {
            for &(caption, y) in &list.captions {
                CAPTION.face().draw(s, shell.nav.x + 22, y, caption, DIM);
            }
        });
    }
    /// One row of the list, or the action at its foot, which on a phone is
    /// its icon alone.
    pub(crate) fn paint_settings_tab(
        &self,
        s: &mut Surface,
        shell: &SettingsShell,
        r: Rect,
        tab: PaneTab,
        at: State,
    ) {
        if at.off {
            let still = State::default();
            return s.group(Pose::faded(0.45), r, |s| {
                self.paint_settings_tab(s, shell, r, tab, still)
            });
        }
        let alone = shell.phone() && shell.foot == Some(r);
        let text = self.appearance.colors[4];
        let wash = |share| Color::rgba(text.r, text.g, text.b, share);
        let ground = match (tab.on, at.hot, tab.danger) {
            (true, ..) => wash(23),
            (_, true, Danger::No) => wash(13),
            (_, true, _) => self.appearance.tones.danger_soft,
            _ => wash(0),
        };
        let (ink, mark) = match (tab.danger, tab.on, at.hot) {
            (Danger::Always, ..) | (Danger::Pointed, _, true) => (RED, RED),
            (Danger::Pointed, ..) => (BODY, if at.focus { RED } else { BODY }),
            (_, true, _) => (INK, LILAC),
            (_, _, true) => (INK, BODY),
            _ => (BODY, DIM),
        };
        let id = (tab.icon, tab.label);
        let ground = s.ease("settings tab", id, ground, FAST);
        let ink = s.ease("settings tab ink", id, ink, FAST);
        let mark = s.ease("settings tab icon", id, mark, FAST);
        s.rounded(r, 8, ground);
        let lead = match (alone, shell.phone()) {
            (true, _) => (r.width as i32 - 18) / 2,
            (_, true) => 13,
            _ => 10,
        };
        let y = r.y + (r.height as i32 - 18) / 2;
        icon(s, tab.icon, r.x + lead, y, 18, mark);
        if !alone {
            let face = tab_face(shell.phone(), tab.on);
            // Its line rounds on its own, not with the row.
            let (size, line) = (face.size(), 160 * face.size());
            let over = (100 * r.height as i32 - line as i32) / 2 + tab.rest * 100 / 64;
            let y = LineBox::below(size, line, r.y, over);
            let end = r.x + r.width as i32 - lead + 1;
            view::label_face(s, r.x + 39, y, end, tab.label, face, ink);
        }
        if at.focus {
            self.kit(Place::Sheet, PANEL).ring(s, r, 8);
        }
    }
    /// A scrollbar's mark, stronger while its thumb is pointed at or held.
    pub(crate) fn paint_settings_bar(
        &self,
        s: &mut Surface,
        bar: Option<Bar>,
        what: Scroller,
        grip: &Grip,
    ) {
        let Some(bar) = bar else { return };
        let over = self
            .pointer
            .is_some_and(|(x, y)| bar.thumb().contains(x, y));
        let ink = if over || grip.holds(what) {
            self.appearance.tones.line_strong
        } else {
            LINE
        };
        s.fill(bar.mark(), ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chrome's boxes for the account's settings: the sheet, the pane's
    /// column, the top of its first section and the two buttons.
    #[test]
    fn the_frame_stands_where_the_browser_has_it() {
        let at = |w, h| SettingsShell::of(w, h, true);
        let desk = at(1440, 900);
        assert_eq!(desk.sheet, Rect::new(160, 50, 1120, 800));
        assert_eq!((desk.x, desk.width), (453, 778));
        assert_eq!(snap(desk.top()), 148);
        assert_eq!(desk.cross, Rect::new(1225, 67, 36, 36));
        assert_eq!(desk.foot, Some(Rect::new(173, 803, 227, 34)));
        let tablet = at(1000, 800);
        assert_eq!(tablet.sheet, Rect::new(16, 16, 968, 768));
        assert_eq!((tablet.x, tablet.width), (261, 690));
        // A window's height never makes it a phone.
        assert_eq!(at(1280, 320).side, 252);
        let phone = at(390, 844);
        assert_eq!(phone.sheet, Rect::new(0, 0, 390, 844));
        assert_eq!((phone.x, phone.width), (16, 350));
        assert_eq!((phone.view.y, snap(phone.top())), (127, 145));
        assert_eq!(phone.nav, Rect::new(0, 69, 333, 57));
        assert_eq!(phone.foot, Some(Rect::new(338, 74, 44, 44)));
        // Lying on its side it has less air over the pane.
        assert_eq!(snap(at(740, 360).top()), 141);
    }

    #[test]
    fn a_name_without_a_mark_brings_the_list_up_to_it() {
        let shell = SettingsShell::of(1280, 800, true).unmarked();
        assert_eq!(shell.owner(), None);
        assert_eq!(shell.nav.y, SettingsShell::of(1280, 800, true).nav.y - 1);
        let one = shell.list([("Ogólne", [("Przegląd", true)])], 0);
        // 63.34 px of the name and 35.19 of the caption.
        assert_eq!(one.rows[0].y, 25 + 99);
    }

    /// A finger's rows, also the one at the foot, which the list makes room for.
    #[test]
    fn a_finger_has_taller_rows() {
        let mouse = SettingsShell::of(1440, 900, true);
        let touch = mouse.clone().touched(true);
        assert_eq!(touch.foot, Some(Rect::new(173, 793, 227, 44)));
        assert_eq!(touch.nav.height + 10, mouse.nav.height);
        let (few, more) = (list(&mouse, 12, 0), list(&touch, 12, 0));
        assert_eq!(more.rows[0], Rect::new(173, 150, 227, 44));
        assert_eq!(more.rows[3].y - few.rows[3].y, 30);
        let bar = touch.save_bar(SaveBar::default());
        assert!(bar.buttons.unwrap().iter().all(|r| r.height == 44));
        // A phone's are as tall with a mouse.
        let phone = SettingsShell::of(390, 844, true);
        assert_eq!(phone.clone().touched(true).foot, phone.foot);
    }

    /// `count` panes under two captions.
    fn list(shell: &SettingsShell, count: usize, at: i32) -> PaneList {
        let names = |n| std::iter::repeat_n(("Prywatność", false), n);
        shell.list([("KONTO", names(4)), ("APLIKACJA", names(count - 4))], at)
    }

    #[test]
    fn rows_make_room_for_the_lists_scrollbar_only_while_it_scrolls() {
        let tall = SettingsShell::of(1440, 900, true);
        let all = list(&tall, 12, 50);
        assert_eq!((all.most, all.at), (0, 0));
        assert_eq!(all.rows[0], Rect::new(173, 150, 227, 34));
        assert_eq!(all.rows[4].y, 329);
        // Two captions of 19.19 px above it: Chrome has it at 329.38.
        assert_eq!((all.rest[0], all.rest[4]), (12, 24));
        assert!(tall.list_bar(&all).is_none());
        let short = SettingsShell::of(1440, 400, true);
        let some = list(&short, 12, i32::MAX);
        assert_eq!(some.rows[0].width, 219);
        let (last, nav) = (some.rows[11], short.nav);
        assert_eq!(last.y + 34 + 16, nav.y + nav.height as i32);
        let bar = short.list_bar(&some).unwrap();
        assert!(bar.track().x >= last.x + last.width as i32);
        // What is above comes back into view by just as much as it takes.
        assert_eq!(short.reveal(&some, some.rows[0]), 35);
    }

    #[test]
    fn a_strip_of_tabs_scrolls_sideways_without_a_scrollbar() {
        let phone = SettingsShell::of(390, 844, true);
        let first = list(&phone, 12, 0);
        assert_eq!((first.rows[0].x, first.rows[0].y), (8, 74));
        assert!(first.captions.is_empty() && phone.list_bar(&first).is_none());
        let last = *first.rows.last().unwrap();
        let end = list(&phone, 12, i32::MAX);
        let tab = end.rows[11];
        assert_eq!(tab.x + tab.width as i32 + 8, 333);
        // Brought into view it touches the strip's end.
        assert_eq!(phone.reveal(&first, last), end.at - 8);
    }

    #[test]
    fn a_thumb_drags_its_own_list_and_lets_go() {
        let shell = SettingsShell::of(1440, 400, true);
        let list = list(&shell, 12, 0);
        let bars = |what| match what {
            Scroller::List => shell.list_bar(&list),
            Scroller::Pane => shell.pane_bar(500, 0),
            Scroller::Field => None,
        };
        let thumb = bars(Scroller::Pane).unwrap().thumb();
        let mut grip = Grip::default();
        let on = Some((thumb.x + 2, thumb.y + 5));
        assert_eq!(grip.hear(&Event::Down, on, bars), Dragged::Used);
        // Wherever the pointer goes sideways, by as much as it goes down.
        let far = Event::Move(5, thumb.y + 5 + 4000);
        let to = Dragged::To(Scroller::Pane, 500);
        assert_eq!(grip.hear(&far, on, bars), to);
        assert_eq!(grip.hear(&Event::Up, on, bars), Dragged::Used);
        assert_eq!(grip.hear(&far, on, bars), Dragged::No);
        // A press past the thumb turns a page, and holds nothing.
        let track = bars(Scroller::List).unwrap().track();
        let foot = Some((track.x + 2, track.y + track.height as i32 - 1));
        let page = grip.hear(&Event::Down, foot, bars);
        assert!(matches!(page, Dragged::To(Scroller::List, at) if at > 0));
        assert_eq!(grip.hear(&far, foot, bars), Dragged::No);
        // Beside the bars the press belongs to the controls.
        let row = Some((list.rows[0].x, list.rows[0].y));
        assert_eq!(grip.hear(&Event::Down, row, bars), Dragged::No);
    }
}
