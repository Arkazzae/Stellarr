//! The quiz, drawn the way the Orbita example draws itself in the web
//! client: one column of at most 32rem with the score, the question, a
//! full-width button per answer, and who plays.
use super::body::{Body, Tab};
use super::*;
use stellarr_client::chat_ops::activities::Board;

// The Orbita example's own colours: the activity draws itself, not the app.
const BACKDROP: Color = rgb(21, 19, 39);
const TEXT: Color = rgb(248, 246, 255);
const SOFT_TEXT: Color = rgb(189, 178, 250);
const BUTTON: Color = rgb(57, 49, 91);
const LIT: Color = rgb(103, 85, 188);
const OFF: Color = rgb(42, 37, 69);
const OFF_TEXT: Color = rgb(143, 136, 181);

pub(super) struct Quiz {
    title: String,
    board: Board,
    players: Vec<String>,
    /// The room cannot be reached: the answers wait.
    offline: bool,
    /// The choice with the keyboard's focus.
    focus: Option<usize>,
    pressed: Option<usize>,
    /// The choice pressed and not yet answered by the room.
    pub(super) sent: Option<usize>,
    scroll: u32,
}
pub(super) struct Layout {
    status: i32,
    x: i32,
    width: u32,
    prompt: Vec<String>,
    prompt_y: i32,
    pub(super) choices: Vec<(Rect, Vec<String>)>,
    roster: i32,
    height: u32,
}

impl Quiz {
    pub(super) fn new(board: Board, title: &str) -> Self {
        Self {
            title: title.into(),
            board,
            players: vec![],
            offline: false,
            focus: None,
            pressed: None,
            sent: None,
            scroll: 0,
        }
    }
    pub(super) fn layout(&self, area: Rect) -> Layout {
        let b = &self.board;
        let width = 512.min(area.width.saturating_sub(32));
        let x = area.x + (area.width.saturating_sub(width) / 2) as i32;
        let top = area.y + (area.width * 5 / 100).clamp(8, 48) as i32 + 16 - self.scroll as i32;
        let status = top + 18;
        let prompt_y = status + 22 + 22;
        let prompt_text = if b.finished() {
            tr!("Koniec rundy", "Round over", "Runde vorbei")
        } else {
            b.prompt.as_str()
        };
        let prompt: Vec<String> = wrap(prompt_text, 28, width)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        let mut y = prompt_y + prompt.len().max(1) as i32 * 34 + 22;
        let mut choices = vec![];
        for label in self.labels() {
            let lines: Vec<String> = wrap(label, 18, width.saturating_sub(32))
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect();
            let h = lines.len().max(1) as u32 * 22 + 32;
            choices.push((Rect::new(x, y, width, h), lines));
            y += h as i32 + 8;
        }
        let roster = y - 8 + 18;
        Layout {
            status,
            x,
            width,
            prompt,
            prompt_y,
            choices,
            roster,
            height: (roster + 22 + 16 + self.scroll as i32 - area.y).max(0) as u32,
        }
    }
    fn labels(&self) -> Vec<&str> {
        if self.board.finished() {
            vec![tr!("Zagraj ponownie", "Play again", "Noch einmal")]
        } else {
            self.board.choices.iter().map(String::as_str).collect()
        }
    }
    fn hit(&self, area: Rect, (x, y): (i32, i32)) -> Option<usize> {
        if !area.contains(x, y) {
            return None;
        }
        let l = self.layout(area);
        l.choices.iter().position(|(r, _)| r.contains(x, y))
    }
    /// Answer with a choice, or start again after the last question.
    fn choose(&mut self, i: usize, handle: &Handle) {
        let b = &self.board;
        if self.offline || self.sent.is_some() {
            return;
        }
        let input = if b.finished() {
            if i > 0 {
                return;
            }
            Move::Restart(b.revision)
        } else if i < b.choices.len() {
            Move::Answer(b.revision, i)
        } else {
            return;
        };
        if handle.submit(Input::Quiz(input)) {
            self.sent = Some(i);
            self.focus = Some(i);
        }
    }
}

