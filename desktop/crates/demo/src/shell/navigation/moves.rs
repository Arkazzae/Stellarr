//! Moves in the rail the server hasn't answered yet. A new order shows at
//! once and goes back if it is refused, as on the web; a person stays where
//! they are, dimmed, until the server says.
use super::*;
use stellarr_client::chat_ops::{Op, ResultView, admin::Request};

pub(in crate::shell) struct Move {
    tag: u64,
    what: What,
}
enum What {
    Order {
        before: Arc<Layout>,
        after: Arc<Layout>,
        sections: bool,
    },
    Person {
        id: String,
        name: String,
    },
}

impl ChatScene {
    pub(crate) fn submit_rail_move(&mut self, req: Request) {
        let what = match &req {
            Request::Order(Some(change)) => {
                let Ok(after) = change.seen.moved(change.index, &change.target) else {
                    return;
                };
                What::Order {
                    before: change.seen.clone(),
                    sections: after.sections != change.seen.sections,
                    after: Arc::new(after),
                }
            }
            Request::VoiceMembers(Some(change)) => What::Person {
                id: change.member.user_id.clone(),
                name: change.member.display_name.clone(),
            },
            _ => return,
        };
        self.shell.move_error = None;
        if let What::Order { after, .. } = &what {
            self.show_order(after.clone());
        }
        let tag = self.next_tag();
        self.shell.moves.push(Move { tag, what });
        let op = Op::Tagged(tag, Box::new(Op::Admin(req)));
        self.action = Some(Action::Chat(self.active, op));
    }
    /// Lays the rail out in another order of the same channels.
    fn show_order(&mut self, layout: Arc<Layout>) {
        let Some(nav) = &self.shell.navigation else {
            return;
        };
        let mut ids = vec![String::new(); self.rooms.len()];
        for &(c, j) in nav.groups.iter().flat_map(|g| &g.rows) {
            if let Channel(i) = c
                && let Some(id) = ids.get_mut(i)
            {
                id.clone_from(&nav.layout.rooms[j].id);
            }
        }
        self.arrange(layout, &ids, false);
    }
    /// The rail already shows an order that comes after this one.
    pub(super) fn moved_past(&self, layout: &Layout) -> bool {
        let mut moves = self.shell.moves.iter();
        moves.any(|m| matches!(&m.what, What::Order { before, .. } if **before == *layout))
    }
    /// The server's answer to a move; false when it answers something else.
    pub(crate) fn rail_move_answer(&mut self, tag: u64, view: &ResultView) -> bool {
        let Some(i) = self.shell.moves.iter().position(|m| m.tag == tag) else {
            return false;
        };
        let refused = matches!(view, ResultView::Error(_));
        match self.shell.moves.remove(i).what {
            What::Order { .. } if !refused => return true,
            What::Order {
                before,
                after,
                sections,
            } => {
                // A move made since goes back to where this one started.
                for later in &mut self.shell.moves {
                    if let What::Order { before: was, .. } = &mut later.what
                        && *was == after
                    {
                        *was = before.clone();
                    }
                }
                let nav = self.shell.navigation.as_ref();
                if nav.is_some_and(|nav| nav.layout == after) {
                    self.show_order(before);
                }
                self.move_failed(if sections {
                    web!("rail.sectionOrderFailed").into()
                } else {
                    web!("rail.reorderFailed").into()
                });
            }
            What::Person { name, .. } if refused => self.move_failed(tr_fmt!(
                "Nie udało się przenieść użytkownika {name}.",
                "Could not move user {name}.",
                "{name} konnte nicht verschoben werden."
            )),
            What::Person { name, .. } => {
                self.shell.drag_result = Some(tr_fmt!(
                    "Przeniesiono użytkownika {name}.",
                    "Moved user {name}.",
                    "{name} verschoben."
                ));
            }
        }
        self.clamp_rail_scroll();
        self.refresh();
        true
    }
    /// Says it at the rail's end until the next move, and out loud.
    fn move_failed(&mut self, words: String) {
        self.shell.drag_result = Some(words.clone());
        self.shell.move_error = Some(words);
    }
    /// The server hasn't confirmed this person's move yet.
    pub(in crate::shell) fn person_moving(&self, user: &str) -> bool {
        let mut moves = self.shell.moves.iter();
        moves.any(|m| matches!(&m.what, What::Person { id, .. } if id == user))
    }
}
