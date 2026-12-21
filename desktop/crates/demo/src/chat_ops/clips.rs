//! Videos, voice notes and sound files that play in their message, as the
//! web's `VideoAttachment` and `AudioAttachment`. Nothing is fetched until
//! play is pressed, as the web's `DeferredMediaAttachment` does; the file
//! then plays at once. Several may play together, as on the web. A player
//! lives as long as its message is in the open channel or thread.
use super::*;
use stellarr_client::chat_ops::Attachment;
use stellarr_client::media::{self, Clip, Kind, Route, clock};
mod paint;
#[cfg(test)]
mod tests;

/// The web's card width, `--att-w`.
const CARD: u32 = 420;
/// The web's `--video-max-height`, without its share of the window's
/// height: a row's height follows the column alone.
const VIDEO_TALL: f64 = 400.;
/// A voice note's card: the play button beside the waveform, the name
/// under both.
const VOICE_TALL: u32 = 80;
/// A sound file's card, whose foot also holds the volume and the download.
const SOUND_TALL: u32 = 88;
/// The web's keyboard step along a waveform, in seconds.
const WAVE_STEP: f64 = 5.;

/// A part of a player that takes the pointer or the keyboard, in the web's
/// order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// A video's picture, which plays and pauses it.
    Surface,
    Seek,
    Play,
    Mute,
    Volume,
    Full,
    Download,
}

struct Player {
    clip: Clip,
    /// The room the player was started in.
    room: usize,
}

/// A slider the pointer holds: where it was pressed and the point chosen
/// so far, 0 to 1. The file moves there once, when the pointer lets go.
#[derive(Clone)]
struct Drag {
    id: String,
    part: Part,
    track: Rect,
    ratio: f64,
}

/// A video over the whole window: its message and attachment, the part the
/// keyboard is on and the part the pointer pressed.
struct Full {
    message: Arc<Wire>,
    n: usize,
    focus: Option<Part>,
    pressed: Option<Part>,
}

#[derive(Default)]
pub(crate) struct Clips {
    players: std::collections::HashMap<String, Player>,
    drag: Option<Drag>,
    /// The video over the whole window.
    full: Option<Full>,
    /// When the players were last followed, for the next frame's time.
    at: u64,
    /// The file asked for last, until the worker says it is on its way.
    asked: Option<String>,
    /// Where sound goes in tests, which have no speaker.
    #[cfg(test)]
    pub(crate) route: Option<Route>,
}

/// How a file plays here, if it does: sound or video within the limits.
pub(crate) fn plays(f: &Attachment) -> Option<Kind> {
    media::playable(f)
        .then(|| Kind::of(&f.content_type))
        .flatten()
}

/// The web's `videoAspectRatio`, or its 16:9 default.
fn ratio(f: &Attachment) -> f64 {
    f.ratio().unwrap_or(16. / 9.)
}

/// A player's card in a column `w` wide.
pub(crate) fn card_size(f: &Attachment, w: u32) -> Option<(u32, u32)> {
    Some(match plays(f)? {
        Kind::Video => {
            let r = ratio(f);
            let width = (w.min(CARD) as f64).min((VIDEO_TALL * r).round()).max(4.);
            let stage = ((width - 2.) / r).round().max(1.);
            (width as u32, stage as u32 + 2)
        }
        Kind::Sound if f.is_voice_message => (w.min(CARD), VOICE_TALL),
        Kind::Sound => (w.min(CARD), SOUND_TALL),
    })
}

/// The width of the time beside a waveform: its text, but never less than
/// ten digits, so the waveform does not move while the time changes.
fn time_width(text: &str) -> u32 {
    let even: String = text
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    width(&even, 12).max(10 * width("0", 12))
}

