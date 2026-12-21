//! Files waiting in the channel composer, kept as the web's attachment
//! queue keeps them: each file uploads as soon as it is added, its chip over
//! the field says how that is going, and the message goes out with the
//! files once every one is on the server. Removing a chip stops its upload.
//! The chips belong to their channel and wait there while another is open.
use super::*;
use std::collections::HashMap;
use stellarr_client::chat_ops::{
    MAX_ATTACHMENTS, Op, ResultView,
    uploads::{Refusal, Source},
};

/// Web `.chip .thumb`: the 36 px tile with the extension in it.
const TILE: u32 = 36;
/// `.chip-copy` stops at 160 px.
const COPY: u32 = 160;
/// `.chips` gap, which is also the margin under the strip.
const GAP: i32 = 8;
/// The name at 12 px and the status at 11 px, at their line heights.
const NAME: u32 = 16;
const STATUS: u32 = 15;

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
}

pub(crate) struct Chip {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) size: u64,
    source: Source,
    pub(crate) state: State,
}

impl Chip {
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
    /// in the web's words for its kind. A file on the server shows its size,
    /// which the web leaves out.
    pub(crate) fn status(&self) -> String {
        match &self.state {
            State::Uploading { .. } => web!("attachment.uploading").into(),
            State::Failed(refusal) => refused(*refusal).into(),
            State::Ready(_) => crate::channel_panel::materials::bytes(self.size),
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
        matches!(self.state, State::Failed(_))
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

/// Every channel's chips, and the requests for the worker they make.
#[derive(Default)]
pub(crate) struct Chips {
    next: u64,
    rooms: HashMap<usize, Vec<Chip>>,
    /// Uploads to start and stop, apart from the scene's one request.
    outbox: Vec<(usize, Op)>,
    /// The chips a send in flight carries, by room.
    sending: HashMap<usize, Vec<u64>>,
    /// The chips a scheduled message in flight carries, with its words.
    scheduling: Option<(usize, Vec<u64>, String)>,
    /// Files are held over the window.
    pub(crate) hover: bool,
}

impl Chips {
    pub(crate) fn list(&self, room: usize) -> &[Chip] {
        self.rooms.get(&room).map_or(&[], Vec::as_slice)
    }
    pub(crate) fn any(&self, room: usize) -> bool {
        !self.list(room).is_empty()
    }
    pub(crate) fn anywhere(&self) -> bool {
        self.rooms.values().any(|list| !list.is_empty())
    }
    /// Send waits while any chip has no server id: web `attachmentsBlocked`.
    pub(crate) fn blocked(&self, room: usize) -> bool {
        self.list(room)
            .iter()
            .any(|c| !matches!(c.state, State::Ready(_)))
    }
    /// The chips and their server ids in order, once every one has its id.
    pub(crate) fn ready(&self, room: usize) -> Option<Vec<(u64, String)>> {
        self.list(room)
            .iter()
            .map(|c| match &c.state {
                State::Ready(id) => Some((c.id, id.clone())),
                _ => None,
            })
            .collect()
    }
    /// Queues a file and starts its upload; false while ten already wait.
    pub(crate) fn add(&mut self, room: usize, source: Source) -> bool {
        let list = self.rooms.entry(room).or_default();
        if list.len() >= MAX_ATTACHMENTS {
            return false;
        }
        self.next += 1;
        let size = source.size();
        list.push(Chip {
            id: self.next,
            name: source.name(),
            size,
            source: source.clone(),
            state: State::Uploading {
                sent: 0,
                total: size,
            },
        });
        self.outbox.push((room, Op::Attach(self.next, source)));
        true
    }
    /// Removes the `n`th chip and closes its upload if it still runs.
    pub(crate) fn remove(&mut self, room: usize, n: usize) -> bool {
        let Some(list) = self.rooms.get_mut(&room).filter(|l| n < l.len()) else {
            return false;
        };
        let chip = list.remove(n);
        if matches!(chip.state, State::Uploading { .. }) {
            self.outbox.push((room, Op::Detach(chip.id)));
        }
        true
    }
    /// Uploads a failed chip's file again.
    pub(crate) fn retry(&mut self, room: usize, n: usize) -> bool {
        let Some(chip) = self
            .rooms
            .get_mut(&room)
            .and_then(|l| l.get_mut(n))
            .filter(|c| c.failed())
        else {
            return false;
        };
        chip.state = State::Uploading {
            sent: 0,
            total: chip.size,
        };
        self.outbox
            .push((room, Op::Attach(chip.id, chip.source.clone())));
        true
    }
    /// Drops the chips of channels no longer on the list, stopping their
    /// uploads, so files out of sight never hold a server switch.
    pub(crate) fn retain(&mut self, allowed: &[usize]) {
        let gone: Vec<usize> = self
            .rooms
            .keys()
            .copied()
            .filter(|room| !allowed.contains(room))
            .collect();
        for room in gone {
            for chip in self.rooms.remove(&room).unwrap_or_default() {
                if matches!(chip.state, State::Uploading { .. }) {
                    self.outbox.push((room, Op::Detach(chip.id)));
                }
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
            }
        }
        true
    }
    /// The chips a send takes along, kept until the server confirms it.
    pub(crate) fn send(&mut self, room: usize, chips: Vec<u64>) {
        self.sending.insert(room, chips);
    }
    /// Only a confirmed send uses up its files, as on the web; after a
    /// refusal they wait for another try.
    pub(crate) fn sent(&mut self, room: usize, confirmed: bool) {
        if let Some(sent) = self.sending.remove(&room)
            && confirmed
            && let Some(list) = self.rooms.get_mut(&room)
        {
            list.retain(|c| !sent.contains(&c.id));
        }
    }
    pub(crate) fn schedule(&mut self, room: usize, chips: Vec<u64>, words: String) {
        self.scheduling = Some((room, chips, words));
    }
    /// A scheduled message with the files was saved, or refused: the room
    /// and words it took when saved.
    pub(crate) fn scheduled(&mut self, saved: bool) -> Option<(usize, String)> {
        let (room, sent, words) = self.scheduling.take()?;
        if !saved {
            return None;
        }
        if let Some(list) = self.rooms.get_mut(&room) {
            list.retain(|c| !sent.contains(&c.id));
        }
        Some((room, words))
    }
    pub(crate) fn scheduling(&self) -> bool {
        self.scheduling.is_some()
    }
    /// Whether a scheduled message with chips of `room` waits for its answer.
    pub(crate) fn scheduling_in(&self, room: usize) -> bool {
        self.scheduling.as_ref().is_some_and(|(r, ..)| *r == room)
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

/// The size of one chip: its width, its status lines and its height.
fn measure(chip: &Chip, touch: bool) -> (u32, Vec<String>, u32) {
    let status = chip.status();
    let wide = width(&chip.name, 12).max(width(&status, 11));
    let copy = wide.min(COPY);
    let lines: Vec<String> = wrap(&status, 11, COPY).map(str::to_owned).collect();
    let cross = if touch { 44 } else { 20 };
    let retry = chip
        .failed()
        .then(|| width(web!("attachment.retry"), 11) + if touch { 16 } else { 10 });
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
            let retry = list[n].failed().then(|| {
                let w = width(web!("attachment.retry"), 11) + if touch { 16 } else { 10 };
                let h = if touch { 44 } else { 22 };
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

/// A chip's two buttons, by its place in its channel's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Retry,
    Remove,
}

impl ChatScene {
    /// Whether the channel's composer takes files now: a channel to write
    /// in, with its field on screen and no call covering it, as the web
    /// disarms its drop target during a call.
    pub(crate) fn takes_chips(&self) -> bool {
        self.live.is_some()
            && !self.no_text()
            && !self.panel.reading()
            && !self.social.open
            && !self.shell.media_open
    }
    /// The strip over the channel's field, laid out for `field` in a window
    /// `h` tall. It never takes more than a quarter of the window.
    pub(crate) fn chip_strip_at(&self, field: Rect, h: u32, touch: bool) -> Strip {
        if !self.takes_chips() {
            return Strip::default();
        }
        let bottom = field.y - self.waiting_reserve() as i32;
        let limit = (h / 4).max(50);
        lay(
            self.chips.list(self.active),
            field.x,
            bottom,
            field.width,
            limit,
            touch,
        )
    }
    pub(crate) fn chip_strip(&self) -> Strip {
        let g = &self.geometry;
        self.chip_strip_at(g.field, g.h, self.compact_composer(g))
    }
    /// The top of what stands on the field: the chips, the bar of
    /// scheduled messages, or the field itself.
    pub(crate) fn over_chips(&self) -> i32 {
        self.over_field() - self.chip_strip().height as i32
    }
    /// Adds a file to the channel's chips and starts its upload.
    pub(crate) fn add_chip(&mut self, source: Source) {
        if self.chips.add(self.active, source) {
            self.notice("");
        } else {
            self.notice(web!("composer.attachmentLimit"));
        }
        self.relayout();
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
    pub(crate) fn press_chip(&mut self, n: usize, part: Part) {
        let room = self.active;
        match part {
            Part::Retry => {
                self.chips.retry(room, n);
            }
            Part::Remove => {
                if self.chips.remove(room, n) {
                    self.notice("");
                }
                // The keyboard stays among the chips, or goes to the field.
                let left = self.chips.list(room).len();
                self.focus.focused = if left == 0 {
                    Some(Control::Input)
                } else {
                    Some(Control::Chip(n.min(left - 1), Part::Remove))
                };
            }
        }
        self.focus.pressed = None;
        self.relayout();
    }
    /// The worker's word on a chip's upload. False when the view is not one.
    pub(crate) fn chip_result(&mut self, view: &ResultView) -> bool {
        if !self.chips.result(view) {
            return false;
        }
        // A failure may make the chip taller, a success shorter.
        if !matches!(view, ResultView::ChipProgress { .. }) {
            self.relayout();
        }
        true
    }
    /// The requests to start and stop uploads, for the app to send now.
    pub fn take_uploads(&mut self) -> Vec<(usize, Op)> {
        self.chips.take()
    }
    /// Whether anything waits in the channels' chips, which a server
    /// switch would lose.
    pub(crate) fn chips_waiting(&self) -> bool {
        self.chips.anywhere()
    }
    /// Channels that left the list take their chips along.
    pub(crate) fn retain_chips(&mut self) {
        self.chips.retain(&self.shell.order);
    }
    /// The words a reader hears for a chip's status: its place, the state
    /// and how far its upload has gone.
    pub(crate) fn chip_words(&self, n: usize) -> Option<String> {
        let chip = self.chips.list(self.active).get(n)?;
        let place = tr_fmt!("Załącznik {}", "Attachment {}", "Anhang {}", n + 1);
        Some(match chip.progress() {
            Some(done) => format!("{place}: {} {}%", chip.status(), (done * 100.).round()),
            None => format!("{place}: {}", chip.status()),
        })
    }
    pub(crate) fn paint_chips(&self, s: &mut Surface) {
        let strip = self.chip_strip();
        let list = self.chips.list(self.active);
        for placed in &strip.chips {
            let Some(chip) = list.get(placed.n) else {
                continue;
            };
            let f = placed.frame;
            s.rounded(f, 10, PANEL);
            s.border(f, 10, 1, self.role_tint(4, 15));
            let tile = Rect::new(
                f.x + 9,
                f.y + (f.height as i32 - TILE as i32) / 2,
                TILE,
                TILE,
            );
            s.rounded(tile, 6, OVER);
            let badge = chip.badge();
            draw(
                s,
                tile.x + (TILE as i32 - width(&badge, 10) as i32) / 2,
                tile.y + 11,
                &badge,
                10,
                LILAC,
            );
            let copy_x = tile.x + TILE as i32 + 8;
            let button = placed.retry.map_or(placed.remove.x, |r| r.x);
            let copy_end = (button - 8).min(copy_x + COPY as i32);
            let copy_height = NAME + STATUS * placed.status.len() as u32;
            let mut y = f.y + (f.height as i32 - copy_height as i32) / 2;
            crate::room_header::elide(s, copy_x, y, copy_end, &chip.name, 12, INK);
            y += NAME as i32;
            let tone = if chip.failed() { RED } else { DIM };
            for line in &placed.status {
                draw(s, copy_x, y, line, 11, tone);
                y += STATUS as i32;
            }
            if let Some(r) = placed.retry {
                let c = Control::Chip(placed.n, Part::Retry);
                if self.focus.hovered == Some(c) {
                    s.rounded(r, 6, OVER)
                }
                if self.focus.focused == Some(c) {
                    s.border(r, 6, 2, LILAC)
                }
                let label = web!("attachment.retry");
                draw(
                    s,
                    r.x + (r.width as i32 - width(label, 11) as i32) / 2,
                    r.y + (r.height as i32 - 14) / 2,
                    label,
                    11,
                    LILAC,
                );
            }
            let c = Control::Chip(placed.n, Part::Remove);
            let x = placed.remove;
            let hover = self.focus.hovered == Some(c);
            let mark = Rect::new(
                x.x + (x.width as i32 - 20) / 2,
                x.y + (x.height as i32 - 20) / 2,
                20,
                20,
            );
            if hover {
                s.rounded(mark, 6, OVER)
            }
            if self.focus.focused == Some(c) {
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
            // How far the upload is, along the chip's lower edge: the web
            // only says it is under way.
            if let Some(done) = chip.progress() {
                let track = Rect::new(f.x + 10, f.y + f.height as i32 - 4, f.width - 20, 2);
                s.rounded(track, 1, OVER);
                let fill = (f64::from(track.width) * done).round() as u32;
                if fill > 0 {
                    s.rounded(Rect::new(track.x, track.y, fill, 2), 1, LILAC);
                }
            }
        }
        if let Some(r) = strip.more_at {
            s.rounded(r, 10, PANEL);
            s.border(r, 10, 1, self.role_tint(4, 15));
            let label = format!("+{}", strip.more);
            draw(
                s,
                r.x + (r.width as i32 - width(&label, 12) as i32) / 2,
                r.y + (r.height as i32 - 16) / 2,
                &label,
                12,
                BODY,
            );
        }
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
