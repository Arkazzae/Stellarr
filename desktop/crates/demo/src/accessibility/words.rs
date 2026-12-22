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
pub(crate) struct Words {
    left: Peekable<IntoIter<Word>>,
    /// Where the sections stand.
    sheet: Option<usize>,
}
impl Words {
    /// `words` from the top down, on the sheet the tree has just entered.
    pub fn on(sheet: Option<usize>, words: Vec<Word>) -> Self {
        let left = words.into_iter().peekable();
        Self { left, sheet }
    }
    /// The title of a page and the sentence under it.
    pub fn head(tree: &mut Snapshot, r: Rect, title: &str, about: &str) {
        let mut node = Node::new(Role::Heading);
        node.set_level(2);
        node.set_label(title);
        tree.plain(Target::Read, r, node);
        let mut node = Node::new(Role::Label);
        node.set_value(about);
        tree.plain(Target::Read, r, node);
    }
    /// Reads those that begin over `y`. A title opens its section, as the
    /// web's named one.
    pub fn over(&mut self, tree: &mut Snapshot, y: i32) {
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
    /// Reads what is left, and leaves the last section.
    pub fn rest(&mut self, tree: &mut Snapshot) {
        self.over(tree, i32::MAX);
        tree.leave(self.sheet);
    }
}
