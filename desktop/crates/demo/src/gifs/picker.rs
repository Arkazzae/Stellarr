//! The panel the GIF button opens: the web's `GifBrowser` with the rules
//! under "GIPHY BROWSER" in `composer.css`.
use super::*;
use crate::composer::POP_IN;
use crate::editor::Clicks;
use crate::shell::ellipsize_face;
use crate::suggestions::people::{pen_amid, scroll_mark};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Pose};
use stellarr_ui::text::{Face, LineBox, centred, in_input};

pub(crate) mod access;

/// `--veil`, `--veil-strong` and `--on-hang`, the same on every theme.
const VEIL: Color = Color::rgba(10, 10, 10, 191);
const VEIL_STRONG: Color = Color::rgba(6, 6, 6, 235);
const ON_HANG: Color = rgb(255, 250, 250);
const EMPTY_TILES: usize = 12;
/// Empty tiles after the results while the next page comes.
const MORE_TILES: usize = 3;
/// `.gif-state`, the words in place of the results.
const STATE: u32 = 180;
/// `.gif-send-error`: a line of 12 px and 8 px under it.
const ERROR: u32 = 27;

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Target {
    #[default]
    Search,
    Close,
    Tile(usize),
    /// Asks again for what failed to come.
    Again,
    Credit,
}
#[derive(Default)]
pub(super) struct Picker {
    thread: Option<(usize, String)>,
    pub(super) query: Draft,
    pub(super) due: Option<u64>,
    pub(super) items: Vec<Item>,
    pub(super) more: Option<u32>,
    pub(super) failed: bool,
    pub(super) loading: bool,
    pub(super) send_error: bool,
    pub(super) scroll: u32,
    focus: Target,
    /// The keys moved the focus last, so it shows.
    ring: bool,
    pressed: Option<Target>,
    preedit: String,
}
impl Picker {
    /// Nothing to show yet, and an answer on its way.
    fn waiting(&self) -> bool {
        (self.loading || self.due.is_some()) && self.items.is_empty()
    }
    /// Lets go of the results for a new search.
    pub(super) fn begin(&mut self) {
        self.items.clear();
        self.more = None;
        self.failed = false;
        self.scroll = 0;
        self.due = None;
        self.loading = true;
    }
    fn tiles(&self) -> usize {
        if self.waiting() {
            EMPTY_TILES
        } else if self.loading {
            self.items.len() + MORE_TILES
        } else {
            self.items.len()
        }
    }
}
pub(super) struct Grid {
    panel: Rect,
    input: Rect,
    close: Rect,
    area: Rect,
    credit: Rect,
    cols: usize,
    /// A tile's width and height, in 64ths of a pixel: three rarely fill the
    /// panel with whole ones, and the web rounds each edge by itself.
    tile: (i32, i32),
    /// The height of what is pressed besides the tiles.
    button: u32,
}
/// Between two tiles, in 64ths of a pixel.
const APART: i32 = 6 * 64;
const fn px(v: i32) -> i32 {
    (v + 32).div_euclid(64)
}
impl Grid {
    fn tile(&self, i: usize, p: &Picker) -> Rect {
        let (wide, high) = self.tile;
        let left = (i % self.cols) as i32 * (wide + APART);
        let top = (i / self.cols) as i32 * (high + APART);
        let (x, y) = (px(left), px(top));
        Rect::new(
            self.area.x + x,
            self.area.y + y - p.scroll as i32,
            (px(left + wide) - x) as u32,
            (px(top + high) - y) as u32,
        )
    }
    /// The bottom of the last row of tiles.
    fn end(&self, p: &Picker) -> u32 {
        let rows = p.tiles().div_ceil(self.cols) as i32;
        px(rows * (self.tile.1 + APART) - APART).max(0) as u32
    }
    pub(super) fn max_scroll(&self, p: &Picker) -> u32 {
        let high = if p.tiles() == 0 {
            STATE
        } else if p.failed {
            self.end(p) + 8 + self.button
        } else {
            self.end(p)
        };
        (high + 12).saturating_sub(self.area.height)
    }
    /// What asks again: a button after the results, or a link under the
    /// words where they would be.
    fn again(&self, p: &Picker) -> Rect {
        let a = self.area;
        if !p.items.is_empty() {
            let y = a.y + (self.end(p) + 8) as i32 - p.scroll as i32;
            return Rect::new(a.x, y, a.width, self.button);
        }
        let touch = self.button == 44;
        let w = Face::new(13, 550).width(web!("gif.retry")) + if touch { 24 } else { 0 };
        let (high, lines) = (if touch { 44 } else { 21 }, self.fetch_failed().len());
        let all = lines as i32 * 21 + 12 + high as i32;
        let y = a.y - p.scroll as i32 + (STATE as i32 - all) / 2 + lines as i32 * 21 + 12;
        Rect::new(a.x + (a.width.saturating_sub(w) / 2) as i32, y, w, high)
    }
    /// The results from edge to edge of the panel, where a focus ring and
    /// the scrollbar's mark reach.
    fn rows(&self) -> Rect {
        Rect::new(
            self.panel.x,
            self.area.y,
            self.panel.width,
            self.area.height,
        )
    }
    fn fetch_failed(&self) -> Vec<&'static str> {
        let space = self.area.width.saturating_sub(48);
        Face::new(13, 400)
            .wrap(web!("gif.fetchFailed"), space)
            .collect()
    }
    pub(super) fn visible(&self, p: &Picker) -> std::ops::Range<usize> {
        let step = (self.tile.1 + APART) as u32;
        let start = 64 * p.scroll / step;
        let end = (64 * (p.scroll + self.area.height)).div_ceil(step);
        (start as usize * self.cols).min(p.items.len())
            ..(end as usize * self.cols).min(p.items.len())
    }
    fn hit(&self, p: &Picker, (x, y): (i32, i32)) -> Option<Target> {
        if self.input.contains(x, y) {
            return Some(Target::Search);
        }
        if self.close.contains(x, y) {
            return Some(Target::Close);
        }
        if self.credit.contains(x, y) {
            return Some(Target::Credit);
        }
        if !self.area.contains(x, y) {
            return None;
        }
        if p.failed && self.again(p).contains(x, y) {
            return Some(Target::Again);
        }
        self.visible(p)
            .find(|&i| self.tile(i, p).contains(x, y))
            .map(Target::Tile)
    }
    fn reveal(&self, p: &mut Picker) {
        let r = match p.focus {
            Target::Tile(i) => self.tile(i, p),
            Target::Again => self.again(p),
            _ => return,
        };
        let d = r.y - self.area.y;
        if d < 0 {
            p.scroll = p.scroll.saturating_sub(d.unsigned_abs())
        } else {
            p.scroll += (d as u32 + r.height).saturating_sub(self.area.height)
        }
    }
}
/// The size of the words in the search field.
fn words(g: &Grid) -> Face {
    Face::new(if g.button == 44 { 16 } else { 14 }, 400)
}
impl Picker {
    /// The button goes down in the search, or is held on from there.
    fn point(&mut self, clicks: &mut Clicks, g: &Grid, x: i32, drag: bool) {
        let (query, face) = (&mut self.query, words(g));
        let shift = (face.caret_x(&query.body, query.caret) + 2)
            .saturating_sub(g.input.width.saturating_sub(45));
        let into = x - g.input.x - 34 + shift as i32;
        query.point_along(clicks, face, into, drag)
    }
}
impl ChatScene {
    /// Where the open picker is drawn.
    pub(crate) fn gif_panel(&self) -> Option<Rect> {
        self.gifs.open().then(|| self.gif_grid().panel)
    }
    pub(super) fn gif_grid(&self) -> Grid {
        let g = &self.geometry;
        let small = g.w < 768;
        let touch = small || self.shell.coarse;
        let panel = if small {
            Rect::new(12, 12, g.w.saturating_sub(24), g.h.saturating_sub(24))
        } else {
            let bottom = g.field.y + 5;
            // The web's panel leaves a low window through its top.
            let h = (g.h as i32 - 96).clamp(320, 520).min(bottom - 6).max(0);
            let end = if self.panel.reading() {
                let r = self.panel_rect();
                r.x + r.width as i32 - 6
            } else {
                g.end() - 41
            };
            Rect::new((end - 468).max(0), bottom - h, 468, h as u32)
        };
        let (side, cross) = if touch { (44, 44) } else { (38, 36) };
        let input = Rect::new(
            panel.x + 12,
            panel.y + 12,
            panel.width.saturating_sub(cross + 32),
            side,
        );
        let close = Rect::new(
            input.x + input.width as i32 + 8,
            input.y + (side - cross) as i32 / 2,
            cross,
            cross,
        );
        let mark = |p: &Provider| p.template.is_none();
        let footer = if touch {
            44
        } else if self.gifs.provider.as_ref().is_some_and(mark) {
            35
        } else {
            34
        };
        let credit = Rect::new(
            panel.x,
            panel.y + panel.height as i32 - footer as i32,
            panel.width,
            footer,
        );
        let picker = self.gifs.picker.as_ref();
        let errors = picker.map_or(0, |p| {
            u32::from(p.failed && !p.items.is_empty()) + u32::from(p.send_error)
        });
        let area = Rect::new(
            input.x,
            panel.y + 51 + side as i32,
            panel.width.saturating_sub(32),
            panel
                .height
                .saturating_sub(side + 51 + footer + errors * ERROR),
        );
        let cols = if g.w < 480 { 2 } else { 3 };
        let tile = (64 * (area.width as i32 + 6) / cols - APART).max(0);
        Grid {
            panel,
            input,
            close,
            credit,
            area,
            cols: cols as usize,
            tile: (tile, tile * 3 / 4),
            button: if touch { 44 } else { 34 },
        }
    }
    pub(crate) fn gif_ime(&self) -> (i32, i32) {
        let r = self.gif_grid().input;
        (r.x + 34, r.y + r.height as i32)
    }
    pub(crate) fn open_gifs(&mut self) {
        if std::mem::take(&mut self.gifs.shut)
            || !self.gif_offered()
            || self.gifs.sending.is_some()
            || self.live.as_ref().unwrap().pending[self.active].is_some()
        {
            return;
        }
        self.focus = Focus::default();
        self.gifs.close_picker();
        self.gifs.picker = Some(Picker {
            thread: self.panel.reply_target(),
            query: Draft::kept(&self.gifs.words),
            due: Some(0),
            ..Default::default()
        });
    }
    /// Opens on what a command was told to look for.
    pub(crate) fn find_gifs(&mut self, words: &str) {
        self.gifs.close();
        self.gifs.words = words.to_owned();
        self.open_gifs()
    }
    fn dismiss_gifs(&mut self) {
        self.gifs.close_picker();
        self.focus.focused = Some(Control::Gif);
        self.refresh()
    }
    pub(crate) fn gif_event(&mut self, event: &Event, now: u64) -> bool {
        if !matches!(event, Event::Move(..) | Event::Up) {
            self.gifs.shut = false;
        }
        if !self.gifs.open() {
            return false;
        }
        if matches!(event, Event::Key(Key::Escape)) {
            self.dismiss_gifs();
            return true;
        }
        // A press beside the panel closes it and still lands, but on the
        // button that opened it, which would open it again.
        if matches!(event, Event::Down)
            && self
                .pointer
                .is_some_and(|(x, y)| !self.gif_grid().panel.contains(x, y))
        {
            self.gifs.close();
            self.gifs.shut = true;
            self.refresh();
            return false;
        }
        if self.gifs.sending.is_some() {
            return true;
        }
        let g = self.gif_grid();
        let b = &mut self.gifs;
        let p = b.picker.as_mut().unwrap();
        let old = p.query.body.clone();
        let mut copied = None;
        let mut fire = None;
        match event {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if p.pressed == Some(Target::Search) {
                    p.point(&mut self.clicks, &g, *x, true)
                }
            }
            Event::Leave => self.pointer = None,
            Event::Scroll(d) => {
                p.scroll =
                    (i64::from(p.scroll).saturating_add(*d)).clamp(0, g.max_scroll(p) as i64) as u32
            }
            Event::Down => {
                p.pressed = self.pointer.and_then(|xy| g.hit(p, xy));
                p.ring = false;
                if let (Some(Target::Search), Some((x, _))) = (p.pressed, self.pointer) {
                    p.focus = Target::Search;
                    p.point(&mut self.clicks, &g, x, false)
                }
            }
            // Another window took the keys; the panel waits for them.
            Event::Blur => {
                self.pointer = None;
                p.pressed = None;
                p.preedit.clear();
            }
            Event::Up => {
                fire = p
                    .pressed
                    .take()
                    .filter(|&t| Some(t) == self.pointer.and_then(|xy| g.hit(p, xy)))
            }
            Event::Tab { reverse } => {
                let mut seq = vec![Target::Search, Target::Close];
                seq.extend((0..p.items.len()).map(Target::Tile));
                if p.failed {
                    seq.push(Target::Again)
                }
                if b.provider.as_ref().unwrap().attribution.is_some() {
                    seq.push(Target::Credit)
                }
                let i = seq.iter().position(|t| *t == p.focus).unwrap_or(0);
                p.focus = seq[(i + if *reverse { seq.len() - 1 } else { 1 }) % seq.len()];
                p.ring = true;
                g.reveal(p)
            }
            // Space presses a button, as Enter does. The credit is a link.
            Event::Text(s) if s == " " && p.focus != Target::Search => {
                fire = Some(p.focus).filter(|&t| t != Target::Credit)
            }
            Event::Text(s) => {
                p.focus = Target::Search;
                let remaining = 50usize.saturating_sub(
                    p.query.body.chars().count()
                        - p.query.body[p.query.selection()].chars().count(),
                );
                p.query.insert(
                    &s.chars()
                        .filter(|c| !c.is_control())
                        .take(remaining)
                        .collect::<String>(),
                );
                p.preedit.clear()
            }
            Event::Preedit(s) => p.preedit = s.clone(),
            Event::Key(Key::Enter | Key::Submit) => {
                fire = Some(if p.focus == Target::Search {
                    if p.failed {
                        Target::Again
                    } else if p.items.is_empty() {
                        return true;
                    } else {
                        p.focus = Target::Tile(0);
                        p.ring = true;
                        g.reveal(p);
                        return true;
                    }
                } else {
                    p.focus
                })
            }
            Event::Key(Key::SelectAll) => {
                p.query.anchor = Some(0);
                p.query.caret = p.query.body.len();
                p.focus = Target::Search
            }
            Event::Key(k) | Event::Extend(k)
                if p.focus == Target::Search && k.near() != Key::Down =>
            {
                let extend = matches!(event, Event::Extend(_));
                copied = p.query.key_at(Rect::default(), Hand::ONE, *k, extend);
            }
            Event::Key(k @ (Key::Left | Key::Right | Key::Down | Key::Up))
                if !p.items.is_empty() =>
            {
                let i = if let Target::Tile(i) = p.focus {
                    i as i32
                } else {
                    -(g.cols as i32)
                };
                let n = i + match k {
                    Key::Left => -1,
                    Key::Right => 1,
                    Key::Down => g.cols as i32,
                    _ => -(g.cols as i32),
                };
                p.ring = true;
                p.focus = if n < 0 {
                    Target::Search
                } else if n >= p.items.len() as i32 && p.failed {
                    Target::Again
                } else {
                    Target::Tile((n as usize).min(p.items.len() - 1))
                };
                g.reveal(p);
            }
            _ => {}
        }
        self.action = copied.map(Action::Copy).or(self.action.take());
        if p.query.body != old {
            // What was found stays until the search for the new words begins.
            p.send_error = false;
            p.failed = false;
            p.loading = false;
            p.pressed = None;
            p.due = Some(if p.query.body.trim().is_empty() {
                now
            } else {
                now + 280
            });
            b.cancel();
            return true;
        }
        match fire {
            Some(Target::Close) => self.dismiss_gifs(),
            Some(Target::Credit) => {
                let provider = b.provider.as_ref().unwrap();
                if let Some(url) = provider.attribution.clone() {
                    self.action = Some(Action::OpenWeb(url))
                }
            }
            Some(Target::Search) => p.focus = Target::Search,
            Some(Target::Again) if !p.loading => {
                p.focus = Target::Search;
                p.failed = false;
                let Some(offset) = p.more.filter(|_| !p.items.is_empty()) else {
                    p.due = Some(now);
                    return true;
                };
                p.loading = true;
                let r = Request::Search(p.query.body.clone(), language::current(), offset);
                b.cancel();
                b.request(r);
            }
            Some(Target::Tile(i)) => {
                let Some(item) = p.items.get(i) else {
                    return true;
                };
                if p.thread != self.panel.reply_target()
                    || p.thread.as_ref().is_some_and(|(i, _)| *i != self.active)
                    || (self.panel.reading() && p.thread.is_none())
                {
                    return true;
                }
                let page = item.page.clone();
                if b.provider.as_ref().unwrap().id(&page) != Some(&item.id) {
                    return true;
                }
                let l = self.live.as_mut().unwrap();
                if l.pending[self.active].is_some() {
                    return true;
                }
                p.send_error = false;
                p.focus = Target::Tile(i);
                b.sending = Some(self.active);
                l.pending[self.active] = Some(page.clone());
                l.notice.clear();
                if let Some((i, id)) = &p.thread {
                    self.threads.sending_gif(*i, id.clone());
                    self.action = Some(Action::Reply(*i, id.clone(), page));
                    return true;
                }
                self.action = Some(match &self.rooms[self.active].mode {
                    Some(Mode::Reply(id, _)) => Action::Reply(self.active, id.clone(), page),
                    _ => Action::Send(self.active, page),
                });
            }
            _ => {}
        }
        true
    }
    pub(crate) fn draw_gifs(&self, s: &mut Surface) {
        if !self.gifs.open() {
            return;
        }
        let g = self.gif_grid();
        let pose = s.play("gifs.in", (), &POP_IN);
        s.group(pose, g.panel, |s| self.paint_gifs(s, &g))
    }
    fn paint_gifs(&self, s: &mut Surface, g: &Grid) {
        let b = &self.gifs;
        let (Some(p), Some(provider)) = (&b.picker, &b.provider) else {
            return;
        };
        let tones = &self.appearance.tones;
        let sending = b.sending.is_some();
        let hover = self
            .pointer
            .and_then(|xy| g.hit(p, xy))
            .filter(|_| !sending);
        let ring = |s: &mut Surface, target, r: Rect, radius: u32| {
            if p.ring && p.focus == target && !sending {
                let r = Rect::new(r.x - 4, r.y - 4, r.width + 8, r.height + 8);
                s.border(r, radius + 4, 2, tones.accent_quiet)
            }
        };
        let panel = g.panel;
        s.shadow(panel, 14, 4, 14, tones.elev_pop);
        s.rounded(panel, 14, PANEL);
        self.paint_gif_search(s, g, p, provider);
        let (back, color) = if hover == Some(Target::Close) {
            (OVER, INK)
        } else {
            (Color::default(), DIM)
        };
        let back = s.ease("gifs.close", (), back, FAST);
        let color = s.ease("gifs.close.ink", (), color, FAST);
        s.rounded(g.close, 6, back);
        let c = g.close;
        let inset = (c.width as i32 - 16) / 2;
        icon(s, "x", c.x + inset, c.y + inset, 16, color);
        ring(s, Target::Close, c, 6);

        let (left, top) = (g.input.x, g.area.y - 27);
        let mut end = panel.x + panel.width as i32 - 12;
        if self.geometry.w >= 480 {
            let (hint, face) = (web!("gif.sendImmediately"), Face::new(11, 400));
            let left = 64 * i64::from(end) - face.run_advance(hint) as i64;
            face.draw_run(s, left, top + centred(11, 19), hint, DIM);
            end -= face.width(hint) as i32 + 12;
        }
        let face = Face::new(12, 550);
        let title = ellipsize_face(&p.title(), face, (end - left).max(0) as u32);
        face.draw(s, left, LineBox::centred(12, top, 19), &title, BODY);

        s.with_clip(g.rows(), |s| {
            if p.tiles() == 0 {
                self.paint_gif_state(s, g, p, hover == Some(Target::Again));
                if p.failed {
                    ring(s, Target::Again, g.again(p), 6);
                }
                return;
            }
            for i in p.items.len()..p.tiles() {
                s.rounded(g.tile(i, p), 6, OVER)
            }
            // While one is on its way the others stand back.
            let faded = Pose::faded(if sending { 0.52 } else { 1. });
            s.group(faded, g.area, |s| {
                for i in g.visible(p) {
                    let target = Target::Tile(i);
                    if sending && p.focus == target {
                        continue;
                    }
                    let light = match hover == Some(target) {
                        true if p.pressed == hover => -1.,
                        true => 1.,
                        false => 0.,
                    };
                    self.paint_gif(s, g.tile(i, p), &p.items[i], light);
                    ring(s, target, g.tile(i, p), 6);
                }
            });
            if let Target::Tile(i) = p.focus
                && sending
                && let Some(item) = p.items.get(i)
            {
                let r = g.tile(i, p);
                self.paint_gif(s, r, item, 0.);
                s.rounded(r, 6, VEIL);
                let (text, face) = (web!("gif.sending"), Face::new(12, 600));
                let left = pen_amid(r, face, text);
                face.draw_run(s, left, LineBox::centred(12, r.y, r.height), text, ON_HANG);
            }
            if p.failed {
                let r = g.again(p);
                let (back, edge, color) = if hover == Some(Target::Again) {
                    (OVER, tones.line_strong, INK)
                } else {
                    (Color::default(), tones.line_subtle, BODY)
                };
                let back = s.ease("gifs.more", (), back, FAST);
                let edge = s.ease("gifs.more.edge", (), edge, FAST);
                let color = s.ease("gifs.more.ink", (), color, FAST);
                s.rounded(r, 6, back);
                s.border(r, 6, 1, edge);
                let (text, face) = (web!("gif.retry"), Face::new(12, 400));
                let y = LineBox::centred(12, r.y, r.height);
                face.draw_run(s, pen_amid(r, face, text), y, text, color);
                ring(s, Target::Again, r, 6);
            }
        });
        let max = g.max_scroll(p);
        let high = (g.area.height + max) as i32;
        scroll_mark(s, g.rows(), high, p.scroll.min(max) as i32);

        let mut y = g.area.y + g.area.height as i32;
        let failed = p.failed && !p.items.is_empty();
        for (shown, text) in [
            (failed, web!("gif.fetchFailed")),
            (p.send_error, web!("gif.sendFailed")),
        ] {
            if shown {
                let (face, space) = (Face::new(12, 400), panel.width.saturating_sub(24));
                let text = ellipsize_face(text, face, space);
                face.draw(s, left, LineBox::centred(12, y, 19), &text, RED);
                y += ERROR as i32;
            }
        }
        self.paint_gif_source(s, g, provider, hover == Some(Target::Credit));
        // The panel cuts a ring round the whole line off, so it stands inside.
        let c = g.credit;
        let c = Rect::new(c.x + 7, c.y + 7, c.width - 14, c.height - 13);
        ring(s, Target::Credit, c, 2);
    }
    fn paint_gif_search(&self, s: &mut Surface, g: &Grid, p: &Picker, provider: &Provider) {
        let tones = &self.appearance.tones;
        let r = g.input;
        let typing = p.focus == Target::Search && self.gifs.sending.is_none();
        let (ground, edge) = if typing {
            (OVER, tones.line_strong)
        } else {
            (FIELD, tones.line_subtle)
        };
        let ground = s.ease("gifs.search", (), ground, FAST);
        let edge = s.ease("gifs.search.edge", (), edge, FAST);
        s.rounded(r, 6, ground);
        s.border(r, 6, 1, edge);
        // The field asks for the whole width, so the web's row squeezes the
        // icon by a pixel.
        let middle = r.y + (r.height as i32 - 15) / 2;
        icon(s, "search", r.x + 11, middle, 15, DIM);
        let input = Rect::new(r.x + 34, r.y, r.width.saturating_sub(45), r.height);
        let face = words(g);
        let high = face.size() + 4;
        s.with_clip(input, |s| {
            let y = input.y + in_input(face.size(), input.height);
            if p.query.body.is_empty() && p.preedit.is_empty() {
                let hint = access::search_name(provider);
                face.draw(s, input.x, y, &hint, DIM);
                if typing && self.caret_lit(s) {
                    s.fill(Rect::new(input.x, y, 1, high), INK)
                }
                return;
            }
            let before = &p.query.body[..p.query.caret];
            let after = &p.query.body[p.query.caret..];
            let caret = face.caret_x(&p.query.body, p.query.caret);
            let stands = face.caret_left(&p.query.body, p.query.caret);
            let x = input.x - (caret + 2).saturating_sub(input.width) as i32;
            if p.query.anchor.is_some() {
                let sel = p.query.selection();
                let a = face.caret_x(&p.query.body, sel.start);
                let b = face.caret_x(&p.query.body, sel.end);
                s.fill(Rect::new(x + a as i32, y, b.saturating_sub(a), high), BRAND)
            }
            face.draw(s, x, y, &format!("{before}{}{after}", p.preedit), INK);
            if typing && self.caret_lit(s) {
                s.fill(Rect::new(x + stands as i32, y, 1, high), INK)
            }
        });
    }
    /// One result. `light` is 1 under the pointer and -1 while pressed.
    fn paint_gif(&self, s: &mut Surface, r: Rect, item: &Item, light: f32) {
        s.rounded(r, 6, OVER);
        match self.gifs.tiles.get(&item.id) {
            Some(clip) if clip.picture.is_some() => {
                clip.cover(s, r, 6);
                // `brightness(1.12)` and `.92`, laid over: white lifts the
                // dark parts a little more than the filter does.
                let light = s.ease("gifs.light", &item.id, light, FAST.calm(Calm::None));
                if light > 0. {
                    s.rounded(r, 6, Color::rgba(255, 255, 255, (20. * light) as u8))
                } else if light < 0. {
                    s.rounded(r, 6, Color::rgba(0, 0, 0, (-20. * light) as u8))
                }
            }
            Some(_) => {
                let face = Face::new(12, 400);
                let text = ellipsize_face(&item.alt, face, r.width.saturating_sub(12));
                let left = pen_amid(r, face, &text);
                face.draw_run(s, left, LineBox::centred(12, r.y, r.height), &text, BODY);
            }
            None => {}
        }
        if !item.creator.is_empty() {
            let label = Rect::new(
                r.x + 5,
                r.y + r.height as i32 - 23,
                r.width.saturating_sub(10),
                18,
            );
            s.rounded(label, 6, VEIL_STRONG);
            let face = Face::new(10, 400);
            let text = format!("@{}", item.creator);
            let text = ellipsize_face(&text, face, label.width.saturating_sub(8));
            let y = LineBox::centred_in(10, 1350, label.y + 2, 14);
            face.draw(s, label.x + 4, y, &text, ON_HANG)
        }
    }
    /// What stands in place of the results: nothing was found, or nothing
    /// came.
    fn paint_gif_state(&self, s: &mut Surface, g: &Grid, p: &Picker, hover: bool) {
        let top = g.area.y - p.scroll as i32;
        let line = |s: &mut Surface, y: i32, face: Face, text: &str, color: Color| {
            face.draw_run(s, pen_amid(g.area, face, text), y, text, color);
        };
        if p.failed {
            let r = g.again(p);
            let lines = g.fetch_failed();
            let mut y = r.y - 12 - lines.len() as i32 * 21;
            for text in lines {
                line(s, y + centred(13, 21), Face::new(13, 400), text, BODY);
                y += 21;
            }
            let face = Face::new(13, 550);
            let y = r.y + centred(13, r.height);
            line(s, y, face, web!("gif.retry"), LILAC);
            if hover {
                let w = face.width(web!("gif.retry"));
                let x = g.area.x + (g.area.width.saturating_sub(w) / 2) as i32;
                let under = y + stellarr_ui::text::baseline(13) + 2;
                s.fill(Rect::new(x, under, w, 1), LILAC)
            }
            return;
        }
        let space = g.area.width.saturating_sub(48);
        let (big, small) = (Face::new(13, 400), Face::new(12, 400));
        let first: Vec<_> = big.wrap(web!("gif.noResults"), space).collect();
        let then: Vec<_> = small.wrap(web!("gif.noResultsDetail"), space).collect();
        let high = first.len() as i32 * 21 + 6 + then.len() as i32 * 19;
        let mut y = top + (STATE as i32 - high) / 2;
        for text in first {
            line(s, y + centred(13, 21), big, text, BODY);
            y += 21;
        }
        y += 6;
        for text in then {
            line(s, y + centred(12, 19), small, text, DIM);
            y += 19;
        }
    }
    /// GIPHY's mark, or the words another source asks to be named by.
    fn paint_gif_source(&self, s: &mut Surface, g: &Grid, provider: &Provider, hover: bool) {
        let (panel, r) = (g.panel, g.credit);
        s.border_start(
            Rect::new(r.x, r.y, r.width, 1),
            self.appearance.tones.line_subtle,
        );
        let end = panel.x + panel.width as i32 - 12;
        // 5 px over what it holds and 8 under it, inside the line.
        let (top, room) = (r.y + 6, r.height - 14);
        if provider.template.is_none() {
            let mark = stellarr_ui::paint::Picture::fixed(200, 42, stellarr_client::gifs::mark());
            let y = top + (room as i32 - 21) / 2;
            s.kept_bitmap(Rect::new(end - 100, y, 100, 21), mark, false);
            return;
        }
        let face = Face::new(11, 400);
        let credit = ellipsize_face(&provider.credit, face, panel.width.saturating_sub(24));
        let (w, y) = (face.width(&credit), top + centred(11, room));
        let link = hover && provider.attribution.is_some();
        let color = if link { INK } else { DIM };
        let left = 64 * i64::from(end) - face.run_advance(&credit) as i64;
        face.draw_run(s, left, y, &credit, color);
        if link {
            let under = y + stellarr_ui::text::baseline(11) + 2;
            s.fill(Rect::new(end - w as i32, under, w, 1), INK)
        }
    }
}

