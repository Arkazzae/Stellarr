//! A voice message made in the box of the open field, as the web's
//! `VoiceRecorder` makes it: it records at once, draws what it hears, can
//! be listened to, and goes out like a file. The row belongs to its field
//! and leaves with it, while a message already sent still arrives.
use super::chips::Place;
use super::*;
use crate::accessibility::{Snapshot, live::Line};
use accesskit::Live;
use stellarr_client::{
    chat_ops::{ResultView, uploads::Source},
    voice::memo::{BARS, Clip, Fault, Playback, Recording, SECONDS},
};
use stellarr_ui::motion::{Curve, STANDARD, Timing};

/// How often the scene looks at a recording: twice for each of its levels.
const LOOK_MS: u64 = 40;
/// How often a browser moves a playhead (`timeupdate`).
const PLAY_MS: u64 = 250;
/// `LIMIT_WARNING_SECONDS`.
const WARNING: f64 = 30.;
/// The transitions of `.voice-rec-wave i`.
const GROW: Timing = Timing::new(80, Curve::Linear);
const FILL: Timing = Timing::new(120, STANDARD);

/// A button of the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Knob {
    /// The × of a recording, the bin of a finished one.
    Drop,
    Play,
    Stop,
    Send,
    Retry,
}

#[derive(Default)]
pub(crate) struct Tapes {
    /// The recording in the box of the open field.
    row: Option<Row>,
    /// Messages on their way, each to the field it was made in.
    out: Vec<Out>,
}
struct Row {
    place: Place,
    phase: Phase,
    /// Up to [BARS] levels, the newest last, or the whole take's.
    levels: Vec<f32>,
    /// Seconds recorded, or the playhead.
    time: f64,
    error: &'static str,
    /// When to look at the microphone or the player next.
    next: u64,
}
enum Phase {
    Opening(Recording),
    Taping(Recording),
    Review(Review),
    Failed,
}
struct Review {
    clip: Clip,
    play: Option<Playback>,
    /// The file on the server, kept for another try at posting it.
    file: Option<String>,
    /// The message in [Tapes::out] while it is on its way.
    sending: Option<u64>,
}
struct Out {
    chip: u64,
    place: Place,
    reply: Option<String>,
    file: Option<String>,
    posted: bool,
}

/// Seconds as the web's `formatMediaTime`.
fn clock(seconds: f64) -> String {
    let whole = seconds.max(0.) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

impl Row {
    fn site(&self) -> Site {
        if self.place.thread.is_some() {
            Site::Thread
        } else {
            Site::Channel
        }
    }
    fn sending(&self) -> bool {
        matches!(&self.phase, Phase::Review(r) if r.sending.is_some())
    }
    fn playing(&self) -> bool {
        matches!(&self.phase, Phase::Review(r) if r.play.is_some())
    }
    /// The end of the ten minutes is near.
    fn near(&self) -> bool {
        matches!(self.phase, Phase::Taping(_)) && SECONDS - self.time <= WARNING
    }
    fn words(&self) -> std::borrow::Cow<'static, str> {
        match &self.phase {
            Phase::Opening(_) => web!("voice.opening").into(),
            Phase::Taping(_) if self.near() => {
                let left = clock(SECONDS - self.time);
                tr_fmt!("Zostało {}", "{} remaining", "{} übrig", left).into()
            }
            Phase::Taping(_) => web!("voice.recording").into(),
            Phase::Review(_) if self.sending() => web!("recorder.sending").into(),
            Phase::Review(_) => web!("voice.recordingReady").into(),
            Phase::Failed => web!("recorder.unavailable").into(),
        }
    }
    /// The playhead while it moves, else how long the recording is.
    fn shown(&self) -> f64 {
        match &self.phase {
            Phase::Review(r) if r.play.is_none() => r.clip.seconds(),
            _ => self.time,
        }
    }
    fn knobs(&self) -> &'static [Knob] {
        match self.phase {
            Phase::Opening(_) => &[Knob::Drop],
            Phase::Taping(_) => &[Knob::Drop, Knob::Stop],
            Phase::Review(_) => &[Knob::Drop, Knob::Play, Knob::Send],
            Phase::Failed => &[Knob::Drop, Knob::Retry],
        }
    }
    /// The bars behind the playhead.
    fn played(&self) -> usize {
        match &self.phase {
            Phase::Review(r) if r.clip.seconds() > 0. => {
                (self.time / r.clip.seconds() * self.levels.len() as f64).round() as usize
            }
            _ => 0,
        }
    }
    /// `.voice-rec-error` under the row: 12 px at 1.45, ten under it.
    fn told(&self, width: u32) -> u32 {
        if self.error.is_empty() {
            return 0;
        }
        let lines = Face::regular(12).line_count(self.error, width.saturating_sub(26));
        12 + (lines * 174).div_ceil(10)
    }
}

