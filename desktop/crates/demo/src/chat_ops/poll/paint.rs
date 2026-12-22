//! How a poll looks, after `PollCard.module.css`, and what a reader is told
//! of it.
use super::*;
use crate::lines::words;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Calm, Timing};

/// `--av-xs`, each face 6 px over the one before it.
const FACE: u32 = 24;
const STEP: i32 = 18;
/// How a bar grows to a new share; at once for who asks for less motion.
const GROW: Timing = BASE.calm(Calm::None);

/// Who chose an answer, laid out under it: the faces, then the words in
/// lines of runs, bold for the names.
pub(super) struct Tip<'a> {
    rect: Rect,
    faces: Vec<&'a Person>,
    x: i32,
    top: i32,
    lines: Vec<Vec<(String, bool)>>,
}

fn run_face(name: bool) -> Face {
    if name { ACTION } else { SMALL }
}
/// Breaks words into lines at most `limit` wide, keeping each run's face.
fn flow(runs: &[(String, bool)], limit: u32) -> (Vec<Vec<(String, bool)>>, u32) {
    let mut lines: Vec<Vec<(String, bool)>> = vec![vec![]];
    let (mut x, mut widest) = (0, 0);
    for (text, name) in runs {
        let face = run_face(*name);
        let parts = text.split_whitespace();
        for (part, word) in parts.flat_map(|word| words(word).enumerate()) {
            let space = if x > 0 && part == 0 { " " } else { "" };
            let piece = format!("{space}{word}");
            let mut w = face.width(&piece);
            let mut piece = piece;
            if x > 0 && x + w > limit {
                lines.push(vec![]);
                x = 0;
                piece = word.into();
                w = face.width(word);
            }
            x += w;
            widest = widest.max(x);
            let line = lines.last_mut().unwrap();
            match line.last_mut().filter(|(_, bold)| bold == name) {
                Some((run, _)) => run.push_str(&piece),
                None => line.push((piece, *name)),
            }
        }
    }
    (lines, widest)
}

impl Tip<'_> {
    pub(super) fn words(&self) -> String {
        let line = |line: &Vec<(String, bool)>| -> String {
            line.iter().map(|(text, _)| text.as_str()).collect()
        };
        self.lines.iter().map(line).collect::<Vec<_>>().join(" ")
    }
}

impl Row {
    /// The names under the answer pointed at. It hangs 2 px below its row
    /// and over whatever follows.
    pub(super) fn poll_tip(&self, at: &Place, part: Part) -> Option<Tip<'_>> {
        let a = self.poll_voters_of(part)?;
        let Part::Answer(n) = part else { return None };
        let (p, c) = self.poll_state()?;
        let l = layout(p, c, at.w);
        let list = c.lists.iter().find(|(id, _)| *id == a.id);
        let (faces, runs) = match list {
            Some((_, List::Known { votes, voters })) => {
                let named: Vec<_> = voters.iter().take(NAMED).collect();
                let names: Vec<_> = named.iter().map(|v| v.display_name.as_str()).collect();
                let mut runs = vec![(names.join(", "), true)];
                let others = votes.saturating_sub(named.len() as u32);
                if others > 0 {
                    runs.push((others_words(others.into()), false));
                }
                (named, runs)
            }
            _ => (vec![], vec![(web!("poll.voters.loading").into(), false)]),
        };
        let row = &l.answers[usize::from(n)];
        let lead = if faces.is_empty() {
            0
        } else {
            FACE + STEP as u32 * (faces.len() as u32 - 1) + 8
        };
        // Its border, and 8 and 10 px of padding.
        let most = (l
            .card
            .width
            .saturating_sub(2 * (1 + PAD_X) as u32 + INSET as u32))
        .saturating_sub(20 + lead);
        let (lines, wide) = flow(&runs, most);
        let words = 20 * lines.len() as u32;
        let inside = if faces.is_empty() {
            words
        } else {
            words.max(FACE)
        };
        let rect = Rect::new(
            at.x + 1 + PAD_X + INSET,
            at.y + row.wash.y + row.wash.height as i32 + 2,
            20 + lead + wide.min(most),
            inside + 16,
        );
        Some(Tip {
            rect,
            faces,
            x: rect.x + 9 + lead as i32,
            top: rect.y + 8 + (inside as i32 - words as i32) / 2,
            lines,
        })
    }
    /// The answer whose voters show in a card drawn at `at`.
    fn poll_shown(&self, at: &Place) -> Option<Part> {
        let (x, y) = at.pointer.unwrap_or((i32::MIN, 0));
        let hot = (self.poll_parts((at.x, at.y), at.w).into_iter())
            .find(|(_, r)| r.contains(x, y))
            .map(|(part, _)| part);
        [hot, at.focus]
            .into_iter()
            .flatten()
            .find(|&part| self.poll_voters_of(part).is_some())
    }
}

