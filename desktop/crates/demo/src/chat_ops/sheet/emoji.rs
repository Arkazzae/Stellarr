//! The server's own emoji.
use super::panes::{Block, Control, Mark, Tone, button};
use super::*;

impl ChatScene {
    pub(super) fn emoji_pane(&self, b: &mut Vec<Block>) {
        let Some(list) = &self.sheet.emoji else {
            return self.sheet.unread(web!("srv.nav.emoji"), b);
        };
        b.push(Block::Section(tr_fmt!(
            "Emoji · {}",
            "Emoji · {}",
            "Emoji · {}",
            list.len()
        )));
        b.push(Block::Row(
            tr!("Kod emoji", "Emoji code", "Emoji-Code").into(),
            web!("srv.emoji.note").into(),
            Control::Input(0, ":party_frog:"),
        ));
        b.push(Block::Row(
            String::new(),
            String::new(),
            Control::Buttons(vec![button(
                web!("srv.emoji.upload"),
                Act::UploadEmoji,
                Tone::Plain,
            )]),
        ));
        if list.is_empty() {
            b.push(Block::Note(web!("srv.emoji.empty").into()))
        }
        for e in list {
            b.push(Block::Item {
                mark: Mark::Emoji(e.shortcode.clone()),
                title: format!(":{}:", e.shortcode),
                detail: String::new(),
                tag: None,
                buttons: vec![button(
                    web!("common.remove"),
                    Act::DeleteEmoji(e.clone()),
                    Tone::Danger,
                )],
            })
        }
    }
}
