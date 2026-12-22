//! Shared dimensions for detached and channel rows. Keep pointer targets
//! aligned with the preview cards and attachment controls.
use super::parts::Stands;
use super::*;
use crate::accessibility::{Snapshot, Target as Access};
use crate::chat_ops::saves::Save;
use crate::transcript::Front;
use accesskit::{Node, Role};
use stellarr_client::chat_ops::Attachment;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{Face, baseline, centred, centred_in};

/// `.att-file`'s padding with its hairline, the badge and the download
/// button, a small icon button of the web's.
const PAD: i32 = 13;
const BADGE: (u32, u32) = (38, 44);
/// Where the download button of the file card `r` lies; a finger's size
/// where the pointer is one.
pub(crate) fn download_button(r: Rect, coarse: bool) -> Rect {
    let side = if coarse { 44 } else { 32 };
    Rect::new(
        r.x + r.width as i32 - PAD - side as i32,
        r.y + (r.height as i32 - side as i32) / 2,
        side,
        side,
    )
}
#[derive(PartialEq)]
pub(crate) enum Hit {
    Download(usize),
    Image(usize),
    /// A part of a player in a thread row, and where along it the press
    /// landed, 0 to 1.
    Clip(usize, super::ClipPart, f64),
}
impl Front<'_> {
    /// Row `i`'s files where they lie in the window.
    pub(crate) fn files(&self, i: usize) -> impl Iterator<Item = (usize, Rect)> {
        let (area, style) = (self.material(i), self.style);
        let parts = self.messages[i].parts(area.width, style);
        parts
            .flat_map(move |p| p.tiles(style))
            .map(move |(n, r)| (n, Rect::new(area.x + r.x, area.y + r.y, r.width, r.height)))
    }
}
impl ChatScene {
    /// The download buttons under row `i` of `front`.
    pub(crate) fn fetch_stops(&self, front: &Front, i: usize) -> Vec<(Control, Rect)> {
        let row = &front.messages[i];
        let card = |f: &Attachment| row.stands(f) == Stands::Card;
        if !row.files().iter().any(card) {
            return vec![];
        }
        front
            .files(i)
            .filter(|(n, _)| card(&row.files()[*n]))
            .map(|(n, r)| (Control::Fetch(i, n), download_button(r, self.shell.coarse)))
            .collect()
    }
    /// The same under a row on screen.
    pub(crate) fn file_buttons(&self, i: usize) -> Vec<(Control, Rect)> {
        self.fetch_stops(&self.front(), i)
    }
    /// The picture or the download button of row `i` under the pointer.
    pub(crate) fn file_at(&self, i: usize, x: i32, y: i32) -> Option<Control> {
        let row = &self.front().messages[i];
        if row.files().is_empty() {
            return None;
        }
        let (n, r) = self.placed_files(i).find(|(_, r)| r.contains(x, y))?;
        match row.stands(&row.files()[n]) {
            Stands::Picture => Some(Control::Picture(i, n)),
            Stands::Player => None,
            Stands::Card => {
                let button = download_button(r, self.shell.coarse);
                button.contains(x, y).then_some(Control::Fetch(i, n))
            }
        }
    }
    /// What a reader hears of the download button of file `n` of row `i` of
    /// `front`.
    pub(crate) fn fetch_name(&self, front: &Front, i: usize, n: usize) -> Option<String> {
        let f = front.messages.get(i)?.files().get(n)?;
        Some(self.save_name(&f.id, &f.name))
    }
    /// The pictures of row `i` of `front` inside `area`, read by their names
    /// as the web's `alt` is. One that nobody measured takes no room until
    /// its file is in, and has its name all the same. A conversation's others
    /// are stops, read as such.
    pub(crate) fn accessible_pictures(
        &self,
        tree: &mut Snapshot,
        front: &Front,
        i: usize,
        area: Rect,
    ) {
        let row = &front.messages[i];
        let picture = |f: &Attachment| row.stands(f) == Stands::Picture;
        if !row.files().iter().any(picture) {
            return;
        }
        for (n, r) in front.files(i) {
            let f = &row.files()[n];
            let bare = r.width == 0 || r.height == 0;
            let r = Rect::new(r.x, r.y, r.width.max(1), r.height.max(1));
            let here = picture(f) && (bare || !front.private());
            let Some(r) = r.intersection(area).filter(|_| here) else {
                continue;
            };
            let mut node = Node::new(Role::Image);
            node.set_label(f.name.as_str());
            tree.plain(Access::Read, r, node);
        }
    }
    /// The files of row `i` where they lie in the window.
    pub(crate) fn placed_files(&self, i: usize) -> impl Iterator<Item = (usize, Rect)> + '_ {
        let (front, area) = (self.front(), self.material(i));
        front.messages[i]
            .parts(area.width, front.style)
            .flat_map(move |p| p.tiles(front.style))
            .map(move |(n, r)| (n, Rect::new(area.x + r.x, area.y + r.y, r.width, r.height)))
    }
    /// `.att-file`: the badge with the file's extension, its name over its
    /// size and the button that saves it.
    pub(super) fn file_card(
        &self,
        s: &mut Surface,
        f: &Attachment,
        key: Option<(usize, usize)>,
        r: Rect,
        style: Type,
    ) {
        let tones = &self.appearance.tones;
        let pointer = self.pointed(key.is_some());
        let over = |r: Rect| pointer.is_some_and(|(x, y)| r.contains(x, y));
        let lit = match key {
            Some((i, _)) => self.hover_row() == Some(i) && over(r),
            None => over(r),
        };
        s.rounded(r, 10, PANEL);
        let edge = if lit {
            tones.line_strong
        } else {
            tones.line_subtle
        };
        // The panel can show a file the room shows too.
        let id = (key.is_some(), f.id.as_str());
        let edge = s.ease("file edge", id, edge, FAST);
        s.border(r, 10, 1, edge);
        let mid = r.y + r.height as i32 / 2;
        let badge = Rect::new(r.x + PAD, mid - BADGE.1 as i32 / 2, BADGE.0, BADGE.1);
        s.rounded(badge, 6, OVER);
        s.border(badge, 6, 1, tones.line_subtle);
        // The folded corner: a 10 px triangle of the card inside the hairline.
        let right = badge.x + badge.width as i32 - 1;
        for k in 0..10 {
            let line = Rect::new(right - 10 + k, badge.y + 1 + k, (10 - k) as u32, 1);
            s.fill(line, PANEL);
        }
        let ext = channel_panel::extension(&f.name);
        let face = Face::new(10, 600);
        let tx = badge.x + (badge.width as i32 - face.width(&ext) as i32) / 2;
        let ty = badge.y + centred(10, BADGE.1);
        s.with_clip(badge, |s| face.draw(s, tx, ty, &ext, LILAC));
        let button = download_button(r, self.shell.coarse);
        let left = badge.x + badge.width as i32 + 12;
        let room = (button.x - 12 - left).max(0) as u32;
        let bold = Face::new(13, 550);
        let name = crate::shell::ellipsize_face(&f.name, bold, room);
        // The size stands on a line of the message's own text.
        let (size, leading) = style.measure();
        let lines = [13. * leading, size * leading];
        let top = f64::from(r.y) + (f64::from(r.height) - lines[0] - lines[1]) / 2.;
        let place = |top: f64, size: u32, line: f64| {
            let line = (100. * line).round() as u32;
            top.round() as i32 + centred_in(size, line, line.div_ceil(100))
        };
        bold.draw(s, left, place(top, 13, lines[0]), &name, INK);
        let small = Face::new(12, 400).tabular();
        let body = size.round() as u32;
        let y = place(top + lines[0], body, lines[1]) + baseline(body) - baseline(12);
        let save = self.save_of(&f.id);
        if let Some(Save::Failed(reason)) = save {
            let reason = crate::shell::ellipsize_face(reason, small, room);
            small.draw(s, left, y, &reason, RED);
        } else {
            small.draw(s, left, y, &channel_panel::bytes(f.size), DIM);
        }
        let (hot, focused) = match key {
            Some((i, n)) => self.on_row(Control::Fetch(i, n)),
            None => {
                let held = matches!(self.thread_file_keyed(f), Some(Control::Fetch(..)));
                (over(button), held)
            }
        };
        let running = matches!(save, Some(Save::Running(_)));
        let (back, ink) = if hot && !running {
            (OVER, INK)
        } else {
            (Color::default(), DIM)
        };
        let back = s.ease("file fetch back", id, back, FAST);
        let ink = s.ease("file fetch ink", id, ink, FAST);
        s.rounded(button, 6, back);
        self.save_mark(s, &f.id, id, button, 15, ink);
        if focused {
            let ring = Rect::new(
                button.x - 4,
                button.y - 4,
                button.width + 8,
                button.height + 8,
            );
            s.border(ring, 10, 2, tones.accent_quiet);
        }
    }
    /// Saves file `n` of `m` to the downloads folder.
    pub(crate) fn save_file(&mut self, m: &Wire, n: usize) {
        if let Some(f) = m.attachments.get(n) {
            self.start_save(&m.id, &f.id);
        }
    }
}
