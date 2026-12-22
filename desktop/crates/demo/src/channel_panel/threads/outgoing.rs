//! Your answer on its way, in the open thread it goes to. The web's thread
//! is a part of the channel's messages, so what stands in one stands in the
//! other.
use super::*;
use stellarr_client::{Message as Wire, gifs::Provider, images::emoji::Catalog};

impl Row {
    /// A message as a thread's list takes it, without the line that says
    /// what it answers.
    pub(super) fn threaded(
        m: &Arc<Wire>,
        me: &str,
        provider: Option<&Provider>,
        emoji: &Catalog,
    ) -> Self {
        let line = Message {
            raw: Some(m),
            id: &m.id,
            name: &m.author.display_name,
            created_at: &m.created_at,
            content: &m.content,
            edited: m.edited_at.is_some(),
            own: m.author.id == me,
            author_id: &m.author.id,
            reply: None,
            likes: 0,
            liked: false,
        };
        Row::channel(line, provider, emoji)
    }
}

/// Marks message `n` if it starts a day.
fn start_day(rows: &mut [Row], n: usize) {
    let day = |row: &Row| row.time.get(..10).map(str::to_owned);
    let starts = n == 0 || day(&rows[n - 1]) != day(&rows[n]);
    if let Some(meta) = &mut rows[n].remote {
        meta.day_start = starts
    }
}

impl ChatScene {
    /// The place of message `id` in the open thread, while it is the open
    /// channel's.
    fn thread_place_of(&self, id: &str) -> Option<usize> {
        let t = self.panel.reader.as_ref()?;
        (t.target.0 == self.active).then(|| t.position(id))?
    }
    /// Puts your message at the end of the open thread, if it answers there.
    pub(crate) fn show_in_thread(&mut self, wire: &Arc<Wire>) {
        let Some(t) = &mut self.panel.reader else {
            return;
        };
        let answers = |q: &stellarr_client::Quote| q.id == t.target.1;
        // A thread still being read gets it with what comes.
        if t.rows.is_empty()
            || t.target.0 != self.active
            || !wire.reply_to.as_ref().is_some_and(answers)
        {
            return;
        }
        t.rows.push(Row::threaded(
            wire,
            &self.shell.me_id,
            self.gifs.active_provider(),
            &self.images.emoji,
        ));
        let last = t.rows.len() - 1;
        start_day(&mut t.rows, last);
        // Longer than it was, it opens at its end.
        self.reflow_thread();
        self.rehover_thread();
    }
    /// The row of the message `id` becomes the server's `copy` of it.
    pub(crate) fn settle_in_thread(&mut self, id: &str, copy: &Arc<Wire>) {
        let Some(n) = self.thread_place_of(id) else {
            return;
        };
        let Some(t) = &mut self.panel.reader else {
            return;
        };
        let row = &mut t.rows[n];
        row.become_copy(copy);
        if let Some(meta) = &mut row.remote {
            meta.raw = Some(copy.clone())
        }
        start_day(&mut t.rows, n);
        self.reflow_thread();
    }
    /// The send of the message `id` failed.
    pub(crate) fn take_from_thread(&mut self, id: &str) {
        let Some(n) = self.thread_place_of(id) else {
            return;
        };
        let Some(t) = &mut self.panel.reader else {
            return;
        };
        let was = &t.timeline;
        let place = (was.offset() < was.max_offset()).then(|| was.offset());
        t.rows.remove(n);
        if n < t.rows.len() {
            start_day(&mut t.rows, n)
        }
        t.down = None;
        t.selected = (t.selected.filter(|&m| m != n)).map(|m| m - usize::from(m > n));
        self.reflow_thread();
        if let (Some(y), Some(t)) = (place, &mut self.panel.reader) {
            t.timeline.scroll_to(y)
        }
        self.rehover_thread();
    }
}

#[cfg(test)]
mod tests;
