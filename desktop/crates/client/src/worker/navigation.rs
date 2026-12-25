use super::*;
use crate::{
    NavigationContext,
    chat_ops::admin::order::{self, Layout},
    http::Bootstrap,
};

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "ChannelLayoutChanged"
            | "SectionOrderChanged"
            | "ServerUpdated"
            | "PermissionsChanged"
            | "ChannelAccessChanged"
    )
}

/// Whether the read that starts now covers an update that already waits: what
/// it tells of is in the answer.
pub(super) fn covered(update: &Update) -> bool {
    matches!(update, Update::Event(name, _) if name == "ChannelAccessChanged")
}

/// The channel an event names as one where something goes on, which only
/// somebody who sees it hears of.
pub(super) fn seen_in<'a>(name: &str, data: &'a Value) -> Option<&'a str> {
    let on = match name {
        "MessageCreated" => true,
        "VoiceParticipantChanged" => data["participants"]
            .as_array()
            .is_some_and(|seated| !seated.is_empty()),
        "VoiceActivityChanged" => !data["activity"].is_null(),
        _ => false,
    };
    data["channelId"].as_str().filter(|_| on)
}

// Only replay a permutation of the exact objects already authorized.
// Missing, duplicate or previously unseen IDs require a new visibility check.
fn permutation(layout: &Layout, name: &str, data: &Value) -> Option<Layout> {
    let mut next = layout.clone();
    match name {
        "SectionOrderChanged" => {
            let mut available = std::mem::take(&mut next.sections);
            for id in data["sectionIds"].as_array()? {
                let i = available
                    .iter()
                    .position(|s| s.id == id.as_str().unwrap_or_default())?;
                next.sections.push(available.swap_remove(i));
            }
            if !available.is_empty() {
                return None;
            }
        }
        "ChannelLayoutChanged" => {
            let mut available = std::mem::take(&mut next.rooms);
            for entry in data["channels"].as_array()? {
                let id = entry["id"].as_str()?;
                let i = available.iter().position(|r| r.id == id)?;
                let mut room = available.swap_remove(i);
                room.section_id = if entry["sectionId"].is_null() {
                    None
                } else {
                    let section = entry["sectionId"].as_str()?;
                    next.sections.iter().find(|s| s.id == section)?;
                    Some(section.into())
                };
                next.rooms.push(room);
            }
            if !available.is_empty() {
                return None;
            }
        }
        _ => return None,
    }
    Some(next)
}

/// What of `layout` is beyond doubt after a hub event that is no reordering.
/// The layouts name everything the viewer still sees; any other change may
/// have taken every room.
fn sure(layout: &Layout, name: &str, data: &Value) -> Layout {
    let mut left = layout.clone();
    match name {
        "ChannelLayoutChanged" => {
            let listed = data["channels"].as_array();
            left.rooms
                .retain(|r| listed.is_some_and(|l| l.iter().any(|c| c["id"] == *r.id)));
        }
        "SectionOrderChanged" => {
            let listed = data["sectionIds"].as_array();
            let sections = |id: &str| listed.is_some_and(|l| l.iter().any(|s| s == id));
            left.sections.retain(|s| sections(&s.id));
            left.rooms
                .retain(|r| r.section_id.as_deref().is_none_or(sections));
        }
        _ => {
            left.rooms.clear();
            left.sections.clear();
        }
    }
    left
}

impl Bootstrap {
    /// Has the open server among the others as it says it is itself.
    pub(super) fn list_open_server(&mut self) {
        let open = &self.server;
        match self.servers.iter_mut().find(|s| s.id == open.id) {
            Some(listed) => listed.clone_from(open),
            None => self.servers.push(open.clone()),
        }
    }
}

impl crate::ServerInfo {
    pub(super) fn queue_icon(&self, images: &crate::images::Sender) {
        if let Some(path) = &self.icon_url {
            crate::images::queue(images, path, true);
        }
    }
}