/// Where each part of a sound's card lies.
fn sound_parts(f: &Attachment, card: Rect, time: &str) -> Vec<(Part, Rect)> {
    let right = card.x + card.width as i32 - 13;
    let wave_x = card.x + 57;
    let wave_end = right - time_width(time) as i32 - 12;
    let mut parts = vec![
        (Part::Play, Rect::new(card.x + 13, card.y + 11, 32, 32)),
        (
            Part::Seek,
            Rect::new(wave_x, card.y + 15, (wave_end - wave_x).max(0) as u32, 24),
        ),
    ];
    if !f.is_voice_message {
        let foot = card.y + 52;
        let download = Rect::new(right - 26, foot, 26, 26);
        let volume = Rect::new(download.x - 10 - 52, foot, 52, 26);
        parts.extend([
            (Part::Mute, Rect::new(volume.x - 3 - 26, foot, 26, 26)),
            (Part::Volume, volume),
            (Part::Download, download),
        ]);
    }
    parts
}

/// Where each part of a video's stage lies: the picture, then the bar of
/// controls along its foot. A narrow stage drops the volume slider, then
/// the time, as the web's container queries do.
fn video_parts(stage: Rect, full: bool) -> Vec<(Part, Rect)> {
    let x = stage.x + 8;
    let right = stage.x + stage.width as i32 - 8;
    let bottom = stage.y + stage.height as i32 - 8;
    let row = bottom - 30;
    let mut parts = vec![
        (Part::Surface, stage),
        (
            Part::Seek,
            Rect::new(x, row - 22, stage.width.saturating_sub(16), 20),
        ),
        (Part::Play, Rect::new(x, row, 30, 30)),
    ];
    let expand = Rect::new(right - 30, row, 30, 30);
    let mut at = expand.x - 5;
    if stage.width >= 260 || full {
        let volume = Rect::new(at - 52, row, 52, 30);
        at = volume.x - 3;
        parts.push((Part::Mute, Rect::new(at - 30, row, 30, 30)));
        parts.push((Part::Volume, volume));
    } else {
        parts.push((Part::Mute, Rect::new(at - 30, row, 30, 30)));
    }
    parts.push((Part::Full, expand));
    parts
}

/// What a reader hears for the file: a voice note says so, a video without
/// a name is a video.
fn spoken_name(f: &Attachment) -> String {
    if f.is_voice_message {
        web!("attachment.voiceMessage").into()
    } else if f.name.is_empty() && plays(f) == Some(Kind::Video) {
        web!("media.video").into()
    } else {
        f.name.clone()
    }
}

fn play_label(clip: Option<&Clip>, name: &str) -> String {
    let state = clip.map(|c| &c.state);
    if state.is_some_and(|s| s.failed) {
        tr_fmt!(
            "Nie można odtworzyć {}",
            "Cannot play {}",
            "{} kann nicht wiedergegeben werden",
            name
        )
    } else if state.is_some_and(|s| s.playing) {
        tr_fmt!("Wstrzymaj {}", "Pause {}", "{} pausieren", name)
    } else {
        tr_fmt!("Odtwórz {}", "Play {}", "{} abspielen", name)
    }
}

fn position_label(name: &str) -> String {
    tr_fmt!(
        "Pozycja odtwarzania: {}",
        "Playback position: {}",
        "Wiedergabeposition: {}",
        name
    )
}

fn time_of_total(current: f64, total: &str) -> String {
    tr_fmt!("{} z {}", "{} of {}", "{} von {}", clock(current), total)
}

fn download_label(name: &str) -> String {
    tr_fmt!("Pobierz {}", "Download {}", "{} herunterladen", name)
}

/// The length to show: the measured one once known, else the uploader's.
fn total(f: &Attachment, clip: Option<&Clip>) -> Option<String> {
    let known = clip.map_or(0., |c| c.state.duration);
    if known > 0. {
        Some(clock(known))
    } else {
        f.duration().map(clock)
    }
}

