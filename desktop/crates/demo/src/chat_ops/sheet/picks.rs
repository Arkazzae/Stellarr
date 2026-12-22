//! The values a pane picks from a list, on the shared [`Select`]: slow mode
//! and its like, the filters of the audit log and a webhook's channel. One
//! list is open at a time, under the field its `Act::Pick` opened it from.
use super::asking::HEIR;
use super::frame::Frame;
use super::*;
use crate::controls::{Choice, Pick, Place, Select, Spot};

/// One option of a picked value: whether it is the one chosen, its words, a
/// line under them unless empty, and what is picked with it.
#[derive(Default)]
pub(super) struct Picked {
    pub on: bool,
    pub label: String,
    pub detail: String,
    pub value: String,
}
impl Picked {
    fn choice(&self) -> Choice<'_> {
        Choice {
            detail: &self.detail,
            ..Choice::new(&self.label)
        }
    }
}
/// The open list, by the slot of its value.
#[derive(Default)]
pub(super) struct Picks {
    slot: usize,
    list: Select,
    /// The pointer is on the list, and on nothing under it.
    pub over: bool,
}

impl ChatScene {
    /// Opens the list of a picked value.
    pub(super) fn pick(&mut self, slot: usize) {
        let chosen = self.pick_options(slot).iter().position(|o| o.on);
        let picks = &mut self.sheet.picks;
        (picks.slot, picks.over) = (slot, false);
        picks.list.show(chosen);
    }
    /// The slot whose list is open, and the option the keyboard is on.
    pub(super) fn open_pick(&self) -> Option<(usize, usize)> {
        let picks = &self.sheet.picks;
        picks.list.is_open().then(|| (picks.slot, picks.list.lit()))
    }
    /// Gives the open list an event, or its closed field a key. The rest of
    /// the sheet sees what they leave.
    pub(super) fn pick_event(&mut self, e: &Event, f: &Frame, now_ms: u64) -> bool {
        let asked = self.sheet.confirm.as_ref();
        let slot = match (&self.sheet.focus, self.open_pick()) {
            (_, Some((slot, _))) => slot,
            _ if !matches!(e, Event::Key(_) | Event::Text(_)) => return false,
            _ if asked.is_some_and(Confirm::on_list) => HEIR,
            (Some(Hit::Act(Act::Pick(slot))), _) if asked.is_none() => *slot,
            _ => return false,
        };
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        let mut list = std::mem::take(&mut self.sheet.picks.list);
        let options = self.pick_options(slot);
        let choices: Vec<_> = options.iter().map(Picked::choice).collect();
        let done = self
            .pick_spot(Some(f), slot, &options, &choices)
            .map(|at| list.event(e, &at, now_ms));
        let picks = &mut self.sheet.picks;
        let Some(done) = done else {
            // Its field is gone, and the list with it.
            *picks = Picks::default();
            return false;
        };
        (picks.slot, picks.list) = (slot, list);
        if matches!(e, Event::Move(..)) {
            picks.over = done == Pick::Used;
        }
        picks.over &= picks.list.is_open();
        if let Pick::Chosen(i) = done {
            self.picked(slot, &options[i].value);
        }
        done != Pick::Ignored
    }
    fn pick_spot<'a>(
        &self,
        f: Option<&Frame>,
        slot: usize,
        options: &[Picked],
        choices: &'a [Choice<'a>],
    ) -> Option<Spot<'a>> {
        let window = (self.geometry.w, self.geometry.h);
        let field = match slot {
            HEIR => self.sheet.confirm.as_ref()?.laid(window).field?,
            _ => f?.rect(&Hit::Act(Act::Pick(slot)))?.0,
        };
        Some(Spot {
            field,
            choices,
            chosen: options.iter().position(|o| o.on),
            window,
            pointer: self.pointer,
        })
    }
    /// The open list: over the pane of `f`, or over the question without one.
    pub(super) fn draw_picks(&self, s: &mut Surface, f: Option<&Frame>) {
        let Some((slot, _)) = self
            .open_pick()
            .filter(|(slot, _)| (*slot == HEIR) == f.is_none())
        else {
            return;
        };
        let options = self.pick_options(slot);
        let choices: Vec<_> = options.iter().map(Picked::choice).collect();
        let place = if slot == HEIR {
            Place::Dialog
        } else {
            self.place()
        };
        if let Some(at) = self.pick_spot(f, slot, &options, &choices) {
            self.kit(place, PANEL).list(s, &self.sheet.picks.list, &at);
        }
    }
    /// Sets a picked value from its list.
    fn picked(&mut self, slot: usize, value: &str) {
        if slot == audit::WHO || slot == audit::WHAT {
            return self.audit_picked(slot, value);
        }
        if slot == HEIR {
            return self.heir_picked(value);
        }
        let Ok(n) = value.parse::<u32>() else { return };
        if slot == hooks::HOOK_ROOM {
            self.sheet.hook_room = n as usize;
        } else if let Some(at) = self.sheet.form.numbers.get_mut(slot) {
            *at = n;
            self.sheet.saved = false;
        }
    }
    pub(super) fn pick_options(&self, slot: usize) -> Vec<Picked> {
        match slot {
            audit::WHO | audit::WHAT => self.audit_options(slot),
            HEIR => self.heirs(),
            hooks::HOOK_ROOM => {
                let rooms = self.sheet.hooks.iter().flat_map(|h| &h.rooms);
                let options = rooms.enumerate().map(|(i, r)| Picked {
                    on: i == self.sheet.hook_room,
                    label: format!("#{}", r.name),
                    value: i.to_string(),
                    ..Picked::default()
                });
                options.collect()
            }
            _ => {
                let current = self.sheet.form.numbers.get(slot).copied();
                let options = scope::steps(slot).into_iter().map(|(n, label)| Picked {
                    on: Some(n) == current,
                    label,
                    value: n.to_string(),
                    ..Picked::default()
                });
                options.collect()
            }
        }
    }
}
