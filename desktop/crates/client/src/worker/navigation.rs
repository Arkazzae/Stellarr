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

impl crate::ServerInfo {
    pub(super) fn queue_icon(&self, images: &crate::images::Sender) {
        if let Some(path) = &self.icon_url {
            crate::images::queue(images, path, true);
        }
    }
}

impl Chat<'_> {
    pub(super) async fn navigation_event(
        &mut self,
        name: &str,
        data: Value,
    ) -> ResultWire<Option<Bootstrap>> {
        if data
            .get("serverId")
            .is_some_and(|id| id != &self.api.server)
        {
            return Ok(None);
        }
        if name == "ServerUpdated" {
            if let Ok(server) = serde_json::from_value::<crate::ServerInfo>(data)
                && self.servers.contains(&server.id)
            {
                server.queue_icon(&self.images);
                self.out.emit(Event::ServerUpdated(server)).await;
            }
            return Ok(None);
        }
        if let Some(next) = permutation(&self.layout, name, &data) {
            if *self.layout != next {
                self.layout = Arc::new(next);
                self.out
                    .emit(Event::ChannelLayout {
                        layout: self.layout.clone(),
                        context: None,
                    })
                    .await;
            }
            return Ok(None);
        }
        self.resync_navigation().await
    }

    pub(super) async fn resync_navigation(&mut self) -> ResultWire<Option<Bootstrap>> {
        let mut api = (*self.api).clone();
        // Fail closed on an unverifiable visibility change, including a lost
        // connection. The session exit path also clears persisted history.
        let mut data = api
            .bootstrap()
            .await
            .map_err(|e| if e == SESSION { SESSION } else { ACCESS })?;
        if self.refresh_layout(&mut data).await? {
            Ok(Some(data))
        } else {
            Ok(None)
        }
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
        if self.ids.is_empty() != ids.is_empty() || self.ids.iter().any(|id| !ids.contains(id)) {
            // Recreate the subscription and all caches after losing a room.
            // Retain only transcripts we can still read before republishing.
            retain(self.dir.as_deref(), self.cache.scope(), &ids).map_err(|_| DISK_ERROR)?;
            return Ok(true);
        }
        self.ids = ids;
        self.layout = order::navigation(data);
        data.server.queue_icon(&self.images);
        let context = NavigationContext {
            server: data.server.clone(),
            permissions: std::mem::take(&mut data.permissions),
            voice: std::mem::take(&mut data.voice),
        };
        self.out
            .emit(Event::ChannelLayout {
                layout: self.layout.clone(),
                context: Some(Box::new(context)),
            })
            .await;
        Ok(false)
    }
}