impl ChatScene {
    fn clip_route(&self) -> Option<Route> {
        #[cfg(test)]
        if let Some(route) = &self.clips.route {
            return Some(route.clone());
        }
        self.voice.as_ref().map(|v| v.media_route())
    }
    fn clip(&self, id: &str) -> Option<&Clip> {
        self.clips.players.get(id).map(|p| &p.clip)
    }
    /// Whether a point can be chosen: a length is known, from the player
    /// or, before the first play, from the uploader.
    fn clip_seekable(&self, f: &Attachment) -> bool {
        self.clip(&f.id)
            .map_or(f.duration().is_some(), |c| c.state.seekable())
    }
    /// The part under `(x, y)` of a player drawn at `card`.
    fn clip_part_at(&self, f: &Attachment, card: Rect, x: i32, y: i32) -> Option<(Part, Rect)> {
        self.clip_parts(f, card)
            .into_iter()
            .rev()
            .find(|(_, r)| r.contains(x, y))
    }
    /// A press at `(x, y)` on the file drawn at `(left, top)` in a column
    /// `w` wide: none when the file has no player, else the part pressed, if
    /// any, and where along it.
    pub(crate) fn clip_hit(
        &self,
        f: &Attachment,
        (left, top): (i32, i32),
        w: u32,
        (x, y): (i32, i32),
    ) -> Option<Option<(Part, f64)>> {
        let (cw, ch) = card_size(f, w)?;
        Some(
            self.clip_part_at(f, Rect::new(left, top, cw, ch), x, y)
                .map(|(part, r)| (part, along(r, x))),
        )
    }
    /// The parts of a player drawn at `card`, the picture first. A file that
    /// failed keeps only its download.
    fn clip_parts(&self, f: &Attachment, card: Rect) -> Vec<(Part, Rect)> {
        let clip = self.clip(&f.id);
        let failed = clip.is_some_and(|c| c.state.failed);
        match plays(f) {
            Some(Kind::Video) if failed => vec![(Part::Download, paint::fallback_link(card))],
            Some(Kind::Video) => video_parts(inner(card), false),
            Some(Kind::Sound) => {
                let time = paint::sound_time(f, clip, None);
                let mut parts = sound_parts(f, card, &time);
                if failed {
                    parts.retain(|(p, _)| *p == Part::Download);
                }
                parts
            }
            None => vec![],
        }
    }
    /// The cards of the players in channel row `i`, with their attachment.
    fn clip_cards(&self, i: usize) -> Vec<(usize, Rect)> {
        let row = &self.room().messages[i];
        let Some(m) = row.wire() else { return vec![] };
        if !m.attachments.iter().any(|f| plays(f).is_some()) {
            return vec![];
        }
        let g = &self.geometry;
        let w = g.column();
        let x = g.viewport.x + g.padding() + 52;
        let mut y = self.row_y(i) + self.room().timeline.height(i) as i32
            - self.appearance.style.pad as i32
            - row.extra_height(w) as i32
            + 24 * i32::from(m.pinned_at.is_some())
            + m.poll.as_ref().map_or(0, |p| cards::poll_height(p) as i32)
            + row.preview_height(w) as i32;
        let mut out = vec![];
        for (n, f) in m.attachments.iter().enumerate() {
            if let Some((cw, ch)) = card_size(f, w) {
                out.push((n, Rect::new(x, y, cw, ch)));
            }
            y += cards::file_height(f, w) as i32;
        }
        out
    }
    /// The players' parts in channel row `i`, for the pointer and the
    /// keyboard.
    pub(crate) fn clip_controls(&self, i: usize) -> Vec<(Control, Rect)> {
        let Some(m) = self.room().messages[i].wire() else {
            return vec![];
        };
        self.clip_cards(i)
            .into_iter()
            .flat_map(|(n, card)| {
                self.clip_parts(&m.attachments[n], card)
                    .into_iter()
                    .map(move |(part, r)| (Control::Clip(i, n, part), r))
            })
            .collect()
    }

