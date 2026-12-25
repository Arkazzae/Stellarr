use super::*;
use crate::code::Read;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering::Relaxed};
use std::{borrow::Cow, ops::Range};
use stellarr_ui::input::System;
use stellarr_ui::text::{Face, bidi, mono};
use unicode_segmentation::UnicodeSegmentation;

mod bars;
mod clicks;
mod hand;
mod history;
mod markers;
mod source;
mod words;
pub(crate) use bars::{FieldBar, Stretch, Written, paint_grip};
pub(crate) use clicks::{Clicks, Under};
pub(crate) use hand::Hand;
pub(crate) use history::Past;
pub(crate) use words::{after as word_after, before as word_before, word_at};

/// Where `key` leads from the `i`th of the `lines` that show `body`: to the
/// line beside it, with Ctrl to the nearest of another paragraph, `along` which
/// the caret has a place, or to an end of its own. Past the last line a browser
/// goes on to the text's end.
pub(crate) fn line_on(
    body: &str,
    lines: &[Range<usize>],
    i: usize,
    key: Key,
    along: impl FnOnce(usize) -> usize,
) -> usize {
    let begins = |n: &usize| body[..lines[*n].start].ends_with('\n');
    let (next, end) = match key {
        Key::Home | Key::Far(Far::EraseLine) => return lines[i].start,
        Key::End | Key::Far(Far::DeleteLine) => return lines[i].end,
        Key::Up => (i.checked_sub(1), 0),
        Key::Far(Far::ParagraphUp) => ((1..=i).rev().find(begins).map(|n| n - 1), 0),
        Key::Far(_) => ((i + 1..lines.len()).find(begins), body.len()),
        _ => (Some(i + 1).filter(|n| *n < lines.len()), body.len()),
    };
    next.map_or(end, along)
}

/// Paints the band under the letters `picked` of the line `text`, drawn in
/// `face` from `(x, y)`.
pub(crate) fn band(
    s: &mut Surface,
    face: Face,
    text: &str,
    picked: Range<usize>,
    (x, y): (i32, i32),
) {
    if !picked.is_empty() {
        let [from, to] = [picked.start, picked.end].map(|at| face.caret_x(text, at));
        let r = Rect::new(
            x + from.min(to) as i32,
            y,
            from.abs_diff(to),
            face.size() + 4,
        );
        s.fill(r, BRAND)
    }
}

/// Keeps in `words` what an input method composes in a field. True for what is
/// the method's alone: while it composes, the keys are too.
pub(crate) fn heard_composing(words: &mut String, e: &Event) -> bool {
    match e {
        Event::Preedit(now) => {
            words.clone_from(now);
            true
        }
        Event::Text(_) | Event::Down | Event::Blur => {
            words.clear();
            false
        }
        Event::Key(_) | Event::Extend(_) | Event::Tab { .. } => !words.is_empty(),
        _ => false,
    }
}
/// Where Tab goes from `at` in the `order` of one form: on to its next text
/// field, round the end, past whatever is not one. Nowhere without another.
pub(crate) fn tab_field<T: PartialEq>(
    order: impl IntoIterator<Item = T>,
    field: impl Fn(&T) -> bool,
    at: Option<&T>,
    reverse: bool,
) -> Option<T> {
    let mut order: Vec<T> = order.into_iter().collect();
    if reverse {
        order.reverse()
    }
    let from = order.iter().position(|t| Some(t) == at);
    order.rotate_left(from.map_or(0, |i| i + 1));
    order.into_iter().find(|t| field(t) && Some(t) != at)
}
/// The words, the caret and the selection. What can be taken back stays with
/// the field, and so does where it is scrolled to.
impl Clone for Draft {
    fn clone(&self) -> Self {
        Self {
            body: self.body.clone(),
            caret: self.caret,
            anchor: self.anchor,
            ..Self::default()
        }
    }
}

