//! What runs on the open server's voice channels, for people outside those
//! calls too: the rail marks each channel with it.
use super::*;
use stellarr_client::chat_ops::activities::{Live, Running};

impl ChatScene {
    /// What runs on every voice channel, read anew.
    pub fn activities_running(&mut self, running: Running) {
        for live in running.values() {
            self.activity.remember_icon(&live.install, &live.icon);
        }
        self.activity.running = running;
        self.refresh();
    }
    /// An activity on one channel started, changed or ended.
    pub fn activity_running(&mut self, channel: String, live: Option<Live>) {
        if let Some(live) = live {
            self.activity.remember_icon(&live.install, &live.icon);
            self.activity.running.insert(channel, live);
        } else {
            self.activity.running.remove(&channel);
        }
        self.refresh();
    }
    pub(crate) fn channel_activity(&self, channel: &str) -> Option<&Live> {
        self.activity.running.get(channel)
    }
}