impl ChatScene {
    /// Draws the card of the poll `row` holds; nothing without one.
    pub(crate) fn paint_poll(&self, s: &mut Surface, row: &Row, at: &Place) {
        let (Some((p, c)), Some(m)) = (row.poll_state(), row.wire()) else {
            return;
        };
        let l = layout(p, c, at.w);
        let tones = &self.appearance.tones;
        let (x0, y0) = (at.x, at.y);
        let on = |r: Rect| moved(r, x0, y0);
        let hot = |r: Rect| at.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let vote = c.view(p) == View::Vote;
        let left = x0 + 1 + PAD_X;

        let card = on(l.card);
        s.rounded(card, 10, PANEL);
        s.border(card, 10, 1, tones.line_subtle);
        icon(s, "chart", left, y0 + px(l.kind + 180), 14, DIM);
        let y = line_at(KIND, y0, l.kind, 1760);
        KIND.draw(s, left + 20, y, &kind_words(p, c).to_uppercase(), DIM);
        for (n, line) in l.question.iter().enumerate() {
            let y = line_at(QUESTION, y0, l.question_top + 2025 * n as u32, 2025);
            QUESTION.draw(s, left, y, line, INK);
        }

        for (n, (row, a)) in l.answers.iter().zip(&p.answers).enumerate() {
            let own = mine(p).contains(&a.id);
            let win = !vote && closed(p, c.now) && leading(p, a);
            let wash = on(row.wash);
            let focused = at.focus == Some(Part::Answer(n as u8));
            if hot(wash) && !(vote && c.busy) || focused && !vote {
                s.rounded(wash, 8, tones.surface_hover);
            }
            if focused {
                self.rail_ring(s, wash, 8, 2, false);
            }
            let mark = on(row.mark);
            if vote {
                self.poll_mark(s, mark, p.multiple, c.picked.contains(&a.id));
            } else if own {
                icon(s, "check", mark.x, mark.y, MARK, LILAC);
            }
            if let (Some(r), Some(e)) = (row.emoji.map(on), a.emoji.as_deref()) {
                if transcript::custom_code(e).is_some() {
                    images::draw_emoji(s, &self.images.emoji, e, r);
                } else {
                    draw(s, r.x, LineBox::centred_in(16, 1600, r.y, 16), e, 16, INK);
                }
            }
            let face = if win { WINNER } else { WORDS };
            for (k, line) in row.lines.iter().enumerate() {
                let y = line_at(face, y0, row.top + 2240 * k as u32, 2240);
                face.draw(s, x0 + row.x, y, line, INK);
            }
            if let Some((text, top, track)) = &row.result {
                let end = left + (l.card.width as i32 - 2 * (1 + PAD_X));
                let x = end - SHARE.width(text) as i32;
                let tone = if own || win { INK } else { BODY };
                SHARE.draw(s, x, line_at(SHARE, y0, *top, 2080), text, tone);
                let track = on(*track);
                s.rounded(track, 3, OVER);
                let part = share(a.votes, p.voters).min(100) as f32;
                let part = s.ease("poll.bar", (at.thread, &m.id, a.id), part, GROW);
                let width = (track.width as f32 * part / 100.).round() as u32;
                if width > 0 {
                    let bar = Rect::new(track.x, track.y, width, TRACK);
                    let tone = if own || win { BRAND } else { tones.line_strong };
                    s.with_clip(track, |s| s.rounded(bar, 3, tone));
                }
            }
        }

        for (text, x, top) in [&l.count, &l.when] {
            FOOT.draw(s, x0 + x, line_at(FOOT, y0, *top, 1920), text, DIM);
        }
        // Its opacity is 0.7.
        s.rounded(on(l.dot), 1, shell::fade(self.rail_tone(DIM), 178));
        for b in &l.buttons {
            self.poll_button(s, b, on(b.rect), hot(on(b.rect)));
            if at.focus == Some(b.part) {
                self.rail_ring(s, on(b.rect), 6, 2, false);
            }
        }
        for (n, line) in l.problem.iter().enumerate() {
            let y = line_at(SMALL, y0, l.problem_top + 2000 * n as u32, 2000);
            SMALL.draw(s, left, y, line, RED);
        }
    }
    /// `.mark`: a ring to pick one answer, a box to pick several.
    fn poll_mark(&self, s: &mut Surface, r: Rect, several: bool, on: bool) {
        let radius = if several { 5 } else { MARK / 2 };
        if !on {
            return s.border(r, radius, 1, self.appearance.tones.line_strong);
        }
        s.rounded(r, radius, BRAND);
        if several {
            icon(s, "check", r.x + 3, r.y + 3, 12, ON_BRAND);
        } else {
            s.rounded(Rect::new(r.x + 6, r.y + 6, 6, 6), 3, ON_BRAND);
        }
    }
    /// `.action`, on the accent for the vote; at half opacity while it
    /// cannot be pressed.
    fn poll_button(&self, s: &mut Surface, b: &Button, r: Rect, hot: bool) {
        let tones = &self.appearance.tones;
        let hot = hot && b.on;
        let primary = b.part == Part::Vote;
        let (fill, ink) = match (primary, hot) {
            (true, true) => (Some(tones.accent_hover), ON_BRAND),
            (true, false) => (Some(self.rail_tone(BRAND)), ON_BRAND),
            (false, true) => (Some(tones.surface_hover), INK),
            (false, false) => (None, BODY),
        };
        let half = |c: Color| shell::mix(self.rail_tone(PANEL), c, 128);
        let (fill, ink) = if b.on {
            (fill, ink)
        } else {
            (fill.map(half), half(self.rail_tone(ink)))
        };
        if let Some(fill) = fill {
            s.rounded(r, 6, fill);
        }
        let y = ACTION.line_in(2000, r.y, r.height);
        ACTION.draw(s, r.x + 10, y, b.label, ink);
    }
    /// Draws who chose the answer pointed at. It hangs over the rows below,
    /// so it is drawn after all of them.
    pub(crate) fn paint_poll_tip(&self, s: &mut Surface, row: &Row, at: &Place) {
        let Some(tip) = row
            .poll_shown(at)
            .filter(|_| !self.polls.away)
            .and_then(|part| row.poll_tip(at, part))
        else {
            return;
        };
        let tones = &self.appearance.tones;
        self.rail_pop_shadow(s, tip.rect, 9, 255);
        s.rounded(tip.rect, 9, tones.surface_pop);
        s.border(tip.rect, 9, 1, tones.line_subtle);
        let y = tip.rect.y + (tip.rect.height as i32 - FACE as i32) / 2;
        for (n, person) in tip.faces.iter().enumerate() {
            let x = tip.rect.x + 9 + STEP * n as i32;
            s.rounded(
                Rect::new(x - 2, y - 2, FACE + 4, FACE + 4),
                FACE / 2 + 2,
                tones.surface_pop,
            );
            view::avatar(self, s, x, y, FACE, &person.id, None);
        }
        for (n, line) in tip.lines.iter().enumerate() {
            let mut x = tip.x;
            let y = SMALL.line_in(2000, tip.top + 20 * n as i32, 20);
            for (text, name) in line {
                let face = run_face(*name);
                face.draw(s, x, y, text, if *name { INK } else { BODY });
                x += face.width(text) as i32;
            }
        }
    }
    /// The channel's cards' tips, over every row.
    pub(crate) fn paint_poll_tips(&self, s: &mut Surface) {
        if let Some(spot) = self.poll_pointed().filter(|spot| !spot.thread) {
            let at = self.poll_place(spot.row);
            self.paint_poll_tip(s, &self.room().messages[spot.row], &at);
        }
    }
    /// Draws row `row`'s card inside `area`: in the channel with the pointer
    /// and the keyboard on it, in the thread under the pointer alone.
    pub(crate) fn draw_poll(
        &self,
        s: &mut Surface,
        row: &Row,
        channel_index: Option<usize>,
        area: Rect,
    ) {
        let at = match channel_index {
            Some(i) => self.poll_place(i),
            None => self.thread_poll_place(row, area),
        };
        self.paint_poll(s, row, &at)
    }
}