impl Draft {
    pub(super) fn selection(&self) -> Range<usize> {
        let a = self.anchor.unwrap_or(self.caret);
        a.min(self.caret)..a.max(self.caret)
    }
    pub(super) fn insert(&mut self, text: &str) {
        self.insert_limited(text, 32768)
    }
    pub(super) fn insert_limited(&mut self, text: &str, limit: usize) {
        let range = self.selection();
        if self.body.len() - range.len() + text.len() > limit.max(self.body.len()) {
            return;
        }
        self.change(range, text)
    }
    /// The words as they are painted while an input method composes `ime` in
    /// them, and what of them is still its own.
    pub(super) fn composing(&self, ime: &str) -> (Cow<'_, Self>, Range<usize>) {
        if ime.is_empty() {
            return (Cow::Borrowed(self), 0..0);
        }
        let mut words = self.clone();
        let picked = self.selection();
        let own = picked.start..picked.start + ime.len();
        words.body.replace_range(picked, ime);
        (words.caret, words.anchor) = (own.end, None);
        (Cow::Owned(words), own)
    }
    /// `insertEmojiAt`: puts an emoji at the start of the selection, spaced
    /// from the words around it so that what is typed next starts a word.
    pub(super) fn insert_apart(&mut self, emoji: &str) {
        self.caret = self.selection().start;
        self.anchor = None;
        let (before, after) = self.body.split_at(self.caret);
        let joined = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
        let lead = if joined(before.chars().next_back()) {
            " "
        } else {
            ""
        };
        let trail = if after.starts_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        self.insert(&format!("{lead}{emoji}{trail}"));
    }
    pub(super) fn edit(&mut self, key: Key) {
        self.move_key(key, false);
    }
    pub(super) fn move_key(&mut self, key: Key, extend: bool) {
        let sel = self.selection();
        let left = self.body[..self.caret]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(i, _)| i);
        let right = self.caret
            + self.body[self.caret..]
                .graphemes(true)
                .next()
                .map_or(0, str::len);
        match key {
            Key::Backspace | Key::Delete => {
                let gone = match key {
                    _ if !sel.is_empty() => sel,
                    Key::Backspace => left..self.caret,
                    _ => self.caret..right,
                };
                self.change(gone, "")
            }
            Key::Far(far) => {
                let to = self.reach(far, System::HERE);
                self.go(key, to, extend)
            }
            Key::Left | Key::Right | Key::Home | Key::End => {
                let pos = match key {
                    Key::Left if !extend && !sel.is_empty() => sel.start,
                    Key::Right if !extend && !sel.is_empty() => sel.end,
                    Key::Left => left,
                    Key::Right => right,
                    Key::Home => 0,
                    _ => self.body.len(),
                };
                self.jump(pos, extend);
            }
            _ => {}
        }
    }
    /// Where a key that goes further leads from the caret, in a field of one
    /// line.
    fn reach(&self, far: Far, system: System) -> usize {
        match far {
            Far::WordLeft | Far::EraseWord => words::before(&self.body, self.caret),
            Far::WordRight | Far::DeleteWord => words::after(&self.body, self.caret, system),
            Far::Top | Far::ParagraphUp | Far::EraseLine => 0,
            Far::Bottom | Far::ParagraphDown | Far::DeleteLine => self.body.len(),
        }
    }
    /// Goes to byte `to`, or takes away all on the way there, as `key` does.
    /// What is selected goes alone, and each time can be taken back by itself.
    pub(crate) fn go(&mut self, key: Key, to: usize, extend: bool) {
        if !key.erases() {
            return self.jump(to, extend);
        }
        let mut gone = self.selection();
        if gone.is_empty() {
            gone = to.min(self.caret)..to.max(self.caret);
        }
        if gone.is_empty() {
            // From a line's own start its break goes, as in Chrome.
            return self.move_key(key.near(), false);
        }
        self.part();
        self.change(gone, "");
        self.part()
    }
    pub(super) fn jump(&mut self, pos: usize, extend: bool) {
        self.part();
        self.anchor = extend.then_some(self.anchor.unwrap_or(self.caret));
        self.caret = pos;
    }
    /// Puts a marker of the formatting bar round the selection, or takes it
    /// away. With nothing selected the caret stands between an empty pair.
    pub(crate) fn mark(&mut self, marker: &str) {
        let (text, picked) = markers::toggle(&self.body, self.selection(), marker);
        if text.len() > self.body.len().max(32768) {
            return;
        }
        // Only what differs is a change, so that it can be taken back.
        let pairs = self.body.char_indices().zip(text.chars());
        let head = pairs
            .take_while(|((_, a), b)| a == b)
            .last()
            .map_or(0, |((i, a), _)| i + a.len_utf8());
        let pairs = self.body[head..]
            .chars()
            .rev()
            .zip(text[head..].chars().rev());
        let tail: usize = pairs
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        self.part();
        self.change(head..self.body.len() - tail, &text[head..text.len() - tail]);
        self.leave(picked);
    }
    /// The body's lines in a field `width` wide. Code is not broken: the
    /// field turns aside instead.
    pub(super) fn lines(&self, width: u32, hand: Hand) -> Vec<Range<usize>> {
        if hand.code.is_some() {
            return self.read().lines.clone();
        }
        let mut lines = Vec::new();
        let mut offset = 0;
        for paragraph in self.body.split('\n') {
            hand.wrap(paragraph, offset, width, &mut lines);
            offset += paragraph.len() + 1;
        }
        lines
    }
    /// The lines as the field in `r` draws them, each with where it starts.
    pub(super) fn drawn(&self, r: Rect, hand: Hand) -> Vec<(Range<usize>, i32, i32)> {
        let l = self.layout(r, hand);
        let lines = l.lines.iter().cloned().enumerate();
        lines
            .map(|(i, line)| (line, l.left(r, i, l.x), l.first(r) + hand.top(i)))
            .collect()
    }
    /// Scrolls the field in `r` down, or `aside`, by the wheel. False when
    /// all of it shows that way.
    pub(crate) fn roll(&self, r: Rect, hand: Hand, delta: i64, aside: bool) -> bool {
        let l = self.layout(r, hand);
        let most = l.most(aside);
        if most <= 0 {
            return false;
        }
        let was = if aside { l.aside } else { l.scroll };
        let to = i64::from(was).saturating_add(delta);
        self.view.put(aside, to.clamp(0, i64::from(most)) as i32);
        true
    }
    /// How far to the left a field of one line has its words, which take
    /// `wide` of its `room`: no further than shows the caret, which stands
    /// `caret` into them, and no less while it still does. `now` is where the
    /// caret is among the words it shows and how long they are.
    pub(crate) fn aside(&self, now: (usize, usize), caret: i32, wide: i32, room: i32) -> i32 {
        let [_, at] = (self.view).settle(now, [0..0, caret..caret + 1], [0, room]);
        let at = at.clamp(0, (wide + 1 - room).max(0));
        self.view.put(true, at);
        at
    }
    fn layout(&self, r: Rect, hand: Hand) -> Lines {
        let inner = r.width.saturating_sub(2 * hand.side);
        let mut lines = if hand.one {
            std::iter::once(0..self.body.len()).collect()
        } else {
            self.lines(inner, hand)
        };
        let mut high = hand.tall(lines.len()) as i32;
        let (mut room, mut port) = (inner as i32, r.height as i32);
        let mut wide = 0;
        if hand.code.is_some() {
            wide = hand.widest(&self.read()) as i32;
            // Each bar takes its room from the other way.
            let bar = BAR as i32;
            let across = wide > room;
            let down = high > port - if across { bar } else { 0 };
            if down {
                room -= bar;
            }
            if wide > room {
                port -= bar;
            }
        } else if !hand.one && high > port {
            room -= BAR as i32;
            lines = self.lines(room.max(0) as u32, hand);
            high = hand.tall(lines.len()) as i32;
        }
        let current = lines.partition_point(|range| range.start <= self.caret) - 1;
        let range = lines[current].clone();
        let x = hand.reach(&self.body[range.clone()], self.caret - range.start);
        let mut l = Lines {
            hand,
            lines,
            current,
            scroll: 0,
            high,
            aside: 0,
            wide,
            port: (room, port),
            x,
        };
        if !hand.one {
            // The browser shows the caret after a change and a move, and
            // leaves the field where the wheel put it otherwise.
            let (top, tall) = hand.caret(hand.pad(), current, 1.);
            let caret = [top..top + tall as i32, x..x + 1];
            let now = (self.caret, self.body.len());
            let [down, right] = self.view.settle(now, caret, [port, room]);
            l.scroll = down.clamp(0, l.most(false).max(0));
            l.aside = right.clamp(0, l.most(true).max(0));
        }
        self.view.put(false, l.scroll);
        self.view.put(true, l.aside);
        l
    }
}
/// What the web's scrollbar takes of a field that needs one.
const BAR: u32 = 8;

