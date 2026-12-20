//! Pointer, touch and keyboard use the same per-pad hit rectangles.
use super::*;
use crate::view::label;
use stellarr_ui::icons::draw as icon;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Hit {
    #[default]
    Find,
    Stop,
    Close,
    Volume,
    Pad(usize),
    Details(usize),
    Arrival,
    Options,
    Previous,
    Next,
}
use Hit::*;
#[derive(Default)]
pub(super) struct Pads {
    focus: Hit,
    down: Option<Hit>,
    search: Draft,
    row: usize,
    level: Option<u8>,
    hidden: bool,
}
impl Pads {
    pub(super) fn refreshed(&mut self) {
        self.focus = Find;
        self.down = None;
        self.row = 0;
    }
    pub(super) fn saved(&mut self) {
        self.level = None
    }
}
struct Layout {
    r: Rect,
    volume: Rect,
    items: Vec<(Hit, Rect)>,
    indices: Vec<usize>,
    cols: usize,
    first: usize,
    rows: usize,
    last: usize,
}
impl Layout {
    fn at(&self, p: Option<(i32, i32)>) -> Option<Hit> {
        let (x, y) = p?;
        self.items
            .iter()
            .rev()
            .find(|(_, r)| r.contains(x, y))
            .map(|(h, _)| *h)
    }
    fn percent(&self, x: i32) -> u8 {
        (((x - self.volume.x - 8) * 100) / (self.volume.width.saturating_sub(16).max(1) as i32))
            .clamp(0, 100) as u8
    }
    fn new(scene: &ChatScene, b: &Board, p: &Pads) -> Self {
        let inset = scene.voice_inset();
        let w = scene.geometry.w.saturating_sub(16).clamp(280, 564);
        let visible = b
            .sounds
            .len()
            .div_ceil(((w - 16) / 122).clamp(2, 4) as usize)
            .clamp(1, 4);
        let h = scene
            .geometry
            .h
            .saturating_sub(inset + 12)
            .clamp(224, (181 + visible as u32 * 88).min(512));
        let r = Rect::new(
            (scene.geometry.w as i32 - w as i32) / 2,
            (inset + scene.geometry.h.saturating_sub(inset + h) / 2) as i32,
            w,
            h,
        );
        let x = r.x + 12;
        let y = r.y;
        let right = r.x + w as i32 - 12;
        let bottom = y + h as i32;
        let volume = Rect::new(x + 23, y + 84, w - 99, 34);
        let mut items = vec![
            (Find, Rect::new(x, y + 47, w - 24, 34)),
            (Volume, volume),
            (Stop, Rect::new(right - 94, y + 6, 54, 34)),
            (Close, Rect::new(right - 34, y + 6, 34, 34)),
        ];
        let cols = ((w - 16) / 122).clamp(2, 4) as usize;
        let query = p.search.body.trim().to_lowercase();
        let indices = b
            .sounds
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                query.is_empty()
                    || s.name.to_lowercase().contains(&query)
                    || s.glyph.contains(&query)
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let room = h.saturating_sub(181);
        let rows = (room / 82).max(1) as usize;
        let pitch = (room / rows as u32).min(98);
        let col = (w - 16) / cols as u32;
        let last = indices.len().div_ceil(cols).saturating_sub(rows);
        let first = p.row.min(last);
        for (n, &i) in indices
            .iter()
            .skip(first * cols)
            .take(rows * cols)
            .enumerate()
        {
            let pad = Rect::new(
                x + (n % cols) as i32 * col as i32,
                y + 118 + (n / cols) as i32 * pitch as i32,
                col - 8,
                pitch.saturating_sub(6),
            );
            items.push((Pad(i), pad));
            items.push((
                Details(i),
                Rect::new(pad.x + pad.width as i32 - 32, pad.y, 32, 32),
            ));
        }
        items.extend([
            (Arrival, Rect::new(x, bottom - 45, 83, 34)),
            (Options, Rect::new(x + 88, bottom - 45, 80, 34)),
        ]);
        if first > 0 {
            items.push((Previous, Rect::new(right - 76, bottom - 45, 35, 34)))
        }
        if first < last {
            items.push((Next, Rect::new(right - 35, bottom - 45, 35, 34)))
        }
        Self {
            r,
            items,
            volume,
            indices,
            cols,
            first,
            rows,
            last,
        }
    }
}

