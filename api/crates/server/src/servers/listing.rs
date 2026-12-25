//! `ServerListChanged`: a server is new in somebody's list, looks different
//! there, or is gone from it.
//!
//! What goes on inside a server is told to the connections that follow it. A
//! person's list of servers is on every connection they have, whichever
//! server each has open, so this goes to the people themselves. It has the
//! server as they see it in the list, or none when they are not on it any
//! more. Somebody who was removed is told why instead, by
//! `ServerAccessRevoked`.

use rusqlite::Connection;
use serde::Serialize;

use crate::events::{Audience, Event, EventPublisher};
use crate::values::Id;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerListChanged<'a, S> {
    server_id: Id,
    server: Option<&'a S>,
}

/// Everybody on the server, for whom it stands in the list.
pub fn members(db: &Connection, server: Id) -> rusqlite::Result<Vec<Id>> {
    db.prepare("SELECT \"UserId\" FROM \"ServerMembers\" WHERE \"ServerId\" = ?1")?
        .query_map([server], |row| row.get(0))?
        .collect()
}

/// Tells `people` that the server stands in their list as `dto` has it. Call
/// it after the commit.
pub fn shown(events: &dyn EventPublisher, people: Vec<Id>, server: Id, dto: &impl Serialize) {
    tell(events, people, server, Some(dto));
}

/// Tells `people`, who were on the server, that there is none any more. Call
/// it after the commit.
pub fn gone(events: &dyn EventPublisher, people: Vec<Id>, server: Id) {
    tell(events, people, server, None::<&()>);
}

fn tell<S: Serialize>(
    events: &dyn EventPublisher,
    people: Vec<Id>,
    server: Id,
    dto: Option<&S>,
) {
    if people.is_empty() {
        return;
    }
    let payload = ServerListChanged {
        server_id: server,
        server: dto,
    };
    events.publish(Event::new(
        Audience::Users(people),
        "ServerListChanged",
        &payload,
    ));
}
