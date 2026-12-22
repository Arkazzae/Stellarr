//! `.sound-list`: the server's sounds, one row each, in the order a call
//! shows them. A row is carried by its handle: it follows the pointer and the
//! others make room for it. Up and Down on a handle move it one place.
use super::super::frame::{Frame, Paint};
use super::super::piece::{Drawn, Piece, Said};
use super::super::sorting::Sort;
use super::*;
use crate::appearance::rows::{px, snap};
use crate::controls::{Place, State};
use std::rc::Rc;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{Face, LineBox};

pub(super) struct Line {
    pub id: String,
    pub name: String,
    pub glyph: String,
    pub length: String,
    pub playing: bool,
}
pub(super) struct List {
    pub rows: Vec<Line>,
    /// Whether they can be moved, edited and removed, or only heard.
    pub manage: bool,
    /// Editing and removing wait for something else.
    pub busy: bool,
    /// The row that is carried and where the pointer holds its top.
    pub hold: Option<(usize, i32)>,
}

/// Where a carried row is among the rows of its list, all `high`.
struct Carried {
    from: usize,
    to: usize,
    /// How far it stands from its own place.
    by: i32,
    high: i32,
}
impl Carried {
    fn new((from, top): (usize, i32), count: usize, list: i32, high: i32) -> Self {
        let last = (count as i32 - 1).max(0) * high;
        // It stays inside the list, so it can always land somewhere. A row
        // gives way once half of it is covered.
        let at = (top - list).clamp(0, last);
        Self {
            from,
            to: ((at + high / 2) / high) as usize,
            by: at - from as i32 * high,
            high,
        }
    }
    fn shift(&self, i: usize) -> i32 {
        if i == self.from {
            self.by
        } else if self.from < i && i <= self.to {
            -self.high
        } else if self.to <= i && i < self.from {
            self.high
        } else {
            0
        }
    }
}

impl ChatScene {
    /// The sound under way and where the pointer holds its row's top.
    pub(super) fn held_sound(&self) -> Option<(usize, i32)> {
        let (id, grip) = self.sheet.drag.as_ref()?.sound()?;
        let sounds = &self.sound_board()?.sounds;
        let from = sounds.iter().position(|s| s.id == id)?;
        Some((from, self.pointer?.1 - grip))
    }
    /// The carried sound and the order it would leave, unless that is the
    /// one there is.
    pub(in super::super) fn carried_order(&self, f: &Frame) -> Option<(String, Vec<String>)> {
        let hold = self.held_sound().filter(|_| self.may_manage_sounds())?;
        let mut ids = self.sound_ids();
        let id = ids.get(hold.0)?.clone();
        let of = |(_, s): &&(Rect, Sort)| matches!(s, Sort::Sound(at) if *at == id);
        let (row, _) = f.sorts.iter().find(of)?;
        let high = row.height as i32;
        let carried = Carried::new(hold, ids.len(), row.y - hold.0 as i32 * high, high);
        if carried.to == carried.from {
            return None;
        }
        let moved = ids.remove(carried.from);
        ids.insert(carried.to, moved);
        Some((id, ids))
    }
    pub(in super::super) fn sound_ids(&self) -> Vec<String> {
        let sounds = self.sound_board().map_or(&[][..], |b| &b.sounds);
        sounds.iter().map(|s| s.id.clone()).collect()
    }
    /// Shows the sounds in their new order at once and saves it.
    pub(in super::super) fn order_sounds(&mut self, id: &str, ids: Vec<String>) {
        let place = ids.iter().position(|i| i == id).map_or(0, |i| i + 1);
        let Some(board) = &mut self.sheet.board else {
            return;
        };
        let sounds = &mut Arc::make_mut(board).sounds;
        sounds.sort_by_key(|s| ids.iter().position(|id| *id == s.id));
        let name = sounds.iter().find(|s| s.id == id).map(|s| s.name.clone());
        self.sheet.told = language::filled(
            web_form!("settings.soundMoved"),
            &[
                ("name", &name.unwrap_or_default()),
                ("position", &place.to_string()),
                ("count", &ids.len().to_string()),
            ],
        );
        self.sheet.error.clear();
        self.sheet_send(Wait::Order, Op::Board(Box::new(Board::Order(ids))));
    }
    /// Up or Down on a sound's handle moves it one place.
    pub(in super::super) fn sound_step(&mut self, e: &Event) -> bool {
        let (Event::Key(key @ (Key::Up | Key::Down)), Some(Hit::Grip(Sort::Sound(id)))) =
            (e, &self.sheet.focus)
        else {
            return false;
        };
        if self.sheet.drag.is_some() || !self.may_manage_sounds() {
            return false;
        }
        let id = id.clone();
        let mut ids = self.sound_ids();
        let Some(from) = ids.iter().position(|i| *i == id) else {
            return false;
        };
        let to = match key {
            Key::Up => from.checked_sub(1),
            _ => Some(from + 1).filter(|to| *to < ids.len()),
        };
        let Some(to) = to else { return true };
        ids.swap(from, to);
        self.order_sounds(&id, ids);
        let f = self.sheet_frame();
        let grip = Hit::Grip(Sort::Sound(id));
        if let Some((r, scrolls)) = f.rect(&grip) {
            self.reach_sheet_stop(&f, r, grip, scrolls);
        }
        true
    }
}

