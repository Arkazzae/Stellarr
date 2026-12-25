//! Which application has a live connection, and for how long it has had none.
//!
//! The registry is a map behind a `std` mutex that is never held across an
//! await, so the hooks of the catalog, which are not async, can use it. Every
//! decision about one application (let in, supersede, refuse, release) is made
//! under that one lock.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::values::Id;

/// What a connection's task is asked to do from outside.
#[derive(Debug)]
pub(super) enum Command {
    /// Write this text frame.
    Frame(String),
    /// Close with this code and reason.
    Close(u16, &'static str),
    /// Read again what the worker is told of its installations (the revisions
    /// in use and where it may post) and send what changed.
    Look,
}

/// Whether an application has a worker, as the rest of the server asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// A connection is open.
    Online,
    /// The last connection closed less than the grace ago. Its commands stay
    /// listed, and an invocation answers 503 `bot_unavailable`.
    Grace,
    /// No connection, and none for longer than the grace (or ever, since the
    /// instance started).
    Offline,
}

struct Live {
    id: u64,
    accepted: Instant,
    commands: mpsc::UnboundedSender<Command>,
}

struct Slot {
    live: Option<Live>,
    closed_at: Option<Instant>,
    /// Counts what happened to the slot, so that a timer that was set before
    /// the next connection came can tell that it is stale.
    epoch: u64,
    /// Whether the servers were told (or need not be) that the application is
    /// gone. An application nobody has heard of since the instance started
    /// is gone for longer than the grace, so a slot starts this way.
    announced: bool,
}

impl Default for Slot {
    fn default() -> Slot {
        Slot {
            live: None,
            closed_at: None,
            epoch: 0,
            announced: true,
        }
    }
}

/// What happened to a connection that asked to be let in.
pub(super) enum Admission {
    Admitted {
        id: u64,
        commands: mpsc::UnboundedReceiver<Command>,
        /// The application had been offline for longer than the grace, so the
        /// servers that have it installed are told it is back.
        returned: bool,
    },
    /// It would supersede a connection accepted less than the guard before.
    TooSoon,
}

#[derive(Default)]
pub(super) struct Registry {
    slots: Mutex<HashMap<Id, Slot>>,
    next: AtomicU64,
}

