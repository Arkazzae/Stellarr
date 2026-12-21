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
