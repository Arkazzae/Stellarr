//! Files waiting in the channel composer, kept as the web's attachment
//! queue keeps them: each file uploads as soon as it is added, its chip over
//! the field says how that is going, and the message goes out with the
//! files once every one is on the server. Removing a chip stops its upload.
//! The chips belong to their channel, or to a thread in it, and wait there
//! while another is open.
use super::*;
use std::{borrow::Cow, collections::HashMap};
use stellarr_client::chat_ops::{
    Attachment, MAX_ATTACHMENTS, Op, ResultView,
    uploads::{Refusal, Source, Waiting},
};
use stellarr_ui::motion::STANDARD;

/// Web `.chip .thumb`: the 36 px tile with the extension in it.
const TILE: u32 = 36;
/// `.chip-copy` stops at 160 px.
const COPY: u32 = 160;
/// `.chips` gap, which is also the margin under the strip.
const GAP: i32 = 8;
/// The name at 12 px and the status at 11 px, at their line heights.
const NAME: u32 = 19;
const STATUS: u32 = 15;
/// `.chip b`, and the 11 px button that sends a file up.
const NAMED: Face = Face::new(12, 550);
const PRESS: Face = Face::new(11, 600);
/// `.retry` is a line of 11 px text with 4 px over and under it.
const PRESSED: u32 = 26;
/// The room the transcript keeps under any number of chips.
const LEAST: i32 = 40;
/// `msgIn 180ms var(--ease-standard)`, as a chip joins the others.
const CHIP_IN: Keyframes<Pose> = Keyframes::new(
    180,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 8.)), (1., Pose::REST)],
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum State {
    /// The bytes the connection has taken, of the file's size.
    Uploading {
        sent: u64,
        total: u64,
    },
    /// On the server, under this id.
    Ready(String),
    Failed(Refusal),
    /// Did not go up in a private conversation, where the web gives every
    /// failure one sentence.
    Refused,
    /// Kept from an earlier run or another server's visit: it goes up once
    /// the person says so, as on the web.
    Restored,
}

#[derive(Clone)]
pub(crate) struct Chip {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) size: u64,
    /// The file, under the id its draft is kept by.
    file: Waiting,
    pub(crate) state: State,
}

impl Chip {
    pub(crate) fn new(id: u64, file: Waiting, state: State) -> Self {
        Self {
            id,
            name: file.source.name(),
            size: file.source.size(),
            file,
            state,
        }
    }
    /// The tile's letters: web `fileExt(name, "?")`.
    fn badge(&self) -> String {
        match self.name.rfind('.') {
            Some(dot) if dot > 0 && dot + 1 < self.name.len() => self.name[dot + 1..]
                .to_uppercase()
                .chars()
                .take(4)
                .collect(),
            _ => "?".into(),
        }
    }
    /// The line under the name: web `attachment.uploading`, or the failure
    /// in the web's words for its kind. A file on the server has none, nor
    /// has one kept from before: its button speaks for it.
    pub(crate) fn status(&self) -> &'static str {
        match &self.state {
            State::Uploading { .. } => web!("attachment.uploading"),
            State::Failed(refusal) => refused(*refusal),
            State::Refused => web!("attachment.uploadFailed"),
            State::Restored | State::Ready(_) => "",
        }
    }
    /// How far the upload has gone, while it runs.
    pub(crate) fn progress(&self) -> Option<f64> {
        match self.state {
            State::Uploading { sent, total } if total > 0 => {
                Some((sent as f64 / total as f64).min(1.))
            }
            State::Uploading { .. } => Some(0.),
            _ => None,
        }
    }
    fn failed(&self) -> bool {
        matches!(self.state, State::Failed(_) | State::Refused)
    }
    /// What the button that sends it up says, while it waits for a press:
    /// again after a failure, or for the first time since it was kept.
    fn press(&self) -> Option<&'static str> {
        match self.state {
            State::Failed(_) | State::Refused => Some(web!("attachment.retry")),
            State::Restored => Some(web!("pwa.prepare")),
            _ => None,
        }
    }
}

/// The web's sentence for each kind of refusal (`describeError`). A file
/// this computer could not read gets the composer's own sentence, as any
/// other failure does on the web.
pub(crate) fn refused(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Network => web!("session.network"),
        Refusal::Unauthorized => web!("session.unauthorized"),
        Refusal::Forbidden => web!("session.forbidden"),
        Refusal::NotFound => web!("session.notFound"),
        Refusal::Invalid => web!("session.invalid"),
        Refusal::TooLarge => web!("api.tooLarge"),
        Refusal::Unsupported => web!("api.unsupportedMedia"),
        Refusal::RateLimited => web!("session.rateLimited"),
        Refusal::Malformed => web!("session.malformed"),
        Refusal::Server => web!("session.server"),
        Refusal::Unreadable => web!("composer.attachmentUploadFailed"),
    }
}

