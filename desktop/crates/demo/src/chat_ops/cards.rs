//! Shared dimensions for detached and channel rows. Keep pointer targets
//! aligned with the poll bars, preview cards and attachment controls.
use super::*;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Node, Role};
use stellarr_client::chat_ops::{Attachment, Poll};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{Face, baseline, centred, centred_in};
use view::{label, label_face};

const ANSWER: u32 = 42;
const HEADER: u32 = 64;
const FOOTER: u32 = 72;
pub(crate) fn poll_height(p: &Poll) -> u32 {
    HEADER + ANSWER * p.answers.len() as u32 + FOOTER
}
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
    End,
    Vote(usize),
    Menu,
    Listen(usize),
    Download(usize),
    Image(usize),
    /// A part of a player in a thread row, and where along it the press
    /// landed, 0 to 1.
    Clip(usize, super::ClipPart, f64),
}
pub(crate) fn poll_hit(p: &Poll, own: bool, right: i32, y: i32) -> Hit {
    let footer = poll_height(p) as i32 - FOOTER as i32;
    if own && p.ended_at.is_none() && right <= 90 && (footer + 26..footer + 60).contains(&y) {
        return Hit::End;
    }
    let n = (y - HEADER as i32).div_euclid(ANSWER as i32) as usize;
    if p.ended_at.is_none() && n < p.answers.len() {
        Hit::Vote(n)
    } else {
        Hit::Menu
    }
}
pub(super) fn poll(s: &mut Surface, p: &Poll, own: bool, x: i32, y: i32, w: u32) {
    let w = w.min(420);
    let h = poll_height(p) - 8;
    let card = Rect::new(x, y, w, h);
    s.rounded(card, 10, PANEL);
    s.border(card, 10, 1, LINE);
    let end = x + w as i32 - 14;
    icon(s, "chart", x + 14, y + 13, 16, DIM);
    label_face(
        s,
        x + 36,
        y + 14,
        end,
        if w < 270 && p.multiple {
            tr!("WIELE ODPOWIEDZI", "MULTIPLE CHOICE", "MEHRFACHAUSWAHL")
        } else if w < 270 {
            tr!("JEDNA ODPOWIEDŹ", "SINGLE CHOICE", "EINE ANTWORT")
        } else if p.multiple {
            tr!(
                "ANKIETA · WIELE ODPOWIEDZI",
                "POLL · MULTIPLE CHOICE",
                "UMFRAGE · MEHRFACHAUSWAHL"
            )
        } else {
            tr!(
                "ANKIETA · JEDNA ODPOWIEDŹ",
                "POLL · SINGLE CHOICE",
                "UMFRAGE · EINE ANTWORT"
            )
        },
        Face::new(11, 600).tracking(40),
        DIM,
    );
    s.with_clip(Rect::new(x + 14, y + 35, w.saturating_sub(28), 22), |s| {
        stellarr_ui::text::draw_author(s, x + 14, y + 36, &p.question, INK)
    });
    let mut at = y + HEADER as i32;
    for a in &p.answers {
        let voted = p.mine.as_ref().is_some_and(|v| v.contains(&a.id));
        if voted {
            icon(s, "tick", x + 14, at + 3, 16, LILAC)
        }
        let ratio = a.votes.min(p.voters) as f64 / p.voters.max(1) as f64;
        let percent = format!("{:.0}%", 100. * ratio);
        let share = Face::new(13, 600).tabular();
        let right = end - share.width(&percent) as i32;
        label(s, x + 40, at + 3, right - 4, &a.text, 14, INK);
        share.draw(s, right, at + 4, &percent, INK);
        let bar = Rect::new(x + 40, at + 26, w.saturating_sub(54), 5);
        s.rounded(bar, 2, OVER);
        let width = (ratio * bar.width as f64).round() as u32;
        if width > 0 {
            s.rounded(Rect { width, ..bar }, 2, if voted { BRAND } else { DIM })
        }
        at += ANSWER as i32;
    }
    let count = language::counted(
        p.voters,
        ["głosujący", "głosujących", "głosujących"],
        ["voter", "voters"],
        ["Stimme", "Stimmen"],
    );
    let when =
        stellarr_client::chat_ops::agenda::clock::stamp(p.ended_at.as_ref().unwrap_or(&p.ends_at));
    label_face(
        s,
        x + 14,
        at + 5,
        end,
        &format!("{count}   ·   {when}"),
        Face::new(12, 400).tabular(),
        DIM,
    );
    let status = if p.ended_at.is_some() {
        tr!("Zakończono", "Ended", "Beendet")
    } else if p.mine.as_ref().is_some_and(|votes| !votes.is_empty()) {
        tr!("Zmień głos", "Change vote", "Stimme ändern")
    } else {
        tr!("Głosuj", "Vote", "Abstimmen")
    };
    // `.action` is 12.5 px at 550; the size stays whole.
    let action = Face::new(12, 550);
    let mut right = end;
    if own && p.ended_at.is_none() {
        let text = tr!("Zakończ", "End poll", "Beenden");
        action.draw(s, end - action.width(text) as i32, at + 37, text, BODY);
        right -= 82;
    }
    action.draw(
        s,
        right - action.width(status) as i32,
        at + 37,
        status,
        BODY,
    );
}

