//! The inbox for a screen reader, as the web's `NotificationInbox`: its
//! count, its tabs, then each notice in words with its buttons after it.
//! Every loaded notice is in the tree, also one scrolled out of view: moving
//! to it scrolls it in, as Tab does.
use super::*;
use crate::accessibility::groups::Groups;
use crate::accessibility::live::Line;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Live, Node, Role};

/// A place in the inbox, as the tree holds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Stop(Spot);

pub(in crate::chat_ops::agenda) fn say(tree: &mut Snapshot, r: Rect, words: String) -> &mut Node {
    let mut node = Node::new(Role::Label);
    node.set_value(words);
    tree.push(Access::Read, r, node, false)
}

impl ChatScene {
    /// The inbox, with the scheduled messages under their tab. False while
    /// it is not open.
    pub(in crate::chat_ops) fn accessible_inbox(&self, tree: &mut Snapshot) -> bool {
        let t = &self.tools;
        let inbox = t.agenda.as_deref().and_then(|a| a.inbox.as_deref());
        let (Some(inbox), Some(l)) = (inbox, self.inbox_layout()) else {
            return false;
        };
        // A new time lies over the card.
        if self.queue().is_some_and(|q| q.moving.is_some()) {
            return self.accessible_queue(tree);
        }
        let listed = self.queue().and_then(|q| q.focus);
        let mut card = Node::new(Role::Dialog);
        card.set_label(web!("notifications.title"));
        // Opened, the card itself has the keyboard until the first Tab.
        let fresh = inbox.focus.or(listed.map(|_| Spot::Close)).is_none();
        tree.push(Access::Read, l.frame, card, fresh);
        tree.enter();
        let head = Rect::new(l.frame.x, l.frame.y, l.frame.width, l.head);
        let count = if inbox.unread == 0 {
            web!("notifications.allRead").into()
        } else {
            tr_fmt!(
                "Nieprzeczytane: {}",
                "Unread: {}",
                "Ungelesen: {}",
                inbox.unread
            )
        };
        let node = say(tree, head, count);
        node.set_live(Live::Polite);
        let mut groups = Groups::default();
        let tabs = (Role::TabList, web!("notifications.title"));
        for spot in inbox.spots() {
            let Some(r) = l.rect(spot) else { continue };
            // Over the scheduled tab, the list holds the focus, the head's too.
            let focused = match (inbox.scheduled, spot) {
                (false, _) => inbox.focus == Some(spot),
                (true, Spot::Close) => listed == Some(queue::Spot::Close),
                (true, Spot::Tab(on)) => listed == Some(queue::Spot::Tab(on)),
                _ => false,
            };
            let (role, name) = match spot {
                Spot::MarkAll => (Role::Button, web!("notifications.markAllRead").into()),
                Spot::Close => (Role::Button, web!("common.close").into()),
                Spot::Tab(false) => (Role::Tab, web!("notifications.title").into()),
                Spot::Tab(true) => {
                    let title = web!("scheduled.title");
                    let count = inbox.queue.as_ref().map_or(0, |q| q.rows.len());
                    let name = match count {
                        0 => title.into(),
                        n => format!("{title} {n}"),
                    };
                    (Role::Tab, name)
                }
                // It stands after the error's words, which are told at once.
                Spot::Retry => (Role::Button, web!("common.retry").into()),
                _ => continue,
            };
            groups.turn(tree, (role == Role::Tab).then_some(tabs));
            groups.hold(tree, r);
            let node = tree.control(Access::Notice(Stop(spot)), r, role, &name, focused);
            if let Spot::Tab(on) = spot {
                node.set_selected(on == inbox.scheduled);
            }
        }
        groups.turn(tree, None);
        if inbox.scheduled {
            self.accessible_queue(tree);
            return true;
        }
        if !l.error.is_empty() {
            tree.live(Line::Refused, t.error.as_str(), Live::Assertive);
        }
        if inbox.loading {
            let node = say(tree, l.list, web!("notifications.loading").into());
            node.set_busy();
        } else if inbox.items.is_empty() {
            say(tree, l.list, web!("notifications.emptyTitle").into());
            say(tree, l.list, web!("notifications.emptyBody").into());
        }
        // One out of view keeps its own box.
        let seen = |r: Rect| r.intersection(l.list).unwrap_or(r);
        for row in &l.rows {
            let i = row.index;
            let n = &inbox.items[i];
            let (title, body) = worded(n);
            let new = n.read_at.is_none().then(|| web!("notifications.new"));
            let head = [Some(title.as_str()), new].into_iter().flatten();
            let head = head.collect::<Vec<_>>().join(" ");
            let words = [head.as_str(), &body, &row.meta.source, &row.meta.ago];
            let words: Vec<_> = words.into_iter().filter(|w| !w.is_empty()).collect();
            say(tree, seen(row.frame), words.join("\n"));
            for spot in [Spot::Row(i), Spot::Tick(i), Spot::Trash(i)] {
                let Some(r) = l.rect(spot) else { continue };
                // An event's notice opens without a button of its own, so it
                // goes by its title.
                let chip = row.chip.as_ref().filter(|_| spot == Spot::Row(i));
                let name = match spot {
                    Spot::Tick(_) => web!("notifications.markRead").into(),
                    Spot::Trash(_) => tr_fmt!(
                        "Usuń powiadomienie „{title}”",
                        "Delete “{title}” notification",
                        "Benachrichtigung „{title}“ löschen"
                    ),
                    _ => match chip {
                        Some(chip) if chip.join => chip.label.clone(),
                        Some(chip) => {
                            let channel = [("channel", chip.label.as_str())];
                            filled(web_form!("notifications.openChannel"), &channel)
                        }
                        None => title.clone(),
                    },
                };
                let focused = inbox.focus == Some(spot);
                let target = Access::Notice(Stop(spot));
                let r = seen(chip.map_or(r, |chip| chip.rect));
                let node = tree.control(target, r, Role::Button, &name, focused);
                if chip.is_some_and(|chip| chip.off) {
                    node.set_disabled();
                }
            }
        }
        if let Some(r) = l.rect(Spot::Older) {
            let busy = inbox.pending == Some(Pending::Older);
            let name = if busy {
                web!("notifications.loadingOlder")
            } else {
                web!("notifications.loadOlder")
            };
            let focused = inbox.focus == Some(Spot::Older);
            let target = Access::Notice(Stop(Spot::Older));
            let node = tree.control(target, seen(r), Role::Button, name, focused);
            if busy {
                node.set_disabled();
            }
        }
        true
    }
    /// A reader moved the focus to a place in the inbox.
    pub(crate) fn focus_notice(&mut self, Stop(spot): Stop) -> bool {
        let Some(inbox) = self.inbox() else {
            return false;
        };
        if inbox.scheduled {
            let head = match spot {
                Spot::Close => queue::Spot::Close,
                Spot::Tab(on) => queue::Spot::Tab(on),
                _ => return false,
            };
            return self.focus_scheduled(queue::Stop::at(head));
        }
        let there = inbox.spots().contains(&spot);
        if there {
            self.focus_inbox(spot);
        }
        there
    }
}