/// Where chips wait: a channel's field, or the field of one of its
/// threads, as the web keeps a queue per channel and thread.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Place {
    pub(crate) room: usize,
    /// The thread's first message, for a thread's field.
    pub(crate) thread: Option<String>,
}
impl From<usize> for Place {
    fn from(room: usize) -> Self {
        Self { room, thread: None }
    }
}
impl From<&Place> for Place {
    fn from(place: &Place) -> Self {
        place.clone()
    }
}

/// Whose files a strip shows: those a channel's or a thread's field has, or
/// those of the open private conversation's draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Queue {
    Room(Place),
    Direct,
}
impl From<Place> for Queue {
    fn from(place: Place) -> Self {
        Self::Room(place)
    }
}
impl From<&Place> for Queue {
    fn from(place: &Place) -> Self {
        Self::Room(place.clone())
    }
}

/// A chip carried to another place in its row, as the web's chips move
/// under a drag.
pub(crate) struct Carry {
    queue: Queue,
    from: usize,
    /// Where the press was, and where in the chip.
    start: (i32, i32),
    grab: (i32, i32),
    pointer: (i32, i32),
    /// Moved far enough to be a drag rather than a click.
    active: bool,
    /// The chip under the pointer, whose place the carried one takes.
    over: Option<usize>,
}

/// Every field's chips, and the requests for the worker they make.
#[derive(Default)]
pub(crate) struct Chips {
    next: u64,
    rooms: HashMap<Place, Vec<Chip>>,
    /// Uploads to start and stop, apart from the scene's one request.
    outbox: Vec<(usize, Op)>,
    /// The chips a send in flight carries, by the room that sends: a
    /// channel sends one message at a time, in its field or a thread's.
    sending: HashMap<usize, (Place, Vec<u64>)>,
    /// Files are held over the window.
    pub(crate) hover: bool,
    carry: Option<Carry>,
    /// What the server said of the files it took, by their IDs there, for
    /// the message that takes them along.
    taken: HashMap<String, Attachment>,
}