    /// A press on a part, from the pointer, the keyboard or a thread row.
    /// `ratio` is where along the part it landed, for the sliders.
    pub(crate) fn clip_use(&mut self, m: &Arc<Wire>, n: usize, part: Part, ratio: Option<f64>) {
        let Some(f) = m.attachments.get(n) else {
            return;
        };
        if plays(f).is_none() {
            return;
        }
        let route = self.clip_route();
        match part {
            Part::Surface | Part::Play => self.clip_toggle(m, n),
            Part::Seek => {
                if let Some(r) = ratio
                    && self.clip_seekable(f)
                {
                    let room = self.active;
                    let p = self.clip_player(f, room);
                    let at = r * p.clip.state.duration;
                    p.clip.seek(at, route);
                }
            }
            Part::Mute => {
                let room = self.active;
                self.clip_player(f, room).clip.toggle_mute();
            }
            Part::Volume => {
                if let Some(r) = ratio {
                    let room = self.active;
                    self.clip_player(f, room).clip.change_volume(r);
                }
            }
            Part::Full => self.clip_full(m, n),
            Part::Download => {
                self.action = Some(Action::Chat(
                    self.active,
                    Op::Download(m.id.clone(), f.id.clone()),
                ))
            }
        }
    }
    fn clip_player(&mut self, f: &Attachment, room: usize) -> &mut Player {
        let kind = plays(f).unwrap_or(Kind::Sound);
        self.clips
            .players
            .entry(f.id.clone())
            .or_insert_with(|| Player {
                clip: Clip::new(kind, f.duration()),
                room,
            })
    }
    /// Play or pause. The first press asks for the file, which plays when
    /// it comes.
    fn clip_toggle(&mut self, m: &Arc<Wire>, n: usize) {
        let f = &m.attachments[n];
        let route = self.clip_route();
        let room = self.active;
        if self.clip_player(f, room).clip.toggle(route) {
            self.clips.asked = Some(f.id.clone());
            self.action = Some(Action::Chat(room, Op::Play(m.id.clone(), f.id.clone())));
        }
    }
    /// The file came, or did not, after a press of play.
    pub(crate) fn clip_result(&mut self, fetched: media::Fetched) {
        if self.clips.asked.as_ref() == Some(&fetched.attachment) {
            self.clips.asked = None;
        }
        let Some(result) = fetched.result else {
            return;
        };
        let route = self.clip_route();
        if let Some(p) = self.clips.players.get_mut(&fetched.attachment) {
            p.clip.arrived(result, route);
        }
    }
    /// The worker refused the last ask before it began, as when it is busy:
    /// play stays available for another try.
    pub(crate) fn clip_refused(&mut self) {
        let Some(id) = self.clips.asked.take() else {
            return;
        };
        let route = self.clip_route();
        if let Some(p) = self.clips.players.get_mut(&id) {
            p.clip.arrived(Err(""), route);
        }
    }
    /// Whether the attachment is still on screen: in the room it was
    /// started in, while that room is open, or in the open thread.
    fn clip_shown(&self, id: &str, room: usize) -> bool {
        let has = |m: &Wire| m.attachments.iter().any(|f| f.id == id);
        room == self.active
            && (self
                .room()
                .messages
                .iter()
                .filter_map(Row::wire)
                .any(|m| has(m))
                || self
                    .panel
                    .visible_thread_rows()
                    .filter_map(Row::wire)
                    .any(|m| has(m)))
    }
    /// Follows every player; true when anything shown changed. A player
    /// whose message left the screen stops and goes, as the web's unmount.
    pub(crate) fn clip_tick(&mut self, now: u64) -> bool {
        self.clips.at = now;
        if self.clips.players.is_empty() {
            return false;
        }
        let gone: Vec<String> = self
            .clips
            .players
            .iter()
            .filter(|(id, p)| !self.clip_shown(id, p.room))
            .map(|(id, _)| id.clone())
            .collect();
        let mut changed = !gone.is_empty();
        for id in gone {
            self.clips.players.remove(&id);
            if self.clips.drag.as_ref().is_some_and(|d| d.id == id) {
                self.clips.drag = None;
            }
            if self.clip_full_id() == Some(id.as_str()) {
                self.clips.full = None;
            }
        }
        let route = self.clip_route();
        for p in self.clips.players.values_mut() {
            changed |= p.clip.tick(route.clone());
        }
        changed
    }
    /// When the players want the next frame: a video's next picture, the
    /// next step of a sound's time, or news of a file under way.
    pub(crate) fn clip_deadline(&self) -> Option<u64> {
        let clips = self.clips.players.values().map(|p| &p.clip);
        let step = clips
            .filter(|c| c.busy())
            .map(|c| match (c.kind, c.state.playing) {
                (Kind::Video, true) => 33,
                (_, true) => 100,
                _ => 50,
            })
            .min()?;
        Some(self.clips.at + step)
    }

