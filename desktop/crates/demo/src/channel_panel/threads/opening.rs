//! Opening a thread as the web's `useThreadPanel.ts` does: from its message
//! at once, with what the room has loaded, from the rail once it is read.
//! Until then the room stays as it is and the row in the rail stands back.
use super::*;
use crate::composer::chips::Place;

/// Lookup tokens for a thread still to be read, apart from the panel's own.
const OPEN_TOKEN: u64 = 1 << 61;

/// A thread to show once the server has answered with it.
pub(in crate::channel_panel) struct Opening {
    target: Target,
    expanded: bool,
    token: u64,
    /// Its channel is still being opened, so the read is yet to go out.
    waits: bool,
}

impl ChannelPanel {
    /// Going somewhere else drops the thread still to be read.
    pub(crate) fn stop_opening(&mut self) {
        self.opening = None
    }
}
impl ChatScene {
    pub(crate) fn choose_thread(&mut self, i: usize, n: usize) {
        if let Some(root) = self.thread_root(i, n).map(str::to_owned) {
            self.open_thread(i, root, true)
        }
    }
    /// Opens the thread under message `id` of channel `i`: spread over the
    /// room from the rail, beside it from the message itself.
    pub(crate) fn open_thread(&mut self, i: usize, id: String, expanded: bool) {
        if self.live.is_none() || self.no_text() {
            return;
        }
        self.leave_call_view();
        if self.panel.open && !self.panel.reading() {
            self.close_channel_panel()
        }
        let switching = i != self.active;
        if switching {
            self.go_to_channel(i);
        }
        self.shell.drawer = false;
        self.shell.search = false;
        self.shell.found = None;
        let loaded = (!expanded && !switching).then(|| self.loaded_thread(&id));
        if let Some(rows) = loaded.flatten() {
            self.show_thread((i, id.clone()), expanded);
            // The room may hold only the newest of its answers.
            self.action = Some(self.panel.request(i, Some(Op::Thread(id.clone()))));
            return self.thread_result(ResultView::Thread(id, rows));
        }
        self.threads.asked += 1;
        let token = OPEN_TOKEN | self.threads.asked;
        // Keep the Select action intact until the worker confirms the new subscription.
        if !switching {
            self.action = Some(Action::Lookup(i, token, Some(Op::Thread(id.clone()))))
        }
        self.panel.opening = Some(Opening {
            target: (i, id),
            expanded,
            token,
            waits: switching,
        });
        self.relayout();
    }
    /// The thread under `id` as far as the open channel has it loaded, or
    /// nothing without the message it hangs on.
    fn loaded_thread(&self, id: &str) -> Option<Vec<Wire>> {
        let rows: Vec<Wire> = self
            .room()
            .messages
            .iter()
            .filter_map(Row::wire)
            .filter(|m| m.id == id || m.reply_to.as_ref().is_some_and(|q| q.id == id))
            .map(|m| Wire::clone(m))
            .collect();
        rows.iter().any(|m| m.id == id).then_some(rows)
    }
    fn show_thread(&mut self, target: Target, expanded: bool) {
        let from = self.focus.focused;
        if self.panel.reading() {
            self.close_channel_panel()
        }
        // The pointer has not moved.
        self.focus = Focus {
            hovered: self.focus.hovered,
            ..Focus::default()
        };
        self.preedit.clear();
        self.panel.clear();
        self.panel.open = true;
        self.panel.channel = target.0;
        self.panel.reader = Some(Reader {
            down: None,
            selected: None,
            hover: None,
            edit_keys: false,
            target,
            expanded,
            from_rail: expanded,
            format: false,
            confirming: false,
            rows: vec![],
            timeline: Timeline::new(&[], 0),
            bar: 0,
            grab: None,
            missed: false,
            dirty: false,
            error: None,
        });
        self.relayout();
        self.focus_opened_thread(from);
    }
    /// The web's `useThreadFocus`: however a thread was opened, the keyboard
    /// goes to its row in the rail and never to its field. Without a row on
    /// screen it stays on the message's button `from`, if that opened the
    /// thread and still shows.
    fn focus_opened_thread(&mut self, from: Option<Control>) {
        let Some((i, id)) = self.panel.thread_place() else {
            return;
        };
        let row = self.rail_row_of_thread(i, id).map(|n| ThreadRow(i, n));
        if let Some(row) = row.filter(|_| self.rail_shown()) {
            let was = self.shell.rail_y;
            self.focus.focused = Some(row);
            self.reveal_rail(row);
            if was != self.shell.rail_y {
                self.refresh()
            }
            return;
        }
        let button = from.filter(|c| matches!(c, Control::Thread(_)));
        self.focus.focused = button.filter(|_| !self.room_covered());
    }
    /// The read of a thread in another channel, once that channel is open.
    pub(super) fn thread_read_due(&mut self) -> Option<Action> {
        let opening = self.panel.opening.as_mut().filter(|o| o.waits)?;
        opening.waits = false;
        let (i, id) = opening.target.clone();
        Some(Action::Lookup(i, opening.token, Some(Op::Thread(id))))
    }
    /// Takes the answer to a thread's opening. One that cannot be read leaves
    /// the room as it is, as on the web; the row in the rail tries again.
    /// Words waiting in it still open, or nobody could read or drop them.
    pub(in crate::channel_panel) fn thread_opens(
        &mut self,
        i: usize,
        token: u64,
        result: ResultView,
    ) -> Option<ResultView> {
        if self.panel.opening.as_ref().is_none_or(|o| o.token != token) {
            return Some(result);
        }
        let opening = self.panel.opening.take().unwrap();
        let read = matches!(&result, ResultView::Thread(id, rows)
            if *id == opening.target.1 && !rows.is_empty());
        if i == self.active && (read || self.thread_waits(i, &opening.target.1)) {
            self.show_thread(opening.target, opening.expanded);
            self.thread_result(result);
        }
        self.refresh();
        None
    }
    /// Whether the room shows this thread, or only started to open it.
    pub(crate) fn shows_thread(&self, i: usize, id: &str) -> Option<bool> {
        let at = |target: &Target| target.0 == i && target.1 == id;
        if self.panel.reader.as_ref().is_some_and(|r| at(&r.target)) {
            return Some(true);
        }
        let opening = self.panel.opening.as_ref();
        opening.is_some_and(|o| at(&o.target)).then_some(false)
    }
    /// Words or files wait in the thread under `root`.
    fn thread_waits(&self, room: usize, root: &str) -> bool {
        let thread = Some(root.to_owned());
        self.threads.has_draft(room, root) || self.chips.any(Place { room, thread })
    }
    /// Threads of channel `i` with a reply nobody sent and no answer yet, so
    /// the server lists none of them. The web keeps such a draft too, but
    /// only its message leads to it; here the rail does as well, unless the
    /// person is just writing it beside that message.
    fn unsent_threads(&self, i: usize) -> Vec<&str> {
        let words = self.threads.drafts();
        let words = words.filter(|(_, draft)| !draft.body.is_empty());
        let words = words.map(|((room, root), _)| (*room, root.as_str()));
        let files = self.chips.places().filter(|p| self.chips.any(*p));
        let files = files.filter_map(|p| Some((p.room, p.thread.as_deref()?)));
        let beside = self.panel.reader.as_ref().filter(|r| !r.from_rail);
        let beside = beside.map(|r| (r.target.0, r.target.1.as_str()));
        let mut roots: Vec<&str> = words
            .chain(files)
            .filter(|at| at.0 == i && Some(*at) != beside)
            .map(|(_, root)| root)
            .filter(|root| self.threads.of(i).iter().all(|t| t.root.id != *root))
            .collect();
        roots.sort_unstable();
        roots.dedup();
        roots
    }
    /// How many threads channel `i` has in the rail: those the server lists,
    /// then the ones with an unsent reply alone.
    pub(crate) fn thread_count(&self, i: usize) -> usize {
        self.threads.of(i).len() + self.unsent_threads(i).len()
    }
    /// The message the `n`th of them hangs on.
    pub(crate) fn thread_root(&self, i: usize, n: usize) -> Option<&str> {
        let list = self.threads.of(i);
        match list.get(n) {
            Some(thread) => Some(&thread.root.id),
            None => self.unsent_threads(i).get(n - list.len()).copied(),
        }
    }
    /// The place of the thread under `id` among them.
    pub(crate) fn rail_row_of_thread(&self, i: usize, id: &str) -> Option<usize> {
        (0..self.thread_count(i)).find(|&n| self.thread_root(i, n) == Some(id))
    }
    /// What the rail says of the `n`th: the first message's words, then who
    /// wrote it and how many answers it has.
    pub(crate) fn thread_words(&self, i: usize, n: usize) -> Option<(String, Vec<String>)> {
        if let Some(t) = self.threads.of(i).get(n) {
            let about = vec![t.root.author_name.clone(), replies(t.reply_count)];
            return Some((snippet(&t.root.preview), about));
        }
        let root = self.thread_root(i, n)?;
        let draft = tr!("Szkic", "Draft", "Entwurf").to_owned();
        let mut messages = self.rooms[i].messages.iter().filter_map(Row::wire);
        let first = messages.find(|m| m.id == root && !m.content.is_empty());
        Some(match first {
            Some(m) => (
                snippet(&m.content),
                vec![m.author.display_name.clone(), draft],
            ),
            None => {
                let words = tr!(
                    "Niewysłana odpowiedź",
                    "Unsent reply",
                    "Ungesendete Antwort"
                );
                (words.to_owned(), vec![draft])
            }
        })
    }
}
#[cfg(test)]
impl ChatScene {
    /// Opens a thread and answers its read with the first message alone.
    pub(crate) fn open_read_thread(&mut self, i: usize, id: &str, expanded: bool) {
        self.open_thread(i, id.into(), expanded);
        let Some(Action::Lookup(_, token, _)) = self.take_action() else {
            panic!("the thread is read")
        };
        let first = Wire {
            id: id.into(),
            content: "Kto idzie?".into(),
            ..Default::default()
        };
        self.lookup_result(i, token, ResultView::Thread(id.into(), vec![first]))
    }
}
#[cfg(test)]
mod tests;