impl Chips {
    /// The files as a message shows them before the server has it.
    pub(crate) fn described(&self, files: &[String]) -> Vec<Attachment> {
        let file = |id: &String| {
            self.taken.get(id).cloned().unwrap_or_else(|| Attachment {
                id: id.clone(),
                ..Attachment::default()
            })
        };
        files.iter().map(file).collect()
    }
    /// The files that went out with a message.
    pub(crate) fn forget(&mut self, files: &[Attachment]) {
        for file in files {
            self.taken.remove(&file.id);
        }
    }
    pub(crate) fn list(&self, place: impl Into<Place>) -> &[Chip] {
        self.rooms.get(&place.into()).map_or(&[], Vec::as_slice)
    }
    pub(crate) fn any(&self, place: impl Into<Place>) -> bool {
        !self.list(place).is_empty()
    }
    /// Whether a file of any field is on its way to the server.
    pub(crate) fn uploading(&self) -> bool {
        let going = |chip: &Chip| matches!(chip.state, State::Uploading { .. });
        self.rooms.values().flatten().any(going)
    }
    /// The files waiting at `place`, in their order.
    pub(crate) fn files(&self, place: impl Into<Place>) -> Vec<&Waiting> {
        self.list(place).iter().map(|chip| &chip.file).collect()
    }
    /// Every field with files.
    pub(crate) fn places(&self) -> impl Iterator<Item = &Place> {
        let filled = self.rooms.iter().filter(|(_, list)| !list.is_empty());
        filled.map(|(place, _)| place)
    }
    /// Puts kept files before those added since, as the web does.
    pub(crate) fn restore(&mut self, place: impl Into<Place>, files: &[Waiting]) {
        let list = self.rooms.entry(place.into()).or_default();
        let mut back = vec![];
        for file in files {
            if !list.iter().any(|chip| chip.file.id == file.id) {
                self.next += 1;
                back.push(Chip::new(self.next, file.clone(), State::Restored));
            }
        }
        list.splice(0..0, back);
    }
    /// Takes over the chips of the scene this one replaces. Files that are
    /// on the server stay ready; an upload that was under way is not.
    pub(crate) fn adopt(&mut self, old: Self, at: impl Fn(usize) -> Option<usize>) {
        self.taken.extend(old.taken);
        for (mut place, list) in old.rooms {
            let Some(room) = at(place.room) else { continue };
            place.room = room;
            let list = list.into_iter().map(|mut chip| {
                self.next += 1;
                chip.id = self.next;
                if matches!(chip.state, State::Uploading { .. }) {
                    chip.state = State::Restored
                }
                chip
            });
            self.rooms.insert(place, list.collect());
        }
    }
    /// Send waits while any chip has no server id: web `attachmentsBlocked`.
    pub(crate) fn blocked(&self, place: impl Into<Place>) -> bool {
        self.list(place)
            .iter()
            .any(|c| !matches!(c.state, State::Ready(_)))
    }
    /// The chips and their server ids in order, once every one has its id.
    pub(crate) fn ready(&self, place: impl Into<Place>) -> Option<Vec<(u64, String)>> {
        self.list(place)
            .iter()
            .map(|c| match &c.state {
                State::Ready(id) => Some((c.id, id.clone())),
                _ => None,
            })
            .collect()
    }
    /// A number for something that uploads or posts beside the chips.
    pub(crate) fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    /// Uploads something that has no chip, and gives its number.
    pub(crate) fn upload(&mut self, room: usize, source: Source) -> u64 {
        let id = self.number();
        self.outbox.push((room, Op::Attach(id, source)));
        id
    }
    /// Queues a file and starts its upload; false while ten already wait.
    pub(crate) fn add(&mut self, place: impl Into<Place>, source: Source) -> bool {
        let place = place.into();
        let room = place.room;
        let list = self.rooms.entry(place).or_default();
        if list.len() >= MAX_ATTACHMENTS {
            return false;
        }
        self.next += 1;
        let total = source.size();
        let state = State::Uploading { sent: 0, total };
        list.push(Chip::new(self.next, source.clone().into(), state));
        self.outbox.push((room, Op::Attach(self.next, source)));
        true
    }
    /// Removes the `n`th chip and closes its upload if it still runs.
    pub(crate) fn remove(&mut self, place: impl Into<Place>, n: usize) -> bool {
        let place = place.into();
        let Some(list) = self.rooms.get_mut(&place).filter(|l| n < l.len()) else {
            return false;
        };
        let chip = list.remove(n);
        if matches!(chip.state, State::Uploading { .. }) {
            self.outbox.push((place.room, Op::Detach(chip.id)));
        }
        true
    }
    /// Whether a chip of `queue` is being carried.
    pub(crate) fn carrying(&self, queue: impl Into<Queue>) -> bool {
        let queue = queue.into();
        self.carry.as_ref().is_some_and(|c| c.queue == queue)
    }
    /// Moves the chip at `from` to `to`, as the web's `moveChip` does.
    pub(crate) fn reorder(&mut self, place: impl Into<Place>, from: usize, to: usize) -> bool {
        let Some(list) = self.rooms.get_mut(&place.into()) else {
            return false;
        };
        if from == to || from >= list.len() || to >= list.len() {
            return false;
        }
        let chip = list.remove(from);
        list.insert(to, chip);
        true
    }
    /// Uploads a failed chip's file again, or a kept one's.
    pub(crate) fn retry(&mut self, place: impl Into<Place>, n: usize) -> bool {
        let place = place.into();
        let Some(chip) = self
            .rooms
            .get_mut(&place)
            .and_then(|l| l.get_mut(n))
            .filter(|c| c.press().is_some())
        else {
            return false;
        };
        chip.state = State::Uploading {
            sent: 0,
            total: chip.size,
        };
        self.outbox
            .push((place.room, Op::Attach(chip.id, chip.file.source.clone())));
        true
    }
    /// Drops a field's chips, stopping the uploads still under way.
    pub(crate) fn clear(&mut self, place: &Place) {
        for chip in self.rooms.remove(place).unwrap_or_default() {
            if matches!(chip.state, State::Uploading { .. }) {
                self.outbox.push((place.room, Op::Detach(chip.id)));
            }
        }
    }
    pub(crate) fn take(&mut self) -> Vec<(usize, Op)> {
        std::mem::take(&mut self.outbox)
    }
    /// The worker's word on one chip. False when the view is not a chip's.
    pub(crate) fn result(&mut self, view: &ResultView) -> bool {
        let (id, state) = match view {
            ResultView::ChipProgress { chip, sent, total } => (
                *chip,
                State::Uploading {
                    sent: *sent,
                    total: *total,
                },
            ),
            ResultView::ChipReady { chip, file } => (*chip, State::Ready(file.id.clone())),
            ResultView::ChipFailed { chip, refusal } => (*chip, State::Failed(*refusal)),
            _ => return false,
        };
        // A removed chip's late answer finds nothing to change.
        if let Some(chip) = self.rooms.values_mut().flatten().find(|c| c.id == id) {
            // Bytes counted after the file is on the server change nothing.
            if matches!(chip.state, State::Uploading { .. }) {
                chip.state = state;
                // The server's size, which a picture has only once sent.
                if let ResultView::ChipReady { file, .. } = view {
                    chip.size = file.size;
                }
            }
        }
        true
    }
    /// The chips a send takes along, kept until the server confirms it.
    pub(crate) fn send(&mut self, place: impl Into<Place>, chips: Vec<u64>) {
        let place = place.into();
        self.sending.insert(place.room, (place, chips));
    }
    /// Only a confirmed send uses up its files, as on the web; after a
    /// refusal they wait for another try.
    pub(crate) fn sent(&mut self, room: usize, confirmed: bool) {
        if let Some((place, sent)) = self.sending.remove(&room)
            && confirmed
            && let Some(list) = self.rooms.get_mut(&place)
        {
            list.retain(|c| !sent.contains(&c.id));
        }
    }
}