#[test]
fn click_targets_page_and_motion_lifecycle() {
    for w in [320, 680, 1280] {
        let mut c =
            ChatScene::connected(w, 700, "Room".into(), "Me".into(), vec!["channel".into()]);
        let (provider, page) = stellarr_client::gifs::fixture();
        c.gifs.provider = Some(provider);
        c.gifs.enabled = true;
        c.relayout();
        let controls = c.controls();
        let rect = |t| controls.iter().find(|(k, _)| *k == t).unwrap().1;
        let click = |c: &mut ChatScene, r: Rect| {
            c.event(Event::Move(r.x + 10, r.y + 10), 0);
            c.event(Event::Down, 0);
            c.event(Event::Up, 0);
        };
        if w < 768 {
            // The touch row keeps emoji and the microphone; GIFs open from
            // the plus sheet.
            assert!(!controls.iter().any(|(k, _)| *k == Control::Gif));
            click(&mut c, rect(Control::Attach));
            c.event(Event::Text("gif".into()), 0);
            c.event(Event::Tab { reverse: false }, 0);
            c.event(Event::Key(Key::Enter), 0);
        } else {
            let gif = rect(Control::Gif);
            assert!(gif.x < rect(Control::Emoji).x);
            click(&mut c, gif);
        }
        assert!(c.gifs.open());
        c.tick_gifs(0);
        let item = page.items[0].clone();
        c.gif_update(Update::Results(c.gifs.serial, Some(page)));
        c.tick_gifs(1);
        let picture = Picture {
            frames: (0..2)
                .map(|_| stellarr_client::images::Frame {
                    width: 1,
                    height: 1,
                    rgba: vec![255; 4],
                    delay_ms: 100,
                })
                .collect(),
            ..Default::default()
        };
        let media = stellarr_client::gifs::Media { picture, item };
        c.gif_update(Update::Media(c.gifs.serial, Some(media)));
        c.tick_gifs(2);
        assert_eq!(c.gifs.deadline(), Some(102));
        c.set_reduced_motion(true);
        assert!(c.gifs.deadline().is_none() && c.gifs.tiles.is_empty());
        let grid = c.gif_grid();
        let p = c.gifs.picker.as_mut().unwrap();
        p.more = Some(24);
        p.scroll = grid.max_scroll(p);
        let visible = grid.visible(p);
        for i in visible {
            c.gifs.tiles.insert(p.items[i].id.clone(), Clip::default());
        }
        c.tick_gifs(3);
        assert!(c.gifs.picker.as_ref().unwrap().loading);
        c.gif_update(Update::Results(c.gifs.serial, None));
        let failed = c.gif_grid();
        let p = c.gifs.picker.as_mut().unwrap();
        assert!(p.failed && p.items.len() == 24);
        p.scroll = failed.max_scroll(p);
        let again = failed.again(p);
        assert!(again.y + again.height as i32 <= failed.credit.y);
        click(&mut c, again);
        assert!(c.gifs.picker.as_ref().unwrap().loading);
        c.gif_update(Update::Results(
            c.gifs.serial,
            Some(stellarr_client::gifs::fixture().1),
        ));
        c.event(Event::Scroll(-10000), 0);
        let tile = grid.tile(1, c.gifs.picker.as_ref().unwrap());
        click(&mut c, tile);
        assert_eq!(
            c.take_action(),
            Some(Action::Send(0, "https://orbit.example/g/star-1".into()))
        );
    }
}

