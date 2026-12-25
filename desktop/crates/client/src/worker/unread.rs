//! Bound unread history to the client window. Keep message IDs for replay
//! deduplication and timestamps for read receipts arriving out of order.
use super::{CAPACITY, Message, catchup::Row};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Default)]
struct Channel {
    through: Option<OffsetDateTime>,
    /// The mark a channel came with that was learned of while connected. The
    /// server sets one at the first look, which is later than the message
    /// that may have made the channel known.
    learned: Option<OffsetDateTime>,
    pending: HashMap<String, OffsetDateTime>,
    /// The journal position the count is complete to; none until the server
    /// has answered for the channel.
    cursor: Option<String>,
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
    /// The mark of a channel just learned of.
    pub fn learned(&mut self, room: &str, at: &str) {
        self.read(room, at);
        if let Some(channel) = self.rooms.get_mut(room) {
            channel.learned = channel.through;
        }
    }
    /// The mark a new look at the server gives. The one a channel came with
    /// says no more the second time.
    pub fn told(&mut self, room: &str, at: &str) -> Option<u32> {
        let mark = OffsetDateTime::parse(at, &Rfc3339).ok()?;
        if self
            .rooms
            .get(room)
            .is_some_and(|c| c.learned == Some(mark))
        {
            return None;
        }
        self.read(room, at)
    }
    /// Counts a message as it is sent. One that a channel's first mark covers
    /// was written before anybody here could read it, so the mark goes back
    /// to where it started.
    pub fn arrived(&mut self, room: &str, id: &str, author: &str, at: &str) -> Option<u32> {
        if self.counts(author)
            && let Ok(sent) = OffsetDateTime::parse(at, &Rfc3339)
            && let Some(channel) = self.rooms.get_mut(room)
            && channel.learned.is_some_and(|mark| sent <= mark)
            && channel.through == channel.learned
        {
            channel.through = Some(sent - time::Duration::NANOSECOND);
        }
        self.message(room, id, author, at)
    }
    /// Reads a channel through everything counted in it, and through `newest`
    /// where the reader has seen more: the web marks a channel at the moment
    /// it is left or marked, without waiting for the server's answer.
    pub fn clear(&mut self, room: &str, newest: Option<&str>) -> Option<u32> {
        let channel = self.rooms.entry(room.into()).or_default();
        channel.learned = None;
        let had = !channel.pending.is_empty();
        let seen = channel.pending.drain().map(|(_, at)| at).max();
        let newest = newest.and_then(|at| OffsetDateTime::parse(at, &Rfc3339).ok());
        channel.through = channel.through.max(seen).max(newest);
        had.then_some(0)
    }
    /// The moment a channel counts from.
    pub fn since(&self, room: &str) -> OffsetDateTime {
        self.rooms
            .get(room)
            .and_then(|c| c.through)
            .unwrap_or(self.opened)
    }
    pub fn cursor(&self, room: &str) -> Option<&str> {
        self.rooms.get(room)?.cursor.as_deref()
    }
    pub fn seek(&mut self, room: &str, cursor: &str) {
        self.rooms.entry(room.into()).or_default().cursor = Some(cursor.into());
    }
    /// Channels the viewer no longer reads keep nothing.
    pub fn retain(&mut self, ids: &[String]) {
        self.rooms.retain(|room, _| ids.contains(room));
    }
    pub fn count(&self, room: &str) -> u32 {
        self.rooms.get(room).map_or(0, |c| c.pending.len() as u32)
    }
    /// Counts from the channel's newest rows alone. Of what was counted
    /// before, only messages in `created` stay: they came while the page was
    /// on its way. One in `deleted` went meanwhile.
    pub fn settle(
        &mut self,
        room: &str,
        rows: &[Row],
        created: &HashSet<String>,
        deleted: &HashSet<String>,
    ) -> Option<u32> {
        let before = self.count(room);
        if let Some(channel) = self.rooms.get_mut(room) {
            channel.pending.retain(|id, _| created.contains(id));
        }
        for row in rows.iter().filter(|row| !deleted.contains(&row.id)) {
            self.message(room, &row.id, &row.author.id, &row.created_at);
        }
        let now = self.count(room);
        (now != before).then_some(now)
    }
    /// Replays what the journal lists, in order: a message as it is now, or
    /// none for one that was deleted.
    pub fn replay(
        &mut self,
        room: &str,
        changes: &[(String, Option<Row>)],
        deleted: &HashSet<String>,
    ) -> Option<u32> {
        let before = self.count(room);
        for (id, row) in changes {
            match row {
                Some(row) if !deleted.contains(id) => {
                    self.message(room, id, &row.author.id, &row.created_at);
                }
                _ => {
                    self.delete(room, id);
                }
            }
        }
        let now = self.count(room);
        (now != before).then_some(now)
    }
    /// The first of the time-ordered rows created after the room's mark. A
    /// room never read counts from the start of this session, as the web does.
    pub fn first_after<'a>(&self, room: &str, rows: &'a [Arc<Message>]) -> Option<&'a str> {
        let since = self.since(room);
        let read = |m: &Arc<Message>| {
            OffsetDateTime::parse(&m.created_at, &Rfc3339).is_ok_and(|at| at <= since)
        };
        rows.get(rows.partition_point(read)).map(|m| m.id.as_str())
    }
    fn counts(&self, author: &str) -> bool {
        author != self.me && author != "system"
    }
    pub fn loaded(&mut self, msg: &Message) -> Option<u32> {
        self.message(&msg.channel_id, &msg.id, &msg.author.id, &msg.created_at)
    }
    pub fn message(&mut self, room: &str, id: &str, author: &str, at: &str) -> Option<u32> {
        if !self.counts(author) {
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
fn what_made_a_channel_known_is_unread_there() {
    let at = |s: u32| format!("2026-03-01T10:00:{s:02}Z");
    let mut m = Marks::new("me", HashMap::new());
    // The message was sent, the channel looked at, and then heard of.
    m.learned("c", &at(10));
    assert_eq!(m.arrived("c", "1", "them", &at(9)), Some(1));
    assert_eq!(m.arrived("c", "1", "them", &at(9)), None);
    assert_eq!(m.arrived("c", "2", "them", &at(10)), Some(2));
    assert_eq!(m.arrived("c", "3", "them", &at(12)), Some(3));
    // The next look gives the same mark, and nothing was read.
    assert_eq!(m.told("c", &at(10)), None);
    assert_eq!(m.count("c"), 3);
    // Read elsewhere in the meantime.
    assert_eq!(m.told("c", &at(11)), Some(1));
    assert_eq!(m.arrived("c", "4", "them", &at(9)), None);

    // The same mark heard of as a reading is one.
    m.learned("d", &at(10));
    assert_eq!(m.arrived("d", "1", "them", &at(9)), Some(1));
    assert_eq!(m.read("d", &at(10)), Some(0));
    // Left, it is read through what was counted.
    m.learned("e", &at(10));
    assert_eq!(m.arrived("e", "1", "them", &at(9)), Some(1));
    assert_eq!(m.clear("e", None), Some(0));
    assert_eq!(m.told("e", &at(10)), Some(0));
    // The reader's own message moves nothing, and history counts from the mark.
    m.learned("f", &at(10));
    assert_eq!(m.arrived("f", "1", "me", &at(9)), None);
    assert_eq!(m.message("f", "2", "them", &at(9)), None);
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

#[test]
fn an_answer_counts_beside_what_came_while_it_was_on_its_way() {
    let at = |s: u32| format!("2026-03-01T10:00:{s:02}Z");
    let row = |id: &str, author: &str, s: u32| Row {
        id: id.into(),
        author: super::catchup::Author { id: author.into() },
        created_at: at(s),
    };
    let ids = |list: &[&str]| list.iter().map(|id| id.to_string()).collect::<HashSet<_>>();
    let mut m = Marks::new("me", HashMap::from([("c".into(), at(10))]));

    // The page was read after one message had gone and before another came.
    m.message("c", "gone", "them", &at(11));
    m.message("c", "new", "them", &at(20));
    let page = [
        row("read", "them", 10),
        row("own", "me", 12),
        row("a", "them", 13),
        row("cut", "them", 14),
    ];
    let count = m.settle("c", &page, &ids(&["new"]), &ids(&["cut"]));
    assert_eq!((count, m.count("c")), (None, 2));
    assert_eq!(m.delete("c", "gone"), None);

    // The journal lists an edit, a deletion, a message that is deleted again
    // by now, and one that is read already.
    let change = |row: Row| (row.id.clone(), Some(row));
    let changes = [
        change(row("a", "them", 13)),
        ("new".into(), None),
        change(row("b", "them", 21)),
        change(row("c", "them", 22)),
        change(row("cut", "them", 23)),
        change(row("late", "them", 9)),
    ];
    assert_eq!(m.replay("c", &changes, &ids(&["cut"])), Some(3));

    // Marked read here, a mark the server set earlier brings nothing back.
    assert_eq!(m.clear("c", None), Some(0));
    assert_eq!(m.read("c", &at(15)), None);
    assert_eq!(m.message("c", "b", "them", &at(21)), None);
    assert_eq!(m.message("c", "d", "them", &at(23)), Some(1));
}
