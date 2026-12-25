//! The open conversation's messages as rows of the channel's transcript. The
//! web draws both with one `Transcript`, and so does this client: a [`Row`]
//! draws, measures and reads itself without knowing which it belongs to.
//!
//! What a press does is not shared. A private message is known by a
//! [`PrivateId`], which only this file makes and nothing that works on a
//! channel takes, and its row carries neither the id nor the message in the
//! fields a channel's operation reads them from.
use super::beside::Place;
use super::home::List;
use super::notices::{self, Stands, Strip};
use super::panel::person_of;
use super::*;
use crate::chat_ops::ClipPart;
use crate::inline::stops::Stop;
use crate::reading::{AT_BOTTOM, OLDER_MARGIN};
use crate::shell::Bar;
use crate::transcript::{Front, Origin, Spot};
use std::collections::HashMap;
use stellarr_client::chat_ops::Attachment;
use stellarr_client::social::{PICTURE, SEALED};

/// A private message, as its row and what is pressed on it know it. The
/// conversation's beginning, which is no message, has the empty one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct PrivateId(String);
impl PrivateId {
    pub(crate) fn text(&self) -> &str {
        &self.0
    }
}

/// What a conversation's row is besides its words.
pub(crate) struct Private {
    id: PrivateId,
    /// The bot of the conversation wrote it.
    pub(crate) bot: bool,
    /// The files under the message. One of an encrypted message has what
    /// stands for an address instead of one.
    pub(crate) files: Vec<Attachment>,
    /// How tall the notice is that stands here instead of a message.
    pub(crate) notice: Option<Tall>,
    /// The room over the row: the end of the block before it, or what lies
    /// over the first one.
    pub(crate) lead: u32,
    /// The room under the last row.
    pub(crate) tail: u32,
}
impl Private {
    pub(crate) fn id(&self) -> &PrivateId {
        &self.id
    }
}

/// What of a message a press is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowPart {
    /// A link, a hidden word or a block of code in its text, for the pointer.
    Text,
    /// Where the keyboard stops in the text: a link, a covered spoiler, a
    /// block of code and its buttons.
    Word(Stop),
    Picture(usize),
    /// The card of an encrypted picture, which opens it.
    Open(usize),
    /// The button that saves a file.
    Fetch(usize),
    /// A part of a sound's or a video's player.
    Clip(usize, ClipPart),
    /// A part of the card of a message that is a GIF.
    Card(usize),
    /// Whose it is, by the name, or by the face.
    Author(bool),
    /// The dots on a phone, which open the sheet of what it offers.
    More,
    /// "Zamknij" of the notice, by its number, that no answer came.
    Note(usize),
}
impl RowPart {
    /// The keyboard stops here.
    pub(super) fn stop(self) -> bool {
        self != Self::Text
    }
    /// A press there may select words instead.
    pub(super) fn words(self) -> bool {
        matches!(self, Self::Text | Self::Word(_))
    }
    /// Only the keyboard has it: the words in code are the pointer's.
    pub(super) fn keys_alone(self) -> bool {
        matches!(self, Self::Word(Stop::View(_)))
    }
}

/// Where the rows stand and how they are set.
#[derive(Clone, PartialEq)]
struct Laid {
    view: Rect,
    /// The scrollbar's width while the rows overflow, else 0.
    bar: u32,
    pad: i32,
    column: u32,
    style: Type,
    /// Beside the conversation's call rather than in the room.
    beside: bool,
}
impl Laid {
    /// The same rows at the same heights, wherever they stand.
    fn fits(&self, other: &Self) -> bool {
        (self.view.width, self.bar, self.pad, self.column)
            == (other.view.width, other.bar, other.pad, other.column)
            && (self.style, self.beside) == (other.style, other.beside)
    }
    /// `.transcript`'s padding over the first row.
    fn top(&self) -> u32 {
        if self.beside || self.style.narrow {
            16
        } else {
            24
        }
    }
    fn strip(&self) -> Strip {
        Strip {
            x: self.view.x,
            width: self.view.width as i32 - self.bar as i32,
            inset: if self.style.narrow { 16 } else { 20 },
            beside: self.beside,
            button: if self.style.coarse { 44 } else { 32 },
        }
    }
}
/// `.transcript`'s padding under the last row.
const FOOT: u32 = 8;

/// What the rows are made from besides the messages.
#[derive(Clone, PartialEq)]
struct Facts {
    room: String,
    /// Unlocked, read only, without a backup, with older pages to come.
    state: [bool; 4],
    encryption: Option<stellarr_client::social::Encryption>,
    bot: Option<stellarr_client::social::Bot>,
    dismissed: usize,
    locale: language::Locale,
}

impl Facts {
    /// Encrypted messages are open here.
    fn readable(&self) -> bool {
        self.state[0] || self.state[1]
    }
}

/// The page before the oldest message, as `useOlderHistory` asks for it.
#[derive(Default)]
struct Older {
    /// The cursor of the page on its way.
    loading: Option<String>,
    /// The oldest message when a page was last asked for. The same one is
    /// not asked from again until the top margin is entered anew.
    asked: Option<String>,
    near: bool,
}

