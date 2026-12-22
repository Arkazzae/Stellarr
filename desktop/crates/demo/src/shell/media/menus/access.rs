//! The open panel for a screen reader, in the web's order: its title and what
//! is in force, each group of choices with the line about the one chosen, and
//! the way out.
use super::*;
use crate::accessibility::{Snapshot, Target};
use accesskit::{Action, Node, Role, Toggled};

impl Call {
    /// It stands in a panel, which reads its own rows.
    pub(crate) fn in_panel(self) -> bool {
        matches!(
            self,
            Call::Pick(_) | Call::Footer | Call::More(_) | Call::Pop
        )
    }
}
impl ChatScene {
    /// Whether the panel that hangs from `c` is open in this window.
    pub(crate) fn pop_open_at(&self, c: Control) -> bool {
        let pop = &self.shell.pop;
        pop.popout == self.in_popout() && pop.menu.is_some_and(|m| self.pop_trigger(m) == c)
    }
    pub(crate) fn accessible_pop(&self, tree: &mut Snapshot) {
        let Some(l) = self.pop_layout() else { return };
        let focus = self.pop_focus();
        // What a group stands in, while its choices are read.
        let mut group = None;
        for p in &l.rows {
            if !matches!(p.row, Row::Pick(..))
                && let Some(outer) = group.take()
            {
                tree.leave(outer)
            }
            let r = p.rect.intersection(l.view).unwrap_or(l.view);
            let mut says = |text: &str| {
                let mut node = Node::new(Role::Label);
                node.set_value(text);
                tree.plain(Target::Read, r, node);
            };
            let (role, name, on) = match &p.row {
                Row::Head(title, now) => {
                    says(title);
                    says(now);
                    continue;
                }
                Row::Hint(text) => {
                    says(text);
                    continue;
                }
                Row::Sep => continue,
                Row::Caption(name) => {
                    let mut node = Node::new(Role::RadioGroup);
                    node.set_label(*name);
                    tree.plain(Target::Read, r, node);
                    group = Some(tree.enter());
                    continue;
                }
                Row::Pick(_, name, detail, on) => {
                    let name = format!("{name} {detail}");
                    (Role::RadioButton, name.trim_end().to_owned(), Some(*on))
                }
                Row::Footer(name) => (Role::Button, (*name).to_owned(), None),
                Row::Action(_, _, name, on) => {
                    (Role::Button, (*name).to_owned(), on.then_some(true))
                }
            };
            let Some(c) = p.row.call() else { continue };
            let focused = focus == Some(Control::Call(c));
            let node = tree.control(Target::Pop(c), r, role, &name, focused);
            node.add_action(Action::Click);
            if let Some(on) = on {
                node.set_toggled(Toggled::from(on));
            }
        }
        if let Some(outer) = group {
            tree.leave(outer)
        }
    }
    /// A reader's focus on a row of the panel, which comes into sight.
    pub(crate) fn focus_pop(&mut self, c: Call) -> bool {
        let row = |l: Laid| l.rows.iter().any(|p| p.row.call() == Some(c));
        let there = self.pop_layout().is_some_and(row);
        if there {
            self.pop_reach(Control::Call(c))
        }
        there
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::dock::tests::call;
    use super::*;
    use crate::accessibility::Item;

    #[test]
    fn a_reader_has_the_microphones_panel_as_the_web_groups_it() {
        // The same over the bar and over the dock.
        let mut stage = call(1600, 900);
        stage.media_action(Media);
        for mut s in [stage, call(1280, 420)] {
            s.call_action(Call::Pick(4));
            s.call_action(Call::Menu(Menu::Mic));
            let tree = Snapshot::new(1., None, Some(&s)).items;
            let caret = Control::Call(Call::Menu(Menu::Mic));
            let caret = |i: &&Item| *i.target() == Target::Shell(caret);
            let caret = tree.iter().find(caret).unwrap();
            assert_eq!(caret.node.is_expanded(), Some(true));
            let group = |name: &str| {
                let named = |i: &Item| i.node.label() == Some(name);
                let at = tree.iter().position(named).unwrap();
                assert_eq!(tree[at].node.role(), Role::RadioGroup);
                tree.iter().filter(move |i| i.inside == Some(at))
            };
            let quality = group(web!("voiceBar.audioQuality"));
            let on = |i: &&Item| i.node.toggled() == Some(Toggled::True);
            let chosen: Vec<_> = quality.filter(on).map(|i| i.node.label()).collect();
            let premium = format!("{} 128 kb/s", opus_label(4));
            assert_eq!(chosen, [Some(premium.as_str())]);
            // The last mode comes into force from its place, in sight or not.
            let off = group(web!("voice.noiseReduction")).next_back().unwrap();
            assert!(off.focus(None, Some(&mut s)));
            s.event(Event::Key(Key::Enter), 0);
            assert_eq!(s.voice.as_ref().unwrap().choice(4), 4);
            // Its words follow, and no row is read a second time.
            let tree = Snapshot::new(1., None, Some(&s)).items;
            let hint = Some(noise_hint(4));
            assert_eq!(tree.iter().filter(|i| i.node.value() == hint).count(), 1);
            let radios = tree.iter().filter(|i| i.node.role() == Role::RadioButton);
            assert_eq!(radios.count(), 11);
        }
    }
}
