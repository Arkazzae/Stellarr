//! The web's settings shell: a side panel of captioned panes, a fixed bar
//! naming the pane, one scrolling column and the save bar at its foot. Under
//! 768 px the sheet fills the window and the panes become a strip of tabs.
use super::*;
use crate::controls::{self, Choice, Look, Place, State, Well, select_height};
use crate::dialog::VIEW_IN;
use panes::{Block, Control, Mark, Tone};
use sorting::Sort;
use stellarr_ui::icons::{avatar, avatar_index, draw as icon};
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
    Swatch(Rect, Color, bool),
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
    Preview(Rect, Box<preview::Preview>),
    Grip(Rect, bool),
    /// The row being carried, held in its place.
    Lifted(Rect),
    /// Where it lands: a line between rows, or the group it goes into.
    Landing(Rect, bool),
    /// Its name under the pointer.
    Carried(Rect, String, Face),
    /// A waveform's box and plot, its bars and the kept stretch.
    Wave(Rect, Rect, Vec<f32>, f32, f32),
    /// A sound's symbol as the button that changes it.
    Symbol(Rect, String),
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
            | Paint::Swatch(at, ..)
            | Paint::Choice(at, _)
            | Paint::Segment(at, ..)
            | Paint::Symbol(at, _)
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
    pub side: u32,
    pub bar: Rect,
    pub strip: Rect,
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
        self.targets
            .iter()
            .rev()
            .find(|(r, h, scrolls)| r.contains(x, y) && (!scrolls || open) && self.reaches(h))
            .map(|(_, h, _)| h.clone())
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
fn row_of(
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
/// A row's name: `.sec-copy b` and `.int-txt b` are 14/550, a sound's
/// `.sound-name` 14/400.
pub(super) fn item_face(sort: Option<&Sort>) -> Face {
    match sort {
        Some(Sort::Sound(_)) => Face::regular(14),
        _ => Face::new(14, 550),
    }
}
/// A row's label: `.sv-pane .frm-lab` is 14/500 and a permission row
/// 14/550; the server dialog's field labels are 13/550 and its switch and
/// option rows 14/550.
fn row_face(scope: &Scope, control: &Control) -> Face {
    match (scope, control) {
        (_, Control::Tri(..)) => Face::new(14, 550),
        (Scope::NewServer, Control::Input(..) | Control::Area(..) | Control::Buttons(_)) => {
            Face::new(13, 550)
        }
        (Scope::NewServer, _) => Face::new(14, 550),
        _ => Face::new(14, 500),
    }
}
/// A pane in the nav: `.sv-item` is 450, the open one 550.
fn tab_face(size: u32, on: bool) -> Face {
    Face::new(size, if on { 550 } else { 450 })
}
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
        let inset = self.voice_inset();
        let (w, h) = (g.w, g.h.saturating_sub(inset));
        let create = self.sheet.scope.dialog();
        // The server's create dialog is wider, with its preview beside it.
        let making = self.sheet.scope == Scope::NewServer;
        let full = w < if create && !making { 560 } else { 768 };
        let (dialog, side, pad) = if create && !full {
            let (dw, dh) = if making {
                (900.min(w - 48), h.saturating_sub(48).min(620))
            } else {
                (520.min(w - 32), h.saturating_sub(48).min(680))
            };
            (
                Rect::new(
                    ((w - dw) / 2) as i32,
                    inset as i32 + ((h - dh) / 2) as i32,
                    dw,
                    dh,
                ),
                0,
                28,
            )
        } else if full {
            (Rect::new(0, inset as i32, w, h), 0, 16)
        } else if w < 1024 {
            (
                Rect::new(16, inset as i32 + 16, w - 32, h.saturating_sub(32)),
                220,
                24,
            )
        } else {
            let (dw, dh) = ((w - 48).min(1120), h.saturating_sub(48).min(800));
            (
                Rect::new(
                    ((w - dw) / 2) as i32,
                    inset as i32 + ((h - dh) / 2) as i32,
                    dw,
                    dh,
                ),
                252,
                40,
            )
        };
        let bottom = dialog.y + dialog.height as i32;
        let bar = if full {
            Rect::new(dialog.x, dialog.y, dialog.width, 68)
        } else {
            Rect::new(dialog.x + side as i32, dialog.y, dialog.width - side, 90)
        };
        let strip = if full && !create {
            Rect::new(dialog.x, bar.y + 68, dialog.width, 57)
        } else {
            Rect::default()
        };
        let main = if full && !create {
            let top = strip.y + 57;
            Rect::new(dialog.x, top, dialog.width, (bottom - top).max(0) as u32)
        } else if full {
            let top = bar.y + 68;
            Rect::new(dialog.x, top, dialog.width, (bottom - top).max(0) as u32)
        } else {
            let top = bar.y + 90;
            Rect::new(bar.x, top, bar.width, (bottom - top).max(0) as u32)
        };
        let (mut bar, mut main) = (bar, main);
        // A title or sentence too long for one line wraps, and the bar grows
        // by the lines it adds.
        let head = if create && !making {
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
        let body = main;
        let mut f = Frame {
            dialog,
            full,
            touch: self.shell.coarse,
            side,
            bar,
            strip,
            main,
            body,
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
        };
        let close = if full {
            Rect::new(bar.x + bar.width as i32 - 52, bar.y + 12, 44, 44)
        } else {
            Rect::new(bar.x + bar.width as i32 - 54, bar.y + 16, 36, 36)
        };
        f.targets.push((close, Hit::Close, false));
        if !create {
            self.place_nav(&mut f);
        }
        let s = &self.sheet;
        if making {
            self.place_making_footer(&mut f);
        } else if s.form.dirty() || s.saved || s.scope.creates() {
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
        if let Some(r) = f.save
            && !s.saved
            && !making
        {
            if full {
                let half = (r.width.saturating_sub(32)) / 2;
                f.targets
                    .push((Rect::new(r.x + 12, r.y + 56, half, 44), Hit::Reset, false));
                f.targets.push((
                    Rect::new(r.x + 20 + half as i32, r.y + 56, half, 44),
                    Hit::Save,
                    false,
                ));
            } else {
                let [rw, sw] = self.bar_buttons().map(|b| self.bar_place().width(&b));
                let right = r.x + r.width as i32 - 10;
                f.targets.push((
                    Rect::new(right - sw as i32 - 8 - rw as i32, r.y + 11, rw, 36),
                    Hit::Reset,
                    false,
                ));
                f.targets.push((
                    Rect::new(right - sw as i32, r.y + 11, sw, 36),
                    Hit::Save,
                    false,
                ));
            }
        }
        self.place_card(&mut f);
        self.place_sheet_menu(&mut f);
        f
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
    fn place_nav(&self, f: &mut Frame) {
        let offered = self.offered();
        let owner = self.sheet_delete().is_some();
        let d = f.dialog;
        if f.full {
            let right = d.x + d.width as i32 - if owner { 60 } else { 8 };
            let mut x = d.x + 8;
            let mut tabs = vec![];
            for p in &offered {
                let w = 13 + 18 + 8 + tab_face(13, *p == self.sheet.pane).width(p.label()) + 13;
                tabs.push((Rect::new(x, f.strip.y + 5, w, 44), *p));
                x += w as i32 + 4;
            }
            let span = x - 4 - (d.x + 8);
            let room = right - (d.x + 8);
            let max = (span - room).max(0);
            let mut offset = self.sheet.strip;
            if offset < 0 {
                offset = 0;
                if let Some((r, _)) = tabs.iter().find(|(_, p)| *p == self.sheet.pane) {
                    let end = r.x + r.width as i32;
                    if end > right {
                        offset = end - right + 8;
                    }
                }
            }
            let offset = offset.clamp(0, max);
            for (r, p) in tabs {
                let r = Rect::new(r.x - offset, r.y, r.width, r.height);
                f.tabs.push((r, p));
                if r.x + r.width as i32 > d.x && r.x < right {
                    f.targets.push((r, Hit::Nav(p), false));
                }
            }
            if owner {
                f.targets.push((
                    Rect::new(right + 8, f.strip.y + 5, 44, 44),
                    Hit::Delete,
                    false,
                ));
            }
            return;
        }
        let x = d.x + 12;
        let w = f.side - 24;
        let mut y = d.y + 64;
        let mut group = None;
        for p in offered {
            if group != Some(p.group()) {
                y += if group.is_none() { 10 } else { 18 } + 15 + 6;
                group = Some(p.group());
            }
            let r = Rect::new(x, y, w, 34);
            f.tabs.push((r, p));
            f.targets.push((r, Hit::Nav(p), false));
            y += 36;
        }
        if owner {
            let bottom = d.y + d.height as i32;
            f.targets
                .push((Rect::new(x, bottom - 46, w, 34), Hit::Delete, false));
        }
    }
    fn place_body(&self, f: &mut Frame) {
        let s = &self.sheet;
        let (top, end) = match (f.full, f.side) {
            (true, _) => (18, 36),
            (_, 220) => (20, 48),
            _ => (6, 56),
        };
        let end = end + f.save.map_or(0, |r| r.height as i32 + 16);
        let x0 = f.main.x + f.pad;
        let w = f.main.width.saturating_sub(2 * f.pad as u32);
        let start = f.body.y + top - s.scroll;
        let mut y = start;
        let inner = if f.full { 16 } else { 20 };
        let ix = x0 + inner;
        let iw = w.saturating_sub(2 * inner as u32);
        let place = self.place();
        let mut card: Option<(usize, i32)> = None;
        let mut rows_in_card = 0;
        let close = |paint: &mut Vec<Paint>, card: &mut Option<(usize, i32)>, y: &mut i32| {
            if let Some((i, top)) = card.take() {
                paint[i] = Paint::Card(Rect::new(x0, top, w, (*y - top).max(0) as u32));
                *y += 30;
            }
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
                    f.paint.push(Paint::Heading(x0 + 4, y + 6, title));
                    y += 38;
                    card = Some((f.paint.len(), y));
                    f.paint.push(Paint::Rule(Rect::default()));
                    rows_in_card = 0;
                }
                Block::Own(piece) => {
                    if card.is_none() {
                        card = Some((f.paint.len(), y));
                        f.paint.push(Paint::Rule(Rect::default()));
                        rows_in_card = 0;
                    }
                    if piece.ruled() {
                        rule(&mut f.paint, &mut rows_in_card, y);
                    }
                    y += piece.place(f, Rect::new(ix, y, iw, 0)) as i32;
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
                        card = Some((f.paint.len(), y));
                        f.paint.push(Paint::Rule(Rect::default()));
                        rows_in_card = 0;
                    }
                    rule(&mut f.paint, &mut rows_in_card, y);
                    let need: u32 = buttons.iter().map(|b| sized(b, place) + 8).sum();
                    let inline = buttons.is_empty() || iw >= need + 160;
                    let tw = if inline {
                        iw.saturating_sub(need + 8)
                    } else {
                        iw
                    };
                    let th = text_height(&note, 13, tw, 19);
                    f.paint
                        .push(Paint::Text(Rect::new(ix, y + 16, tw, th), note, 13, DIM));
                    let by = if inline {
                        y + 13
                    } else {
                        y + 16 + th as i32 + 12
                    };
                    let (rects, bh) = row_of(&buttons, ix + iw as i32, ix, by, place);
                    for (r, b) in rects.into_iter().zip(buttons) {
                        f.paint.push(Paint::Button(r, b.clone()));
                        f.targets.push((r, Hit::Act(b.act), true));
                    }
                    y += if inline {
                        (th as i32 + 32).max(bh as i32 + 24)
                    } else {
                        by - y + bh as i32 + 14
                    };
                }
                Block::Symbol(glyph, count) => {
                    close(&mut f.paint, &mut card, &mut y);
                    // `.sound-label`, 12/600.
                    let caption = Face::new(12, 600);
                    f.paint.push(Paint::Faced(
                        Rect::new(x0, y, 120, 16),
                        web!("settings.soundSymbol").into(),
                        caption,
                        18,
                        DIM,
                    ));
                    f.paint.push(Paint::Faced(
                        Rect::new(x0 + 56, y, w.saturating_sub(56), 16),
                        web!("settings.soundName").into(),
                        caption,
                        18,
                        DIM,
                    ));
                    let pick = Rect::new(x0, y + 24, 44, 40);
                    f.paint.push(Paint::Symbol(pick, glyph));
                    f.targets.push((pick, Hit::Act(Act::SoundGlyph), true));
                    let r = Rect::new(x0 + 56, y + 24, w.saturating_sub(56), 40);
                    f.paint.push(Paint::Field(r, LOOSE, false, "", None));
                    f.targets.push((r, Hit::Field(LOOSE), true));
                    // `.sound-name-field small`: 11/400 in even figures.
                    let small = Face::regular(11).tabular();
                    let cw = small.width(&count);
                    f.paint.push(Paint::Faced(
                        Rect::new(r.x + r.width as i32 - 12 - cw as i32, r.y + 11, cw, 17),
                        count,
                        small,
                        17,
                        DIM,
                    ));
                    y += 24 + 40 + 20;
                }
                Block::Clip {
                    source,
                    peaks,
                    start,
                    end,
                } => {
                    close(&mut f.paint, &mut card, &mut y);
                    let label = web!("settings.soundClip");
                    let caption = Face::new(12, 600);
                    let lw = caption.width(label) + 12;
                    f.paint.push(Paint::Faced(
                        Rect::new(x0, y, lw, 16),
                        label.into(),
                        caption,
                        18,
                        DIM,
                    ));
                    let room = w.saturating_sub(lw);
                    let sw = width(&source, 12);
                    if sw <= room {
                        f.paint.push(Paint::Text(
                            Rect::new(x0 + w as i32 - sw as i32, y, sw, 16),
                            source,
                            12,
                            DIM,
                        ));
                        y += 24;
                    } else {
                        let h = text_height(&source, 12, w, 18);
                        f.paint
                            .push(Paint::Text(Rect::new(x0, y + 20, w, h), source, 12, DIM));
                        y += 20 + h as i32 + 8;
                    }
                    ChatScene::place_wave(f, Rect::new(x0, y, w, 112), peaks, start, end);
                    y += 112 + 12;
                }
                Block::Times(times, b) => {
                    close(&mut f.paint, &mut card, &mut y);
                    let mut x = x0;
                    let mut row = y + 8;
                    // `.sound-times b`: 12/500 in even figures.
                    let figures = Face::new(12, 500).tabular();
                    for (label, value) in times {
                        let lw = width(label, 12);
                        let vw = figures.width(&value);
                        if x > x0 && x + (lw + 4 + vw) as i32 > x0 + w as i32 {
                            x = x0;
                            row += 22;
                        }
                        f.paint.push(Paint::Text(
                            Rect::new(x, row, lw, 16),
                            label.into(),
                            12,
                            DIM,
                        ));
                        f.paint.push(Paint::Faced(
                            Rect::new(x + lw as i32 + 4, row, vw, 16),
                            value,
                            figures,
                            18,
                            BODY,
                        ));
                        x += (lw + 4 + vw + 20) as i32;
                    }
                    let bw = sized(&b, place);
                    let by = if x - 20 + bw as i32 + 12 > x0 + w as i32 {
                        row + 26
                    } else {
                        y
                    };
                    let (rects, bh) =
                        row_of(std::slice::from_ref(&b), x0 + w as i32, x0, by, place);
                    if let Some(r) = rects.first() {
                        f.paint.push(Paint::Button(*r, b.clone()));
                        f.targets.push((*r, Hit::Act(b.act.clone()), true));
                    }
                    y = by + bh as i32 + 20;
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
                    let b = panes::button(format!("←  {label}"), Act::CloseSound, Tone::Plain);
                    let r = Rect::new(x0, y, sized(&b, place), 32);
                    f.paint.push(Paint::Button(r, b));
                    f.targets.push((r, Hit::Back, true));
                    y += 46;
                }
                Block::Preview(p) => {
                    close(&mut f.paint, &mut card, &mut y);
                    let h = preview::height(&p);
                    f.paint.push(Paint::Preview(Rect::new(x0, y, w, h), p));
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
                    let pad = if rows_in_card == 0 { 14 } else { 0 };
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
                        card = Some((f.paint.len(), y));
                        f.paint.push(Paint::Rule(Rect::default()));
                        rows_in_card = 0;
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
                        Control::Area(i, hint) => {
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
                        Control::Swatches(list) => {
                            let per = ((cw + 8) / 36).max(1) as usize;
                            for (n, (color, act, on)) in list.iter().enumerate() {
                                let r = Rect::new(
                                    cx + (n % per) as i32 * 36,
                                    cy + (n / per) as i32 * 36,
                                    28,
                                    28,
                                );
                                f.paint.push(Paint::Swatch(r, *color, *on));
                                f.targets.push((r, Hit::Act(act.clone()), true));
                            }
                            list.len().div_ceil(per) as u32 * 36 - 8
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
                        Control::Tri(key, grant) => {
                            let labels = [
                                web!("settings.permission.inherit"),
                                web!("settings.permission.allow"),
                                web!("settings.permission.deny"),
                            ];
                            // `.perm-tri`: 228 px at the row's end, or the
                            // whole row under its name.
                            let tw = if wide { cw.min(228) } else { cw };
                            let th = if f.full { 50 } else { 32 };
                            let track = Rect::new(cx + (cw - tw) as i32, cy, tw, th);
                            f.paint.push(Paint::Track(track));
                            let cells = controls::cells(track, 3).zip(labels);
                            for (n, (r, label)) in (0u8..).zip(cells) {
                                let on = *grant == n;
                                f.paint.push(Paint::Segment(r, label.into(), n, on));
                                f.targets.push((r, Hit::Act(Act::Grant(key, n)), true));
                            }
                            th
                        }
                        Control::Value(text) => {
                            let h = text_height(text, 14, cw, 20);
                            if h > 0 {
                                f.paint.push(Paint::Text(
                                    Rect::new(cx, cy + 1, cw, h),
                                    text.clone(),
                                    14,
                                    BODY,
                                ));
                            }
                            h
                        }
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
                        let centre = switch || matches!(control, Control::Tri(..));
                        let lead = if centre && !below && detail.is_empty() {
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
                        card = Some((f.paint.len(), y));
                        f.paint.push(Paint::Rule(Rect::default()));
                        rows_in_card = 0;
                    }
                    rule(&mut f.paint, &mut rows_in_card, y);
                    // A sorted row is carried by the handle at its start.
                    let mx = match &sort {
                        Some(grip @ (Sort::Room(_) | Sort::Section(_) | Sort::Sound(_))) => {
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
                    let face = item_face(sort.as_ref());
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
            if let Some(sort) = sort {
                f.sorts
                    .push((Rect::new(x0, top, w, (y - top).max(0) as u32), sort));
            }
        }
        close(&mut f.paint, &mut card, &mut y);
        self.place_drag(f);
        f.max = (y - start + end - f.body.height as i32).max(0);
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
        let scope = &self.sheet.scope;
        let scrim = self.appearance.tones.scrim_strong;
        if !self.sheet.open {
            return;
        }
        if scope.dialog() {
            s.fill(Rect::new(0, 0, s.width(), s.height()), scrim);
            return self.draw_server_sheet(s);
        }
        let id = std::mem::discriminant(scope);
        let sheet = || self.sheet_frame().dialog;
        crate::dialog::settings(s, id, scrim, sheet, |s| self.draw_server_sheet(s));
    }
    fn draw_server_sheet(&self, s: &mut Surface) {
        let f = self.sheet_frame();
        let c = &self.appearance.colors;
        let side_bg = mix(c[13], c[0], 45);
        // Nothing under an open list or menu is pointed at.
        let covered = self.sheet.picks.over || f.menu.is_some();
        let hover_at = |r: Rect| !covered && self.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let tint = |base: Color, p| mix(base, c[4], p);
        let d = f.dialog;
        let radius = if f.full { 0 } else { 18 };
        s.rounded(d, radius, ROOM);
        let sheet = &self.sheet;
        let focus = sheet.focus.as_ref();
        let target = |h: &Hit| f.rect(h).map(|(r, _)| r);
        // Side panel with the server's mark and the captioned panes.
        if f.side > 0 {
            let nav = Rect::new(d.x, d.y, f.side, d.height);
            s.with_clip(nav, |s| {
                s.rounded(Rect::new(d.x, d.y, f.side + 20, d.height), radius, side_bg)
            });
            s.fill(Rect::new(d.x + f.side as i32 - 1, d.y, 1, d.height), LINE);
            let mark = Rect::new(d.x + 20, d.y + 20, 36, 36);
            let (name, caption, glyph) = self.sheet_heading();
            match glyph {
                Some(glyph) => {
                    s.rounded(mark, 12, OVER);
                    icon(s, glyph, mark.x + 9, mark.y + 9, 18, BODY);
                }
                None => self.server_mark(s, mark),
            }
            s.with_clip(Rect::new(d.x + 66, d.y, f.side - 80, 64), |s| {
                Face::new(15, 600).draw(s, d.x + 66, d.y + 19, &name, INK);
                draw(s, d.x + 66, d.y + 40, caption, 12, DIM);
            });
            // `.sv-cap`, 12/600.
            let mut group = None;
            for (r, p) in &f.tabs {
                if group != Some(p.group()) {
                    group = Some(p.group());
                    let caption = Pane::caption(p.group());
                    Face::new(12, 600).draw(s, r.x + 10, r.y - 21, caption, DIM);
                }
            }
            if let Some(r) = target(&Hit::Delete) {
                s.fill(Rect::new(r.x, r.y - 12, r.width, 1), LINE);
                if hover_at(r) {
                    s.rounded(r, 8, mix(side_bg, c[12], 14));
                }
                icon(s, "trash", r.x + 10, r.y + 8, 18, RED);
                let label = self.sheet_delete().map_or("", |d| d.0);
                let y = r.y + centred(14, r.height);
                tab_face(14, false).draw(s, r.x + 39, y, label, RED);
            }
        } else if let Some(r) = target(&Hit::Delete) {
            s.fill(Rect::new(r.x - 8, r.y, 1, r.height), LINE);
            if hover_at(r) {
                s.rounded(r, 8, mix(c[0], c[12], 14));
            }
            icon(s, "trash", r.x + 13, r.y + 13, 18, RED);
        }
        let strip_clip = if f.full && f.strip.height > 0 {
            let right = target(&Hit::Delete).map_or(d.x + d.width as i32 - 8, |r| r.x - 8);
            s.fill(Rect::new(d.x, f.strip.y + 56, d.width, 1), LINE);
            Rect::new(d.x, f.strip.y, (right - d.x).max(0) as u32, 57)
        } else {
            d
        };
        s.with_clip(strip_clip, |s| {
            for (r, p) in &f.tabs {
                let on = *p == sheet.pane;
                let base = if f.full { c[0] } else { side_bg };
                if on {
                    s.rounded(*r, 8, tint(base, 9));
                } else if hover_at(*r) {
                    s.rounded(*r, 8, tint(base, 5));
                }
                let size = if f.full { 13 } else { 14 };
                let ix = if f.full { r.x + 13 } else { r.x + 10 };
                icon(
                    s,
                    p.icon(),
                    ix,
                    r.y + (r.height as i32 - 18) / 2,
                    18,
                    if on { LILAC } else { DIM },
                );
                tab_face(size, on).draw(
                    s,
                    ix + if f.full { 26 } else { 29 },
                    r.y + centred(size, r.height),
                    p.label(),
                    if on { INK } else { BODY },
                );
            }
        });
        // The bar names the pane and holds the way out.
        let b = f.bar;
        // `.sv-bar-txt`: the title at 1.25 and its sentence at 1.35.
        let (title_size, detail_size, tx, ty, title_y, detail_y) = if f.full {
            (18, 12, b.x + 16, b.y + 14, b.y + 13, b.y + 39)
        } else {
            (20, 13, b.x + f.pad, b.y + 26, b.y + 27, b.y + 54)
        };
        // A dialog's head is `.am-head`: 20/700 over 14/400.
        let dialog = sheet.scope.dialog();
        let (title_weight, detail_size) = if dialog {
            (700, 14)
        } else {
            (600, detail_size)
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
                // Settings cut them with an ellipsis on a narrow window, as the
                // web's settings bar does, not mid-letter.
                let (title, detail) = self.bar_text();
                let face = Face::new(title_size, title_weight);
                let title = crate::shell::ellipsize_face(&title, face, room);
                let detail = crate::shell::ellipsize(detail, detail_size, room);
                face.draw(s, tx, title_y, &title, INK);
                draw(s, tx, detail_y, &detail, detail_size, DIM);
            });
        }
        if let Some(r) = target(&Hit::Close) {
            let hot = hover_at(r);
            let kit = self.kit(self.place(), ROOM);
            kit.cross(
                s,
                r,
                State {
                    hot,
                    ..State::default()
                },
            );
        }
        if sheet.scroll > 0 {
            s.fill(Rect::new(f.main.x, f.main.y, f.main.width, 1), LINE);
        }
        // The pane.
        let kit = self.kit(
            self.place(),
            if sheet.scope.dialog() { ROOM } else { PANEL },
        );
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
                        s.rounded(*r, 12, PANEL);
                        s.border(*r, 12, 1, LINE);
                    }
                    // `.sc-h`, 14/600.
                    Paint::Heading(x, y, t) => Face::new(14, 600).draw(s, *x, *y, t, INK),
                    Paint::Copy(r, title, detail, face) => s.with_clip(*r, |s| {
                        face.draw(s, r.x, r.y, title, INK);
                        for (i, line) in wrap(detail, 13, r.width.max(1)).enumerate() {
                            draw(s, r.x, r.y + 22 + i as i32 * 19, line, 13, DIM);
                        }
                    }),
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
                        kit.button(s, *r, &b.control(), state);
                    }
                    Paint::Mark(r, mark) => self.mark(s, *r, mark),
                    Paint::Rule(r) => s.fill(*r, LINE),
                    Paint::Swatch(r, color, on) => {
                        if *on {
                            s.rounded(
                                Rect::new(r.x - 3, r.y - 3, r.width + 6, r.height + 6),
                                17,
                                INK,
                            );
                        }
                        s.rounded(*r, 14, *color);
                    }
                    Paint::Tag(r, text) => {
                        s.rounded(*r, 10, SOFT);
                        tag_face().draw(s, r.x + 7, r.y + 2, text, LILAC);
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
                    Paint::Preview(r, p) => preview::draw_preview(s, *r, p, c),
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
                    Paint::Wave(r, plot, peaks, start, end) => {
                        sounds::paint_wave(s, *r, *plot, peaks, (*start, *end), c[7])
                    }
                    Paint::Symbol(r, glyph) => {
                        let hot = hover_at(*r);
                        s.rounded(*r, 8, FIELD);
                        s.border(*r, 8, 1, if hot { DIM } else { LINE });
                        let gw = width(glyph, 20) as i32;
                        s.with_clip(*r, |s| {
                            draw(s, r.x + (r.width as i32 - gw) / 2, r.y + 8, glyph, 20, INK)
                        });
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
        // The save bar holds the dialog while a typed draft is unsaved.
        if let Some(r) = f.save
            && sheet.scope != Scope::NewServer
        {
            let kit = self.kit(self.bar_place(), self.appearance.tones.surface_pop);
            kit.bar(s, r, sheet.blocked);
            let hint = sheet.scope.creates().then(|| self.create_footer().0);
            let (title, detail, color) = if let Some(hint) = &hint {
                (hint.as_str(), "", BODY)
            } else if sheet.saved {
                (web!("common.saved"), "", MINT)
            } else if sheet.blocked {
                (
                    web!("settings.unsaved.blocked"),
                    web!("settings.unsaved.blockedDetail"),
                    RED,
                )
            } else {
                (
                    web!("settings.unsaved.title"),
                    web!("settings.unsaved.detail"),
                    INK,
                )
            };
            let text_w = if f.full {
                r.width - 24
            } else {
                r.width.saturating_sub(320)
            };
            // `.sv-save-txt b` is 14/600; a create dialog's hint 13/400.
            let face = if hint.is_some() {
                Face::regular(13)
            } else {
                Face::new(14, 600)
            };
            s.with_clip(Rect::new(r.x + 18, r.y, text_w, r.height), |s| {
                // Centred beside the buttons, or in the band over them.
                let band = if f.full { 56 } else { r.height };
                let y = if detail.is_empty() {
                    r.y + centred(face.size(), band)
                } else {
                    r.y + band as i32 / 2 - 21
                };
                face.draw(s, r.x + 18, y, title, color);
                draw(s, r.x + 18, y + 25, detail, 13, DIM);
            });
            let saving = sheet.waiting(Wait::Save);
            let [reset, mut save] = self.bar_buttons();
            if saving {
                save.label = if hint.is_some() {
                    web!("channel.creating")
                } else {
                    web!("common.saving")
                };
            }
            // `canSubmit`: what is made has a name.
            let unnamed = hint.is_some() && sheet.form.value(0).trim().is_empty();
            for (hit, b, off) in [
                (Hit::Reset, reset, saving),
                (Hit::Save, save, saving || unnamed),
            ] {
                if let Some(r) = target(&hit) {
                    kit.button(s, r, &b, State { off, ..bar_at(r) });
                }
            }
        }
        if !f.full {
            s.border(d, radius, 1, LINE);
        }
        // Keyboard focus outside text fields; the card shows its own.
        if let Some(h) = focus
            && !matches!(h, Hit::Field(_) | Hit::Query | Hit::Typed)
            && !matches!(h, Hit::Yes | Hit::No | Hit::Choice(_) | Hit::Item(_))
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
            self.kit(self.place(), ROOM).ring(s, r, radius);
        }
        self.draw_sound_picker(s, &f);
        self.draw_card(s, &f);
        self.draw_picks(s, &f);
        self.draw_sheet_menu(s, &f);
    }
    fn draw_card(&self, s: &mut Surface, f: &Frame) {
        let (Some(card), Some(q)) = (f.card, &self.sheet.confirm) else {
            return;
        };
        let c = &self.appearance.colors;
        s.fill(f.dialog, Color::rgba(0, 0, 0, 120));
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
                                | Act::RemoveIcon(_)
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
    fn server_mark(&self, s: &mut Surface, r: Rect) {
        if let Some(path) = self.shell.server_icons.get(&self.shell.server)
            && self.draw_server_icon(s, path, r)
        {
            return;
        }
        s.rounded(r, 12, BRAND);
        let name = self.live.as_ref().map_or("", |l| l.server.as_str());
        let initials = name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        // `.sv-brand .ss-mark`, 13/700.
        let face = Face::new(13, 700);
        let tw = face.width(&initials) as i32;
        face.draw(
            s,
            r.x + (r.width as i32 - tw) / 2,
            r.y + centred(13, r.height),
            &initials,
            ON_BRAND,
        );
    }
    fn mark(&self, s: &mut Surface, r: Rect, mark: &Mark) {
        match mark {
            Mark::None => {}
            Mark::Avatar(id) => avatar(s, avatar_index(id), r.x, r.y, r.width),
            Mark::Person(id, presence) => {
                // `.av-sm`: the picture or mascot on the person's colour,
                // drained while away, and the status dot.
                let face = Rect::new(r.x + 2, r.y + 2, 32, 32);
                self.person_face(s, face, id, Some(presence), PANEL);
            }
            Mark::Color(color) => s.rounded(Rect::new(r.x + 8, r.y + 8, 20, 20), 10, *color),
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
            Mark::Emoji(code) => {
                if !images::draw_emoji(
                    s,
                    &self.images.emoji,
                    code,
                    Rect::new(r.x + 4, r.y + 4, 28, 28),
                ) {
                    s.rounded(r, 10, OVER);
                    icon(s, "smiley", r.x + 9, r.y + 9, 18, BODY);
                }
            }
        }
    }

    pub(crate) fn server_sheet_cursor(&self) -> Cursor {
        if self.sheet.picks.over {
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
        if self.sheet.open && !self.sound_picker_event(e) {
            self.sheet_input(e, now_ms);
        }
        self.flush_sheet();
        true
    }
    fn sheet_input(&mut self, e: &Event, now_ms: u64) {
        let f = self.sheet_frame();
        if self.sheet_menu_event(e, &f, now_ms) || self.pick_event(e, &f, now_ms) {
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
                let over_strip =
                    f.full && self.pointer.is_some_and(|(x, y)| f.strip.contains(x, y));
                if over_strip {
                    let current = self.sheet.strip.max(0);
                    self.sheet.strip = (current as i64 + d).clamp(0, 10_000) as i32;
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
    /// Focuses a control, from Tab or assistive technology, and scrolls the
    /// pane to show it.
    pub(super) fn reach_sheet_stop(&mut self, f: &Frame, r: Rect, h: Hit, scrolls: bool) {
        if let Hit::Nav(_) = h {
            self.sheet.strip = -1;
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
    fn sheet_area(&self, i: usize) -> bool {
        if self.sheet.scope == Scope::NewServer {
            return i == making::ABOUT;
        }
        self.sheet.pane == Pane::Overview && i == 1
    }
    fn sheet_draft(&mut self) -> Option<&mut Draft> {
        if self.sheet.scope.creates() && self.sheet.busy() || self.sheet.adding.sending {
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
            (Some(Hit::Field(making::ABOUT)), _) if self.sheet.scope == Scope::NewServer => 280,
            (Some(Hit::Field(_)), _) if self.sheet.scope == Scope::NewServer => 60,
            (Some(Hit::Field(0)), Pane::Overview) => 80,
            (Some(Hit::Field(_)), Pane::Overview) => 280,
            (Some(Hit::Field(_)), Pane::Emoji) => 32,
            (Some(Hit::Field(_)), Pane::Webhooks) => 64,
            (Some(Hit::Field(_)), Pane::Sounds) => sounds::NAME_LIMIT,
            (Some(Hit::Field(1)), Pane::Room) => 1024,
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
        // A sound's name counts UTF-16 units, as the web and the API do.
        let units = self.sheet.pane == Pane::Sounds;
        let Some(d) = self.sheet_draft() else { return };
        let count = |t: &str| {
            if units {
                t.encode_utf16().count()
            } else {
                t.chars().count()
            }
        };
        let mut room = limit.saturating_sub(count(&d.body) - count(&d.body[d.selection()]));
        let value: String = value
            .chars()
            .take_while(|c| {
                let n = if units { c.len_utf16() } else { 1 };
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
                self.sheet.strip = -1;
                self.select_pane(p)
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
/// A `.set-input`; `faces` sets the one-line text and the hint where the
/// web types a field as the row it stands for.
/// What stands in the box of a text field, and its caret while `on`.
fn typing(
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
            12 + centred_in(14, 14 * 155, 14 * 155 / 100)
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
            let mut y = first(face);
            for line in body
                .split('\n')
                .flat_map(|p| wrap(p, 14, inner.width.max(1)).collect::<Vec<_>>())
            {
                draw(s, inner.x, y, line, 14, INK);
                y += 20;
            }
            if on {
                let before = &body[..caret.min(body.len())];
                let lines: Vec<_> = before
                    .split('\n')
                    .flat_map(|p| {
                        let v: Vec<_> = wrap(p, 14, inner.width.max(1)).collect();
                        if v.is_empty() { vec![""] } else { v }
                    })
                    .collect();
                let row = lines.len().saturating_sub(1) as i32;
                let cx = width(lines.last().copied().unwrap_or(""), 14) as i32;
                s.fill(caret_bar(inner.x + cx, first(face) + row * 20, face), INK);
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
