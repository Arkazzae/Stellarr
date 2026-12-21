//! Bound unread history to the client window. Keep message IDs for replay
//! deduplication and timestamps for read receipts arriving out of order.
use super::{CAPACITY, Message};
use std::{collections::HashMap, sync::Arc};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Default)]
struct Channel {
    through: Option<OffsetDateTime>,
    pending: HashMap<String, OffsetDateTime>,
}
pub(super) struct Marks {
    opened: OffsetDateTime,
    rooms: HashMap<String, Channel>,
    me: String,
}
impl Marks {
    pub fn new(me: &str, marks: HashMap<String, String>) -> Self {
        let mut state = Self {
            opened: OffsetDateTime::now_utc(),
            rooms: HashMap::new(),
            me: me.into(),
        };
        for (room, at) in marks {
            state.read(&room, &at);
        }
        state
    }
    pub fn read(&mut self, room: &str, at: &str) -> Option<u32> {
        let at = OffsetDateTime::parse(at, &Rfc3339).ok()?;
        let channel = self.rooms.entry(room.into()).or_default();
        if channel.through.is_some_and(|t| t >= at) {
            return None;
        }
        channel.through = Some(at);
        channel.pending.retain(|_, t| *t > at);
        Some(channel.pending.len() as u32)
    }
    /// The first of the time-ordered rows created after the room's mark. A
    /// room never read counts from the start of this session, as the web does.
    pub fn first_after<'a>(&self, room: &str, rows: &'a [Arc<Message>]) -> Option<&'a str> {
        let since = self
            .rooms
            .get(room)
            .and_then(|c| c.through)
            .unwrap_or(self.opened);
        let read = |m: &Arc<Message>| {
            OffsetDateTime::parse(&m.created_at, &Rfc3339).is_ok_and(|at| at <= since)
        };
        rows.get(rows.partition_point(read)).map(|m| m.id.as_str())
    }
    pub fn loaded(&mut self, msg: &Message) -> Option<u32> {
        self.message(&msg.channel_id, &msg.id, &msg.author.id, &msg.created_at)
    }
    pub fn message(&mut self, room: &str, id: &str, author: &str, at: &str) -> Option<u32> {
        if author == self.me || author == "system" {
            return None;
        }
        let at = OffsetDateTime::parse(at, &Rfc3339).ok()?;
        let channel = self.rooms.entry(room.into()).or_default();
        if at <= channel.through.unwrap_or(self.opened) || channel.pending.contains_key(id) {
            return None;
        }
        if channel.pending.len() >= CAPACITY {
            let oldest = channel.pending.iter().min_by_key(|(_, time)| **time)?;
            if *oldest.1 >= at {
                return None;
            }
            let key = oldest.0.clone();
            channel.pending.remove(&key);
        }
        channel.pending.insert(id.into(), at);
        Some(channel.pending.len() as u32)
    }
    pub fn delete(&mut self, room: &str, id: &str) -> Option<u32> {
        let channel = self.rooms.get_mut(room)?;
        channel.pending.remove(id)?;
        Some(channel.pending.len() as u32)
    }
}

#[test]
fn markers_advance_and_history_fills_gaps_without_replay() {
    let start = "2026-03-01T10:00:00Z";
    let mid = "2026-03-01T10:00:00.5Z";
    let end = "2026-03-01T11:00:01+01:00";
    let mut m = Marks::new("me", HashMap::from([("c".into(), start.into())]));
    assert_eq!(m.message("c", "0", "them", start), None);
    assert_eq!(m.message("c", "1", "system", mid), None);
    assert_eq!(m.message("c", "2", "me", mid), None);
    assert_eq!(m.message("c", "3", "them", end), Some(1));
    let mut msg = Message {
        channel_id: "c".into(),
        id: "4".into(),
        created_at: mid.into(),
        ..Default::default()
    };
    msg.author.id = "them".into();
    assert_eq!(m.loaded(&msg), Some(2));
    assert_eq!(m.loaded(&msg), None);
    assert_eq!(m.read("c", mid), Some(1));
    assert_eq!(m.read("c", start), None);
    assert_eq!(m.loaded(&msg), None);
    assert_eq!(m.delete("c", "3"), Some(0));
}

#[test]
fn unread_line_starts_after_the_mark_in_any_offset() {
    let row = |id: &str, at: &str| {
        Arc::new(Message {
            channel_id: "c".into(),
            id: id.into(),
            created_at: at.into(),
            ..Default::default()
        })
    };
    let rows = [
        row("a", "2026-03-01T10:00:00Z"),
        row("b", "2026-03-01T10:00:00.5Z"),
        row("c", "2026-03-01T11:30:00+01:00"),
    ];
    let mut m = Marks::new(
        "me",
        HashMap::from([("c".into(), "2026-03-01T10:00:00Z".into())]),
    );
    assert_eq!(m.first_after("c", &rows), Some("b"));
    assert_eq!(m.first_after("c", &rows[..1]), None);
    // The first unread message was deleted: the next one starts the line.
    assert_eq!(
        m.first_after("c", &[rows[0].clone(), rows[2].clone()]),
        Some("c")
    );
    m.read("c", "2026-03-01T10:15:00Z");
    assert_eq!(m.first_after("c", &rows), Some("c"));
    m.read("c", "2026-03-01T10:30:00Z");
    assert_eq!(m.first_after("c", &rows), None);
    // Never read: only what arrives after this session started.
    assert_eq!(m.first_after("new", &rows), None);
}
