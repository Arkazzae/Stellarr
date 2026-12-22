//! A bounded transcript of one authorized server text channel.
//! Keep the journal cursor separate from the opaque history pagination token.

use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, PoisonError};

mod event;
pub use event::{Meeting, Person, Place, Signup};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Integration {
    Bot,
    Webhook,
}

/// What marks a message no member wrote: a webhook's post or a bot's reply.
/// A bot's reply names the member who gave the command and the command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    pub kind: Integration,
    /// Who invoked the command; none for a webhook or an account that is gone.
    pub invoker: Option<Author>,
    /// The command a bot replied to, without the slash.
    pub command: Option<String>,
}

// Older servers omit this field. Unknown markers cannot grant a card lookup.
fn marker<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Marker>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    let kind = match value.get("kind").and_then(|v| v.as_str()) {
        Some("bot") => Integration::Bot,
        Some("webhook") => Integration::Webhook,
        _ => return Ok(None),
    };
    let invoker = value
        .get("invoker")
        .and_then(|v| Author::deserialize(v).ok())
        .filter(|a| !a.id.is_empty());
    let command = value
        .get("command")
        .and_then(|v| v.as_str())
        .filter(|c| !c.is_empty())
        .map(str::to_owned);
    Ok(Some(Marker {
        kind,
        invoker,
        command,
    }))
}
fn write_marker<S: serde::Serializer>(marker: &Option<Marker>, s: S) -> Result<S::Ok, S::Error> {
    let m = marker.as_ref();
    serde_json::json!({
        "kind": m.map(|m| m.kind),
        "invoker": m.and_then(|m| m.invoker.as_ref()),
        "command": m.and_then(|m| m.command.as_ref()),
    })
    .serialize(s)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(
        default,
        deserialize_with = "marker",
        skip_serializing_if = "Option::is_none",
        serialize_with = "write_marker"
    )]
    pub integration: Option<Marker>,
    pub id: String,
    pub channel_id: String,
    pub author: Author,
    pub content: String,
    pub created_at: String,
    pub edited_at: Option<String>,
    #[serde(default)]
    pub reply_to: Option<Quote>,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub embeds: Vec<Embed>,
    pub poll: Option<Poll>,
    /// The server event the message announces.
    #[serde(
        default,
        deserialize_with = "event::lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub event: Option<Box<Meeting>>,
    pub pinned_at: Option<String>,
    /// The server says that the message calls on everybody, or on whoever is
    /// online. The word alone calls nobody.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mentions_everyone: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mentions_here: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub content_type: String,
    #[serde(default)]
    pub is_voice_message: bool,
    pub preview_url: Option<String>,
    // What the uploader measured. History stored before these were kept
    // has none of them.
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    /// A blurred stand-in for a picture until its file is in, in base64.
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub duration_seconds: Option<Seconds>,
    /// A frame the uploader took from a video, as `/assets/{id}/poster`.
    #[serde(default)]
    pub poster_url: Option<String>,
}

/// A length in seconds as the server writes it, whole or fractional.
/// Compared bit for bit, so a message stays comparable as a whole.
#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Seconds(pub f64);
impl PartialEq for Seconds {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}
impl Eq for Seconds {}

