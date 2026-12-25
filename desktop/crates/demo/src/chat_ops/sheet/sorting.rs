//! What is carried by its handle in the settings: a channel or a section,
//! whose places are in [`super::channels`], and a sound of the soundboard,
//! whose are in [`super::sounds`]. The pointer lifts a handle once it moved
//! away from where it was pressed. Space lifts a channel or a section too:
//! the arrows step through its places, Space or Enter drops it and Escape
//! puts it back.
use super::channels::{At, order, shown};
use super::frame::Frame;
use super::*;
use crate::shell::slots::edge_speed;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Sort {
    Room(String),
    Section(String),
    Sound(String),
}
/// A handle that is pressed or carried.
pub(super) struct Drag {
    sort: Sort,
    start: (i32, i32),
    /// Whether it is on its way: a press alone moves nothing yet.
    active: bool,
    /// The place the keyboard has it over.
    keys: Option<usize>,
    /// The place it was over when that was last told.
    over: usize,
    /// When the column last scrolled under the pointer; 0 until it has.
    tick: u64,
    /// How far under its top it was taken hold of, and what there was to
    /// sort then.
    grip: i32,
    seen: Vec<String>,
}
impl Drag {
    pub fn sort(&self) -> &Sort {
        &self.sort
    }
    /// The sound under way, with how far under its top it is held.
    pub fn sound(&self) -> Option<(&str, i32)> {
        match &self.sort {
            Sort::Sound(id) if self.active => Some((id, self.grip)),
            _ => None,
        }
    }
    /// Where a channel or a section under way is held.
    pub fn at(&self, pointer: Option<(i32, i32)>) -> Option<At> {
        if !self.active || matches!(self.sort, Sort::Sound(_)) {
            return None;
        }
        match self.keys {
            Some(slot) => Some(At::Slot(slot)),
            None => pointer.map(|(_, y)| At::Pointer(y - self.grip)),
        }
    }
    /// Whether it came over another place since the last time.
    pub fn passed(&mut self, over: usize) -> bool {
        std::mem::replace(&mut self.over, over) != over
    }
    /// Whether this is what there was to sort when it was lifted.
    pub fn saw(&self, now: &[String]) -> bool {
        self.seen == now
    }
}

