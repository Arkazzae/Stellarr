//! The availability this account chose. The API keeps it only while it runs,
//! so every new connection says it again, a server switch included, as the
//! web does.
use tokio::sync::watch;

pub(super) struct Own {
    /// What the socket tells the server now and after every reconnect.
    chosen: watch::Sender<Option<String>>,
    /// The server has not confirmed it yet: until then it may still speak of
    /// the one before.
    waiting: bool,
}
impl Default for Own {
    fn default() -> Self {
        Self {
            chosen: watch::Sender::new(None),
            waiting: false,
        }
    }
}
impl Own {
    /// What a new socket is to say, on this server or on the next one.
    pub(super) fn connect(&mut self) -> watch::Receiver<Option<String>> {
        self.disconnected();
        self.chosen.subscribe()
    }
    pub(super) fn choose(&mut self, value: &str) {
        if !matches!(value, "online" | "idle" | "dnd" | "offline") {
            return;
        }
        // The server answers only a change.
        self.waiting |= self.chosen.send_if_modified(|v| {
            let changed = v.as_deref() != Some(value);
            *v = Some(value.into());
            changed
        });
    }
    pub(super) fn disconnected(&mut self) {
        self.waiting = self.chosen.borrow().is_some();
    }
    /// The server's word on this account's availability, this choice or one
    /// made on another device. False while it is still an earlier one.
    pub(super) fn heard(&mut self, value: &str) -> bool {
        if self.waiting && self.chosen.borrow().as_deref() != Some(value) {
            return false;
        }
        self.waiting = false;
        self.chosen.send_if_modified(|v| {
            *v = Some(value.into());
            false
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_holds_until_the_server_confirms_it_and_outlives_the_connection() {
        let mut own = Own::default();
        let mut rx = own.connect();
        assert!(own.heard("online"), "the server's greeting");
        assert!(!rx.has_changed().unwrap(), "nothing to tell it back");
        own.choose("dnd");
        assert_eq!(rx.borrow_and_update().as_deref(), Some("dnd"));
        assert!(!own.heard("online"), "said before the choice came in");
        assert!(own.heard("dnd"));
        assert!(own.heard("idle"), "chosen on another device");
        own.choose("idle");
        assert!(!rx.has_changed().unwrap(), "the same one again");
        assert!(own.heard("online"), "and nothing is waited for");
        own.choose("offline");
        own.choose("busy");
        // A restarted server greets with its default, then takes the choice.
        own.disconnected();
        assert!(!own.heard("online"));
        assert_eq!(rx.borrow().as_deref(), Some("offline"));
        assert!(own.heard("offline"));
        // So does one that restarted before a server switch.
        let rx = own.connect();
        assert!(!own.heard("online"));
        assert_eq!(rx.borrow().as_deref(), Some("offline"));
    }
}
