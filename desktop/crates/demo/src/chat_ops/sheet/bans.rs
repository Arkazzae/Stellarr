//! The people banned from the server, the web's `BansPane`.
use super::panes::{Block, Tone, button};
use super::rows::{End, Row, Words};
use super::*;
use stellarr_client::chat_ops::agenda::clock;

impl ChatScene {
    pub(super) fn bans_pane(&self, b: &mut Vec<Block>) {
        let title = web!("srv.bans.title");
        let Some(list) = &self.sheet.bans else {
            return self.sheet.unread(title, b);
        };
        b.push(Block::Counted(title.into(), list.len().to_string()));
        self.sheet.refused(b);
        if list.is_empty() {
            b.push(Words::empty(web!("srv.bans.empty")));
        }
        for ban in list {
            let unban = button(
                web!("srv.bans.unban"),
                Act::Unban(ban.user_id.clone(), ban.display_name.clone()),
                Tone::Plain,
            );
            let said = language::filled(
                web_form!("srv.bans.unbanNamed"),
                &[("name", &ban.display_name)],
            );
            b.push(Block::Own(Box::new(Row {
                face: Some((ban.user_id.clone(), false)),
                title: ban.display_name.clone(),
                detail: language::filled(
                    web_form!("srv.bans.meta"),
                    &[
                        ("name", &ban.banned_by_name),
                        ("date", &clock::short_date(&ban.banned_at)),
                        ("reason", &ban.reason),
                    ],
                ),
                ends: vec![End::Button(unban.said(said).off(self.sheet.busy()))],
                ..Row::default()
            })));
        }
    }
}
