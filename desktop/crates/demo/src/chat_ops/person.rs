use super::*;
use stellarr_client::social::Op as SocialOp;

impl ChatScene {
    fn relations(&self, id: &str) -> Vec<(&'static str, SocialOp)> {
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
    pub(crate) fn person_icon(&self, id: &str) -> &'static str {
        match self.relations(id).first().map(|(_, op)| op) {
            Some(SocialOp::Invite(_)) => "userAdd",
            Some(SocialOp::Unblock(_)) => "unlock",
            Some(SocialOp::Accept(_)) => "tick",
            Some(SocialOp::Dismiss(_)) => "clock",
            _ => "dots",
        }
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
        if !self.social.list.blocked.iter().any(|m| m.id == id) {
            choices.push((
                web!("common.message").into(),
                Pick::Relationship(id.clone(), Box::new(SocialOp::Open(id.clone()))),
            ));
        }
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
    pub(crate) fn relationship(&mut self, id: String, op: SocialOp) {
        let allowed = if let SocialOp::Open(peer) = &op {
            id == *peer && !self.social.list.blocked.iter().any(|m| m.id == id)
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
        self.activate(Control::Social);
        self.action = Some(Action::Social(op));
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