#[test]
fn thread_gif_is_a_reply_and_preserves_both_drafts() {
    use stellarr_client::{chat_ops::ResultView, gifs::Update};
    let mut c = ChatScene::connected(1440, 800, "Room".into(), "Me".into(), vec!["one".into()]);
    let (provider, page) = stellarr_client::gifs::fixture();
    c.gifs.provider = Some(provider);
    c.gifs.enabled = true;
    c.rooms[0].draft.insert("channel");
    c.open_thread(0, "root".into(), false);
    let Some(Action::Lookup(0, token, _)) = c.take_action() else {
        panic!()
    };
    c.lookup_result(
        0,
        token,
        ResultView::Thread(
            "root".into(),
            vec![stellarr_client::Message {
                id: "root".into(),
                content: "topic".into(),
                ..Default::default()
            }],
        ),
    );
    c.thread_field_focus();
    c.event(Event::Text("private".into()), 0);
    c.open_gifs();
    c.tick_gifs(0);
    c.gif_update(Update::Results(c.gifs.serial, Some(page)));
    let grid = c.gif_grid();
    let tile = grid.tile(1, c.gifs.picker.as_ref().unwrap());
    for e in [
        Event::Move(tile.x + 10, tile.y + 10),
        Event::Down,
        Event::Up,
    ] {
        c.event(e, 0);
    }
    assert_eq!(
        c.take_action(),
        Some(Action::Reply(
            0,
            "root".into(),
            "https://orbit.example/g/star-1".into()
        ))
    );
    c.finish_send(0, None);
    assert_eq!(c.thread_caption(), "private");
    assert_eq!(c.room().draft.body, "channel");
    assert!(!c.gifs.open())
}