pub(super) struct Talk {
    rows: Vec<Row>,
    timeline: Timeline,
    laid: Option<Laid>,
    facts: Option<Facts>,
    /// The messages changed since the rows were made.
    stale: bool,
    /// The newest message is wanted, wherever the reader was.
    end: bool,
    /// The newest message when the reader left the end; anything after it
    /// arrived below them (`useArrivals`).
    left_at: Option<String>,
    older: Older,
}
impl Default for Talk {
    fn default() -> Self {
        Self {
            rows: vec![],
            timeline: Timeline::new(&[], 0),
            laid: None,
            facts: None,
            stale: false,
            end: false,
            left_at: None,
            older: Older::default(),
        }
    }
}
/// The rows hold decrypted words of their own, which go with them.
impl Drop for Talk {
    fn drop(&mut self) {
        self.rows.iter_mut().for_each(Row::wipe);
    }
}
/// Where a row stood, to put it there again.
struct Mark {
    id: PrivateId,
    top: i64,
    bottom: i64,
}
impl Talk {
    fn id(&self, i: usize) -> Option<&PrivateId> {
        Some(&self.rows.get(i)?.private()?.id)
    }
    pub(super) fn place(&self, id: &PrivateId) -> Option<usize> {
        (0..self.rows.len()).find(|&i| self.id(i) == Some(id))
    }
    /// Pixels of history below the view.
    fn below(&self) -> i64 {
        (self.timeline.max_offset() - self.timeline.offset()) as i64
    }
    fn overflows(&self) -> bool {
        self.timeline.max_offset() > 0
    }
    fn at_end(&self) -> bool {
        self.end || self.below() <= AT_BOTTOM
    }
    fn marks(&self) -> Vec<Mark> {
        let t = &self.timeline;
        let mark = |i| {
            Some(Mark {
                id: self.id(i)?.clone(),
                top: t.row_y(i),
                bottom: t.row_y(i + 1),
            })
        };
        t.visible().filter_map(mark).collect()
    }
    /// Puts the first row that is still here back where it stood: by its
    /// lower edge, so that its words stay when an older page takes the room
    /// over it, or by what of it was out of sight where lines wrap anew.
    fn restore(&mut self, marks: &[Mark], below: i64, wraps: bool) {
        let found = marks.iter().find_map(|m| Some((self.place(&m.id)?, m)));
        let t = &mut self.timeline;
        match found {
            Some((i, mark)) if wraps => {
                let most = i64::from(t.height(i)) - 1;
                t.scroll_by(t.row_y(i) + (-mark.top).clamp(0, most));
            }
            Some((i, mark)) => t.scroll_by(t.row_y(i + 1) - mark.bottom),
            None => t.scroll_by(-below),
        }
    }
}

/// The files under `message`. Those of an opened one have no address.
fn files(message: &Message) -> Vec<Attachment> {
    message
        .plain_files()
        .chain(message.private_files())
        .collect()
}

impl Panel {
    /// The conversation shows its newest message from now on.
    pub(super) fn show_newest(&mut self) {
        self.talk.end = true;
        self.talk.left_at = None;
    }
    /// What the rows were made from changed.
    pub(crate) fn talk_changed(&mut self) {
        self.talk.stale = true;
    }
    pub(super) fn talk_at_end(&self) -> bool {
        self.talk.at_end()
    }
    /// Something arrived below a reader up in the history.
    pub(super) fn talk_missed(&self) -> bool {
        !self.talk.at_end()
            && self
                .conversation
                .as_ref()
                .and_then(|(_, page)| page.messages.last())
                .is_some_and(|m| self.talk.left_at.as_deref() != Some(m.id.as_str()))
    }
    /// The rows on screen and their places, for the pictures they hold.
    pub(crate) fn talk_rows(&self) -> Option<(&[Row], &Timeline)> {
        let talk = &self.talk;
        talk.laid.as_ref()?;
        Some((&talk.rows, &talk.timeline))
    }
    /// What pictures turned out to be, by row and file.
    pub(crate) fn measured(&mut self, found: Vec<(usize, String, crate::chat_ops::parts::Shape)>) {
        let talk = &mut self.talk;
        let Some(laid) = &talk.laid else { return };
        for (i, id, shape) in found {
            if talk.rows[i].measure(&id, shape) {
                let height = talk.rows[i].height(laid.column, laid.style);
                talk.timeline.set_height(i, height);
            }
        }
    }
    /// The open conversation.
    pub(crate) fn talk_id(&self) -> Option<&str> {
        let (id, _) = self.conversation.as_ref()?;
        Some(id)
    }
    /// The press on the rows selected words and opens nothing.
    pub(crate) fn let_go(&mut self) {
        if let Some(Button::Row(_, part)) = &self.pressed
            && part.words()
        {
            self.pressed = None;
        }
    }
    /// The conversation's row `i`.
    pub(crate) fn talk_row(&mut self, i: usize) -> Option<&mut Row> {
        self.talk.rows.get_mut(i)
    }
    /// Fits row `i` to words that got taller or shorter.
    pub(crate) fn refit_row(&mut self, i: usize) {
        let talk = &mut self.talk;
        if let (Some(laid), Some(row)) = (&talk.laid, talk.rows.get(i)) {
            let height = row.height(laid.column, laid.style);
            talk.timeline.set_height(i, height);
        }
    }
    /// Reads the words of the messages `which` picks anew.
    pub(crate) fn read_again(&mut self, by: inline::Reading, which: impl Fn(&Row) -> bool) {
        for i in 0..self.talk.rows.len() {
            let row = &mut self.talk.rows[i];
            if row.notice().is_none() && which(row) {
                row.read_again(by);
                self.refit_row(i);
            }
        }
    }
    /// The message `id` stands for, while the open page holds it.
    pub(super) fn private_message(&self, id: &PrivateId) -> Option<&Message> {
        let (_, page) = self.conversation.as_ref()?;
        page.messages.iter().find(|m| m.id == id.0)
    }
    /// File `n` under the message `id`, as its row has it.
    pub(super) fn private_file(&self, id: &PrivateId, n: usize) -> Option<&Attachment> {
        self.talk.rows[self.talk.place(id)?].files().get(n)
    }
    /// Saving file `n` of the message, or opening it when `show`.
    pub(super) fn file_op(&self, id: &PrivateId, n: usize, show: bool) -> Option<Op> {
        let message = self.private_message(id)?;
        if message.encrypted.is_none() {
            return (message.plain_files().nth(n)).map(|f| Op::SaveFile(Box::new(f)));
        }
        let wanted = message.private_files().nth(n)?.id;
        let wanted = wanted.strip_prefix(SEALED)?;
        let mut ops: Box<dyn Iterator<Item = (&str, Op)>> = if show {
            Box::new(message.private_previews())
        } else {
            Box::new(message.downloads())
        };
        ops.find_map(|(_, op)| match &op {
            Op::Download(.., file) | Op::Preview(.., file) if file == wanted => Some(op),
            _ => None,
        })
    }
    /// An older page landed, or could not be read. One asked for before the
    /// history was read anew goes to nobody.
    pub(super) fn older_landed(&mut self, id: &str, cursor: &str, older: Option<Page>) {
        let loading = &mut self.talk.older.loading;
        if loading.as_deref() == Some(cursor) {
            *loading = None;
        }
        if let Some(mut older) = older
            && let Some((open, page)) = &mut self.conversation
            && open == id
            && page.next_cursor.as_deref() == Some(cursor)
        {
            older.messages.append(&mut page.messages);
            *page = older;
            self.talk.stale = true;
        }
    }
    fn facts(&self) -> Option<Facts> {
        let (room, page) = self.conversation.as_ref()?;
        Some(Facts {
            room: room.clone(),
            state: [
                self.unlocked,
                self.history,
                self.gone,
                page.next_cursor.is_some(),
            ],
            encryption: self.current().and_then(|c| c.encryption.clone()),
            bot: self.bot().cloned(),
            dismissed: self.friends.dismissed.len(),
            locale: language::current(),
        })
    }
}

