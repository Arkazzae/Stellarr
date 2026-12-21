//! The soundboard pane, as the web's: the server's sounds in their order,
//! each heard, edited or removed from its row and carried by its handle; a
//! page of its own for one sound with its symbol, name and the stretch of
//! the recording that plays; and the two playback rules. The page opens once
//! the recording is decoded, so the waveform is there from the start.
use super::frame::{Frame, Paint};
use super::panes::{Block, Button, Control, Mark, Tone, button, edit};
use super::sorting::Sort;
use super::*;
use stellarr_client::voice::board::{
    self, Edit, Request as Board, Source as Recording, View as BoardView, Waveform,
};
use stellarr_client::voice::memo::Playback;

/// The shortest and longest clip, and one arrow key's step, in seconds.
const MIN_CLIP: f64 = 0.15;
pub(super) const MAX_CLIP: f64 = 15.;
const NUDGE: f64 = 0.05;
/// The name's limit, in UTF-16 units as the web and the API count it.
pub(super) const NAME_LIMIT: usize = 32;
const GLYPH_LIMIT: usize = 16;
const DEFAULT_GLYPH: &str = "🔊";

/// One sound on its own page: a file being added or a saved sound being
/// trimmed again, with the edits so far. Its name is the pane's first own
/// field.
pub(super) struct SoundDraft {
    pub id: Option<String>,
    pub file: Option<PathBuf>,
    pub glyph: String,
    pub start: f64,
    pub end: f64,
    /// The decoded recording; the page opens once it is here.
    pub wave: Option<Arc<Waveform>>,
    /// Whether the symbol's emoji grid is open.
    pub picking: bool,
    /// The part of the waveform the pointer holds, with where it was
    /// grabbed and the selection then.
    pub grab: Option<(Edge, i32, f64, f64)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edge {
    Start,
    End,
    /// The kept stretch, moved whole.
    Selection,
}
/// What the pane plays now: a saved sound by its ID, or the draft.
pub(super) struct Playing {
    pub id: Option<String>,
    /// The local playback, or none while the call's output plays it.
    handle: Option<Playback>,
    /// When the clip ends in the call's output.
    pub(super) ends: std::time::Instant,
    /// When the scene next looks at the clip, in scene time: zero until
    /// the scene next moves on, see [ChatScene::sound_deadline].
    next: u64,
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}
/// Seconds as the web writes them: one decimal in the locale's way.
pub(super) fn seconds(value: f64) -> String {
    let text = format!("{:.1}", value.max(0.));
    let text = match language::current() {
        language::Locale::En => text,
        _ => text.replace('.', ","),
    };
    format!("{text} s")
}
/// A file's name without its extension, cut to the name's limit.
fn file_name(path: &std::path::Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().trim().to_owned())
        .unwrap_or_default();
    let mut name = String::new();
    for c in stem.chars() {
        if units(&name) + c.len_utf16() > NAME_LIMIT {
            break;
        }
        name.push(c);
    }
    name
}

impl SoundDraft {
    /// Moves one end of the kept stretch, keeping the clip between its
    /// shortest and longest and inside the recording.
    fn move_edge(&mut self, edge: Edge, value: f64) {
        let duration = self.wave.as_ref().map_or(0., |w| w.duration);
        match edge {
            Edge::Start => {
                self.start = (value.min(self.end - MIN_CLIP))
                    .max(self.end - MAX_CLIP)
                    .max(0.)
            }
            Edge::End => {
                self.end = (value.max(self.start + MIN_CLIP))
                    .min(self.start + MAX_CLIP)
                    .min(duration)
            }
            Edge::Selection => {}
        }
    }
    /// Moves the kept stretch whole, from where it was.
    fn move_selection(&mut self, start: f64, end: f64, delta: f64) {
        let duration = self.wave.as_ref().map_or(0., |w| w.duration);
        let length = end - start;
        let next = (start + delta).min((duration - length).max(0.)).max(0.);
        self.start = next;
        self.end = next + length;
    }
}

