//! The people banned from the server.
use super::panes::{Block, Mark, Tone, button};
use super::*;

impl ChatScene {
    pub(super) fn bans_pane(&self, b: &mut Vec<Block>) {
        match &self.sheet.bans {
            None => self.sheet.unread(web!("srv.bans.title"), b),
            Some(list) => {
                b.push(Block::Section(web!("srv.bans.title").into()));
                if list.is_empty() {
                    b.push(Block::Note(web!("srv.bans.empty").into()))
                }
                for ban in list {
                    b.push(Block::Item {
                        mark: Mark::Avatar(ban.user_id.clone()),
                        title: ban.display_name.clone(),
                        detail: ban.reason.clone(),
                        tag: None,
                        buttons: vec![button(
                            web!("srv.bans.unban"),
                            Act::Unban(ban.user_id.clone(), ban.display_name.clone()),
                            Tone::Plain,
                        )],
                    })
                }
            }
        }
    }
}
