//! The list dialog for a screen reader: the questions and the profile form.
//! The inbox, the scheduled messages, the events and the poll form describe
//! themselves.
use super::*;
use crate::accessibility::live::Line;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Live, Node, Role};

/// A row's words, without the wide gaps that set its parts apart on screen.
fn told(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Tools {
    /// The dialog is a plain list of rows.
    fn listed(&self) -> bool {
        self.is_open()
            && self.import.is_none()
            && self.agenda.as_deref().is_none_or(agenda::Sheet::is_empty)
            && !self.choices.iter().any(|(_, p)| matches!(p, Pick::Memo(_)))
    }
}

impl ChatScene {
    pub(crate) fn accessible_tools(&self, tree: &mut Snapshot) {
        let agenda = self.accessible_inbox(tree)
            || self.accessible_queue(tree)
            || self.accessible_event_form(tree)
            || self.accessible_poll_form(tree)
            || self.accessible_events(tree);
        if agenda {
            return;
        }
        let t = &self.tools;
        if !t.listed() {
            return;
        }
        let (r, top, count) = self.tools_rect();
        let mut card = Node::new(Role::Dialog);
        card.set_label(told(&t.title));
        card.set_modal();
        // The address a link leads to is drawn in rows as wide as the card.
        let link = t.choices.iter().find_map(|(_, p)| match p {
            Pick::OpenWeb(url) => Some(url.as_str()),
            _ => None,
        });
        if let Some(url) = link {
            card.set_description(url);
        }
        tree.plain(Access::Read, r, card);
        tree.enter();
        if t.transferring {
            let words = tr!(
                "Transfer pliku…",
                "Transferring file…",
                "Datei wird übertragen…"
            );
            return tree.live(Line::Dialog, words, Live::Polite);
        }
        if !t.hint.is_empty() {
            let at = Rect::new(r.x + 16, r.y + 54, r.width.saturating_sub(32), 40);
            let mut node = Node::new(Role::TextInput);
            node.set_label(t.hint.as_str());
            tree.plain(Access::Read, at, node);
            tree.typed(&t.edit, Wrap::One);
        }
        let first = t.first.min(t.choices.len() - count);
        let first = first
            .min(t.selected)
            .max((t.selected + 1).saturating_sub(count));
        for (i, (name, pick)) in t.choices.iter().enumerate() {
            // One scrolled out of view keeps its own place in the list.
            let y = r.y + top + (i as i32 - first as i32) * 40;
            let at = Rect::new(r.x + 16, y, r.width.saturating_sub(32), 36);
            let field = match pick {
                Pick::Field(n) => t.form.fields.get(*n),
                _ => None,
            };
            let role = match pick {
                Pick::Field(_) if t.form.private => Role::PasswordInput,
                Pick::Field(_) => Role::TextInput,
                Pick::Info => Role::Label,
                _ => Role::Button,
            };
            let name = told(name);
            let node = tree.control(Access::Tool(i), at, role, &name, i == t.selected);
            if role == Role::Label {
                node.set_value(name);
            }
            if t.busy {
                node.set_disabled();
            }
            if let Some(draft) = field.filter(|_| !t.form.private) {
                tree.typed(draft, Wrap::One);
            }
        }
        if t.busy {
            let words = tr!(
                "Wysyłanie żądania…",
                "Sending request…",
                "Anfrage wird gesendet…"
            );
            tree.live(Line::Dialog, words, Live::Polite);
        } else if !t.error.is_empty() {
            tree.live(Line::Refused, t.error.as_str(), Live::Assertive);
        }
    }
    /// A reader moved the focus to a row of the list dialog.
    pub(crate) fn focus_tool(&mut self, i: usize) -> bool {
        let t = &mut self.tools;
        let there = t.listed() && !t.busy && i < t.choices.len();
        if there {
            t.selected = i;
        }
        there
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::Item;

    fn read(c: &ChatScene) -> Vec<Item> {
        Snapshot::new(1., None, Some(c)).items
    }
    fn at<'a>(items: &'a [Item], name: &str) -> &'a Item {
        let named = |i: &&Item| i.node.label() == Some(name);
        items.iter().find(named).unwrap_or_else(|| panic!("{name}"))
    }

    #[test]
    fn a_link_is_asked_about_with_its_address_and_answered_from_the_keyboard() {
        let mut c = ChatScene::connected(840, 600, "Dom".into(), "Ja".into(), vec!["kanał".into()]);
        let url = "https://example.com/a";
        c.confirm_link(url.into());
        let tree = read(&c);
        let card = at(&tree, "Link zewnętrzny");
        assert!(card.node.role() == Role::Dialog && card.node.is_modal());
        assert_eq!(card.node.description(), Some(url));
        // The way out has the keyboard, and Space takes it.
        assert!(at(&tree, web!("friends.cancel")).focused);
        assert!(at(&tree, "Otwórz w przeglądarce").focus(None, Some(&mut c)));
        assert!(at(&read(&c), "Otwórz w przeglądarce").focused);
        assert!(at(&tree, web!("friends.cancel")).focus(None, Some(&mut c)));
        c.event(Event::Text(" ".into()), 0);
        assert!(!c.tools.is_open() && c.take_action().is_none());
    }

    #[test]
    fn a_form_reads_what_is_typed_and_says_why_it_was_refused() {
        let mut c = ChatScene::connected(840, 600, "Dom".into(), "Ja".into(), vec!["kanał".into()]);
        let name = web!("srv.audit.f.name");
        c.tools.show("", "", vec![(name.into(), Pick::Field(0))]);
        c.tools.form.fields = vec![Draft::default()];
        c.event(Event::Text("Ola".into()), 0);
        let tree = read(&c);
        let field = at(&tree, name);
        assert!(field.focused && field.typed.is_some());
        assert_eq!(field.node.value(), Some("Ola"));
        // A form for secrets has the field's name alone.
        c.tools.form.private = true;
        let tree = read(&c);
        let field = at(&tree, name);
        assert_eq!(field.node.role(), Role::PasswordInput);
        assert!(field.typed.is_none() && field.node.value().is_none());
        c.tools.form.private = false;
        // Why it was refused is told at once.
        c.tools.error = "Wpisz nazwę.".into();
        let tree = read(&c);
        let told = |i: &&Item| i.node.live() == Some(Live::Assertive);
        let refused = tree.iter().find(told).unwrap();
        assert_eq!(refused.node.label(), Some("Wpisz nazwę."));
    }
}
