//! Telling people that what they see on a server has changed.
//!
//! A change that may show somebody a channel or hide one from them (of roles,
//! of what a role grants, of overrides, of the section a channel is in, of who
//! owns the server) reads what everybody sees before it and again once it is
//! made, in the transaction of the change, and the people whose view differs
//! are sent `ChannelAccessChanged` after the commit. Their client then reads
//! its own channels again.
//!
//! ```ignore
//! let view = ViewChange::begin(tx, server)?;   // before anything is written
//! // ... the change ...
//! let told = view.finish(tx)?;                 // still in the transaction
//! // after the commit:
//! publish(state.events(), server, told);
//! ```
//!
//! On a server where nobody is denied view before or after, each reading is
//! one query and nobody is told anything.
//!
//! A channel or section that was made, renamed or removed is announced the
//! same way ([`announce`]), to everybody who sees it: the event names none of
//! them, so it gives nothing away, and the channels read again have it all.

use rusqlite::Connection;
use serde::Serialize;

use super::visibility::ServerVisibility;
use crate::events::{Audience, Event, EventPublisher};
use crate::values::Id;

/// What everybody saw before a change.
#[derive(Debug, Clone)]
pub struct ViewChange {
    before: ServerVisibility,
}

impl ViewChange {
    /// Reads what everybody sees now. Call it once the change may go on and
    /// before anything is written.
    pub fn begin(db: &Connection, server: Id) -> rusqlite::Result<ViewChange> {
        Ok(ViewChange {
            before: ServerVisibility::load(db, server)?,
        })
    }

    /// Reads it again and returns the people who see something else now.
    pub fn finish(&self, db: &Connection) -> rusqlite::Result<Vec<Id>> {
        Ok(self.finish_with_view(db)?.1)
    }

    /// The same, with what everybody sees now, for an event that follows and
    /// names what each member sees.
    pub fn finish_with_view(
        &self,
        db: &Connection,
    ) -> rusqlite::Result<(ServerVisibility, Vec<Id>)> {
        let after = ServerVisibility::load(db, self.before.server)?;
        let changed = ServerVisibility::changed(db, &self.before, &after)?;
        Ok((after, changed))
    }

    /// Who is told when the change made or removed a channel or section:
    /// everybody on the server where nobody is denied view, else the people
    /// who see something else now, a section among it that is listed because
    /// it became empty.
    pub fn finish_with_audience(&self, db: &Connection) -> rusqlite::Result<Audience> {
        let (after, users) = self.finish_with_view(db)?;
        let server = after.server;
        Ok(if self.before.is_open() && after.is_open() {
            Audience::Server(server)
        } else {
            Audience::Followers { server, users }
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChannelAccessChanged {
    server_id: Id,
}

/// The event that tells each of `users`, on the connections that follow the
/// server, that what they see has changed; none when there is nobody to tell.
pub fn event(server: Id, users: Vec<Id>) -> Option<Event> {
    let audience = Audience::Followers { server, users };
    (!nobody(&audience)).then(|| told(server, audience))
}

fn nobody(audience: &Audience) -> bool {
    matches!(audience, Audience::Followers { users, .. } if users.is_empty())
}

fn told(server: Id, audience: Audience) -> Event {
    let payload = ChannelAccessChanged { server_id: server };
    Event::new(audience, "ChannelAccessChanged", &payload)
}

/// Sends [`event`]. Call it after the commit.
pub fn publish(events: &dyn EventPublisher, server: Id, users: Vec<Id>) {
    if let Some(event) = event(server, users) {
        events.publish(event);
    }
}

/// Tells `audience`, who see the channel or section that was made, changed or
/// removed, to read their channels again. Call it after the commit.
pub fn announce(events: &dyn EventPublisher, server: Id, audience: Audience) {
    if !nobody(&audience) {
        events.publish(told(server, audience));
    }
}
