//! The server's invite links.
use super::panes::{Block, Mark, Tone, button, date};
use super::*;

impl ChatScene {
    pub(super) fn invites(&self, b: &mut Vec<Block>) {
        let Some(list) = &self.sheet.invites else {
            return self.sheet.unread(web!("srv.invites.title"), b);
        };
        b.push(Block::Head(vec![button(
            web!("settings.newInvite"),
            Act::CreateInvite,
            Tone::Plain,
        )]));
        b.push(Block::Section(tr_fmt!(
            "{} · {}",
            "{} · {}",
            "{} · {}",
            web!("srv.invites.title"),
            list.len()
        )));
        if list.is_empty() {
            b.push(Block::Note(web!("srv.invites.empty").into()))
        }
        for invite in list {
            let uses = language::counted(
                invite.uses as u32,
                ["użycie", "użycia", "użyć"],
                ["use", "uses"],
                ["Nutzung", "Nutzungen"],
            );
            b.push(Block::Item {
                mark: Mark::Icon("link"),
                title: invite.url.clone(),
                detail: match &invite.expires_at {
                    Some(at) => format!("{} · {uses} · {}", invite.created_by_name, date(at)),
                    None => format!("{} · {uses}", invite.created_by_name),
                },
                tag: None,
                buttons: vec![
                    button(
                        web!("srv.invites.copy"),
                        Act::Copy(invite.url.clone()),
                        Tone::Plain,
                    ),
                    button(
                        web!("settings.revoke"),
                        Act::Revoke(invite.id.clone()),
                        Tone::Danger,
                    ),
                ],
            })
        }
        b.push(Block::Note(web!("srv.invites.note").into()));
    }
}