#[cfg(test)]
fn opened(w: u32, h: u32) -> ChatScene {
    let rooms = vec!["one".into(), "two".into()];
    let mut c = ChatScene::connected(w, h, "Room".into(), "Me".into(), rooms);
    c.fixture_open();
    c
}

#[test]
fn the_words_looked_for_outlive_the_panel() {
    let mut c = opened(1280, 800);
    c.event(Event::Text("cat".into()), 0);
    // What was found stays until the search for the new words begins.
    assert_eq!(c.gifs.picker.as_ref().unwrap().items.len(), 24);
    c.tick_gifs(280);
    assert!(c.gifs.picker.as_ref().unwrap().items.is_empty());
    c.event(Event::Key(Key::Escape), 300);
    assert!(!c.gifs.open());
    c.activate(Control::Gif);
    assert_eq!(c.gifs.picker.as_ref().unwrap().query.body, "cat");
}

#[test]
fn a_press_beside_the_panel_closes_it_and_lands() {
    let mut c = opened(1280, 800);
    let rect = |c: &ChatScene, t| c.controls().iter().find(|(k, _)| *k == t).unwrap().1;
    let click = |c: &mut ChatScene, r: Rect| {
        c.event(Event::Move(r.x + 5, r.y + 5), 0);
        c.event(Event::Down, 0);
        c.event(Event::Up, 0);
    };
    let at = rect(&c, Control::Gif);
    click(&mut c, at);
    assert!(!c.gifs.open(), "the button opened the panel again");
    click(&mut c, at);
    assert!(c.gifs.open());
    let at = rect(&c, Control::Channel(1));
    click(&mut c, at);
    assert!(!c.gifs.open());
    assert_eq!(c.active, 1);
}

