//! The poll form for a screen reader, as the web's `PollSheet`: the question,
//! each answer with its buttons, how long voting stays open and whether
//! several answers may be chosen, with what the server refused under its
//! field. The buttons an answer shows only under the pointer are there too.
use super::*;
use crate::accessibility::live::Line;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use crate::social::EmojiStop;
use accesskit::{Action as Request, HasPopup, Invalid, Live, Node, Role, Toggled};
use inbox::say;

/// A place in the form, as the tree holds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Stop {
    Of(Part),
    /// "Bez emoji" over the grid.
    Off,
}

impl PollSheet {
    /// What a part is and what it is called.
    fn told(&self, part: Part) -> (Role, String) {
        let (role, name) = match part {
            Part::Question => (Role::TextInput, web!("composer.poll.question")),
            Part::Answer(i) => return (Role::TextInput, answer_name(i)),
            Part::Emoji(i) if self.answers[i].emoji.is_none() => {
                (Role::Button, web!("composer.poll.addEmoji"))
            }
            Part::Emoji(_) => (Role::Button, web!("composer.poll.answerEmoji")),
            Part::Grip(_) | Part::Row(_) => (Role::Button, web!("composer.poll.moveAnswer")),
            Part::Remove(_) => (Role::Button, web!("composer.poll.removeAnswer")),
            Part::Add => (Role::Button, web!("composer.poll.addAnswer")),
            Part::Duration => (Role::ComboBox, web!("composer.poll.duration")),
            Part::Multiple => (Role::Switch, web!("composer.poll.multiple")),
            Part::Cancel => (Role::Button, web!("common.cancel")),
            Part::Send => (Role::Button, web!("composer.poll.send")),
        };
        (role, name.to_owned())
    }
    /// What the server would not take of a part.
    fn refusal(&self, part: Part) -> Option<&'static str> {
        let r = &self.refused;
        let (refused, words) = match part {
            Part::Question => (r.question, web!("composer.poll.problem.question")),
            Part::Answer(i) => (
                self.answers[i].refused,
                web!("composer.poll.problem.answer"),
            ),
            Part::Duration => (r.duration, web!("composer.poll.problem.duration")),
            _ => return None,
        };
        refused.then_some(words)
    }
}

impl ChatScene {
    /// False while the form is not open.
    pub(in crate::chat_ops) fn accessible_poll_form(&self, tree: &mut Snapshot) -> bool {
        let (Some(sheet), Some(paper)) = (self.poll_sheet(), self.poll_paper()) else {
            return false;
        };
        // The emoji lie over the sheet and take every key.
        if let Some(grid) = self.poll_grid(&paper) {
            let place = self.emoji_place(grid.grid, false);
            let name = web!("composer.poll.answerEmoji");
            sheet.picker.read_under(tree, place, name, |tree| {
                if let Some(r) = grid.none {
                    let (at, off) = (Access::PollForm(Stop::Off), sheet.picker.away());
                    tree.control(at, r, Role::Button, web!("composer.poll.noEmoji"), off);
                }
            });
            return true;
        }
        let t = &self.tools;
        let mut card = Node::new(Role::Dialog);
        card.set_modal();
        card.set_label(web!("composer.poll.title"));
        tree.plain(Access::Read, paper.card, card);
        tree.enter();
        // One out of view keeps its own box.
        let seen = |r: Rect| r.intersection(paper.view).unwrap_or(r);
        say(tree, paper.card, sheet.place.clone());
        for &(part, r) in &paper.parts {
            let r = seen(r);
            match part {
                Part::Row(0) => {
                    let used = answers_used(sheet.answers.len());
                    say(tree, r, format!("{} {used}", web!("composer.poll.answers")));
                    continue;
                }
                Part::Row(_) => continue,
                _ => {}
            }
            let (role, name) = sheet.told(part);
            let focused = sheet.focus == part;
            let node = tree.control(Access::PollForm(Stop::Of(part)), r, role, &name, focused);
            let refusal = sheet.refusal(part);
            if refusal.is_some() {
                node.set_invalid(Invalid::True);
            }
            match part {
                Part::Emoji(_) => {
                    node.set_has_popup(HasPopup::Dialog);
                    node.set_expanded(false);
                }
                Part::Grip(_) => node.set_description(web!("composer.poll.moveHint")),
                Part::Duration => {
                    // The arrows move through the open list; its row is the
                    // value.
                    let open = sheet.list.is_open();
                    let row = if open {
                        sheet.list.lit()
                    } else {
                        sheet.duration
                    };
                    node.set_value(duration(row));
                    node.set_expanded(open);
                    node.add_action(Request::Click);
                }
                Part::Multiple => {
                    node.set_toggled(Toggled::from(sheet.multiple));
                    node.add_action(Request::Click);
                }
                Part::Send if !sheet.ready() || t.busy => node.set_disabled(),
                _ => {}
            }
            if let Some(draft) = sheet.draft(part) {
                tree.typed(draft, Wrap::One);
            }
            if part == Part::Question {
                say(tree, r, question_used(sheet));
            }
            if let Some(words) = refusal {
                say(tree, r, words.into());
            }
        }
        if sheet.refused.answers {
            say(
                tree,
                paper.card,
                web!("composer.poll.problem.answers").into(),
            );
        }
        if sheet.refused.files {
            let words = web!("composer.poll.problem.attachments");
            tree.live(Line::Refused, words, Live::Assertive);
        } else if !t.busy && !t.error.is_empty() {
            tree.live(Line::Refused, t.error.as_str(), Live::Assertive);
        }
        true
    }
    /// A reader moved the focus to a place in the grid of emoji over the
    /// form; None without one.
    pub(crate) fn focus_poll_emoji(&mut self, stop: &EmojiStop) -> Option<bool> {
        let grid = self.poll_grid(&self.poll_paper()?)?;
        let place = self.emoji_place(grid.grid, false);
        Some(self.poll_sheet_mut()?.picker.take(stop, place))
    }
    /// A reader moved the focus to a place in the form.
    pub(crate) fn focus_poll_form(&mut self, stop: Stop) -> bool {
        let Some(paper) = self.poll_paper() else {
            return false;
        };
        let Stop::Of(part) = stop else {
            let there = self.poll_grid(&paper).is_some_and(|g| g.none.is_some());
            if let Some(sheet) = self.poll_sheet_mut().filter(|_| there) {
                sheet.picker.rest();
            }
            return there;
        };
        let ready = self.poll_order(&paper).contains(&Part::Send);
        let there = paper.rect(part).is_some() && (part != Part::Send || ready);
        if there {
            if let Some(sheet) = self.poll_sheet_mut().filter(|_| part != Part::Duration) {
                sheet.list.close();
            }
            self.go_to_poll(part);
        }
        there
    }
}
