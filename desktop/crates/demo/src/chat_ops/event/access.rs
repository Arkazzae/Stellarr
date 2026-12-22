//! What a reader is told of an event: a group named by it, with when, where
//! and how many are coming, then its place, its menu and its button.
use super::*;
use crate::accessibility::{Snapshot, Target};
use accesskit::{HasPopup, Node, Role, Toggled};

impl ChatScene {
    /// The event in channel row `i`, inside `area`.
    pub(crate) fn accessible_event(&self, tree: &mut Snapshot, i: usize, area: Rect) {
        let Some(c) = self.front().messages[i].event_card.as_deref() else {
            return;
        };
        let at = self.event_place(i);
        let l = layout(c, at.w);
        let Some(card) = moved(l.card, at.x, at.y).intersection(area) else {
            return;
        };
        let mut group = Node::new(Role::Article);
        group.set_label(c.event.name.as_str());
        let said = [
            l.pill.map(|(_, words)| words.to_owned()),
            Some(l.when.text.join(" ")),
            Some(c.place_name().to_owned()),
            c.event.description.clone(),
            l.foot.as_ref().map(|f| f.status.text.join(" ")),
        ];
        let said: Vec<_> = said
            .into_iter()
            .flatten()
            .filter(|t| !t.is_empty())
            .collect();
        group.set_description(said.join(", "));
        tree.plain(Target::Read, card, group);
        let outer = tree.enter();
        let act = l.foot.as_ref().and_then(|f| f.button.as_ref());
        for (part, r) in l.parts() {
            let Some(r) = moved(r, at.x, at.y).intersection(area) else {
                continue;
            };
            let (role, name) = match part {
                Part::Link => (Role::Link, c.place_name().to_owned()),
                Part::More => (Role::Button, web!("event.manage").to_owned()),
                Part::Act => (Role::Button, act.map_or(String::new(), |a| a.1.clone())),
            };
            let control = Control::Meeting(i, part);
            let focused = self.focus.focused == Some(control);
            let node = tree.control(Target::Shell(control), r, role, &name, focused);
            match (part, act) {
                (Part::More, _) => node.set_has_popup(HasPopup::Menu),
                (Part::Act, Some((_, _, act @ (Act::Signed | Act::Waiting)))) => {
                    node.set_toggled(Toggled::True);
                    node.set_description(if *act == Act::Signed {
                        web!("event.signOut")
                    } else {
                        web!("event.leaveWaitlist")
                    });
                }
                _ => {}
            }
            if part == Part::Act && c.busy {
                node.set_disabled();
            }
        }
        if let Some(words) = c.problem {
            let mut alert = Node::new(Role::Alert);
            alert.set_label(language::worker_message(words));
            tree.plain(Target::Read, card, alert);
        }
        tree.leave(outer);
    }
}