#[test]
fn another_window_leaves_the_panel_open() {
    let mut c = opened(1280, 800);
    c.event(Event::Text("cat".into()), 0);
    c.tick_gifs(280);
    let asked = c.gifs.serial;
    c.event(Event::Blur, 290);
    c.gif_visibility(false);
    c.tick_gifs(300);
    assert!(c.gifs.open() && c.gifs.deadline().is_none());
    c.gif_visibility(true);
    c.tick_gifs(400);
    assert!(c.gifs.serial > asked && c.gifs.picker.as_ref().unwrap().loading);
}

#[test]
fn a_second_press_in_the_search_takes_a_word_and_goes_on_by_words() {
    let mut c = opened(1280, 800);
    c.event(Event::Text("raz dwa trzy".into()), 0);
    let g = c.gif_grid();
    let to = |s| Event::Move(g.input.x + 34 + words(&g).width(s) as i32, g.input.y + 8);
    let picked = |c: &ChatScene| c.gifs.picker.as_ref().unwrap().query.selection();
    for e in [to("raz d"), Event::Down] {
        c.event(e, 1000);
    }
    assert!(picked(&c).is_empty());
    for e in [Event::Up, Event::Down] {
        c.event(e, 1000);
    }
    assert_eq!(picked(&c), 4..7);
    for e in [to("raz dwa tr"), Event::Up] {
        c.event(e, 1000);
    }
    assert_eq!(picked(&c), 4..12);
}

