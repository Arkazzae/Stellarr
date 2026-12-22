//! The scheduled messages for a screen reader, as the web's `ScheduledList`:
//! the summary, then under each day's heading every message in words with
//! its buttons after it, shown on screen or not. A new time is read alone
//! while it is open.
use super::*;
use crate::accessibility::live::Line;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Live, Node, Role};
use inbox::say;

/// A place in the list, or in the card of a new time over it, as the tree
/// holds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Stop {
    List(ListSpot),
    Time(when::Spot),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct ListSpot(Spot);

impl Stop {
    pub(in crate::chat_ops::agenda) fn at(spot: Spot) -> Self {
        Self::List(ListSpot(spot))
    }
}
fn listed(spot: Spot) -> Access {
    Access::Scheduled(Stop::at(spot))
}

impl Spot {
    fn name(self) -> &'static str {
        match self {
            Self::Close => web!("common.close"),
            Self::Send(_) => web!("scheduled.sendNow"),
            Self::Edit(_) => web!("scheduled.edit"),
            Self::Move(_) => web!("scheduled.reschedule"),
            Self::Delete(_) => web!("scheduled.delete"),
            Self::Copy(_) => web!("scheduled.copy"),
            Self::Field => web!("scheduled.editLabel"),
            Self::Save => web!("common.save"),
            Self::Discard => web!("common.cancel"),
            // The inbox names its tabs.
            Self::Tab(_) => "",
        }
    }
}

impl ChatScene {
    /// The list, a dialog of its own or under the inbox's tab. False while
    /// it is not open.
    pub(in crate::chat_ops) fn accessible_queue(&self, tree: &mut Snapshot) -> bool {
        let (Some(q), Some(l)) = (self.queue(), self.queue_layout()) else {
            return false;
        };
        let t = &self.tools;
        let error = Some(t.error.as_str()).filter(|e| !t.busy && !e.is_empty());
        let stop = |tree: &mut Snapshot, spot: Spot, r: Rect, name: &str| {
            let focused = q.focus == Some(spot);
            let node = tree.control(listed(spot), r, Role::Button, name, focused);
            if t.busy && spot != Spot::Close {
                node.set_disabled();
            }
        };
        if let (Some(card), Some((_, when))) = (&l.popover, &q.moving) {
            when.read(tree, card, |spot| Access::Scheduled(Stop::Time(spot)));
            return true;
        }
        let list = l.list;
        if !q.compact {
            let mut card = Node::new(Role::Dialog);
            card.set_label(web!("scheduled.title"));
            card.set_modal();
            tree.push(Access::Read, l.frame, card, q.focus.is_none());
            tree.enter();
        }
        // The line under the title, or under the inbox's tabs.
        let over = if q.compact { 25 } else { 33 };
        let line = Rect::new(
            list.x + 20,
            list.y - over,
            list.width.saturating_sub(40),
            21,
        );
        if !q.loading {
            say(tree, line, q.summary());
        }
        if let Some(r) = l.rect(Spot::Close).filter(|_| !q.compact) {
            stop(tree, Spot::Close, r, Spot::Close.name());
        }
        if let Some(error) = error {
            tree.live(Line::Refused, error, Live::Assertive);
        }
        if q.loading {
            say(tree, list, web!("common.loading").into()).set_busy();
        } else if q.rows.is_empty() {
            say(tree, list, web!("scheduled.empty").into());
        }
        // One out of view keeps its own box.
        let seen = |r: Rect| r.intersection(list).unwrap_or(r);
        let mut rows = l.rows.iter();
        for (day, items) in q.groups() {
            let mut heading = Some(day);
            for (i, row) in items.into_iter().zip(rows.by_ref()) {
                if let Some(day) = heading.take() {
                    let r = Rect::new(line.x, row.frame.y - 25, line.width, 19);
                    let mut node = Node::new(Role::Heading);
                    node.set_label(day);
                    tree.plain(Access::Read, seen(r), node);
                }
                let message = &q.rows[i];
                let body = (q.editing_row() != Some(i)).then(|| words(message));
                let time = time_label(message, &q.zone());
                let told = [Some(time), body, Some(meta(message, &self.social.list))];
                let told: Vec<_> = told.into_iter().flatten().collect();
                let node = say(tree, seen(row.frame), told.join("\n"));
                if t.busy && q.working.as_ref() == Some(&message.id) {
                    node.set_busy();
                }
                for spot in q.stops(i) {
                    let button = row.buttons.iter().find(|(s, _)| *s == spot);
                    let Some(r) = button.map(|(_, r)| *r).or_else(|| l.rect(spot)) else {
                        continue;
                    };
                    match (spot, &q.editing) {
                        (Spot::Copy(_), _) => stop(tree, spot, seen(r), q.copy_label(message)),
                        (Spot::Field, Some((_, draft))) => {
                            let focused = q.focus == Some(spot);
                            let role = Role::MultilineTextInput;
                            tree.control(listed(spot), seen(r), role, spot.name(), focused);
                            tree.typed(draft, Wrap::Message(inside(r, 1, 1), EDIT_HAND));
                        }
                        _ => stop(tree, spot, seen(r), spot.name()),
                    }
                }
            }
        }
        true
    }
    /// A reader moved the focus to a place in the list.
    pub(crate) fn focus_scheduled(&mut self, stop: Stop) -> bool {
        let Some(l) = self.queue_layout() else {
            return false;
        };
        let Some(q) = self.queue_mut() else {
            return false;
        };
        let spot = match (stop, &mut q.moving) {
            (Stop::Time(spot), Some((_, when))) => return when.aim(spot),
            (Stop::List(ListSpot(spot)), None) => spot,
            _ => return false,
        };
        let there = q.order(&l.head).contains(&spot);
        if there {
            self.focus_queue(spot, &l);
        }
        there
    }
}
