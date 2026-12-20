#![forbid(unsafe_code)]
//! Chat UI shared by the native window, benchmarks and image exporter.
use stellarr_ui::{
    paint::{Color, Rect, Surface},
    text::{draw, width, wrap},
    timeline::Timeline,
};

const SIDE: i32 = 264;
const TOP: i32 = 76;
const FOOTER: i32 = 84;
const ROOM: Color = rgb(24, 24, 34);
const PANEL: Color = rgb(18, 18, 27);
const FIELD: Color = rgb(36, 36, 50);
const LINE: Color = rgb(53, 53, 71);
const INK: Color = rgb(241, 241, 250);
const BODY: Color = rgb(208, 208, 225);
const DIM: Color = rgb(156, 156, 180);
const BRAND: Color = rgb(111, 101, 209);
const LILAC: Color = rgb(184, 176, 255);
const MINT: Color = rgb(116, 218, 188);

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::rgb(r, g, b)
}

mod fixture;
mod live;
mod view;
pub use live::{Action, Message};
mod login;
use fixture::PEOPLE;
pub use login::{Login, LoginAction};
pub use stellarr_ui::input::{Cursor, Event, Key};
use stellarr_ui::{animation::Fade, input::Focus, layout::Layout, text::caret_at};

const CHANNELS: [&str; 4] = ["ogólny", "nocne-wypady", "fotografia", "giełda-sprzętu"];

struct Row {
    remote: Option<Box<live::Meta>>,
    author: usize,
    time: String,
    body: String,
    likes: Option<&'static str>,
}

impl Row {
    fn height(&self, column: u32) -> u32 {
        52 + 20 * wrap(&self.body, 15, column).count() as u32
            + if self.likes.is_some() { 24 } else { 0 }
    }
}

#[derive(Default)]
struct Draft {
    body: String,
    caret: usize,
}