/// Where a field is scrolled to, down and aside, and the caret and the text
/// it was last brought to show. Atomic only for a draft that is a `static`.
#[derive(Default)]
pub(crate) struct View {
    at: [AtomicI32; 2],
    seen: [AtomicUsize; 2],
    /// What the pointer holds of its bars.
    held: Option<bars::Held>,
}
impl View {
    pub const fn new() -> Self {
        Self {
            at: [AtomicI32::new(0), AtomicI32::new(0)],
            seen: [AtomicUsize::new(0), AtomicUsize::new(0)],
            held: None,
        }
    }
    fn put(&self, aside: bool, at: i32) {
        self.at[usize::from(aside)].store(at, Relaxed)
    }
    /// How far down and aside the field shows the caret's rows and columns,
    /// `caret`, in the pixels of `port`, moved no further than that takes.
    fn settle(&self, now: (usize, usize), caret: [Range<i32>; 2], port: [i32; 2]) -> [i32; 2] {
        let at = [0, 1].map(|way| self.at[way].load(Relaxed));
        let was = (self.seen[0].load(Relaxed), self.seen[1].load(Relaxed));
        if was == now {
            return at;
        }
        self.seen[0].store(now.0, Relaxed);
        self.seen[1].store(now.1, Relaxed);
        [0, 1].map(|way| {
            let caret = &caret[way];
            at[way].max(caret.end - port[way]).min(caret.start)
        })
    }
}

