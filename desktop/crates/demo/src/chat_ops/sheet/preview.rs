//! The web's live preview at the top of a channel's or section's overview:
//! a slice of the rail with the row being edited, beside the room's header
//! for a channel or what the section holds. It follows the draft before it
//! is saved.
use super::frame::mix;
use super::*;
use stellarr_client::chat_ops::admin::Room;
use stellarr_ui::text::{Face, centred};

/// How many of a group's channels the slice draws on each side of the one
/// it shows.
const NEIGHBOURS: usize = 2;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Line {
    /// A caption; `on` for the section being edited, `dim` for a neighbour.
    Caption(String, Shade),
    Row(bool, String, Shade),
    Empty(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shade {
    Plain,
    On,
    Dim,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Preview {
    pub rail: Vec<Line>,
    /// The room beside the slice: voice or text, the name and the topic.
    pub room: Option<(bool, String, String)>,
    /// What a section holds, said beside its slice.
    pub side: Option<(String, String)>,
}
/// The rail's groups in its order: channels outside sections by kind, then
/// each section with its text channels before its voice ones.
fn groups(c: &Context) -> Vec<(String, Option<String>, Vec<&Room>)> {
    let loose = |voice: bool| -> Vec<&Room> {
        c.menu
            .channels
            .iter()
            .filter(|r| r.section_id.is_none() && (r.kind == "voice") == voice)
            .collect()
    };
    let mut out = vec![
        (web!("shell.textChannels").to_owned(), None, loose(false)),
        (web!("shell.voiceChannels").to_owned(), None, loose(true)),
    ];
    for x in &c.menu.sections {
        let mut rows: Vec<&Room> = c
            .menu
            .channels
            .iter()
            .filter(|r| r.section_id.as_deref() == Some(x.id.as_str()))
            .collect();
        rows.sort_by_key(|r| r.kind == "voice");
        out.push((x.name.clone(), Some(x.id.clone()), rows));
    }
    out
}
fn voice(r: &Room) -> bool {
    r.kind == "voice"
}

impl ChatScene {
    /// The channel's row among its neighbours and its room's header, with
    /// the name and topic as typed.
    pub(super) fn channel_preview(&self, c: &Context, id: &str) -> Option<Preview> {
        let room = c.menu.channels.iter().find(|r| r.id == id)?;
        let f = &self.sheet.form;
        let name = if f.value(0).is_empty() {
            room.name.clone()
        } else {
            f.value(0).to_owned()
        };
        let groups = groups(c);
        let at = groups.iter().position(|g| g.2.iter().any(|r| r.id == id))?;
        let (caption, _, rows) = &groups[at];
        let mut rail = vec![Line::Caption(caption.clone(), Shade::Plain)];
        let i = rows.iter().position(|r| r.id == id).unwrap_or(0);
        for r in &rows[i.saturating_sub(NEIGHBOURS)..(i + NEIGHBOURS + 1).min(rows.len())] {
            rail.push(if r.id == id {
                Line::Row(voice(room), name.clone(), Shade::On)
            } else {
                Line::Row(voice(r), r.name.clone(), Shade::Plain)
            });
        }
        if let Some((caption, _, rows)) = groups[at + 1..].iter().find(|g| !g.2.is_empty()) {
            rail.push(Line::Caption(caption.clone(), Shade::Dim));
            rail.push(Line::Row(voice(rows[0]), rows[0].name.clone(), Shade::Dim));
        }
        let topic = if voice(room) {
            String::new()
        } else {
            f.value(1).to_owned()
        };
        Some(Preview {
            rail,
            room: Some((voice(room), name, topic)),
            side: None,
        })
    }
    /// The section's caption among its neighbours, with its channels.
    pub(super) fn section_preview(&self, c: &Context, id: &str) -> Option<Preview> {
        let groups = groups(c);
        let at = groups.iter().position(|g| g.1.as_deref() == Some(id))?;
        let f = &self.sheet.form;
        let name = if f.value(0).is_empty() {
            groups[at].0.clone()
        } else {
            f.value(0).to_owned()
        };
        let mut rail = vec![];
        if let Some((caption, _, rows)) = groups[..at].iter().rev().find(|g| !g.2.is_empty()) {
            rail.push(Line::Caption(caption.clone(), Shade::Dim));
            let last = rows[rows.len() - 1];
            rail.push(Line::Row(voice(last), last.name.clone(), Shade::Dim));
        }
        rail.push(Line::Caption(name, Shade::On));
        let rows = &groups[at].2;
        if rows.is_empty() {
            rail.push(Line::Empty(web!("section.emptyYet").into()));
        }
        for r in rows {
            rail.push(Line::Row(voice(r), r.name.clone(), Shade::Plain));
        }
        if let Some((caption, _, rows)) = groups[at + 1..].iter().find(|g| !g.2.is_empty()) {
            rail.push(Line::Caption(caption.clone(), Shade::Dim));
            rail.push(Line::Row(voice(rows[0]), rows[0].name.clone(), Shade::Dim));
        }
        let count = language::counted(
            rows.len() as u32,
            ["kanał", "kanały", "kanałów"],
            ["channel", "channels"],
            ["Kanal", "Kanäle"],
        );
        Some(Preview {
            rail,
            room: None,
            side: Some((count, web!("section.previewDetail").into())),
        })
    }
}

/// The preview's height for a width: the slice's lines or the room, which
/// ever is taller.
pub(super) fn height(p: &Preview) -> u32 {
    let lines: u32 = p
        .rail
        .iter()
        .enumerate()
        .map(|(i, l)| match l {
            Line::Caption(..) if i > 0 => 26 + 12,
            Line::Caption(..) => 26,
            _ => 30,
        })
        .sum();
    (lines + 24).max(if p.room.is_some() { 140 } else { 110 })
}

/// Draws the preview in `r`: the slice on the left, the room or what the
/// section holds on the right. Narrow, the slice takes half.
pub(super) fn draw_preview(s: &mut Surface, r: Rect, p: &Preview, c: &[Color; 16]) {
    use stellarr_ui::icons::draw as icon;
    s.rounded(r, 14, CARD);
    let rail_w = if p.side.is_some() { 300 } else { 236 }.min(r.width / 2);
    let rail = Rect::new(r.x, r.y, rail_w, r.height);
    s.with_clip(r, |s| {
        s.rounded(rail, 14, SHEET);
        s.fill(
            Rect::new(rail.x + rail.width as i32 - 1, rail.y, 1, rail.height),
            LINE,
        );
        let mut y = r.y + 12;
        let x = rail.x + 8;
        let w = rail_w.saturating_sub(16);
        for (i, line) in p.rail.iter().enumerate() {
            match line {
                Line::Caption(text, shade) => {
                    if i > 0 {
                        y += 12;
                    }
                    let color = match shade {
                        Shade::On => INK,
                        Shade::Dim => mix(DIM, SHEET, 45),
                        Shade::Plain => DIM,
                    };
                    // The rail's `.group-caption`: 11/600, 0.08 em apart.
                    s.with_clip(Rect::new(x, y, w, 26), |s| {
                        Face::new(11, 600).tracking(80).draw(
                            s,
                            x + 8,
                            y + centred(11, 26),
                            &text.to_uppercase(),
                            color,
                        )
                    });
                    y += 26;
                }
                Line::Row(voice, name, shade) => {
                    let row = Rect::new(x, y, w, 28);
                    if *shade == Shade::On {
                        s.rounded(row, 6, CARD);
                    }
                    let (mark, text) = match shade {
                        Shade::On => (DIM, INK),
                        Shade::Dim => (mix(DIM, SHEET, 45), mix(BODY, SHEET, 45)),
                        Shade::Plain => (DIM, BODY),
                    };
                    if *voice {
                        icon(s, "speaker", row.x + 8, row.y + 6, 14, mark);
                    } else {
                        draw(s, row.x + 10, row.y + 6, "#", 13, mark);
                    }
                    s.with_clip(
                        Rect::new(row.x + 30, row.y, row.width.saturating_sub(34), 28),
                        |s| draw(s, row.x + 30, row.y + 6, name, 13, text),
                    );
                    y += 30;
                }
                Line::Empty(text) => {
                    s.with_clip(Rect::new(x, y, w, 28), |s| {
                        draw(s, x + 10, y + 6, text, 13, DIM)
                    });
                    y += 30;
                }
            }
        }
        let right = Rect::new(
            rail.x + rail_w as i32,
            r.y,
            r.width.saturating_sub(rail_w),
            r.height,
        );
        if let Some((voice, name, topic)) = &p.room {
            s.fill(Rect::new(right.x, right.y + 52, right.width, 1), LINE);
            let mut x = right.x + 20;
            if *voice {
                icon(s, "speaker", x, right.y + 17, 18, DIM);
            } else {
                icon(s, "hash2", x, right.y + 17, 18, DIM);
            }
            x += 30;
            // Centred over the rule, the last of the 52 px.
            let head = Face::new(16, 550);
            let nw = head.width(name).min(right.width.saturating_sub(60));
            s.with_clip(Rect::new(x, right.y, nw, 52), |s| {
                head.draw(s, x, right.y + centred(16, 51), name, INK)
            });
            x += nw as i32 + 12;
            let end = right.x + right.width as i32 - 20;
            if !topic.is_empty() && x + 24 < end {
                s.fill(Rect::new(x, right.y + 16, 1, 20), LINE);
                s.with_clip(Rect::new(x + 12, right.y, (end - x - 12) as u32, 52), |s| {
                    draw(s, x + 12, right.y + centred(13, 51), topic, 13, DIM)
                });
            }
            let lines = [62, 84, 48];
            for (i, pct) in lines.into_iter().enumerate() {
                let lw = right.width.saturating_sub(40) * pct / 100;
                s.rounded(
                    Rect::new(right.x + 20, right.y + 70 + i as i32 * 21, lw, 9),
                    5,
                    mix(c[3], c[0], 50),
                );
            }
        }
        if let Some((count, detail)) = &p.side {
            let x = right.x + 28;
            let w = right.width.saturating_sub(56);
            let lines = wrap(detail, 13, w.max(1)).count() as i32;
            // `.pv-side`: 24 px, a gap of 6, then lines of 18.85.
            let mut y = right.y + (right.height as i32 - 29 - lines * 19) / 2;
            Face::new(15, 600).draw(s, x, y + 2, count, INK);
            y += 31;
            for line in wrap(detail, 13, w.max(1)) {
                draw(s, x, y, line, 13, DIM);
                y += 19;
            }
        }
    });
    s.border(r, 14, 1, LINE);
}