impl ChatScene {
    pub fn pad_touch(&mut self, x: i32, y: i32) -> bool {
        if self.tools.busy || self.tools.board.board.is_none() || self.tools.board.pads.hidden {
            return false;
        }
        self.pointer = Some((x, y));
        true
    }
    pub(crate) fn pads_event(&mut self, e: &Event) -> bool {
        let Some(b) = self.tools.board.board.clone() else {
            return false;
        };
        if self.tools.board.pads.hidden {
            return false;
        }
        let l = Layout::new(self, &b, &self.tools.board.pads);
        let p = &mut self.tools.board.pads;
        let hit = l.at(self.pointer);
        let target = match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if p.down == Some(Volume) {
                    p.level = Some(l.percent(*x))
                }
                return true;
            }
            Event::Down => {
                p.down = hit;
                if let Some(h) = hit {
                    p.focus = h;
                }
                return true;
            }
            Event::Up => {
                let down = p.down.take();
                if down == Some(Volume) {
                    p.level = self.pointer.map(|(x, _)| l.percent(x));
                    Some(Volume)
                } else {
                    down.filter(|h| Some(*h) == hit)
                }
            }
            Event::Tab { reverse } => {
                let len = l.items.len();
                let i = l
                    .items
                    .iter()
                    .position(|(h, _)| *h == p.focus)
                    .unwrap_or_default();
                p.focus = l.items[(i + if *reverse { len - 1 } else { 1 }) % len].0;
                return true;
            }
            Event::Key(Key::Escape) => Some(Close),
            Event::Key(Key::Enter) => Some(p.focus),
            Event::Key(Key::Left | Key::Right) if p.focus == Volume => {
                let old = self.voice.as_ref().map_or(0, |v| v.board_volume());
                p.level = Some(if matches!(e, Event::Key(Key::Left)) {
                    old.saturating_sub(5)
                } else {
                    (old + 5).min(100)
                });
                Some(Volume)
            }
            Event::Key(Key::Down | Key::Up | Key::Left | Key::Right)
                if p.focus != Find || matches!(e, Event::Key(Key::Down)) =>
            {
                let old = match p.focus {
                    Pad(i) | Details(i) => l.indices.iter().position(|n| *n == i),
                    _ => None,
                };
                let delta = match e {
                    Event::Key(Key::Left) => -1,
                    Event::Key(Key::Right) => 1,
                    Event::Key(Key::Up) => -(l.cols as isize),
                    _ => l.cols as isize,
                };
                let n = old
                    .map_or(l.first * l.cols, |n| n.saturating_add_signed(delta))
                    .min(l.indices.len().saturating_sub(1));
                if let Some(i) = l.indices.get(n) {
                    p.focus = Pad(*i);
                    p.row = l
                        .first
                        .min(n / l.cols)
                        .max((n / l.cols + 1).saturating_sub(l.rows));
                }
                return true;
            }
            Event::Key(k) if p.focus == Find => {
                if *k == Key::SelectAll {
                    p.search.anchor = Some(0);
                    p.search.caret = p.search.body.len()
                } else {
                    p.search.edit(*k)
                }
                p.row = 0;
                return true;
            }
            Event::Text(text) => {
                if text == " " && matches!(p.focus, Pad(_) | Details(_)) {
                    Some(p.focus)
                } else {
                    p.focus = Find;
                    if p.search.body.len() + text.len() <= 128 {
                        p.search.insert(&text.replace(['\n', '\r'], " "));
                        p.row = 0
                    }
                    return true;
                }
            }
            Event::Blur | Event::Leave => {
                p.down = None;
                p.level = None;
                self.pointer = None;
                return true;
            }
            Event::Scroll(d) => Some(if *d > 0 { Next } else { Previous }),
            _ => return true,
        };
        let Some(h) = target else { return true };
        self.tools.error.clear();
        let active = b.can_play
            && self
                .voice
                .as_ref()
                .is_some_and(|v| v.connected && v.direct().is_none());
        match h {
            Find => {}
            Close => self.tools = Tools::default(),
            Stop => {
                self.board_pick(Step::Stop);
            }
            Pad(i) if active => {
                self.board_pick(Step::Play(b, i));
            }
            Pad(i) | Details(i) => {
                self.board_pick(Step::Room(b, i));
            }
            Options => {
                p.hidden = true;
                self.tools.selected = if b.can_manage {
                    2
                } else {
                    self.tools.choices.len().saturating_sub(3)
                };
            }
            Arrival => self.choose(1),
            Volume => {
                if let Some(level) = p.level.take() {
                    self.tools.busy = true;
                    self.action = Some(Action::Chat(
                        self.active,
                        Op::Board(Box::new(R::Volume(level))),
                    ));
                }
            }
            Previous | Next => {
                p.row = l
                    .first
                    .saturating_add_signed(if h == Previous { -1 } else { 1 })
                    .min(l.last);
                p.focus = Find;
            }
        }
        true
    }

    pub(crate) fn draw_pads(&self, s: &mut Surface) -> bool {
        let Some(b) = self.tools.board.board.as_ref() else {
            return false;
        };
        let p = &self.tools.board.pads;
        if p.hidden {
            return false;
        }
        let Some(v) = self.voice.as_ref() else {
            return false;
        };
        let l = Layout::new(self, b, p);
        let r = l.r;
        let x = r.x + 12;
        let right = r.x + r.width as i32 - 12;
        let bottom = r.y + r.height as i32;
        let can = v.connected && v.direct().is_none() && b.can_play;
        s.fill(
            Rect::new(0, 0, self.geometry.w, self.geometry.h),
            Color::rgba(0, 0, 0, 150),
        );
        s.rounded(r, 15, PANEL);
        s.border(r, 15, 1, LINE);
        label(
            s,
            x,
            r.y + 13,
            right - 96,
            tr!("Tablica dźwięków", "Soundboard", "Soundboard"),
            17,
            INK,
        );
        icon(s, "speaker", x, r.y + 92, 18, BODY);
        let level = p.level.unwrap_or_else(|| v.board_volume());
        draw(s, right - 44, r.y + 91, &format!("{level}%"), 14, BODY);
        let hover = l.at(self.pointer);
        let cooldown = v.board_cooldown();
        for &(hit, rect) in &l.items {
            let over = hover == Some(hit);
            let selected = p.focus == hit;
            let bg = if over { OVER } else { ROOM };
            let mid = rect.x + rect.width as i32 / 2;
            match hit {
                Find => {
                    s.rounded(rect, 8, ROOM);
                    icon(s, "search", rect.x + 8, rect.y + 8, 18, DIM);
                    let text = if p.search.body.is_empty() {
                        tr!("Szukaj dźwięku…", "Search sounds…", "Ton suchen…")
                    } else {
                        &p.search.body
                    };
                    label(
                        s,
                        rect.x + 33,
                        rect.y + 8,
                        right - 10,
                        text,
                        14,
                        if p.search.body.is_empty() { DIM } else { INK },
                    );
                }
                Volume => {
                    let bar = rect.width - 16;
                    let fill = bar * level as u32 / 100;
                    s.rounded(Rect::new(rect.x + 8, rect.y + 14, bar, 6), 3, LINE);
                    if fill > 0 {
                        s.rounded(Rect::new(rect.x + 8, rect.y + 14, fill, 6), 3, BRAND)
                    }
                    s.rounded(
                        Rect::new(rect.x + 1 + fill as i32, rect.y + 10, 14, 14),
                        7,
                        LILAC,
                    );
                }
                Pad(i) => {
                    let sound = &b.sounds[i];
                    let progress = v.board_progress(&sound.id);
                    s.rounded(rect, 10, if progress.is_some() { SOFT } else { bg });
                    if let Some(f) = progress {
                        let len = ((rect.width - 16) as f32 * f) as u32;
                        if len > 0 {
                            s.rounded(
                                Rect::new(rect.x + 8, rect.y + rect.height as i32 - 6, len, 3),
                                1,
                                MINT,
                            )
                        }
                    }
                    let small = rect.height < 58;
                    let glyph_x = if small {
                        rect.x + 5
                    } else {
                        mid - width(&sound.glyph, 30) as i32 / 2
                    };
                    label(
                        s,
                        glyph_x,
                        rect.y + if small { 5 } else { 13 },
                        rect.x + rect.width as i32 - 28,
                        &sound.glyph,
                        if small { 20 } else { 30 },
                        INK,
                    );
                    let left = if small {
                        rect.x + 32
                    } else {
                        (mid - width(&sound.name, 14) as i32 / 2).max(rect.x + 6)
                    };
                    let end = rect.x + rect.width as i32 - if small { 30 } else { 5 };
                    label(
                        s,
                        left,
                        rect.y + if small { 10 } else { rect.height as i32 - 30 },
                        end,
                        &sound.name,
                        14,
                        if can && cooldown == 0 { INK } else { DIM },
                    );
                }
                Details(_) => {
                    if over {
                        s.rounded(rect, 9, OVER)
                    }
                    draw(s, rect.x + 8, rect.y + 4, "⋯", 18, BODY);
                }
                _ => {
                    let name = match hit {
                        Close => "×",
                        Stop => "Stop",
                        Arrival => tr!("Wejście", "Join", "Beitritt"),
                        Options => tr!("Opcje", "Options", "Optionen"),
                        Previous => "↑",
                        Next => "↓",
                        _ => unreachable!(),
                    };
                    s.rounded(rect, 8, bg);
                    draw(
                        s,
                        mid - width(name, 14) as i32 / 2,
                        rect.y + 8,
                        name,
                        14,
                        if hit == Stop { LILAC } else { BODY },
                    );
                }
            }
            if selected {
                s.border(rect, 8, 1, LILAC)
            }
        }
        if l.indices.is_empty() {
            label(
                s,
                x + 5,
                r.y + 127,
                right,
                if b.sounds.is_empty() {
                    tr!(
                        "Brak dźwięków na serwerze.",
                        "No sounds on server.",
                        "Keine Töne auf dem Server."
                    )
                } else {
                    tr!("Brak wyników.", "No results.", "Keine Treffer.")
                },
                14,
                DIM,
            );
        }
        let status = if self.tools.busy {
            web!("common.saving").to_string()
        } else if !self.tools.error.is_empty() {
            self.tools.error.clone()
        } else if cooldown > 0 {
            tr_fmt!(
                "Kolejny dźwięk za {cooldown} s",
                "Next sound in {cooldown} s",
                "Nächster Ton in {cooldown} s"
            )
        } else if can {
            tr!(
                "Graj na kanale · ⋯ opcje",
                "Play in channel · ⋯ options",
                "Im Kanal spielen · ⋯ Optionen"
            )
            .into()
        } else {
            tr!(
                "Wybierz, aby odsłuchać.",
                "Select to preview.",
                "Für Vorschau auswählen."
            )
            .into()
        };
        label(
            s,
            x,
            bottom - 65,
            right,
            &status,
            13,
            if self.tools.error.is_empty() {
                DIM
            } else {
                LILAC
            },
        );
        true
    }
}