/// One chip on screen.
pub(crate) struct Placed {
    /// The chip's place in its channel's list.
    pub(crate) n: usize,
    pub(crate) frame: Rect,
    pub(crate) status: Vec<String>,
    pub(crate) retry: Option<Rect>,
    pub(crate) remove: Rect,
}

/// The chips over the field, wrapped as the web's flex row wraps them.
#[derive(Default)]
pub(crate) struct Strip {
    pub(crate) chips: Vec<Placed>,
    /// Chips past the rows that fit, counted at the end of the last row.
    pub(crate) more: usize,
    /// The "+N" that counts them.
    pub(crate) more_at: Option<Rect>,
    /// What the strip takes over the field, its margin included.
    pub(crate) height: u32,
}
impl Strip {
    /// The chip under the pointer, by its place in the list.
    fn chip_at(&self, x: i32, y: i32) -> Option<usize> {
        self.chips
            .iter()
            .find(|p| p.frame.contains(x, y))
            .map(|p| p.n)
    }
    /// Where a chip's button is.
    pub(crate) fn at(&self, n: usize, part: Part) -> Option<Rect> {
        let placed = self.chips.iter().find(|p| p.n == n)?;
        match part {
            Part::Retry => placed.retry,
            Part::Remove => Some(placed.remove),
        }
    }
    /// The chips' buttons in the web's order: each chip's retry, then its
    /// remove.
    pub(crate) fn stops(&self) -> impl Iterator<Item = (usize, Part)> + '_ {
        self.chips.iter().flat_map(|p| {
            p.retry
                .map(|_| (p.n, Part::Retry))
                .into_iter()
                .chain([(p.n, Part::Remove)])
        })
    }
    /// The chip button under the pointer.
    pub(crate) fn hit(&self, x: i32, y: i32) -> Option<(usize, Part)> {
        self.chips.iter().find_map(|p| {
            if p.retry.is_some_and(|r| r.contains(x, y)) {
                Some((p.n, Part::Retry))
            } else {
                p.remove.contains(x, y).then_some((p.n, Part::Remove))
            }
        })
    }
}

/// The size of one chip: its width, its status lines and its height.
fn measure(chip: &Chip, touch: bool) -> (u32, Vec<String>, u32) {
    let status = chip.status();
    let wide = NAMED.width(&chip.name).max(width(status, 11));
    let copy = wide.min(COPY);
    let mut lines: Vec<String> = wrap(status, 11, COPY).map(str::to_owned).collect();
    lines.retain(|line| !line.is_empty());
    let cross = if touch { 44 } else { 20 };
    let retry = chip.press().map(|label| PRESS.width(label) + 10);
    let inner = 8 + TILE + 8 + copy + retry.map_or(0, |w| 8 + w) + 8 + cross + 8;
    let copy_height = NAME + STATUS * lines.len() as u32;
    let height = copy_height.max(TILE).max(cross) + 12 + 2;
    (inner + 2, lines, height)
}