    fn clip_full_id(&self) -> Option<&str> {
        let full = self.clips.full.as_ref()?;
        Some(full.message.attachments.get(full.n)?.id.as_str())
    }
    pub(crate) fn clip_viewer_open(&self) -> bool {
        self.clips.full.is_some()
    }
    /// Whether the window is to be full screen for a message's video.
    pub fn clip_fullscreen(&self) -> bool {
        self.clip_viewer_open()
    }
    /// Opens the video over the whole window, or closes it and gives the
    /// keyboard back to the card's button.
    fn clip_full(&mut self, m: &Arc<Wire>, n: usize) {
        if self.clips.full.take().is_none() {
            self.clips.full = Some(Full {
                message: m.clone(),
                n,
                focus: None,
                pressed: None,
            });
            return;
        }
        if let Some(i) = self
            .room()
            .messages
            .iter()
            .position(|r| r.wire().is_some_and(|w| w.id == m.id))
        {
            self.focus.focused = Some(Control::Clip(i, n, Part::Full));
        }
    }

    /// Press, drag and keys over the players in the room. True when used.
    pub(crate) fn clip_event(&mut self, event: &Event) -> bool {
        match event {
            Event::Move(x, y) if self.clips.drag.is_some() => {
                self.pointer = Some((*x, *y));
                if let Some(d) = &mut self.clips.drag {
                    d.ratio = along(d.track, *x);
                }
                true
            }
            Event::Up if self.clips.drag.is_some() => {
                let d = self.clips.drag.take().unwrap();
                self.clip_drop(d);
                true
            }
            Event::Down => {
                self.clips.drag = None;
                let Some(Control::Clip(i, n, part @ (Part::Seek | Part::Volume))) = self.hit()
                else {
                    return false;
                };
                let Some((_, track)) = self
                    .clip_controls(i)
                    .into_iter()
                    .find(|(c, _)| *c == Control::Clip(i, n, part))
                else {
                    return false;
                };
                let Some(m) = self.room().messages[i].wire().cloned() else {
                    return false;
                };
                let f = &m.attachments[n];
                if part == Part::Seek && !self.clip_seekable(f) {
                    return false;
                }
                self.close_popovers_outside();
                self.focus.focused = Some(Control::Clip(i, n, part));
                self.focus.pressed = None;
                let x = self.pointer.map_or(track.x, |p| p.0);
                self.clips.drag = Some(Drag {
                    id: f.id.clone(),
                    part,
                    track,
                    ratio: along(track, x),
                });
                true
            }
            Event::Key(key) => {
                let Some(Control::Clip(i, n, part)) = self.focus.focused else {
                    return false;
                };
                let Some(m) = self.room().messages.get(i).and_then(Row::wire).cloned() else {
                    return false;
                };
                self.clip_key(&m, n, part, *key)
            }
            _ => false,
        }
    }
    /// The pointer let go of a slider: the file moves there, or the level
    /// changes.
    fn clip_drop(&mut self, d: Drag) {
        let route = self.clip_route();
        let room = self.active;
        let p = match self.clip_attachment(&d.id) {
            Some(f) => self.clip_player(&f, room),
            None => match self.clips.players.get_mut(&d.id) {
                Some(p) => p,
                None => return,
            },
        };
        match d.part {
            Part::Seek => {
                let at = d.ratio * p.clip.state.duration;
                p.clip.seek(at, route)
            }
            Part::Volume => p.clip.change_volume(d.ratio),
            _ => {}
        }
    }
    fn clip_attachment(&self, id: &str) -> Option<Attachment> {
        self.room()
            .messages
            .iter()
            .filter_map(Row::wire)
            .chain(self.panel.visible_thread_rows().filter_map(Row::wire))
            .flat_map(|m| m.attachments.iter())
            .find(|f| f.id == id)
            .cloned()
    }
    /// The web's slider keys: five seconds along a waveform, a hundredth
    /// of the length along a video's bar and a tenth with Page Up and Page
    /// Down, one percent of the volume and ten with the page keys.
    fn clip_key(&mut self, m: &Arc<Wire>, n: usize, part: Part, key: Key) -> bool {
        let Some(f) = m.attachments.get(n) else {
            return false;
        };
        let kind = plays(f);
        let route = self.clip_route();
        match part {
            Part::Seek => {
                if !self.clip_seekable(f) {
                    return matches!(key, Key::Left | Key::Right | Key::Home | Key::End);
                }
                let room = self.active;
                let p = self.clip_player(f, room);
                let s = &p.clip.state;
                let (step, page) = if kind == Some(Kind::Video) {
                    (s.duration / 100., Some(s.duration / 10.))
                } else {
                    (WAVE_STEP, None)
                };
                let video = kind == Some(Kind::Video);
                let to = match key {
                    Key::Left => s.position - step,
                    Key::Down if video => s.position - step,
                    Key::Right => s.position + step,
                    Key::Up if video => s.position + step,
                    Key::PageDown if page.is_some() => s.position - page.unwrap_or(0.),
                    Key::PageUp if page.is_some() => s.position + page.unwrap_or(0.),
                    Key::Home => 0.,
                    Key::End => s.duration,
                    _ => return false,
                };
                p.clip.seek(to, route);
                true
            }
            Part::Volume => {
                let room = self.active;
                let p = self.clip_player(f, room);
                let now = p.clip.state.volume();
                let to = match key {
                    Key::Left | Key::Down => now - 0.01,
                    Key::Right | Key::Up => now + 0.01,
                    Key::PageDown => now - 0.1,
                    Key::PageUp => now + 0.1,
                    Key::Home => 0.,
                    Key::End => 1.,
                    _ => return false,
                };
                p.clip
                    .change_volume(((to * 100.).round() / 100.).clamp(0., 1.));
                true
            }
            _ => false,
        }
    }
    /// A press activated from the keyboard or a click on a part of a row.
    pub(crate) fn clip_activate(&mut self, i: usize, n: usize, part: Part) {
        let Some(m) = self.room().messages.get(i).and_then(Row::wire).cloned() else {
            return;
        };
        // A slider takes its point from the pointer; Enter changes nothing.
        if matches!(part, Part::Seek | Part::Volume) {
            return;
        }
        self.clip_use(&m, n, part, None);
    }
}

