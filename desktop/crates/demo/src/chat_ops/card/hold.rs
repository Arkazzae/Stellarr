//! How an open card hears the pointer and the keyboard, whatever it asks.
use super::*;
use crate::editor::Clicks;

/// Where the keyboard and the press are on an open card, and how far down it
/// is scrolled.
pub(crate) struct Hold<H> {
    pub focus: Option<H>,
    pressed: Option<Under<H>>,
    pub scroll: i32,
}
#[derive(Clone, PartialEq)]
enum Under<H> {
    Stop(H),
    Beside,
}
/// What an input was for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Heard<H> {
    /// The card itself, or nothing on it.
    Used,
    /// This control was pressed, by the pointer, Enter or Space.
    Did(H),
    /// Escape, or a press beside the card.
    Out,
    /// Enter in a field, which does what the form's own button does.
    Submit,
    /// The pointer selects from one byte of the focused field's [`Entry`] to
    /// another, which gets the caret.
    Picks((usize, usize)),
    /// The keyboard came to a field by Tab, which picks what it holds.
    Picked,
    /// Typing or one of the caret's keys, for the focused field.
    Field,
}

impl<H: Clone + PartialEq> Hold<H> {
    /// A card that has just opened, with the keyboard on `focus`.
    pub fn new(focus: Option<H>) -> Self {
        Self {
            focus,
            pressed: None,
            scroll: 0,
        }
    }
    pub fn now(&self, pointer: Option<(i32, i32)>) -> Now<'_, H> {
        Now {
            pointer,
            pressed: match &self.pressed {
                Some(Under::Stop(hit)) => Some(hit),
                _ => None,
            },
            focus: self.focus.as_ref(),
        }
    }
    fn under(card: &Card<H>, pointer: Option<(i32, i32)>) -> Option<Under<H>> {
        let (x, y) = pointer?;
        if !card.at.contains(x, y) {
            return Some(Under::Beside);
        }
        let stop = card.stop(x, y).filter(|stop| !stop.off)?;
        Some(Under::Stop(stop.hit.clone()))
    }
    pub fn cursor(card: &Card<H>, pointer: Option<(i32, i32)>) -> Cursor {
        match pointer.and_then(|(x, y)| card.stop(x, y)) {
            Some(stop) if stop.off || stop.ticks() => Cursor::Default,
            Some(stop) if stop.typed() => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    /// Moves the keyboard to the card's `k`-th stop, for assistive
    /// technology.
    pub fn focus_stop(&mut self, card: &Card<H>, k: usize) -> bool {
        let Some(stop) = card.stops.get(k) else {
            return false;
        };
        self.pressed = None;
        self.reach(card, stop);
        true
    }
    fn reach(&mut self, card: &Card<H>, stop: &Stop<H>) -> Heard<H> {
        self.scroll = card.reveal(stop, self.scroll.min(card.max));
        self.focus = Some(stop.hit.clone());
        if stop.typed() {
            Heard::Picked
        } else {
            Heard::Used
        }
    }
    fn wheel(&mut self, card: &Card<H>, by: i64) {
        let at = i64::from(self.scroll.min(card.max));
        self.scroll = (at + by).clamp(0, i64::from(card.max)) as i32;
    }
    /// Hears an input, all of which an open card takes. The scene moves its
    /// pointer first.
    pub fn hear(
        &mut self,
        card: &Card<H>,
        pointer: Option<(i32, i32)>,
        clicks: &mut Clicks,
        e: &Event,
    ) -> Heard<H> {
        let on = self.focus.as_ref().and_then(|hit| card.find(hit));
        let typed = on.is_some_and(Stop::typed);
        match e {
            Event::Move(x, y) => {
                if let Some(Under::Stop(hit)) = &self.pressed
                    && let Some((r, entry)) = card.entry(hit)
                {
                    return Heard::Picks(clicks.drag(&entry.under(r, true, (*x, *y))));
                }
            }
            Event::Leave | Event::Blur => self.pressed = None,
            Event::Down => {
                self.pressed = Self::under(card, pointer);
                if let Some(Under::Stop(hit)) = &self.pressed
                    && card.find(hit).is_some_and(Stop::typed)
                {
                    let had = self.focus.replace(hit.clone()).as_ref() == Some(hit);
                    if let (Some((r, entry)), Some(at)) = (card.entry(hit), pointer) {
                        return Heard::Picks(clicks.press(&entry.under(r, had, at)));
                    }
                }
            }
            Event::Up => {
                let pressed = self.pressed.take();
                if pressed.is_none() || pressed != Self::under(card, pointer) {
                    return Heard::Used;
                }
                match pressed {
                    Some(Under::Beside) => return Heard::Out,
                    Some(Under::Stop(hit)) if !card.find(&hit).is_some_and(Stop::typed) => {
                        self.focus = Some(hit.clone());
                        return Heard::Did(hit);
                    }
                    _ => {}
                }
            }
            Event::Scroll(by) => {
                if pointer.is_none_or(|(x, y)| card.wheel.contains(x, y)) {
                    self.wheel(card, *by)
                }
            }
            Event::Tab { reverse } => {
                if let Some(stop) = card.next(self.focus.as_ref(), *reverse) {
                    return self.reach(card, stop);
                }
            }
            Event::Key(Key::Escape) => return Heard::Out,
            Event::Key(Key::PageUp) => self.wheel(card, 80 - i64::from(card.view.height)),
            Event::Key(Key::PageDown) => self.wheel(card, i64::from(card.view.height) - 80),
            Event::Key(Key::Enter | Key::Submit) if typed => return Heard::Submit,
            Event::Key(Key::Enter | Key::Submit) => return Self::press(on),
            Event::Text(text) if !typed => {
                if text == " " {
                    return Self::press(on);
                }
            }
            Event::Key(key) if !typed => {
                let turned = on.and_then(|stop| card.turn(&stop.hit, *key));
                if let Some(stop) = turned {
                    self.reach(card, stop);
                    return Heard::Did(stop.hit.clone());
                }
            }
            Event::Text(_) | Event::Key(_) | Event::Extend(_) if typed => return Heard::Field,
            _ => {}
        }
        Heard::Used
    }
    /// Enter or Space on a control, unless it cannot be used now.
    fn press(on: Option<&Stop<H>>) -> Heard<H> {
        match on {
            Some(stop) if !stop.off => Heard::Did(stop.hit.clone()),
            _ => Heard::Used,
        }
    }
}