#[test]
fn the_panel_stays_inside_a_low_window() {
    for (w, h) in [(1280, 360), (1280, 1000), (600, 400), (320, 480)] {
        let c = opened(w, h);
        let g = c.gif_grid();
        let r = g.panel;
        assert!(r.x >= 0 && r.y >= 0, "{w}x{h}");
        assert!(r.x + r.width as i32 <= w as i32 && r.y + r.height as i32 <= h as i32);
        let last = g.tile(g.cols - 1, c.gifs.picker.as_ref().unwrap());
        assert!(last.x + last.width as i32 <= r.x + r.width as i32 - 12);
        assert!(g.area.height >= last.height, "no whole tile at {w}x{h}");
    }
}

#[test]
fn a_search_that_failed_offers_to_try_again() {
    let mut c = opened(1280, 800);
    c.event(Event::Text("cat".into()), 0);
    c.tick_gifs(280);
    c.gif_update(Update::Results(c.gifs.serial, None));
    let r = c.gif_grid().again(c.gifs.picker.as_ref().unwrap());
    c.event(Event::Move(r.x + 5, r.y + 5), 300);
    c.event(Event::Down, 300);
    c.event(Event::Up, 300);
    c.tick_gifs(300);
    let p = c.gifs.picker.as_ref().unwrap();
    assert!(p.loading && !p.failed);
}