impl ChatScene {
    fn sound_board(&self) -> Option<&board::Board> {
        self.sheet.board.as_deref()
    }
    fn may_manage_sounds(&self) -> bool {
        self.sound_board().is_some_and(|b| b.can_manage)
    }
    pub(super) fn soundboard_pane(&self, b: &mut Vec<Block>) {
        let Some(board) = self.sound_board() else {
            return self.sheet.unread(web!("srv.sounds.title"), b);
        };
        let manage = board.can_manage;
        if !manage {
            b.push(Block::Note(web!("settings.soundboardUnsupported").into()))
        }
        if let Some(d) = &self.sheet.sound
            && let Some(wave) = &d.wave
        {
            return self.sound_page(d, wave, b);
        }
        let busy =
            self.sheet.busy() || self.sheet.sound.is_some() || self.sheet.waiting(Wait::Wave);
        b.push(Block::Section(tr_fmt!(
            "{} · {}",
            "{} · {}",
            "{} · {}",
            web!("srv.sounds.title"),
            board.sounds.len()
        )));
        if board.sounds.is_empty() {
            b.push(Block::Note(web!("srv.sounds.empty").into()))
        }
        for sound in &board.sounds {
            let playing = self
                .sheet
                .playing
                .as_ref()
                .is_some_and(|p| p.id.as_ref() == Some(&sound.id));
            let mut buttons = vec![button(
                if playing {
                    web!("settings.soundPreviewStop")
                } else {
                    web!("settings.soundPreview")
                },
                Act::PlaySound(sound.id.clone()),
                Tone::Plain,
            )];
            if manage && !busy {
                buttons.push(button(
                    edit(),
                    Act::EditSound(sound.id.clone()),
                    Tone::Plain,
                ));
                buttons.push(button(
                    web!("common.remove"),
                    Act::RemoveSound(sound.id.clone(), sound.name.clone()),
                    Tone::Danger,
                ));
            }
            let row = Block::Item {
                mark: Mark::None,
                title: format!("{}  {}", sound.glyph, sound.name),
                detail: seconds(sound.trim_end_seconds - sound.trim_start_seconds),
                tag: None,
                buttons,
            };
            b.push(if manage {
                Block::Sorted(Sort::Sound(sound.id.clone()), Box::new(row))
            } else {
                row
            });
        }
        b.push(Block::Foot(
            web!("srv.sounds.note").into(),
            if manage && !busy {
                vec![button(
                    web!("settings.addSound"),
                    Act::AddSound,
                    Tone::Plain,
                )]
            } else {
                vec![]
            },
        ));
        let rules = &board.settings;
        let switch = |on: bool, act: Act| Control::Switch(on, manage.then_some(act));
        b.push(Block::Section(web!("srv.sounds.playback").into()));
        b.push(Block::Row(
            web!("settings.everyoneCanPlay").into(),
            web!("settings.everyoneCanPlayDetail").into(),
            switch(
                rules.everyone_can_play,
                Act::Rules(!rules.everyone_can_play, rules.rate_limited),
            ),
        ));
        b.push(Block::Row(
            web!("srv.sounds.rateLimit").into(),
            web!("srv.sounds.rateLimitDetail").into(),
            switch(
                rules.rate_limited,
                Act::Rules(rules.everyone_can_play, !rules.rate_limited),
            ),
        ));
    }
    fn sound_page(&self, d: &SoundDraft, wave: &Waveform, b: &mut Vec<Block>) {
        let saving = self.sheet.waiting(Wait::Save);
        b.push(Block::Back(web!("settings.allSounds").into()));
        b.push(Block::Title(
            if d.id.is_none() {
                web!("settings.newSound")
            } else {
                web!("settings.soundEditor")
            }
            .into(),
        ));
        let name = self.sheet.loose.first().map_or("", |f| f.body.as_str());
        b.push(Block::Symbol(
            if d.glyph.is_empty() {
                DEFAULT_GLYPH.into()
            } else {
                d.glyph.clone()
            },
            format!("{}/{NAME_LIMIT}", units(name)),
        ));
        let length = seconds(wave.duration);
        let source = match &d.file {
            None => tr_fmt!("Źródło: {length}", "Source: {length}", "Quelle: {length}"),
            Some(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                tr_fmt!(
                    "Plik: {name}, {length}",
                    "File: {name}, {length}",
                    "Datei: {name}, {length}"
                )
            }
        };
        b.push(Block::Clip {
            source,
            peaks: wave.peaks.clone(),
            start: d.start / wave.duration.max(f64::EPSILON),
            end: d.end / wave.duration.max(f64::EPSILON),
        });
        let previewing = self.sheet.playing.as_ref().is_some_and(|p| p.id.is_none());
        b.push(Block::Times(
            [
                (web!("settings.soundStart"), seconds(d.start)),
                (web!("settings.soundLength"), seconds(d.end - d.start)),
                (web!("settings.soundEnd"), seconds(d.end)),
            ],
            button(
                if previewing {
                    web!("settings.soundPreviewStop")
                } else {
                    web!("settings.soundPreview")
                },
                Act::PreviewDraft,
                Tone::Plain,
            ),
        ));
        let save: Button = button(
            if saving {
                web!("common.saving")
            } else {
                web!("settings.soundSave")
            },
            Act::SaveSound,
            Tone::Primary,
        )
        .off(saving);
        b.push(Block::Head(vec![
            button(web!("common.cancel"), Act::CloseSound, Tone::Plain).full(),
            save.full(),
        ]));
    }

