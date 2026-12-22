//! The grid a status takes its emoji from, for a screen reader. The panel
//! itself is read by `accessible_account`.
use super::*;
use crate::accessibility::Snapshot;
use crate::social::{EmojiPlace, EmojiStop};

impl ChatScene {
    pub(crate) fn status_emoji_open(&self) -> bool {
        self.account_open() && self.shell.account.picker.is_open()
    }
    fn status_emoji_place(&self) -> Option<EmojiPlace> {
        let grid = self.account_grid(&self.account_layout()?)?;
        Some(self.emoji_place(grid, false))
    }
    pub(crate) fn accessible_status_emoji(&self, tree: &mut Snapshot) {
        if let Some(place) = self.status_emoji_place() {
            let name = web!("account.chooseEmoji");
            self.shell.account.picker.read(tree, place, name);
        }
    }
    pub(crate) fn focus_status_emoji(&mut self, stop: &EmojiStop) -> bool {
        let place = self.status_emoji_place();
        place.is_some_and(|place| self.shell.account.picker.take(stop, place))
    }
}
