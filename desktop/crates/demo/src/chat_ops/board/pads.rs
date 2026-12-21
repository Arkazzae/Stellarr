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
    /// The web's last row for those who manage the server's sounds.
    Manage,
    Previous,
    Next,
}
use Hit::*;
/// The height the manage row and the line over it add to the board.
const MANAGE: u32 = 44;
/// The manage row's words: adding the first sound on an empty board.
fn manage_label(b: &Board) -> &'static str {
    if b.sounds.is_empty() {
        web!("settings.addSound")
    } else {
        web!("voice.manageSounds")
    }
}
#[derive(Default)]
pub(super) struct Pads {
    focus: Hit,
    down: Option<Hit>,
    search: Draft,
    row: usize,
    level: Option<u8>,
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
    /// The foot of the pads' own controls, over the manage row if any.
    bottom: i32,
    /// Hung over the dock as a popover rather than a sheet over the window.
    popover: bool,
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
        let anchor = scene.board_anchor();
        // The web offers a search from 13 sounds; the sheet always has one.
        let search = anchor.is_none() || b.sounds.len() >= 13;
        let top = if search { 118 } else { 78 };
        // Managers get the web's row to the server's sounds under the rest.
        let manage = if b.can_manage { MANAGE } else { 0 };
        let (r, cols, rows, pitch) = if let Some((x, w, bottom)) = anchor {
            // Two columns of one-line pads, as many lines as fit over the dock.
            let fixed = top + 63 + manage;
            let lines = b.sounds.len().div_ceil(2).max(1) as u32;
            let rows = lines
                .min(((bottom - 8).max(0) as u32).saturating_sub(fixed) / 44)
                .max(1);
            let h = fixed + rows * 44;
            (Rect::new(x, bottom - h as i32, w, h), 2, rows as usize, 44)
        } else {
            let w = scene.geometry.w.saturating_sub(16).clamp(280, 564);
            let cols = ((w - 16) / 122).clamp(2, 4) as usize;
            let visible = b.sounds.len().div_ceil(cols).clamp(1, 4);
            let h = scene.geometry.h.saturating_sub(inset + 12).clamp(
                224 + manage,
                (181 + manage + visible as u32 * 88).min(512 + manage),
            );
            let room = h.saturating_sub(181 + manage);
            let rows = (room / 82).max(1);
            (
                Rect::new(
                    (scene.geometry.w as i32 - w as i32) / 2,
                    (inset + scene.geometry.h.saturating_sub(inset + h) / 2) as i32,
                    w,
                    h,
                ),
                cols,
                rows as usize,
                (room / rows).min(98),
            )
        };
        let w = r.width;
        let x = r.x + 12;
        let y = r.y;
        let right = r.x + w as i32 - 12;
        let bottom = y + r.height as i32 - manage as i32;
        let volume = Rect::new(x + 23, y + top as i32 - 34, w - 99, 34);
        let mut items = vec![
            (Volume, volume),
            (Stop, Rect::new(right - 94, y + 6, 54, 34)),
            (Close, Rect::new(right - 34, y + 6, 34, 34)),
        ];
        if search {
            items.insert(0, (Find, Rect::new(x, y + 47, w - 24, 34)));
        }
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
                y + top as i32 + (n / cols) as i32 * pitch as i32,
                col - 8,
                pitch.saturating_sub(6),
            );
            items.push((Pad(i), pad));
            items.push((
                Details(i),
                Rect::new(pad.x + pad.width as i32 - 32, pad.y, 32, 32),
            ));
        }
        items.push((Arrival, Rect::new(x, bottom - 45, 83, 34)));
        if b.can_manage {
            items.push((Manage, Rect::new(x - 4, bottom + 2, w - 16, 34)));
        }
        if first > 0 {
            items.push((Previous, Rect::new(right - 76, bottom - 45, 35, 34)))
        }
        if first < last {
            items.push((Next, Rect::new(right - 35, bottom - 45, 35, 34)))
        }
        Self {
            r,
            bottom,
            popover: anchor.is_some(),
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
        if self.tools.busy || self.tools.board.board.is_none() {
            return false;
        }
        self.pointer = Some((x, y));
        true
    }
    pub(crate) fn pads_event(&mut self, e: &Event) -> bool {
        let Some(b) = self.tools.board.board.clone() else {
            return false;
        };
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
            Event::Down if l.popover && !self.pointer.is_some_and(|(x, y)| l.r.contains(x, y)) => {
                // A press beside the popover closes it and still lands, as on the web.
                self.tools = Tools::default();
                return false;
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
            Manage => {
                // As on the web: the server's settings, on its sounds.
                self.tools = Tools::default();
                self.open_server_settings(crate::chat_ops::sheet::Pane::Sounds);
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
        let Some(v) = self.voice.as_ref() else {
            return false;
        };
        let l = Layout::new(self, b, p);
        let r = l.r;
        let x = r.x + 12;
        let right = r.x + r.width as i32 - 12;
        let bottom = l.bottom;
        let can = v.connected && v.direct().is_none() && b.can_play;
        if !l.popover {
            s.fill(
                Rect::new(0, 0, self.geometry.w, self.geometry.h),
                Color::rgba(0, 0, 0, 150),
            );
        }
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
        icon(s, "speaker", x, l.volume.y + 8, 18, BODY);
        let level = p.level.unwrap_or_else(|| v.board_volume());
        draw(
            s,
            right - 44,
            l.volume.y + 7,
            &format!("{level}%"),
            14,
            BODY,
        );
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
                Manage => {
                    s.fill(Rect::new(r.x + 1, rect.y - 6, r.width - 2, 1), LINE);
                    if over {
                        s.rounded(rect, 8, OVER)
                    }
                    let mark = if b.sounds.is_empty() {
                        "plus"
                    } else {
                        "sliders"
                    };
                    icon(s, mark, rect.x + 8, rect.y + 8, 16, BODY);
                    label(
                        s,
                        rect.x + 32,
                        rect.y + 8,
                        rect.x + rect.width as i32 - 8,
                        manage_label(b),
                        14,
                        BODY,
                    );
                }
                _ => {
                    let name = match hit {
                        Close => "×",
                        Stop => "Stop",
                        Arrival => tr!("Wejście", "Join", "Beitritt"),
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

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Update, board::Rules, fixture};
    fn board(n: usize) -> Board {
        Board {
            can_play: true,
            can_manage: false,
            settings: Rules {
                everyone_can_play: true,
                rate_limited: true,
            },
            sounds: (0..n)
                .map(|i| Sound {
                    id: format!("s{i}"),
                    name: format!("Dźwięk {i}"),
                    glyph: "🔔".into(),
                    url: "/assets/a".into(),
                    duration_seconds: 2.,
                    trim_start_seconds: 0.,
                    trim_end_seconds: 1.,
                })
                .collect(),
        }
    }
    /// A signed-in scene in a call, so the rail carries the dock.
    fn call() -> ChatScene {
        let mut s = ChatScene::connected(
            1280,
            800,
            "Stellarr".into(),
            "QA".into(),
            vec!["Ognisko".into()],
        );
        let mut v = fixture();
        v.select(Some(0));
        v.update(Update::Connected(1));
        s.voice = Some(v);
        s.resize(1280, 800);
        s
    }
    #[test]
    fn voice_board_hangs_over_the_dock_and_closes_on_a_press_beside_it() {
        let mut s = call();
        s.call_action(crate::shell::Call::Board);
        // The answer to the board's own load, as the app hands it back.
        s.chat_result(s.active, ResultView::Board(Box::new(View::Board(board(3)))));
        for n in [3, 13] {
            if n == 13 {
                s.board_view(View::Board(board(n)));
            }
            let b = s.tools.board.board.clone().unwrap();
            let l = Layout::new(&s, &b, &s.tools.board.pads);
            let rail = s.geometry.rail;
            assert!(l.popover && l.r.x == rail.x && l.r.width == rail.width);
            assert_eq!(l.r.y + l.r.height as i32, rail.y + rail.height as i32 + 6);
            assert_eq!(l.items.iter().any(|(h, _)| *h == Find), n >= 13);
            assert!(l.items.iter().all(|(_, r)| l.r.contains(r.x, r.y)));
            assert_eq!(l.indices.len(), n);
        }
        assert!(s.voice_overlay().is_none());
        let v = s.geometry.viewport;
        s.event(Event::Move(v.x + 200, v.y + 200), 0);
        s.event(Event::Down, 0);
        assert!(!s.tools.is_open());
        // Opened another way, it is the sheet over the window again.
        s.sound_menu(false);
        s.board_view(View::Board(board(3)));
        let b = s.tools.board.board.clone().unwrap();
        assert!(!Layout::new(&s, &b, &s.tools.board.pads).popover);
    }
    #[test]
    fn managers_open_the_servers_sounds_from_the_board_as_on_the_web() {
        for manage in [false, true] {
            let mut s = call();
            s.composer_permissions(vec!["administrator".into()]);
            s.call_action(crate::shell::Call::Board);
            let mut b = board(3);
            b.can_manage = manage;
            s.chat_result(
                s.active,
                ResultView::Board(Box::new(View::Board(b.clone()))),
            );
            let l = Layout::new(&s, &b, &s.tools.board.pads);
            assert!(l.items.iter().all(|(_, r)| l.r.contains(r.x, r.y)));
            let row = l.items.iter().find(|(h, _)| *h == Manage).map(|(_, r)| *r);
            assert_eq!(row.is_some(), manage);
            let Some(r) = row else { continue };
            s.event(Event::Move(r.x + 10, r.y + 10), 0);
            s.event(Event::Down, 0);
            s.event(Event::Up, 0);
            assert!(!s.tools.is_open());
            assert!(matches!(
                s.sheet_target(),
                Some((_, crate::chat_ops::sheet::Pane::Sounds, ..))
            ));
        }
        // An empty board offers to add the first sound instead.
        let mut b = board(0);
        b.can_manage = true;
        assert_eq!(manage_label(&b), web!("settings.addSound"));
        assert_eq!(manage_label(&board(1)), web!("voice.manageSounds"));
    }
    #[test]
    #[ignore = "writes the dock's soundboard as an image"]
    fn voice_board_dock_preview() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for n in [5, 14] {
            let mut s = call();
            s.call_action(crate::shell::Call::Board);
            let mut b = board(n);
            b.can_manage = n == 5;
            s.chat_result(s.active, ResultView::Board(Box::new(View::Board(b))));
            let mut surface = Surface::new(1280, 800);
            s.draw(&mut surface);
            let path = dir.join(format!("dock-board-{n}.ppm"));
            let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(file, "P6\n1280 800\n255\n").unwrap();
            for p in surface.pixels().as_chunks::<4>().0 {
                file.write_all(&p[..3]).unwrap()
            }
        }
    }
}
