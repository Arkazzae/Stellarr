//! The table of what reaches you for assistive technology, as the web has
//! it: the outcomes' heads, and a row for each event with a cell under every
//! head. What stands in a cell is read as any control of the pane.
use super::*;
use crate::accessibility::words::Words;
use crate::accessibility::{Snapshot, Target as Access};
use crate::appearance::pane::Layout;
use accesskit::{Node, Role};

/// Where the table and its open row stand in the tree.
pub(in crate::appearance) struct Table {
    whole: usize,
    row: usize,
    /// The heads' line and the rows, from the top down.
    lines: Vec<Rect>,
}
fn push(tree: &mut Snapshot, role: Role, r: Rect, name: &str) -> usize {
    let mut node = Node::new(role);
    if !name.is_empty() {
        node.set_label(name);
    }
    tree.plain(Access::Read, r, node);
    tree.items.len() - 1
}
impl Table {
    /// Opens the table before its first cell. Its heads and its events' names
    /// are read here, and not again among the pane's other `words`.
    pub fn open(tree: &mut Snapshot, l: &Layout, words: &mut Words) -> Self {
        // The box it stands in begins at the heads and goes on under the
        // rows, which end with a line each.
        let mut top = None;
        let mut lines = vec![];
        for (i, d) in l.decor.iter().enumerate() {
            match (d, top) {
                (Decor::Group(r), None) => top = Some(r.y - l.lift(i)),
                (Decor::Rule(r), Some(y)) if lines.len() <= ROWS => {
                    let end = r.y - l.lift(i);
                    lines.push(Rect::new(r.x, y, r.width, (end - y).max(0) as u32));
                    top = Some(end);
                }
                _ => {}
            }
        }
        words.over(tree, i32::MIN);
        words.skip(top.unwrap_or(i32::MIN));
        let all = lines.iter().copied().reduce(Rect::union);
        let whole = push(tree, Role::Table, all.unwrap_or(l.body), "");
        let mut table = Self {
            whole,
            row: whole,
            lines,
        };
        table.row(tree, 0);
        let head = table.line(0);
        push(
            tree,
            Role::ColumnHeader,
            head,
            web!("notifications.stage.title"),
        );
        let cells = l.items.iter().filter(|i| i.scrolling).take(COLUMNS);
        for (k, item) in cells.enumerate() {
            let r = Rect::new(item.rect.x, head.y, item.rect.width, head.height);
            push(tree, Role::ColumnHeader, r, outcome(k).1);
        }
        table
    }
    fn line(&self, k: usize) -> Rect {
        self.lines.get(k).copied().unwrap_or_default()
    }
    fn row(&mut self, tree: &mut Snapshot, k: usize) {
        tree.leave(Some(self.whole));
        self.row = push(tree, Role::Row, self.line(k), "");
        tree.enter();
    }
    /// Goes on to a cell, at `r`, after the name of its event.
    pub fn go(&mut self, tree: &mut Snapshot, cell: u8, r: Rect) {
        let (row, col) = (cell as usize / COLUMNS, cell as usize % COLUMNS);
        if col == 0 {
            self.row(tree, row + 1);
            let (_, name, place) = example(row);
            let line = self.line(row + 1);
            let head = Rect::new(line.x, line.y, (r.x - line.x).max(0) as u32, line.height);
            push(tree, Role::RowHeader, head, &format!("{name}, {place}"));
        }
        tree.leave(Some(self.row));
        push(tree, Role::Cell, r, "");
        tree.enter();
    }
}
