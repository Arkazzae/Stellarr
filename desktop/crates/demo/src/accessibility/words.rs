//! What a sheet writes beside its controls: a section's title, a row's title
//! and what is under it, a note. Read between the controls as they stand.
use super::*;
use std::iter::Peekable;
use std::vec::IntoIter;

pub(crate) struct Word {
    pub r: Rect,
    pub words: String,
    /// It names what follows it, up to the next one.
    pub title: bool,
}
/// The place, the title and the sentence of a page.
pub(crate) type Head = (Rect, &'static str, &'static str);
pub(crate) struct Words {
    /// What stands over the page, until it is read.
    head: Option<Head>,
    left: Peekable<IntoIter<Word>>,
    /// Where the sections stand.
    sheet: Option<usize>,
}
impl Words {
    /// `words` from the top down, on the sheet the tree has just entered.
    pub fn on(sheet: Option<usize>, head: Option<Head>, words: Vec<Word>) -> Self {
        let left = words.into_iter().peekable();
        Self { head, left, sheet }
    }
    fn head(tree: &mut Snapshot, (r, title, about): Head) {
        let mut node = Node::new(Role::Heading);
        node.set_level(2);
        node.set_label(title);
        tree.plain(Target::Read, r, node);
        let mut node = Node::new(Role::Label);
        node.set_value(about);
        tree.plain(Target::Read, r, node);
    }
    /// Reads those that begin over `y`, and the page's own title before the
    /// first of them. A title opens its section, as the
    /// web's named one.
    pub fn over(&mut self, tree: &mut Snapshot, y: i32) {
        if let Some(head) = self.head.take() {
            Self::head(tree, head);
        }
        while let Some(word) = self.left.next_if(|word| word.r.y < y) {
            let role = if word.title {
                Role::Region
            } else {
                Role::Label
            };
            let mut node = Node::new(role);
            if word.title {
                tree.leave(self.sheet);
                node.set_label(word.words);
            } else {
                node.set_value(word.words);
            }
            tree.plain(Target::Read, word.r, node);
            if word.title {
                tree.enter();
            }
        }
    }
    /// Leaves out those that begin over `y`: something else reads them.
    pub fn skip(&mut self, y: i32) {
        while self.left.next_if(|word| word.r.y < y).is_some() {}
    }
    /// Reads what is left, and leaves the last section.
    pub fn rest(&mut self, tree: &mut Snapshot) {
        self.over(tree, i32::MAX);
        tree.leave(self.sheet);
    }
}