    pub(super) fn sound_acts(&mut self, act: Act) {
        // One recording is read at a time, so a late answer cannot land on
        // another sound's page.
        let busy = self.sheet.busy() || self.sheet.waiting(Wait::Wave);
        let manage = self.may_manage_sounds();
        match act {
            Act::AddSound if manage && !busy && self.sheet.sound.is_none() => {
                self.sheet.error.clear();
                self.action = Some(Action::BrowseSound);
            }
            Act::EditSound(id) if manage && !busy && self.sheet.sound.is_none() => {
                let Some(sound) = self
                    .sound_board()
                    .and_then(|b| b.sounds.iter().find(|s| s.id == id))
                    .cloned()
                else {
                    return;
                };
                self.stop_sound();
                self.sheet.error.clear();
                self.sheet.loose = vec![Draft::field(&sound.name)];
                self.sheet.sound = Some(SoundDraft {
                    id: Some(id.clone()),
                    file: None,
                    glyph: sound.glyph,
                    start: sound.trim_start_seconds,
                    end: sound.trim_end_seconds,
                    wave: None,
                    picking: false,
                    grab: None,
                });
                self.sheet_send(Wait::Wave, Op::Waveform(Recording::Sound(id)));
            }
            Act::PlaySound(id) => {
                if self
                    .sheet
                    .playing
                    .as_ref()
                    .is_some_and(|p| p.id.as_ref() == Some(&id))
                {
                    return self.stop_sound();
                }
                if self.sheet.waiting(Wait::Listen) {
                    return;
                }
                self.stop_sound();
                self.sheet.listening = Some(id.clone());
                self.sheet_send(Wait::Listen, Op::Board(Box::new(Board::Preview(id, true))));
            }
            Act::PreviewDraft => {
                if self.sheet.playing.as_ref().is_some_and(|p| p.id.is_none()) {
                    return self.stop_sound();
                }
                let Some(d) = &self.sheet.sound else { return };
                let Some(pcm) = d.wave.as_ref().and_then(|w| w.pcm.cut(d.start, d.end)) else {
                    return;
                };
                self.play_sound(None, pcm);
            }
            Act::SoundGlyph if !self.sheet.waiting(Wait::Save) => {
                let Some(d) = &mut self.sheet.sound else {
                    return;
                };
                d.picking = !d.picking;
                if d.picking {
                    self.emoji.open()
                } else {
                    self.emoji.close()
                }
            }
            Act::SaveSound if manage && !busy => self.save_sound(),
            Act::CloseSound if !self.sheet.waiting(Wait::Save) => self.close_sound(),
            _ => {}
        }
    }
    /// The file the system's picker returned for a new sound.
    pub fn sound_selected(&mut self, path: PathBuf) {
        let s = &self.sheet;
        if !s.open
            || s.pane != Pane::Sounds
            || s.sound.is_some()
            || s.waiting(Wait::Wave)
            || !self.may_manage_sounds()
        {
            return;
        }
        self.stop_sound();
        self.sheet.loose = vec![Draft::field(&file_name(&path))];
        self.sheet.sound = Some(SoundDraft {
            id: None,
            file: Some(path.clone()),
            glyph: DEFAULT_GLYPH.into(),
            start: 0.,
            end: 0.,
            wave: None,
            picking: false,
            grab: None,
        });
        self.sheet_send(Wait::Wave, Op::Waveform(Recording::File(path)));
    }
    /// The decoded recording: the page opens on it, with the clip inside it.
    pub(super) fn wave_read(&mut self, wave: Waveform) {
        let Some(d) = &mut self.sheet.sound else {
            return;
        };
        if d.wave.is_some() {
            return;
        }
        if d.id.is_none() {
            d.end = wave.duration.min(MAX_CLIP);
        } else {
            d.end = d.end.min(wave.duration);
            d.start = d.start.min((d.end - MIN_CLIP).max(0.));
        }
        d.wave = Some(Arc::new(wave));
        self.sheet.scroll = 0;
        self.sheet.focus = None;
    }
    /// A recording that could not be read: the list comes back with why.
    pub(super) fn wave_failed(&mut self) {
        let Some(d) = self.sheet.sound.take() else {
            return;
        };
        self.sheet.loose.clear();
        self.sheet.error = if d.file.is_some() {
            web!("settings.soundReadFailed")
        } else {
            web!("settings.soundWaveformFailed")
        }
        .into();
    }
    fn save_sound(&mut self) {
        let Some(d) = &self.sheet.sound else { return };
        let name = self.sheet.loose.first().map_or("", |f| f.body.trim());
        let glyph = d.glyph.trim();
        if d.wave.is_none()
            || name.is_empty()
            || glyph.is_empty()
            || !d.start.is_finite()
            || !d.end.is_finite()
            || d.end <= d.start
        {
            return;
        }
        let edit = Edit {
            name: name.into(),
            glyph: glyph.into(),
            start_ms: (d.start * 1000.).round() as u32,
            end_ms: (d.end * 1000.).round() as u32,
        };
        let request = match (&d.id, &d.file) {
            (Some(id), _) => Board::Change(id.clone(), edit),
            (None, Some(path)) => Board::Create(path.clone(), edit),
            (None, None) => return,
        };
        if let Some(d) = &mut self.sheet.sound
            && d.picking
        {
            d.picking = false;
            self.emoji.close();
        }
        self.sheet_send(Wait::Save, Op::Board(Box::new(request)));
    }
    /// Leaves the sound's page for the list, dropping its edits.
    pub(super) fn close_sound(&mut self) {
        if let Some(d) = self.sheet.sound.take() {
            if d.picking {
                self.emoji.close();
            }
            self.sheet.loose.clear();
            self.sheet.focus = None;
            self.sheet.scroll = 0;
        }
        if self.sheet.playing.as_ref().is_some_and(|p| p.id.is_none()) {
            self.stop_sound();
        }
    }
    /// Stops the clip the pane plays, and only it, as the web's preview: a
    /// local one ends with its handle, one in the call's output is stopped
    /// there while the room's clips play on.
    pub(super) fn stop_sound(&mut self) {
        if self
            .sheet
            .playing
            .take()
            .is_some_and(|p| p.handle.is_none())
            && let Some(voice) = self.voice.as_mut()
        {
            voice.board_unpreview()
        }
    }
    fn play_sound(&mut self, id: Option<String>, pcm: board::Pcm) {
        self.stop_sound();
        let Some(voice) = self.voice.as_mut() else {
            self.sheet.error = web!("soundboard.playFailed").into();
            return;
        };
        let ends = std::time::Instant::now() + std::time::Duration::from_secs_f64(pcm.seconds());
        // In a call the clip plays through the call's own output.
        match voice.board_preview(pcm) {
            Ok(handle) => {
                self.sheet.playing = Some(Playing {
                    id,
                    handle,
                    ends,
                    next: 0,
                })
            }
            Err(e) => self.sheet.error = language::worker_message(e).into(),
        }
    }
    /// A saved sound's clip, read for its row's play button.
    pub(super) fn sound_heard(&mut self, view: BoardView) {
        let BoardView::Preview(pcm) = view else {
            return;
        };
        let Some(id) = self.sheet.listening.take() else {
            return;
        };
        if self
            .sound_board()
            .is_some_and(|b| b.sounds.iter().any(|s| s.id == id))
        {
            self.play_sound(Some(id), pcm)
        }
    }
    /// The board as the server holds it now: a page open on a sound that
    /// went away, or for someone who may no longer manage sounds, closes.
    pub(super) fn board_read(&mut self, board: board::Board, wait: Wait) {
        let saved = wait == Wait::Save && self.sheet.sound.is_some();
        self.sheet.board = Some(Arc::new(board));
        if saved {
            self.close_sound();
            return;
        }
        self.recheck_sounds();
    }
    pub(super) fn recheck_sounds(&mut self) {
        let Some(board) = self.sheet.board.clone() else {
            return;
        };
        if let Some(p) = &self.sheet.playing
            && let Some(id) = &p.id
            && !board.sounds.iter().any(|s| &s.id == id)
        {
            self.stop_sound();
        }
        let Some(d) = &self.sheet.sound else { return };
        let gone =
            d.id.as_ref()
                .is_some_and(|id| !board.sounds.iter().any(|s| &s.id == id));
        if gone || !board.can_manage {
            self.close_sound();
            if gone {
                self.sheet.error = tr!(
                    "Ten dźwięk usunięto. Zmiany odrzucono.",
                    "This sound was deleted. Changes were discarded.",
                    "Dieser Sound wurde gelöscht. Änderungen verworfen."
                )
                .into();
            }
        }
    }
    /// Ends a clip that finished on its own, and says when to look again.
    pub(crate) fn sound_tick(&mut self, now: u64) {
        let Some(p) = &mut self.sheet.playing else {
            return;
        };
        let left = p.ends.saturating_duration_since(std::time::Instant::now());
        let done = match &mut p.handle {
            Some(handle) => handle.poll(),
            None => left.is_zero().then_some(Ok(())),
        };
        let Some(done) = done else {
            let left = (left.as_micros() as u64).div_ceil(1000);
            p.next = now
                + match p.handle {
                    // The call's output ends the clip on time.
                    None => left.max(1),
                    // A local clip's player can stop early on a device's
                    // error, and its last samples can outlast the clip by
                    // a little: a look each second, then closely once its
                    // time is up.
                    Some(_) if left > 0 => left.min(1000),
                    Some(_) => 20,
                };
            return;
        };
        self.sheet.playing = None;
        if let Err(e) = done {
            self.sheet.error = language::worker_message(e).into();
        }
    }
    /// When the clip the pane plays is next looked at, so an idle window
    /// wakes for its end alone.
    pub(crate) fn sound_deadline(&self) -> Option<u64> {
        self.sheet.playing.as_ref().map(|p| p.next)
    }