impl Chat<'_> {
    /// Takes a change of the rail, or returns what of it is still sure when
    /// only the server can say what the viewer sees now.
    pub(super) async fn navigation_event(&mut self, name: &str, data: Value) -> Option<Layout> {
        if data
            .get("serverId")
            .is_some_and(|id| id != &self.api.server)
        {
            return None;
        }
        if name == "ServerUpdated" {
            if let Ok(server) = serde_json::from_value::<crate::ServerInfo>(data)
                && let Some(listed) = self.servers.iter_mut().find(|s| s.id == server.id)
            {
                listed.clone_from(&server);
                server.queue_icon(&self.images);
                self.out.emit(Event::ServerUpdated(server)).await;
            }
            return None;
        }
        if self.shown.is_none()
            && let Some(next) = permutation(&self.layout, name, &data)
        {
            if *self.layout != next {
                self.layout = Arc::new(next);
                self.out
                    .emit(Event::ChannelLayout {
                        layout: self.layout.clone(),
                        context: None,
                    })
                    .await;
            }
            return None;
        }
        Some(sure(&self.layout, name, &data))
    }

    /// Takes the account's list of servers as it is now.
    pub(super) async fn list_servers(&mut self, servers: Vec<crate::ServerInfo>) {
        if self.servers == servers {
            return;
        }
        for gone in &self.servers {
            if !servers.iter().any(|s| s.id == gone.id) {
                crate::drafts::lose_server(&self.api.origin, &gone.id);
            }
        }
        for server in &servers {
            if !self.servers.contains(server) {
                server.queue_icon(&self.images);
            }
        }
        self.servers.clone_from(&servers);
        self.out.emit(Event::Servers(servers)).await;
    }
    /// Takes a server off that list. The open one stays.
    pub(super) async fn unlist_server(&mut self, id: &str) {
        let mut servers = self.servers.clone();
        servers.retain(|s| s.id != id || s.id == self.api.server);
        self.list_servers(servers).await;
    }
    /// Takes one change of that list. False when the open server is gone from
    /// it.
    pub(super) async fn server_listed(&mut self, data: &Value) -> bool {
        let (Some(id), Some(server)) = (data["serverId"].as_str(), data.get("server")) else {
            return true;
        };
        match serde_json::from_value::<Option<crate::ServerInfo>>(server.clone()) {
            Ok(Some(server)) if server.id == id && crate::http::valid_id(id) => {
                let mut servers = self.servers.clone();
                match servers.iter_mut().find(|s| s.id == server.id) {
                    Some(listed) => *listed = server,
                    None => servers.push(server),
                }
                self.list_servers(servers).await;
            }
            Ok(None) if id == self.api.server => return false,
            Ok(None) => self.unlist_server(id).await,
            _ => {}
        }
        true
    }

    /// Takes what is not in `sure` off the screen until the server says what
    /// the viewer sees now. The rooms, their transcripts on this device and
    /// their drafts are kept for its answer: only that removes anything.
    pub(super) async fn withhold(&mut self, sure: &Layout) {
        let before = self.shown.as_ref().unwrap_or(&self.layout);
        let mut left = (**before).clone();
        recheck::keep(&mut left, sure);
        if left == **before {
            return;
        }
        if !left.rooms.iter().any(|r| r.id == self.channel()) {
            self.authorized = false;
        }
        let left = Arc::new(left);
        self.shown = Some(left.clone());
        self.out.emit(Event::Withheld(left)).await;
    }

    /// Leaves the open room when the viewer can no longer read it: the
    /// subscription moves to no room, unsaved rows are dropped, and nothing
    /// is published until the app selects a room it still shows. True when
    /// the room was left.
    pub(super) fn leave_lost_room(
        &mut self,
        select: &tokio::sync::watch::Sender<String>,
    ) -> ResultWire<bool> {
        if self.channel().is_empty() || self.ids.iter().any(|id| id == self.channel()) {
            return Ok(false);
        }
        self.save_at = None;
        self.authorized = false;
        select.send(String::new()).map_err(|_| NETWORK)?;
        let scope = Scope {
            channel_id: String::new(),
            ..self.cache.scope().clone()
        };
        self.cache = load(None, scope, self.cache.playing().clone());
        Ok(true)
    }

    pub(super) async fn refresh_layout(&mut self, data: &mut Bootstrap) -> ResultWire<bool> {
        if data.user.id != self.cache.scope().user_id {
            return Err(ACCESS);
        }
        let ids: Vec<_> = data
            .channels
            .iter()
            .filter(|r| r.kind == "text")
            .map(|r| r.channel.id.clone())
            .collect();
        if self.ids.is_empty() != ids.is_empty() {
            // Gaining the first room or losing the last one changes what the
            // subscription holds: start again from this read.
            retain(self.dir.as_deref(), self.cache.scope(), &ids).map_err(|_| DISK_ERROR)?;
            return Ok(true);
        }
        if self.ids.iter().any(|id| !ids.contains(id)) {
            // A room the viewer can no longer read goes in place, so a call,
            // the open dialogs and every draft stay: its transcript leaves the
            // disk and memory, and the scene hides it. An open room that went
            // is left by `leave_lost_room`.
            retain(self.dir.as_deref(), self.cache.scope(), &ids).map_err(|_| DISK_ERROR)?;
            self.recent.retain(|c| ids.contains(&c.scope().channel_id));
            self.marks.retain(&ids);
        }
        for id in ids.iter().filter(|id| !self.ids.contains(id)) {
            self.catchup.add(catchup::Ask::Count(id.clone()));
            self.catchup.add(catchup::Ask::Threads(id.clone()));
            if let Some(at) = data.channel_reads.remove(id) {
                self.marks.learned(id, &at);
            }
        }
        self.ids = ids;
        self.layout = order::navigation(data);
        // How the open server looks goes with its channels, below.
        data.server.queue_icon(&self.images);
        if let Some(open) = self.servers.iter_mut().find(|s| s.id == data.server.id) {
            open.clone_from(&data.server);
        }
        data.list_open_server();
        self.list_servers(std::mem::take(&mut data.servers)).await;
        for path in data.members.iter().filter_map(|m| m.avatar_url.as_ref()) {
            if self.faces.insert(path.clone()) {
                crate::images::queue(&self.images, path, true);
            }
        }
        let context = NavigationContext {
            server: data.server.clone(),
            members: std::mem::take(&mut data.members),
            permissions: std::mem::take(&mut data.permissions),
            voice: std::mem::take(&mut data.voice),
        };
        self.out
            .emit(Event::ChannelLayout {
                layout: self.layout.clone(),
                context: Some(Box::new(context)),
            })
            .await;
        // The rail forgot the counts of what it could not show.
        if let Some(shown) = self.shown.take() {
            for id in self
                .ids
                .iter()
                .filter(|id| !shown.rooms.iter().any(|r| r.id == **id))
            {
                let count = self.marks.count(id);
                self.out.emit(Event::Unread(id.clone(), count)).await;
            }
        }
        // What another session read meanwhile, and where a channel that came
        // back was left.
        for (id, at) in std::mem::take(&mut data.channel_reads) {
            if let Some(n) = self.marks.told(&id, &at) {
                let open = id == self.channel();
                self.out.emit(Event::Unread(id, n)).await;
                if open {
                    self.publish().await;
                }
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_ops::admin::{Room, access::Section};
    use serde_json::json;

    #[test]
    fn a_change_leaves_sure_only_what_it_names() {
        let room = |(id, section): (&str, Option<&str>)| Room {
            section_id: section.map(Into::into),
            id: id.into(),
            name: id.into(),
            topic: String::new(),
            user_limit: 0,
            kind: "text".into(),
        };
        let layout = Layout {
            rooms: [("a", None), ("b", Some("s")), ("c", Some("t"))]
                .map(room)
                .into(),
            sections: ["s", "t"]
                .map(|id| Section {
                    id: id.into(),
                    name: id.into(),
                })
                .into(),
        };
        let left = |name: &str, data: Value| {
            let left = sure(&layout, name, &data);
            let rooms: String = left.rooms.iter().map(|r| r.id.as_str()).collect();
            let sections: String = left.sections.iter().map(|s| s.id.as_str()).collect();
            (rooms, sections)
        };
        let says = |rooms: &str, sections: &str| (rooms.to_owned(), sections.to_owned());
        // A new room is no loss, a missing one is.
        let channels = json!({"channels":[{"id":"c"},{"id":"new"},{"id":"a"}]});
        assert_eq!(left("ChannelLayoutChanged", channels), says("ac", "st"));
        let order = json!({"sectionIds":["t","new"]});
        assert_eq!(left("SectionOrderChanged", order), says("ac", "t"));
        for (name, data) in [
            ("ChannelAccessChanged", json!({"serverId":"srv"})),
            ("PermissionsChanged", json!({"permissions":["viewChannel"]})),
        ] {
            assert_eq!(left(name, data), says("", ""), "{name}");
        }
        assert_eq!(left("ChannelLayoutChanged", json!({})), says("", "st"));
    }
}