/// The row inside its box.
struct Laid {
    knobs: Vec<(Knob, Rect)>,
    /// Where the dot and the words begin.
    said: i32,
    wave: Rect,
    clock: i32,
    /// The band its parts are centred in.
    top: i32,
    size: u32,
}

impl ChatScene {
    /// Whether the channel's box holds a recording instead of its field.
    pub(crate) fn taping(&self) -> bool {
        self.tape_in(Site::Channel).is_some()
    }
    pub(crate) fn taping_thread(&self) -> bool {
        self.tape_in(Site::Thread).is_some()
    }
    fn tape_in(&self, site: Site) -> Option<&Row> {
        self.tapes.row.as_ref().filter(|r| r.site() == site)
    }
    /// A voice message goes alone: not beside words or files, nor while
    /// another message is on its way.
    pub(crate) fn recorder_available(&self) -> bool {
        self.recorder_off().is_none()
            && self.chip_place().is_some()
            && self.tapes.row.is_none()
            && self
                .live
                .as_ref()
                .is_some_and(|l| l.pending[self.active].is_none())
    }
    /// Why the microphone does nothing here, in the web's words.
    pub(super) fn recorder_off(&self) -> Option<&'static str> {
        let place = self.chip_place()?;
        let draft = if place.thread.is_some() {
            self.thread_draft()
        } else {
            Some(&self.room().draft)
        };
        let words = draft.is_some_and(|d| !d.body.trim().is_empty());
        if words || self.chips.any(&place) {
            Some(web!("composer.voiceMustBeSeparate"))
        } else if self.voice.is_none() {
            Some(web!("composer.recordingUnavailable"))
        } else {
            None
        }
    }
    /// A finished recording waits in the box to be heard or sent.
    pub(super) fn reviewing_tape(&self) -> bool {
        let row = self.tapes.row.as_ref();
        row.is_some_and(|r| matches!(r.phase, Phase::Review(_)))
    }
    /// Starts a recording in the box of the open field.
    pub(crate) fn open_recorder(&mut self) {
        if !self.recorder_available() {
            return;
        }
        let Some(place) = self.chip_place() else {
            return;
        };
        self.shell.format = false;
        self.tapes.row = Some(Row {
            place,
            phase: Phase::Failed,
            levels: Vec::new(),
            time: 0.,
            error: "",
            next: 0,
        });
        self.start_tape();
        self.focus.focused = None;
        self.chips_moved();
    }
    fn start_tape(&mut self) {
        let Some(voice) = &self.voice else {
            return;
        };
        let tape = voice.record();
        self.put_tape(tape);
    }
    /// Puts what the microphone gave in the row.
    pub(super) fn put_tape(&mut self, tape: Result<Recording, Fault>) {
        let Some(row) = &mut self.tapes.row else {
            return;
        };
        row.levels.clear();
        (row.time, row.next, row.error) = (0., 0, "");
        match tape {
            Ok(tape) => row.phase = Phase::Opening(tape),
            Err(fault) => row.fail(fault),
        }
    }
    pub(crate) fn press_tape(&mut self, knob: Knob) {
        let Some(row) = &mut self.tapes.row else {
            return;
        };
        match (knob, &mut row.phase) {
            (Knob::Drop, _) => return self.close_tape(),
            (Knob::Stop, Phase::Taping(tape)) => {
                tape.stop();
                row.next = 0;
            }
            (Knob::Retry, Phase::Failed) => self.start_tape(),
            (Knob::Play, Phase::Review(_)) => self.play_tape(),
            (Knob::Send, Phase::Review(_)) => self.send_tape(),
            _ => {}
        }
        self.tape_changed();
    }
    /// Lays the box out again. A key that pressed a button which left stays
    /// in the row, and never on Send, which nobody chose.
    fn tape_changed(&mut self) {
        if let Some(row) = &self.tapes.row {
            let knobs = row.knobs();
            let next = if knobs.contains(&Knob::Play) {
                Knob::Play
            } else {
                Knob::Drop
            };
            let gone = |k: Knob| !knobs.contains(&k);
            if matches!(self.focus.focused, Some(Control::Tape(k)) if gone(k)) {
                self.focus.focused = Some(Control::Tape(next))
            }
            self.keep_thread_tape(gone, next);
        }
        self.chips_moved();
    }
    /// The recording leaves, and the keys go back to the field.
    pub(crate) fn close_tape(&mut self) {
        let Some(row) = self.tapes.row.take() else {
            return;
        };
        if row.place.thread.is_none() {
            self.focus.focused = Some(Control::Input);
        } else {
            self.leave_thread_tape();
        }
        self.chips_moved();
    }
    /// A recording leaves with its field, as the web's row is unmounted.
    pub(crate) fn settle_tape(&mut self) {
        let Some(row) = &self.tapes.row else {
            return;
        };
        if self.chip_place().as_ref() != Some(&row.place) {
            self.tapes.row = None;
            if matches!(self.focus.focused, Some(Control::Tape(_))) {
                self.focus.focused = None
            }
            self.chips_moved();
        } else if self.taping() && self.focus.focused == Some(Control::Input) {
            // There is no field to write in meanwhile.
            self.focus.focused = None
        }
    }
    fn play_tape(&mut self) {
        let (Some(voice), Some(row)) = (&self.voice, &mut self.tapes.row) else {
            return;
        };
        let Phase::Review(review) = &mut row.phase else {
            return;
        };
        if review.sending.is_some() || review.play.take().is_some() {
            return;
        }
        match voice.play_clip(review.clip.clone(), row.time) {
            Ok(play) => {
                review.play = Some(play);
                row.next = 0;
            }
            Err(_) => row.error = web!("recorder.previewFailed"),
        }
    }
    fn send_tape(&mut self) {
        let Some(row) = &mut self.tapes.row else {
            return;
        };
        let Phase::Review(review) = &mut row.phase else {
            return;
        };
        if review.sending.is_some() {
            return;
        }
        if self.chips.any(&row.place) {
            row.error = web!("recorder.sendFailed");
            return;
        }
        row.error = "";
        let place = row.place.clone();
        // A take the server already has is only posted again.
        let chip = match review.file {
            Some(_) => self.chips.number(),
            None => self
                .chips
                .upload(place.room, Source::Voice(review.clip.clone())),
        };
        review.sending = Some(chip);
        let answered = self.rooms[place.room]
            .mode
            .as_ref()
            .map(|Mode::Reply(id, _)| id.clone());
        self.tapes.out.push(Out {
            chip,
            reply: place.thread.clone().or(answered),
            place,
            file: review.file.clone(),
            posted: false,
        });
    }
    /// The server's word on a recording's upload. False when it is not one.
    pub(crate) fn tape_result(&mut self, view: &ResultView) -> bool {
        let (chip, file) = match view {
            ResultView::ChipProgress { chip, .. } => (*chip, None),
            ResultView::ChipReady { chip, file } => (*chip, Some(Ok(file.id.clone()))),
            ResultView::ChipFailed { chip, .. } => (*chip, Some(Err(()))),
            _ => return false,
        };
        let Some(n) = self.tapes.out.iter().position(|o| o.chip == chip) else {
            return false;
        };
        match file {
            None => {}
            Some(Ok(id)) => self.tapes.out[n].file = Some(id),
            Some(Err(())) => self.settle_out(n, false),
        }
        true
    }
    /// Posts the next recording the server has, once its room sends nothing
    /// else.
    pub(crate) fn post_tape(&mut self) {
        let Some(l) = &mut self.live else {
            return;
        };
        let Some(out) = self.tapes.out.iter_mut().find(|o| {
            !o.posted
                && o.file.is_some()
                && l.pending.get(o.place.room).is_some_and(|p| p.is_none())
        }) else {
            return;
        };
        out.posted = true;
        let room = out.place.room;
        l.pending[room] = Some(String::new());
        self.action = Some(Action::Files {
            room,
            reply: out.reply.clone(),
            content: String::new(),
            files: out.file.clone().into_iter().collect(),
        });
    }
    /// The answer to a post, when it was a recording's.
    pub(crate) fn tape_posted(&mut self, room: usize, confirmed: bool) -> bool {
        let post = |o: &Out| o.posted && o.place.room == room;
        let Some(n) = self.tapes.out.iter().position(post) else {
            return false;
        };
        self.settle_out(n, confirmed);
        true
    }
    fn settle_out(&mut self, n: usize, confirmed: bool) {
        let out = self.tapes.out.remove(n);
        let row = self.tapes.row.as_mut().and_then(|row| {
            let Phase::Review(review) = &mut row.phase else {
                return None;
            };
            (review.sending == Some(out.chip)).then_some((review, &mut row.error))
        });
        let here = row.is_some();
        if !confirmed {
            match row {
                Some((review, error)) => {
                    review.sending = None;
                    review.file = out.file;
                    *error = web!("recorder.sendFailed");
                }
                None => self.field_notice(&out.place, live::unsent(false)),
            }
            return self.chips_moved();
        }
        let room = out.place.room;
        if out.place.thread.is_some() {
            self.replied(room)
        } else {
            let room = &mut self.rooms[room];
            if matches!(&room.mode, Some(Mode::Reply(id, _)) if Some(id) == out.reply.as_ref()) {
                room.cancel()
            }
        }
        if here {
            self.close_tape()
        } else {
            self.chips_moved()
        }
    }
    /// Whether a recording is being made, or waits to be sent.
    pub(crate) fn tape_open(&self) -> bool {
        let tape = |row: &Row| !matches!(row.phase, Phase::Failed) && !row.sending();
        self.tapes.row.as_ref().is_some_and(tape)
    }
    /// Whether a voice message is still on its way, which a new session or
    /// server would cut off.
    pub fn tapes_waiting(&self) -> bool {
        !self.tapes.out.is_empty()
    }
    /// Moves the bars, the clock and the playhead on. True when they moved.
    pub(crate) fn tick_tape(&mut self, now: u64) -> bool {
        self.settle_tape();
        let Some(row) = &mut self.tapes.row else {
            return false;
        };
        if now < row.next {
            return false;
        }
        let moved = row.look(now);
        if moved == Moved::Phase {
            self.tape_changed()
        }
        moved != Moved::Nothing
    }
    pub(crate) fn tape_deadline(&self) -> Option<u64> {
        let row = self.tapes.row.as_ref()?;
        let runs = matches!(row.phase, Phase::Opening(_) | Phase::Taping(_)) || row.playing();
        runs.then_some(row.next)
    }
    /// How high a box `width` wide is with a recording in it.
    pub(crate) fn tape_height(&self, width: u32) -> Option<u32> {
        let row = self.tapes.row.as_ref()?;
        let fit = self.fit();
        let (around, least) = fit.frame();
        Some((around + fit.buttons().0 + row.told(width)).max(least))
    }
    fn lay_tape(&self, row: &Row, frame: Rect) -> Laid {
        // `@media (max-width:479px)`.
        let small = self.geometry.w < 480;
        let gap = if small { 6 } else { 10 };
        let size = self.fit().buttons().0;
        let high = size + row.told(frame.width);
        let top = frame.y + (frame.height as i32 - high as i32) / 2;
        let mid = |h: u32| top + (size as i32 - h as i32) / 2;
        let disc = |x| Rect::new(x, mid(size), size, size);
        let mut start = frame.x + 11;
        let mut end = frame.x + frame.width as i32 - 11;
        let mut knobs = vec![(Knob::Drop, disc(start))];
        start += size as i32 + gap;
        match row.phase {
            Phase::Opening(_) => {}
            Phase::Taping(_) => knobs.push((Knob::Stop, disc(end - size as i32))),
            Phase::Review(_) => {
                knobs.push((Knob::Play, disc(start)));
                start += size as i32 + gap;
                knobs.push((Knob::Send, disc(end - size as i32)));
            }
            Phase::Failed => {
                let w = Face::regular(12).width(web!("common.retry")) + 22;
                let h = size.min(if size > 34 { 44 } else { 32 });
                knobs.push((Knob::Retry, Rect::new(end - w as i32, mid(h), w, h)));
            }
        }
        if let [_, .., (knob, last)] = knobs[..] {
            // `.composer .send` has a margin of its own.
            end = last.x - gap - if knob == Knob::Send { 2 } else { 0 }
        }
        let clock = end - tape_face(small).width(&clock(row.shown())) as i32;
        let end = clock - gap;
        let mut wave = start;
        if matches!(row.phase, Phase::Taping(_)) {
            wave += 8
        }
        if !small {
            let dot = if wave > start { 7 } else { 0 };
            wave += dot + Face::regular(12).width(&row.words()) as i32
        }
        wave += if small { 8 } else { 12 };
        Laid {
            knobs,
            said: start,
            wave: Rect::new(wave, mid(24), (end - wave).max(56) as u32, 24),
            clock,
            top,
            size,
        }
    }
    /// The buttons of the row in a box at `frame`, in their order.
    pub(crate) fn tape_knobs(&self, frame: Rect) -> Vec<(Control, Rect)> {
        let Some(row) = &self.tapes.row else {
            return Vec::new();
        };
        let laid = self.lay_tape(row, frame).knobs.into_iter();
        laid.map(|(k, r)| (Control::Tape(k), r)).collect()
    }
    pub(crate) fn tape_name(&self, knob: Knob) -> &'static str {
        let row = self.tapes.row.as_ref();
        match knob {
            Knob::Drop if self.reviewing_tape() => web!("recorder.deleteRecording"),
            Knob::Drop => web!("recorder.cancelVoiceMessage"),
            Knob::Play if row.is_some_and(Row::playing) => web!("recorder.pausePreview"),
            Knob::Play => web!("recorder.playPreview"),
            Knob::Stop => web!("recorder.finish"),
            Knob::Send if row.is_some_and(Row::sending) => web!("recorder.sending"),
            Knob::Send => web!("recorder.sendVoiceMessage"),
            Knob::Retry => web!("common.retry"),
        }
    }
    /// What a reader hears of the row in the box: its phase, and what went
    /// wrong.
    pub(crate) fn accessible_tape(&self, tree: &mut Snapshot) {
        let Some(row) = &self.tapes.row else {
            return;
        };
        tree.live(Line::Tape, row.words(), Live::Polite);
        if !row.error.is_empty() {
            tree.live(Line::TapeError, row.error, Live::Assertive)
        }
    }
    /// `.composer-box.voice-mode` and the row in it. `within` is whether the
    /// keyboard is on one of its buttons.
    pub(crate) fn paint_tape(
        &self,
        s: &mut Surface,
        frame: Rect,
        within: bool,
        look: impl Fn(Knob, Rect) -> Look,
    ) {
        let Some(row) = &self.tapes.row else {
            return;
        };
        let tones = &self.appearance.tones;
        let site = row.site();
        let laid = self.lay_tape(row, frame);
        let taping = matches!(row.phase, Phase::Taping(_));
        let edge = if taping {
            tones.accent_quiet
        } else if within {
            LINE
        } else {
            tones.line_subtle
        };
        s.rounded(frame, 16, FIELD);
        let edge = s.ease("tape.edge", site, edge, FAST);
        s.border(frame, 16, 1, edge);
        for &(knob, r) in &laid.knobs {
            self.paint_knob(s, row, knob, r, look(knob, r))
        }
        let small = self.geometry.w < 480;
        let mut x = laid.said;
        if taping {
            let y = laid.top + (laid.size as i32 - 8) / 2;
            s.rounded(Rect::new(x, y, 8, 8), 4, RED);
            x += 15;
        }
        let y = LineBox::centred(12, laid.top, laid.size);
        if !small {
            Face::regular(12).draw(s, x, y, &row.words(), BODY);
        }
        self.paint_wave(s, row, laid.wave, small);
        let color = if row.near() { RED } else { DIM };
        let face = tape_face(small);
        let y = LineBox::centred(face.size(), laid.top, laid.size);
        face.draw(s, laid.clock, y, &clock(row.shown()), color);
        if !row.error.is_empty() {
            let top = laid.top + laid.size as i32 + 10;
            let width = frame.width.saturating_sub(26);
            for (i, line) in Face::regular(12).wrap(row.error, width).enumerate() {
                let y = LineBox::below(12, 1740, top, 1740 * i as i32);
                Face::regular(12).draw(s, frame.x + 13, y, line, RED);
            }
        }
    }
    fn paint_knob(&self, s: &mut Surface, row: &Row, knob: Knob, r: Rect, look: Look) {
        let tones = &self.appearance.tones;
        let site = row.site();
        let hot = look.hover && !row.sending();
        let (back, ink) = match knob {
            Knob::Send => {
                let go = if row.sending() {
                    Go::Sending
                } else {
                    Go::Ready
                };
                return self.paint_send(s, r, look, go);
            }
            Knob::Drop if look.hover => (OVER, RED),
            Knob::Drop => (Color::default(), DIM),
            Knob::Play if hot => (OVER, LILAC),
            Knob::Play => (tones.accent_soft, LILAC),
            Knob::Stop if look.hover => (tones.line_subtle, INK),
            Knob::Stop => (OVER, INK),
            Knob::Retry if look.hover => (OVER, INK),
            Knob::Retry => (Color::default(), BODY),
        };
        let back = s.ease("tape.back", (site, knob), back, FAST);
        let ink = s.ease("tape.ink", (site, knob), ink, FAST);
        let radius = if knob == Knob::Retry { 6 } else { r.width / 2 };
        let pose = Pose::faded(if knob == Knob::Play && row.sending() {
            0.55
        } else {
            1.
        });
        s.group(pose, r, |s| {
            s.rounded(r, radius, back);
            let mut mark = |name, size: u32| {
                let at = |side: i32, long: u32| side + (long - size).div_ceil(2) as i32;
                icon(s, name, at(r.x, r.width), at(r.y, r.height), size, ink)
            };
            match knob {
                Knob::Drop if matches!(row.phase, Phase::Review(_)) => mark("trash", 17),
                Knob::Drop => mark("x", 17),
                Knob::Play if row.playing() => mark("pause", 13),
                Knob::Play => mark("play", 13),
                _ => {}
            }
            if knob == Knob::Stop {
                let at = |side: i32, long: u32| side + (long as i32 - 10) / 2;
                let square = Rect::new(at(r.x, r.width), at(r.y, r.height), 10, 10);
                s.rounded(square, 2, ink)
            }
            if knob == Knob::Retry {
                let line = if look.hover { tones.line_strong } else { LINE };
                s.border(r, radius, 1, line);
                let words = web!("common.retry");
                let y = LineBox::centred(12, r.y, r.height);
                Face::regular(12).draw(s, r.x + 11, y, words, ink);
            }
        });
        if look.focus {
            if knob == Knob::Retry {
                self.rail_ring(s, r, radius, 2, false)
            } else {
                self.ring(s, r)
            }
        }
    }
    /// The bars: a tape that grows in from the right while it is recorded,
    /// and the whole take over the row once it is done.
    fn paint_wave(&self, s: &mut Surface, row: &Row, r: Rect, small: bool) {
        let site = row.site();
        let taping = matches!(row.phase, Phase::Taping(_));
        let whole = matches!(row.phase, Phase::Review(_));
        let count = row.levels.len();
        let played = row.played();
        let thin = if small { 1. } else { 2. };
        // A bar's width and the way to the next, as the flex row gives them.
        let room = r.width as f32;
        let (wide, step) = if whole && count > 1 {
            let gaps = (count - 1) as f32;
            let wide = ((room - gaps) / count as f32).clamp(1., thin);
            (wide, ((room - wide) / gaps).max(wide + 1.))
        } else {
            (thin, thin + 1.)
        };
        s.with_clip(r, |s| {
            for (i, level) in row.levels.iter().enumerate() {
                let x = if whole {
                    i as f32 * step
                } else {
                    room - wide - (count - 1 - i) as f32 * step
                };
                let high = 3. + (level * 19.).round();
                let high = s.ease("tape.bar", (site, i), high, GROW).round();
                let color = if taping || i < played {
                    BRAND
                } else {
                    self.appearance.tones.line_strong
                };
                let mut color = s.ease("tape.fill", (site, i), color, FILL);
                if x <= -wide || x >= room {
                    continue;
                }
                if taping {
                    // The mask: clear at the left edge, whole from 55 %.
                    let seen = ((x + wide / 2.) / (room * 0.55)).clamp(0., 1.);
                    let alpha = (f32::from(color.a) * seen).round() as u8;
                    color = Color::rgba(color.r, color.g, color.b, alpha);
                }
                let left = x.round() as i32;
                let bar = Rect::new(
                    r.x + left,
                    r.y + (r.height as i32 - high as i32) / 2,
                    ((x + wide).round() as i32 - left).max(1) as u32,
                    high as u32,
                );
                s.rounded(bar, 1, color);
            }
        });
    }
}