impl Body for Quiz {
    fn speaks(&self) -> bool {
        false
    }
    fn update(&mut self, content: Content) {
        let Content::Quiz(board) = content else {
            return;
        };
        self.board = board;
        self.sent = None;
        // A choice that is gone takes its focus with it.
        let n = self.labels().len();
        self.focus = self.focus.filter(|f| *f < n);
    }
    fn presence(&mut self, presence: &Presence) {
        self.players = presence.players.clone();
        self.offline = presence.offline;
    }
    fn tab(&mut self, _area: Rect, reverse: bool) -> Tab {
        let n = self.labels().len();
        let next = match (self.focus, reverse) {
            _ if n == 0 => None,
            (None, false) => Some(0),
            (None, true) => Some(n - 1),
            (Some(i), false) => (i + 1 < n).then_some(i + 1),
            (Some(i), true) => i.checked_sub(1),
        };
        self.focus = next;
        if next.is_some() { Tab::Took } else { Tab::Left }
    }
    fn blur(&mut self) {
        self.focus = None;
        self.pressed = None;
    }
    fn focused(&self) -> bool {
        self.focus.is_some()
    }
    fn input(
        &mut self,
        area: Rect,
        event: &Event,
        pointer: Option<(i32, i32)>,
        handle: &Handle,
    ) -> bool {
        let hit = pointer.and_then(|xy| self.hit(area, xy));
        match event {
            Event::Down => {
                self.pressed = hit;
                hit.is_some()
            }
            Event::Up => match self.pressed.take() {
                Some(i) if hit == Some(i) => {
                    self.choose(i, handle);
                    true
                }
                pressed => pressed.is_some(),
            },
            Event::Scroll(d) => {
                let max = self.layout(area).height.saturating_sub(area.height);
                self.scroll = (i64::from(self.scroll) + d).clamp(0, i64::from(max)) as u32;
                true
            }
            Event::Key(Key::Enter | Key::Submit) => match self.focus {
                Some(i) => {
                    self.choose(i, handle);
                    true
                }
                None => false,
            },
            Event::Text(t) if t == " " => match self.focus {
                Some(i) => {
                    self.choose(i, handle);
                    true
                }
                None => false,
            },
            // The number of an answer picks it, as Orbita does.
            Event::Text(t) => {
                let digit = t.chars().next().and_then(|c| c.to_digit(10));
                match digit.filter(|d| *d >= 1 && t.chars().count() == 1) {
                    Some(d) => {
                        self.choose(d as usize - 1, handle);
                        true
                    }
                    None => false,
                }
            }
            Event::Key(k @ (Key::Up | Key::Down)) => {
                let n = self.labels().len();
                if n == 0 {
                    return false;
                }
                let at = match self.focus {
                    Some(i) => i,
                    None if *k == Key::Up => n,
                    None => usize::MAX,
                };
                self.focus = Some(if *k == Key::Up {
                    at.saturating_sub(1).min(n - 1)
                } else {
                    at.wrapping_add(1).min(n - 1)
                });
                true
            }
            _ => false,
        }
    }
    fn cursor(&self, area: Rect, at: (i32, i32)) -> Cursor {
        match self.hit(area, at) {
            Some(_) if !self.offline => Cursor::Pointer,
            _ => Cursor::Default,
        }
    }
    fn stops(&self, area: Rect) -> Vec<(Rect, String)> {
        let rects = self.layout(area).choices.into_iter().map(|(r, _)| r);
        rects
            .zip(self.labels().into_iter().map(str::to_owned))
            .collect()
    }
    fn current(&self) -> Option<usize> {
        self.focus
    }
    fn focus_stop(&mut self, index: usize) -> bool {
        let there = index < self.labels().len();
        if there {
            self.focus = Some(index);
        }
        there
    }
    /// The score, the question and who plays; the score in words, not as
    /// the "1 / 4" it draws.
    fn reading(&self, area: Rect) -> Vec<(Rect, String)> {
        let b = &self.board;
        let q = self.layout(area);
        let line = |y: i32, h: u32| Rect::new(q.x, y, q.width, h);
        let score = tr_fmt!(
            "{}, wynik {} z {}",
            "{}, score {} of {}",
            "{}, Punkte: {} von {}",
            self.title,
            b.score,
            b.total
        );
        let prompt_h = q.prompt.len().max(1) as u32 * 34;
        let mut out = vec![
            (line(q.status, 22), score),
            (line(q.prompt_y, prompt_h), q.prompt.join(" ")),
        ];
        if !self.players.is_empty() {
            out.push((line(q.roster, 22), self.players.join(", ")));
        }
        out
    }
    fn paint(&self, s: &mut Surface, area: Rect, pointer: Option<(i32, i32)>, focused: bool) {
        let b = &self.board;
        s.fill(area, BACKDROP);
        let q = self.layout(area);
        let hover = pointer.and_then(|xy| self.hit(area, xy));
        let status = format!("{}   ·   {} / {}", self.title, b.score, b.total);
        let end = q.x + q.width as i32;
        view::label(s, q.x, q.status, end, &status, 18, SOFT_TEXT);
        for (i, line) in q.prompt.iter().enumerate() {
            draw(s, q.x, q.prompt_y + i as i32 * 34, line, 28, TEXT);
        }
        for (i, (r, lines)) in q.choices.iter().enumerate() {
            let keyed = focused && self.focus == Some(i);
            let on = !self.offline && (hover == Some(i) || keyed || self.sent == Some(i));
            let (bg, color) = if self.offline {
                (OFF, OFF_TEXT)
            } else if on {
                (LIT, TEXT)
            } else {
                (BUTTON, TEXT)
            };
            s.rounded(*r, 10, bg);
            for (j, line) in lines.iter().enumerate() {
                draw(s, r.x + 16, r.y + 18 + j as i32 * 22, line, 18, color);
            }
        }
        view::label(
            s,
            q.x,
            q.roster,
            end,
            &self.players.join(" · "),
            18,
            SOFT_TEXT,
        );
    }
}
