//! Everyone on the server with their role.
use super::panes::{Block, Mark, Tone, button, date};
use super::*;

impl ChatScene {
    pub(super) fn member_rows(&self, c: &Context, b: &mut Vec<Block>) {
        let query = self.sheet.query.body.trim().to_lowercase();
        let owner = c.roles.iter().find(|r| r.is_owner).map(|r| r.id.as_str());
        b.push(Block::Search);
        let shown: Vec<_> = c
            .members
            .iter()
            .filter(|m| query.is_empty() || m.user.display_name.to_lowercase().contains(&query))
            .collect();
        b.push(Block::Section(tr_fmt!(
            "{} · {}",
            "{} · {}",
            "{} · {}",
            web!("srv.nav.members"),
            c.members.len()
        )));
        if shown.is_empty() {
            b.push(Block::Note(web!("srv.members.none").into()));
        }
        for m in shown {
            let me = m.user.id == self.shell.me_id;
            let held_by_owner = owner.is_some_and(|o| o == m.role_id);
            let role = c.roles.iter().find(|r| r.id == m.role_id);
            let mut buttons = vec![];
            if !me && !held_by_owner {
                if self.can("manageMembers") {
                    buttons.push(button(
                        role.map_or("—", |r| r.name.as_str()),
                        Act::Assign(m.user.id.clone(), m.role_id.clone()),
                        Tone::Plain,
                    ))
                }
                if self.can("moderateMembers") {
                    buttons.push(button(
                        web!("common.kick"),
                        Act::Kick(m.user.id.clone(), m.user.display_name.clone()),
                        Tone::Plain,
                    ))
                }
                if self.can("manageBans") {
                    buttons.push(button(
                        web!("common.ban"),
                        Act::Ban(m.user.id.clone(), m.user.display_name.clone()),
                        Tone::Danger,
                    ))
                }
            }
            b.push(Block::Item {
                mark: Mark::Avatar(m.user.id.clone()),
                title: m.user.display_name.clone(),
                detail: if buttons.is_empty() || !self.can("manageMembers") {
                    let role = role.map_or("", |r| r.name.as_str());
                    if m.joined_at.is_empty() {
                        role.into()
                    } else {
                        format!("{role} · {}", date(&m.joined_at))
                    }
                } else if m.joined_at.is_empty() {
                    String::new()
                } else {
                    date(&m.joined_at).into()
                },
                tag: me.then(|| web!("srv.members.you").into()),
                buttons,
            });
        }
    }
    /// The member's role, picked from the server's roles below the owner.
    pub(super) fn role_menu(&mut self, user: String, current: String) {
        let Some(c) = &self.sheet.context else { return };
        let name = c
            .members
            .iter()
            .find(|m| m.user.id == user)
            .map_or_else(String::new, |m| m.user.display_name.clone());
        let options: Vec<_> = c
            .roles
            .iter()
            .filter(|r| !r.is_owner && r.id != current)
            .map(|r| (r.name.clone(), r.id.clone()))
            .collect();
        self.sheet.confirm = Some(Confirm {
            title: tr_fmt!("Rola: {name}", "Role: {name}", "Rolle: {name}"),
            detail: tr!(
                "Nowa rola zastąpi obecny wybór ról tej osoby.",
                "The new role replaces this person's role selection.",
                "Die neue Rolle ersetzt die Rollenauswahl dieser Person."
            )
            .into(),
            button: String::new(),
            act: Act::Assign(user, String::new()),
            typed: None,
            field: Draft::default(),
        });
        self.sheet.choices = options;
    }
}