impl Draft {
    fn edit(&mut self, key: Key) {
        let left = self.body[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let right = self.caret
            + self.body[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match key {
            Key::Left => self.caret = left,
            Key::Right => self.caret = right,
            Key::Home => self.caret = 0,
            Key::End => self.caret = self.body.len(),
            Key::Backspace => {
                self.body.drain(left..self.caret);
                self.caret = left;
            }
            Key::Delete => {
                self.body.drain(self.caret..right);
            }
            _ => {}
        }
    }
}

struct Room {
    messages: Vec<Row>,
    timeline: Timeline,
    draft: Draft,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Channel(usize),
    Previous,
    Next,
    Older,
    Logout,
    #[default]
    Input,
    Send,
}

struct Geometry {
    viewport: Rect,
    channels: [Rect; 4],
    field: Rect,
    text: Rect,
    send: Rect,
}

impl Geometry {
    fn new(w: u32, h: u32) -> Self {
        let wide = w >= 720 && h >= 410;
        let x = if wide { SIDE } else { 0 };
        let top = if wide { TOP } else { 100 };
        let width = w.saturating_sub(x as u32);
        let padding = if wide { 24 } else { 12 };
        let field = Rect::new(
            x + padding,
            h as i32 - 76,
            width.saturating_sub(2 * padding as u32),
            54,
        );
        let send = Rect::new(field.x + field.width as i32 - 45, field.y + 9, 36, 36);
        let text = Rect::new(
            field.x + 16,
            field.y + 16,
            field.width.saturating_sub(72),
            22,
        );
        let channels = if wide {
            std::array::from_fn(|i| Rect::new(14, 128 + i as i32 * 44, 236, 40))
        } else {
            Rect::new(6, 54, w.saturating_sub(12), 36).columns()
        };
        Self {
            viewport: Rect::new(x, top, width, h.saturating_sub((top + FOOTER) as u32)),
            field,
            send,
            text,
            channels,
        }
    }

    fn padding(&self) -> i32 {
        if self.viewport.x == 0 { 14 } else { 28 }
    }
    fn column(&self) -> u32 {
        self.viewport
            .width
            .saturating_sub(54 + 2 * self.padding() as u32)
            .min(590)
    }
}

pub struct ChatScene {
    rooms: Vec<Room>,
    live: Option<live::Session>,
    active: usize,
    geometry: Geometry,
    focus: Focus<Control>,
    pointer: Option<(i32, i32)>,
    fades: [Fade; 10],
    preedit: String,
}

impl ChatScene {
    pub fn new(width: u32, height: u32, rows: usize) -> Self {
        let geometry = Geometry::new(width, height);
        let rooms = (0..4)
            .map(|id| {
                let messages = fixture::messages(id, rows);
                let heights: Vec<_> = messages
                    .iter()
                    .map(|r| r.height(geometry.column()))
                    .collect();
                Room {
                    messages,
                    timeline: Timeline::new(&heights, geometry.viewport.height),
                    draft: Draft::default(),
                }
            })
            .collect();
        Self {
            live: None,
            rooms,
            geometry,
            active: 1,
            focus: Focus::default(),
            pointer: None,
            fades: [Fade::default(); 10],
            preedit: String::new(),
        }
    }

    fn room(&self) -> &Room {
        &self.rooms[self.active]
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let mut next = Geometry::new(width, height);
        if self.live.is_some() {
            let extra = if next.viewport.x == 0 { 64 } else { 16 };
            next.viewport.y += extra;
            next.viewport.height = next.viewport.height.saturating_sub(extra as u32);
        }
        for room in &mut self.rooms {
            if next.column() != self.geometry.column() {
                let heights: Vec<_> = room
                    .messages
                    .iter()
                    .map(|r| r.height(next.column()))
                    .collect();
                room.timeline.reflow(&heights, next.viewport.height);
            } else {
                room.timeline.set_viewport_height(next.viewport.height);
            }
        }
        self.geometry = next;

        self.focus.pressed = None;
        self.focus.hovered = self.pointer.and_then(|(x, y)| self.controls().hit(x, y));
        self.fades = self
            .controls()
            .0
            .map(|(id, _)| Fade::settled(self.focus.hovered == Some(id)));
    }

    pub fn scroll_by(&mut self, delta: i64) {
        self.rooms[self.active].timeline.scroll_by(delta)
    }

    fn activate(&mut self) {
        if self.live.is_some() {
            self.activate_live();
            return;
        }
        match self.focus.focused {
            Some(Control::Channel(i)) => self.active = i,
            Some(Control::Input | Control::Send) => {
                let room = &mut self.rooms[self.active];
                if room.draft.body.trim().is_empty() {
                    return;
                }
                let message = Row {
                    remote: None,
                    author: 4,
                    time: "lokalnie".into(),
                    body: std::mem::take(&mut room.draft).body,
                    likes: None,
                };
                room.timeline
                    .append(&[message.height(self.geometry.column())]);
                room.timeline.scroll_to_end();
                room.messages.push(message);
                self.focus.focused = Some(Control::Input);
            }
            _ => {}
        }
    }

    pub fn cursor(&self) -> Cursor {
        match self.focus.hovered {
            Some(Control::Input) => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }

    fn caret(&self) -> i32 {
        let draft = &self.room().draft;
        (width(&draft.body[..draft.caret], 15) + width(&self.preedit, 15)) as i32
    }

    fn origin(&self) -> i32 {
        let text = self.geometry.text;
        text.x - (self.caret() + 2 - text.width as i32).max(0)
    }

    pub fn ime_position(&self) -> Option<(i32, i32)> {
        (self.focus.focused == Some(Control::Input))
            .then(|| (self.origin() + self.caret(), self.geometry.text.y + 22))
    }

    /// Apply one input. True requests a redraw even for the final stationary frame.
    pub fn event(&mut self, event: Event, now_ms: u64) -> bool {
        let controls = self.controls();
        let focused = self.focus.focused;
        let editing = focused == Some(Control::Input);
        match event {
            Event::Move(..) | Event::Leave => {
                self.pointer = if let Event::Move(x, y) = event {
                    Some((x, y))
                } else {
                    None
                };
                let hit = self.pointer.and_then(|(x, y)| controls.hit(x, y));
                if self.focus.hovered == hit {
                    return false;
                }
                self.focus.hovered = hit;
            }
            Event::Down => {
                self.focus.press();
                if self.focus.focused == Some(Control::Input)
                    && let Some((x, _)) = self.pointer
                {
                    let pos = (x - self.origin()).max(0) as u32;
                    let draft = &mut self.rooms[self.active].draft;
                    draft.caret = caret_at(&draft.body, 15, pos);
                }
            }
            Event::Up => {
                if matches!(
                    self.focus.release(),
                    Some(
                        Control::Channel(_)
                            | Control::Send
                            | Control::Previous
                            | Control::Next
                            | Control::Older
                            | Control::Logout
                    )
                ) {
                    self.activate()
                }
            }
            Event::Blur => {
                self.focus = Focus::default();
                self.pointer = None;
            }
            Event::Tab { reverse } => {
                self.focus.pressed = None;
                self.focus.focused = controls.next(focused, reverse);
            }
            Event::Scroll(delta) => {
                let before = self.room().timeline.offset();
                self.scroll_by(delta);
                return before != self.room().timeline.offset();
            }
            Event::Preedit(value) if editing => self.preedit = value,
            Event::Text(mut value) if editing => {
                self.preedit.clear();
                value.retain(|c| !c.is_control());
                let draft = &mut self.rooms[self.active].draft;
                if self.live.is_some() && draft.body.len() + value.len() > 32768 {
                    return false;
                }
                draft.body.insert_str(draft.caret, &value);
                draft.caret += value.len();
            }
            Event::Key(Key::Escape) => {
                self.focus.focused = None;
                self.focus.pressed = None;
            }
            Event::Key(_) if !self.preedit.is_empty() => return false,
            Event::Key(Key::Enter) => self.activate(),
            Event::Key(Key::PageUp) => self.scroll_by(-i64::from(self.geometry.viewport.height)),
            Event::Key(Key::PageDown) => self.scroll_by(i64::from(self.geometry.viewport.height)),
            Event::Key(Key::Up) => self.scroll_by(-48),
            Event::Key(Key::Down) => self.scroll_by(48),
            Event::Key(key) if editing => self.rooms[self.active].draft.edit(key),
            Event::Key(Key::Home) => self.scroll_by(i64::MIN),
            Event::Key(Key::End) => self.scroll_by(i64::MAX),
            _ => return false,
        }
        if self.focus.focused != focused {
            self.preedit.clear()
        }
        for (fade, (id, _)) in self.fades.iter_mut().zip(controls.0) {
            fade.set(self.focus.hovered == Some(id), now_ms);
        }
        true
    }

    /// Sample before drawing. Request another frame only while this returns true.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        let mut running = false;
        for fade in &mut self.fades {
            running |= fade.tick(now_ms)
        }
        running
    }
}

#[cfg(test)]
mod tests;