impl ChatScene {
    /// The open conversation's rows, while they are on screen.
    pub(crate) fn private_front(&self) -> Option<Front<'_>> {
        let p = &self.social;
        let laid = p.talk.laid.as_ref().filter(|_| p.open)?;
        Some(Front {
            messages: &p.talk.rows,
            timeline: &p.talk.timeline,
            view: laid.view,
            bar: laid.bar,
            pad: laid.pad,
            column: laid.column,
            end: laid.view.x + laid.view.width as i32 - laid.bar as i32,
            style: laid.style,
            origin: Origin::Private,
        })
    }
    /// Whether the pointer and the keyboard are on part `c` of a
    /// conversation's row.
    pub(crate) fn on_private_row(&self, c: Control) -> (bool, bool) {
        let (i, part) = match c {
            Control::Picture(i, n) => (i, RowPart::Picture(n)),
            Control::Fetch(i, n) => (i, RowPart::Fetch(n)),
            Control::Clip(i, n, part) => (i, RowPart::Clip(n, part)),
            Control::Preview(i, k) => (i, RowPart::Card(k)),
            Control::More(i) => (i, RowPart::More),
            Control::Unanswered(i, seq) => (i, RowPart::Note(seq)),
            _ => return (false, false),
        };
        let p = &self.social;
        let Some(id) = p.talk.id(i) else {
            return (false, false);
        };
        let on =
            |b: &Option<Button>| matches!(b, Some(Button::Row(of, at)) if of == id && *at == part);
        (on(&p.hover), self.keyed(on(&p.home.focus)))
    }
    /// The control of a file that has the keyboard, or that the pointer is
    /// on.
    pub(crate) fn private_control(&self) -> Option<Control> {
        let p = &self.social;
        let keyed = p.home.focus.as_ref().filter(|_| self.keyboard_led());
        let Button::Row(id, part) = keyed.or(p.hover.as_ref())? else {
            return None;
        };
        let i = p.talk.place(id)?;
        match *part {
            RowPart::Fetch(n) => Some(Control::Fetch(i, n)),
            RowPart::Clip(n, part) => Some(Control::Clip(i, n, part)),
            _ => None,
        }
    }
    /// Saves file `n` of the message.
    pub(crate) fn save_private_file(&mut self, id: &PrivateId, n: usize) {
        if let Some(op) = self.social.file_op(id, n, false) {
            self.save_private(op);
        }
    }
    /// The row of message `id` and its place, while the message itself is
    /// there to read and no notice stands for it.
    pub(crate) fn private_said(&self, id: &PrivateId) -> Option<(usize, &Row)> {
        let i = self.social.talk.place(id)?;
        let row = &self.private_front()?.messages[i];
        row.notice().is_none().then_some((i, row))
    }
    /// Gives the keyboard to the dots of message `id`.
    pub(crate) fn focus_private_more(&mut self, id: PrivateId) {
        let said = self.private_said(&id);
        if said.is_some_and(|(_, row)| self.has_dots(row)) {
            self.focus_on(Button::Row(id, RowPart::More));
        }
    }
    /// Gives the keyboard to a part of the player at file `n`.
    pub(crate) fn focus_private_clip(&mut self, id: &PrivateId, n: usize, part: ClipPart) {
        self.focus_on(Button::Row(id.clone(), RowPart::Clip(n, part)));
    }
    /// The pointer and the keys on a message's player, as a channel's row
    /// takes them. True when it was theirs.
    pub(super) fn talk_clip_event(&mut self, event: &Event) -> bool {
        let held = match event {
            Event::Move(..) | Event::Up if self.clip_dragged() => return self.clip_event(event),
            Event::Down => &self.social.hover,
            Event::Key(_) => &self.social.home.focus,
            _ => return false,
        };
        let Some(button) = held.clone() else {
            return false;
        };
        let Button::Row(id, RowPart::Clip(n, part)) = &button else {
            return false;
        };
        let talk = &self.social.talk;
        let row = talk.place(id).map(|i| &talk.rows[i]);
        let Some(of) = row.and_then(|row| row.carried(*n)) else {
            return false;
        };
        if let Event::Key(key) = event {
            return self.clip_key(&of, *part, *key);
        }
        let mut controls = self.social_buttons().into_iter();
        let Some((_, track, _)) = controls.find(|(b, ..)| *b == button) else {
            return false;
        };
        if !self.clip_grab(&of, *part, track) {
            return false;
        }
        self.social.pressed = None;
        self.focus_on(button);
        true
    }
    /// Where the conversation's rows go now, if they are on screen at all.
    fn talk_laid(&self, bar: bool) -> Option<Laid> {
        let p = &self.social;
        if !p.open || p.conversation.is_none() {
            return None;
        }
        let place = self.talk_place();
        let beside = match place {
            Place::Away => return None,
            Place::Room => false,
            Place::Column | Place::Drawer => true,
        };
        let phone = self.phone();
        let (x, end) = match self.chat_rect().filter(|_| beside) {
            Some(r) => {
                let x = r.x + self.chat_edge();
                (x, x + r.width as i32)
            }
            None => self.room_span(),
        };
        let area = self.social_area();
        // The field with the files over it, and the note in its place, start
        // 15 px under the area; the web's composer keeps 4 px of its own
        // over them, 2 on a phone.
        let bottom = if self.row_shown() {
            area.bottom + if phone { 13 } else { 11 }
        } else {
            area.bottom + 15
        };
        // The line that says that a bot writes stands between them.
        let bottom = bottom - p.writes().map_or(0, |typing| typing.height() as i32);
        // Why a call was refused stands over the rows and pushes them down.
        let refused = self.refusal_layout().filter(|_| !beside);
        let top = match refused {
            Some((card, _)) => card.y + card.height as i32,
            None if beside && phone => 56,
            None => room::HEAD,
        };
        let mut style = self.appearance.style;
        if beside {
            // `.dm-chat-body`: the web's tighter lines.
            style.block = 4;
            style.gap = 0;
            style = style.led();
        }
        let pad = if beside || phone { 16 } else { 20 };
        let view = Rect::new(
            x,
            top,
            (end - x).max(0) as u32,
            (bottom - top).max(0) as u32,
        );
        let bar = if bar { shell::BAR } else { 0 };
        // The phone's dots keep their room beside a call too.
        let dots = 34 * u32::from(self.geometry.compact_actions);
        let column = view
            .width
            .saturating_sub(bar + 52 + 2 * pad as u32 + dots)
            .min(72 * width("0", 15));
        Some(Laid {
            view,
            bar,
            pad,
            column,
            style,
            beside,
        })
    }
    /// Brings the rows up to the conversation as it is now. A reader at the
    /// end stays there; one further up keeps what they read where it is.
    pub(crate) fn settle_talk(&mut self) {
        // The window's own measures wait while the stage's window has the
        // scene.
        if self.in_popout() {
            return;
        }
        // A history mostly overflows, so a new one is measured for that.
        let bar = self.social.talk.laid.as_ref().is_none_or(|l| l.bar > 0);
        self.settle_rows(bar);
        let on = self.social.talk.overflows();
        if self.social.talk.laid.is_none() || on == bar {
            return;
        }
        self.settle_rows(on);
        // A picture is taller in the wider column. The browser keeps the
        // bar of what overflows without it.
        if !on && self.social.talk.overflows() {
            self.settle_rows(true);
        }
    }
    /// The same with or without the scrollbar beside the rows.
    fn settle_rows(&mut self, bar: bool) {
        let laid = self.talk_laid(bar);
        let facts = self.social.facts();
        let (Some(laid), Some(facts)) = (laid, facts) else {
            // The web drops the messages with their view and opens them
            // again at the end.
            if self.social.talk.laid.is_some() {
                self.social.talk = Talk::default();
                self.forget_sealed();
                self.leave_gifs();
            }
            return;
        };
        let talk = &mut self.social.talk;
        let fits = talk.laid.as_ref().is_some_and(|l| l.fits(&laid));
        if talk.stale || !fits || talk.facts.as_ref() != Some(&facts) {
            self.fill_talk(laid, facts);
        } else {
            let height = laid.view.height;
            if talk.laid.as_ref().is_some_and(|l| l.view.height != height) {
                talk.timeline.set_viewport_height(height);
            }
            talk.laid = Some(laid);
            if std::mem::take(&mut talk.end) {
                talk.timeline.scroll_to_end();
            }
        }
    }
    /// Settles the rows and asks for older ones the reader is near to.
    pub(crate) fn follow_talk(&mut self) {
        self.settle_talk();
        self.reach_older(false);
    }
    fn fill_talk(&mut self, laid: Laid, facts: Facts) {
        let mut talk = std::mem::take(&mut self.social.talk);
        let same = talk.facts.as_ref().is_some_and(|f| f.room == facts.room);
        if !same {
            talk.older = Older::default();
            talk.left_at = None;
            self.leave_gifs();
        }
        // What was opened goes with the conversation and with its keys.
        if !same || !facts.readable() {
            self.forget_sealed();
        }
        let follows = !same || talk.at_end();
        let (marks, below) = (talk.marks(), talk.below());
        let wraps = talk.laid.as_ref().is_none_or(|l| !l.fits(&laid));
        // A caption is worded anew in another language.
        let worded = talk
            .facts
            .as_ref()
            .is_some_and(|f| f.locale == facts.locale);
        let heights: Vec<_> = (0..talk.rows.len())
            .map(|i| talk.timeline.tall(i))
            .collect();
        let mut old: HashMap<PrivateId, (Row, Option<Tall>)> = std::mem::take(&mut talk.rows)
            .into_iter()
            .zip(heights)
            .filter_map(|(row, height)| {
                let id = row.private()?.id.clone();
                Some((id, (row, (!wraps).then_some(height))))
            })
            .collect();
        let made = self.private_rows(&laid, worded, &mut old);
        old.into_values().for_each(|(mut row, _)| row.wipe());
        let (rows, heights): (Vec<Row>, Vec<Tall>) = made.into_iter().unzip();
        talk.rows = rows;
        talk.timeline = Timeline::new(&heights, laid.view.height);
        if !follows {
            talk.restore(&marks, below, wraps);
        }
        talk.laid = Some(laid);
        talk.facts = Some(facts);
        talk.stale = false;
        talk.end = false;
        self.social.talk = talk;
    }
    /// The conversation's rows with their heights, oldest first. A row that
    /// says what it said before is taken from `old`, with its height while
    /// that still holds.
    fn private_rows(
        &self,
        laid: &Laid,
        worded: bool,
        old: &mut HashMap<PrivateId, (Row, Option<Tall>)>,
    ) -> Vec<(Row, Tall)> {
        let p = &self.social;
        let Some((page_id, page)) = &p.conversation else {
            return vec![];
        };
        // The intro opens a history read to its beginning.
        let begun = page.next_cursor.is_none();
        let intro = begun.then_some(None);
        let mut rows: Vec<(Row, Tall)> = Vec::with_capacity(page.messages.len() + 1);
        let mut day = String::new();
        // The message before, when the one after it may join its block.
        let mut before: Option<&Message> = None;
        for entry in intro.into_iter().chain((0..page.messages.len()).map(Some)) {
            let notice = match p.stands(page, entry, laid.strip()) {
                Stands::Nothing => continue,
                Stands::Notice(height) => Some(height),
                Stands::Message => None,
            };
            let message = entry.map(|i| &page.messages[i]);
            let starts = message.is_some_and(|m| notices::new_day(&mut day, m));
            let joins = !starts
                && notice.is_none()
                && before
                    .zip(message)
                    .is_some_and(|(b, m)| notices::same_block(b, m));
            let lead = if rows.is_empty() {
                laid.top()
            } else if before.is_some() && !joins {
                laid.style.block
            } else {
                0
            };
            before = message.filter(|_| notice.is_none());
            let id = PrivateId(message.map_or_else(String::new, |m| m.id.clone()));
            let by_bot = before.is_some_and(|m| p.by_bot(m));
            let notes = self.private_notes(page_id, &id);
            let (mut row, mut kept) = match (old.remove(&id), before) {
                (Some((row, kept)), Some(m)) if says(&row, m, by_bot) => (row, kept),
                (Some((row, kept)), None) if row.notice().is_some() => (row, kept),
                (other, _) => {
                    let mut row = self.private_row(id, message, before.is_some(), by_bot);
                    if let Some((mut other, _)) = other {
                        row.keep_opened(&other);
                        other.wipe();
                    }
                    (row, None)
                }
            };
            if row.unanswered != notes {
                row.unanswered = notes;
                kept = None;
            }
            rows.push(place(
                row,
                kept,
                laid,
                worded,
                (starts, joins, lead, notice),
                rows.is_empty() && !begun,
            ));
        }
        if let Some((row, height)) = rows.last_mut()
            && let Some(private) = row.remote.as_mut().and_then(|m| m.private.as_mut())
        {
            private.tail = FOOT + before.map_or(0, |_| laid.style.block);
            *height = height.grown(private.tail as i32);
        }
        rows
    }
    /// One row, not placed yet. `words` tells a message from a notice, whose
    /// words are its own.
    fn private_row(&self, id: PrivateId, message: Option<&Message>, words: bool, bot: bool) -> Row {
        let author = message.map(|m| &m.author);
        let said = message.filter(|_| words).map_or("", |m| &m.content);
        let by = inline::Reading {
            gifs: &self.gifs,
            emoji: &self.images.emoji,
            people: &self.people,
            bots: None,
            translations: &self.translations,
        };
        let mut row = Row::channel(
            crate::Message {
                raw: None,
                id: "",
                name: author.map_or("", |a| &a.display_name),
                created_at: message.map_or("", |m| &m.created_at),
                content: "",
                edited: false,
                own: author.is_some_and(|a| a.id == self.shell.me_id),
                author_id: author.map_or("", |a| &a.id),
                reply: None,
                likes: 0,
                liked: false,
            },
            by,
        );
        row.body = said.into();
        row.rich = inline::Rich::private(said, by, bot);
        if let Some(meta) = &mut row.remote {
            meta.private = Some(Box::new(Private {
                id,
                bot,
                files: message.filter(|_| words).map_or_else(Vec::new, files),
                notice: None,
                lead: 0,
                tail: 0,
            }));
        }
        row.translate(by);
        row
    }
    /// The GIFs' provider came or went, or was switched.
    pub(crate) fn refresh_private_gifs(&mut self) {
        let by = inline::Reading {
            gifs: &self.gifs,
            emoji: &self.images.emoji,
            people: &self.people,
            bots: None,
            translations: &self.translations,
        };
        let page = |row: &Row| row.body.trim_start().starts_with("https://");
        self.social.read_again(by, page);
    }

    /// Scrolls the conversation; positive deltas go toward newer messages.
    pub(crate) fn scroll_talk(&mut self, delta: i64) {
        let p = &mut self.social;
        let followed = p.talk.at_end();
        p.talk.end = false;
        p.talk.timeline.scroll_by(delta);
        if followed && !p.talk.at_end() {
            let last = p.conversation.as_ref().and_then(|(_, p)| p.messages.last());
            p.talk.left_at = last.map(|m| m.id.clone());
        }
        p.hover = None;
        self.reach_older(true);
    }
    /// The keys that scroll, by a channel's rule: Page Up and Page Down are
    /// always the messages', the others while no field has the keyboard.
    pub(super) fn talk_scroll_key(&mut self, event: &Event, now: u64) -> bool {
        let &Event::Key(key) = event else {
            return false;
        };
        let p = &self.social;
        let paging = matches!(key, Key::PageUp | Key::PageDown);
        let elsewhere = p.home.find || self.field_has_keys() && !paging;
        if elsewhere || p.conversation.is_none() || !self.talk_shown() || !self.talk_reachable() {
            return false;
        }
        let view = p.talk.laid.as_ref().map(|laid| laid.view.height);
        let Some(by) = view.and_then(|view| crate::smooth::key_step(key, view)) else {
            return false;
        };
        self.key_scroll_talk(by, now);
        true
    }
    /// How far the messages are scrolled, and how far they can be.
    pub(crate) fn talk_way(&self) -> (f64, f64) {
        let t = &self.social.talk.timeline;
        (t.offset() as f64, t.max_offset() as f64)
    }
    /// Asks on entering the top margin, and again after a page lands while
    /// the top is still near.
    fn reach_older(&mut self, scrolled: bool) {
        let talk = &mut self.social.talk;
        if talk.laid.as_ref().is_none_or(|l| l.view.height == 0) {
            return;
        }
        let near = talk.timeline.offset() <= OLDER_MARGIN;
        let older = &mut talk.older;
        if scrolled && near && !older.near {
            older.asked = None;
        }
        older.near = near;
        if near {
            self.ask_older_page(false);
        }
    }
    /// Asks for the page before the oldest message; `explicit` is the
    /// button, which may ask again from the same one.
    pub(super) fn ask_older_page(&mut self, explicit: bool) {
        let p = &self.social;
        let Some((id, page)) = &p.conversation else {
            return;
        };
        let Some(cursor) = &page.next_cursor else {
            return;
        };
        let oldest = page.messages.first().map(|m| m.id.clone());
        let older = &p.talk.older;
        // An unlock on its way reads the history anew.
        if older.loading.is_some()
            || p.kept.is_some()
            || !explicit && older.asked.is_some() && older.asked == oldest
        {
            return;
        }
        let cursor = cursor.clone();
        if self.quietly(Op::Read(id.clone(), Some(cursor.clone()))) {
            let older = &mut self.social.talk.older;
            (older.loading, older.asked) = (Some(cursor), oldest);
        }
    }
    pub(super) fn older_page_loading(&self) -> bool {
        self.social.talk.older.loading.is_some()
    }
    /// The older-history button over the first row, wherever that is now.
    fn older_place(&self) -> Option<Rect> {
        let laid = self.social.talk.laid.as_ref()?;
        let (_, page) = self.social.conversation.as_ref()?;
        page.next_cursor.as_ref()?;
        let front = self.private_front().filter(|f| !f.messages.is_empty())?;
        let top = front.row_top(0) + laid.top() as i32;
        let busy = self.older_page_loading();
        Some(crate::transcript::older_button(front.strip(), top, busy))
    }
    /// The scrollbar beside the rows, while they overflow.
    pub(super) fn talk_bar(&self) -> Option<Bar> {
        let front = self.private_front().filter(|f| f.bar > 0)?;
        let px = |y: u64| i32::try_from(y).unwrap_or(i32::MAX);
        Some(Bar {
            view: front.view,
            tall: px(front.timeline.full_height()),
            at: px(front.timeline.offset()),
        })
    }
    /// Takes the rows to `at`, as their scrollbar says.
    pub(super) fn scroll_talk_to(&mut self, at: i32) {
        let from = self.social.talk.timeline.offset() as i64;
        self.scroll_talk(i64::from(at) - from);
    }
    /// What stands over the rows: their scrollbar, the older-history button
    /// and the outline of the part the keyboard is on.
    pub(crate) fn paint_private_over(&self, s: &mut Surface) {
        self.paint_side_bar(s, List::Talk);
        let p = &self.social;
        let on = |b: &Option<Button>| *b == Some(Button::Older);
        if let Some(r) = self.older_place() {
            let held = (on(&p.hover), self.keyed(on(&p.home.focus)));
            self.paint_older_button(s, r, self.older_page_loading(), held);
        }
        let Some(Button::Row(id, part)) = &p.home.focus else {
            return;
        };
        if let Some(i) = p.talk.place(id)
            && self.keyed(true)
        {
            let place = |n: usize| self.placed_files(i).nth(n).map(|(_, r)| (r, 9));
            let ring = match *part {
                RowPart::Picture(n) | RowPart::Open(n) => place(n),
                RowPart::Author(face) => {
                    let places = self.private_front().and_then(|f| f.author(i));
                    places.map(|p| if face { (p[0], 20) } else { (p[1], 4) })
                }
                // Words are ringed line by line.
                RowPart::Word(stop) => {
                    self.ring_word_boxes(s, stop, self.talk_words(i));
                    None
                }
                // Cards and players draw those of their own parts.
                RowPart::Fetch(_)
                | RowPart::Clip(..)
                | RowPart::Card(_)
                | RowPart::More
                | RowPart::Note(_)
                | RowPart::Text => None,
            };
            if let Some((r, radius)) = ring {
                self.rail_ring(s, r, radius, 0, false);
            }
        }
    }
    /// Nothing takes the conversation's messages out of reach. What only
    /// lies over some of them is `under_writing`'s.
    pub(crate) fn talk_reachable(&self) -> bool {
        let p = &self.social;
        !self.rail_only() && !self.talk_covered() && p.security.is_none() && p.later.menu.is_none()
    }
    /// The message the notice in row `i` stands for, its strip and its top.
    pub(super) fn notice_place(&self, i: usize) -> Option<(&str, Strip, i32)> {
        let laid = self.social.talk.laid.as_ref()?;
        let front = self.private_front()?;
        let row = &front.messages[i];
        row.notice()?;
        let top = front.row_y(i) + row.day_inset(laid.style) as i32;
        Some((self.social.talk.id(i)?.text(), laid.strip(), top))
    }
    /// The conversation's row at `(x, y)`.
    pub(crate) fn private_row_at(&self, x: i32, y: i32) -> Option<usize> {
        let front = self.private_front()?;
        if !front.view.contains(x, y) || !self.talk_reachable() || self.under_writing(x, y) {
            return None;
        }
        front.row_at(y)
    }
    /// The messages washed as `:focus-within` and `:hover` wash them.
    pub(crate) fn washed_private(&self) -> [Option<usize>; 2] {
        let held = match &self.social.home.focus {
            Some(Button::Row(id, _)) if self.talk_reachable() => self.social.talk.place(id),
            _ => None,
        };
        [held, self.pointed_private().filter(|&i| Some(i) != held)]
    }
    /// The message whose `.msg-entry` the pointer is on.
    fn pointed_private(&self) -> Option<usize> {
        let (x, y) = self.pointer?;
        let i = self.private_row_at(x, y)?;
        let front = self.private_front()?;
        let message = front.messages[i].notice().is_none();
        (message && front.entry_rect(i).contains(x, y)).then_some(i)
    }
    /// The part of a conversation's row under the pointer.
    pub(crate) fn private_row_spot(&self) -> Option<Spot> {
        if let Some(i) = self.pointed_private() {
            return Some(Spot::Entry(i));
        }
        match &self.social.hover {
            Some(Button::Row(id, RowPart::Author(false))) => {
                self.social.talk.place(id).map(Spot::Name)
            }
            _ => None,
        }
    }
    /// The stop in a message's words that has the keyboard, by its row.
    pub(crate) fn talk_word_focused(&self) -> Option<(usize, Stop)> {
        match &self.social.home.focus {
            Some(Button::Row(id, RowPart::Word(stop))) => {
                Some((self.social.talk.place(id)?, *stop))
            }
            _ => None,
        }
    }
    /// The stops in the words of row `i`, where they stand in the window.
    fn talk_words(&self, i: usize) -> Vec<(Stop, Vec<Rect>)> {
        let Some(front) = self.private_front() else {
            return vec![];
        };
        let held = self.talk_word_focused().filter(|&(at, _)| at == i);
        front.word_stops(i, held.map(|(_, stop)| stop))
    }
    /// A stop in the words of a message, for a reader of the screen: its
    /// row and what the list it opened stands on.
    pub(super) fn talk_word(&self, id: &PrivateId, stop: Stop) -> Option<(&Row, Option<&str>)> {
        let i = self.social.talk.place(id)?;
        let lit = self.lit_language(select::List::Private, i, stop);
        Some((&self.social.talk.rows[i], lit))
    }
    /// What the pointer and the keyboard reach among the rows on screen.
    /// The words under the pointer come last: the keyboard has its own
    /// stops in them.
    pub(super) fn row_controls(&self, controls: &mut Vec<(Button, Rect, &'static str)>) {
        let Some(front) = self.private_front() else {
            return;
        };
        let older = self.older_place().and_then(|r| r.intersection(front.view));
        if let Some(r) = older {
            let words = crate::transcript::older_words(self.older_page_loading());
            controls.push((Button::Older, r, words));
        }
        for i in front.timeline.visible() {
            let row = &front.messages[i];
            let Some(private) = row.private() else {
                continue;
            };
            if private.notice.is_some() {
                for (b, r, t) in self.notice_controls(i) {
                    if let Some(r) = r.intersection(front.view) {
                        controls.push((b, r, t));
                    }
                }
                continue;
            }
            let mut push = |part, r: Rect| {
                if let Some(r) = r.intersection(front.view) {
                    controls.push((Button::Row(private.id.clone(), part), r, ""));
                }
            };
            if let Some([face, name]) = front.author(i) {
                push(RowPart::Author(true), face);
                push(RowPart::Author(false), name);
            }
            // Short messages stand closer than the dots are tall: each one's
            // take the pointer over their own row, as in a channel.
            let (top, end) = (front.row_y(i), front.row_end(i));
            let own = Rect::new(
                front.view.x,
                top,
                front.view.width,
                (end - top).max(0) as u32,
            );
            if self.has_dots(row)
                && let Some(r) = front.dots(i).intersection(own)
            {
                push(RowPart::More, r);
            }
            for (stop, boxes) in self.talk_words(i) {
                if let Some(r) = boxes.iter().find_map(|r| r.intersection(front.view)) {
                    push(RowPart::Word(stop), r);
                }
            }
            for (c, r) in self.file_buttons(i) {
                if let Control::Fetch(_, n) = c {
                    push(RowPart::Fetch(n), r);
                }
            }
            for (c, r) in self.clip_controls(i) {
                if let Control::Clip(_, n, part) = c {
                    push(RowPart::Clip(n, part), self.clip_reach(part, r));
                }
            }
            for (c, r) in self.preview_rects(i) {
                if let Control::Preview(_, k) = c
                    && !self.preview_rests(c)
                {
                    push(RowPart::Card(k), r);
                }
            }
            for (c, r) in self.note_stops(&front, i) {
                if let Control::Unanswered(_, seq) = c {
                    push(RowPart::Note(seq), r);
                }
            }
            for (n, r) in self.placed_files(i) {
                use crate::chat_ops::parts::{Stands, is_picture};
                let f = &private.files[n];
                match row.stands(f) {
                    Stands::Picture => push(RowPart::Picture(n), r),
                    // One too large to open is only saved.
                    Stands::Card if is_picture(f) && f.size <= PICTURE => push(RowPart::Open(n), r),
                    _ => {}
                }
            }
        }
        if let Some(at) = self.pointer
            && let Some(i) = self.private_row_at(at.0, at.1)
            && front.text_hit(i, at).is_some()
            && let Some(private) = front.messages[i].private()
        {
            let here = Rect::new(at.0, at.1, 1, 1);
            controls.push((Button::Row(private.id.clone(), RowPart::Text), here, ""));
        }
    }
    /// A press on part of a message. What it asks the server for is handed
    /// back, to wait its turn as every other press of the conversation does.
    pub(super) fn press_row(&mut self, id: &PrivateId, part: RowPart) -> Option<Op> {
        let i = self.social.talk.place(id)?;
        match part {
            RowPart::Text => {
                let at = self.pointer?;
                let hit = self.private_front()?.text_hit(i, at)?;
                self.follow_text(select::List::Private, i, hit);
            }
            RowPart::Word(stop) => {
                let hit = self.social.talk.rows[i].word_press(stop)?;
                self.follow_text(select::List::Private, i, hit);
            }
            RowPart::Author(_) => {
                let author = &self.social.private_message(id)?.author;
                // The lists know the person as they are now.
                let person = person_of(self.social.user(&author.id).unwrap_or(author));
                let bot = self.social.by_bot(self.social.private_message(id)?);
                self.social.card_on = Some((Button::Row(id.clone(), part), 0));
                self.social.hover = None;
                if bot {
                    let (author, name) = (person.id, person.display_name);
                    self.open_bot(author, name, roster::Anchor::Social);
                } else {
                    self.show_person(person, roster::Anchor::Social);
                }
            }
            RowPart::Note(seq) => {
                (self.social.hover, self.social.home.focus) = (None, None);
                self.unanswered_activate(seq);
            }
            RowPart::More => self.open_private_more(id.clone()),
            RowPart::Fetch(n) => self.save_private_file(id, n),
            RowPart::Clip(n, part) => {
                let of = self.social.talk.rows[i].carried(n)?;
                self.clip_press(&of, part);
            }
            RowPart::Card(k) => {
                let press = self.card_press(&self.social.talk.rows[i], self.material(i), k);
                self.press_card(press, None);
            }
            RowPart::Open(n) => return self.social.file_op(id, n, true),
            RowPart::Picture(n) => {
                // The row has a smaller copy, and the file itself is opened
                // only now, as on the web.
                if self.social.private_message(id)?.encrypted.is_some() {
                    return self.social.file_op(id, n, true);
                }
                let source = |f: &Attachment| format!("/assets/{}", f.id);
                let pressed = self.social.private_message(id)?.plain_files().nth(n)?;
                let (_, page) = self.social.conversation.as_ref()?;
                let items = page
                    .messages
                    .iter()
                    .flat_map(Message::plain_files)
                    .filter(crate::chat_ops::parts::is_picture)
                    .map(|f| (source(&f), f.name))
                    .collect();
                self.gallery(items, &source(&pressed));
            }
        }
        None
    }
    /// What a reader hears of a part of a message.
    pub(super) fn row_part_name(&self, id: &PrivateId, part: RowPart) -> Option<String> {
        match part {
            RowPart::Fetch(n) => {
                self.fetch_name(&self.private_front()?, self.social.talk.place(id)?, n)
            }
            RowPart::Clip(n, part) => {
                Some(self.clip_words(self.social.private_file(id, n)?, part).0)
            }
            RowPart::Card(k) => {
                self.preview_name(&self.private_front()?, self.social.talk.place(id)?, k)
            }
            RowPart::Open(_) => {
                Some(tr!("Pokaż podgląd", "Show preview", "Vorschau anzeigen").into())
            }
            RowPart::Author(face) => {
                let name = &self.social.private_message(id)?.author.display_name;
                Some(if face {
                    tr_fmt!("Profil: {}", "Profile: {}", "Profil: {}", name)
                } else {
                    name.clone()
                })
            }
            RowPart::Word(stop) => self.talk_word(id, stop)?.0.word_name(stop),
            RowPart::More => Some(web!("message.actions").into()),
            RowPart::Note(_) => Some(web!("integration.command.dismiss").into()),
            RowPart::Picture(n) => {
                let i = self.social.talk.place(id)?;
                let file = self.social.talk.rows[i].files().get(n)?;
                Some(file.name.clone())
            }
            RowPart::Text => None,
        }
    }
}

