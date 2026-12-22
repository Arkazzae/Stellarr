//! The words of messages in whichever list they stand: the open channel's,
//! the open conversation's or the open thread's.
use super::*;

/// The lists of messages. A row of one is never looked up in another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum List {
    /// The open channel's transcript.
    Front,
    /// The open conversation's.
    Private,
    /// The open thread.
    Thread,
}

/// One list of messages as the words in it are found.
pub(crate) struct Words<'a> {
    pub rows: &'a [Row],
    pub timeline: &'a Timeline,
    pub view: Rect,
    /// Where the timeline starts in the window.
    pub top: i32,
    /// The left edge and the width of the words.
    pub left: i32,
    pub column: u32,
    pub style: Type,
    /// From a row's top to its words, and the size they are set in.
    pub lead: fn(&Row, Type) -> u32,
    pub size: fn(&Row, Type) -> Type,
}

impl Words<'_> {
    pub(crate) fn row_top(&self, i: usize) -> i32 {
        let lead = (self.lead)(&self.rows[i], self.style);
        self.top + self.timeline.row_y(i) as i32 + lead as i32
    }
    /// What a press at the point would open.
    fn hit(&self, at: (i32, i32)) -> Option<inline::Hit> {
        let above = |&i: &usize| at.1 < self.top + self.timeline.row_y(i + 1) as i32;
        let i = self.timeline.visible().find(above)?;
        let row = Some(&self.rows[i]).filter(|row| row.has_words())?;
        let style = (self.size)(row, self.style);
        row.text_hit(self.left, self.row_top(i), self.column, style, at)
    }
    /// The row whose words go by `key`.
    pub(crate) fn place(&self, key: &str) -> Option<usize> {
        (0..self.rows.len()).find(|&i| self.rows[i].goes_by(i, key))
    }
}

impl Row {
    /// What row `i` is found by again: its message's id, a private one's
    /// too, or its number.
    pub(crate) fn word_key(&self, i: usize) -> String {
        let private = self.private().map(|p| p.id().text().to_owned());
        private.unwrap_or_else(|| self.id(i))
    }
    fn goes_by(&self, i: usize, key: &str) -> bool {
        match (self.private(), &self.remote) {
            (Some(private), _) => private.id().text() == key,
            (None, Some(m)) => m.id == key,
            (None, None) => key.parse() == Ok(i),
        }
    }
}

impl ChatScene {
    pub(crate) fn pick_words(&self, list: List) -> Option<Words<'_>> {
        let front = match list {
            List::Front if self.social.open => return None,
            List::Front => self.channel_front(),
            List::Private => self.private_front()?,
            List::Thread => return self.pick_thread_words(),
        };
        let rows = front.messages;
        (!rows.is_empty()).then(|| Words {
            rows,
            timeline: front.timeline,
            view: front.view,
            top: front.row_y(0) - front.timeline.row_y(0) as i32,
            left: front.text(),
            column: front.column,
            style: front.style,
            lead: Row::body_top,
            size: Row::body_type,
        })
    }
    pub(crate) fn pick_pointer(&self, list: List) -> Option<(i32, i32)> {
        match list {
            List::Front => self.pointer,
            List::Private => {
                (self.pointer).filter(|&(x, y)| self.talk_reachable() && !self.under_writing(x, y))
            }
            List::Thread => self.pick_thread_pointer(),
        }
    }
    /// The pointer over a list's words: a hand on what a press opens.
    pub(crate) fn pick_cursor(&self, list: List) -> Cursor {
        let hit = self.pick_pointer(list).and_then(|at| {
            let words = self.pick_words(list)?;
            let on = words.view.contains(at.0, at.1) && !words.on_code_bar(at);
            on.then(|| words.hit(at))?
        });
        match hit {
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
}