impl Piece for List {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        // The rows fill the card up to its edge.
        let inset = if f.full { 15 } else { 19 };
        let high = if f.touch { 52 } else { 48 };
        let narrow = f.narrow();
        let (gap, right) = if narrow { (6, 6) } else { (10, 12) };
        let side = if f.touch { 44 } else { 32 };
        let count = self.rows.len();
        let carried = self
            .hold
            .map(|hold| Carried::new(hold, count, at.y, high as i32));
        let mut held = None;
        for (i, line) in self.rows.into_iter().enumerate() {
            let begin = f.paint.len();
            let row = Rect::new(
                at.x - inset,
                at.y + i as i32 * high as i32,
                at.width + 2 * inset as u32,
                high,
            );
            // What is in it stands round the middle of what the line over it
            // leaves, which is half a pixel lower, and between two pixels.
            let middle = f.rest + px(high as i32 + i32::from(i > 0)) / 2;
            let of = Rc::new(Of {
                id: line.id.clone(),
                row,
                middle,
                away: carried.as_ref().map(|c| (c.shift(i), c.from == i)),
            });
            let part = |w: u32, h: u32, x: i32| {
                Rect::new(x, row.y + snap(middle - px(h as i32) / 2), w, h)
            };
            let mut x = row.x + if self.manage { 7 } else { 11 };
            let mut parts: Vec<(Rect, Hit, Box<dyn Drawn>)> = vec![];
            if self.manage {
                let (w, h) = if f.touch { (32, 44) } else { (16, 32) };
                let r = part(w, h, x);
                let grip = Grip {
                    of: of.clone(),
                    name: line.name.clone(),
                    always: f.touch,
                };
                let hit = Hit::Grip(Sort::Sound(line.id.clone()));
                parts.push((r, hit, Box::new(grip)));
                x += r.width as i32 + gap;
            }
            let tool = |icon, form, danger, shown| Tool {
                of: of.clone(),
                icon,
                name: language::filled(form, &[("name", &line.name)]),
                detail: String::new(),
                danger,
                lit: false,
                shown,
                off: false,
            };
            let play = if line.playing {
                tool("stop", web_form!("settings.stopSound"), false, true)
            } else {
                tool("play", web_form!("settings.playSound"), false, true)
            };
            let play = Tool {
                detail: line.length.clone(),
                lit: line.playing,
                ..play
            };
            let hit = Hit::Act(Act::PlaySound(line.id.clone()));
            parts.push((part(side, side, x), hit, Box::new(play)));
            let start = x + side as i32 + gap;
            let mut end = row.x + row.width as i32 - (right - 1);
            if self.manage {
                let tools = [
                    (
                        tool("edit", web_form!("settings.editSound"), false, f.touch),
                        Act::EditSound(line.id.clone()),
                    ),
                    (
                        tool("trash", web_form!("settings.deleteSound"), true, f.touch),
                        Act::RemoveSound(line.id.clone(), line.name.clone()),
                    ),
                ];
                end -= 2 * side as i32 + 2;
                for (n, (tool, act)) in tools.into_iter().enumerate() {
                    let r = part(side, side, end + n as i32 * (side as i32 + 2));
                    let off = self.busy;
                    parts.push((r, Hit::Act(act), Box::new(Tool { off, ..tool })));
                }
                end -= gap + if narrow { 2 } else { 8 };
            }
            f.sorts.push((row, Sort::Sound(line.id.clone())));
            let body = Body {
                of,
                line,
                first: i == 0,
                gap,
                span: (start, end),
            };
            f.paint.push(Paint::Own(row, Box::new(body)));
            for (r, hit, part) in parts {
                f.targets.push((r, hit, true));
                f.paint.push(Paint::Own(r, part));
            }
            if carried.as_ref().is_some_and(|c| c.from == i) {
                held = Some(begin..f.paint.len());
            }
        }
        // The carried row lies over the others.
        if let Some(row) = held {
            f.paint[row.start..].rotate_left(row.len());
        }
        count as u32 * high
    }
    fn ruled(&self) -> bool {
        false
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let line = |l: &Line| {
            let playing = if l.playing { " (gra)" } else { "" };
            format!("{} {} | {}{playing}", l.glyph, l.name, l.length)
        };
        self.rows.iter().map(line).collect::<Vec<_>>().join("\n")
    }
}