impl ChatScene {
    /// Whether something of the open pane is being carried.
    pub(crate) fn sheet_carries(&self) -> bool {
        self.sheet.drag.as_ref().is_some_and(|d| d.active)
    }
    /// Takes the pointer and keys while a handle is pressed or carried, and
    /// lifts a focused handle from the keyboard. False lets the event through.
    pub(super) fn sort_event(&mut self, e: &Event, f: &Frame, now: u64) -> bool {
        if self.sound_step(e) {
            return true;
        }
        let space = matches!(e, Event::Text(t) if t == " ");
        let Some(d) = &mut self.sheet.drag else {
            let sort = match (e, &self.sheet.focus) {
                (Event::Down | Event::Lift, _) => match self.pointer.and_then(|(x, y)| f.hit(x, y))
                {
                    Some(Hit::Grip(sort)) => sort,
                    _ => return false,
                },
                (_, Some(Hit::Grip(sort @ (Sort::Room(_) | Sort::Section(_))))) if space => {
                    sort.clone()
                }
                _ => return false,
            };
            self.press_handle(sort, !space, f);
            // A finger lifts it by holding still, before it moves.
            if matches!(e, Event::Lift)
                && let Some(d) = &mut self.sheet.drag
            {
                d.active = true;
                self.picked_up(f);
            }
            return true;
        };
        if d.keys.is_some() {
            let (dropped, taken) = match e {
                Event::Key(key @ (Key::Up | Key::Down)) => {
                    self.step_carried(f, matches!(key, Key::Down));
                    return true;
                }
                Event::Key(Key::Enter | Key::Submit) => (true, true),
                // It stays in hand.
                Event::Tab { .. } => return true,
                Event::Key(Key::Escape) => (false, true),
                Event::Down | Event::Blur => (false, false),
                _ if space => (true, true),
                _ => return false,
            };
            self.let_handle_go(f, dropped, now);
            return taken;
        }
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if d.active {
                    self.carried_on(f);
                } else if far(d.start, (*x, *y)) {
                    d.active = true;
                    self.picked_up(f);
                }
                true
            }
            Event::Up => {
                self.let_handle_go(f, true, now);
                self.sheet.pressed = None;
                true
            }
            Event::Key(Key::Escape) => {
                self.let_handle_go(f, false, now);
                true
            }
            Event::Down | Event::Leave | Event::Blur => {
                self.let_handle_go(f, false, now);
                false
            }
            Event::Scroll(_) | Event::Wheel(_) => false,
            _ => d.active,
        }
    }
    /// While the pointer carries a handle near the top or bottom of the
    /// column, the column scrolls under it, as the web's list does: faster
    /// towards the edge, up to 14 px a frame. True while it can still move.
    pub(crate) fn sheet_tick(&mut self, now: u64) -> bool {
        let d = self.sheet.drag.as_ref();
        if !d.is_some_and(|d| d.active && d.keys.is_none()) {
            return false;
        }
        let Some((_, y)) = self.pointer else {
            return false;
        };
        let f = self.sheet_frame();
        let speed = edge_speed(y - f.body.y, f.body.height as i32);
        let Some(d) = self.sheet.drag.as_mut() else {
            return false;
        };
        // Frames are counted from the last step, so a slow frame scrolls as
        // far as the frames it stands for, and the first one only starts.
        let frames = if d.tick == 0 {
            0
        } else {
            (now.saturating_sub(d.tick) / 16).min(4) as i32
        };
        if speed == 0 {
            d.tick = 0;
            return false;
        }
        if frames > 0 || d.tick == 0 {
            d.tick = now.max(1);
        }
        let next = (self.sheet.scroll + speed * frames).clamp(0, f.max);
        if std::mem::replace(&mut self.sheet.scroll, next) != next {
            let f = self.sheet_frame();
            self.carried_on(&f);
        }
        speed < 0 && next > 0 || speed > 0 && next < f.max
    }
    fn may_sort(&self, sort: &Sort) -> bool {
        match sort {
            Sort::Sound(_) => {
                self.sheet.board.as_ref().is_some_and(|b| b.can_manage)
                    && self.sheet.sound.is_none()
            }
            _ => self.can("manageChannels"),
        }
    }
    /// Takes hold of a handle: the pointer has yet to move with it, the
    /// keyboard carries it at once.
    fn press_handle(&mut self, sort: Sort, pointer: bool, f: &Frame) {
        if self.sheet.confirm.is_some() || !self.may_sort(&sort) {
            return;
        }
        let home = self.channel_at(f, &sort, At::Home).map(|lift| lift.over);
        let seen = match (&sort, &self.sheet.context) {
            (Sort::Sound(_), _) => self.sound_ids(),
            (_, Some(c)) => order(&shown(c)),
            _ => return,
        };
        let start = self.pointer.unwrap_or_default();
        let row = f.sorts.iter().find(|(_, s)| *s == sort);
        let drag = Drag {
            start,
            active: !pointer,
            keys: home.filter(|_| !pointer),
            over: home.unwrap_or_default(),
            tick: 0,
            grip: row.map_or(0, |(r, _)| start.1 - r.y),
            seen,
            sort: sort.clone(),
        };
        // A place the keyboard cannot see is none to carry from.
        if !pointer && drag.keys.is_none() {
            return;
        }
        self.sheet.focus = Some(Hit::Grip(sort));
        self.sheet.drag = Some(drag);
        if !pointer {
            self.picked_up(f);
        }
    }
    /// What was pressed is on its way.
    fn picked_up(&mut self, f: &Frame) {
        self.sheet.settling = None;
        let home = (self.sheet.drag.as_ref()).and_then(|d| self.channel_at(f, &d.sort, At::Home));
        if let Some(home) = home {
            let lifted = [
                web_form!("shell.reorderLifted"),
                web_form!("shell.sectionLifted"),
            ];
            self.tell_carried(&home, lifted);
            self.carried_on(f);
        }
    }
    /// One place up or down with the keyboard. The list scrolls just far
    /// enough to show it.
    fn step_carried(&mut self, f: &Frame, down: bool) {
        let Some(next) = self.channel_lift(f).map(|lift| lift.next(down)) else {
            return;
        };
        if let Some(d) = &mut self.sheet.drag {
            d.keys = Some(next);
        }
        self.carried_on(f);
        let (Some(lift), Some(list)) = (self.channel_lift(f), f.tree) else {
            return;
        };
        let (top, bottom) = (list.y + lift.top, list.y + lift.top + lift.tall());
        let end = f.body.y + f.body.height as i32;
        let by = if top < f.body.y {
            top - f.body.y
        } else {
            (bottom - end).max(0)
        };
        self.sheet.scroll = (self.sheet.scroll + by).clamp(0, f.max);
    }
    /// Lets go of what is held, to land where it is or back where it was.
    fn let_handle_go(&mut self, f: &Frame, dropped: bool, now: u64) {
        let sounds = self.carried_order(f).filter(|_| dropped);
        self.set_channel_down(f, dropped, now);
        if let Some((id, ids)) = sounds {
            self.order_sounds(&id, ids);
        }
    }
}
/// `ACTIVATION_DISTANCE`: whether a press travelled past the 6 px that make
/// it a drag.
fn far(from: (i32, i32), to: (i32, i32)) -> bool {
    let (x, y) = (from.0.abs_diff(to.0), from.1.abs_diff(to.1));
    x * x + y * y > 36
}