impl ChatScene {
    /// The video's place over the whole window: as large as the window
    /// allows at the picture's shape.
    fn clip_viewer_stage(&self) -> Option<(Arc<Wire>, usize, Rect)> {
        let full = self.clips.full.as_ref()?;
        let f = full.message.attachments.get(full.n)?;
        let r = self
            .clip(&f.id)
            .and_then(|c| c.picture.as_ref())
            .map_or_else(|| ratio(f), |p| p.width as f64 / p.height.max(1) as f64);
        let (w, h) = (self.geometry.w as f64, self.geometry.h as f64);
        let (sw, sh) = if w / h > r { (h * r, h) } else { (w, w / r) };
        let stage = Rect::new(
            ((w - sw) / 2.).round() as i32,
            ((h - sh) / 2.).round() as i32,
            sw.round().max(1.) as u32,
            sh.round().max(1.) as u32,
        );
        Some((full.message.clone(), full.n, stage))
    }
    /// Every input while a video fills the window. Escape or the button
    /// leaves; Tab walks its controls.
    pub(crate) fn clip_viewer_event(&mut self, event: &Event) -> bool {
        let Some((m, n, stage)) = self.clip_viewer_stage() else {
            return false;
        };
        let parts = video_parts(stage, true);
        let at = |pos: Option<(i32, i32)>| {
            pos.and_then(|(x, y)| parts.iter().rev().find(|(_, r)| r.contains(x, y)).copied())
        };
        let id = m.attachments[n].id.clone();
        match event {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                if let Some(d) = &mut self.clips.drag {
                    d.ratio = along(d.track, *x);
                }
            }
            Event::Leave => self.pointer = None,
            Event::Down => {
                self.clips.drag = None;
                let hit = at(self.pointer);
                if let Some(full) = &mut self.clips.full {
                    full.pressed = hit.map(|(p, _)| p);
                }
                if let Some((part @ (Part::Seek | Part::Volume), track)) = hit
                    && (part == Part::Volume || self.clip(&id).is_some_and(|c| c.state.seekable()))
                {
                    let x = self.pointer.map_or(track.x, |p| p.0);
                    self.clips.drag = Some(Drag {
                        id,
                        part,
                        track,
                        ratio: along(track, x),
                    });
                }
            }
            Event::Up => {
                let pressed = self.clips.full.as_mut().and_then(|f| f.pressed.take());
                if let Some(d) = self.clips.drag.take() {
                    self.clip_drop(d);
                } else if let Some((part, _)) = at(self.pointer)
                    && pressed == Some(part)
                {
                    self.clip_use(&m, n, part, None);
                }
            }
            Event::Key(Key::Escape) => self.clip_full(&m, n),
            Event::Tab { reverse } => {
                let order: Vec<Part> = parts.iter().map(|(p, _)| *p).collect();
                if let Some(full) = &mut self.clips.full {
                    let k = full.focus.and_then(|p| order.iter().position(|q| *q == p));
                    let next = match (k, reverse) {
                        (None, false) => 0,
                        (None, true) => order.len() - 1,
                        (Some(k), false) => (k + 1) % order.len(),
                        (Some(k), true) => (k + order.len() - 1) % order.len(),
                    };
                    full.focus = Some(order[next]);
                }
            }
            Event::Key(Key::Enter) => {
                if let Some(part) = self.clips.full.as_ref().and_then(|f| f.focus)
                    && !matches!(part, Part::Seek | Part::Volume)
                {
                    self.clip_use(&m, n, part, None);
                }
            }
            Event::Key(key) => {
                if let Some(part) = self.clips.full.as_ref().and_then(|f| f.focus) {
                    self.clip_key(&m, n, part, *key);
                }
            }
            Event::Blur => {
                self.pointer = None;
                self.clips.drag = None;
            }
            _ => {}
        }
        true
    }
}