/// Lays `list` out in rows `span` wide that end at `bottom`, no taller than
/// `limit`; chips past it are counted in "+N" instead.
pub(crate) fn lay(list: &[Chip], x: i32, bottom: i32, span: u32, limit: u32, touch: bool) -> Strip {
    if list.is_empty() {
        return Strip::default();
    }
    let sizes: Vec<_> = list.iter().map(|c| measure(c, touch)).collect();
    // Rows of indices, each as wide as fits.
    let mut rows: Vec<Vec<usize>> = vec![vec![]];
    let mut used = 0;
    for (n, (w, ..)) in sizes.iter().enumerate() {
        let row = rows.last_mut().unwrap();
        let need = if row.is_empty() {
            *w
        } else {
            used + GAP as u32 + w
        };
        if !row.is_empty() && need > span {
            rows.push(vec![n]);
            used = *w;
        } else {
            row.push(n);
            used = need;
        }
    }
    let row_height = |row: &[usize]| row.iter().map(|&n| sizes[n].2).max().unwrap_or(0);
    // Keep the rows that fit under the limit, and room for the count.
    let mut total = 0;
    let mut kept = 0;
    for row in &rows {
        let h = row_height(row) + if kept > 0 { GAP as u32 } else { 0 };
        if kept > 0 && total + h > limit {
            break;
        }
        total += h;
        kept += 1;
    }
    let more_width = |more: usize| width(&format!("+{more}"), 12) + 20;
    let mut more = rows[kept..].iter().map(Vec::len).sum::<usize>();
    rows.truncate(kept);
    if more > 0 {
        let last = rows.last_mut().unwrap();
        loop {
            let w: u32 = last.iter().map(|&n| sizes[n].0 + GAP as u32).sum();
            if w + more_width(more) <= span || last.len() <= 1 {
                break;
            }
            last.pop();
            more += 1;
        }
    }
    let height: u32 =
        rows.iter().map(|r| row_height(r)).sum::<u32>() + GAP as u32 * (rows.len() as u32 - 1);
    let mut strip = Strip {
        chips: Vec::new(),
        more,
        more_at: None,
        height: height + GAP as u32,
    };
    let mut y = bottom - GAP - height as i32;
    for row in &rows {
        let h = row_height(row);
        let mut at = x;
        for &n in row {
            let (w, lines, ch) = &sizes[n];
            let frame = Rect::new(at, y + (h - ch) as i32 / 2, *w, *ch);
            let cross = if touch { 44 } else { 20 };
            let right = frame.x + frame.width as i32 - 1 - 8;
            let remove = Rect::new(
                right - cross as i32,
                frame.y + (frame.height as i32 - cross as i32) / 2,
                cross,
                cross,
            );
            let retry = list[n].press().map(|label| {
                let w = PRESS.width(label) + 10;
                let h = if touch { 44 } else { PRESSED };
                Rect::new(
                    remove.x - 8 - w as i32,
                    frame.y + (frame.height as i32 - h as i32) / 2,
                    w,
                    h,
                )
            });
            strip.chips.push(Placed {
                n,
                frame,
                status: lines.clone(),
                retry,
                remove,
            });
            at += *w as i32 + GAP;
        }
        if strip.more > 0 && std::ptr::eq(row, rows.last().unwrap()) {
            strip.more_at = Some(Rect::new(
                at,
                y + (h as i32 - 50) / 2,
                more_width(strip.more),
                50,
            ));
        }
        y += h as i32 + GAP;
    }
    strip
}

/// How tall a strip may be that ends at `bottom`, over a transcript that
/// begins at `top`: all the chips show, as on the web, as long as they leave
/// the transcript a line.
pub(crate) fn most(bottom: i32, top: i32) -> u32 {
    (bottom - GAP - top - LEAST).max(50) as u32
}

/// A chip's two buttons, by its place in its channel's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Retry,
    Remove,
}

