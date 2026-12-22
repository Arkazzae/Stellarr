//! The call's soundboard, as the web's `SoundboardPanel`: its head with the
//! countdown and the volume, a search on a long board, the pads, and for
//! those who manage the server the way to its sounds. The dock, the call's
//! bar and More show this one panel where `pop_hung` hangs it. It takes what
//! lands on it; a press beside it closes it and still counts where it
//! landed.
use super::*;
mod access;
use crate::{
    controls::{Place, Range, State},
    shell::{Bar, Call, CallMenu, Hung, POP_RISE},
    view::label_face,
};
use stellarr_client::voice::{Controller, problem::Seat};
use stellarr_ui::{
    icons::draw as icon,
    motion::{FAST, Pose},
    text::{Face, LineBox, in_input},
};

/// From this many sounds the panel offers a search.
const SEARCH_FROM: usize = 13;
const LEVELS: Range = Range {
    min: 0,
    max: 100,
    step: 1,
};

/// The panel's controls, in the order Tab takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    /// Back to More's list.
    Back,
    /// Shows the volume, or puts it away.
    Level,
    Volume,
    Find,
    /// A sound by its place on the board.
    Pad(usize),
    Manage,
}
/// What a press holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// A control or the ground between them.
    On(Option<Part>),
    /// The scrollbar's thumb, this far below its top.
    Thumb(i32),
}

/// The server's sounds as last read, and the panel while it is open.
#[derive(Default)]
pub(crate) struct Soundboard {
    sounds: Option<Board>,
    /// Asked for since it was last due.
    pub(in crate::chat_ops) asked: bool,
    failed: bool,
    panel: Panel,
}
#[derive(Default)]
struct Panel {
    focus: Option<Part>,
    held: Option<Held>,
    level: bool,
    search: Draft,
    scroll: i32,
}

/// Where everything in the panel is, scrolled as it stands.
struct Laid {
    hung: Hung,
    panel: Rect,
    parts: Vec<(Part, Rect)>,
    /// The middle of the volume's row.
    level: Option<f32>,
    notes: Vec<(LineBox, u32, &'static str)>,
    rule: Option<i32>,
    /// What scrolls: the pads, in More the whole panel.
    view: Rect,
    scroll: i32,
    most: i32,
    bar: Option<Bar>,
}
impl Laid {
    fn rect(&self, part: Part) -> Option<Rect> {
        self.parts.iter().find(|(p, _)| *p == part).map(|(_, r)| *r)
    }
    /// The share of a control's box that is not scrolled out of sight.
    fn seen(&self, part: Part, r: Rect) -> Option<Rect> {
        if self.hung.inside || matches!(part, Part::Pad(_)) {
            r.intersection(self.view)
        } else {
            Some(r)
        }
    }
    fn under(&self, at: Option<(i32, i32)>) -> bool {
        at.is_some_and(|(x, y)| self.panel.contains(x, y))
    }
    fn part_at(&self, at: Option<(i32, i32)>) -> Option<Part> {
        let (x, y) = at?;
        let hit = |(part, r): &&(Part, Rect)| {
            let seen = self.seen(*part, *r);
            seen.is_some_and(|r| r.contains(x, y))
        };
        self.parts.iter().find(hit).map(|(part, _)| *part)
    }
    fn pads(&self) -> impl Iterator<Item = (usize, Rect)> + '_ {
        self.parts.iter().filter_map(|&(part, r)| match part {
            Part::Pad(i) => Some((i, r)),
            _ => None,
        })
    }
}

/// The input inside the search field `r`: past its icon, inside its edge.
fn input(r: Rect) -> Rect {
    Rect::new(r.x + 33, r.y, r.width.saturating_sub(44), r.height)
}
const TYPED: Face = Face::new(13, 400);

/// Where the text in the search field starts: it moves left once the caret
/// would stand past the end.
fn text_from(at: Rect, search: &Draft) -> i32 {
    let caret = TYPED.caret_x(&search.body, search.caret);
    at.x - (caret + 2).saturating_sub(at.width) as i32
}
/// A line of a column whose heights add up to a fraction.
fn line(size: u32, hundredths: u32, top: f32) -> LineBox {
    let whole = top.floor();
    let below = ((top - whole) * 100.).round() as i32;
    LineBox::below(size, hundredths, whole as i32, below)
}
fn cooling(seconds: u64) -> String {
    tr_fmt!(
        "Następny za {seconds} s",
        "Next in {seconds} s",
        "Weiter in {seconds} s"
    )
}
fn level(lit: f32) -> u8 {
    (lit * 255.).round() as u8
}