/// The stage inside a video card's border.
fn inner(card: Rect) -> Rect {
    Rect::new(
        card.x + 1,
        card.y + 1,
        card.width.saturating_sub(2),
        card.height.saturating_sub(2),
    )
}

/// Where `x` falls along `track`, 0 to 1.
fn along(track: Rect, x: i32) -> f64 {
    if track.width == 0 {
        return 0.;
    }
    ((x - track.x) as f64 / track.width as f64).clamp(0., 1.)
}

/// What a reader hears of a player: the web's names, and the sliders'
/// values, ranges and steps.
mod access {
    use super::*;
    use crate::accessibility::{Snapshot, Target, public_text};
    use accesskit::{Node, Role};

    /// A part's name and role.
    fn describe(f: &Attachment, clip: Option<&Clip>, part: Part, full: bool) -> (String, Role) {
        let spoken = spoken_name(f);
        let name = if public_text(&spoken) {
            spoken
        } else {
            tr!("Ukryto", "Hidden", "Ausgeblendet").into()
        };
        let level = clip.map_or(1., |c| c.state.volume());
        match part {
            Part::Surface | Part::Play => (play_label(clip, &name), Role::Button),
            Part::Seek => (position_label(&name), Role::Slider),
            Part::Mute if (level * 100.).round() == 0. => {
                (web!("shell.unmuteSound").into(), Role::Button)
            }
            Part::Mute => (web!("shell.muteSound").into(), Role::Button),
            Part::Volume => (web!("voice.volume").into(), Role::Slider),
            Part::Full if full => (web!("voiceBar.leaveFullscreen").into(), Role::Button),
            Part::Full => (web!("voiceBar.fullscreen").into(), Role::Button),
            Part::Download => (download_label(&name), Role::Button),
        }
    }
    /// A slider's value, range, step and words.
    fn values(node: &mut Node, f: &Attachment, clip: Option<&Clip>, part: Part) {
        match part {
            Part::Seek => {
                let (at, length) = clip.map_or((0., f.duration().unwrap_or(0.)), |c| {
                    (c.state.position, c.state.duration)
                });
                node.set_numeric_value(at.round());
                node.set_min_numeric_value(0.);
                node.set_max_numeric_value(length.round());
                let video = plays(f) == Some(Kind::Video);
                node.set_numeric_value_step(if video { length / 100. } else { WAVE_STEP });
                match total(f, clip) {
                    Some(total) => node.set_value(time_of_total(at, &total)),
                    None if video => node.set_value(clock(at)),
                    None => {}
                }
                if !clip.map_or(f.duration().is_some(), |c| c.state.seekable()) {
                    node.set_disabled();
                }
            }
            Part::Volume => {
                let percent = (clip.map_or(1., |c| c.state.volume()) * 100.).round();
                node.set_numeric_value(percent);
                node.set_min_numeric_value(0.);
                node.set_max_numeric_value(100.);
                node.set_numeric_value_step(1.);
                node.set_value(format!("{percent}%"));
            }
            Part::Play | Part::Surface if clip.is_some_and(|c| c.state.failed) => {
                node.set_disabled();
            }
            // The card's words on why it does not play, read with the
            // download that is left.
            Part::Download if clip.is_some_and(|c| c.state.unsupported) => {
                node.set_description(web!("attachment.formatUnsupported"));
            }
            _ => {}
        }
    }

