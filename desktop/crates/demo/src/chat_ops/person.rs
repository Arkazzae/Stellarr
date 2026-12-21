use super::*;
use crate::roster::{MenuItem, Origin};
use stellarr_client::chat_ops::admin::{
    Request,
    voice_members::{Change, Channel, Participant},
};
use stellarr_client::social::Op as SocialOp;

/// A member menu action that asks first. It is checked again when confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Deed {
    item: MenuItem,
    id: String,
    origin: Origin,
}

/// Moderation of one person, shared by the member menu and the server
/// settings panes. The worker and the server check rights and rank again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Moderation {
    Kick,
    /// The reason is trimmed and cut to 200 characters, as on web.
    Ban(String),
    /// Leaves the voice channel the person sits in now.
    Disconnect,
}

impl ChatScene {
    pub(crate) fn relations(&self, id: &str) -> Vec<(&'static str, SocialOp)> {
        let Some(m) = self.shell.members.iter().find(|m| m.id == id) else {
            return vec![];
        };
        let list = &self.social.list;
        if list.blocked.iter().any(|u| u.id == id) {
            return vec![(web!("common.unblock"), SocialOp::Unblock(id.into()))];
        }
        if let Some(req) = list.requests.iter().find(|req| req.user.id == id) {
            let dismiss = SocialOp::Dismiss(req.id.clone());
            return if req.direction == "incoming" {
                vec![
                    (
                        web!("profile.acceptTitle"),
                        SocialOp::Accept(req.id.clone()),
                    ),
                    (web!("profile.declineTitle"), dismiss),
                ]
            } else {
                vec![(web!("profile.cancelTitle"), dismiss)]
            };
        }
        if list.friends.iter().any(|f| f.user.id == id) || m.username.is_empty() {
            return vec![];
        }
        vec![(
            web!("common.addFriend"),
            SocialOp::Invite(m.username.clone()),
        )]
    }
    pub(crate) fn person_actions(&mut self, id: String) {
        let Some(member) = self.shell.members.iter().find(|m| m.id == id) else {
            return;
        };
        if member.id == self.shell.me_id {
            return self.open_account_card();
        }
        let mut choices = vec![];
        for (name, op) in self.relations(&id) {
            choices.push((name.into(), Pick::Relationship(id.clone(), Box::new(op))));
        }
        choices.push((
            web!("common.message").into(),
            Pick::Relationship(id.clone(), Box::new(SocialOp::Open(id.clone()))),
        ));
        if self.suggestions.allowed("moderateMembers") {
            choices.push(moderation::confirm(
                tr_fmt!(
                    "Usuń z serwera · {}",
                    "Kick from server · {}",
                    "Vom Server entfernen · {}",
                    member.display_name
                ),
                Task::Kick(id.clone()),
            ));
        }
        if self.suggestions.allowed("manageBans") {
            choices.push(moderation::confirm(
                tr_fmt!(
                    "Zablokuj na serwerze · {}",
                    "Ban from server · {}",
                    "Auf Server sperren · {}",
                    member.display_name
                ),
                Task::Ban(id, String::new()),
            ));
        }
        self.tools.show(member.display_name.clone(), "", choices);
    }
    /// The question the web client asks before a destructive member action:
    /// the question, its consequence, who it is about, Cancel first.
    pub(crate) fn confirm_deed(&mut self, item: MenuItem, id: String, origin: Origin) {
        let Some(name) = self.person_name(&id).map(str::to_owned) else {
            return;
        };
        let (title, description, confirm) = match item {
            MenuItem::RemoveFriend => (
                web!("confirm.removeFriendTitle"),
                web!("confirm.removeFriendDescription"),
                web!("common.remove"),
            ),
            MenuItem::Block => (
                web!("confirm.blockTitle"),
                web!("confirm.blockDescription"),
                web!("common.block"),
            ),
            MenuItem::KickChannel => (
                web!("confirm.kickChannelTitle"),
                web!("confirm.kickChannelDescription"),
                web!("voiceBar.disconnect"),
            ),
            MenuItem::Kick => (
                web!("confirm.kickTitle"),
                web!("confirm.kickDescription"),
                web!("common.kick"),
            ),
            MenuItem::Ban => (
                web!("confirm.banTitle"),
                web!("confirm.banDescription"),
                web!("common.ban"),
            ),
            _ => return,
        };
        let subject = match self.shell.members.iter().find(|m| m.id == id) {
            Some(m) if !m.username.is_empty() => format!("{name} · @{}", m.username),
            _ => name,
        };
        let w = self.geometry.w;
        let mut rows = vec![(web!("friends.cancel").into(), Pick::Close)];
        admin::bots::info(&mut rows, description, w);
        rows.push((subject, Pick::Info));
        let ban = item == MenuItem::Ban;
        if ban {
            admin::bots::info(&mut rows, web!("confirm.banHint"), w);
        }
        rows.push((
            confirm.into(),
            Pick::Deed(Box::new(Deed { item, id, origin })),
        ));
        let hint = if ban {
            format!(
                "{} · {}",
                web!("confirm.reasonLabel"),
                web!("confirm.reasonPlaceholder")
            )
        } else {
            String::new()
        };
        // The menu opens only with no sheet up, so a thread destination is a
        // leftover and must not wrap the request into a thread post.
        self.tools.thread = None;
        self.tools.thread_row = None;
        self.tools.show(title, &hint, rows);
        self.tools.choices.pop();
        self.tools.deed = true;
    }
    /// **/kick** and **/ban**: the same question, with the reason given.
    pub(crate) fn ask_removal(&mut self, ban: bool, id: &str, reason: &str) {
        let item = if ban { MenuItem::Ban } else { MenuItem::Kick };
        self.confirm_deed(item, id.to_owned(), Origin::Row { more: false });
        if self.tools.is_open() {
            self.tools.edit = Draft::kept(reason);
        }
    }
    /// Rechecks a confirmed action against the current member, seat and
    /// rights, then returns the request to send.
    pub(super) fn deed_op(&mut self, deed: Deed) -> Option<Op> {
        let Deed { item, id, origin } = deed;
        if !self.offers(&id, origin, item) {
            self.tools.error = tr!(
                "Profil zmienił się. Otwórz go ponownie.",
                "Profile changed. Open it again.",
                "Profil geändert. Bitte erneut öffnen."
            )
            .into();
            return None;
        }
        Some(match item {
            MenuItem::RemoveFriend | MenuItem::Block => {
                self.tools = Tools::default();
                self.quiet_relation(if item == MenuItem::Block {
                    SocialOp::Block(id)
                } else {
                    SocialOp::Remove(id)
                });
                return None;
            }
            MenuItem::Kick => self.moderation_op(&id, Moderation::Kick)?,
            MenuItem::Ban => {
                let reason = self.tools.edit.body.clone();
                self.moderation_op(&id, Moderation::Ban(reason))?
            }
            MenuItem::KickChannel => self.moderation_op(&id, Moderation::Disconnect)?,
            _ => return None,
        })
    }
    /// The request for one moderation step, or None when the person no
    /// longer sits in voice. Callers send it as `Action::Chat` and read the
    /// outcome in `chat_result`.
    pub(crate) fn moderation_op(&self, id: &str, deed: Moderation) -> Option<Op> {
        Some(match deed {
            Moderation::Kick => Op::Moderate(Task::Kick(id.into())),
            Moderation::Ban(reason) => Op::Moderate(Task::Ban(
                id.into(),
                reason.trim().chars().take(200).collect(),
            )),
            Moderation::Disconnect => {
                let (room, seat) = self.seat_of(id)?;
                let room = &self.voice.as_ref()?.rooms[room];
                Op::Admin(Request::VoiceMembers(Some(Box::new(Change {
                    from: Channel {
                        id: room.id.clone(),
                        name: room.name.clone(),
                    },
                    member: Participant {
                        user_id: id.into(),
                        display_name: seat.display_name.clone(),
                    },
                    to: None,
                }))))
            }
        })
    }
    /// Runs a relationship action for the card, its sheet or the member
    /// menu. Friendship changes go out quietly; only a conversation opens the
    /// panel.
    pub(crate) fn relationship(&mut self, id: String, op: SocialOp) {
        let blocked = self.social.list.blocked.iter().any(|m| m.id == id);
        let allowed = if let SocialOp::Open(peer) = &op {
            id == *peer
        } else {
            self.relations(&id)
                .iter()
                .any(|(_, allowed)| *allowed == op)
        };
        if !allowed || !self.shell.members.iter().any(|m| m.id == id) || id == self.shell.me_id {
            self.tools.error = tr!(
                "Profil zmienił się. Otwórz go ponownie.",
                "Profile changed. Open it again.",
                "Profil geändert. Bitte erneut öffnen."
            )
            .into();
            return;
        }
        self.tools = Tools::default();
        match op {
            // The server refuses a conversation with someone you blocked.
            SocialOp::Open(_) if blocked => self.notice(tr!(
                "Odblokuj tę osobę, żeby do niej napisać.",
                "Unblock this person to write to them.",
                "Entsperren Sie diese Person, um ihr zu schreiben."
            )),
            SocialOp::Open(_) => {
                self.activate(Control::Social);
                self.action = Some(Action::Social(op));
            }
            op => self.quiet_relation(op),
        }
    }
}

