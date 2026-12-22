//! The people a name being typed may mean, over the field it is typed in:
//! the web's `MentionList` with `matchMentions`. The keys stay in the field,
//! and the pointer marks a row without choosing it.
use super::*;
use stellarr_ui::motion::{Keyframes, Pose, STANDARD};
use stellarr_ui::text::{centred, centred_in};

/// `.mention-suggestions`: 6 px of room inside its edge, rows of 44 px and
/// at most 300 px of them in sight.
const ROW: i32 = 44;
const PAD: i32 = 6;
const HIGH: u32 = 300;
const WIDE: u32 = 390;
const MOST: usize = 8;
/// What the web's scrollbar takes from the rows.
const BAR: u32 = 8;

/// `gifPanelIn`: up over 6 px while it fades in.
pub(crate) const RISE: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
);

/// One row: a person, or a group with no id.
pub(super) struct Candidate {
    pub id: String,
    /// What is written after the "@".
    pub word: String,
    /// The person's name, or what calling on the group does.
    pub name: String,
}

/// Groups whose word, in either language, starts with the query come first,
/// then usernames that start with it, then names that hold it.
pub(super) fn matching<'a>(
    members: impl Iterator<Item = &'a Member> + Clone,
    query: &str,
    groups: bool,
) -> Vec<Candidate> {
    let mut found = Vec::new();
    for (en, pl, name) in super::groups() {
        if groups && (en.starts_with(query) || pl.starts_with(query)) {
            let word = if language::current() == language::Locale::Pl {
                pl
            } else {
                en
            };
            found.push(Candidate {
                id: String::new(),
                word: word.into(),
                name: name.into(),
            });
        }
    }
    let starts = |m: &&Member| m.key.starts_with(query);
    let holds = |m: &&Member| !m.key.starts_with(query) && m.display.contains(query);
    let people = members.clone().filter(starts).chain(members.filter(holds));
    found.extend(people.take(MOST - found.len()).map(|m| Candidate {
        id: m.id.clone(),
        word: m.username.clone(),
        name: m.name.clone(),
    }));
    found
}

