//! Entry points the rails call into dialogs owned elsewhere. Each is one call
//! so it can follow those dialogs when they move.
use super::*;
use stellarr_client::chat_ops::{activities::Request as Activities, servers::Request as Servers};

impl ChatScene {
    /// Launcher: create a server.
    pub(crate) fn open_server_create(&mut self) {
        servers::choose(&mut self.tools, servers::Step::Create)
    }
    /// Launcher: browse public servers.
    pub(crate) fn open_server_discovery(&mut self) {
        let op = Op::Servers(Servers::Discover);
        self.tools.show(
            web!("shell.findServers"),
            "",
            vec![run(web!("shell.browsePublic"), op)],
        );
        self.choose(0);
    }
    /// Launcher: activities for oneself.
    pub(crate) fn open_personal_activities(&mut self) {
        let op = Op::Activity(Activities::List("personal".into()));
        self.tools.show(
            web!("activities.solo"),
            "",
            vec![run(web!("activities.solo"), op)],
        );
        self.choose(0);
    }
}

impl ChatScene {
    /// Header and channel menu: the server's invites.
    pub(crate) fn open_server_invites(&mut self) {
        self.shell.drawer = false;
        self.tools.show(
            web!("shell.inviteToServer"),
            "",
            vec![moderation::task(
                web!("common.inviteFriends"),
                Task::Invites,
            )],
        );
        self.choose(0);
    }
    /// The channel's own dialog for managers, notification mutes for members.
    pub(crate) fn open_channel_settings(&mut self, room: stellarr_client::chat_ops::admin::Room) {
        self.shell.drawer = false;
        if self.suggestions.allowed("manageChannels") {
            self.tools.editor_form(Box::new(admin::Edit::Room(room)));
        } else if room.kind == "text" {
            self.tools.show(
                web!("voiceBar.channelSettings"),
                "",
                vec![admin::notices::personal()],
            );
            self.choose(0);
        }
    }
    pub(crate) fn confirm_channel_delete(&mut self, room: stellarr_client::chat_ops::admin::Room) {
        if !self.suggestions.allowed("manageChannels") {
            return;
        }
        let title = tr_fmt!(
            "Usuń kanał #{}",
            "Delete channel #{}",
            "Kanal #{} löschen",
            room.name
        );
        let width = self.geometry.w;
        self.tools
            .confirmation(title, Task::DeleteChannel(room.id), width);
    }
    /// Saves a personal channel mute without a dialog. The bell changes at
    /// once; the answer replaces the marks with the server's list, and a
    /// failure puts the old mark back and says why.
    pub(crate) fn submit_channel_mute(&mut self, id: String, muted: bool) {
        use stellarr_client::chat_ops::admin::{
            Request,
            notices::{Edit, Source},
        };
        let was = self.shell.muted.contains(&id);
        if muted {
            self.shell.muted.insert(id.clone());
        } else {
            self.shell.muted.remove(&id);
        }
        self.shell.rail_quiet = Some((self.active, id.clone(), was));
        let op = Op::Admin(Request::Notices(
            Source::Personal,
            Some(Edit::Mute(id, muted)),
        ));
        self.action = Some(Action::Chat(self.active, op));
    }
    /// Takes the answer to the rail's quiet mute. True when it was the rail's;
    /// a dialog waiting on its own request keeps its answers.
    pub(crate) fn rail_quiet_result(&mut self, i: usize, result: &ResultView) -> bool {
        use stellarr_client::chat_ops::admin::Panel;
        if self.tools.busy || self.shell.rail_quiet.as_ref().is_none_or(|q| q.0 != i) {
            return false;
        }
        match result {
            ResultView::Admin(Panel::Notices(view)) if view.defaults.is_none() => {
                self.shell.rail_quiet = None;
                self.shell.muted = view
                    .channels
                    .iter()
                    .filter(|(_, on)| *on)
                    .map(|(r, _)| r.id.clone())
                    .collect();
            }
            ResultView::Error(e) => {
                if let Some((_, id, was)) = self.shell.rail_quiet.take() {
                    if was {
                        self.shell.muted.insert(id);
                    } else {
                        self.shell.muted.remove(&id);
                    }
                }
                self.notice(language::worker_message(e));
            }
            _ => return false,
        }
        true
    }
}
