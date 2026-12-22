//! What stands in the server's, a channel's and a category's settings, which
//! have the frame of [`SettingsShell`], and in the dialogs that ask for as
//! much: the blocks of the open pane, the save bar and the question over it.
use super::*;
use crate::appearance::rows::{Words, px, snap};
use crate::controls::{self, Choice, Look, Place, State, Well, select_height};
use crate::dialog::VIEW_IN;
use crate::settings_frame::{Danger, Dragged, PaneList, PaneTab, SaveBar, Scroller, SettingsShell};
use crate::shell::Bar;
use panes::{Block, Control, Mark, Tone};
use sorting::Sort;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::Pose;
use stellarr_ui::text::{
    Face, centred, centred_in, draw_weighted, in_input, line_count, weighted_width,
};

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
    Yes,
    No,
    Typed,
    Choice(usize),
    /// A row of the open menu.
    Item(usize),
    /// A channel's, section's or sound's handle.
    Grip(Sort),
    /// A part of a sound's waveform: an end of the kept stretch, or all of it.
    Trim(sounds::Edge),
    /// The create dialog's "create now".
    Now,
}
pub(super) enum Paint {
    Card(Rect),
    Heading(i32, i32, String),
    /// A row's title in its web weight over its wrapped detail.
    Copy(Rect, String, String, Face),
    /// The same in a row of the settings, in exact places.
    Label(Rect, form::Label),
    Text(Rect, String, u32, Color),
    /// Text in a web weight, wrapped at the given line pitch.
    Faced(Rect, String, Face, u32, Color),
    /// A field; a few take their row's type for what is typed and the hint.
    Field(Rect, usize, bool, &'static str, Option<(Face, Face)>),
    /// The field that searches, and whether it carries the lens.
    Search(Rect, bool),
    Switch(Rect, bool, bool),
    Button(Rect, panes::Button),
    Mark(Rect, Mark),
    Rule(Rect),
    Tag(Rect, String),
    Choice(Rect, String),
    /// The joined pill the next segments lie in.
    Track(Rect),
    /// One of inherit, allow or deny; the number is which, the flag whether
    /// it is picked.
    Segment(Rect, String, u8, bool),
    Caption(Rect, String),
    Plus(Rect),
    Rail(Rect, bool, String),
    Glyph(Rect, bool),
    Fresh(Rect),
    Grip(Rect, bool),
    /// The row being carried, held in its place.
    Lifted(Rect),
    /// Where it lands: a line between rows, or the group it goes into.
    Landing(Rect, bool),
    /// Its name under the pointer.
    Carried(Rect, String, Face),
    Radio(Rect, bool),
    Sticker(Rect, &'static str),
    /// What a pane paints itself.
    Own(Rect, Box<dyn super::piece::Drawn>),
}
impl Paint {
    /// The box of a control that can be reached.
    pub(super) fn stop(&self) -> Option<Rect> {
        match self {
            Paint::Button(at, _)
            | Paint::Switch(at, ..)
            | Paint::Radio(at, _)
            | Paint::Choice(at, _)
            | Paint::Segment(at, ..)
            | Paint::Plus(at)
            | Paint::Glyph(at, _)
            | Paint::Field(at, ..)
            | Paint::Own(at, _) => Some(*at),
            _ => None,
        }
    }
}
/// One line of a dialog's head: where it starts, its words, size and ink.
pub(super) type HeadLine = (i32, i32, String, u32, Color);
pub(super) struct Frame {
    pub dialog: Rect,
    pub full: bool,
    /// A finger points at it, the web's `pointer:coarse`: targets are larger
    /// and nothing waits to be pointed at.
    pub touch: bool,
    pub bar: Rect,
    /// The frame settings stand in, and its list of panes. The dialogs of
    /// this sheet have their own.
    pub shell: Option<(SettingsShell, PaneList)>,
    pub main: Rect,
    pub body: Rect,
    pub pad: i32,
    pub save: Option<Rect>,
    pub card: Option<Rect>,
    /// Targets in tab order; the flag marks those that scroll with the pane.
    pub targets: Vec<(Rect, Hit, bool)>,
    pub tabs: Vec<(Rect, Pane)>,
    pub paint: Vec<Paint>,
    pub max: i32,
    /// The rows a pane sorts and the places to drop on, top to bottom.
    pub sorts: Vec<(Rect, Sort)>,
    /// The plot of the sound page's waveform.
    pub wave: Option<Rect>,
    /// The create dialog's preview column.
    pub aside: Option<Rect>,
    /// A short dialog's title and sentence, wrapped.
    pub head: Vec<HeadLine>,
    pub menu: Option<super::menu::Placed>,
    /// What the height of the piece placed last leaves out, in 64ths of a
    /// pixel.
    pub spare: i32,
}
impl Frame {
    /// Whether a control can be used now: a question and an open menu each
    /// take the input from everything else.
    pub(super) fn reaches(&self, h: &Hit) -> bool {
        if self.card.is_some() {
            matches!(h, Hit::Yes | Hit::No | Hit::Typed | Hit::Choice(_))
        } else {
            self.menu.is_some() == matches!(h, Hit::Item(_))
        }
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        // The save bar covers the column under it.
        let open = self.body.contains(x, y) && !self.save.is_some_and(|r| r.contains(x, y));
        let listed = self.nav().is_some_and(|nav| nav.contains(x, y));
        self.targets
            .iter()
            .rev()
            .filter(|(_, h, scrolls)| match h {
                Hit::Nav(_) => listed,
                _ => !scrolls || open,
            })
            .find(|(r, h, _)| r.contains(x, y) && self.reaches(h))
            .map(|(_, h, _)| h.clone())
    }
    /// What the list of panes scrolls in.
    fn nav(&self) -> Option<Rect> {
        self.shell.as_ref().map(|(shell, _)| shell.nav)
    }
    /// The scrollbars of the list and the pane, `at` how far down that is.
    pub(super) fn scroll_bar(&self, what: Scroller, at: i32) -> Option<Bar> {
        let (shell, list) = self.shell.as_ref()?;
        match what {
            Scroller::List => shell.list_bar(list),
            Scroller::Pane => shell.pane_bar(self.max, at),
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
/// A button's width; `.inv-send` has its own padding.
pub(super) fn sized(b: &panes::Button, place: Place) -> u32 {
    match b.tone {
        // `.inv-send`: 13 px at 600, 14 px either side.
        Tone::Soft(_) => weighted_width(&b.label, 13, 600) + 28,
        // `.inv-send.sent`: the 14 px tick, a 6 px gap and 8 px either side.
        Tone::Sent => weighted_width(&b.label, 13, 600) + 36,
        // An icon alone is a square.
        _ if b.label.is_empty() => place.height(&b.control()),
        _ => place.width(&b.control()),
    }
}
/// The height of a row of buttons.
fn tall(buttons: &[panes::Button], place: Place) -> u32 {
    let heights = buttons.iter().map(|b| place.height(&b.control()));
    heights.max().unwrap_or(0)
}
/// Lays out buttons from the right edge, wrapping into rows 8 px apart.
pub(super) fn row_of(
    buttons: &[panes::Button],
    right: i32,
    left: i32,
    y: i32,
    place: Place,
) -> (Vec<Rect>, u32) {
    let height = tall(buttons, place);
    let mut rects = vec![];
    let mut x = right;
    let mut top = y;
    for b in buttons.iter().rev() {
        let w = sized(b, place).min((right - left).max(60) as u32);
        if x - (w as i32) < left && x != right {
            x = right;
            top += height as i32 + 8;
        }
        x -= w as i32;
        rects.push(Rect::new(x, top, w, height));
        x -= 8;
    }
    rects.reverse();
    (rects, (top - y) as u32 + height)
}
fn text_height(text: &str, size: u32, w: u32, leading: u32) -> u32 {
    if text.is_empty() {
        0
    } else {
        line_count(text, size, w.max(1)) * leading
    }
}
fn faced_height(text: &str, face: Face, w: u32, leading: u32) -> u32 {
    if text.is_empty() {
        0
    } else {
        face.line_count(text, w.max(1)) * leading
    }
}
/// A row's name: `.sec-copy b` and `.int-txt b`.
pub(super) const ITEM: Face = Face::new(14, 550);
/// A row's label: `.sv-pane .frm-lab` is 14/500; the server dialog's field
/// labels are 13/550 and its switch and option rows 14/550.
fn row_face(scope: &Scope, control: &Control) -> Face {
    match (scope, control) {
        (Scope::NewServer, Control::Input(..) | Control::Area(..) | Control::Buttons(_)) => {
            Face::new(13, 550)
        }
        (Scope::NewServer, _) => Face::new(14, 550),
        _ => Face::new(14, 500),
    }
}
/// `.sc-h`: a section's name over its box, 8 px above it.
const HEADING: Words = Words::new(14, 600, 160, INK);
/// `.ss-tag`: 11/650.
fn tag_face() -> Face {
    Face::new(11, 650)
}
/// The confirm dialog's title is 20/700, kept at 18 here.
fn card_title() -> Face {
    Face::new(18, 700)
}

impl ChatScene {
    /// Whose buttons the pane has: the settings sheet's (`.sv`), the
    /// create-server steps' or, in the other dialogs, the app's own.
    pub(super) fn place(&self) -> Place {
        let scope = &self.sheet.scope;
        if *scope == Scope::NewServer {
            Place::Steps
        } else if scope.dialog() {
            Place::Room
        } else {
            Place::Sheet
        }
    }
    /// Whose the save bar's are, which is a create dialog's foot too.
    fn bar_place(&self) -> Place {
        if self.sheet.scope.creates() {
            Place::Dialog
        } else {
            Place::Sheet
        }
    }
    /// The save bar's two buttons: the way back, then the deed.
    fn bar_buttons(&self) -> [controls::Button<'static>; 2] {
        let (reset, save) = self.bar_labels();
        let back = if self.sheet.scope.creates() {
            Look::Plain
        } else {
            Look::Quiet
        };
        [
            controls::Button::new(back, reset),
            controls::Button::new(Look::Primary, save),
        ]
    }
    pub(super) fn sheet_frame(&self) -> Frame {
        let g = &self.geometry;
        let (w, h) = (g.w, g.h);
        if !self.sheet.scope.dialog() {
            return self.settings_sheet_frame();
        }
        // The server's create dialog is wider, with its preview beside it.
        let making = self.sheet.scope == Scope::NewServer;
        let full = w < if making { 768 } else { 560 };
        let (dialog, pad) = if full {
            (Rect::new(0, 0, w, h), 16)
        } else {
            let (dw, dh) = if making {
                (900.min(w - 48), h.saturating_sub(48).min(620))
            } else {
                (520.min(w - 32), h.saturating_sub(48).min(680))
            };
            (
                Rect::new(((w - dw) / 2) as i32, ((h - dh) / 2) as i32, dw, dh),
                28,
            )
        };
        let bottom = dialog.y + dialog.height as i32;
        let mut bar = Rect::new(dialog.x, dialog.y, dialog.width, if full { 68 } else { 90 });
        let top = bar.y + bar.height as i32;
        let mut main = Rect::new(dialog.x, top, dialog.width, (bottom - top).max(0) as u32);
        // A title or sentence too long for one line wraps, and the bar grows
        // by the lines it adds.
        let head = if !making {
            let (lines, grow) = self.dialog_head(bar, full, pad);
            bar.height += grow;
            main.y += grow as i32;
            main.height = main.height.saturating_sub(grow);
            lines
        } else {
            vec![]
        };
        let aside = (making && !full).then(|| {
            let r = Rect::new(
                dialog.x + dialog.width as i32 - 380,
                dialog.y,
                380,
                dialog.height,
            );
            bar.width = bar.width.saturating_sub(380);
            main.width = main.width.saturating_sub(380);
            r
        });
        let mut f = Frame {
            dialog,
            full,
            touch: self.shell.coarse,
            bar,
            shell: None,
            main,
            body: main,
            pad,
            save: None,
            card: None,
            targets: vec![],
            tabs: vec![],
            paint: vec![],
            max: 0,
            sorts: vec![],
            wave: None,
            aside,
            head,
            menu: None,
            spare: 0,
        };
        let close = if full {
            Rect::new(bar.x + bar.width as i32 - 52, bar.y + 12, 44, 44)
        } else {
            Rect::new(bar.x + bar.width as i32 - 54, bar.y + 16, 36, 36)
        };
        f.targets.push((close, Hit::Close, false));
        if making {
            self.place_making_footer(&mut f);
        } else if self.sheet.scope.creates() {
            f.save = Some(if full {
                Rect::new(
                    main.x + 12,
                    bottom - 124,
                    main.width.saturating_sub(24),
                    112,
                )
            } else {
                Rect::new(
                    main.x + pad,
                    bottom - 74,
                    main.width.saturating_sub(2 * pad as u32),
                    58,
                )
            });
        }
        self.place_body(&mut f);
        if !making {
            self.place_create_buttons(&mut f);
        }
        self.place_card(&mut f);
        self.place_sheet_menu(&mut f);
        f
    }
    /// The settings of the server, a channel or a category in the frame every
    /// settings window has.
    fn settings_sheet_frame(&self) -> Frame {
        let (g, s) = (&self.geometry, &self.sheet);
        let delete = self.sheet_delete().is_some();
        let mut shell = SettingsShell::of(g.w, g.h, delete);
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
            main: view,
            body: view,
            pad: shell.x - view.x,
            save: save.map(|at| at.bar),
            card: None,
            targets,
            tabs,
            paint: vec![],
            max: 0,
            sorts: vec![],
            wave: None,
            aside: None,
            head: vec![],
            menu: None,
            spare: 0,
            shell: Some((shell, list)),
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
        self.place_card(&mut f);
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
    /// The two buttons at a create dialog's foot, side by side under its
    /// words on a phone.
    fn place_create_buttons(&self, f: &mut Frame) {
        let Some(r) = f.save else { return };
        let (reset, save) = if f.full {
            let half = r.width.saturating_sub(32) / 2;
            (
                Rect::new(r.x + 12, r.y + 56, half, 44),
                Rect::new(r.x + 20 + half as i32, r.y + 56, half, 44),
            )
        } else {
            let [rw, sw] = self.bar_buttons().map(|b| self.bar_place().width(&b));
            let right = r.x + r.width as i32 - 10;
            (
                Rect::new(right - sw as i32 - 8 - rw as i32, r.y + 11, rw, 36),
                Rect::new(right - sw as i32, r.y + 11, sw, 36),
            )
        };
        f.targets.push((reset, Hit::Reset, false));
        f.targets.push((save, Hit::Save, false));
    }
    /// The create dialog's footer: back on the left, the ways forward on the
    /// right, stacked full width on a narrow window as the web's are.
    fn place_making_footer(&self, f: &mut Frame) {
        let foot = self.making_footer();
        let main = f.main;
        let bottom = f.dialog.y + f.dialog.height as i32;
        let buttons: Vec<_> = foot
            .buttons()
            .into_iter()
            .map(|(hit, b)| (hit, Place::Steps.width(&b)))
            .collect();
        if f.full {
            let h = buttons.len() as i32 * 52 + 16;
            let r = Rect::new(main.x, bottom - h, main.width, h as u32);
            f.save = Some(r);
            // The harmless one nearest the thumb.
            for (n, (hit, _)) in buttons.into_iter().rev().enumerate() {
                let b = Rect::new(
                    r.x + 16,
                    r.y + 8 + n as i32 * 52,
                    r.width.saturating_sub(32),
                    44,
                );
                f.targets.push((b, hit, false));
            }
            return;
        }
        let r = Rect::new(main.x, bottom - 76, main.width, 76);
        f.save = Some(r);
        let mut right = r.x + r.width as i32 - f.pad;
        let mut placed = vec![];
        for (hit, w) in buttons.into_iter().rev() {
            let x = if hit == Hit::Reset {
                r.x + f.pad
            } else {
                right -= w as i32;
                let x = right;
                right -= 10;
                x
            };
            placed.push((Rect::new(x, r.y + 20, w, 36), hit, false));
        }
        placed.reverse();
        f.targets.extend(placed);
    }
    /// `.am-head`: a short dialog's title at 1.25 and its sentence at 1.45,
    /// 6 px apart, wrapping instead of being cut. Find servers centres both,
    /// as the web does for a dialog that is a list to pick from. Returns the
    /// lines and the height they add to the bar.
    fn dialog_head(&self, bar: Rect, full: bool, pad: i32) -> (Vec<HeadLine>, u32) {
        let centered = self.sheet.scope == Scope::Discover;
        // The centred 24 px title takes the nearest drawn size, 25.
        let (title_size, detail_size) = match (full, centered) {
            (false, true) => (25, 14),
            (false, false) => (20, 14),
            (true, _) => (20, 13),
        };
        let (title_lh, detail_lh) = (title_size / 4 * 5, (detail_size * 29 + 10) / 20);
        // 64 px clear of the close button, and as much on the left when
        // centred; 56 on a narrow window.
        let side = if centered && full { 56 } else { 64 };
        let left = if centered {
            bar.x + side
        } else if full {
            bar.x + 16
        } else {
            bar.x + pad
        };
        let room = (bar.x + bar.width as i32 - side - left).max(1) as u32;
        let (title, detail) = self.bar_text();
        let titles: Vec<&str> = wrap(&title, title_size, room).collect();
        // A centred sentence keeps to `max-width: 42ch`.
        let detail_room = if centered {
            room.min(42 * width("0", detail_size))
        } else {
            room
        };
        let details: Vec<&str> = if detail.is_empty() {
            vec![]
        } else {
            wrap(detail, detail_size, detail_room).collect()
        };
        let at = |line: &str, size: u32| {
            if centered {
                bar.x + (bar.width as i32 - width(line, size) as i32) / 2
            } else {
                left
            }
        };
        let mut lines = vec![];
        let mut y = bar.y + if full { 18 } else { 24 };
        let lead = centred_in(title_size, 100 * title_lh, title_lh);
        for line in &titles {
            lines.push((
                at(line, title_size),
                y + lead,
                (*line).to_owned(),
                title_size,
                INK,
            ));
            y += title_lh as i32;
        }
        y += 6;
        let lead = centred_in(detail_size, 100 * detail_lh, detail_lh);
        for line in &details {
            lines.push((
                at(line, detail_size),
                y + lead,
                (*line).to_owned(),
                detail_size,
                BODY,
            ));
            y += detail_lh as i32;
        }
        let more = |n: usize| n.max(1) as u32 - 1;
        (
            lines,
            more(titles.len()) * title_lh + more(details.len()) * detail_lh,
        )
    }
    /// The save bar's two buttons; a create dialog cancels and creates.
    pub(super) fn bar_labels(&self) -> (&'static str, &'static str) {
        if self.sheet.scope.creates() {
            (web!("common.cancel"), self.create_footer().1)
        } else {
            (web!("common.reset"), web!("common.saveChanges"))
        }
    }
    fn place_body(&self, f: &mut Frame) {
        let s = &self.sheet;
        // In settings what stands under the head begins between two pixels.
        let (x0, w, begins) = match &f.shell {
            Some((shell, _)) => (shell.x, shell.width, shell.top()),
            None => (
                f.main.x + f.pad,
                f.main.width.saturating_sub(2 * f.pad as u32),
                px(f.body.y + if f.full { 18 } else { 6 }),
            ),
        };
        let mut y = snap(begins) - s.scroll;
        // What `y` leaves out, in 64ths of a pixel.
        let mut rest = begins - px(snap(begins));
        let start = y;
        // `.sc` and `.sc-h`, which stand closer on a phone.
        let (gap, lead) = if f.full && f.shell.is_some() {
            (24, 2)
        } else {
            (30, 4)
        };
        // The end of a heading that begins at `y`, over its box.
        let headed = |y: &mut i32, rest: &mut i32| {
            let end = px(*y) + *rest + HEADING.line() + px(8);
            *y = snap(end);
            *rest = end - px(*y);
        };
        // The line round a settings group is part of its box.
        let edge = i32::from(f.shell.is_some());
        let inner = if f.full { 16 } else { 20 } + edge;
        let ix = x0 + inner;
        let iw = w.saturating_sub(2 * inner as u32);
        let place = self.place();
        let mut card: Option<(usize, i32)> = None;
        let mut rows_in_card = 0;
        let close = |paint: &mut Vec<Paint>, card: &mut Option<(usize, i32)>, y: &mut i32| {
            if let Some((i, top)) = card.take() {
                *y += edge;
                paint[i] = Paint::Card(Rect::new(x0, top, w, (*y - top).max(0) as u32));
                *y += gap;
            }
        };
        let open = |paint: &mut Vec<Paint>,
                    card: &mut Option<(usize, i32)>,
                    rows: &mut u32,
                    y: &mut i32| {
            *card = Some((paint.len(), *y));
            paint.push(Paint::Rule(Rect::default()));
            *rows = 0;
            *y += edge;
        };
        for block in self.blocks() {
            let (sort, block) = match block {
                Block::Sorted(sort, block) => (Some(sort), *block),
                block => (None, block),
            };
            let top = y;
            let rule = |paint: &mut Vec<Paint>, rows: &mut u32, y: i32| {
                if *rows > 0 {
                    paint.push(Paint::Rule(Rect::new(ix, y, iw, 1)))
                }
                *rows += 1;
            };
            match block {
                Block::Section(title) => {
                    close(&mut f.paint, &mut card, &mut y);
                    let at = HEADING.at(px(y) + rest);
                    f.paint.push(Paint::Heading(x0 + lead, at, title));
                    headed(&mut y, &mut rest);
                    open(&mut f.paint, &mut card, &mut rows_in_card, &mut y);
                }
                Block::Counted(title, count) => {
                    close(&mut f.paint, &mut card, &mut y);
                    let top = px(y) + rest;
                    let count = overview::Count(count);
                    let x = x0 + lead + HEADING.face().width(&title) as i32 + 8;
                    let pill = count.at(x, top + HEADING.line() / 2);
                    f.paint.push(Paint::Own(pill, Box::new(count)));
                    let at = HEADING.at(top);
                    f.paint.push(Paint::Heading(x0 + lead, at, title));
                    headed(&mut y, &mut rest);
                    open(&mut f.paint, &mut card, &mut rows_in_card, &mut y);
                }
                Block::Marked(mark, color, title) => {
                    close(&mut f.paint, &mut card, &mut y);
                    // `.sc-h`: an 18 px mark and 8 px before the title.
                    let r = Rect::new(x0 + lead, y + 2, 18, 18);
                    f.paint
                        .push(Paint::Own(r, Box::new(rows::Mark(mark, color))));
                    let at = HEADING.at(px(y) + rest);
                    f.paint.push(Paint::Heading(r.x + 26, at, title));
                    headed(&mut y, &mut rest);
                    open(&mut f.paint, &mut card, &mut rows_in_card, &mut y);
                }
                Block::Headed(title, b) => {
                    close(&mut f.paint, &mut card, &mut y);
                    let (bw, bh) = (sized(&b, place), place.height(&b.control()));
                    // The button goes under a heading that leaves it no room.
                    let end = x0 + w as i32 - lead;
                    let named = Face::new(14, 600).width(&title);
                    if named + 8 + bw + 8 > w {
                        let at = HEADING.at(px(y) + rest);
                        f.paint.push(Paint::Heading(x0 + lead, at, title));
                        headed(&mut y, &mut rest);
                    } else {
                        let down = (bh as i32 - 18) / 2;
                        f.paint.push(Paint::Heading(x0 + lead, y + down, title));
                    }
                    let r = Rect::new(end - bw as i32, y, bw, bh);
                    f.targets.push((r, Hit::Act(b.act.clone()), true));
                    f.paint.push(Paint::Button(r, b));
                    y += bh as i32 + 8;
                    open(&mut f.paint, &mut card, &mut rows_in_card, &mut y);
                }
                Block::Own(piece) => {
                    if card.is_none() {
                        open(&mut f.paint, &mut card, &mut rows_in_card, &mut y);
                    }
                    if piece.ruled() {
                        let under = rows_in_card > 0;
                        rule(&mut f.paint, &mut rows_in_card, y);
                        y += i32::from(under && piece.under_rule()) * edge;
                    }
                    let begins = piece.begins();
                    y += piece.place(f, Rect::new(ix, y, iw, 0)) as i32;
                    rest += std::mem::take(&mut f.spare);
                    if begins {
                        rows_in_card = 0;
                    }
                }
                Block::Loose(piece) => {
                    close(&mut f.paint, &mut card, &mut y);
                    y += piece.place(f, Rect::new(x0, y, w, 0)) as i32;
                }
                Block::Break => close(&mut f.paint, &mut card, &mut y),
                Block::Title(text) => {
                    close(&mut f.paint, &mut card, &mut y);
                    // A dialog's own page carries the web's larger title,
                    // with its sentence right under it: `.title` is 24/650,
                    // a size not baked, and a sound's own 16/600.
                    let (face, pitch, gap) = if s.scope == Scope::NewServer {
                        (Face::new(20, 650), 26, 8)
                    } else {
                        (Face::new(16, 600), 22, 20)
                    };
                    let h = faced_height(&text, face, w, pitch);
                    f.paint
                        .push(Paint::Faced(Rect::new(x0, y, w, h), text, face, pitch, INK));
                    y += h as i32 + gap;
                }
                Block::Sticker(name) => {
                    close(&mut f.paint, &mut card, &mut y);
                    let r = Rect::new(x0 + (w as i32 - 104) / 2, y, 104, 104);
                    f.paint.push(Paint::Sticker(r, name));
                    y += 112;
                }
                Block::Foot(note, buttons) => {
                    if card.is_none() {
                        open(&mut f.paint, &mut card, &mut rows_in_card, &mut y);
                    }
                    let under = i32::from(rows_in_card > 0) * edge;
                    rule(&mut f.paint, &mut rows_in_card, y);
                    y += under;
                    // `.ss-foot`: the note stays beside its buttons while it
                    // has 240 px, and stands over them when it would not.
                    let need: u32 = buttons.iter().map(|b| sized(b, place) + 8).sum();
                    let beside = note.is_empty() || buttons.is_empty() || iw >= need + 248;
                    let tw = if beside && !buttons.is_empty() {
                        iw.saturating_sub(need + 8)
                    } else {
                        iw
                    };
                    let th = text_height(&note, 13, tw, 19) as i32;
                    let end = ix + iw as i32;
                    let bh = match buttons.len() {
                        0 => 0,
                        _ => row_of(&buttons, end, ix, 0, place).1 as i32,
                    };
                    let (ty, by, high) = if beside {
                        let high = th.max(bh);
                        ((high - th) / 2, (high - bh) / 2, high)
                    } else {
                        (0, th + 16, th + 16 + bh)
                    };
                    let r = Rect::new(ix, y + 14 + ty, tw, th as u32);
                    f.paint.push(Paint::Text(r, note, 13, DIM));
                    let (rects, _) = row_of(&buttons, end, ix, y + 14 + by, place);
                    for (r, b) in rects.into_iter().zip(buttons) {
                        f.paint.push(Paint::Button(r, b.clone()));
                        f.targets.push((r, Hit::Act(b.act), true));
                    }
                    y += high + 28;
                }
                Block::Sorted(..) => {}
                Block::Head(buttons) => {
                    close(&mut f.paint, &mut card, &mut y);
                    let (rects, h) = row_of(&buttons, x0 + w as i32, x0, y, place);
                    for (r, b) in rects.into_iter().zip(buttons) {
                        f.paint.push(Paint::Button(r, b.clone()));
                        f.targets.push((r, Hit::Act(b.act), true));
                    }
                    y += h as i32 + 16;
                }
                Block::Back(label) => {
                    let back = rows::Back(label);
                    let r = Rect::new(x0 - 6, y, back.width(), 33);
                    f.paint.push(Paint::Own(r, Box::new(back)));
                    f.targets.push((r, Hit::Back, true));
                    y += 47;
                }
                Block::Preview(p) => {
                    close(&mut f.paint, &mut card, &mut y);
                    let h = p.tall(w, f.full);
                    f.paint.push(Paint::Own(Rect::new(x0, y, w, h), p));
                    y += h as i32 + 24;
                }
                Block::Server(name) => {
                    // `.ch-place-server`, 16/600: the regular 16.
                    f.paint
                        .push(Paint::Text(Rect::new(x0, y, w, 20), name, 16, INK));
                    y += 34;
                }
                Block::Caption(text, act) => {
                    close(&mut f.paint, &mut card, &mut y);
                    f.paint
                        .push(Paint::Caption(Rect::new(x0, y, w, 28), text.to_uppercase()));
                    if let Some(act) = act {
                        let r = Rect::new(x0 + w as i32 - 30, y, 28, 28);
                        f.paint.push(Paint::Plus(r));
                        f.targets.push((r, Hit::Act(act), true));
                    }
                    y += 32;
                }
                Block::Rail(voice, name) => {
                    f.paint
                        .push(Paint::Rail(Rect::new(x0, y, w, 32), voice, name));
                    y += 34;
                }
                Block::Fresh(voice) => {
                    f.paint.push(Paint::Fresh(Rect::new(x0, y, w, 44)));
                    let glyph = Rect::new(x0 + 6, y + 6, 32, 32);
                    f.paint.push(Paint::Glyph(glyph, voice));
                    f.targets.push((glyph, Hit::Act(Act::Kind), true));
                    let r = Rect::new(x0 + 44, y + 3, w.saturating_sub(50), 38);
                    // `.ch-place-input`: 15/550, its hint 15/400.
                    f.paint.push(Paint::Field(
                        r,
                        0,
                        false,
                        web!("channel.newPlaceholder"),
                        Some((Face::new(15, 550), Face::regular(15))),
                    ));
                    f.targets.push((r, Hit::Field(0), true));
                    y += 50;
                }
                Block::FreshCaption => {
                    let r = Rect::new(x0, y, w, 38);
                    // Typed as the caption it becomes: 11/600, 0.08 em apart.
                    let caption = Face::new(11, 600).tracking(80);
                    f.paint.push(Paint::Field(
                        r,
                        0,
                        false,
                        web!("section.name"),
                        Some((caption, caption)),
                    ));
                    f.targets.push((r, Hit::Field(0), true));
                    y += 46;
                }
                Block::Search => {
                    close(&mut f.paint, &mut card, &mut y);
                    let r = Rect::new(x0, y, w, 40);
                    f.paint.push(Paint::Search(r, false));
                    f.targets.push((r, Hit::Query, true));
                    y += 56;
                }
                Block::Alert(text) if card.is_some() => {
                    // Inside a card it keeps the rows' inset and sits under
                    // the row it refuses, as the web's line under a field.
                    let pad = if rows_in_card == 0 { 14 } else { -4 * edge };
                    let h = text_height(&text, 13, iw, 19);
                    f.paint
                        .push(Paint::Text(Rect::new(ix, y + pad, iw, h), text, 13, RED));
                    y += pad + h as i32 + 14;
                }
                Block::Alert(text) => {
                    let h = text_height(&text, 13, w, 19);
                    f.paint
                        .push(Paint::Text(Rect::new(x0, y, w, h), text, 13, RED));
                    y += h as i32 + 14;
                }
                Block::Note(text) if card.is_none() => {
                    let h = text_height(&text, 13, w, 19);
                    f.paint
                        .push(Paint::Text(Rect::new(x0, y, w, h), text, 13, DIM));
                    y += h as i32 + 14;
                }
                Block::Note(text) => {
                    rule(&mut f.paint, &mut rows_in_card, y);
                    let h = text_height(&text, 13, iw, 19);
                    f.paint
                        .push(Paint::Text(Rect::new(ix, y + 14, iw, h), text, 13, DIM));
                    y += h as i32 + 28;
                }
                Block::Row(title, detail, control) => {
                    if card.is_none() {
                        open(&mut f.paint, &mut card, &mut rows_in_card, &mut y);
                    }
                    if f.shell.is_some() {
                        // The rule over a row is a pixel of it.
                        let under = px(i32::from(rows_in_card > 0));
                        rule(&mut f.paint, &mut rows_in_card, y);
                        let top = px(y) + rest + under;
                        let end =
                            top + self.place_form_row(f, (ix, top, iw), (title, detail), control);
                        y = snap(end);
                        rest = end - px(y);
                        continue;
                    }
                    rule(&mut f.paint, &mut rows_in_card, y);
                    let switch = matches!(control, Control::Switch(..) | Control::Radio(..));
                    let face = row_face(&s.scope, &control);
                    let wide = iw >= 400;
                    let lw = if switch {
                        iw.saturating_sub(64)
                    } else if wide {
                        (iw.saturating_sub(28)) * 4 / 9
                    } else {
                        iw
                    };
                    let label_h = if title.is_empty() {
                        0
                    } else {
                        20 + text_height(&detail, 13, lw, 19)
                    };
                    let (cx, cw) = if wide && !switch {
                        (ix + lw as i32 + 28, iw.saturating_sub(lw + 28))
                    } else {
                        (ix, iw)
                    };
                    let below = !wide && !switch && label_h > 0;
                    let cy = y + 16 + if below { label_h as i32 + 10 } else { 0 };
                    let control_h = match &control {
                        Control::Input(i, hint) => {
                            let r = Rect::new(cx, cy, cw, 42);
                            f.paint.push(Paint::Field(r, *i, false, hint, None));
                            f.targets.push((r, Hit::Field(*i), true));
                            42
                        }
                        Control::Locked(i) => {
                            let r = Rect::new(cx, cy, cw, 42);
                            f.paint.push(Paint::Field(r, *i, false, "", None));
                            42
                        }
                        Control::Area(i, hint) | Control::Counted(i, hint, _) => {
                            let r = Rect::new(cx, cy, cw, 96);
                            f.paint.push(Paint::Field(r, *i, true, hint, None));
                            f.targets.push((r, Hit::Field(*i), true));
                            96
                        }
                        Control::Switch(on, act) => {
                            let (sw, sh) = controls::SWITCH;
                            let lh = label_h.max(sh);
                            let r = Rect::new(
                                ix + iw as i32 - sw as i32,
                                y + 16 + (lh - sh) as i32 / 2,
                                sw,
                                sh,
                            );
                            f.paint.push(Paint::Switch(r, *on, act.is_some()));
                            if let Some(act) = act {
                                f.targets.push((r, Hit::Act(act.clone()), true));
                            }
                            lh
                        }
                        Control::Buttons(buttons) => {
                            let (rects, h) = row_of(buttons, cx + cw as i32, cx, cy, place);
                            for (r, b) in rects.into_iter().zip(buttons) {
                                f.paint.push(Paint::Button(r, b.clone()));
                                f.targets.push((r, Hit::Act(b.act.clone()), true));
                            }
                            h
                        }
                        Control::Choice(slot, label) => {
                            let h = select_height(self.geometry.w);
                            let r = Rect::new(cx, cy, if f.full { cw } else { cw.min(320) }, h);
                            f.paint.push(Paint::Choice(r, label.clone()));
                            f.targets.push((r, Hit::Act(Act::Pick(*slot)), true));
                            h
                        }
                        Control::Radio(on, act) => {
                            let lh = label_h.max(22);
                            let r = Rect::new(
                                ix + iw as i32 - 33,
                                y + 16 + (lh as i32 - 22) / 2,
                                22,
                                22,
                            );
                            f.paint.push(Paint::Radio(r, *on));
                            f.targets.push((r, Hit::Act(act.clone()), true));
                            lh
                        }
                        // The server's own, which no dialog has.
                        Control::Picture(_) => 0,
                    };
                    let content = if below {
                        label_h + 10 + control_h
                    } else {
                        label_h.max(control_h)
                    };
                    if label_h > 0 {
                        // `.frm-lab` at 1.6; a name alone is centred on its
                        // switch or segments.
                        let size = face.size();
                        let lead = if switch && !below && detail.is_empty() {
                            centred(size, content)
                        } else {
                            centred(size, size * 8 / 5)
                        };
                        f.paint.push(Paint::Copy(
                            Rect::new(ix, y + 16 + lead, lw, label_h),
                            title,
                            detail,
                            face,
                        ));
                    }
                    y += content as i32 + 32;
                }
                Block::Item {
                    mark,
                    title,
                    detail,
                    tag,
                    buttons,
                } => {
                    if card.is_none() {
                        open(&mut f.paint, &mut card, &mut rows_in_card, &mut y);
                    }
                    rule(&mut f.paint, &mut rows_in_card, y);
                    // A sorted row is carried by the handle at its start.
                    let mx = match &sort {
                        Some(grip @ (Sort::Room(_) | Sort::Section(_))) => {
                            let r = Rect::new(ix - 6, y + 18, 26, 28);
                            let on = self.sheet.focus.as_ref() == Some(&Hit::Grip(grip.clone()));
                            f.paint.push(Paint::Grip(r, on));
                            f.targets.push((r, Hit::Grip(grip.clone()), true));
                            ix + 26
                        }
                        _ => ix,
                    };
                    let tx = if matches!(mark, Mark::None) {
                        mx
                    } else {
                        f.paint
                            .push(Paint::Mark(Rect::new(mx, y + 14, 36, 36), mark));
                        mx + 48
                    };
                    let need: u32 = buttons.iter().map(|b| sized(b, place) + 8).sum();
                    let side = (ix + iw as i32 - tx) as u32;
                    let inline = buttons.is_empty() || side >= need + 140;
                    let text_w = if inline {
                        side.saturating_sub(need + 8)
                    } else {
                        side
                    };
                    // Long details wrap and the row grows with them.
                    let copy = 22 + text_height(&detail, 13, text_w, 19).max(18);
                    let face = ITEM;
                    f.paint.push(Paint::Copy(
                        Rect::new(tx, y + 13, text_w, copy),
                        title.clone(),
                        detail,
                        face,
                    ));
                    if let Some(tag) = tag {
                        let tw = face.width(&title).min(text_w.saturating_sub(40));
                        f.paint.push(Paint::Tag(
                            Rect::new(tx + tw as i32 + 8, y + 13, tag_face().width(&tag) + 14, 20),
                            tag,
                        ));
                    }
                    let mut h = (copy as i32 + 26).max(64);
                    let (rects, bh) = if inline {
                        let by = y + 32 - tall(&buttons, place) as i32 / 2;
                        row_of(&buttons, ix + iw as i32, tx, by, place)
                    } else {
                        row_of(&buttons, ix + iw as i32, tx, y + h - 6, place)
                    };
                    if !inline {
                        h += bh as i32 + 8;
                    }
                    for (r, b) in rects.into_iter().zip(buttons) {
                        f.paint.push(Paint::Button(r, b.clone()));
                        f.targets.push((r, Hit::Act(b.act), true));
                    }
                    y += h;
                }
            }
            // A row that ends between two pixels hands that on.
            let end = px(y) + rest;
            y = snap(end);
            rest = end - px(y);
            if let Some(sort) = sort {
                f.sorts
                    .push((Rect::new(x0, top, w, (y - top).max(0) as u32), sort));
            }
        }
        close(&mut f.paint, &mut card, &mut y);
        self.place_drag(f);
        f.max = match &f.shell {
            Some((shell, _)) => shell.most(px(y + s.scroll) + rest, f.save.is_some()),
            None => {
                let end = if f.full { 36 } else { 56 };
                let end = end + f.save.map_or(0, |r| r.height as i32 + 16);
                (y - start + end - f.body.height as i32).max(0)
            }
        };
    }
    fn place_card(&self, f: &mut Frame) {
        let Some(q) = &self.sheet.confirm else { return };
        let d = f.dialog;
        let w = d.width.saturating_sub(32).min(440);
        let x = d.x + (d.width - w) as i32 / 2;
        let inner = w - 48;
        let mut h = 24
            + faced_height(&q.title, card_title(), inner, 24)
            + 8
            + text_height(&q.detail, 14, inner, 20)
            + 20;
        let typed = q.typed.is_some();
        if typed {
            h += 50;
        }
        let choices = self.card_choices().len();
        // The transfer card keeps its height while typing narrows the list.
        let slots = match (&q.act, &self.sheet.heirs) {
            (Act::HandOver(_), Some((_, people))) => people.len().min(panes::HEIRS_SHOWN),
            _ => choices,
        };
        h += slots as u32 * 44 + 40 + 24;
        let y = d.y + (d.height.saturating_sub(h) / 2) as i32;
        let card = Rect::new(x, y, w, h);
        f.card = Some(card);
        let cy = y + h as i32 - 64;
        // What is typed sits above the options it narrows.
        let list = cy - slots as i32 * 44;
        if typed {
            f.targets
                .push((Rect::new(x + 24, list - 50, inner, 40), Hit::Typed, false));
        }
        for i in 0..choices {
            f.targets.push((
                Rect::new(x + 24, list + i as i32 * 44, inner, 38),
                Hit::Choice(i),
                false,
            ));
        }
        // The answers share the row, so the harmless one is never the small
        // one.
        let alone = q.button.is_empty();
        let bw = if alone { inner } else { (inner - 10) / 2 };
        f.targets
            .push((Rect::new(x + 24, cy, bw, 40), Hit::No, false));
        if !alone {
            let r = Rect::new(x + 24 + (inner - bw) as i32, cy, bw, 40);
            f.targets.push((r, Hit::Yes, false));
        }
    }

    /// The open sheet over the window. The settings come in as the web's.
    pub(crate) fn paint_server_sheet(&self, s: &mut Surface) {
        self.draw_sheet_dialog(s);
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
        // `--set-sheet` under `--set-group`, and a small dialog in the lighter
        // of the two.
        let dialog = self.sheet.scope.dialog();
        let (ground, card) = if dialog { (ROOM, PANEL) } else { (SHEET, CARD) };
        let edge = if dialog {
            LINE
        } else {
            self.appearance.tones.line_subtle
        };
        // Nothing under an open list or menu is pointed at.
        let covered = self.sheet.picks.over || f.menu.is_some() || self.sheet.colour.is_some();
        let hover_at = |r: Rect| !covered && self.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let d = f.dialog;
        let radius = if f.full { 0 } else { 18 };
        let sheet = &self.sheet;
        let focus = sheet.focus.as_ref();
        let target = |h: &Hit| f.rect(h).map(|(r, _)| r);
        if let Some((shell, list)) = &f.shell {
            let (title, detail) = self.bar_text();
            self.paint_settings_sheet(s, shell, (&title, detail), sheet.scroll);
            if let Some(mark) = shell.owner() {
                self.server_mark(s, mark, 11, Face::new(13, 700));
            }
            let (name, caption) = self.sheet_heading();
            self.paint_settings_owner(s, shell, &name, caption);
            self.paint_settings_captions(s, shell, list);
            let state = |r: Rect, h: &Hit| State {
                hot: hover_at(r),
                focus: self.keyed(focus == Some(h)),
                ..State::default()
            };
            s.with_clip(shell.nav, |s| {
                for (r, p) in &f.tabs {
                    let tab = PaneTab {
                        label: p.label(),
                        icon: p.icon(),
                        on: *p == sheet.pane,
                        danger: Danger::No,
                    };
                    let state = State {
                        hot: hover_at(*r) && hover_at(shell.nav),
                        ..state(*r, &Hit::Nav(*p))
                    };
                    self.paint_settings_tab(s, shell, *r, tab, state);
                }
            });
            if let Some(r) = shell.foot {
                let tab = PaneTab {
                    label: self.sheet_delete().map_or("", |d| d.0),
                    icon: "trash",
                    on: false,
                    danger: Danger::Always,
                };
                self.paint_settings_tab(s, shell, r, tab, state(r, &Hit::Delete));
            }
        } else {
            s.rounded(d, radius, ground);
            self.paint_sheet_bar(s, &f);
        }
        if let Some(r) = target(&Hit::Close) {
            let state = State {
                hot: hover_at(r),
                focus: self.keyed(focus == Some(&Hit::Close)),
                ..State::default()
            };
            self.kit(self.place(), ground).cross(s, r, state);
        }
        if f.shell.is_none() && sheet.scroll > 0 {
            s.fill(Rect::new(f.main.x, f.main.y, f.main.width, 1), LINE);
        }
        // The pane.
        let kit = self.kit(self.place(), if dialog { ground } else { card });
        let bare = self.kit(self.place(), ground);
        let held = |r: Rect| sheet.pressed.as_ref().and_then(target) == Some(r);
        let at = |r: Rect| {
            let hot = hover_at(r) && f.body.contains(r.x + 1, r.y + 1);
            State {
                hot,
                down: hot && held(r),
                ..State::default()
            }
        };
        let pose = if sheet.scope.dialog() {
            Pose::REST
        } else {
            let pane = (std::mem::discriminant(&sheet.scope), sheet.pane as u8);
            s.play("sheet pane", pane, &VIEW_IN)
        };
        s.group_in(f.main, pose, |s| {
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
                    Paint::Text(r, text, size, color) => {
                        let pitch = *size + 6;
                        let top = r.y + centred_in(*size, 100 * pitch, pitch);
                        for (i, line) in wrap(text, *size, r.width.max(1)).enumerate() {
                            draw(s, r.x, top + i as i32 * pitch as i32, line, *size, *color);
                        }
                    }
                    Paint::Faced(r, text, face, pitch, color) => {
                        let top = r.y + centred_in(face.size(), 100 * *pitch, *pitch);
                        for (i, line) in face.wrap(text, r.width.max(1)).enumerate() {
                            face.draw(s, r.x, top + i as i32 * *pitch as i32, line, *color);
                        }
                    }
                    Paint::Field(r, i, area, hint, faces) => {
                        let on = focus == Some(&Hit::Field(*i));
                        let draft = sheet.field(*i);
                        let body = draft.map_or("", |d| d.body.as_str());
                        let caret = draft.map_or(0, |d| d.caret);
                        let faces = faces.unwrap_or((Face::regular(14), Face::regular(14)));
                        let well = match sheet.scope {
                            Scope::NewServer => Well::Step,
                            Scope::Discover => Well::Joined,
                            _ => Well::Set,
                        };
                        let state = State {
                            focus: on,
                            ..at(*r)
                        };
                        kit.field(s, *r, well, state, false);
                        typing(s, *r, (body, caret), on, *area, hint, faces);
                    }
                    Paint::Search(r, lens) => {
                        let on = focus == Some(&Hit::Query);
                        let state = State {
                            focus: on,
                            ..at(*r)
                        };
                        let well = if *lens { Well::Set } else { Well::Joined };
                        kit.field(s, *r, well, state, false);
                        // `.ss-search`: the words start 38 px in, after it.
                        let lead = if *lens { 24 } else { 0 };
                        if *lens {
                            let y = r.y + (r.height as i32 - 16) / 2;
                            icon(s, "search", r.x + 13, y, 16, DIM);
                        }
                        typing(
                            s,
                            Rect::new(r.x + lead, r.y, r.width - lead as u32, r.height),
                            (&sheet.query.body, sheet.query.caret),
                            on,
                            false,
                            self.search_hint(),
                            (Face::regular(14), Face::regular(14)),
                        );
                    }
                    Paint::Switch(r, on, enabled) => {
                        let off = !*enabled;
                        kit.switch(s, *r, *on, State { off, ..at(*r) });
                    }
                    Paint::Button(
                        r,
                        panes::Button {
                            label,
                            tone: Tone::Soft(on),
                            ..
                        },
                    ) => {
                        // `.inv-send`, a 32 px pill.
                        let hot = *on && hover_at(*r) && f.body.contains(r.x + 1, r.y + 1);
                        let pill = *r;
                        let (bg, fg) = if hot {
                            (mix(c[1], c[7], 28), LILAC)
                        } else if *on {
                            (SOFT, LILAC)
                        } else {
                            (mix(c[1], c[11], 45), mix(c[1], c[8], 45))
                        };
                        s.rounded(pill, 16, bg);
                        s.with_clip(pill, |s| {
                            let tw = weighted_width(label, 13, 600) as i32;
                            let x = pill.x + (pill.width as i32 - tw) / 2;
                            draw_weighted(
                                s,
                                x,
                                pill.y + centred(13, pill.height),
                                label,
                                13,
                                600,
                                fg,
                            )
                        });
                    }
                    Paint::Button(
                        r,
                        panes::Button {
                            label,
                            tone: Tone::Sent,
                            ..
                        },
                    ) => s.with_clip(*r, |s| {
                        let tw = weighted_width(label, 13, 600) as i32;
                        let x = r.x + (r.width as i32 - tw - 20) / 2;
                        icon(s, "tick", x, r.y + (r.height as i32 - 14) / 2, 14, DIM);
                        draw_weighted(s, x + 20, r.y + centred(13, r.height), label, 13, 600, DIM)
                    }),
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
                    Paint::Mark(r, mark) => self.mark(s, *r, mark),
                    Paint::Rule(r) => s.fill(*r, edge),
                    Paint::Tag(r, text) => {
                        s.rounded(*r, 10, SOFT);
                        tag_face().draw(s, r.x + 7, r.y + 2, text, LILAC);
                    }
                    Paint::Choice(r, label) if matches!(sheet.scope, Scope::Channel(_)) => {
                        kit.field(s, *r, Well::Set, at(*r), false);
                        let face = form::field_face(self.geometry.w);
                        form::paint_native(s, *r, label, face);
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
                    // The rail's `.group-caption`: 11/600, 0.08 em apart.
                    Paint::Caption(r, text) => {
                        s.with_clip(
                            Rect::new(r.x, r.y, r.width.saturating_sub(36), r.height),
                            |s| {
                                Face::new(11, 600).tracking(80).draw(
                                    s,
                                    r.x + 8,
                                    r.y + centred(11, r.height),
                                    text,
                                    DIM,
                                )
                            },
                        );
                    }
                    Paint::Plus(r) => {
                        if hover_at(*r) {
                            s.rounded(*r, 8, OVER);
                        }
                        icon(s, "plus", r.x + 5, r.y + 5, 18, DIM);
                    }
                    Paint::Rail(r, voice, name) => {
                        // `.ch-place-row`, 13/400, its mark too.
                        if *voice {
                            icon(s, "speaker", r.x + 10, r.y + 7, 16, DIM);
                        } else {
                            draw(s, r.x + 13, r.y + 8, "#", 13, DIM);
                        }
                        s.with_clip(
                            Rect::new(r.x + 36, r.y, r.width.saturating_sub(40), r.height),
                            |s| draw(s, r.x + 36, r.y + 8, name, 13, BODY),
                        );
                    }
                    Paint::Fresh(r) => {
                        s.rounded(*r, 10, SOFT);
                    }
                    Paint::Grip(r, on) => {
                        let hot = *on || hover_at(*r) && f.body.contains(r.x + 1, r.y + 1);
                        if hot {
                            s.rounded(*r, 6, OVER);
                        }
                        icon(
                            s,
                            "grip",
                            r.x + 5,
                            r.y + 6,
                            16,
                            if hot { BODY } else { DIM },
                        );
                    }
                    Paint::Lifted(r) => {
                        s.fill(*r, Color::rgba(0, 0, 0, 72));
                        s.border(*r, 10, 1, BRAND);
                    }
                    Paint::Landing(r, into) => {
                        if *into {
                            s.rounded(*r, 10, Color::rgba(c[7].r, c[7].g, c[7].b, 36));
                            s.border(*r, 10, 2, BRAND);
                        } else {
                            s.rounded(*r, 1, BRAND);
                        }
                    }
                    Paint::Carried(r, name, face) => {
                        s.rounded(*r, 10, OVER);
                        s.border(*r, 10, 1, BRAND);
                        icon(s, "grip", r.x + 12, r.y + 10, 16, BODY);
                        s.with_clip(*r, |s| face.draw(s, r.x + 36, r.y + 9, name, INK));
                    }
                    Paint::Radio(r, on) => {
                        let ring = if *on {
                            BRAND
                        } else if hover_at(*r) {
                            DIM
                        } else {
                            LINE
                        };
                        s.rounded(*r, 11, FIELD);
                        s.border(*r, 11, 2, ring);
                        if *on {
                            s.rounded(Rect::new(r.x + 6, r.y + 6, 10, 10), 5, BRAND);
                        }
                    }
                    Paint::Sticker(r, name) => crate::login::sticker(s, name, *r),
                    Paint::Own(r, own) => {
                        if r.intersection(f.main).is_some() {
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
                    Paint::Glyph(r, voice) => {
                        let hot = hover_at(*r) || focus == Some(&Hit::Act(Act::Kind));
                        s.rounded(*r, 8, if hot { OVER } else { FIELD });
                        if *voice {
                            icon(s, "speaker", r.x + 7, r.y + 7, 18, LILAC);
                        } else {
                            draw(s, r.x + 11, r.y + centred(16, r.height), "#", 16, LILAC);
                        }
                    }
                }
            }
        });
        if let Some(r) = f.aside {
            self.draw_making_preview(s, r);
        }
        // What stands outside the scrolling column.
        let bar_at = |r: Rect| {
            let hot = hover_at(r);
            State {
                hot,
                down: hot && held(r),
                ..State::default()
            }
        };
        if sheet.scope == Scope::NewServer {
            let foot = self.making_footer();
            let kit = self.kit(Place::Steps, ROOM);
            for (hit, b) in foot.buttons() {
                let Some(r) = target(&hit) else { continue };
                let off = hit != Hit::Reset && !foot.ready;
                kit.button(s, r, &b, State { off, ..bar_at(r) });
            }
        }
        if let Some((shell, _)) = &f.shell
            && f.save.is_some()
        {
            let bar = self.unsaved_sheet();
            let state = |hit: Hit| State {
                focus: self.keyed(focus == Some(&hit)),
                ..target(&hit).map_or(State::default(), &bar_at)
            };
            let states = [Hit::Reset, Hit::Save].map(state);
            let tries = sheet.nudges;
            self.paint_save_bar(s, ("sheet", tries), &shell.save_bar(bar), bar, states);
        } else if let Some(r) = f.save
            && sheet.scope != Scope::NewServer
        {
            self.paint_create_foot(s, r, f.full, |hit| target(hit).map(|r| (r, bar_at(r))));
        }
        if !f.full && f.shell.is_none() {
            s.border(d, radius, 1, LINE);
        }
        for what in [Scroller::List, Scroller::Pane] {
            let bar = f.scroll_bar(what, sheet.scroll);
            self.paint_settings_bar(s, bar, what, &sheet.grip);
        }
        // Keyboard focus outside text fields; the card shows its own.
        if let Some(h) = focus
            && !matches!(h, Hit::Field(_) | Hit::Query | Hit::Typed)
            && !matches!(h, Hit::Yes | Hit::No | Hit::Choice(_) | Hit::Item(_))
            && !matches!(h, Hit::Nav(_) | Hit::Delete | Hit::Close)
            && !(f.shell.is_some() && matches!(h, Hit::Save | Hit::Reset))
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
                Some(Paint::Button(..)) if self.place() == Place::Room => r.height / 2,
                Some(Paint::Choice(..)) => 10,
                _ => 8,
            };
            kit.ring(s, r, radius);
        }
        self.draw_sound_picker(s, &f);
        self.draw_card(s, &f);
        self.draw_picks(s, &f);
        self.draw_role_colour(s, &f);
        self.draw_sheet_menu(s, &f);
    }
    /// The foot of a dialog that makes something: what will come of it, the
    /// way back and the deed.
    fn paint_create_foot(
        &self,
        s: &mut Surface,
        r: Rect,
        full: bool,
        button: impl Fn(&Hit) -> Option<(Rect, State)>,
    ) {
        let sheet = &self.sheet;
        let kit = self.kit(self.bar_place(), self.appearance.tones.surface_pop);
        kit.bar(s, r, false);
        let (hint, _) = self.create_footer();
        let text_w = if full {
            r.width - 24
        } else {
            r.width.saturating_sub(320)
        };
        // Centred beside the buttons, or in the band over them.
        let band = if full { 56 } else { r.height };
        s.with_clip(Rect::new(r.x + 18, r.y, text_w, r.height), |s| {
            draw(s, r.x + 18, r.y + centred(13, band), &hint, 13, BODY)
        });
        let saving = sheet.waiting(Wait::Save);
        let [reset, mut save] = self.bar_buttons();
        if saving {
            save.label = web!("channel.creating")
        }
        // `canSubmit`: what is made has a name.
        let unnamed = sheet.form.value(0).trim().is_empty();
        for (hit, b, off) in [
            (Hit::Reset, reset, saving),
            (Hit::Save, save, saving || unnamed),
        ] {
            if let Some((r, at)) = button(&hit) {
                kit.button(s, r, &b, State { off, ..at });
            }
        }
    }
    /// The head of a dialog: its title and sentence, or the step the
    /// create-server dialog is at.
    fn paint_sheet_bar(&self, s: &mut Surface, f: &Frame) {
        let (b, sheet) = (f.bar, &self.sheet);
        // `.am-head`: 20/700 over 14/400.
        let (title_size, tx, ty, title_y, detail_y) = if f.full {
            (18, b.x + 16, b.y + 14, b.y + 13, b.y + 39)
        } else {
            (20, b.x + f.pad, b.y + 26, b.y + 27, b.y + 54)
        };
        let room = (b.width as i32 - (tx - b.x) - 70).max(0) as u32;
        if !f.head.is_empty() {
            s.with_clip(b, |s| {
                for (x, y, line, size, ink) in &f.head {
                    draw(s, *x, *y, line, *size, *ink);
                }
            });
        } else {
            s.with_clip(Rect::new(tx, b.y, room, b.height), |s| {
                if sheet.scope == Scope::NewServer {
                    // The step line: the mark's bars, the step and its name.
                    let (lit, label, name) = self.making_steps();
                    for (i, height) in [9u32, 16, 12].into_iter().enumerate() {
                        let bar = Rect::new(tx + 8 * i as i32, ty + 18 - height as i32, 5, height);
                        s.rounded(bar, 2, if i < lit { BRAND } else { LINE });
                    }
                    // `.steps strong` is 13/500, the rest 13/400.
                    let strong = Face::new(13, 500);
                    strong.draw(s, tx + 31, ty + 2, &label, BODY);
                    let after = tx + 31 + strong.width(&label) as i32;
                    draw(s, after, ty + 2, &format!(" · {name}"), 13, DIM);
                    return;
                }
                let (title, detail) = self.bar_text();
                let face = Face::new(title_size, 700);
                let title = crate::shell::ellipsize_face(&title, face, room);
                let detail = crate::shell::ellipsize(detail, 14, room);
                face.draw(s, tx, title_y, &title, INK);
                draw(s, tx, detail_y, &detail, 14, DIM);
            });
        }
    }
    fn draw_card(&self, s: &mut Surface, f: &Frame) {
        let (Some(card), Some(q)) = (f.card, &self.sheet.confirm) else {
            return;
        };
        let c = &self.appearance.colors;
        let window = Rect::new(0, 0, s.width(), s.height());
        s.backdrop(window, 0, crate::dialog::NEAR);
        s.fill(window, self.appearance.tones.scrim_strong);
        s.rounded(card, 16, OVER);
        s.border(card, 16, 1, LINE);
        let inner = card.width - 48;
        let mut y = card.y + 24;
        for line in card_title().wrap(&q.title, inner) {
            let lead = centred_in(card_title().size(), 2400, 24);
            card_title().draw(s, card.x + 24, y + lead, line, INK);
            y += 24;
        }
        y += 8;
        for line in wrap(&q.detail, 14, inner) {
            draw(s, card.x + 24, y + centred_in(14, 2000, 20), line, 14, BODY);
            y += 20;
        }
        let hover_at = |r: Rect| self.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let choices = self.card_choices();
        let kit = self.kit(Place::Dialog, OVER);
        for (r, hit, _) in &f.targets {
            match hit {
                Hit::Typed => {
                    let on = self.sheet.focus == Some(Hit::Typed);
                    let state = State {
                        focus: on,
                        ..State::default()
                    };
                    kit.field(s, *r, Well::Set, state, false);
                    typing(
                        s,
                        *r,
                        (&q.field.body, q.field.caret),
                        on,
                        false,
                        match q.act {
                            Act::DeleteServer => web!("srv.delete.field"),
                            Act::HandOver(_) => web!("srv.transfer.placeholder"),
                            _ => tr!(
                                "Powód (opcjonalnie)",
                                "Reason (optional)",
                                "Grund (optional)"
                            ),
                        },
                        (Face::regular(14), Face::regular(14)),
                    );
                }
                Hit::Choice(i) => {
                    let label = choices.get(*i).map_or("", |c| c.0.as_str());
                    s.rounded(*r, 8, mix(c[10], c[4], if hover_at(*r) { 12 } else { 6 }));
                    draw(s, r.x + 14, r.y + centred(14, r.height), label, 14, INK);
                }
                Hit::Yes | Hit::No => {
                    let yes = *hit == Hit::Yes;
                    let label = if yes {
                        q.button.as_str()
                    } else {
                        web!("common.cancel")
                    };
                    let danger = yes
                        && matches!(
                            q.act,
                            Act::Ban(..)
                                | Act::Kick(..)
                                | Act::DeleteRole(_)
                                | Act::DeleteEmoji(_)
                                | Act::RemoveSound(..)
                                | Act::DeleteChannel(_)
                                | Act::DeleteSection(_)
                                | Act::DeleteServer
                                | Act::RotateHook(_)
                                | Act::DeleteHook(_)
                                | Act::BotUninstall
                        );
                    let look = match (yes, danger) {
                        (false, _) => Look::Plain,
                        (true, false) => Look::Primary,
                        (true, true) => Look::Destroy,
                    };
                    let hot = hover_at(*r);
                    let state = State {
                        hot,
                        down: hot && self.sheet.pressed.as_ref() == Some(hit),
                        focus: self.keyed(self.sheet.focus.as_ref() == Some(hit)),
                        // Until the card has what it asks for.
                        off: yes && !q.ready(),
                    };
                    kit.button(s, *r, &controls::Button::new(look, label), state);
                }
                _ => {}
            }
        }
        if let Some(h @ Hit::Choice(_)) = &self.sheet.focus
            && self.keyed(true)
            && let Some((r, _)) = f.rect(h)
        {
            kit.ring(s, r, 8);
        }
    }
    fn mark(&self, s: &mut Surface, r: Rect, mark: &Mark) {
        match mark {
            Mark::None => {}
            Mark::Person(id, presence) => {
                // `.av-sm`: the picture or mascot on the person's colour,
                // drained while away, and the status dot.
                let face = Rect::new(r.x + 2, r.y + 2, 32, 32);
                let under = if self.sheet.scope.dialog() {
                    PANEL
                } else {
                    CARD
                };
                self.person_face(s, face, id, Some(presence), under);
            }
            Mark::Icon(name) => {
                s.rounded(r, 10, OVER);
                icon(s, name, r.x + 9, r.y + 9, 18, BODY);
            }
            Mark::Server(_, Some(path)) if self.draw_server_icon(s, path, r) => {}
            Mark::Server(name, _) => {
                s.rounded(r, 12, BRAND);
                let initials: String = name
                    .split_whitespace()
                    .filter_map(|w| w.chars().next())
                    .take(2)
                    .collect::<String>()
                    .to_uppercase();
                // A listed server's `.dlg-mark`: 12/700, 0.02 em apart.
                let face = Face::new(12, 700).tracking(20);
                let tw = face.width(&initials) as i32;
                face.draw(
                    s,
                    r.x + (r.width as i32 - tw) / 2,
                    r.y + centred(12, r.height),
                    &initials,
                    ON_BRAND,
                );
            }
        }
    }

    pub(crate) fn server_sheet_cursor(&self) -> Cursor {
        if self.dialog_here() {
            return self.dialog_cursor();
        }
        if self.sheet.picks.over || self.sheet.colour.is_some() {
            return Cursor::Pointer;
        }
        match self.pointer.and_then(|(x, y)| self.sheet_frame().hit(x, y)) {
            Some(Hit::Field(_) | Hit::Query | Hit::Typed) => Cursor::Text,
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
        if self.sheet.open && !self.sheet_dialog_event(e) && !self.sound_picker_event(e) {
            self.sheet_input(e, now_ms);
        }
        self.flush_sheet();
        true
    }
    fn sheet_input(&mut self, e: &Event, now_ms: u64) {
        let f = self.sheet_frame();
        if self.sheet_menu_event(e, &f, now_ms)
            || self.pick_event(e, &f, now_ms)
            || self.role_colour_event(e, &f)
        {
            return;
        }
        if f.card.is_none() && self.sheet_bar_event(e, &f) {
            return;
        }
        if self.trim_event(e, &f) || self.sort_event(e, &f) {
            return;
        }
        match e {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave | Event::Blur => {
                self.pointer = None;
                self.sheet.pressed = None;
            }
            Event::Down => {
                let hit = self.pointer.and_then(|(x, y)| f.hit(x, y));
                if matches!(hit, Some(Hit::Field(_) | Hit::Query | Hit::Typed)) {
                    self.sheet.focus = hit.clone();
                }
                self.sheet.pressed = hit;
            }
            Event::Up => {
                let hit = self.pointer.and_then(|(x, y)| f.hit(x, y));
                if let Some(h) = hit
                    && self.sheet.pressed.take().as_ref() == Some(&h)
                {
                    self.sheet.focus = Some(h.clone());
                    self.sheet_activate(h);
                }
            }
            Event::Scroll(d) => {
                let over = |r: Rect| self.pointer.is_some_and(|(x, y)| r.contains(x, y));
                if let Some((_, list)) = f.shell.as_ref().filter(|(shell, _)| over(shell.nav)) {
                    let at = i64::from(list.at) + d;
                    self.sheet.strip = Some(at.clamp(0, i64::from(list.most)) as i32);
                } else if self.sheet.confirm.is_none() {
                    self.sheet.scroll =
                        (self.sheet.scroll as i64 + d).clamp(0, f.max as i64) as i32;
                }
            }
            Event::Tab { reverse } => {
                let order: Vec<_> = f
                    .targets
                    .iter()
                    .filter(|(_, h, _)| f.reaches(h))
                    .map(|(r, h, s)| (*r, h.clone(), *s))
                    .collect();
                if order.is_empty() {
                    return;
                }
                let at = self
                    .sheet
                    .focus
                    .as_ref()
                    .and_then(|h| order.iter().position(|(_, o, _)| o == h));
                let n = order.len();
                let next = match (at, reverse) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                };
                let (r, h, scrolls) = order[next].clone();
                self.reach_sheet_stop(&f, r, h, scrolls);
            }
            Event::Key(Key::Escape) => self.sheet_close_requested(),
            Event::Key(Key::Enter | Key::Submit) => match self.sheet.focus.clone() {
                Some(Hit::Field(i)) if self.sheet_area(i) => self.sheet_text("\n"),
                Some(Hit::Field(LOOSE)) if self.sheet.scope == Scope::Discover => {
                    self.sheet_act(Act::JoinInvite)
                }
                Some(Hit::Field(_)) if self.sheet.scope == Scope::NewServer => self.making_submit(),
                Some(Hit::Field(LOOSE)) if self.sheet.pane == Pane::Webhooks => {
                    self.sheet_act(Act::CreateHook)
                }
                Some(Hit::Field(i)) if i == LOOSE + 1 && self.sheet.pane == Pane::Webhooks => {
                    self.sheet_act(Act::SaveRename)
                }
                Some(Hit::Field(LOOSE)) if self.sheet.pane == Pane::Emoji => {
                    self.sheet_act(Act::SaveEmoji)
                }
                Some(Hit::Field(i)) if i >= LOOSE => {}
                Some(Hit::Field(_)) => self.save_sheet(),
                Some(Hit::Typed) => self.confirmed(),
                Some(Hit::Query) | None => {}
                Some(h) => self.sheet_activate(h),
            },
            Event::Text(t) => self.sheet_text(t),
            Event::Key(Key::SelectAll) => {
                if let Some(d) = self.sheet_draft() {
                    d.anchor = Some(0);
                    d.caret = d.body.len();
                }
            }
            Event::Key(
                k @ (Key::Left | Key::Right | Key::Delete | Key::Backspace | Key::Home | Key::End),
            ) if self.sheet_draft().is_some() => {
                if let Some(d) = self.sheet_draft() {
                    d.edit(*k)
                }
                self.sheet.saved = false;
            }
            Event::Key(Key::Up) => self.sheet.scroll = (self.sheet.scroll - 48).max(0),
            Event::Key(Key::Down) => self.sheet.scroll = (self.sheet.scroll + 48).min(f.max),
            Event::Key(Key::PageUp) => {
                self.sheet.scroll = (self.sheet.scroll - f.body.height as i32 + 80).max(0)
            }
            Event::Key(Key::PageDown) => {
                self.sheet.scroll = (self.sheet.scroll + f.body.height as i32 - 80).min(f.max)
            }
            _ => {}
        }
    }
    /// Drags the scrollbars of the list and the pane.
    fn sheet_bar_event(&mut self, e: &Event, f: &Frame) -> bool {
        let at = self.sheet.scroll;
        let bar = |what| f.scroll_bar(what, at);
        match self.sheet.grip.hear(e, self.pointer, bar) {
            Dragged::No => return false,
            Dragged::Used => {}
            Dragged::To(Scroller::List, at) => self.sheet.strip = Some(at),
            Dragged::To(Scroller::Pane, at) => self.sheet.scroll = at,
        }
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y))
        }
        true
    }
    /// Scrolls the list of panes as little as shows `pane`.
    fn show_sheet_tab(&mut self, pane: Pane) {
        let f = self.sheet_frame();
        if let Some((shell, list)) = &f.shell
            && let Some((r, _)) = f.tabs.iter().find(|(_, p)| *p == pane)
        {
            self.sheet.strip = Some(shell.reveal(list, *r))
        }
    }
    /// Focuses a control, from Tab or assistive technology, and scrolls the
    /// pane to show it.
    pub(super) fn reach_sheet_stop(&mut self, f: &Frame, r: Rect, h: Hit, scrolls: bool) {
        if let Hit::Nav(p) = h {
            self.show_sheet_tab(p)
        }
        self.sheet.focus = Some(h);
        if scrolls {
            let (top, bottom) = (
                f.body.y + 8,
                f.body.y + f.body.height as i32 - f.save.map_or(16, |s| s.height as i32 + 32),
            );
            if r.y < top {
                self.sheet.scroll = (self.sheet.scroll - (top - r.y)).max(0);
            } else if r.y + r.height as i32 > bottom {
                self.sheet.scroll =
                    (self.sheet.scroll + (r.y + r.height as i32 - bottom)).min(f.max);
            }
        }
    }
    /// Whether a field holds more than a line.
    fn sheet_area(&self, i: usize) -> bool {
        if self.sheet.scope == Scope::NewServer {
            return i == making::ABOUT;
        }
        // The server's description, or a channel's topic.
        matches!(self.sheet.pane, Pane::Overview | Pane::Room) && i == 1
    }
    fn sheet_draft(&mut self) -> Option<&mut Draft> {
        let sound = self.sheet.sound.is_some() && self.sheet.waiting(Wait::Save);
        if self.sheet.scope.creates() && self.sheet.busy() || self.sheet.adding.sending || sound {
            // The name being made stays as it was sent.
            return None;
        }
        let s = &mut self.sheet;
        match s.focus {
            Some(Hit::Field(i)) if i >= LOOSE => {
                s.loose
                    .resize_with(s.loose.len().max(i - LOOSE + 1), Draft::default);
                s.loose.get_mut(i - LOOSE)
            }
            Some(Hit::Field(i)) => s.form.fields.get_mut(i),
            Some(Hit::Query) => Some(&mut s.query),
            Some(Hit::Typed) => s.confirm.as_mut().map(|q| &mut q.field),
            _ => None,
        }
    }
    fn sheet_text(&mut self, text: &str) {
        if self.sheet.scope == Scope::NewServer && self.creating() {
            return;
        }
        let limit: usize = match (self.sheet.focus.clone(), self.sheet.pane) {
            (Some(Hit::Field(_)), _) if self.sheet.scope == Scope::Discover => 512,
            (Some(Hit::Field(making::NAME)), _) if self.sheet.scope == Scope::NewServer => 80,
            (Some(Hit::Field(making::ABOUT)), _) if self.sheet.scope == Scope::NewServer => {
                overview::ABOUT_MOST
            }
            (Some(Hit::Field(_)), _) if self.sheet.scope == Scope::NewServer => 60,
            (Some(Hit::Field(0)), Pane::Overview) => 80,
            (Some(Hit::Field(_)), Pane::Overview) => overview::ABOUT_MOST,
            (Some(Hit::Field(_)), Pane::Emoji) => 32,
            (Some(Hit::Field(_)), Pane::Webhooks) => 64,
            (Some(Hit::Field(_)), Pane::Roles) => 32,
            (Some(Hit::Field(_)), Pane::Sounds) => sounds::NAME_LIMIT,
            (Some(Hit::Field(1)), Pane::Room) => overview::ABOUT_MOST,
            (Some(Hit::Field(_)), Pane::Room) => 60,
            (Some(Hit::Typed), _) => 200,
            _ => 100,
        };
        let area = matches!(self.sheet.focus, Some(Hit::Field(i)) if self.sheet_area(i));
        let mut value = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', " ");
        if !area {
            value = value.replace('\n', " ");
        }
        value.retain(|c| !c.is_control() || c == '\n');
        if self.sheet.pane == Pane::Emoji {
            value = emoji::sanitised(&value);
        }
        let Some(d) = self.sheet_draft() else { return };
        // The web's `maxlength` counts UTF-16 units.
        let count = |t: &str| t.encode_utf16().count();
        let mut room = limit.saturating_sub(count(&d.body) - count(&d.body[d.selection()]));
        let value: String = value
            .chars()
            .take_while(|c| {
                let n = c.len_utf16();
                let fits = n <= room;
                room = room.saturating_sub(n);
                fits
            })
            .collect();
        if !value.is_empty() {
            d.insert(&value);
        }
        self.sheet.saved = false;
        self.sheet.blocked &= self.sheet.dirty();
    }
    pub(super) fn sheet_activate(&mut self, hit: Hit) {
        match hit {
            Hit::Nav(p) => {
                self.show_sheet_tab(p);
                self.select_pane(p);
                // The open one is a little wider.
                self.show_sheet_tab(p)
            }
            Hit::Close => self.sheet_close_requested(),
            Hit::Save if self.sheet.scope == Scope::NewServer => self.making_submit(),
            Hit::Reset if self.sheet.scope == Scope::NewServer => self.making_back(),
            Hit::Now => self.create_server(making::By::Now),
            Hit::Save => self.save_sheet(),
            Hit::Reset if self.sheet.scope.creates() => self.close_unless_making(),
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
            Hit::Back => self.sheet_close_requested(),
            Hit::Field(_) | Hit::Query | Hit::Typed | Hit::Grip(_) | Hit::Trim(_) => {}
            Hit::Act(act) => self.sheet_act(act),
            Hit::Item(i) => self.choose_sheet_item(i),
            Hit::Yes => self.confirmed(),
            Hit::No => {
                self.sheet.confirm = None;
                self.sheet.focus = None;
            }
            Hit::Choice(i) => {
                let Some((_, heir)) = self.card_choices().get(i).cloned() else {
                    return;
                };
                if let Some(q) = &mut self.sheet.confirm {
                    q.act = Act::HandOver(Some(heir));
                    self.sheet.focus = Some(Hit::Yes);
                }
            }
        }
    }
}
/// The lines of a text area `w` wide: words wrap, and a line break breaks.
fn written(text: &str, face: Face, w: u32) -> Vec<&str> {
    let mut lines = vec![];
    for part in text.split('\n') {
        let before = lines.len();
        lines.extend(face.wrap(part, w.max(1)));
        if lines.len() == before {
            lines.push("")
        }
    }
    lines
}
/// What stands in the box of a text field, and its caret while `on`.
pub(super) fn typing(
    s: &mut Surface,
    r: Rect,
    (body, caret): (&str, usize),
    on: bool,
    area: bool,
    hint: &str,
    (face, hint_face): (Face, Face),
) {
    let inner = Rect::new(
        r.x + 14,
        r.y + 4,
        r.width.saturating_sub(28),
        r.height.saturating_sub(8),
    );
    // `.set-area` sets its lines at 1.55 under 12 px of edge and padding; the
    // caret stands a pixel out of the text at either end.
    let first = |face: Face| {
        r.y + if area {
            let line = face.size() * 155;
            12 + centred_in(face.size(), line, line / 100)
        } else {
            in_input(face.size(), r.height)
        }
    };
    let caret_bar = |x: i32, y: i32, face: Face| Rect::new(x, y - 1, 1, face.size() + 6);
    s.with_clip(inner, |s| {
        if body.is_empty() {
            let y = first(hint_face);
            hint_face.draw(s, inner.x, y, hint, DIM);
            if on {
                s.fill(caret_bar(inner.x, y, hint_face), INK);
            }
            return;
        }
        if area {
            let row = |i: usize| first(face) + i as i32 * (face.size() * 155) as i32 / 100;
            let lines = |text| written(text, face, inner.width);
            for (i, line) in lines(body).into_iter().enumerate() {
                face.draw(s, inner.x, row(i), line, BODY);
            }
            if on {
                let before = lines(&body[..caret.min(body.len())]);
                let last = before.last().copied().unwrap_or("");
                let x = inner.x + face.width(last) as i32;
                s.fill(caret_bar(x, row(before.len().max(1) - 1), face), INK);
            }
            return;
        }
        let at = face.caret_x(body, caret);
        let left = inner.x - at.saturating_sub(inner.width.saturating_sub(4)) as i32;
        let y = first(face);
        face.draw(s, left, y, body, INK);
        if on {
            s.fill(caret_bar(left + at as i32, y, face), INK);
        }
    });
}