impl ChatScene {
    /// The sounds the search leaves, by their place on the board.
    fn board_shown(&self) -> Vec<usize> {
        let b = &self.shell.board;
        let Some(board) = &b.sounds else {
            return vec![];
        };
        let needle = if board.sounds.len() < SEARCH_FROM {
            String::new()
        } else {
            b.panel.search.body.trim().to_lowercase()
        };
        let fits = |s: &Sound| {
            needle.is_empty()
                || s.name.to_lowercase().contains(&needle)
                || s.glyph.contains(&needle)
        };
        let all = board.sounds.iter().enumerate();
        all.filter(|(_, s)| fits(s)).map(|(i, _)| i).collect()
    }
    /// What stands in place of the pads.
    fn board_note(&self, shown: usize) -> Option<&'static str> {
        let b = &self.shell.board;
        match &b.sounds {
            None if b.failed => Some(web!("soundboard.loadFailed")),
            None => Some(web!("common.loading")),
            Some(board) if board.sounds.is_empty() => Some(web!("voice.soundboardEmpty")),
            Some(_) if shown == 0 => Some(web!("voice.soundboardNoMatch")),
            Some(_) => None,
        }
    }
    /// Whether a press on a pad plays it: allowed here, in a call from the
    /// moment you join, and not right after another.
    fn board_ready(&self) -> bool {
        self.shell.board.sounds.as_ref().is_some_and(|b| b.can_play)
            && self
                .voice
                .as_ref()
                .is_some_and(|v| v.current.is_some() && v.board_cooldown() == 0)
    }

    /// The soundboard is open in the window in use.
    pub(crate) fn board_open(&self) -> bool {
        self.pop_here() == Some(CallMenu::Board)
    }
    /// Where it hangs, while its call and its button are there and nothing
    /// lies over them.
    fn board_hung(&self) -> Option<Hung> {
        if !self.board_open() {
            return None;
        }
        let covered = self.shell.share_warning
            || self.screen_full()
            || !self.in_popout()
                && !self.stage_fullscreen()
                && (self.appearance.open
                    || self.tools.is_open()
                    || self.sheet.open
                    || self.gallery_open()
                    || self.clip_fullscreen());
        let channel = self.live.is_some()
            && self.kept_call().is_some_and(|v| {
                v.direct().is_none() && !matches!(v.lost(), Some(Seat::Direct { .. }))
            });
        self.pop_hung().filter(|_| channel && !covered)
    }
    pub(crate) fn board_panel(&self) -> Option<Rect> {
        self.board_layout().map(|l| l.panel)
    }
    /// Opens it at the control that was pressed, as if for the first time.
    pub(crate) fn open_board(&mut self) {
        let own = self.in_popout();
        self.shell.pop.open(CallMenu::Board, own);
        self.shell.board.panel = Panel::default();
        // What was read may be from before this call.
        self.shell.board.asked = false;
    }
    /// Closes it; `back` gives the keyboard to the control that opened it.
    fn close_board(&mut self, back: bool) {
        let inside = self.board_hung().is_some_and(|h| h.inside);
        self.shell.pop.menu = None;
        if self.shell.board.panel.focus == Some(Part::Find) {
            self.preedit.clear();
        }
        self.shell.board.panel = Panel::default();
        if !back {
            return;
        }
        if !self.stage_panel() {
            self.set_rail_focus(Some(Control::Call(Call::Board)));
        } else if inside {
            self.focus_stage(Control::Call(Call::Menu(CallMenu::More)));
        } else {
            self.focus_stage(Control::Tune(24, true));
        }
    }
    /// It goes with the call, with its button and under what opens over it.
    pub(crate) fn settle_board(&mut self) {
        let settle = |c: &mut Self| {
            if c.board_open() && c.board_hung().is_none() {
                c.close_board(false);
            }
        };
        if self.shell.pop.menu != Some(CallMenu::Board) {
            return;
        }
        if self.shell.pop.popout && !self.in_popout() {
            self.with_popout(settle);
        } else {
            settle(self);
        }
    }

    /// Whether the server's sounds are due to be read: for the open panel,
    /// and once for a call, so the panel opens on them.
    pub(in crate::chat_ops) fn board_wanted(&self) -> bool {
        let b = &self.shell.board;
        let call = || {
            self.voice
                .as_ref()
                .is_some_and(|v| v.current.is_some() && v.direct().is_none())
        };
        let open = self.shell.pop.menu == Some(CallMenu::Board);
        !b.asked && (open || b.sounds.is_none() && call())
    }
    /// The server's sounds arrived. The keyboard and a held press stay on
    /// the sound they were on.
    pub(in crate::chat_ops) fn take_sounds(&mut self, sounds: Result<Board, &'static str>) {
        let b = &mut self.shell.board;
        b.failed = sounds.is_err();
        let Ok(new) = sounds else { return };
        let old = b.sounds.take();
        let moved = |part: Option<Part>| match part {
            Some(Part::Pad(i)) => {
                let id = &old.as_ref()?.sounds.get(i)?.id;
                new.sounds.iter().position(|s| s.id == *id).map(Part::Pad)
            }
            part => part,
        };
        b.panel.focus = moved(b.panel.focus);
        if let Some(Held::On(part)) = &mut b.panel.held {
            *part = moved(*part);
        }
        b.sounds = Some(new);
    }

    fn board_layout(&self) -> Option<Laid> {
        let hung = self.board_hung()?;
        let b = &self.shell.board;
        let board = b.sounds.as_ref();
        let (coarse, inside) = (self.shell.coarse, hung.inside);
        // More's border and 8 px, or 4 px and no border.
        let pad = if inside { 9 } else { 4 };
        let (button, tall): (u32, u32) = if coarse || inside { (44, 44) } else { (28, 38) };
        let head = if inside { 50 } else { (button + 4).max(36) } as f32;
        let slider = if coarse { 44. } else { 19.2 };
        let field = if coarse { 44 } else { 32 };
        let find = board.is_some_and(|b| b.sounds.len() >= SEARCH_FROM);
        let shown = self.board_shown();
        let note = self.board_note(shown.len());
        let locked = board
            .filter(|b| !b.can_play && !b.sounds.is_empty())
            .map(|_| web!("voice.soundboardLocked"));
        let manage = board.is_some_and(|b| b.can_manage);
        let row = if coarse { 44. } else { 36.8 };
        let grid = (shown.len().div_ceil(2) as u32 * (tall + 2)).saturating_sub(2) as f32;
        // The lines of both notes, and the height of all but the pads.
        let flow = |inner: u32| {
            let wrap = |size, text: Option<&'static str>| -> Vec<&'static str> {
                let face = Face::new(size, 400);
                let wrap = |text| face.wrap(text, inner.saturating_sub(16));
                text.into_iter().flat_map(wrap).collect()
            };
            let (locked, note) = (wrap(12, locked), wrap(13, note));
            let mut fixed = 2. * pad as f32 + head;
            if b.panel.level {
                fixed += 10. + slider;
            }
            if find {
                fixed += (field + 6) as f32;
            }
            if !locked.is_empty() {
                fixed += 16.8 * locked.len() as f32 + 8.;
            }
            if !note.is_empty() {
                fixed += 18.85 * note.len() as f32 + 14.;
            }
            if manage {
                fixed += 9. + row;
            }
            (locked, note, fixed)
        };
        let room = hung.most as f32;
        let mut inner = hung.width.saturating_sub(2 * pad);
        let (mut locked, mut note, mut fixed) = flow(inner);
        let (height, high) = if inside {
            if !coarse && fixed + grid > room {
                inner = inner.saturating_sub(8);
                (locked, note, fixed) = flow(inner);
            }
            ((fixed + grid).min(room), grid)
        } else {
            let rows = 6.5 * tall as f32 + 12.;
            let high = grid.min(rows.min(room - fixed).max(tall as f32));
            (fixed + high, high)
        };
        let most = (fixed + grid - height).ceil().max(0.) as i32;
        let scroll = b.panel.scroll.clamp(0, most);

        let px = |y: f32| y.round() as i32;
        let top = hung.bottom as f32 - height;
        let panel = Rect::new(
            hung.x,
            px(top),
            hung.width,
            (hung.bottom - px(top)).max(0) as u32,
        );
        let left = hung.x + pad as i32;
        let end = left + inner as i32;
        let across = |y: f32, h: f32| Rect::new(left, px(y), inner, (px(y + h) - px(y)) as u32);
        let mut y = top + pad as f32 - if inside { scroll as f32 } else { 0. };
        let mut parts = vec![];
        let mut notes = vec![];
        if inside {
            parts.push((Part::Back, Rect::new(left + 2, px(y), 44, 44)));
            parts.push((Part::Level, Rect::new(end - 44, px(y), 44, 44)));
        } else {
            let at = px(y + (head - button as f32) / 2.);
            let x = end - 2 - button as i32;
            parts.push((Part::Level, Rect::new(x, at, button, button)));
        }
        y += head;
        let level = b.panel.level.then(|| {
            let middle = y + 2. + slider / 2.;
            let high = if coarse { 44 } else { 20 };
            let r = Rect::new(
                left + 30,
                px(middle - high as f32 / 2.),
                inner.saturating_sub(82),
                high,
            );
            parts.push((Part::Volume, r));
            y += 10. + slider;
            middle
        });
        if find {
            let r = Rect::new(left + 4, px(y), inner.saturating_sub(8), field);
            parts.push((Part::Find, r));
            y += (field + 6) as f32;
        }
        for text in &locked {
            notes.push((line(12, 1680, y), 12, *text));
            y += 16.8;
        }
        if !locked.is_empty() {
            y += 8.;
        }
        if !note.is_empty() {
            y += 4.;
            for text in &note {
                notes.push((line(13, 1885, y), 13, *text));
                y += 18.85;
            }
            y += 10.;
        }
        let view = if inside {
            Rect::new(
                panel.x + 1,
                panel.y + 1,
                panel.width.saturating_sub(2),
                panel.height.saturating_sub(2),
            )
        } else {
            across(y, high)
        };
        let bar = (most > 0 && !coarse).then(|| Bar {
            view,
            tall: view.height as i32 + most,
            at: scroll,
        });
        let wide = if bar.is_some() && !inside {
            inner.saturating_sub(8)
        } else {
            inner
        };
        let cell = wide.saturating_sub(4) / 2;
        let first = y - if inside { 0. } else { scroll as f32 };
        for (n, &i) in shown.iter().enumerate() {
            let x = if n % 2 == 0 {
                left
            } else {
                left + (wide - cell) as i32
            };
            let at = first + (n as u32 / 2 * (tall + 2)) as f32;
            parts.push((Part::Pad(i), Rect::new(x, px(at), cell, tall)));
        }
        y += high;
        let rule = manage.then(|| {
            parts.push((Part::Manage, across(y + 9., row)));
            px(y + 4.)
        });
        Some(Laid {
            hung,
            panel,
            parts,
            level,
            notes,
            rule,
            view,
            scroll,
            most,
            bar,
        })
    }

    /// Input while the panel is open, before anything under it. False leaves
    /// it to the rest of the window.
    pub(crate) fn soundboard_event(&mut self, e: &Event) -> bool {
        self.settle_board();
        let Some(l) = self.board_layout() else {
            return false;
        };
        let under = l.under(self.pointer);
        match e {
            Event::Move(x, y) => self.board_moved(&l, *x, *y),
            Event::Down if under => {
                self.board_pressed(&l);
                true
            }
            Event::Up => {
                let held = self.shell.board.panel.held.take();
                if let Some(Held::On(Some(part))) = held
                    && l.part_at(self.pointer) == Some(part)
                {
                    self.board_activate(part)
                }
                held.is_some()
            }
            Event::Secondary => under,
            Event::Scroll(by) if under => {
                let to = l.scroll + (*by).clamp(-640, 640) as i32;
                self.shell.board.panel.scroll = to.clamp(0, l.most);
                true
            }
            Event::Blur | Event::Leave => {
                self.shell.board.panel.held = None;
                false
            }
            Event::Tab { reverse } => {
                let focus = self.shell.board.panel.focus;
                let at = l.parts.iter().position(|(p, _)| Some(*p) == focus);
                let (n, step) = (l.parts.len(), if *reverse { l.parts.len() - 1 } else { 1 });
                let next = at.map_or(if *reverse { n - 1 } else { 0 }, |i| (i + step) % n);
                self.board_take_keys();
                self.board_reach(&l, l.parts[next].0);
                true
            }
            Event::Key(Key::Escape) => {
                let elsewhere = self.board_typing_elsewhere();
                self.close_board(!elsewhere);
                true
            }
            Event::Key(
                Key::Talk(_)
                | Key::VoiceMute
                | Key::VoiceDeafen
                | Key::VoiceLeave
                | Key::VoiceStopVideo
                | Key::VoicePanel
                | Key::VoiceCommand(_)
                | Key::Find,
            ) => false,
            Event::Key(_) | Event::Extend(_) | Event::Text(_) | Event::Preedit(_) => {
                !self.board_typing_elsewhere() && self.board_pressed_key(&l, e)
            }
            _ => false,
        }
    }
    /// A field of the main window has the keyboard, or the settings over it,
    /// not the panel.
    fn board_typing_elsewhere(&self) -> bool {
        let there = self.typing() || self.account_sheet_in_front();
        self.shell.board.panel.focus.is_none() && !self.in_popout() && there
    }
    /// What has the keyboard under the panel gives it up.
    pub(crate) fn board_take_keys(&mut self) {
        self.blur_panel();
        self.blur_activity();
        if !self.in_popout() {
            self.drop_rest_keys();
        }
        self.drop_stage_keys();
        self.focus.pressed = None;
        self.preedit.clear();
    }
    /// Puts the keyboard on a control and scrolls it into sight.
    fn board_reach(&mut self, l: &Laid, part: Part) {
        let p = &mut self.shell.board.panel;
        p.focus = Some(part);
        p.scroll = l.scroll;
        if !l.hung.inside && !matches!(part, Part::Pad(_)) {
            return;
        }
        let Some(r) = l.rect(part) else { return };
        let edge = if l.hung.inside { 8 } else { 0 };
        let over = l.view.y + edge - r.y;
        let below = r.y + r.height as i32 + edge - l.view.y - l.view.height as i32;
        let by = if over > 0 { -over } else { below.max(0) };
        p.scroll = (l.scroll + by).clamp(0, l.most);
    }
    fn board_set_level(&mut self, to: i32) {
        if let Some(v) = &mut self.voice
            && i32::from(v.board_volume()) != to
        {
            v.set_board_volume(to.clamp(0, 100) as u8)
        }
    }
    /// The place in the search's text under `x`.
    fn board_caret(&self, l: &Laid, x: i32) -> usize {
        let search = &self.shell.board.panel.search;
        l.rect(Part::Find).map_or(search.caret, |r| {
            let from = text_from(input(r), search);
            TYPED.caret_at(&search.body, (x - from).max(0) as u32)
        })
    }
    fn board_pressed(&mut self, l: &Laid) {
        let Some((x, y)) = self.pointer else { return };
        self.board_take_keys();
        let bar = l.bar.filter(|b| b.track().contains(x, y));
        let part = l.part_at(self.pointer).filter(|_| bar.is_none());
        let caret = self.board_caret(l, x);
        let p = &mut self.shell.board.panel;
        p.focus = part;
        p.scroll = l.scroll;
        p.held = Some(Held::On(part));
        if let Some(bar) = bar {
            let thumb = bar.thumb();
            if thumb.contains(x, y) {
                p.held = Some(Held::Thumb(y - thumb.y));
            } else {
                p.scroll = bar.paged(y);
            }
        }
        match part {
            Some(Part::Volume) => self.board_slid(l, x),
            Some(Part::Find) => (p.search.caret, p.search.anchor) = (caret, None),
            _ => {}
        }
    }
    fn board_slid(&mut self, l: &Laid, x: i32) {
        if let Some(r) = l.rect(Part::Volume) {
            self.board_set_level(LEVELS.plain_at(r, x));
        }
    }
    /// The pointer moved with something held. Nothing held leaves the move
    /// to what lights up under it, the panel's own ground included.
    fn board_moved(&mut self, l: &Laid, x: i32, y: i32) -> bool {
        let caret = self.board_caret(l, x);
        let p = &mut self.shell.board.panel;
        match p.held {
            Some(Held::On(Some(Part::Volume))) => self.board_slid(l, x),
            Some(Held::On(Some(Part::Find))) => {
                p.search.anchor = Some(p.search.anchor.unwrap_or(p.search.caret));
                p.search.caret = caret;
            }
            Some(Held::Thumb(grab)) => {
                if let Some(bar) = &l.bar {
                    p.scroll = bar.under(y - grab);
                }
            }
            _ => return false,
        }
        self.pointer = Some((x, y));
        true
    }
    fn board_activate(&mut self, part: Part) {
        match part {
            Part::Back => {
                let own = self.in_popout();
                self.shell.pop.open(CallMenu::More, own);
                if self.keyboard_led() {
                    self.focus_stage(Control::Call(Call::More(0)));
                }
            }
            Part::Level => {
                let p = &mut self.shell.board.panel;
                p.level = !p.level;
            }
            Part::Volume | Part::Find => {}
            Part::Pad(i) => {
                if !self.board_ready() {
                    return;
                }
                let (Some(v), Some(board)) = (&mut self.voice, &self.shell.board.sounds) else {
                    return;
                };
                let Some(sound) = board.sounds.get(i) else {
                    return;
                };
                if let Err(e) = v.board_play(&sound.id, board) {
                    self.notice(language::worker_message(e));
                }
            }
            Part::Manage => {
                self.close_board(false);
                self.manage_sounds();
            }
        }
    }
    /// The sounds in the server's settings, in the main window, over the
    /// stage.
    pub(crate) fn manage_sounds(&mut self) {
        if let Some(p) = self.shell.popout.as_mut().filter(|p| p.active) {
            p.sounds = true;
            return;
        }
        self.leave_full_screen();
        self.open_server_settings(sheet::Pane::Sounds);
    }
    /// A key for the panel, or text for its search, which takes it from
    /// wherever the keyboard is in the panel.
    fn board_pressed_key(&mut self, l: &Laid, e: &Event) -> bool {
        let focus = self.shell.board.panel.focus;
        if focus == Some(Part::Find) && self.board_edit(l, e) {
            return true;
        }
        let pads: Vec<_> = l.pads().collect();
        match (e, focus) {
            (
                Event::Key(key @ (Key::Left | Key::Right | Key::Up | Key::Down)),
                Some(Part::Pad(i)),
            ) if !pads.is_empty() => {
                let step = match key {
                    Key::Left => -1,
                    Key::Right => 1,
                    Key::Up => -2,
                    _ => 2,
                };
                let at = pads.iter().position(|(n, _)| *n == i).unwrap_or(0);
                let to = at.saturating_add_signed(step).min(pads.len() - 1);
                self.board_reach(l, Part::Pad(pads[to].0));
            }
            (Event::Key(key @ (Key::Left | Key::Right)), Some(Part::Volume)) => {
                let now = self.voice.as_ref().map_or(0, |v| v.board_volume());
                let by = if *key == Key::Left { -5 } else { 5 };
                self.board_set_level((i32::from(now) + by).clamp(0, 100));
            }
            (
                Event::Key(key @ (Key::PageUp | Key::PageDown | Key::Home | Key::End)),
                Some(Part::Volume),
            ) => {
                let now = self.voice.as_ref().map_or(0, |v| v.board_volume());
                if let Some(to) = LEVELS.key(i32::from(now), *key) {
                    self.board_set_level(to);
                }
            }
            (Event::Key(Key::Down), _) if !pads.is_empty() => {
                let first = pads.iter().find(|(_, r)| r.y >= l.view.y);
                let (i, _) = first.unwrap_or(&pads[0]);
                self.board_take_keys();
                self.board_reach(l, Part::Pad(*i));
            }
            (Event::Key(Key::Enter | Key::Submit), Some(part)) => self.board_activate(part),
            (Event::Text(text), Some(part)) if text == " " => self.board_activate(part),
            (Event::Text(text), _) if text != " " && l.rect(Part::Find).is_some() => {
                self.board_take_keys();
                self.shell.board.panel.focus = Some(Part::Find);
                self.board_type(text);
            }
            _ => return focus.is_some(),
        }
        true
    }
    /// The search's own keys. False for the one that leads out to the pads.
    fn board_edit(&mut self, l: &Laid, e: &Event) -> bool {
        let Some(r) = l.rect(Part::Find) else {
            return false;
        };
        let composing = !self.preedit.is_empty();
        let p = &mut self.shell.board.panel;
        let (key, extend) = match e {
            Event::Preedit(text) => {
                self.preedit.clone_from(text);
                return true;
            }
            Event::Text(text) => {
                self.preedit.clear();
                self.board_type(text);
                return true;
            }
            // While something is composed, the keys belong to it.
            _ if composing => return true,
            Event::Key(Key::Down) => return false,
            Event::Key(Key::Up | Key::Enter | Key::Submit) => return true,
            Event::Key(key) => (*key, false),
            Event::Extend(key) => (*key, true),
            _ => return false,
        };
        if let Some(text) = p.search.key_at(input(r), Hand::ONE, key, extend) {
            self.action = Some(Action::Copy(text));
        }
        if key.erases() || key == Key::Cut {
            self.shell.board.panel.scroll = 0;
        }
        true
    }
    fn board_type(&mut self, text: &str) {
        let p = &mut self.shell.board.panel;
        let mut text = text.replace(['\n', '\r', '\t'], " ");
        text.retain(|c| !c.is_control());
        p.search.insert_limited(&text, 128);
        p.scroll = 0;
    }

    /// The panel's volume while it is out: its field and the share it is at.
    pub(crate) fn board_range(&self) -> Option<(Rect, f32)> {
        if !self.shell.board.panel.level {
            return None;
        }
        let r = self.board_layout()?.rect(Part::Volume)?;
        let level = self.voice.as_ref()?.board_volume();
        Some((self.board_field(r), f32::from(level) / 100.))
    }
    /// The volume's own box in its row: the web gives it 18 px, or a
    /// finger's 44.
    fn board_field(&self, r: Rect) -> Rect {
        if self.shell.coarse {
            return r;
        }
        Rect::new(r.x, r.y + r.height as i32 / 2 - 9, r.width, 18)
    }
    /// The pointer holds the panel's volume.
    pub(crate) fn board_volume_held(&self) -> bool {
        let held = self.shell.board.panel.held;
        held == Some(Held::On(Some(Part::Volume)))
    }
    /// The pointer over the panel; None leaves it to what is under it.
    pub(crate) fn board_cursor(&self) -> Option<Cursor> {
        let l = self.board_layout()?;
        let held = self.shell.board.panel.held;
        if held == Some(Held::On(Some(Part::Find))) {
            return Some(Cursor::Text);
        }
        if !l.under(self.pointer) {
            return None;
        }
        Some(match l.part_at(self.pointer) {
            Some(Part::Find) => Cursor::Text,
            Some(Part::Pad(_)) if !self.board_ready() => Cursor::Default,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        })
    }
    /// The caret in the search, for the input method's window.
    pub(crate) fn board_ime(&self) -> Option<(i32, i32)> {
        let p = &self.shell.board.panel;
        if p.focus != Some(Part::Find) {
            return None;
        }
        let r = self.board_layout()?.rect(Part::Find)?;
        let at = input(r);
        let x = text_from(at, &p.search) + TYPED.caret_x(&p.search.body, p.search.caret) as i32;
        Some((x, r.y + r.height as i32))
    }

    pub(crate) fn paint_board(&self, s: &mut Surface) {
        let Some(l) = self.board_layout() else { return };
        if l.hung.inside {
            self.paint_more(s, l.panel, |s| self.paint_board_panel(s, &l));
        } else {
            let pose = s.play("board.panel", (), &POP_RISE);
            s.group(pose, l.panel, |s| {
                s.shadow(l.panel, 14, 8, 24, self.appearance.tones.elev_drawer);
                s.rounded(l.panel, 14, PANEL);
                self.paint_board_panel(s, &l);
            });
        }
        if let Some((part, at, words)) = self.board_title(&l) {
            self.title_note(s, ("board", part), at, words)
        }
    }
    /// What a resting mouse is told: a sound's whole name, which its pad may
    /// cut, and what the speaker in the head does.
    fn board_title(&self, l: &Laid) -> Option<(Part, Rect, &str)> {
        let b = &self.shell.board;
        if self.shell.coarse || b.panel.held.is_some() {
            return None;
        }
        let part = l.part_at(self.pointer)?;
        let words = match part {
            Part::Level => web!("voice.soundboardVolume"),
            Part::Pad(i) => b.sounds.as_ref()?.sounds.get(i)?.name.as_str(),
            _ => return None,
        };
        Some((part, l.seen(part, l.rect(part)?)?, words))
    }
    fn paint_board_panel(&self, s: &mut Surface, l: &Laid) {
        let Some(v) = self.voice.as_ref() else { return };
        // A clip under way fills its pad, and the countdown counts, by this
        // window's own frames.
        if let Some(now) = s.now() {
            if v.board_animating() {
                s.wake(now + 40)
            } else if v.board_cooldown() > 0 {
                s.wake(now + 250)
            }
        }
        let clip = if l.hung.inside { l.view } else { l.panel };
        s.with_clip(clip, |s| {
            self.paint_board_head(s, l, v.board_cooldown());
            if let (Some(middle), Some(r)) = (l.level, l.rect(Part::Volume)) {
                self.paint_board_level(s, middle, r, v.board_volume());
            }
            if let Some(r) = l.rect(Part::Find) {
                self.paint_board_search(s, r);
            }
            let left = l.hung.x + if l.hung.inside { 17 } else { 12 };
            let end = l.panel.x + l.panel.width as i32;
            for &(at, size, text) in &l.notes {
                let ink = if size == 12 { DIM } else { BODY };
                label_face(s, left, at, end, text, Face::new(size, 400), ink);
            }
            s.with_clip(l.view, |s| self.paint_board_pads(s, l, v));
            if let (Some(rule), Some(r)) = (l.rule, l.rect(Part::Manage)) {
                let line = Rect::new(r.x + 6, rule, r.width.saturating_sub(12), 1);
                s.border_start(line, self.appearance.tones.line_subtle);
                self.paint_board_manage(s, l, r);
            }
            if let Some(bar) = &l.bar {
                let held = matches!(self.shell.board.panel.held, Some(Held::Thumb(_)));
                let hot = held
                    || self
                        .pointer
                        .is_some_and(|(x, y)| bar.thumb().contains(x, y));
                let ink = if hot {
                    self.appearance.tones.line_strong
                } else {
                    LINE
                };
                s.fill(bar.mark(), ink);
            }
        });
    }
    /// How far a button is lit: under the pointer, or with the volume out.
    fn board_lit(&self, s: &mut Surface, l: &Laid, part: Part) -> u8 {
        let on = part == Part::Level && self.shell.board.panel.level;
        let hot = on || l.part_at(self.pointer) == Some(part);
        level(s.ease("board.lit", part, if hot { 1f32 } else { 0. }, FAST))
    }
    /// The outline while the keyboard is on `part`.
    fn board_ring(&self, s: &mut Surface, part: Part, r: Rect, radius: u32) {
        if self.keyed(self.shell.board.panel.focus == Some(part)) {
            self.rail_ring(s, r, radius, -2, true);
        }
    }
    fn paint_board_button(&self, s: &mut Surface, l: &Laid, part: Part, look: (&str, u32, Color)) {
        let Some(r) = l.rect(part) else { return };
        let (glyph, size, rest) = look;
        let radius = if part == Part::Back { 6 } else { 10 };
        let lit = self.board_lit(s, l, part);
        self.rail_wash(s, r, radius, OVER, lit);
        let inset = (r.width as i32 - size as i32) / 2;
        let ink = self.rail_lit(rest, INK, lit);
        icon(s, glyph, r.x + inset, r.y + inset, size, ink);
        self.board_ring(s, part, r, radius);
    }
    fn paint_board_head(&self, s: &mut Surface, l: &Laid, cooldown: u64) {
        let Some(button) = l.rect(Part::Level) else {
            return;
        };
        let mut end = button.x - 4;
        if cooldown > 0 {
            let text = cooling(cooldown);
            let face = Face::new(12, 400).tabular();
            let x = end - face.width(&text) as i32;
            let at = LineBox::centred(12, button.y, button.height);
            face.draw(s, x, at, &text, DIM);
            end = x - 8;
        }
        let (x, size) = match l.rect(Part::Back) {
            Some(back) => (back.x + back.width as i32 + 8, 14),
            None => (l.panel.x + 12, 13),
        };
        let at = LineBox::centred(size, button.y, button.height);
        let title = web!("voice.soundboard");
        label_face(s, x, at, end, title, Face::new(size, 600), INK);
        self.paint_board_button(s, l, Part::Back, ("caretL", 14, BODY));
        self.paint_board_button(s, l, Part::Level, ("speaker", 16, DIM));
    }
    fn paint_board_level(&self, s: &mut Surface, middle: f32, r: Rect, volume: u8) {
        let p = &self.shell.board.panel;
        icon(
            s,
            "speaker",
            r.x - 22,
            (middle - 7.).round() as i32,
            14,
            DIM,
        );
        let at = State {
            hot: self.pointer.is_some_and(|(x, y)| r.contains(x, y)),
            down: self.board_volume_held(),
            focus: self.keyed(p.focus == Some(Part::Volume)),
            off: false,
        };
        let (field, share) = (self.board_field(r), f32::from(volume) / 100.);
        let kit = self.kit(Place::Room, PANEL);
        kit.range(s, field, share, self.pointer, at);
        let (text, face) = (format!("{volume}%"), Face::new(12, 400).tabular());
        let x = r.x + r.width as i32 + 44 - face.width(&text) as i32;
        face.draw(s, x, line(12, 1920, middle - 9.6), &text, DIM);
    }
    fn paint_board_search(&self, s: &mut Surface, r: Rect) {
        let p = &self.shell.board.panel;
        let typing = p.focus == Some(Part::Find);
        s.rounded(r, 10, FIELD);
        s.border(r, 10, 1, if typing { BRAND } else { LINE });
        icon(
            s,
            "search",
            r.x + 11,
            r.y + r.height as i32 / 2 - 7,
            14,
            DIM,
        );
        let at = input(r);
        let y = at.y + in_input(13, at.height);
        s.with_clip(at, |s| {
            let caret = |s: &mut Surface, x: i32| {
                if typing && self.caret_lit(s) {
                    s.fill(Rect::new(x, y, 1, 17), INK)
                }
            };
            let preedit = if typing { self.preedit.as_str() } else { "" };
            if p.search.body.is_empty() && preedit.is_empty() {
                TYPED.draw(s, at.x, y, web!("voice.soundboardSearch"), DIM);
                return caret(s, at.x);
            }
            let x = text_from(at, &p.search);
            let place = |i| x + TYPED.caret_x(&p.search.body, i) as i32;
            let picked = p.search.selection();
            if typing && !picked.is_empty() {
                let (a, b) = (place(picked.start), place(picked.end));
                s.fill(Rect::new(a, y, (b - a).max(0) as u32, 17), BRAND);
            }
            let (before, after) = p.search.body.split_at(p.search.caret);
            let words = format!("{before}{preedit}{after}");
            let at = before.len() + preedit.len();
            TYPED.draw(s, x, y, &words, INK);
            caret(s, x + TYPED.caret_left(&words, at) as i32);
        });
    }
    fn paint_board_pads(&self, s: &mut Surface, l: &Laid, v: &Controller) {
        let Some(board) = &self.shell.board.sounds else {
            return;
        };
        let ready = self.board_ready();
        let pointed = l
            .part_at(self.pointer)
            .filter(|_| ready && !self.shell.coarse);
        // The glyphs of pads that cannot be pressed step back together.
        let mut back = vec![];
        let glyph = |s: &mut Surface, glyph: &str, r: Rect, ink: Color| {
            // Letters have no cut of the web's 17 px; half a pixel off does.
            let face = if glyph.chars().any(char::is_alphanumeric) {
                Face::new(16, 400).and_a_half()
            } else {
                Face::new(17, 650)
            };
            let x = r.x + 18 - face.width(glyph) as i32 / 2;
            face.draw(
                s,
                x,
                LineBox::centred_in(17, 1700, r.y, r.height),
                glyph,
                ink,
            );
        };
        for (i, r) in l.pads() {
            if r.intersection(l.view).is_none() {
                continue;
            }
            let part = Part::Pad(i);
            let sound = &board.sounds[i];
            let playing = v.board_progress(&sound.id);
            let hot = pointed == Some(part);
            let lit = s.ease("board.lit", part, if hot { 1f32 } else { 0. }, FAST);
            self.rail_wash(s, r, 10, OVER, level(lit));
            let ink = if playing.is_some() {
                LILAC
            } else if !ready {
                DIM
            } else if hot {
                INK
            } else {
                BODY
            };
            let ink = s.ease("board.ink", part, ink, FAST);
            if let Some(run) = playing {
                let done = Rect::new(r.x, r.y, (r.width as f32 * run).round() as u32, r.height);
                let fill = self.appearance.tones.accent_soft;
                s.with_clip(done, |s| s.rounded(r, 10, fill));
            }
            if ready || playing.is_some() {
                glyph(s, &sound.glyph, r, ink);
            } else {
                back.push((i, r, ink));
            }
            let end = r.x + r.width as i32 - 8;
            let at = LineBox::centred(13, r.y, r.height);
            label_face(s, r.x + 36, at, end, &sound.name, Face::new(13, 400), ink);
            self.board_ring(s, part, r, 10);
        }
        if !back.is_empty() {
            s.group(Pose::faded(0.5), l.view, |s| {
                for (i, r, ink) in back {
                    glyph(s, &board.sounds[i].glyph, r, ink);
                }
            });
        }
    }
    fn paint_board_manage(&self, s: &mut Surface, l: &Laid, r: Rect) {
        let lit = self.board_lit(s, l, Part::Manage);
        self.rail_wash(s, r, 10, OVER, lit);
        let empty = self
            .shell
            .board
            .sounds
            .as_ref()
            .is_some_and(|b| b.sounds.is_empty());
        let (glyph, words) = if empty {
            ("plus", web!("settings.addSound"))
        } else {
            ("sliders", web!("voice.manageSounds"))
        };
        let top = r.y + r.height.div_ceil(2) as i32 - 8;
        icon(s, glyph, r.x + 8, top, 16, DIM);
        let end = r.x + r.width as i32 - 8;
        let at = LineBox::centred(13, r.y, r.height);
        let ink = self.rail_lit(BODY, INK, lit);
        label_face(s, r.x + 33, at, end, words, Face::new(13, 400), ink);
        self.board_ring(s, Part::Manage, r, 10);
    }
}

#[cfg(test)]
mod tests;