impl Registry {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Id, Slot>> {
        self.slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Lets a connection in as the application's live one. A live connection
    /// of at least `guard` standing is told to close with 4001; a younger one
    /// stays, and the newcomer is refused.
    pub(super) fn admit(&self, app: Id, guard: Duration) -> Admission {
        let now = Instant::now();
        let mut slots = self.lock();
        let slot = slots.entry(app).or_default();
        if let Some(live) = &slot.live {
            if now.saturating_duration_since(live.accepted) < guard {
                return Admission::TooSoon;
            }
            let _ = live.commands.send(Command::Close(super::SUPERSEDED, "superseded"));
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (commands, receiver) = mpsc::unbounded_channel();
        let returned = slot.announced;
        slot.live = Some(Live {
            id,
            accepted: now,
            commands,
        });
        slot.closed_at = None;
        slot.announced = false;
        slot.epoch += 1;
        Admission::Admitted {
            id,
            commands: receiver,
            returned,
        }
    }

    /// Takes the connection out when it is the live one, stamps when it
    /// closed and answers the epoch a timer of the grace is to carry. A
    /// connection that was superseded is not the live one and answers `None`.
    pub(super) fn release(&self, app: Id, id: u64) -> Option<u64> {
        let mut slots = self.lock();
        let slot = slots.get_mut(&app)?;
        if slot.live.as_ref().map(|live| live.id) != Some(id) {
            return None;
        }
        slot.live = None;
        slot.closed_at = Some(Instant::now());
        slot.epoch += 1;
        Some(slot.epoch)
    }

    /// Called when the grace of a release is over: true when nothing has
    /// happened to the application since, and the servers are to be told.
    pub(super) fn expire(&self, app: Id, epoch: u64) -> bool {
        let mut slots = self.lock();
        let Some(slot) = slots.get_mut(&app) else {
            return false;
        };
        if slot.live.is_some() || slot.epoch != epoch || slot.announced {
            return false;
        }
        slot.announced = true;
        true
    }

    pub(super) fn presence(&self, app: Id, grace: Duration) -> Presence {
        let slots = self.lock();
        let Some(slot) = slots.get(&app) else {
            return Presence::Offline;
        };
        if slot.live.is_some() {
            return Presence::Online;
        }
        match slot.closed_at {
            Some(at) if !slot.announced && at.elapsed() < grace => Presence::Grace,
            _ => Presence::Offline,
        }
    }

    /// Hands `command` to the live connection; false when there is none.
    pub(super) fn tell(&self, app: Id, command: Command) -> bool {
        let slots = self.lock();
        slots
            .get(&app)
            .and_then(|slot| slot.live.as_ref())
            .is_some_and(|live| live.commands.send(command).is_ok())
    }

    /// Hands `command` to the live connection and answers its id (the one
    /// `admit` gave it); `None` when there is none.
    pub(super) fn tell_on(&self, app: Id, command: Command) -> Option<u64> {
        let slots = self.lock();
        let live = slots.get(&app)?.live.as_ref()?;
        live.commands.send(command).ok().map(|()| live.id)
    }

    /// The id of the live connection, if there is one.
    pub(super) fn live_id(&self, app: Id) -> Option<u64> {
        self.lock().get(&app)?.live.as_ref().map(|live| live.id)
    }

    /// Asks every live connection to read again what its worker is told.
    pub(super) fn look_all(&self) {
        for slot in self.lock().values() {
            if let Some(live) = &slot.live {
                let _ = live.commands.send(Command::Look);
            }
        }
    }

    /// Asks every live connection to close with `code`.
    pub(super) fn close_all(&self, code: u16, reason: &'static str) {
        for slot in self.lock().values() {
            if let Some(live) = &slot.live {
                let _ = live.commands.send(Command::Close(code, reason));
            }
        }
    }

    pub(super) fn live_count(&self) -> usize {
        self.lock()
            .values()
            .filter(|slot| slot.live.is_some())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUARD: Duration = Duration::from_secs(5);
    const GRACE: Duration = Duration::from_secs(30);

    fn admitted(registry: &Registry, app: Id, guard: Duration) -> (u64, mpsc::UnboundedReceiver<Command>, bool) {
        match registry.admit(app, guard) {
            Admission::Admitted { id, commands, returned } => (id, commands, returned),
            Admission::TooSoon => panic!("the connection was refused"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_newer_connection_supersedes_an_older_one_but_not_a_young_one() {
        let registry = Registry::default();
        let app = Id::random();

        let (first, mut first_commands, _) = admitted(&registry, app, GUARD);
        assert!(matches!(registry.admit(app, GUARD), Admission::TooSoon));
        assert!(first_commands.try_recv().is_err(), "a refused newcomer leaves the live one alone");

        tokio::time::advance(GUARD).await;
        let (second, _second_commands, returned) = admitted(&registry, app, GUARD);
        assert!(!returned, "there was no gap");
        assert!(matches!(first_commands.try_recv(), Ok(Command::Close(4001, _))));
        assert_eq!(registry.release(app, first), None, "a superseded connection leaves nothing to time");
        assert_eq!(registry.presence(app, GRACE), Presence::Online);
        assert!(registry.release(app, second).is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn an_application_is_in_its_grace_until_the_timer_says_otherwise() {
        let registry = Registry::default();
        let app = Id::random();
        assert_eq!(registry.presence(app, GRACE), Presence::Offline);

        let (first, _commands, returned) = admitted(&registry, app, GUARD);
        assert!(returned, "nobody has heard of it since the instance started");
        let epoch = registry.release(app, first).unwrap();
        assert_eq!(registry.presence(app, GRACE), Presence::Grace);

        // Back inside the grace: nothing to announce, and the old timer is stale.
        let (second, _commands, returned) = admitted(&registry, app, GUARD);
        assert!(!returned);
        assert!(!registry.expire(app, epoch));
        let epoch = registry.release(app, second).unwrap();

        tokio::time::advance(GRACE).await;
        assert_eq!(registry.presence(app, GRACE), Presence::Offline);
        assert!(registry.expire(app, epoch));
        assert!(!registry.expire(app, epoch), "the servers are told once");
        let (_third, _commands, returned) = admitted(&registry, app, GUARD);
        assert!(returned, "it is back after the grace");
    }
}