    /// Takes the pointer while it holds a part of the waveform, and the
    /// arrow keys while one is focused. False lets the event through.
    pub(super) fn trim_event(&mut self, e: &Event, f: &Frame) -> bool {
        if self.sheet.waiting(Wait::Save) {
            return false;
        }
        let Some(plot) = f.wave else {
            return false;
        };
        let at = |x: i32, duration: f64| (x - plot.x) as f64 / plot.width.max(1) as f64 * duration;
        let focus = match &self.sheet.focus {
            Some(Hit::Trim(edge)) => Some(*edge),
            _ => None,
        };
        let pointer = self.pointer;
        let Some(d) = &mut self.sheet.sound else {
            return false;
        };
        let duration = d.wave.as_ref().map_or(0., |w| w.duration);
        match e {
            Event::Down => {
                let Some(Hit::Trim(edge)) = pointer.and_then(|(x, y)| f.hit(x, y)) else {
                    return false;
                };
                let (x, _) = pointer.unwrap_or_default();
                d.grab = Some((edge, x, d.start, d.end));
                if edge != Edge::Selection {
                    d.move_edge(edge, at(x, duration));
                }
                self.sheet.focus = Some(Hit::Trim(edge));
                true
            }
            Event::Move(x, y) if d.grab.is_some() => {
                let Some((edge, origin, start, end)) = d.grab else {
                    return false;
                };
                if edge == Edge::Selection {
                    let delta = (*x - origin) as f64 / plot.width.max(1) as f64 * duration;
                    d.move_selection(start, end, delta);
                } else {
                    d.move_edge(edge, at(*x, duration));
                }
                self.pointer = Some((*x, *y));
                true
            }
            Event::Up | Event::Leave | Event::Blur if d.grab.is_some() => {
                d.grab = None;
                self.sheet.pressed = None;
                matches!(e, Event::Up)
            }
            Event::Key(k @ (Key::Left | Key::Right)) if focus.is_some() => {
                let delta = if *k == Key::Left { -NUDGE } else { NUDGE };
                match focus {
                    Some(Edge::Selection) => d.move_selection(d.start, d.end, delta),
                    Some(Edge::Start) => d.move_edge(Edge::Start, d.start + delta),
                    Some(Edge::End) => d.move_edge(Edge::End, d.end + delta),
                    None => {}
                }
                true
            }
            _ => false,
        }
    }
    /// Where the symbol's grid sits: under the symbol, or above it when the
    /// sheet has more room there, inside the dialog.
    fn sound_picker_area(&self, f: &Frame) -> Option<Rect> {
        let (glyph, _) = f.rect(&Hit::Act(Act::SoundGlyph))?;
        let d = f.dialog;
        let (w, side) = (392, 12);
        if d.width < w + 2 * side {
            return Some(d);
        }
        let x = glyph.x.min(d.x + d.width as i32 - w as i32 - side as i32);
        let below = d.y + d.height as i32 - side as i32 - (glyph.y + glyph.height as i32 + 6);
        let above = glyph.y - 6 - (d.y + side as i32);
        let (y, h) = if below >= 300.min(above) {
            (glyph.y + glyph.height as i32 + 6, below.clamp(0, 438))
        } else {
            let h = above.clamp(0, 438);
            (glyph.y - 6 - h, h)
        };
        let h = h.min(d.height as i32 - 2 * side as i32).max(0);
        let y = y.clamp(d.y + side as i32, d.y + d.height as i32 - side as i32 - h);
        Some(Rect::new(x - 188, y - 14, 600, h as u32 + 80))
    }
    /// While the symbol's grid is open it takes every event: Escape or a
    /// press outside closes only the grid, and a pick becomes the symbol.
    pub(super) fn sound_picker_event(&mut self, e: &Event) -> bool {
        if !self.sheet.sound.as_ref().is_some_and(|d| d.picking) {
            return false;
        }
        let f = self.sheet_frame();
        let Some(area) = self.sound_picker_area(&f).filter(|_| self.emoji.is_open()) else {
            if let Some(d) = &mut self.sheet.sound {
                d.picking = false;
            }
            return false;
        };
        if let Some(value) = self.emoji.event(e, area)
            && let Some(d) = &mut self.sheet.sound
        {
            // Server emoji are pictures; a sound's symbol is a character.
            if !value.starts_with(':') && units(&value) <= GLYPH_LIMIT {
                d.glyph = value.clone();
                self.remember_emoji(&value);
            }
        }
        if let Some(source) = self.emoji.take_preview() {
            self.emoji_gallery(source)
        }
        if !self.emoji.is_open()
            && let Some(d) = &mut self.sheet.sound
        {
            d.picking = false;
            self.sheet.focus = Some(Hit::Act(Act::SoundGlyph));
        }
        true
    }
    pub(super) fn draw_sound_picker(&self, s: &mut Surface, f: &Frame) {
        if self.sheet.sound.as_ref().is_some_and(|d| d.picking)
            && let Some(area) = self.sound_picker_area(f)
        {
            self.emoji.draw(s, area, &self.images.emoji)
        }
    }
    /// Lays out the waveform: the bars, the kept stretch and a handle at
    /// each of its ends, as targets the pointer and the keys can hold.
    pub(super) fn place_wave(f: &mut Frame, r: Rect, peaks: Vec<f32>, start: f64, end: f64) {
        let plot = Rect::new(r.x + 10, r.y + 12, r.width.saturating_sub(20), 88);
        let x = |p: f64| plot.x + (p.clamp(0., 1.) * plot.width as f64).round() as i32;
        let (a, b) = (x(start), x(end));
        f.paint
            .push(Paint::Wave(r, plot, peaks, start as f32, end as f32));
        f.targets.push((
            Rect::new(a, plot.y, (b - a).max(1) as u32, plot.height),
            Hit::Trim(Edge::Selection),
            true,
        ));
        for (edge, at) in [(Edge::Start, a), (Edge::End, b)] {
            f.targets.push((
                Rect::new(at - 9, plot.y - 6, 18, plot.height + 12),
                Hit::Trim(edge),
                true,
            ));
        }
        f.wave = Some(plot);
    }
}
/// A sound's waveform: a box with its bars, the kept ones in the accent and
/// the rest in a line, and a light handle at each end of the kept stretch.
pub(super) fn paint_wave(
    s: &mut Surface,
    r: Rect,
    plot: Rect,
    peaks: &[f32],
    (start, end): (f32, f32),
    accent: Color,
) {
    s.rounded(r, 8, FIELD);
    s.border(r, 8, 1, LINE);
    let n = peaks.len().max(1);
    let step = plot.width as f32 / n as f32;
    let bar = (step * 2. / 3.).max(1.) as u32;
    for (i, peak) in peaks.iter().enumerate() {
        let h = ((peak.clamp(0., 1.) * plot.height as f32).max(4.)) as u32;
        let x = plot.x + (i as f32 * step) as i32;
        let middle = (i as f32 + 0.5) / n as f32;
        let kept = middle >= start && middle <= end;
        s.fill(
            Rect::new(x, plot.y + (plot.height as i32 - h as i32) / 2, bar, h),
            if kept { accent } else { LINE },
        );
    }
    for at in [start, end] {
        let x = plot.x + (at.clamp(0., 1.) * plot.width as f32).round() as i32;
        s.rounded(Rect::new(x - 2, plot.y - 6, 4, plot.height + 12), 2, INK);
    }
}

impl Draft {
    fn field(body: &str) -> Self {
        Self {
            body: body.into(),
            caret: body.len(),
            anchor: None,
        }
    }
}
