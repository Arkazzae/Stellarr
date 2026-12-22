//! What a reader is told of a poll: a group named by its kind and question
//! that says how it stands, then its answers and buttons.
use super::*;
use crate::accessibility::{Snapshot, Target};
use accesskit::{Node, Role, Toggled};

impl ChatScene {
    /// The poll in channel row `i`, inside `area`.
    pub(crate) fn accessible_poll(&self, tree: &mut Snapshot, i: usize, area: Rect) {
        let row = &self.front().messages[i];
        let Some((p, c)) = row.poll_state() else {
            return;
        };
        let at = self.poll_place(i);
        let l = layout(p, c, at.w);
        let kind = kind_words(p, c);
        let Some(card) = moved(l.card, at.x, at.y).intersection(area) else {
            return;
        };
        let mut group = Node::new(Role::Group);
        group.set_label(format!("{kind}: {}", p.question));
        group.set_description(format!("{}, {}", l.count.0, l.when.0));
        tree.plain(Target::Read, card, group);
        let outer = tree.enter();
        let vote = c.view(p) == View::Vote;
        for (part, r, on) in l.parts(c.busy) {
            let Some(r) = moved(r, at.x, at.y).intersection(area) else {
                continue;
            };
            let answer = match part {
                Part::Answer(n) => p.answers.get(usize::from(n)),
                _ => None,
            };
            let name = if let Some(a) = answer {
                let text = a.text.clone();
                let share = share(a.votes, p.voters);
                match (vote, mine(p).contains(&a.id)) {
                    (true, _) => text,
                    (false, false) => format!("{text} {share}%"),
                    (false, true) => format!("{} {text} {share}%", web!("poll.mine")),
                }
            } else {
                let button = l.buttons.iter().find(|b| b.part == part);
                button.map_or("", |b| b.label).into()
            };
            let control = Control::Poll(i, part);
            let focused = self.focus.focused == Some(control);
            let node = tree.control(Target::Shell(control), r, Role::Button, &name, focused);
            if let Some(a) = answer.filter(|_| vote) {
                node.set_toggled(Toggled::from(c.picked.contains(&a.id)));
            }
            if let Some(words) = row
                .poll_tip(&at, part)
                .filter(|_| focused)
                .map(|tip| tip.words())
            {
                node.set_description(words);
            }
            if !on {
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