impl ChatScene {
    /// What a reader hears a chip's button called. Chips are numbered, as the
    /// conversation's are: a file's name could say more than a reader should
    /// hear aloud.
    pub(crate) fn waiting_name(&self, n: usize, part: Part) -> String {
        let chips = self.open_chips();
        let kept = (chips.get(n)).is_some_and(|chip| chip.state == State::Restored);
        let n = n + 1;
        match part {
            Part::Remove => tr_fmt!(
                "Usuń załącznik {n}",
                "Remove attachment {n}",
                "Anhang {n} entfernen"
            ),
            Part::Retry if kept => tr_fmt!(
                "Przygotuj załącznik {n} do wysłania",
                "Prepare attachment {n} for sending",
                "Anhang {n} auf den Versand vorbereiten"
            ),
            Part::Retry => tr_fmt!(
                "Ponów przesyłanie załącznika {n}",
                "Retry uploading attachment {n}",
                "Hochladen von Anhang {n} wiederholen"
            ),
        }
    }
    /// Whether the channel's composer takes files now: a channel to write
    /// in, with its field on screen and no call covering it, as the web
    /// disarms its drop target during a call.
    pub(crate) fn takes_chips(&self) -> bool {
        self.live.is_some()
            && !self.no_text()
            && !self.panel.reading()
            && !self.social.open
            && !self.room_in_call()
    }
    /// The field that takes files now: the open thread's, or else the
    /// channel's, as the web's composer moves into an open thread. A thread
    /// still loading takes none.
    pub(crate) fn chip_place(&self) -> Option<Place> {
        if !self.panel.reading() {
            return self.takes_chips().then(|| self.active.into());
        }
        if self.live.is_none() || self.social.open || self.room_in_call() {
            return None;
        }
        self.thread_place()
    }
    /// The files of `queue`, in their order.
    pub(crate) fn queued(&self, queue: &Queue) -> Cow<'_, [Chip]> {
        match queue {
            Queue::Room(place) => self.chips.list(place).into(),
            Queue::Direct => self.social.chips().into(),
        }
    }
    /// The files over the field that is open now.
    fn open_chips(&self) -> Cow<'_, [Chip]> {
        if self.dm_composing() {
            return self.queued(&Queue::Direct);
        }
        let place = self.chip_place();
        place.map_or(Cow::Borrowed(&[]), |place| self.chips.list(place).into())
    }
    /// The open thread's field, whose chips stand over it.
    pub(crate) fn thread_place(&self) -> Option<Place> {
        let (room, root) = self.panel.reply_target()?;
        Some(Place {
            room,
            thread: Some(root),
        })
    }
    /// The strip over the channel's field, laid out for `field` in a room
    /// whose transcript begins at `top`.
    pub(crate) fn chip_strip_at(&self, field: Rect, top: i32, touch: bool) -> Strip {
        if !self.takes_chips() {
            return Strip::default();
        }
        let bottom =
            field.y - self.channel_time_strip_at(field) as i32 - self.waiting_reserve() as i32;
        lay(
            self.chips.list(self.active),
            field.x,
            bottom,
            field.width,
            most(bottom, top),
            touch,
        )
    }
    pub(crate) fn chip_strip(&self) -> Strip {
        let g = &self.geometry;
        self.chip_strip_at(g.field, g.viewport.y, self.compact_composer(g))
    }
    /// The top of what stands on the field: the chips, the bar of
    /// scheduled messages, or the field itself.
    pub(crate) fn over_chips(&self) -> i32 {
        self.over_field() - self.chip_strip().height as i32
    }
    /// Adds a file to the open field's chips and starts its upload.
    pub(crate) fn add_chip(&mut self, source: Source) {
        let Some(place) = self.chip_place() else {
            return;
        };
        let added = self.chips.add(place.clone(), source);
        let said = if added {
            ""
        } else {
            web!("composer.attachmentLimit")
        };
        self.field_notice(&place, said);
        self.chips_moved();
    }
    /// The strip grew or shrank: the transcript over it makes room.
    pub(crate) fn chips_moved(&mut self) {
        self.relayout();
        self.fit_thread();
    }
    /// The retry and remove buttons of the chips on screen, in the web's
    /// order, after the bar over the field and before the field itself.
    pub(crate) fn chip_controls(&self, list: &mut Vec<(Control, Rect)>) {
        for placed in self.chip_strip().chips {
            if let Some(r) = placed.retry {
                list.push((Control::Chip(placed.n, Part::Retry), r));
            }
            list.push((Control::Chip(placed.n, Part::Remove), placed.remove));
        }
    }
    /// Presses a chip's button in the open field. The keyboard's next
    /// stop comes back: the chip's remove after a retry, a neighbour's
    /// after a remove, or the field once none is left.
    pub(crate) fn press_chip(&mut self, n: usize, part: Part) -> Option<(usize, Part)> {
        let place = self.chip_place()?;
        let next = match part {
            Part::Retry => {
                self.chips.retry(&place, n);
                Some((n, Part::Remove))
            }
            Part::Remove => {
                if self.chips.remove(&place, n) {
                    self.field_notice(&place, "");
                }
                let left = self.chips.list(&place).len();
                (left > 0).then(|| (n.min(left - 1), Part::Remove))
            }
        };
        if place.thread.is_none() {
            self.focus.focused =
                Some(next.map_or(Control::Input, |(n, part)| Control::Chip(n, part)));
            self.focus.pressed = None;
        }
        self.chips_moved();
        next
    }
    /// The worker's word on a chip's upload. False when the view is not one.
    pub(crate) fn chip_result(&mut self, view: &ResultView) -> bool {
        if let ResultView::ChipReady { file, .. } = view {
            let known = (file.id.clone(), file.as_ref().clone());
            self.chips.taken.extend([known]);
        }
        if self.tape_result(view) {
            return true;
        }
        if !self.chips.result(view) {
            return false;
        }
        // A failure may make the chip taller, a success shorter.
        if !matches!(view, ResultView::ChipProgress { .. }) {
            self.chips_moved();
        }
        true
    }
    /// The requests to start and stop uploads, for the app to send now.
    pub fn take_uploads(&mut self) -> Vec<(usize, Op)> {
        self.chips.take()
    }
    /// The words a reader hears for a chip's status: its place, the state
    /// and how far its upload has gone.
    pub(crate) fn chip_words(&self, n: usize) -> Option<String> {
        let chips = self.open_chips();
        let chip = chips.get(n)?;
        let place = tr_fmt!("Załącznik {}", "Attachment {}", "Anhang {}", n + 1);
        Some(match chip.progress() {
            Some(done) => format!("{place}: {} {}%", chip.status(), (done * 100.).round()),
            None if chip.status().is_empty() => place,
            None => format!("{place}: {}", chip.status()),
        })
    }
    /// What the open field's chips say by themselves: the files going up,
    /// and the ones that did not.
    pub(crate) fn uploads_told(&self) -> (String, String) {
        let (mut going, mut failed) = (String::new(), String::new());
        for chip in self.open_chips().iter() {
            let out = match chip.state {
                State::Uploading { .. } => &mut going,
                State::Failed(_) | State::Refused => &mut failed,
                State::Ready(_) | State::Restored => continue,
            };
            if !out.is_empty() {
                out.push('\n');
            }
            *out += &format!("{}: {}", chip.name, chip.status());
        }
        (going, failed)
    }
    /// Carries a chip to another place among its strip's: a press on a
    /// chip, away from its buttons, and a move of a few pixels lift it, and
    /// letting go over another chip puts it there. True when the event is
    /// spent; Escape puts the chip back.
    pub(crate) fn carry_chip(
        &mut self,
        e: &Event,
        strip: &Strip,
        queue: impl Into<Queue>,
        pointer: Option<(i32, i32)>,
    ) -> bool {
        let queue = queue.into();
        match e {
            Event::Down => {
                self.chips.carry = None;
                let Some((x, y)) = pointer else {
                    return false;
                };
                if self.queued(&queue).len() < 2 || strip.hit(x, y).is_some() {
                    return false;
                }
                let Some(placed) = strip.chips.iter().find(|p| p.frame.contains(x, y)) else {
                    return false;
                };
                self.chips.carry = Some(Carry {
                    queue,
                    from: placed.n,
                    start: (x, y),
                    grab: (x - placed.frame.x, y - placed.frame.y),
                    pointer: (x, y),
                    active: false,
                    over: None,
                });
                false
            }
            Event::Move(x, y) => {
                let Some(c) = &mut self.chips.carry else {
                    return false;
                };
                if !c.active && x.abs_diff(c.start.0).max(y.abs_diff(c.start.1)) < 5 {
                    return false;
                }
                c.active = true;
                c.pointer = (*x, *y);
                c.over = strip.chip_at(*x, *y);
                true
            }
            Event::Up => {
                let Some(c) = self.chips.carry.take().filter(|c| c.active) else {
                    return false;
                };
                if let Some(to) = c.over
                    && c.queue == queue
                    && match &queue {
                        Queue::Room(place) => self.chips.reorder(place, c.from, to),
                        Queue::Direct => self.social.reorder_file(c.from, to),
                    }
                {
                    self.chips_moved();
                }
                true
            }
            Event::Key(Key::Escape) => self.chips.carry.take().is_some_and(|c| c.active),
            Event::Leave | Event::Blur => {
                self.chips.carry = None;
                false
            }
            _ => false,
        }
    }
    /// The channel strip's drag, ahead of the controls under the pointer.
    pub(crate) fn carry_channel_chip(&mut self, e: &Event) -> bool {
        let place = Place::from(self.active);
        if !self.chips.carrying(&place) && !(matches!(e, Event::Down) && self.takes_chips()) {
            return false;
        }
        let strip = self.chip_strip();
        let spent = self.carry_chip(e, &strip, place, self.pointer);
        if spent {
            if let Event::Move(x, y) = e {
                self.pointer = Some((*x, *y));
                self.focus.hovered = None;
            }
            self.focus.pressed = None;
        }
        spent
    }
    pub(crate) fn paint_chips(&self, s: &mut Surface) {
        let strip = self.chip_strip();
        self.paint_strip(s, &strip, Place::from(self.active), |n, part, _| {
            let c = Control::Chip(n, part);
            (
                self.focus.hovered == Some(c),
                self.keyed(self.focus.focused == Some(c)),
            )
        });
    }
    /// The hand over a chip of the open field, closed while it carries one.
    pub(crate) fn chip_cursor(&self) -> Option<Cursor> {
        if self.chips.carry.as_ref().is_some_and(|c| c.active) {
            return Some(Cursor::Grabbing);
        }
        let (strip, (x, y)) = if let Some(strip) = self.dm_strip_in_reach() {
            (strip, self.pointer?)
        } else {
            let place = self.chip_place()?;
            if self.chips.list(&place).is_empty() || self.overlay() || self.shell.drawer {
                return None;
            }
            if place.thread.is_some() {
                let strip = self.thread_box(self.thread_rect()).chips;
                (strip, self.panel.pointed()?)
            } else {
                (self.chip_strip(), self.pointer?)
            }
        };
        (strip.hit(x, y).is_none() && strip.chip_at(x, y).is_some()).then_some(Cursor::Grab)
    }
    /// Paints a field's strip of chips; `look` says whether a chip's button
    /// at its rectangle has the pointer and whether it has the keyboard.
    /// A carried chip stays lifted in its place, as the web's
    /// `.drag-chosen`, and a copy follows the pointer. Nothing marks where
    /// it would land.
    pub(crate) fn paint_strip(
        &self,
        s: &mut Surface,
        strip: &Strip,
        queue: impl Into<Queue>,
        look: impl Fn(usize, Part, Rect) -> (bool, bool),
    ) {
        let queue = queue.into();
        let list = self.queued(&queue);
        let carry = self
            .chips
            .carry
            .as_ref()
            .filter(|c| c.active && c.queue == queue);
        for placed in &strip.chips {
            if let Some(chip) = list.get(placed.n) {
                let lifted = carry.is_some_and(|c| c.from == placed.n);
                let pose = s.play("composer.chip", &chip.file.id, &CHIP_IN);
                s.group(pose, placed.frame, |s| {
                    self.paint_chip(s, placed, chip, lifted, &look)
                });
            }
        }
        if let Some(r) = strip.more_at {
            s.rounded(r, 10, PANEL);
            s.border(r, 10, 1, self.appearance.tones.line_subtle);
            let label = format!("+{}", strip.more);
            draw(
                s,
                r.x + (r.width as i32 - width(&label, 12) as i32) / 2,
                LineBox::centred(12, r.y, r.height),
                &label,
                12,
                BODY,
            );
        }
        let Some(c) = carry else {
            return;
        };
        if let (Some(placed), Some(chip)) =
            (strip.chips.iter().find(|p| p.n == c.from), list.get(c.from))
        {
            let dx = c.pointer.0 - c.grab.0 - placed.frame.x;
            let dy = c.pointer.1 - c.grab.1 - placed.frame.y;
            let moved = |r: Rect| Rect::new(r.x + dx, r.y + dy, r.width, r.height);
            let copy = Placed {
                n: placed.n,
                frame: moved(placed.frame),
                status: placed.status.clone(),
                retry: placed.retry.map(moved),
                remove: moved(placed.remove),
            };
            self.paint_chip(s, &copy, chip, true, &|_, _, _| (false, false));
        }
    }
    fn paint_chip(
        &self,
        s: &mut Surface,
        placed: &Placed,
        chip: &Chip,
        lifted: bool,
        look: &impl Fn(usize, Part, Rect) -> (bool, bool),
    ) {
        let f = placed.frame;
        if lifted {
            s.shadow(f, 10, 4, 14, Color::rgba(0, 0, 0, 115));
            s.rounded(f, 10, OVER);
        } else {
            s.rounded(f, 10, PANEL);
        }
        s.border(f, 10, 1, self.appearance.tones.line_subtle);
        let tile = Rect::new(
            f.x + 9,
            f.y + (f.height as i32 - TILE as i32) / 2,
            TILE,
            TILE,
        );
        s.rounded(tile, 6, OVER);
        let badge = chip.badge();
        let small = Face::new(10, 600);
        small.draw(
            s,
            tile.x + (TILE as i32 - small.width(&badge) as i32) / 2,
            LineBox::centred(10, tile.y, TILE),
            &badge,
            LILAC,
        );
        let copy_x = tile.x + TILE as i32 + 8;
        let button = placed.retry.map_or(placed.remove.x, |r| r.x);
        let copy_end = (button - 8).min(copy_x + COPY as i32);
        let copy_height = NAME + STATUS * placed.status.len() as u32;
        let mut y = f.y + (f.height as i32 - copy_height as i32) / 2;
        let line = (copy_x, LineBox::centred(12, y, NAME), copy_end);
        crate::room_header::elide_face(s, line, &chip.name, NAMED, INK);
        y += NAME as i32;
        let tone = if chip.failed() { RED } else { DIM };
        for line in &placed.status {
            draw(s, copy_x, y, line, 11, tone);
            y += STATUS as i32;
        }
        if let (Some(r), Some(label)) = (placed.retry, chip.press()) {
            let (hover, focus) = look(placed.n, Part::Retry, r);
            if hover {
                s.rounded(r, 6, OVER)
            }
            if focus {
                s.border(r, 6, 2, LILAC)
            }
            PRESS.draw(
                s,
                r.x + (r.width as i32 - PRESS.width(label) as i32) / 2,
                LineBox::centred(11, r.y, r.height),
                label,
                LILAC,
            );
        }
        let x = placed.remove;
        let (hover, focus) = look(placed.n, Part::Remove, x);
        let mark = Rect::new(
            x.x + (x.width as i32 - 20) / 2,
            x.y + (x.height as i32 - 20) / 2,
            20,
            20,
        );
        if hover {
            s.rounded(mark, 6, OVER)
        }
        if focus {
            s.border(Rect::new(mark.x - 2, mark.y - 2, 24, 24), 8, 2, LILAC)
        }
        icon(
            s,
            "x",
            mark.x + 4,
            mark.y + 4,
            12,
            if hover { RED } else { DIM },
        );
    }
}

/// The worker's word that a chip's file is on the server under `id`.
#[cfg(test)]
pub(crate) fn uploaded(chip: u64, id: &str) -> ResultView {
    ResultView::ChipReady {
        chip,
        file: Box::new(stellarr_client::chat_ops::Attachment {
            id: id.into(),
            content_type: "image/png".into(),
            ..Default::default()
        }),
    }
}

#[cfg(test)]
mod tests;
