//! Shared dimensions for detached and channel rows. Keep pointer targets
//! aligned with the poll bars, preview cards and attachment controls.
use super::*;
use stellarr_client::chat_ops::{Attachment, Poll};
use stellarr_ui::icons::draw as icon;
use view::label;

const ANSWER: u32 = 42;
const HEADER: u32 = 64;
const FOOTER: u32 = 72;
pub(crate) fn poll_height(p: &Poll) -> u32 {
    HEADER + ANSWER * p.answers.len() as u32 + FOOTER
}
/// The height of a file's place in a column `w` wide, with the gap under
/// it: a player's card, or the file card.
pub(crate) fn file_height(f: &Attachment, w: u32) -> u32 {
    if let Some((_, h)) = super::clips::card_size(f, w) {
        h + 8
    } else if f.content_type.starts_with("image/") {
        84
    } else {
        72
    }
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
pub(crate) fn file_hit(f: &Attachment, n: usize, right: i32) -> Hit {
    if right <= 42 {
        Hit::Download(n)
    } else if f.content_type.starts_with("image/") {
        Hit::Image(n)
    } else if f.is_voice_message {
        Hit::Listen(n)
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
    label(
        s,
        x + 36,
        y + 13,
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
        12,
        DIM,
    );
    s.with_clip(Rect::new(x + 14, y + 35, w.saturating_sub(28), 22), |s| {
        stellarr_ui::text::draw_author(s, x + 14, y + 35, &p.question, INK)
    });
    let mut at = y + HEADER as i32;
    for a in &p.answers {
        let voted = p.mine.as_ref().is_some_and(|v| v.contains(&a.id));
        if voted {
            icon(s, "tick", x + 14, at + 3, 16, LILAC)
        }
        let ratio = a.votes.min(p.voters) as f64 / p.voters.max(1) as f64;
        let percent = format!("{:.0}%", 100. * ratio);
        let right = end - width(&percent, 13) as i32;
        label(s, x + 40, at + 2, right - 4, &a.text, 14, INK);
        draw(s, right, at + 2, &percent, 13, INK);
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
    label(
        s,
        x + 14,
        at + 4,
        end,
        &format!("{count}   ·   {when}"),
        12,
        DIM,
    );
    let status = if p.ended_at.is_some() {
        tr!("Zakończono", "Ended", "Beendet")
    } else if p.mine.as_ref().is_some_and(|votes| !votes.is_empty()) {
        tr!("Zmień głos", "Change vote", "Stimme ändern")
    } else {
        tr!("Głosuj", "Vote", "Abstimmen")
    };
    let mut right = end;
    if own && p.ended_at.is_none() {
        let text = tr!("Zakończ", "End poll", "Beenden");
        draw(s, end - width(text, 12) as i32, at + 36, text, 12, BODY);
        right -= 82;
    }
    draw(
        s,
        right - width(status, 12) as i32,
        at + 36,
        status,
        12,
        BODY,
    );
}

impl ChatScene {
    pub(super) fn file_card(&self, s: &mut Surface, f: &Attachment, x: i32, y: i32, w: u32) {
        let card = Rect::new(x, y, w, file_height(f, w) - 8);
        s.rounded(card, 10, PANEL);
        s.border(card, 10, 1, LINE);
        let image = f.content_type.starts_with("image/");
        let left = if image {
            let path = f
                .preview_url
                .clone()
                .unwrap_or_else(|| format!("/assets/{}", f.id));
            self.draw_preview_image(s, &path, Rect::new(x + 6, y + 6, 64, 64), true);
            x + 80
        } else {
            s.rounded(Rect::new(x + 12, y + 11, 38, 42), 6, OVER);
            if f.is_voice_message {
                icon(s, "play", x + 21, y + 22, 20, LILAC)
            } else if f.content_type == "application/pdf" {
                draw(s, x + 20, y + 24, "PDF", 11, LILAC)
            } else {
                icon(s, "file", x + 21, y + 22, 20, LILAC)
            }
            x + 62
        };
        let end = x + w as i32;
        let name = if f.is_voice_message {
            tr!("Wiadomość głosowa", "Voice message", "Sprachnachricht")
        } else {
            &f.name
        };
        label(s, left, y + 12, end - 42, name, 14, INK);
        label(
            s,
            left,
            y + 35,
            end - 42,
            &format!("{} KB", f.size.div_ceil(1024)),
            12,
            DIM,
        );
        icon(s, "download", end - 32, y + 23, 18, DIM);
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
        let w = self.geometry.column();
        let right = self.geometry.viewport.x + self.geometry.padding() + 52 + w.min(480) as i32;
        if x >= right || x < right - w.min(480) as i32 {
            return false;
        }
        let mut at = self.row_y(i) + self.room().timeline.height(i) as i32
            - self.appearance.style.pad as i32
            - row.extra_height(w) as i32
            + 24 * i32::from(m.pinned_at.is_some());
        if let Some(p) = &m.poll {
            let h = poll_height(p) as i32;
            if (at..at + h).contains(&y) {
                let end = right - w.min(480) as i32 + w.min(420) as i32;
                if x >= end {
                    return false;
                }
                self.row_detail(
                    m.clone(),
                    channel_panel::RowTarget::CardAction(poll_hit(p, row.own(), end - x, y - at)),
                    false,
                );
                return true;
            }
            at += h;
        }
        at += row.preview_height(w) as i32;
        for (n, f) in m.attachments.iter().enumerate() {
            let h = file_height(f, w) as i32;
            if (at..at + h).contains(&y) {
                // A player's parts take their own presses; the rest of its
                // card takes none.
                if super::clips::plays(f).is_some() {
                    return true;
                }
                let hit = file_hit(f, n, right - x);
                if matches!(hit, Hit::Image(_)) {
                    return false;
                }
                self.row_detail(m.clone(), channel_panel::RowTarget::CardAction(hit), false);
                return true;
            }
            at += h;
        }
        false
    }
}
