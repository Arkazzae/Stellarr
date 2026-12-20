//! A bounded transcript of one authorized server text channel.
//! Keep the journal cursor separate from the opaque history pagination token.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub channel_id: String,
    pub author: Author,
    pub content: String,
    pub created_at: String,
    pub edited_at: Option<String>,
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
        }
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
        if self.len() == self.capacity {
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
            && m.content.len() <= 300_000
    }

    /// Bootstrap, live and POST echoes never advance journal progress.
    pub fn upsert(&mut self, message: Message) -> bool {
        if !self.accepts(&message) || self.deleted.contains(&message.id) {
            return false;
        }
        if let Some(key) = self.keys.get(&message.id) {
            let slot = self.rows.get_mut(key).unwrap();
            if message.created_at != slot.created_at
                || message.edited_at.as_deref().map(time) <= slot.edited_at.as_deref().map(time)
            {
                return false;
            }
            self.content_bytes -= slot.content.len();
            self.content_bytes += message.content.len();
            *slot = Arc::new(message);
        } else {
            let key = (time(&message.created_at).to_owned(), message.id.clone());
            self.content_bytes += message.content.len();
            self.keys.insert(message.id.clone(), key.clone());
            self.rows.insert(key, Arc::new(message));
        }
        while self.len() > self.capacity || self.content_bytes > MAX_CONTENT_BYTES {
            let ((_, id), row) = self.rows.pop_first().unwrap();
            self.content_bytes -= row.content.len();
            self.keys.remove(&id);
            // The token would skip an evicted row on a later prepend.
            self.older = None;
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
        if let Some(row) = self.keys.remove(id).and_then(|key| self.rows.remove(&key)) {
            self.content_bytes -= row.content.len();
            true
        } else {
            false
        }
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
            *self = Self::new(self.scope.clone(), self.capacity);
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
                self.upsert(m);
            } else {
                self.delete(&change.message_id);
            }
        }
        self.cursor = Some(page.next_cursor);
        true
    }
}
