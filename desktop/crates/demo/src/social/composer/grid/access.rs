//! The emoji grid for a screen reader, in the web's order: the search, the
//! categories, the tiles under their captions and what the foot names. The
//! tiles out of sight are there too; one is marked, the one Tab stops at.
use super::*;
use crate::accessibility::{Snapshot, Target as Access, typed::Wrap};
use crate::channel_panel::Keys;
use accesskit::{Action as Request, Node, Role};

/// A place in the grid that takes the keys.
#[derive(PartialEq)]
pub(crate) struct EmojiStop(Button);

impl Grid {
    fn read(&self, tree: &mut Snapshot, p: &Panel, name: &str) {
        self.read_under(tree, p, name, |_| {})
    }
    fn read_under(
        &self,
        tree: &mut Snapshot,
        p: &Panel,
        name: &str,
        over: impl FnOnce(&mut Snapshot),
    ) {
        let t = &p.extra;
        let say = |tree: &mut Snapshot, r: Rect, words: &str| {
            let mut node = Node::new(Role::Label);
            node.set_value(words);
            tree.plain(Access::Read, r, node);
        };
        let mut dialog = Node::new(Role::Dialog);
        dialog.set_label(name);
        tree.plain(Access::Read, self.place.rect, dialog);
        let outer = tree.enter();
        over(tree);
        let search = web!("emoji.search");
        self.stop(tree, p, Button::Input, self.search, Role::TextInput, search);
        tree.typed(&t.text, Wrap::One);
        if !t.text.body.is_empty() {
            let clear = web!("emoji.clearSearch");
            self.stop(tree, p, Button::Cancel, self.clear(), Role::Button, clear);
        }
        if self.rail.width > 0 {
            let mut node = Node::new(Role::Navigation);
            node.set_label(web!("emoji.categories"));
            tree.plain(Access::Read, self.rail, node);
            let grid = tree.enter();
            for (k, &(group, _)) in self.marks.iter().enumerate() {
                let r = self.category(k);
                let r = r.intersection(self.rail).unwrap_or(r);
                let name = heading(group);
                self.stop(tree, p, Button::Category(group), r, Role::Button, name);
            }
            tree.leave(grid);
        }
        if self.cells.is_empty() {
            say(tree, self.body, web!("emoji.noResults"));
        } else {
            let mut node = Node::new(Role::ListBox);
            node.set_label(search);
            tree.plain(Access::Read, self.body, node);
            let grid = tree.enter();
            let marked = self.cursor(p);
            let mut section = usize::MAX;
            for cell in &self.cells {
                if cell.section != section {
                    section = cell.section;
                    let caption = &self.sections[section];
                    let mut node = Node::new(Role::Heading);
                    node.set_label(heading(caption.group));
                    node.set_level(3);
                    tree.plain(Access::Read, self.head(caption), node);
                }
                let r = self.rect(cell);
                let r = r.intersection(self.body).unwrap_or(r);
                let (role, name) = (Role::ListBoxOption, self.code(p, cell.id));
                let node = self.stop(tree, p, Button::Item(cell.id), r, role, &name);
                node.add_action(Request::Click);
                node.set_selected(marked == Some(cell.id));
            }
            tree.leave(grid);
        }
        if self.foot.height > 0 {
            match self.named(p) {
                None => say(tree, self.foot, web!("emoji.choose")),
                Some(i) => {
                    say(tree, self.foot, &self.code(p, i));
                    if self.cell(i) >= EMOJI.len() {
                        say(tree, self.foot, web!("emoji.fromServer"));
                        let preview = |(b, ..): &&Control| matches!(b, Button::Preview(_));
                        if let Some((b, r, _)) = self.buttons.iter().find(preview) {
                            let name = tr!("Pokaż podgląd", "Show preview", "Vorschau anzeigen");
                            self.stop(tree, p, b.clone(), *r, Role::Button, name);
                        }
                    }
                }
            }
        }
        tree.leave(outer);
    }
    fn stop<'a>(
        &self,
        tree: &'a mut Snapshot,
        p: &Panel,
        b: Button,
        r: Rect,
        role: Role,
        name: &str,
    ) -> &'a mut Node {
        let held = p.home.focus.as_ref();
        let focused = !p.extra.away && held == Some(&b).filter(|b| **b != Button::Input);
        tree.control(Access::Emoji(EmojiStop(b)), r, role, name, focused)
    }
    /// The code of what cell `i` shows, as one types it.
    pub(super) fn code(&self, p: &Panel, i: usize) -> String {
        let own = self.cell(i);
        match EMOJI.get(own) {
            Some(row) => format!(":{}:", row.1),
            None => {
                let code = p.extra.emoji.get(own - EMOJI.len());
                code.cloned().unwrap_or_default()
            }
        }
    }
    /// A reader's focus on a place in the grid, which has the keys with it.
    fn take(&self, p: &mut Panel, EmojiStop(b): &EmojiStop) -> bool {
        match b {
            Button::Input => p.home.focus = None,
            Button::Item(i) => {
                let Some(at) = self.cells.iter().position(|c| c.id == *i) else {
                    return false;
                };
                self.mark(p, at);
            }
            Button::Category(group) => self.go_to(p, *group),
            b if self.buttons.iter().any(|(other, ..)| other == b) => {
                p.home.focus = Some(b.clone())
            }
            _ => return false,
        }
        p.extra.away = false;
        p.extra.keys = true;
        true
    }
}
impl EmojiPicker {
    /// The open grid in `place`, as the dialog `name`.
    pub(crate) fn read(&self, tree: &mut Snapshot, place: EmojiPlace, name: &str) {
        if self.is_open() {
            Grid::new(&self.panel, place).read(tree, &self.panel, name)
        }
    }
    /// The same with what stands in the dialog `over` the search.
    pub(crate) fn read_under(
        &self,
        tree: &mut Snapshot,
        place: EmojiPlace,
        name: &str,
        over: impl FnOnce(&mut Snapshot),
    ) {
        if self.is_open() {
            Grid::new(&self.panel, place).read_under(tree, &self.panel, name, over)
        }
    }
    pub(crate) fn take(&mut self, stop: &EmojiStop, place: EmojiPlace) -> bool {
        self.is_open() && Grid::new(&self.panel, place).take(&mut self.panel, stop)
    }
    /// Whether Tab leaves the grid from where its keys are.
    pub(crate) fn ends(&self, place: EmojiPlace, reverse: bool) -> bool {
        let stops = Grid::new(&self.panel, place).stops(&self.panel);
        let end = if reverse { stops.first() } else { stops.last() };
        end == Some(&self.panel.home.focus)
    }
    /// The keys come back to the grid, at its first stop or its last.
    pub(crate) fn come_back(&mut self, place: EmojiPlace, reverse: bool) {
        self.panel.home.focus = None;
        self.panel.extra.away = false;
        self.panel.extra.keys = true;
        if reverse {
            Grid::new(&self.panel, place).tab(&mut self.panel, true)
        }
    }
    /// The keys go to something beside the grid, which stays open.
    pub(crate) fn rest(&mut self) {
        self.panel.extra.away = true;
    }
}
impl ChatScene {
    /// The grid over a conversation's field.
    pub(in crate::social) fn accessible_dm_emoji(&self, tree: &mut Snapshot) -> bool {
        let there = self.social.extra.picking();
        if there {
            let name = web!("emoji.search");
            self.dm_grid().read(tree, &self.social, name);
        }
        there
    }
    /// The grid over the channel's field or a thread's.
    pub(crate) fn accessible_field_emoji(&self, tree: &mut Snapshot, thread: bool) {
        let here = |f: &&chips::Place| f.thread.is_some() == thread;
        if self.emoji.field().filter(here).is_some() {
            let name = web!("emoji.search");
            self.emoji.read(tree, self.field_emoji_place(), name);
        }
    }
    /// A reader's focus on a place in whichever grid is open.
    pub(crate) fn focus_emoji(&mut self, stop: &EmojiStop) -> bool {
        if self.reaction_picker_open() {
            return self.focus_reaction_emoji(stop);
        }
        if let Some(taken) = self.focus_poll_emoji(stop) {
            return taken;
        }
        if self.status_emoji_open() {
            return self.focus_status_emoji(stop);
        }
        if self.social.extra.picking() {
            return self.dm_grid().take(&mut self.social, stop);
        }
        if self.emoji.field().is_some() {
            let place = self.field_emoji_place();
            self.focus.focused = None;
            self.panel.keys(Keys::Elsewhere);
            return self.emoji.take(stop, place);
        }
        let place = self.bio_emoji_place().or_else(|| self.sound_emoji_place());
        place.is_some_and(|place| self.emoji.take(stop, place))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::Item;

    fn read(c: &ChatScene) -> Vec<Item> {
        Snapshot::new(1., None, Some(c)).items
    }
    fn named(tree: &[Item], role: Role, name: &str) -> usize {
        let it = |i: &Item| i.node.role() == role && i.node.label() == Some(name);
        tree.iter().position(it).unwrap_or_else(|| panic!("{name}"))
    }

    #[test]
    fn a_reader_finds_an_emoji_and_puts_it_in_a_message() {
        let mut c = dm_plain(1280, 800);
        dm_press(&mut c, Button::Emoji);
        c.social_result(View::Emoji(vec![":sun:".into()]));
        let tree = read(&c);
        assert_eq!(tree[0].node.role(), Role::Dialog);
        assert!(tree[named(&tree, Role::TextInput, web!("emoji.search"))].focused);
        // The tiles stand under their captions, the last ones out of sight.
        let list = named(&tree, Role::ListBox, web!("emoji.search"));
        let options = tree
            .iter()
            .filter(|i| i.node.role() == Role::ListBoxOption && i.inside == Some(list));
        assert_eq!(options.count(), EMOJI.len() + 1);
        let own = named(&tree, Role::Heading, web!("emoji.server"));
        assert_eq!(tree[own + 1].node.label(), Some(":sun:"));
        assert_eq!(tree[own + 1].node.is_selected(), Some(true));
        let last = format!(":{}:", EMOJI.last().unwrap().1);
        let last = &tree[named(&tree, Role::ListBoxOption, &last)];
        assert!(last.focus(None, Some(&mut c)));
        assert!(c.social.extra.scroll > 0);
        let now = read(&c);
        let held: Vec<_> = now.iter().filter(|i| i.focused).collect();
        assert!(held.len() == 1 && held[0].same_target(last));
        c.event(Event::Key(Key::Enter), 0);
        assert!(c.social.field.body.contains(EMOJI.last().unwrap().0));
        assert!(!c.social.extra.open());
    }

    #[test]
    fn a_search_leaves_a_reader_its_hits_alone() {
        let mut c = dm_plain(1280, 800);
        dm_press(&mut c, Button::Emoji);
        c.social_result(View::Emoji(vec![]));
        c.event(Event::Text("zzzz".into()), 0);
        let tree = read(&c);
        let none = Some(web!("emoji.noResults"));
        assert!(tree.iter().any(|i| i.node.value() == none));
        assert!(!tree.iter().any(|i| i.node.role() == Role::Navigation));
        let clear = named(&tree, Role::Button, web!("emoji.clearSearch"));
        assert!(tree[clear].focus(None, Some(&mut c)));
        c.event(Event::Key(Key::Enter), 0);
        let tree = read(&c);
        named(&tree, Role::Navigation, web!("emoji.categories"));
    }
}
