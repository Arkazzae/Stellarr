//! The server's audit log: who changed what, newest first.
use super::panes::{Block, Mark, Tone, button, loading};
use super::*;

impl ChatScene {
    pub(super) fn audit_pane(&self, b: &mut Vec<Block>) {
        match &self.sheet.audit {
            None => b.push(loading()),
            Some(rows) => {
                b.push(Block::Section(web!("srv.nav.audit").into()));
                if rows.is_empty() {
                    b.push(Block::Note(web!("srv.audit.empty").into()))
                }
                for row in rows {
                    let who = row.actor.as_ref().map_or("", |a| a.display_name.as_str());
                    b.push(Block::Item {
                        mark: Mark::Icon("clipboard"),
                        title: row.summary.clone(),
                        detail: if who.is_empty() {
                            row.at.replace('T', " ").chars().take(16).collect()
                        } else {
                            format!(
                                "{who} · {}",
                                row.at
                                    .replace('T', " ")
                                    .chars()
                                    .take(16)
                                    .collect::<String>()
                            )
                        },
                        tag: None,
                        buttons: vec![],
                    })
                }
                if self.sheet.audit_more {
                    b.push(Block::Head(vec![button(
                        web!("srv.audit.older"),
                        Act::Older,
                        Tone::Plain,
                    )]))
                }
            }
        }
    }
}
