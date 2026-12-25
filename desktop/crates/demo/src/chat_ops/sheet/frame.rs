//! What stands in the server's, a channel's and a category's settings, which
//! have the frame of [`SettingsShell`]: the blocks of the open pane, the save
//! bar and the question over it.
use super::typing::words_in;
use super::*;
use crate::appearance::rows::{self as set, Words, px, snap};
use crate::chat_ops::card::{Area, Entry, tabbed, turned};
use crate::controls::{Choice, Place, State, Well};
use crate::dialog::VIEW_IN;
use crate::editor::{Stretch, paint_grip};
use crate::settings_frame::{
    Danger, Dragged, FINGER, PaneList, PaneTab, SaveBar, Scroller, SettingsShell,
};
use crate::shell::Bar;
use panes::Block;
use sorting::Sort;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox, centred_in};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hit {
    Nav(Pane),
    Close,
    Save,
    Reset,
    Delete,
    Back,
    Field(usize),
    Query,
    Act(Act),
    /// A row of the open menu.
    Item(usize),
    /// A channel's, section's or sound's handle.
    Grip(Sort),
    /// A part of a sound's waveform: an end of the kept stretch, or all of it.
    Trim(sounds::Edge),
    /// The create dialog's "create now".
    Now,
    /// The window beside the settings or a dialog, which closes them.
    Out,
}
pub(super) enum Paint {
    Card(Rect),
    Heading(i32, LineBox, String),
    /// A row's title in its web weight over its wrapped detail.
    Copy(Rect, String, String, Face),
    /// The same in a row of the settings, in exact places.
    Label(Rect, form::Label),
    /// Text in a web weight, wrapped at the given line pitch.
    Faced(Rect, String, Face, u32, Color),
    /// A field, whether it takes several lines, its hint and its type.
    Field(Rect, usize, bool, &'static str, Face),
    /// The field that searches.
    Search(Rect),
    Switch(Rect, bool, bool),
    Button(Rect, panes::Button),
    Rule(Rect),
    Choice(Rect, String),
    /// The joined pill the next segments lie in.
    Track(Rect),
    /// One of inherit, allow or deny; the number is which, the flag whether
    /// it is picked.
    Segment(Rect, String, u8, bool),
    /// What a pane paints itself.
    Own(Rect, Box<dyn super::piece::Drawn>),
}
impl Paint {
    /// The box of a control that can be reached.
    pub(super) fn stop(&self) -> Option<Rect> {
        match self {
            Paint::Button(at, _)
            | Paint::Switch(at, ..)
            | Paint::Choice(at, _)
            | Paint::Segment(at, ..)
            | Paint::Field(at, ..)
            | Paint::Own(at, _) => Some(*at),
            _ => None,
        }
    }
    /// What is typed in it and the box of its words, for a field.
    pub(super) fn entry(&self, c: &ChatScene) -> Option<(Rect, Entry<Hit>)> {
        match self {
            Paint::Field(r, i, area, hint, face) => {
                let mut entry = Entry::new(Hit::Field(*i), c.sheet.field(*i), *hint, *face);
                let mut words = words_in(*r, 15);
                if *area {
                    // `.set-area`
                    entry.ink = BODY;
                    entry.area = Some(Area {
                        pitch: face.size() * 155,
                        pad: 11,
                        down: c.sheet.down,
                        corner: true,
                    });
                    words.y += 1;
                    words.height = words.height.saturating_sub(2);
                }
                Some((words, entry))
            }
            Paint::Search(r) => {
                let (hint, face) = (
                    web!("srv.members.search"),
                    form::field_face(c.sheet_large()),
                );
                let entry = Entry::new(Hit::Query, Some(&c.sheet.query), hint, face);
                // `.ss-search`: the words start after the glass.
                Some((words_in(*r, 39), entry))
            }
            Paint::Own(r, own) => own.entry(c, *r),
            _ => None,
        }
    }
}
pub(super) struct Frame {
    pub dialog: Rect,
    pub full: bool,
    /// A finger points at it, the web's `pointer:coarse`: targets are larger
    /// and nothing waits to be pointed at.
    pub touch: bool,
    pub bar: Rect,
    /// The frame settings stand in, and its list of panes.
    pub shell: SettingsShell,
    pub list: PaneList,
    pub body: Rect,
    pub save: Option<Rect>,
    /// Targets in tab order; the flag marks those that scroll with the pane.
    pub targets: Vec<(Rect, Hit, bool)>,
    pub tabs: Vec<(Rect, Pane)>,
    pub paint: Vec<Paint>,
    pub max: i32,
    /// What a pane sorts, where each of it stands at rest.
    pub sorts: Vec<(Rect, Sort)>,
    /// The list of channels in their sections.
    pub tree: Option<Rect>,
    /// How far under its whole pixel that list begins, in 64ths.
    pub tree_rest: i32,
    /// The plot of the sound page's waveform.
    pub wave: Option<Rect>,
    pub menu: Option<super::menu::Placed>,
    /// What the height of the piece placed last leaves out, in 64ths of a
    /// pixel.
    pub spare: i32,
    /// How far under its whole pixel the next piece begins, in the same.
    pub rest: i32,
    /// What a line of one pixel takes, see [`crate::controls::Screen::edge`].
    pub edge: i32,
}
impl Frame {
    /// Under the web's 480 px.
    pub fn narrow(&self) -> bool {
        self.full && self.dialog.width < 480
    }
    /// Ends the piece that began at `y` at `end`, in 64ths of a pixel: what
    /// its whole pixels leave out goes to the piece after it.
    pub fn ends(&mut self, y: i32, end: i32) -> u32 {
        let high = snap(end) - y;
        self.spare = end - px(y + high) - self.rest;
        high as u32
    }
    /// Whether fields and lists are in the size a finger needs, which a phone
    /// has as well.
    pub fn large(&self) -> bool {
        self.full || self.touch
    }
    /// How wide and tall a button is; an icon alone is a square.
    pub fn button(&self, b: &panes::Button) -> (u32, u32) {
        let control = b.control();
        let least = if self.touch { FINGER } else { 0 };
        let high = Place::Sheet.height(&control).max(least);
        let wide = if b.label.is_empty() {
            high
        } else {
            Place::Sheet.width(&control)
        };
        (wide, high)
    }
    /// Whether a control can be used now: an open menu takes the input from
    /// everything else.
    pub(super) fn reaches(&self, h: &Hit) -> bool {
        self.menu.is_some() == matches!(h, Hit::Item(_))
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        // The save bar covers the column under it.
        let open = self.body.contains(x, y) && !self.save.is_some_and(|r| r.contains(x, y));
        let listed = self.shell.nav.contains(x, y);
        self.targets
            .iter()
            .rev()
            .filter(|(_, h, scrolls)| match h {
                Hit::Nav(_) => listed,
                _ => !scrolls || open,
            })
            .find(|(r, h, _)| self.press_area(*r).contains(x, y) && self.reaches(h))
            .filter(|(r, ..)| !self.off(*r))
            .map(|(_, h, _)| h.clone())
    }
    /// Where a control takes a press: a finger may miss a switch by 9 px over
    /// and under it.
    fn press_area(&self, r: Rect) -> Rect {
        let switch = |p: &Paint| matches!(p, Paint::Switch(at, ..) if *at == r);
        if self.touch && self.paint.iter().any(switch) {
            Rect::new(r.x, r.y - 9, r.width, r.height + 18)
        } else {
            r
        }
    }
    /// What a press at the pointer means: a control, or the way out beside the
    /// settings.
    fn under(&self, pointer: Option<(i32, i32)>) -> Option<Hit> {
        let (x, y) = pointer?;
        if self.dialog.contains(x, y) {
            self.hit(x, y)
        } else {
            Some(Hit::Out)
        }
    }
    /// Whether the control at `r` cannot be used now. The pointer and Tab pass
    /// it by, as a browser's do; a reader still finds it.
    fn off(&self, r: Rect) -> bool {
        self.paint.iter().any(|p| match p {
            Paint::Button(at, b) => *at == r && b.off,
            Paint::Own(at, own) => *at == r && own.said().off,
            _ => false,
        })
    }
    /// Where Tab goes from `from`: of a permission's three answers only to the
    /// one given.
    fn next(&self, from: Option<&Hit>, reverse: bool) -> Option<&(Rect, Hit, bool)> {
        let given = |r: Rect| {
            let is = |p: &Paint| matches!(p, Paint::Segment(at, _, _, true) if *at == r);
            self.paint.iter().any(is)
        };
        let open = |i: usize| {
            let (r, h, _) = &self.targets[i];
            let stops = !matches!(h, Hit::Act(Act::Grant(..))) || given(*r);
            stops && self.reaches(h) && !self.off(*r)
        };
        let at = from.and_then(|from| self.targets.iter().position(|(_, h, _)| h == from));
        let next = tabbed(self.targets.len(), at, reverse, open)?;
        self.targets.get(next)
    }
    /// The answer an arrow, Home or End gives instead of `from`, one of a
    /// permission's three.
    fn turn(&self, from: &Hit, key: Key) -> Option<&(Rect, Hit, bool)> {
        let Hit::Act(Act::Grant(of, _)) = from else {
            return None;
        };
        let its = |h: &Hit| matches!(h, Hit::Act(Act::Grant(key, _)) if key == of);
        let all: Vec<_> = self.targets.iter().filter(|(_, h, _)| its(h)).collect();
        let at = all.iter().position(|(_, h, _)| h == from)?;
        all.get(turned(at, all.len(), key)?).copied()
    }
    /// The scrollbars of the list and the pane, `at` how far down that is.
    pub(super) fn scroll_bar(&self, what: Scroller, at: i32) -> Option<Bar> {
        match what {
            Scroller::List => self.shell.list_bar(&self.list),
            Scroller::Pane => self.shell.pane_bar(self.max, at),
            Scroller::Field => None,
        }
    }
    pub(super) fn rect(&self, hit: &Hit) -> Option<(Rect, bool)> {
        self.targets
            .iter()
            .find(|(_, h, _)| h == hit)
            .map(|(r, _, s)| (*r, *s))
    }
}
pub(super) fn mix(a: Color, b: Color, p: u32) -> Color {
    let f = |x: u8, y: u8| ((x as u32 * (100 - p) + y as u32 * p + 50) / 100) as u8;
    rgb(f(a.r, b.r), f(a.g, b.g), f(a.b, b.b))
}
/// How a note or a refusal is set, and what it says.
fn said(block: Block) -> (Words, String) {
    match block {
        Block::Alert(text) => (set::NOTE.tint(RED), text),
        Block::Note(text) => (set::NOTE, text),
        _ => (set::NOTE, String::new()),
    }
}
/// `.sc-h`: a section's name over its box, 8 px above it.
pub(super) const HEADING: Words = Words::new(14, 600, 160, INK);

impl ChatScene {
    /// [`Frame::large`], for what is painted without the frame.
    pub(super) fn sheet_large(&self) -> bool {
        self.screen().large()
    }
    /// The settings of the server, a channel or a category in the frame every
    /// settings window has.
    pub(super) fn sheet_frame(&self) -> Frame {
        let (g, s) = (&self.geometry, &self.sheet);
        let delete = self.sheet_delete().is_some();
        let mut shell = SettingsShell::of(g.w, g.h, delete).touched(self.shell.coarse);
        if s.scope != Scope::Server {
            shell = shell.unmarked();
        }
        let mut groups: Vec<(&'static str, Vec<Pane>)> = vec![];
        for p in self.offered() {
            let caption = Pane::caption(p.group());
            match groups.last_mut() {
                Some((last, panes)) if *last == caption => panes.push(p),
                _ => groups.push((caption, vec![p])),
            }
        }
        let open = s.pane;
        let listed = |at| {
            let names = groups.iter().map(|(caption, panes)| {
                let name = move |p: &Pane| (p.label(), *p == open);
                (*caption, panes.iter().map(name))
            });
            shell.list(names, at)
        };
        let panes: Vec<_> = groups.iter().flat_map(|(_, p)| p.iter().copied()).collect();
        let mut list = listed(s.strip.unwrap_or(0));
        // The list opens on the open pane.
        if s.strip.is_none()
            && let Some(i) = panes.iter().position(|p| *p == open)
        {
            list = listed(shell.reveal(&list, list.rows[i]));
        }
        let tabs: Vec<_> = list.rows.iter().copied().zip(panes).collect();
        let mut targets = vec![(shell.cross, Hit::Close, false)];
        targets.extend(tabs.iter().map(|(r, p)| (*r, Hit::Nav(*p), false)));
        targets.extend(shell.foot.map(|r| (r, Hit::Delete, false)));
        // Exceptions have their own buttons under them.
        let save = ((s.form.dirty() || s.saved) && s.pane != Pane::Access)
            .then(|| shell.save_bar(self.unsaved_sheet()));
        let sheet = shell.sheet;
        let view = shell.view;
        let mut f = Frame {
            dialog: sheet,
            full: shell.phone(),
            touch: self.shell.coarse,
            bar: Rect::new(view.x, sheet.y, view.width, (view.y - sheet.y) as u32),
            body: view,
            save: save.map(|at| at.bar),
            targets,
            tabs,
            paint: vec![],
            max: 0,
            sorts: vec![],
            tree: None,
            tree_rest: 0,
            wave: None,
            menu: None,
            spare: 0,
            rest: 0,
            edge: self.screen().edge,
            shell,
            list,
        };
        self.place_body(&mut f);
        if let Some([reset, save]) = save.and_then(|at| at.buttons) {
            let off = self.unsaved_sheet().off();
            for (r, hit, off) in [(reset, Hit::Reset, off[0]), (save, Hit::Save, off[1])] {
                if !off {
                    f.targets.push((r, hit, false))
                }
            }
        }
        self.place_sheet_menu(&mut f);
        f
    }
    /// What the save bar says of the open form.
    fn unsaved_sheet(&self) -> SaveBar {
        let s = &self.sheet;
        // A channel's name is what its server makes of it.
        let named = matches!(s.scope, Scope::Channel(_)) || !s.form.value(0).trim().is_empty();
        SaveBar {
            saved: s.saved,
            blocked: s.blocked,
            saving: s.waiting(Wait::Save),
            unready: !named,
        }
    }
    fn place_body(&self, f: &mut Frame) {
        let s = &self.sheet;
        // What stands under the head begins between two pixels.
        let (x0, w, begins) = (f.shell.x, f.shell.width, f.shell.top());
        let mut y = snap(begins) - s.scroll;
        // What `y` leaves out, in 64ths of a pixel.
        let mut rest = begins - px(snap(begins));
        // `.sc` and `.sc-h`, which stand closer on a phone.
        let (gap, lead) = if f.full { (24, 2) } else { (30, 4) };
        // The end of a heading that begins at `y`, over its box.
        let headed = |y: &mut i32, rest: &mut i32| {
            let end = px(*y) + *rest + HEADING.line() + px(8);
            *y = snap(end);
            *rest = end - px(*y);
        };
        // The line round a group is part of its box, and as thin as it is
        // drawn.
        let edge = f.edge;
        let lined = |y: &mut i32, rest: &mut i32| {
            let end = px(*y) + *rest + edge;
            *y = snap(end);
            *rest = end - px(*y);
        };
        let inner = if f.full { 17 } else { 21 };
        let ix = x0 + inner;
        let iw = w.saturating_sub(2 * inner as u32);
        let mut card: Option<(usize, i32)> = None;
        let mut rows_in_card = 0;
        let close = |paint: &mut Vec<Paint>,
                     card: &mut Option<(usize, i32)>,
                     y: &mut i32,
                     rest: &mut i32| {
            if let Some((i, top)) = card.take() {
                lined(y, rest);
                paint[i] = Paint::Card(Rect::new(x0, top, w, (*y - top).max(0) as u32));
                *y += gap;
            }
        };
        let open =
            |paint: &mut Vec<Paint>, card: &mut Option<(usize, i32)>, rows: &mut u32, y: i32| {
                *card = Some((paint.len(), y));
                paint.push(Paint::Rule(Rect::default()));
                *rows = 0;
            };
        for block in self.blocks() {
            let rule = |paint: &mut Vec<Paint>, rows: &mut u32, y: i32| {
                if *rows > 0 {
                    paint.push(Paint::Rule(Rect::new(ix, y, iw, 1)))
                }
                *rows += 1;
            };
            match block {
                Block::Section(title) => {
                    close(&mut f.paint, &mut card, &mut y, &mut rest);
                    let at = HEADING.at(px(y) + rest);
                    f.paint.push(Paint::Heading(x0 + lead, at, title));
                    headed(&mut y, &mut rest);
                    open(&mut f.paint, &mut card, &mut rows_in_card, y);
                    lined(&mut y, &mut rest);
                }
                Block::Counted(title, count) => {
                    close(&mut f.paint, &mut card, &mut y, &mut rest);
                    let top = px(y) + rest;
                    let count = overview::Count(count);
                    let x = x0 + lead + HEADING.face().width(&title) as i32 + 8;
                    let pill = count.at(x, top + HEADING.line() / 2);
                    f.paint.push(Paint::Own(pill, Box::new(count)));
                    let at = HEADING.at(top);
                    f.paint.push(Paint::Heading(x0 + lead, at, title));
                    headed(&mut y, &mut rest);
                    open(&mut f.paint, &mut card, &mut rows_in_card, y);
                    lined(&mut y, &mut rest);
                }
                Block::Marked(mark, color, title) => {
                    close(&mut f.paint, &mut card, &mut y, &mut rest);
                    // `.sc-h`: an 18 px mark and 8 px before the title.
                    let down = (HEADING.line() - px(18)) / 2;
                    let r = Rect::new(x0 + lead, snap(px(y) + rest + down), 18, 18);
                    f.paint
                        .push(Paint::Own(r, Box::new(rows::Mark(mark, color))));
                    let at = HEADING.at(px(y) + rest);
                    f.paint.push(Paint::Heading(r.x + 26, at, title));
                    headed(&mut y, &mut rest);
                    open(&mut f.paint, &mut card, &mut rows_in_card, y);
                    lined(&mut y, &mut rest);
                }
                Block::Headed(title, mut b) => {
                    close(&mut f.paint, &mut card, &mut y, &mut rest);
                    let (bw, bh) = f.button(&b);
                    // The button goes under a heading that leaves it no room.
                    let end = x0 + w as i32 - lead;
                    let named = Face::new(14, 600).width(&title);
                    if named + 8 + bw + 8 > w {
                        let at = HEADING.at(px(y) + rest);
                        f.paint.push(Paint::Heading(x0 + lead, at, title));
                        headed(&mut y, &mut rest);
                    } else {
                        let down = (px(bh as i32) - HEADING.line()) / 2;
                        let at = HEADING.at(px(y) + rest + down);
                        f.paint.push(Paint::Heading(x0 + lead, at, title));
                    }
                    let r = b.at(end - bw as i32, px(y) + rest, (bw, bh));
                    f.targets.push((r, Hit::Act(b.act.clone()), true));
                    f.paint.push(Paint::Button(r, b));
                    y += bh as i32 + 8;
                    open(&mut f.paint, &mut card, &mut rows_in_card, y);
                    lined(&mut y, &mut rest);
                }
                Block::Own(piece) => {
                    if card.is_none() {
                        open(&mut f.paint, &mut card, &mut rows_in_card, y);
                        lined(&mut y, &mut rest);
                    }
                    if piece.ruled() {
                        let under = rows_in_card > 0;
                        rule(&mut f.paint, &mut rows_in_card, y);
                        if under && piece.under_rule() {
                            lined(&mut y, &mut rest);
                        }
                    }
                    let begins = piece.begins();
                    f.rest = rest;
                    y += piece.place(f, Rect::new(ix, y, iw, 0)) as i32;
                    rest += std::mem::take(&mut f.spare);
                    if begins {
                        rows_in_card = 0;
                    }
                }
                Block::Loose(piece) => {
                    close(&mut f.paint, &mut card, &mut y, &mut rest);
                    f.rest = rest;
                    y += piece.place(f, Rect::new(x0, y, w, 0)) as i32;
                    rest += std::mem::take(&mut f.spare);
                }
                Block::Foot(note, buttons) => {
                    if card.is_none() {
                        open(&mut f.paint, &mut card, &mut rows_in_card, y);
                        lined(&mut y, &mut rest);
                    }
                    let under = rows_in_card > 0;
                    rule(&mut f.paint, &mut rows_in_card, y);
                    if under {
                        lined(&mut y, &mut rest);
                    }
                    let from = px(y) + rest;
                    rest += self.place_foot(f, (ix, from, iw), note, buttons);
                }
                Block::Back(label) => {
                    let from = px(y) + rest;
                    let back = rows::Back(label, rest);
                    let r = form::boxed(x0 - 6, from, back.width(), rows::Back::TALL);
                    f.paint.push(Paint::Own(r, Box::new(back)));
                    f.targets.push((r, Hit::Back, true));
                    rest += rows::Back::TALL + px(14);
                }
                Block::Preview(mut p) => {
                    close(&mut f.paint, &mut card, &mut y, &mut rest);
                    let h = p.tall(w, f.full);
                    let at = form::boxed(x0, px(y) + rest, w, h);
                    p.rest = px(y) + rest - px(at.y);
                    f.paint.push(Paint::Own(at, p));
                    rest += h + px(24);
                }
                Block::Lock(text) => {
                    close(&mut f.paint, &mut card, &mut y, &mut rest);
                    rest += form::say(f, (x0, px(y) + rest, w), set::NOTE, text) + px(16);
                }
                Block::Note(_) | Block::Alert(_) if card.is_none() => {
                    let (words, text) = said(block);
                    // `.set-note` stands 4 px higher than what is before it
                    // leaves off, and 10 px under another one.
                    rest -= px(4);
                    rest += form::say(f, (x0, px(y) + rest, w), words, text) + px(14);
                }
                Block::Alert(_) => {
                    // Inside a card it keeps the rows' inset and sits under
                    // the row it refuses, as the web's line under a field.
                    let (words, text) = said(block);
                    rest += px(if rows_in_card == 0 { 14 } else { -4 });
                    rest += form::say(f, (ix, px(y) + rest, iw), words, text) + px(14);
                }
                Block::Note(_) => {
                    let (words, text) = said(block);
                    rule(&mut f.paint, &mut rows_in_card, y);
                    rest += px(14);
                    rest += form::say(f, (ix, px(y) + rest, iw), words, text) + px(14);
                }
                Block::Row(title, detail, control) => {
                    if card.is_none() {
                        open(&mut f.paint, &mut card, &mut rows_in_card, y);
                        lined(&mut y, &mut rest);
                    }
                    // The rule over a row is a pixel of it.
                    let under = i32::from(rows_in_card > 0) * edge;
                    rule(&mut f.paint, &mut rows_in_card, y);
                    let top = px(y) + rest + under;
                    let end = top + self.place_form_row(f, (ix, top, iw), (title, detail), control);
                    y = snap(end);
                    rest = end - px(y);
                }
            }
            // A row that ends between two pixels hands that on.
            let end = px(y) + rest;
            y = snap(end);
            rest = end - px(y);
        }
        close(&mut f.paint, &mut card, &mut y, &mut rest);
        let end = px(y + s.scroll) + rest;
        f.max = f.shell.most(end, f.save.is_some());
    }
    pub(crate) fn paint_server_sheet(&self, s: &mut Surface) {
        self.draw_sheet_dialog(s);
        self.paint_open_sheet(s);
        self.paint_sheet_question(s);
    }
    fn paint_open_sheet(&self, s: &mut Surface) {
        if !self.sheet.open || self.dialog_here() {
            return;
        }
        let scrim = self.appearance.tones.scrim_strong;
        let id = std::mem::discriminant(&self.sheet.scope);
        let sheet = || self.sheet_frame().dialog;
        crate::dialog::settings(s, id, scrim, sheet, |s| self.draw_server_sheet(s));
    }
    fn draw_server_sheet(&self, s: &mut Surface) {
        let f = self.sheet_frame();
        let c = &self.appearance.colors;
        // `--set-group` on `--set-sheet`.
        let (ground, card) = (SHEET, CARD);
        let edge = self.appearance.tones.line_subtle;
        // Nothing under an open list, menu or question is pointed at, and a
        // question has the keyboard too.
        let asked = self.sheet.confirm.is_some();
        let covered =
            self.sheet.picks.over || f.menu.is_some() || self.sheet.colour.is_some() || asked;
        let hover_at = |r: Rect| !covered && self.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let sheet = &self.sheet;
        let focus = sheet.focus.as_ref().filter(|_| !asked);
        let target = |h: &Hit| f.rect(h).map(|(r, _)| r);
        let state = |r: Rect, h: &Hit| State {
            hot: hover_at(r),
            focus: self.keyed(focus == Some(h)),
            ..State::default()
        };
        let shell = &f.shell;
        self.paint_settings_sheet(s, shell, self.bar_words(), sheet.scroll);
        shell.within(s, shell.view, |s| {
            if let Some(mark) = shell.owner() {
                self.server_mark(s, mark, 11, Face::new(13, 700));
            }
            let (name, caption) = self.sheet_heading();
            self.paint_settings_owner(s, shell, &name, caption);
            self.paint_settings_captions(s, shell, &f.list);
        });
        let tabs = |s: &mut Surface| {
            for ((r, p), rest) in f.tabs.iter().zip(&f.list.rest) {
                let tab = PaneTab {
                    label: p.label(),
                    icon: p.icon(),
                    on: *p == sheet.pane,
                    rest: *rest,
                    ..PaneTab::default()
                };
                let state = State {
                    hot: hover_at(*r) && hover_at(shell.nav),
                    ..state(*r, &Hit::Nav(*p))
                };
                self.paint_settings_tab(s, shell, *r, tab, state);
            }
        };
        shell.within(s, shell.nav, |s| s.with_clip(shell.nav, tabs));
        if let Some(r) = shell.foot {
            let tab = PaneTab {
                label: self.sheet_delete().map_or("", |d| d.0),
                icon: "trash",
                danger: Danger::Always,
                ..PaneTab::default()
            };
            let state = state(r, &Hit::Delete);
            shell.within(s, r, |s| self.paint_settings_tab(s, shell, r, tab, state));
        }
        // The pane.
        let kit = self.kit(Place::Sheet, card);
        let bare = self.kit(Place::Sheet, ground);
        let way_out = state(shell.cross, &Hit::Close);
        shell.within(s, shell.cross, |s| bare.cross(s, shell.cross, way_out));
        let held = |r: Rect| sheet.pressed.as_ref().and_then(target) == Some(r);
        let at = |r: Rect| {
            let hot = hover_at(r) && f.body.contains(r.x + 1, r.y + 1);
            State {
                hot,
                down: hot && held(r),
                ..State::default()
            }
        };
        let pane = (std::mem::discriminant(&sheet.scope), sheet.pane as u8);
        let pose = s.play("sheet pane", pane, &VIEW_IN);
        let paint = |s: &mut Surface| {
            for p in &f.paint {
                match p {
                    Paint::Card(r) => {
                        s.rounded(*r, 14, card);
                        s.border(*r, 14, 1, edge);
                    }
                    // `.sc-h`, 14/600.
                    Paint::Heading(x, y, t) => Face::new(14, 600).draw(s, *x, *y, t, INK),
                    Paint::Copy(r, title, detail, face) => s.with_clip(*r, |s| {
                        face.draw(s, r.x, r.y, title, INK);
                        for (i, line) in wrap(detail, 13, r.width.max(1)).enumerate() {
                            draw(s, r.x, r.y + 22 + i as i32 * 19, line, 13, DIM);
                        }
                    }),
                    Paint::Label(r, label) => label.paint(s, *r),
                    Paint::Faced(r, text, face, pitch, color) => {
                        let top = r.y + centred_in(face.size(), 100 * *pitch, *pitch);
                        for (i, line) in face.wrap(text, r.width.max(1)).enumerate() {
                            face.draw(s, r.x, top + i as i32 * *pitch as i32, line, *color);
                        }
                    }
                    Paint::Field(r, ..) | Paint::Search(r) => {
                        let Some((words, entry)) = p.entry(self) else {
                            continue;
                        };
                        let on = focus == Some(&entry.hit);
                        let state = State {
                            focus: on,
                            ..at(*r)
                        };
                        kit.field(s, *r, Well::Set, state, false);
                        if let Paint::Search(r) = p {
                            let y = r.y + (r.height as i32 - 16) / 2;
                            icon(s, "search", r.x + 13, y, 16, DIM);
                        }
                        self.paint_entry(s, words, &entry, on);
                        if entry.area.is_some() {
                            let inner = Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
                            paint_grip(s, inner, entry.bar(words).is_some());
                        }
                    }
                    Paint::Switch(r, on, enabled) => {
                        let off = !*enabled;
                        kit.switch(s, *r, *on, State { off, ..at(*r) });
                    }
                    Paint::Button(r, b) => {
                        let state = State {
                            off: b.off,
                            ..at(*r)
                        };
                        // One beside a heading is on the sheet itself.
                        let under = |p: &Paint| matches!(p, Paint::Card(c) if c.contains(r.x, r.y));
                        let kit = if f.paint.iter().any(under) {
                            &kit
                        } else {
                            &bare
                        };
                        kit.button(s, *r, &b.control(), state);
                    }
                    Paint::Rule(r) => s.border_start(*r, edge),
                    Paint::Choice(r, label) if matches!(sheet.scope, Scope::Channel(_)) => {
                        let face = form::field_face(self.sheet_large());
                        kit.native(s, *r, (label, face, INK), 14, at(*r));
                    }
                    Paint::Choice(r, label) => {
                        let open = self
                            .open_pick()
                            .and_then(|(slot, _)| target(&Hit::Act(Act::Pick(slot))))
                            == Some(*r);
                        kit.select(s, *r, Some(&Choice::new(label)), "", open, at(*r));
                    }
                    Paint::Track(r) => kit.track(s, *r),
                    Paint::Segment(r, label, n, on) => {
                        let live = Color::rgba(c[9].r, c[9].g, c[9].b, 51);
                        let own = match n {
                            1 => Some((live, MINT)),
                            2 => Some((self.appearance.tones.danger_soft, RED)),
                            _ => None,
                        };
                        kit.cell(s, *r, label, *on, own, at(*r));
                    }
                    Paint::Own(r, own) => {
                        // What it paints can stand away from its place.
                        let far = own.strays();
                        let reach = Rect::new(r.x, r.y - far, r.width, r.height + 2 * far as u32);
                        if reach.intersection(f.body).is_some() {
                            let hot = !covered
                                && self.pointer.is_some_and(|(x, y)| {
                                    r.contains(x, y) && f.hit(x, y).is_some()
                                });
                            let focus = focus.and_then(target) == Some(*r);
                            let state = State {
                                hot,
                                down: hot && held(*r),
                                focus: self.keyed(focus),
                                off: false,
                            };
                            own.draw(self, s, *r, state);
                        }
                    }
                }
            }
        };
        // A role and a sound are edited in place of the list they are in.
        let edits = (sheet.role.is_some(), sheet.sound.is_some());
        let place = (&sheet.scope, sheet.pane as u8, edits);
        shell.within(s, shell.view, |s| {
            s.group_in(f.body, pose, |s| s.place(place, (0, -sheet.scroll), paint))
        });
        // What stands outside the scrolling column.
        let bar_at = |r: Rect| {
            let hot = hover_at(r);
            State {
                hot,
                down: hot && held(r),
                ..State::default()
            }
        };
        if f.save.is_some() {
            let bar = self.unsaved_sheet();
            let state = |hit: Hit| State {
                focus: self.keyed(focus == Some(&hit)),
                ..target(&hit).map_or(State::default(), bar_at)
            };
            let states = [Hit::Reset, Hit::Save].map(state);
            let tries = sheet.nudges;
            self.paint_save_bar(s, ("sheet", tries), &shell.save_bar(bar), bar, states);
        }
        for what in [Scroller::List, Scroller::Pane] {
            let bar = f.scroll_bar(what, sheet.scroll);
            self.paint_settings_bar(s, bar, what, &sheet.grip);
        }
        // Keyboard focus outside text fields.
        if let Some(h) = focus
            && !matches!(h, Hit::Field(_) | Hit::Query | Hit::Item(_))
            && !matches!(h, Hit::Nav(_) | Hit::Delete | Hit::Close)
            && !matches!(h, Hit::Save | Hit::Reset)
            && self.keyed(true)
            && let Some((r, scrolls)) = f.rect(h)
            && !f
                .paint
                .iter()
                .any(|p| matches!(p, Paint::Own(at, _) if *at == r))
            && (!scrolls || f.body.contains(r.x, r.y + r.height as i32 / 2))
        {
            let radius = match f.paint.iter().find(|p| p.stop() == Some(r)) {
                Some(Paint::Switch(..) | Paint::Segment(..)) => r.height / 2,
                Some(Paint::Choice(..)) => 10,
                _ => 8,
            };
            kit.ring(s, r, radius);
        }
        self.draw_sound_picker(s, &f);
        self.draw_picks(s, Some(&f));
        self.draw_role_colour(s, &f);
        self.draw_sheet_menu(s, &f);
    }

    pub(crate) fn server_sheet_cursor(&self) -> Cursor {
        if self.dialog_here() {
            return self.dialog_cursor();
        }
        if self.sheet.picks.over || self.sheet.colour.is_some() {
            return Cursor::Pointer;
        }
        if let Some(cursor) = self.sheet_question_cursor() {
            return cursor;
        }
        if self.sheet_carries() {
            return Cursor::Grabbing;
        }
        let f = self.sheet_frame();
        if self.sheet.stretch.held() || self.over_area_corner(&f).is_some() {
            return Cursor::ResizeHeight;
        }
        match self.pointer.and_then(|(x, y)| f.hit(x, y)) {
            Some(Hit::Field(_) | Hit::Query) => Cursor::Text,
            Some(Hit::Grip(_)) => Cursor::Grab,
            // A row with a check box of the browser's own keeps the arrow.
            Some(Hit::Act(Act::BotRoom(..))) => Cursor::Default,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    /// Input for the open sheet. It takes every event while open, then hands
    /// the app the next waiting request.
    pub(crate) fn server_sheet_event(&mut self, e: &Event, now_ms: u64) -> bool {
        if !self.sheet.open {
            return false;
        }
        self.recheck_sheet();
        if self.hear_composing(e) {
            return true;
        }
        if self.sheet.open && !self.sheet_dialog_event(e) && !self.sound_picker_event(e) {
            self.sheet_input(e, now_ms);
        }
        if let Some(by) = self.sheet.paged.take() {
            self.page_sheet(by, now_ms);
        }
        if self.sheet.focus.is_some() {
            self.sheet.past.clone_from(&self.sheet.focus);
        }
        self.flush_sheet();
        true
    }
    /// What scrolls in the open sheet, its pane or a dialog's list, and how
    /// far it does.
    fn sheet_pane(&self) -> (Rect, i32) {
        if let Some(card) = self.dialog_card() {
            return (card.view, card.max);
        }
        let f = self.sheet_frame();
        (f.body, f.max)
    }
    pub(crate) fn sheet_view(&self) -> Option<Rect> {
        self.sheet.open.then(|| self.sheet_pane().0)
    }
    /// Moves the pane, or the list of a dialog, by a key.
    fn page_sheet(&mut self, by: i64, now_ms: u64) {
        let (view, max) = self.sheet_pane();
        // At its edge, where no textarea takes the wheel.
        let over = (view.x + 1, view.y + view.height as i32 / 2);
        let at = self.sheet.scroll.min(max);
        self.key_scroll_over(over, (at, max), by, now_ms);
    }
    fn sheet_input(&mut self, e: &Event, now_ms: u64) {
        let f = self.sheet_frame();
        // A press beside the settings is for what lies open over them.
        let over = self.open_pick().is_some() || self.sheet.colour.is_some();
        if self.sheet_menu_event(e, &f, now_ms)
            || self.pick_event(e, &f, now_ms)
            || self.role_colour_event(e, &f)
            || self.sheet_question_event(e)
            || self.area_corner_event(e, &f)
            || self.sheet_bar_event(e, &f)
        {
            return;
        }
        if self.trim_event(e, &f) || self.sort_event(e, &f, now_ms) {
            return;
        }
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                self.drag_in_sheet();
            }
            Event::Leave | Event::Blur => {
                self.pointer = None;
                self.sheet.pressed = None;
            }
            Event::Down => {
                let hit = f.under(self.pointer);
                self.point_in_sheet(hit.as_ref());
                self.sheet.pressed = hit.filter(|h| !over || *h != Hit::Out);
            }
            Event::Up => {
                let pressed = self.sheet.pressed.take();
                match f.under(self.pointer) {
                    hit if hit != pressed => {}
                    Some(Hit::Out) => self.sheet_close_requested(),
                    Some(h) => {
                        self.sheet.focus = Some(h.clone());
                        self.sheet_activate(h);
                    }
                    None => {}
                }
            }
            Event::Scroll(d) => {
                let over = |r: Rect| self.pointer.is_some_and(|(x, y)| r.contains(x, y));
                if over(f.shell.nav) {
                    let at = i64::from(f.list.at) + d;
                    self.sheet.strip = Some(at.clamp(0, i64::from(f.list.most)) as i32);
                    return;
                }
                let hit = self.pointer.and_then(|(x, y)| f.hit(x, y));
                if !self.roll_in_sheet(hit.as_ref(), *d) {
                    self.sheet.scroll =
                        (self.sheet.scroll as i64 + d).clamp(0, f.max as i64) as i32;
                }
            }
            Event::Tab { reverse } => {
                if let Some((r, h, scrolls)) = f.next(self.sheet.keyed_from(), *reverse) {
                    self.reach_sheet_stop(&f, *r, h.clone(), *scrolls)
                }
            }
            Event::Key(Key::Escape) => self.sheet_close_requested(),
            Event::Key(k @ (Key::Enter | Key::Submit)) => match self.sheet.focus.clone() {
                Some(Hit::Field(_)) if self.sheet_takes_lines() => {
                    if *k == Key::Enter {
                        self.type_in_sheet("\n")
                    }
                }
                Some(Hit::Field(LOOSE)) if self.sheet.pane == Pane::Webhooks => {
                    self.sheet_act(Act::CreateHook)
                }
                Some(Hit::Field(i)) if i == LOOSE + 1 && self.sheet.pane == Pane::Webhooks => {
                    self.sheet_act(Act::SaveRename)
                }
                Some(Hit::Field(LOOSE)) if self.sheet.pane == Pane::Emoji => {
                    self.sheet_act(Act::SaveEmoji)
                }
                // A pane's fields stand in no form: the bar saves them.
                Some(Hit::Field(_) | Hit::Query) | None => {}
                Some(h) => self.sheet_press(&f, h),
            },
            Event::Text(t) => match self.sheet.focus.clone() {
                Some(Hit::Field(_) | Hit::Query) => self.type_in_sheet(t),
                Some(h) if t == " " => self.sheet_press(&f, h),
                _ => {}
            },
            Event::Key(Key::SelectAll) => self.pick_all_in_sheet(),
            Event::Key(k @ (Key::Copy | Key::Cut)) => self.take_from_sheet(*k == Key::Cut),
            Event::Extend(k) => {
                self.edit_in_sheet(*k, true);
            }
            Event::Key(k) if self.turn_sheet_answer(&f, *k) => {}
            Event::Key(k) if self.edit_in_sheet(*k, false) => {}
            Event::Key(k) => self.sheet.paged = smooth::key_step(*k, f.body.height),
            _ => {}
        }
    }
    /// The pane's textarea, while the pointer is on the corner that sizes it.
    fn over_area_corner(&self, f: &Frame) -> Option<Rect> {
        let at = self.pointer?;
        let on = |p: &Paint| match p {
            Paint::Field(r, _, true, ..) if Stretch::corner(*r, at) => Some(*r),
            _ => None,
        };
        let over = matches!(f.hit(at.0, at.1), Some(Hit::Field(_)));
        // Its bar ends over the corner.
        let bar = self.sheet_field_bar(f);
        let barred = bar.is_some_and(|bar| bar.track().contains(at.0, at.1));
        (f.paint.iter().find_map(on)).filter(|_| over && !barred)
    }
    /// Drags that corner. The web sets no height it ends at.
    fn area_corner_event(&mut self, e: &Event, f: &Frame) -> bool {
        let field = self.over_area_corner(f);
        let limits = (form::AREA, i32::MAX);
        let heard = self.sheet.stretch.hear(e, self.pointer, field, limits);
        if heard && let Event::Move(x, y) = *e {
            self.pointer = Some((x, y));
        }
        heard
    }
    /// Drags the scrollbars of the list and the pane.
    fn sheet_bar_event(&mut self, e: &Event, f: &Frame) -> bool {
        let at = self.sheet.scroll;
        // A press only finds the textarea's where the pane shows it.
        let on = self.pointer.and_then(|(x, y)| f.hit(x, y));
        let seen = !matches!(e, Event::Down) || matches!(on, Some(Hit::Field(_)));
        let typed = self.sheet_field_bar(f).filter(|_| seen);
        let bar = |what| match what {
            Scroller::Field => typed,
            _ => f.scroll_bar(what, at),
        };
        match self.sheet.grip.hear(e, self.pointer, bar) {
            Dragged::No => return false,
            Dragged::Used => {}
            Dragged::To(Scroller::List, at) => self.sheet.strip = Some(at),
            Dragged::To(Scroller::Pane, at) => self.sheet.scroll = at,
            Dragged::To(Scroller::Field, at) => self.sheet.down = at,
        }
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y))
        }
        true
    }
    /// Scrolls the list of panes as little as shows `pane`.
    fn show_sheet_tab(&mut self, pane: Pane) {
        let f = self.sheet_frame();
        if let Some((r, _)) = f.tabs.iter().find(|(_, p)| *p == pane) {
            self.sheet.strip = Some(f.shell.reveal(&f.list, *r))
        }
    }
    /// Focuses a control, from Tab or assistive technology, and scrolls the
    /// pane to show it.
    pub(super) fn reach_sheet_stop(&mut self, f: &Frame, r: Rect, h: Hit, scrolls: bool) {
        if let Hit::Nav(p) = h {
            self.show_sheet_tab(p)
        }
        self.sheet.focus = Some(h);
        self.tabbed_in_sheet();
        if scrolls {
            self.show_in_pane(f, r);
        }
    }
    /// Scrolls the pane as little as shows the control at `r`.
    pub(super) fn show_in_pane(&mut self, f: &Frame, r: Rect) {
        let foot = f.save.map_or(16, |s| s.height as i32 + 32);
        let (top, bottom) = (f.body.y + 8, f.body.y + f.body.height as i32 - foot);
        let end = r.y + r.height as i32;
        if r.y < top {
            self.sheet.scroll = (self.sheet.scroll - (top - r.y)).max(0);
        } else if end > bottom {
            self.sheet.scroll = (self.sheet.scroll + end - bottom).min(f.max);
        }
    }
    /// Enter or Space on a control, unless it cannot be used now.
    fn sheet_press(&mut self, f: &Frame, hit: Hit) {
        if f.rect(&hit).is_none_or(|(r, _)| !f.off(r)) {
            self.sheet_activate(hit)
        }
    }
    /// An arrow, Home or End among a permission's answers gives another one.
    fn turn_sheet_answer(&mut self, f: &Frame, key: Key) -> bool {
        let on = self.sheet.focus.as_ref();
        let Some((r, hit, scrolls)) = on.and_then(|h| f.turn(h, key)).cloned() else {
            return false;
        };
        self.reach_sheet_stop(f, r, hit.clone(), scrolls);
        self.sheet_activate(hit);
        true
    }
    pub(super) fn sheet_activate(&mut self, hit: Hit) {
        match hit {
            Hit::Nav(p) => {
                self.show_sheet_tab(p);
                self.select_pane(p);
                // The open one is a little wider.
                self.show_sheet_tab(p)
            }
            Hit::Close | Hit::Out => self.sheet_close_requested(),
            Hit::Save => self.save_sheet(),
            Hit::Reset => {
                self.sheet.form.reset();
                self.sheet.blocked = false;
                self.sheet.nudges = 0;
                self.sheet.error.clear();
            }
            Hit::Delete => {
                if let Some((_, act)) = self.sheet_delete() {
                    self.sheet_act(act)
                }
            }
            Hit::Back => self.leave_sheet_page(),
            // A dialog's own, and what is held rather than pressed.
            Hit::Now | Hit::Field(_) | Hit::Query | Hit::Grip(_) | Hit::Trim(_) => {}
            Hit::Act(act) => self.sheet_act(act),
            Hit::Item(i) => self.choose_sheet_item(i),
        }
    }
}