/// What every part of a row knows of it.
struct Of {
    id: String,
    row: Rect,
    /// The middle of what is in it, from its top in 64ths of a pixel.
    middle: i32,
    /// While a row is carried: how far this one stands from its place, and
    /// whether it is the one.
    away: Option<(i32, bool)>,
}
impl Of {
    /// The line of text in `face` in the middle of the row, whose top is at
    /// `y` now and which is `leading` hundredths of the letters' size tall.
    fn line(&self, y: i32, face: Face, leading: u32) -> LineBox {
        let line = leading * face.size();
        face.line_below(line, y, self.middle * 25 / 16 - line as i32 / 2)
    }
    /// `r` where the row is now. The rows that make room slide there.
    fn moved(&self, s: &mut Surface, r: Rect) -> Rect {
        let by = match self.away {
            None => 0,
            Some((by, true)) => by,
            Some((by, false)) => s
                .ease("sheet.sound.away", &self.id, by as f32, FAST)
                .round() as i32,
        };
        Rect::new(r.x, r.y + by, r.width, r.height)
    }
    fn held(&self) -> bool {
        self.away.is_some_and(|a| a.1)
    }
    fn strays(&self) -> i32 {
        self.away.map_or(0, |(by, _)| by.abs())
    }
    /// Whether the pointer is on the row. None answers it while one is
    /// carried.
    fn lit(&self, c: &ChatScene) -> bool {
        self.away.is_none() && c.sheet_points_at(self.row)
    }
    /// Whether the keyboard is on something in the row.
    fn keyed(&self, c: &ChatScene) -> bool {
        c.keyed(match &c.sheet.focus {
            Some(Hit::Grip(Sort::Sound(id))) => *id == self.id,
            Some(Hit::Act(Act::PlaySound(id) | Act::EditSound(id) | Act::RemoveSound(id, _))) => {
                *id == self.id
            }
            _ => false,
        })
    }
}
/// `.sound-row` with its symbol, name and length.
struct Body {
    of: Rc<Of>,
    line: Line,
    first: bool,
    gap: i32,
    /// Where the symbol starts and the length ends.
    span: (i32, i32),
}
const NAME: Face = Face::regular(14);
const LENGTH: Face = Face::regular(12).tabular();
impl Drawn for Body {
    fn strays(&self) -> i32 {
        self.of.strays()
    }
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let r = self.of.moved(s, r);
        let tones = &c.appearance.tones;
        if self.of.held() {
            s.shadow(r, 0, 4, 14, tones.elev_pop);
            s.fill(r, OVER);
        } else {
            let wash = tones.surface_hover;
            let rest = Color::rgba(wash.r, wash.g, wash.b, 0);
            let wash = if self.of.lit(c) { wash } else { rest };
            let wash = s.ease("sheet.sound.row", &self.of.id, wash, FAST);
            // The first row keeps to the corners of its card.
            let under = if self.first { 20 } else { 0 };
            let shape = Rect::new(r.x, r.y, r.width, r.height + under);
            s.with_clip(r, |s| {
                s.rounded(shape, if self.first { 13 } else { 0 }, wash)
            });
        }
        if !self.first {
            s.border_start(Rect::new(r.x, r.y, r.width, 1), tones.line_subtle);
        }
        let (start, end) = self.span;
        let glyph = &self.line.glyph;
        let x = start + (24 - width(glyph, 18) as i32) / 2;
        let face = Face::regular(18);
        face.draw(s, x, self.of.line(r.y, face, 100), glyph, INK);
        let ink = if self.line.playing { LILAC } else { INK };
        let long = LENGTH.width(&self.line.length) as i32;
        let x = start + 24 + self.gap;
        let room = (end - long - self.gap - x).max(0) as u32;
        let name = crate::shell::ellipsize_face(&self.line.name, NAME, room);
        NAME.draw(s, x, self.of.line(r.y, NAME, 160), &name, ink);
        let y = self.of.line(r.y, LENGTH, 160);
        LENGTH.draw(s, end - long, y, &self.line.length, DIM);
    }
    fn said(&self) -> Said {
        Said {
            name: self.line.name.clone(),
            detail: self.line.length.clone(),
            ..Said::default()
        }
    }
}
/// `.sound-grip`: there while its row is pointed at or it has the keyboard,
/// and always under a finger.
struct Grip {
    of: Rc<Of>,
    name: String,
    always: bool,
}
impl Drawn for Grip {
    fn strays(&self) -> i32 {
        self.of.strays()
    }
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let r = self.of.moved(s, r);
        let shown = self.always || at.focus || self.of.held() || self.of.lit(c);
        let seen = if shown { 1. } else { 0. };
        let seen = s.ease("sheet.sound.grip", &self.of.id, seen, FAST);
        if seen > 0. {
            let (x, y) = (r.width as i32 - 16, r.height as i32 - 16);
            s.group(Pose::faded(seen), r, |s| {
                icon(s, "grip", r.x + x / 2, r.y + y / 2, 16, DIM)
            });
        }
        if at.focus {
            c.kit(Place::Sheet, CARD).ring(s, r, 4);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: language::filled(web_form!("settings.moveSound"), &[("name", &self.name)]),
            detail: web!("settings.moveSoundHint").into(),
            ..Said::default()
        }
    }
}
/// `.sound-act`: a round button of a row.
struct Tool {
    of: Rc<Of>,
    icon: &'static str,
    name: String,
    detail: String,
    danger: bool,
    /// Its sound is playing.
    lit: bool,
    /// Whether it is there when its row is not pointed at.
    shown: bool,
    off: bool,
}
impl Drawn for Tool {
    fn strays(&self) -> i32 {
        self.of.strays()
    }
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        if !(self.shown || self.of.lit(c) || self.of.keyed(c)) {
            return;
        }
        let r = self.of.moved(s, r);
        let hot = at.hot && !self.off && self.of.away.is_none();
        let danger = c.appearance.tones.danger_soft;
        let over = c.appearance.colors[10];
        let (back, ink) = match (self.danger, hot) {
            (true, true) => (danger, RED),
            (true, false) => (Color::rgba(danger.r, danger.g, danger.b, 0), BODY),
            (false, true) => (over, INK),
            (false, false) => (Color::rgba(over.r, over.g, over.b, 0), BODY),
        };
        let ink = if self.lit { LILAC } else { ink };
        let key = (self.icon, &self.of.id);
        let back = s.ease("sheet.sound.act", key, back, FAST);
        let ink = s.ease("sheet.sound.act.ink", key, ink, FAST);
        let pose = Pose::faded(if self.off { 0.45 } else { 1. });
        s.group(pose, r, |s| {
            s.rounded(r, r.width / 2, back);
            let inset = (r.width as i32 - 16) / 2;
            icon(s, self.icon, r.x + inset, r.y + inset, 16, ink);
        });
        if at.focus {
            c.kit(Place::Sheet, CARD).ring(s, r, r.width / 2);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: self.name.clone(),
            detail: self.detail.clone(),
            off: self.off,
            ..Said::default()
        }
    }
}