impl Attachment {
    /// The measured length, when it is a usable one.
    pub fn duration(&self) -> Option<f64> {
        self.duration_seconds
            .map(|s| s.0)
            .filter(|s| s.is_finite() && *s > 0.)
    }
    /// Width over height, as the web's `videoAspectRatio`.
    pub fn ratio(&self) -> Option<f64> {
        let (w, h) = (self.width?, self.height?);
        let ratio = w as f64 / h as f64;
        (w > 0 && h > 0 && ratio.is_finite()).then_some(ratio)
    }
    /// The video's poster on this server, only at the path the server
    /// builds from the file's own ID.
    pub fn poster(&self) -> Option<String> {
        let path = format!("/assets/{}/poster", self.id);
        (self.content_type.starts_with("video/") && self.poster_url.as_deref() == Some(&path))
            .then_some(path)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Embed {
    // Older local history only stored domain, title and URL.
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub provider: String,
    pub provider_id: Option<String>,
    pub start_seconds: Option<i64>,
    pub domain: String,
    pub title: Option<String>,
    pub url: String,
    pub description: Option<String>,
    pub thumbnail_url: Option<String>,
    pub animation_url: Option<String>,
}

impl Embed {
    fn weight(&self) -> usize {
        self.id.len()
            + self.kind.len()
            + self.provider.len()
            + self.url.len()
            + self.domain.len()
            + [
                &self.provider_id,
                &self.title,
                &self.description,
                &self.thumbnail_url,
                &self.animation_url,
            ]
            .into_iter()
            .flatten()
            .map(String::len)
            .sum::<usize>()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Poll {
    pub question: String,
    pub multiple: bool,
    pub voters: u32,
    pub answers: Vec<Answer>,
    pub ends_at: String,
    pub ended_at: Option<String>,
    pub mine: Option<Vec<u32>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub id: u32,
    pub text: String,
    pub emoji: Option<String>,
    pub votes: u32,
}

impl Message {
    fn weight(&self) -> usize {
        self.content.len()
            + self
                .attachments
                .iter()
                .map(|a| {
                    a.name.len()
                        + a.id.len()
                        + a.content_type.len()
                        + a.preview_url.as_ref().map_or(0, String::len)
                        + a.poster_url.as_ref().map_or(0, String::len)
                        + a.placeholder.as_ref().map_or(0, String::len)
                })
                .sum::<usize>()
            + self.embeds.iter().map(Embed::weight).sum::<usize>()
            + self.poll.as_ref().map_or(0, |p| {
                p.question.len()
                    + p.answers
                        .iter()
                        .map(|a| a.text.len() + a.emoji.as_ref().map_or(0, String::len))
                        .sum::<usize>()
            })
            + self.event.as_ref().map_or(0, |e| e.weight())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub id: String,
    pub author_name: String,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub count: u32,
    pub mine: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPage {
    pub messages: Vec<Message>,
    pub next_cursor: Option<String>,
    pub sync_cursor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPage {
    pub changes: Vec<Change>,
    pub next_cursor: String,
    pub has_more: bool,
    pub reset_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub cursor: String,
    pub kind: String,
    pub message_id: String,
    pub message: Option<Message>,
}

#[derive(Debug, Clone, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    pub origin: String,
    pub user_id: String,
    pub server_id: String,
    pub channel_id: String,
}

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

mod disk;
#[cfg(test)]
mod tests;

// Server timestamps are UTC with trailing fractional zeroes elided. Strip
// the Z so a whole second sorts *before* a fraction of that second.
fn time(value: &str) -> &str {
    value.trim_end_matches('Z')
}

fn sequence(value: &str) -> Option<i64> {
    value
        .parse()
        .ok()
        .filter(|n: &i64| *n >= 0 && n.to_string() == value)
}

const MAX_CONTENT_BYTES: usize = 32 << 20;

type Key = (String, String);

/// The messages whose video plays in its card. The web keeps every row it has
/// loaded; here the oldest go, but never from under what somebody listens to.
/// Shared by the transcripts and by whoever draws them.
#[derive(Debug, Clone, Default)]
pub struct Playing(Arc<Mutex<Vec<String>>>);
impl Playing {
    pub fn set(&self, ids: Vec<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = ids;
    }
    fn has(&self, id: &str) -> bool {
        let ids = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        ids.iter().any(|playing| playing == id)
    }
}

#[derive(Debug)]
pub struct Cache {
    scope: Scope,
    capacity: usize,
    content_bytes: usize,
    rows: BTreeMap<Key, Arc<Message>>,
    keys: HashMap<String, Key>,
    deleted: HashSet<String>,
    deletion_order: VecDeque<String>,
    older: Option<String>,
    cursor: Option<String>,
    playing: Playing,
}

impl Cache {
    pub fn new(scope: Scope, capacity: usize) -> Self {
        Self {
            scope,
            capacity: capacity.clamp(1, 10_000),
            content_bytes: 0,
            rows: BTreeMap::new(),
            keys: HashMap::new(),
            deleted: HashSet::new(),
            deletion_order: VecDeque::new(),
            older: None,
            cursor: None,
            playing: Playing::default(),
        }
    }
    /// Keeps the rows from a playing message on, past the capacity.
    pub fn sparing(self, playing: Playing) -> Self {
        Self { playing, ..self }
    }
    pub fn playing(&self) -> &Playing {
        &self.playing
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub fn sync_cursor(&self) -> Option<&str> {
        self.cursor.as_deref()
    }
    pub fn older_cursor(&self) -> Option<&str> {
        if self.len() >= self.capacity {
            None
        } else {
            self.older.as_deref()
        }
    }
    pub fn snapshot(&self) -> Vec<Arc<Message>> {
        self.rows.values().cloned().collect()
    }
    pub fn get(&self, id: &str) -> Option<&Message> {
        self.rows.get(self.keys.get(id)?).map(Arc::as_ref)
    }

    fn accepts(&self, m: &Message) -> bool {
        m.channel_id == self.scope.channel_id
            && !m.id.is_empty()
            && m.id.len() <= 128
            && !m.created_at.is_empty()
            && m.created_at.len() <= 64
            && m.edited_at.as_ref().is_none_or(|t| t.len() <= 64)
            && !m.author.id.is_empty()
            && m.author.id.len() <= 128
            && m.author.display_name.len() <= 1024
            && m.integration.as_ref().is_none_or(|i| {
                i.invoker
                    .as_ref()
                    .is_none_or(|a| a.id.len() <= 128 && a.display_name.len() <= 1024)
                    && i.command.as_ref().is_none_or(|c| c.len() <= 64)
            })
            && m.reply_to.as_ref().is_none_or(|q| {
                q.id.len() <= 128 && q.author_name.len() <= 1024 && q.preview.len() <= 1024
            })
            && m.reactions.len() <= 256
            && m.reactions.iter().all(|r| r.emoji.len() <= 256)
            && m.content.len() <= 300_000
            && m.weight() <= 512_000
            && m.attachments.len() <= 64
            && m.embeds.len() <= 64
            && m.pinned_at.as_ref().is_none_or(|v| v.len() <= 64)
            && m.poll.as_ref().is_none_or(|p| {
                p.answers.len() <= 64
                    && p.ends_at.len() <= 64
                    && p.ended_at.as_ref().is_none_or(|v| v.len() <= 64)
                    && p.mine.as_ref().is_none_or(|v| v.len() <= 64)
            })
    }

    /// Bootstrap, live and POST echoes never advance journal progress.
    pub fn upsert(&mut self, mut message: Message) -> bool {
        if !self.accepts(&message) || self.deleted.contains(&message.id) {
            return false;
        }
        if message
            .reply_to
            .as_ref()
            .is_some_and(|q| self.deleted.contains(&q.id))
        {
            message.reply_to = None
        }
        if let Some(key) = self.keys.get(&message.id) {
            let slot = self.rows.get_mut(key).unwrap();
            if message.created_at != slot.created_at
                || message.edited_at.as_deref().map(time) <= slot.edited_at.as_deref().map(time)
            {
                return false;
            }
            self.content_bytes -= slot.weight();
            self.content_bytes += message.weight();
            *slot = Arc::new(message);
        } else {
            let key = (time(&message.created_at).to_owned(), message.id.clone());
            self.content_bytes += message.weight();
            self.keys.insert(message.id.clone(), key.clone());
            self.rows.insert(key, Arc::new(message));
        }
        self.trim();
        true
    }

    fn trim(&mut self) {
        while self.len() > self.capacity || self.content_bytes > MAX_CONTENT_BYTES {
            let room = self.len() <= 10 * self.capacity && self.content_bytes <= MAX_CONTENT_BYTES;
            if room
                && self
                    .rows
                    .keys()
                    .next()
                    .is_some_and(|(_, id)| self.playing.has(id))
            {
                break;
            }
            let ((_, id), row) = self.rows.pop_first().unwrap();
            self.content_bytes -= row.weight();
            self.keys.remove(&id);
            // The token would skip an evicted row on a later prepend.
            self.older = None;
        }
    }

    // Pins, poll totals, events and link previews can change independently of editedAt.
    pub fn metadata(&mut self, mut m: Message) -> bool {
        if !self.accepts(&m) {
            return false;
        }
        let Some(slot) = self.keys.get(&m.id).and_then(|k| self.rows.get_mut(k)) else {
            return false;
        };
        if slot.edited_at != m.edited_at || slot.created_at != m.created_at {
            return false;
        }
        if let Some(poll) = &mut m.poll
            && poll.mine.is_none()
        {
            poll.mine = slot.poll.as_ref().and_then(|p| p.mine.clone());
        }
        let event = event::merged(slot.event.as_deref(), m.event.as_deref());
        if slot.poll == m.poll
            && event.is_none()
            && slot.pinned_at == m.pinned_at
            && slot.embeds == m.embeds
        {
            return false;
        }
        self.content_bytes -= slot.weight();
        let row = Arc::make_mut(slot);
        row.poll = m.poll;
        if event.is_some() {
            row.event = event;
        }
        row.embeds = m.embeds;
        row.pinned_at = m.pinned_at;
        self.content_bytes += row.weight();
        self.trim();
        true
    }

    /// A journal replay catches text edits but omits reaction changes. Rehydrate
    /// viewer-specific fields without moving either cursor or dropping older pages.
    pub fn merge_view(&mut self, page: HistoryPage) -> bool {
        let mut changed = false;
        for m in page.messages {
            if !self.accepts(&m) {
                continue;
            }
            if let Some(slot) = self.keys.get(&m.id).and_then(|k| self.rows.get_mut(k))
                && (slot.reactions != m.reactions || slot.reply_to != m.reply_to)
            {
                let row = Arc::make_mut(slot);
                row.reactions = m.reactions;
                row.reply_to = m.reply_to;
                changed = true;
            }
            if let Some(existing) = self.get(&m.id)
                && (existing.poll != m.poll
                    || existing.event != m.event
                    || existing.embeds != m.embeds
                    || existing.pinned_at != m.pinned_at)
            {
                let mut next = existing.clone();
                next.poll = m.poll;
                next.event = m.event;
                if existing.edited_at == m.edited_at && existing.content == m.content {
                    next.embeds = m.embeds;
                }
                next.pinned_at = m.pinned_at;
                changed |= self.metadata(next);
            }
        }
        changed
    }

    /// Live reaction counts have their own clock, independent of editedAt.
    pub fn react(&mut self, id: &str, emoji: &str, count: u32, mine: Option<bool>) -> bool {
        let Some(slot) = self.keys.get(id).and_then(|k| self.rows.get_mut(k)) else {
            return false;
        };
        if emoji.is_empty() || emoji.len() > 256 {
            return false;
        }
        let at = slot.reactions.iter().position(|r| r.emoji == emoji);
        if let Some(i) = at {
            let old = &slot.reactions[i];
            if count != 0 && old.count == count && mine.is_none_or(|m| m == old.mine) {
                return false;
            }
            let list = &mut Arc::make_mut(slot).reactions;
            if count == 0 {
                list.remove(i);
            } else {
                list[i].count = count;
                if let Some(own) = mine {
                    list[i].mine = own
                }
            }
        } else if count > 0 && slot.reactions.len() < 256 {
            Arc::make_mut(slot).reactions.push(Reaction {
                emoji: emoji.into(),
                count,
                mine: mine.unwrap_or(false),
            });
        } else {
            return false;
        }
        true
    }

    /// Keep a bounded record even for deletes received before their creates.
    pub fn delete(&mut self, id: &str) -> bool {
        if id.is_empty() || id.len() > 128 || !self.deleted.insert(id.to_owned()) {
            return false;
        }
        self.deletion_order.push_back(id.to_owned());
        if self.deletion_order.len() > self.capacity.max(500) {
            self.deleted
                .remove(&self.deletion_order.pop_front().unwrap());
        }
        let mut changed = false;
        if let Some(row) = self.keys.remove(id).and_then(|key| self.rows.remove(&key)) {
            self.content_bytes -= row.weight();
            changed = true;
        }
        // The deleted original may be outside the cached history window.
        for reply in self
            .rows
            .values_mut()
            .filter(|m| m.reply_to.as_ref().is_some_and(|q| q.id == id))
        {
            Arc::make_mut(reply).reply_to = None;
            changed = true;
        }
        changed
    }

    fn valid_history(&self, page: &HistoryPage) -> bool {
        sequence(&page.sync_cursor).is_some()
            && page
                .next_cursor
                .as_ref()
                .is_none_or(|s| !s.is_empty() && s.len() <= 4096)
            && page.messages.iter().all(|m| self.accepts(m))
    }

    /// Install a fresh authoritative history snapshot, including after reset.
    pub fn replace(&mut self, page: HistoryPage) -> bool {
        if !self.valid_history(&page) {
            return false;
        }
        self.content_bytes = 0;
        self.rows.clear();
        self.keys.clear();
        self.cursor = Some(page.sync_cursor);
        self.older = page.next_cursor;
        for m in page.messages {
            self.upsert(m);
        }
        true
    }

    /// Loading older rows must never advance the live journal position.
    pub fn prepend(&mut self, after: &str, page: HistoryPage) -> bool {
        if self.older_cursor() != Some(after)
            || page.next_cursor.as_deref() == Some(after)
            || !self.valid_history(&page)
        {
            return false;
        }
        self.older = page.next_cursor;
        for m in page.messages {
            self.upsert(m);
        }
        true
    }

    /// Validate the complete page before mutation. Sequence numbers are
    /// global across channels, so gaps within one channel are legitimate.
    pub fn sync(&mut self, after: &str, page: SyncPage) -> bool {
        if self.sync_cursor() != Some(after) {
            return false;
        }
        if page.reset_required {
            *self = Self::new(self.scope.clone(), self.capacity).sparing(self.playing.clone());
            return false;
        }
        let mut last = sequence(after).unwrap();
        for change in &page.changes {
            let Some(n) = sequence(&change.cursor) else {
                return false;
            };
            if n <= last || change.message_id.is_empty() || change.message_id.len() > 128 {
                return false;
            }
            match (change.kind.as_str(), &change.message) {
                ("upsert", Some(m)) if m.id == change.message_id && self.accepts(m) => (),
                ("delete", None) => (),
                _ => return false,
            }
            last = n;
        }
        if (page.has_more && page.changes.is_empty()) || sequence(&page.next_cursor) != Some(last) {
            return false;
        }
        for change in page.changes {
            if let Some(m) = change.message {
                if self
                    .get(&m.id)
                    .is_some_and(|old| old.edited_at == m.edited_at)
                {
                    self.metadata(m);
                } else {
                    self.upsert(m);
                }
            } else {
                self.delete(&change.message_id);
            }
        }
        self.cursor = Some(page.next_cursor);
        true
    }
}