    impl ChatScene {
        /// The players of channel row `i` inside `area`.
        pub(crate) fn accessible_clips(&self, tree: &mut Snapshot, i: usize, area: Rect) {
            let Some(m) = self.room().messages[i].wire() else {
                return;
            };
            for (c, r) in self.clip_controls(i) {
                let Control::Clip(_, n, part) = c else {
                    continue;
                };
                let Some(r) = r.intersection(area) else {
                    continue;
                };
                let f = &m.attachments[n];
                let clip = self.clip(&f.id);
                let (name, role) = describe(f, clip, part, false);
                let focused = self.focus.focused == Some(c);
                let node = tree.control(Target::Shell(c), r, role, &name, focused);
                values(node, f, clip, part);
            }
        }
        /// The video over the whole window: a dialog named for it and its
        /// controls, the one the keyboard is on marked.
        pub(crate) fn accessible_clip_viewer(&self, tree: &mut Snapshot) {
            let Some((m, n, stage)) = self.clip_viewer_stage() else {
                return;
            };
            let f = &m.attachments[n];
            let clip = self.clip(&f.id);
            let mut dialog = Node::new(Role::Dialog);
            let spoken = spoken_name(f);
            dialog.set_label(if public_text(&spoken) {
                spoken.as_str()
            } else {
                web!("media.video")
            });
            tree.plain(Target::Read, stage, dialog);
            let focus = self.clips.full.as_ref().and_then(|v| v.focus);
            for (part, r) in video_parts(stage, true) {
                let (name, role) = describe(f, clip, part, true);
                let mut node = Node::new(role);
                node.set_label(name);
                values(&mut node, f, clip, part);
                tree.push(Target::Read, r, node, focus == Some(part));
            }
        }
    }
}