#[derive(Default)]
pub(super) struct People {
    pub found: Vec<Candidate>,
    pub selected: usize,
    pub pressed: Option<usize>,
    scroll: i32,
}
impl People {
    /// The list over the box `over` in a window `width` wide. A window too
    /// low for it keeps the list's top in sight, and its rows scroll.
    pub fn card(&self, over: Rect, width: u32) -> Rect {
        let bottom = over.y - 7;
        let high = (self.found.len() as u32 * ROW as u32 + 2 * PAD as u32 + 2)
            .min(HIGH)
            .min((bottom - 4).max(ROW + 2 * PAD + 2) as u32);
        let wide = width.saturating_sub(40).min(WIDE);
        Rect::new(over.x + 1, bottom - high as i32, wide, high)
    }
    /// How far the rows scroll in `card`.
    fn max(&self, card: Rect) -> i32 {
        (self.found.len() as i32 * ROW + 2 * PAD - inside(card).height as i32).max(0)
    }
    fn row(&self, card: Rect, i: usize) -> Rect {
        let v = inside(card);
        let bar = if self.max(card) > 0 { BAR } else { 0 };
        Rect::new(
            v.x + PAD,
            v.y + PAD + i as i32 * ROW - self.scroll,
            v.width.saturating_sub(2 * PAD as u32 + bar),
            ROW as u32,
        )
    }
    pub fn at(&self, card: Rect, (x, y): (i32, i32)) -> Option<usize> {
        inside(card)
            .contains(x, y)
            .then(|| (0..self.found.len()).find(|&i| self.row(card, i).contains(x, y)))
            .flatten()
    }
    /// Every row's words, and where it is while it is in sight.
    pub fn spoken(&self, card: Rect) -> Vec<(Option<Rect>, String)> {
        let row = |(i, one): (usize, &Candidate)| {
            let at = self.row(card, i).intersection(inside(card));
            let words = if one.id.is_empty() {
                format!("@{} {}", one.word, one.name)
            } else {
                format!("{} @{}", one.name, one.word)
            };
            (at, words)
        };
        self.found.iter().enumerate().map(row).collect()
    }
    pub fn scroll_by(&mut self, card: Rect, delta: i64) {
        let max = self.max(card);
        self.scroll = (i64::from(self.scroll).saturating_add(delta)).clamp(0, max.into()) as i32;
    }
    /// The next row or the one before, round the ends. The row chosen by the
    /// keys always comes into sight.
    pub fn step(&mut self, card: Rect, down: bool) {
        let n = self.found.len();
        self.selected = (self.selected + if down { 1 } else { n - 1 }) % n;
        let top = self.selected as i32 * ROW;
        let low = top + ROW + 2 * PAD - inside(card).height as i32;
        self.scroll = self.scroll.min(top).max(low).clamp(0, self.max(card));
    }
    pub fn paint(
        &self,
        s: &mut Surface,
        tones: &crate::appearance::Tones,
        card: Rect,
        pointer: Option<(i32, i32)>,
    ) {
        let hover = pointer.and_then(|at| self.at(card, at));
        let pose = s.play("people.in", (), &RISE);
        s.group(pose, card, |s| {
            floating(s, tones, card);
            s.with_clip(inside(card), |s| {
                for (i, one) in self.found.iter().enumerate() {
                    let on = i == self.selected || hover == Some(i);
                    one.paint(s, self.row(card, i), on, tones.accent_soft);
                }
            });
            scroll_mark(
                s,
                inside(card),
                self.max(card) + inside(card).height as i32,
                self.scroll,
            );
        })
    }
}
impl Candidate {
    /// `.mention-copy`: the name at 13/600 over the username at 11, both at
    /// a line height of 1.25. A group shows its word and what it does.
    fn paint(&self, s: &mut Surface, r: Rect, on: bool, ground: Color) {
        if on {
            s.rounded(r, 10, OVER)
        }
        let face = Rect::new(r.x + 9, r.y + 7, 30, 30);
        s.rounded(face, 15, ground);
        let mark: String = if self.id.is_empty() {
            "@".into()
        } else {
            let first: String = self.name.trim().chars().take(2).collect();
            first.to_uppercase()
        };
        let small = Face::new(10, 700);
        let left = pen_amid(face, small, &mark);
        small.draw_run(s, left, face.y + centred(10, 30), &mark, LILAC);
        let word = format!("@{}", self.word);
        let (over, under) = if self.id.is_empty() {
            (&word, &self.name)
        } else {
            (&self.name, &word)
        };
        let x = face.x + 40;
        let space = (r.x + r.width as i32 - 9 - x).max(0) as u32;
        let mut line = |text: &str, face: Face, y: i32, color: Color| {
            let text = shell::ellipsize_face(text, face, space);
            face.draw(s, x, r.y + y, &text, color);
        };
        let ink = if on { INK } else { BODY };
        line(over, Face::new(13, 600), 7 + centred_in(13, 1625, 16), ink);
        line(
            under,
            Face::new(11, 400),
            23 + centred_in(11, 1375, 14),
            DIM,
        );
    }
}

/// Where the pen of `text` stands, in 64ths of a pixel, for the text to be in
/// the middle of `r`: the browser does not round the room beside it.
pub(crate) fn pen_amid(r: Rect, face: Face, text: &str) -> i64 {
    64 * i64::from(r.x) + (64 * i64::from(r.width) - face.run_advance(text) as i64) / 2
}

/// A list's inside, in its edge of one pixel.
pub(crate) fn inside(card: Rect) -> Rect {
    Rect::new(
        card.x + 1,
        card.y + 1,
        card.width.saturating_sub(2),
        card.height.saturating_sub(2),
    )
}
/// The ground of what floats over the field: `--surface-raised` in a
/// `--line-subtle` edge, 14 px round, with the pop shadow.
pub(crate) fn floating(s: &mut Surface, tones: &crate::appearance::Tones, card: Rect) {
    s.shadow(card, 14, 4, 14, tones.elev_pop);
    s.rounded(card, 14, PANEL);
    s.border(card, 14, 1, tones.line_subtle);
}
/// How long the thumb of a scrollbar is that shows `track` pixels of `high`,
/// to the nearest one.
pub(crate) const fn thumb(track: i32, high: i32) -> i32 {
    (2 * track * track + high) / (2 * high)
}
/// The mark in the web's scrollbar for `high` pixels of rows in `view`: 3 px
/// wide and at most 48 long, in the middle of the thumb.
pub(crate) fn scroll_mark(s: &mut Surface, view: Rect, high: i32, scroll: i32) {
    let room = view.height as i32;
    if high <= room || room < 1 {
        return;
    }
    let thumb = thumb(room, high).max(16).min(room);
    let mark = thumb.min(48);
    let top = view.y + (room - thumb) * scroll / (high - room) + (thumb - mark + 1) / 2;
    s.fill(
        Rect::new(view.x + view.width as i32 - 5, top, 3, mark as u32),
        LINE,
    )
}