/// The caret's blinking: since when it does, whether the window lost the
/// keyboard, and whether it stands still instead.
#[derive(Default)]
pub(crate) struct Blink {
    since: u64,
    away: bool,
    steady: bool,
}

struct Lines {
    hand: Hand,
    lines: Vec<Range<usize>>,
    /// The caret's line, and how far into it the caret stands.
    current: usize,
    x: i32,
    /// How far down the field is scrolled, and the height of all in it.
    scroll: i32,
    high: i32,
    /// How far aside code is, and how wide its longest line.
    aside: i32,
    wide: i32,
    /// What the bars leave of the field to see it through: its width and
    /// its height.
    port: (i32, i32),
}
impl Lines {
    /// How far the field can be scrolled down, or `aside`.
    fn most(&self, aside: bool) -> i32 {
        if self.hand.one {
            0
        } else if aside {
            self.wide - self.port.0
        } else {
            self.high - self.port.1
        }
    }
    /// The top of the first line, scrolled along, in the field in `r`.
    fn first(&self, r: Rect) -> i32 {
        r.y + self.hand.pad() - self.scroll
    }
    /// The line under `y`, or the one nearest to it.
    fn at(&self, r: Rect, y: i32) -> usize {
        let y = y - self.first(r);
        (1..self.lines.len())
            .take_while(|&i| self.hand.top(i) <= y)
            .last()
            .unwrap_or(0)
    }
    /// Where line `i` begins, with the caret `caret` into its own: a line
    /// that does not break moves to keep it in sight.
    fn left(&self, r: Rect, i: usize, caret: i32) -> i32 {
        if self.hand.one && i == self.current {
            r.x - (caret + 2 - r.width as i32).max(0)
        } else {
            r.x + self.hand.side as i32 - self.aside
        }
    }
    // Shape the entire composition so joining letters on either side of
    // the insertion point stay connected. The draft keeps logical offsets.
    fn composition(&self, draft: &Draft, ime: &str) -> Option<(String, Range<usize>, i32)> {
        if self.hand.code.is_some() || ime.is_empty() {
            return None;
        }
        let range = &self.lines[self.current];
        let text = &draft.body[range.clone()];
        if !bidi::directional(text) && !bidi::directional(ime) {
            return None;
        }
        let start = draft.caret - range.start;
        let end = start + ime.len();
        let mut composed = text.to_owned();
        composed.insert_str(start, ime);
        let x = bidi::caret_x(&composed, self.hand.size(), end) as i32;
        Some((composed, start..end, x))
    }
}

