//! Everyone on the server with their role, the web's `MembersPane`. The
//! role is a pill that opens the list of roles; kicking and banning are in
//! the menu beside it.
use super::form::{boxed, field_height};
use super::frame::{Frame, Paint};
use super::menu::Item;
use super::panes::{Block, Tone, button, tint};
use super::piece::Piece;
use super::rows::{End, Role, Row, Words};
use super::*;
use crate::appearance::rows::px;
use stellarr_client::chat_ops::agenda::clock;

/// `.ss-search`: the field over the rows, in their card.
struct Find;
impl Piece for Find {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let from = px(at.y) + f.rest;
        let tall = field_height(f.large());
        let r = boxed(at.x, from + px(16), at.width, tall);
        f.paint.push(Paint::Search(r));
        f.targets.push((r, Hit::Query, true));
        f.ends(at.y, from + px(16 + 6) + tall)
    }
    fn ruled(&self) -> bool {
        false
    }
}

impl ChatScene {
    pub(super) fn member_rows(&self, c: &Context, b: &mut Vec<Block>) {
        let assigns = self.can("manageMembers");
        let removes = self.can("moderateMembers") || self.can("manageBans");
        if !assigns {
            b.push(Block::Note(web!("settings.membersUnsupported").into()));
        }
        b.push(Block::Counted(
            web!("srv.nav.members").into(),
            c.members.len().to_string(),
        ));
        self.sheet.refused(b);
        if c.members.is_empty() {
            return b.push(Words::empty(web!("settings.noMembers")));
        }
        b.push(Block::Own(Box::new(Find)));
        let query = self.sheet.query.body.trim().to_lowercase();
        let before = b.len();
        for m in &c.members {
            let (id, name) = (&m.user.id, &m.user.display_name);
            if !query.is_empty() && !name.to_lowercase().contains(&query) {
                continue;
            }
            let me = *id == self.shell.me_id;
            let role = c.roles.iter().find(|r| r.id == m.role_id);
            // The owner's role is fixed: handing the server over is a
            // transfer.
            let fixed = role.is_some_and(|r| r.is_owner);
            let mut ends = vec![];
            if me {
                ends.push(End::Tag(web!("srv.members.you").into()));
            }
            if let Some(role) = role {
                let opens = assigns && !me && !fixed;
                let said = || {
                    language::filled(
                        web_form!("srv.members.role"),
                        &[("name", name), ("role", &role.name)],
                    )
                };
                ends.push(End::Role(Role {
                    name: role.name.clone(),
                    color: tint(&role.color),
                    menu: opens.then(|| (Act::RoleMenu(id.clone()), said())),
                    off: self.sheet.busy(),
                }));
            }
            ends.push(if removes && !me && !fixed {
                let more = language::filled(web_form!("srv.members.more"), &[("name", name)]);
                let b = button("", Act::MemberMenu(id.clone()), Tone::Quiet);
                End::Button(b.icon("dots", 16).said(more))
            } else {
                End::Space(32)
            });
            let joined = clock::short_date(&m.joined_at);
            b.push(Block::Own(Box::new(Row {
                face: Some((id.clone(), true)),
                title: name.clone(),
                detail: if joined.is_empty() {
                    joined
                } else {
                    language::filled(web_form!("srv.members.joined"), &[("date", &joined)])
                },
                ends,
                fold: Some(48),
                ..Row::default()
            })));
        }
        if b.len() == before {
            b.push(Words::none(web!("srv.members.none")));
        }
    }
    /// Every role but the owner's, the member's own ticked.
    pub(super) fn role_items(&self, user: &str) -> Vec<Item> {
        let Some(c) = &self.sheet.context else {
            return vec![];
        };
        let Some(member) = c.members.iter().find(|m| m.user.id == user) else {
            return vec![];
        };
        let roles = c.roles.iter().filter(|r| !r.is_owner).map(|r| Item {
            label: r.name.clone(),
            icon: "shield",
            color: tint(&r.color),
            chosen: Some(r.id == member.role_id),
            danger: false,
            act: Act::Assign(user.into(), r.id.clone()),
        });
        roles.collect()
    }
    pub(super) fn member_items(&self, user: &str) -> Vec<Item> {
        let c = self.sheet.context.as_ref();
        let Some(m) = c.and_then(|c| c.members.iter().find(|m| m.user.id == user)) else {
            return vec![];
        };
        let name = &m.user.display_name;
        let item = |label: &str, icon, act| Item {
            label: label.into(),
            icon,
            color: None,
            chosen: None,
            danger: true,
            act,
        };
        let kick = self.can("moderateMembers").then(|| {
            item(
                web!("common.kickFromServer"),
                "signout",
                Act::Kick(user.into(), name.clone()),
            )
        });
        let ban = self.can("manageBans").then(|| {
            item(
                web!("common.ban"),
                "ban",
                Act::Ban(user.into(), name.clone()),
            )
        });
        kick.into_iter().chain(ban).collect()
    }
}