impl ChatScene {
    /// The download button of file `n` of row `i`.
    pub(crate) fn file_buttons(&self, i: usize) -> Vec<(Control, Rect)> {
        let Some(m) = self.room().messages[i].wire() else {
            return vec![];
        };
        if m.attachments.iter().all(parts::is_picture) {
            return vec![];
        }
        self.placed_files(i)
            .filter(|(n, _)| parts::is_card(&m.attachments[*n]))
            .map(|(n, r)| (Control::Fetch(i, n), download_button(r, self.shell.coarse)))
            .collect()
    }
    /// The picture or the download button of row `i` under the pointer.
    pub(crate) fn file_at(&self, i: usize, x: i32, y: i32) -> Option<Control> {
        let m = self.room().messages[i].wire()?;
        if m.attachments.is_empty() {
            return None;
        }
        let (n, r) = self.placed_files(i).find(|(_, r)| r.contains(x, y))?;
        let f = &m.attachments[n];
        if parts::is_picture(f) {
            Some(Control::Picture(i, n))
        } else {
            let button = download_button(r, self.shell.coarse);
            (parts::is_card(f) && button.contains(x, y)).then_some(Control::Fetch(i, n))
        }
    }
    /// What a reader hears of the download button of file `n` of row `i`.
    pub(crate) fn fetch_name(&self, i: usize, n: usize) -> Option<String> {
        let f = self.room().messages.get(i)?.wire()?.attachments.get(n)?;
        Some(clips::download_label(&f.name))
    }
    /// The pictures of row `i` inside `area`, read by their names as the
    /// web's `alt` is. One that nobody measured takes no room until its file
    /// is in, and has its name all the same.
    pub(crate) fn accessible_pictures(&self, tree: &mut Snapshot, i: usize, area: Rect) {
        let Some(m) = self.room().messages[i].wire() else {
            return;
        };
        if !m.attachments.iter().any(parts::is_picture) {
            return;
        }
        for (n, r) in self.placed_files(i) {
            let f = &m.attachments[n];
            let r = Rect::new(r.x, r.y, r.width.max(1), r.height.max(1));
            let Some(r) = r.intersection(area).filter(|_| parts::is_picture(f)) else {
                continue;
            };
            let mut node = Node::new(Role::Image);
            node.set_label(f.name.as_str());
            tree.plain(Access::Read, r, node);
        }
    }
    /// The files of row `i` where they lie in the window.
    pub(crate) fn placed_files(&self, i: usize) -> impl Iterator<Item = (usize, Rect)> + '_ {
        let (area, style) = (self.material(i), self.appearance.style);
        self.room().messages[i]
            .parts(area.width, style)
            .flat_map(move |p| p.tiles(style))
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
    ) {
        let tones = &self.appearance.tones;
        let over = |r: Rect| self.pointer.is_some_and(|(x, y)| r.contains(x, y));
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
        let (size, leading) = self.appearance.style.measure();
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
        small.draw(s, left, y, &channel_panel::bytes(f.size), DIM);
        let (hot, focused) = match key {
            Some((i, n)) => {
                let c = Some(Control::Fetch(i, n));
                (self.focus.hovered == c, self.focus.focused == c)
            }
            None => (over(button), false),
        };
        let (back, ink) = if hot {
            (OVER, INK)
        } else {
            (Color::default(), DIM)
        };
        let back = s.ease("file fetch back", id, back, FAST);
        let ink = s.ease("file fetch ink", id, ink, FAST);
        s.rounded(button, 6, back);
        let at = (button.width as i32 - 15) / 2;
        icon(s, "download", button.x + at, button.y + at, 15, ink);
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
}

impl ChatScene {
    pub(crate) fn activate_channel_card(&mut self, i: usize) -> bool {
        let Some((x, y)) = self.pointer else {
            return false;
        };
        let Some(row) = self.room().messages.get(i) else {
            return false;
        };
        let Some(m) = row.wire() else { return false };
        let area = self.material(i);
        let end = area.x + area.width.min(420) as i32;
        let Some(p) = m.poll.as_ref().filter(|_| (area.x..end).contains(&x)) else {
            return false;
        };
        let at = area.y + row.files_height(area.width, self.appearance.style) as i32;
        if !(at..at + poll_height(p) as i32).contains(&y) {
            return false;
        }
        self.row_detail(
            m.clone(),
            channel_panel::RowTarget::CardAction(poll_hit(p, row.own(), end - x, y - at)),
            false,
        );
        true
    }
    /// Saves file `n` of `m` to the downloads folder.
    pub(crate) fn save_file(&mut self, m: &Wire, n: usize) {
        if let Some(f) = m.attachments.get(n) {
            self.entries.saving = true;
            self.action = Some(Action::Chat(
                self.active,
                Op::Download(m.id.clone(), f.id.clone()),
            ));
        }
    }
}