impl ChatScene {
    pub fn channel_emoji(&mut self, values: &[String]) -> bool {
        if self.account_emoji(values)
            || self.reaction_picker_emoji(values)
            || self.poll_sheet_emoji(values)
        {
            return true;
        }
        if self.emoji.is_open() {
            self.emoji.server(values.to_vec());
            return true;
        }
        false
    }
    pub(super) fn composer_hint(&self) -> String {
        if self.no_text() || !self.room().draft.body.is_empty() {
            return String::new();
        }
        if self.room().draft.is_code() {
            return web!("composer.codePlaceholder").to_owned();
        }
        self.composer_name()
    }
    /// What the channel's field is called, as the web labels it.
    pub(super) fn composer_name(&self) -> String {
        let name = self.channel(self.active);
        tr_fmt!(
            "Napisz na #{name}",
            "Message #{name}",
            "Nachricht an #{name}"
        )
    }
    /// Whether a key without Ctrl, Alt or Meta belongs to what is being typed,
    /// as the web's `isEditableTarget`: a field has the keyboard, over the
    /// chat as well as in it. The stage's own window has one field, the
    /// soundboard's search.
    pub fn typing(&self) -> bool {
        if self.in_popout() {
            return self.board_ime().is_some();
        }
        if let Some(typing) = self.crop_typing() {
            return typing;
        }
        if self.account_sheet_in_front() {
            return self.account_sheet_typing();
        }
        // An open dialog has the keyboard, not the field under it.
        let over = self.tools.is_open() && self.shell.card.is_none();
        let field = if over {
            self.account_ime().or_else(|| self.board_ime())
        } else {
            self.ime_position()
        };
        field.is_some()
            || self.grid_has_keys()
            || self.tools_typing()
            || self.role_colour_typing()
            || self.activity_search_keys()
            || !over && self.social_typing()
    }
    /// The event as what has the keyboard takes it: a list, a slider or a page
    /// has the key that Ctrl is held with.
    pub(crate) fn far_in_words(&self, event: Event) -> Event {
        let far = matches!(event, Event::Key(Key::Far(_)) | Event::Extend(Key::Far(_)));
        let picked = matches!(event, Event::Extend(_)) && self.pick_has_keys();
        if far && !picked && !self.words_have_keys() {
            event.near()
        } else {
            event
        }
    }
    /// Whether the keys go to words in a field: a dialog's times and numbers
    /// are `typing` as well.
    fn words_have_keys(&self) -> bool {
        if self.in_popout() {
            return self.board_ime().is_some();
        }
        if self.crop_typing().is_some() {
            return false;
        }
        if self.tools.is_open() && !self.account_sheet_in_front() {
            return self.ime_position().is_some() || self.import_token_keys();
        }
        self.typing()
    }
    pub fn ime_position(&self) -> Option<(i32, i32)> {
        if self.in_popout() {
            return self.board_ime();
        }
        if self.account_sheet_in_front() {
            return self.account_sheet_ime();
        }
        if self.shell.card.is_some() {
            return self.profile_ime();
        }
        // What lies over the chat takes the keyboard from its field.
        if self.importing() {
            return self.import_ime();
        }
        if self.server_sheet_in_front() {
            return self.settings_ime();
        }
        if let Some(at) = self.ask_ime() {
            return Some(at);
        }
        if let Some(at) = self.account_ime().or_else(|| self.board_ime()) {
            return Some(at);
        }
        if self.agenda_open() {
            return self.agenda_ime();
        }
        if self.gifs.open() {
            return Some(self.gif_ime());
        }
        if self.emoji.field().is_some() && self.emoji.searching() {
            return Some(self.emoji.caret(self.field_emoji_place()));
        }
        if let Some(at) = self.command_ime() {
            return Some(at);
        }
        if self.social.open {
            return self.direct_ime();
        }
        let empty = Draft::default();
        let (r, draft, hand) = if let Some((r, d)) = self.thread_editor() {
            let draft = d.unwrap_or(&empty);
            let hand = match self.thread_edit_keys() {
                Some((_, edit)) => edit.hand(),
                None => self.draft_hand(draft, self.geometry.w),
            };
            (r, draft, hand)
        } else if let Some((r, edit)) = self.inline_editor() {
            (r, &edit.draft, edit.hand())
        } else {
            let field = self.focus.focused;
            field.filter(|c| matches!(c, Control::Input | Control::Query))?;
            (self.editor_rect(), self.editor(), self.editor_hand())
        };
        Some(self.draft_foot(r, draft, hand))
    }
    /// The foot of the caret of `draft` as [`Self::paint_draft`] lays it out in
    /// `r`, after what an input method composes.
    pub(super) fn draft_foot(&self, r: Rect, draft: &Draft, hand: Hand) -> (i32, i32) {
        let l = draft.layout(r, hand);
        let caret = l
            .composition(draft, &self.preedit)
            .map_or_else(|| l.x + hand.measure(&self.preedit) as i32, |(_, _, x)| x);
        let (top, tall) = hand.caret(l.first(r), l.current, 1.);
        let x = l.left(r, l.current, caret) + caret;
        (x.min(r.x + r.width as i32 - 1), top + tall as i32)
    }
    /// How the message fields are written in, in a window `w` wide.
    pub(super) fn message_hand(&self, w: u32) -> Hand {
        Hand::message(self.appearance.theme(), self.fit_at(w).compact, false)
    }
    /// How a channel's or a thread's `draft` is, as words or as code.
    pub(super) fn draft_hand(&self, draft: &Draft, w: u32) -> Hand {
        let compact = self.fit_at(w).compact;
        self.message_hand(w).source(draft, compact)
    }
    /// How the channel's field is.
    pub(super) fn channel_hand(&self, w: u32) -> Hand {
        self.draft_hand(&self.room().draft, w)
    }
    /// How the field with the keys is: the channel's or the search over it.
    fn editor_hand(&self) -> Hand {
        if self.focus.focused == Some(Control::Input) {
            self.channel_hand(self.geometry.w)
        } else {
            Hand::ONE
        }
    }
    pub(super) fn point_editor(&mut self, x: i32, y: i32, extend: bool) {
        let field = (self.editor_rect(), self.editor_hand());
        let mut clicks = std::mem::take(&mut self.clicks);
        self.editor_mut().point(&mut clicks, field, (x, y), extend);
        self.clicks = clicks;
    }
    pub(super) fn edit_key(&mut self, key: Key, extend: bool) {
        let (r, hand) = (self.editor_rect(), self.editor_hand());
        let field = self.focus.focused == Some(Control::Input);
        let draft = self.editor_mut();
        if field {
            draft.remember()
        }
        if let Some(data) = draft.key_at(r, hand, key, extend) {
            self.action = Some(Action::Copy(data))
        }
    }
}
impl Draft {
    /// What `key` does to the field in `r`; what was copied, if anything.
    pub(crate) fn key_at(&mut self, r: Rect, hand: Hand, key: Key, extend: bool) -> Option<String> {
        use Key::*;
        let sel = self.selection();
        match key {
            SelectAll => {
                self.part();
                self.anchor = Some(0);
                self.caret = self.body.len();
            }
            Cut | Copy if !sel.is_empty() => {
                let data = self.body[sel].to_owned();
                if key == Cut {
                    self.part();
                    self.insert("");
                    self.part()
                }
                return Some(data);
            }
            Undo | Redo => self.turn(key == Undo),
            key if key.by_line() && !hand.one => {
                let l = self.layout(r, hand);
                let to = line_on(&self.body, &l.lines, l.current, key, |next| {
                    let range = l.lines[next].clone();
                    range.start + hand.index(&self.body[range], l.x as u32)
                });
                self.go(key, to, extend)
            }
            Bold | Italic | Strike | Code if !hand.one => self.mark(match key {
                Bold => "**",
                Italic => "*",
                Strike => "~~",
                _ => "`",
            }),
            _ => self.move_key(key, extend),
        }
        None
    }
}
impl ChatScene {
    /// Whether the caret of the field with the keys shows in this frame. It
    /// blinks twice a second from the last press or key on, and stands still
    /// ten seconds after, so that a window left alone has nothing to draw.
    /// A window without the keyboard has no caret.
    pub(crate) fn caret_lit(&self, s: &mut Surface) -> bool {
        const FLIP: u64 = 500;
        const REST: u64 = 10_000;
        let Some(now) = s.now().filter(|_| !self.blink.steady) else {
            return true;
        };
        let gone = now.saturating_sub(self.blink.since);
        if self.blink.away || gone >= REST {
            return !self.blink.away;
        }
        s.wake(self.blink.since + (gone / FLIP + 1) * FLIP);
        (gone / FLIP).is_multiple_of(2)
    }
    /// Lights the caret anew at what may have moved it.
    pub(super) fn note_caret(&mut self, event: &Event, now: u64) {
        match event {
            Event::Blur => self.blink.away = true,
            Event::Move(..) | Event::Leave | Event::Scroll(_) | Event::Wheel(_) => {}
            _ => self.caret_back(now),
        }
    }
    /// The window has the keyboard again.
    pub fn caret_back(&mut self, now: u64) {
        self.blink.since = now;
        if std::mem::take(&mut self.blink.away) {
            self.place_activity()
        }
    }
    /// The window does not have it.
    pub(crate) fn window_away(&self) -> bool {
        self.blink.away
    }
    /// Keeps the caret from blinking, for pictures that are compared.
    pub fn steady_caret(&mut self) {
        self.blink.steady = true
    }
    /// What is written in the field in `r`, or `hint` in its place, with the
    /// selection, the caret and what an input method holds while it has the
    /// keys, and the scrollbar once it needs one.
    pub(super) fn paint_draft(
        &self,
        s: &mut Surface,
        r: Rect,
        draft: &Draft,
        hand: Hand,
        hint: &str,
        focused: bool,
    ) {
        if hand.code.is_some() {
            return self.paint_code_field(s, r, draft, hand, hint, focused);
        }
        // Also under a card that has the keys.
        let command = draft.selection().is_empty() && self.typed_command(draft);
        let (hand, ink) = if command {
            (hand.strong(), LILAC)
        } else {
            (hand, INK)
        };
        let ime = if focused { self.preedit.as_str() } else { "" };
        let l = draft.layout(r, hand);
        let composition = l.composition(draft, ime);
        let caret = composition
            .as_ref()
            .map_or_else(|| l.x + hand.measure(ime) as i32, |c| c.2);
        let (first, end) = (l.first(r), r.y + r.height as i32);
        let sel = draft.selection();
        let lit = focused && sel.is_empty() && self.caret_lit(s);
        s.with_clip(r, |s| {
            if draft.body.is_empty() && ime.is_empty() {
                let wide = if hand.one {
                    u32::MAX
                } else {
                    l.port.0.max(0) as u32
                };
                for (i, line) in hand.hinted(hint, wide).into_iter().enumerate() {
                    if i > 0 && first + hand.top(i + 1) > end {
                        break;
                    }
                    let x = l.left(r, i, 0);
                    hand.face
                        .draw(s, x, hand.line_box(first, i), &hint[line], DIM)
                }
            }
            for (i, range) in l.lines.iter().enumerate() {
                let (y, next) = (first + hand.top(i), first + hand.top(i + 1));
                if next <= r.y {
                    continue;
                }
                if y >= end {
                    break;
                }
                let x = l.left(r, i, caret);
                let line = &draft.body[range.clone()];
                let directional = bidi::directional(line);
                if focused && !sel.is_empty() {
                    let at = |p: usize| p.clamp(range.start, range.end) - range.start;
                    let mark = at(sel.start)..at(sel.end);
                    let mut fill = |from: i32, to: i32| {
                        let wide = (to - from).max(0) as u32;
                        s.fill(Rect::new(x + from, y, wide, (next - y) as u32), BRAND)
                    };
                    if directional {
                        bidi::selection(line, hand.size(), mark, |span| {
                            fill(span.start as i32, span.end as i32)
                        });
                    } else if !mark.is_empty() {
                        fill(hand.reach(line, mark.start), hand.reach(line, mark.end));
                    }
                }
                let split = (i == l.current && !ime.is_empty())
                    .then(|| line.split_at(draft.caret - range.start));
                let line_box = hand.line_box(first, i);
                let Some((a, b)) = split else {
                    hand.face.draw(s, x, line_box, line, ink);
                    continue;
                };
                let (top, tall) = hand.caret(first, i, s.scale());
                if let Some((text, mark, _)) = &composition {
                    hand.face.draw(s, x, line_box, text, INK);
                    bidi::selection(text, hand.size(), mark.clone(), |span| {
                        let wide = span.end - span.start;
                        let y = top + tall as i32 - 1;
                        s.fill(Rect::new(x + span.start as i32, y, wide, 1), LILAC)
                    });
                } else {
                    hand.face.draw(s, x, line_box, a, INK);
                    hand.face.draw(s, x + l.x, line_box, ime, LILAC);
                    let end = x + l.x + hand.measure(ime) as i32;
                    hand.face.draw(s, end, line_box, b, INK);
                }
            }
            if lit {
                let (top, tall) = hand.caret(first, l.current, s.scale());
                let stands = if ime.is_empty() {
                    let line = l.lines[l.current].clone();
                    hand.stands(&draft.body[line.clone()], draft.caret - line.start)
                } else {
                    caret
                };
                let x = l.left(r, l.current, caret) + stands;
                let x = x.min(r.x + r.width as i32 - 1);
                s.fill(Rect::new(x, top, 1, tall), ink)
            }
            self.paint_field_bars(s, r, &l)
        });
    }
}
#[test]
fn emoji_uses_caret_and_does_not_send_or_hide_the_input() {
    for w in [320, 1280] {
        let mut scene =
            ChatScene::writing(w, 620, "Serwer".into(), "Ja".into(), vec!["ogólny".into()]);
        scene.event(Event::Text("A B".into()), 0);
        scene.event(Event::Key(Key::Left), 0);
        scene.activate(Control::Emoji);
        assert!(scene.emoji.is_open());
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(stellarr_client::social::Op::Emoji))
        );
        scene.channel_emoji(&[":wave:".into()]);
        scene.draw(&mut Surface::new(w, 620));
        scene.event(Event::Key(Key::Enter), 0);
        // Parted from the words round it, and the grid stays for the next.
        assert_eq!(scene.room().draft.body, "A :wave: B");
        assert_eq!(scene.take_action(), None);
        assert!(scene.emoji.is_open());
        for (c, b) in scene.controls() {
            if matches!(
                c,
                Control::Emoji | Control::Format | Control::Attach | Control::Send
            ) {
                assert!(b.intersection(scene.geometry.text).is_none());
            }
        }
    }
}
impl ChatScene {
    pub(super) fn insert_spoiler(&mut self) {
        self.focus.focused = Some(Control::Input);
        let draft = self.editor_mut();
        draft.remember();
        draft.mark("||");
        self.relayout();
    }
}
#[test]
fn code_pointer_grid_and_copy_use_the_same_source_boundaries() {
    let mut scene = ChatScene::writing(
        320,
        680,
        "Serwer".into(),
        "Ja".into(),
        vec!["ogólny".into()],
    );
    scene.activate(Control::CodeMode);
    scene.event(Event::Text("iW界a\u{301}👋🏽".into()), 0);
    let r = scene.geometry.text;
    // Every letter takes whole cells of the system's own face, counted from
    // where the numbers beside the code end.
    let ahead = scene.channel_hand(320).code.unwrap();
    let cell = i64::from(mono::run_advance("0", 16) as u32);
    let cells = |n| r.x + inline::px(ahead + n * cell);
    assert_eq!(scene.ime_position().unwrap().0, cells(7));
    scene.point_editor(cells(2), r.y, false);
    scene.point_editor(cells(5), r.y, true);
    scene.event(Event::Key(Key::Copy), 0);
    assert_eq!(scene.take_action(), Some(Action::Copy("界a\u{301}".into())));
}