#[test]
fn relationship_rechecks_the_current_member_before_sending() {
    let mut scene =
        ChatScene::connected(1280, 720, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
    let mut m = roster::demo_member("id".into(), "Ada".into(), true);
    m.username = "ada".into();
    scene.roster_members(&[m.clone()]);
    scene.person_actions("id".into());
    m.username = "inna".into();
    scene.roster_members(&[m]);
    scene.choose(0);
    assert!(scene.take_action().is_none());
    scene.person_actions("id".into());
    scene.choose(0);
    assert!(
        matches!(scene.take_action(),Some(Action::Social(SocialOp::Invite(name))) if name=="inna")
    );
}

#[test]
fn blocked_people_keep_the_message_item_and_learn_why_it_cannot_open() {
    let mut scene =
        ChatScene::connected(1280, 720, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
    let mut m = roster::demo_member("id".into(), "Ada".into(), true);
    m.username = "ada".into();
    scene.roster_members(&[m]);
    scene
        .social
        .list
        .blocked
        .push(stellarr_client::social::User {
            id: "id".into(),
            ..Default::default()
        });
    scene.person_actions("id".into());
    let message = scene
        .tools
        .choices
        .iter()
        .position(|(name, _)| name == web!("common.message"))
        .expect("message item");
    scene.choose(message);
    assert!(scene.take_action().is_none() && !scene.social.open && !scene.tools.is_open());
    assert_eq!(
        scene.live.as_ref().unwrap().notice,
        "Odblokuj tę osobę, żeby do niej napisać."
    );
    scene.person_actions("id".into());
    scene.choose(0);
    assert_eq!(
        scene.take_action(),
        Some(Action::Social(SocialOp::Unblock("id".into())))
    );
    assert!(!scene.social.open && scene.shell.relation.is_some());
}