/// `row` still says what `message` does, which is the `bot`'s or a person's.
fn says(row: &Row, message: &Message, bot: bool) -> bool {
    let had = row.private().filter(|p| p.bot == bot);
    had.is_some_and(|p| p.files == files(message))
        && row.notice().is_none()
        && row.body == message.content
}
/// Puts a row in its place among the others: whether it starts a day, joins
/// the block before it, what stands over it and the notice it is.
fn place(
    mut row: Row,
    kept: Option<Tall>,
    laid: &Laid,
    worded: bool,
    (day, joins, lead, notice): (bool, bool, u32, Option<Tall>),
    older: bool,
) -> (Row, Tall) {
    let mut moved = std::mem::replace(&mut row.grouped, joins) != joins;
    moved |= std::mem::replace(&mut row.band, older) != older;
    if let Some(meta) = row.remote.as_deref_mut() {
        moved |= std::mem::replace(&mut meta.day_start, day) != day;
        if !worded {
            meta.stamp = Default::default();
        }
        if let Some(private) = meta.private.as_deref_mut() {
            let had = (private.lead, private.notice, private.tail);
            moved |= had != (lead, notice, 0);
            (private.lead, private.notice, private.tail) = (lead, notice, 0);
        }
    }
    let height = kept.filter(|_| !moved);
    let height = height.unwrap_or_else(|| row.height(laid.column, laid.style));
    (row, height)
}

#[cfg(test)]
mod tests;