impl ChatScene {
    /// Whether a finger is the computer's main pointer, `pointer: coarse` on
    /// the web, which is what makes controls larger: a single touch beside a
    /// mouse does not. True when that changes anything.
    pub fn pointer_coarse(&mut self, coarse: bool) -> bool {
        let changed = self.shell.coarse != coarse;
        if changed {
            self.shell.coarse = coarse;
            self.relayout();
            self.clamp_rail_scroll();
        }
        changed
    }
}

#[test]
fn rtl_composer_keeps_logical_copy_and_visual_selection() {
    let mut scene = ChatScene::writing(800, 600, "Club".into(), "Me".into(), vec!["room".into()]);
    let text = "שָׁלוֹם";
    scene.event(Event::Text(text.into()), 0);
    let r = scene.geometry.text;
    assert_eq!(scene.ime_position().unwrap().0, r.x);
    scene.point_editor(r.x + width(text, 15) as i32, r.y, false);
    assert_eq!(scene.editor().caret, 0);
    scene.point_editor(r.x, r.y, true);
    assert_eq!(scene.editor().selection(), 0..text.len());
    scene.event(Event::Key(Key::Copy), 0);
    assert_eq!(scene.take_action(), Some(Action::Copy(text.into())));
    scene.event(Event::Key(Key::SelectAll), 0);
    scene.event(Event::Text("مرحبا".into()), 0);
    scene.preedit = " بالعالم".into();
    let mut surface = Surface::recorder(800, 600);
    scene.draw(&mut surface);
    assert_eq!(scene.editor().body, "مرحبا");
    assert_eq!(scene.ime_position().unwrap().0, scene.geometry.text.x);
    let draft = Draft {
        body: "بِسْمِ الله שלום 👋🏽".into(),
        ..Draft::default()
    };
    let ranges = draft.lines(45, Hand::PLAIN);
    assert!(ranges.len() > 1);
    for range in ranges {
        assert!(
            draft
                .body
                .grapheme_indices(true)
                .any(|(i, _)| i == range.start)
        );
        assert!(width(&draft.body[range], 15) <= 45);
    }
}