#[test]
fn a_reader_has_the_panel_as_the_keyboard_walks_it() {
    use crate::accessibility::{Item as Node, Snapshot};
    use accesskit::Role;
    let read = |c: &ChatScene| Snapshot::new(1., None, Some(c)).items;
    let button = |i: &&Node| i.node.role() == Role::Button;
    let mut c = opened(1280, 800);
    let tree = read(&c);
    // The dialog, its field with the keyboard, the way out, then the words.
    let names: Vec<_> = tree[..5]
        .iter()
        .map(|i| i.node.label().or(i.node.value()).unwrap())
        .collect();
    let panel = [
        web!("gif.browser"),
        "Szukaj w serwisie Orbit",
        web!("gif.close"),
        web!("gif.popular"),
        web!("gif.sendImmediately"),
    ];
    assert_eq!(names, panel);
    assert!(tree[1].node.role() == Role::SearchInput && tree[1].focused);
    // Each GIF by its words, or by where it is from; the last of them, which
    // is out of view, comes into it when a reader goes there.
    let tiles: Vec<_> = tree.iter().filter(button).skip(1).collect();
    assert_eq!(tiles.len(), 24);
    let last = tiles[23];
    assert_eq!(last.node.label(), Some("Wyślij GIF: GIF z serwisu Orbit"));
    assert!(last.focus(None, Some(&mut c)));
    assert!(c.gifs.picker.as_ref().unwrap().scroll > 0);
    assert!(read(&c).iter().rfind(button).unwrap().focused);
    // Space sends it, and until it has gone nothing else takes a press.
    c.event(Event::Text(" ".into()), 0);
    let page = "https://orbit.example/g/star-23".to_owned();
    assert_eq!(c.take_action(), Some(Action::Send(0, page)));
    assert!(read(&c).iter().filter(button).all(|i| i.node.is_disabled()));
    assert!(!tiles[0].focus(None, Some(&mut c)));
    // One that did not go is told at once, and a search that found nothing
    // in time offers to be tried again.
    c.finish_send(0, Some("offline"));
    let told = |c: &ChatScene, words: &str| {
        let live = Some(accesskit::Live::Assertive);
        let said = |i: &Node| i.node.live() == live && i.node.label() == Some(words);
        read(c).iter().any(said)
    };
    assert!(told(&c, web!("gif.sendFailed")));
    c.event(Event::Text("kot".into()), 0);
    c.tick_gifs(280);
    c.gif_update(Update::Results(c.gifs.serial, None));
    assert!(!told(&c, web!("gif.sendFailed")) && told(&c, web!("gif.fetchFailed")));
    let again = read(&c).into_iter().rev().find(|i| button(&i)).unwrap();
    assert_eq!(again.node.label(), Some(web!("gif.retry")));
    assert!(again.focus(None, Some(&mut c)));
    c.event(Event::Key(Key::Enter), 300);
    assert!(!c.gifs.picker.as_ref().unwrap().failed);
}