/// `.voice-rec-time`.
fn tape_face(small: bool) -> Face {
    Face::regular(if small { 11 } else { 12 }).tabular()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Moved {
    Nothing,
    /// Bars, clock or playhead.
    On,
    /// The row has other buttons, or something to say.
    Phase,
}
impl Row {
    fn fail(&mut self, fault: Fault) {
        self.phase = Phase::Failed;
        self.error = match fault {
            Fault::Closed => web!("voice.microphoneNotWorking"),
            Fault::Broken => web!("recorder.interrupted"),
            Fault::Short => web!("recorder.tooShort"),
        };
    }
    fn look(&mut self, now: u64) -> Moved {
        self.next = now + LOOK_MS;
        match &mut self.phase {
            Phase::Opening(tape) | Phase::Taping(tape) => {
                let new = tape.levels();
                let mut moved = if new.is_empty() {
                    Moved::Nothing
                } else {
                    Moved::On
                };
                self.levels.extend(new);
                let old = self.levels.len().saturating_sub(BARS);
                self.levels.drain(..old);
                self.time = tape.elapsed();
                let open = tape.open();
                match tape.poll() {
                    Some(Ok(take)) => {
                        self.time = 0.;
                        self.levels = take.peaks;
                        self.phase = Phase::Review(Review {
                            clip: take.clip,
                            play: None,
                            file: None,
                            sending: None,
                        });
                        return Moved::Phase;
                    }
                    Some(Err(fault)) => {
                        self.fail(fault);
                        return Moved::Phase;
                    }
                    None => {}
                }
                if open && matches!(self.phase, Phase::Opening(_)) {
                    let was = std::mem::replace(&mut self.phase, Phase::Failed);
                    if let Phase::Opening(tape) = was {
                        self.phase = Phase::Taping(tape)
                    }
                    moved = Moved::Phase
                }
                moved
            }
            Phase::Review(review) => {
                let Some(play) = &mut review.play else {
                    return Moved::Nothing;
                };
                let long = review.clip.seconds();
                self.time = play.position().min(long);
                let left = ((long - self.time) * 1000.) as u64;
                self.next = now + left.clamp(LOOK_MS, PLAY_MS);
                if let Some(end) = play.poll() {
                    review.play = None;
                    self.time = 0.;
                    if end.is_err() {
                        self.error = web!("recorder.previewFailed")
                    }
                    return Moved::Phase;
                }
                Moved::On
            }
            Phase::Failed => Moved::Nothing,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
