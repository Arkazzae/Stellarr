//! The host's question before swapping the channel's activity for another,
//! as the web client asks it: what ends for whom, and who is inside.
use super::picker::Target;
use super::question::{About, Words};
use super::*;
use crate::controls::Asking;
use crate::dialog::QUESTION;

pub(super) struct Swap {
    pub(super) entry: Box<Entry>,
    pub(super) asking: Asking,
}
impl Swap {
    pub(super) fn new(entry: Entry) -> Self {
        Self {
            entry: Box::new(entry),
            asking: Asking::new(false),
        }
    }
}

impl ChatScene {
    pub(super) fn swap_asked(&self) -> Option<(Words, Asking)> {
        let p = self.activity.picker.as_deref()?;
        let swap = p.swap.as_ref()?;
        let s = self
            .activity
            .session
            .as_ref()
            .filter(|s| s.place == p.place)?;
        let channel = if s.channel.is_empty() {
            &p.channel
        } else {
            &s.channel
        };
        let (current, next) = (&s.handle.title, &swap.entry.name);
        let title = tr_fmt!(
            "Zamienić {} na {}?",
            "Replace {} with {}?",
            "{} durch {} ersetzen?",
            current,
            next
        );
        let detail = tr_fmt!(
            "{} zakończy się u wszystkich na kanale {}, a w jej miejsce uruchomi się {}.",
            "{} ends for everyone in {}, and {} starts in its place.",
            "{} endet für alle in {}, und {} beginnt an seiner Stelle.",
            current,
            channel,
            next
        );
        let others = self.others_inside(p);
        let inside = if others.is_empty() {
            web!("activities.insideOnlyYou").to_owned()
        } else {
            tr_fmt!("W środku {}", "Inside: {}", "Dabei: {}", listed(&others))
        };
        let words = Words {
            title,
            detail,
            about: Some(About {
                install: s.handle.install.clone(),
                name: current.clone(),
                line: inside,
            }),
            yes: web!("activities.swap"),
            no: web!("common.cancel"),
            danger: false,
            busy: false,
            failed: None,
        };
        Some((words, swap.asking))
    }
    /// The question takes every event while it is open.
    pub(super) fn swap_event(&mut self, event: &Event) {
        match event {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave => self.pointer = None,
            _ => {}
        }
        let (window, at) = (self.window_size(), self.pointer);
        let asked = self.swap_asked();
        let Some(p) = self.activity.picker.as_deref_mut() else {
            return;
        };
        let Some((words, _)) = asked else {
            // Nothing runs here any more: there is nothing to swap.
            p.swap = None;
            return;
        };
        let Some(swap) = p.swap.as_mut() else { return };
        if let Some(yes) = words.hear(&mut swap.asking, window, at, event) {
            self.swap_fire(yes)
        }
    }
    fn swap_fire(&mut self, yes: bool) {
        let Some(p) = self.activity.picker.as_deref_mut() else {
            return;
        };
        let Some(swap) = p.swap.take() else {
            return;
        };
        // The card asked about keeps the focus, as a closed question leaves it.
        p.focus = p
            .entries()
            .iter()
            .position(|e| e.install == swap.entry.install)
            .map(Target::Card);
        if yes {
            let place = p.place.clone();
            self.request_launch(place, &swap.entry, true);
        }
    }
    pub(super) fn paint_swap(&self, s: &mut Surface) {
        self.paint_question(s, "activity swap", &QUESTION, self.swap_asked());
    }
}
