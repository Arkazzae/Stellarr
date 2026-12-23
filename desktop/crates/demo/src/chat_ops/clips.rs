//! Videos, voice notes and sound files that play in their message, as the
//! web's `VideoAttachment` and `AudioAttachment`. The file is fetched when
//! play is pressed, as the web's `DeferredMediaAttachment` does, and then
//! plays at once. Several may play together, as on the web. A player
//! lives as long as its message is in the open channel, thread or private
//! conversation, in the panel's media or on the viewer's page.
use super::*;
use crate::channel_panel::Keys;
use crate::social::PrivateId;
use crate::transcript::Front;
use stellarr_client::awake::Video;
use stellarr_client::chat_ops::Attachment;
use stellarr_client::media::{self, Clip, Kind, Route, clock};
use stellarr_ui::text::Face;
mod paint;
#[cfg(test)]
pub(crate) mod tests;
mod waves;

/// The web's card width, `--att-w`.
const CARD: u32 = 420;
/// The web's keyboard step along a waveform, in seconds.
const WAVE_STEP: f64 = 5.;

/// A part of a player that takes the pointer or the keyboard, in the web's
/// order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

/// A file that plays and the message it came with.
#[derive(Clone)]
pub(crate) struct Carried {
    file: Attachment,
    n: usize,
    by: Owner,
}
/// The message of a file. A private one is known by an id of its own type,
/// which nothing that works on a channel takes.
#[derive(Clone)]
enum Owner {
    Channel(String),
    Private(PrivateId),
}
impl Row {
    /// File `n` of the message, if it has one.
    pub(crate) fn carried(&self, n: usize) -> Option<Carried> {
        let by = match (self.wire(), self.private()) {
            (Some(m), _) => Owner::Channel(m.id.clone()),
            (None, private) => Owner::Private(private?.id().clone()),
        };
        let file = self.files().get(n)?.clone();
        Some(Carried { file, n, by })
    }
}
impl Carried {
    /// File `n` of the channel message `message`.
    pub(crate) fn of(message: &str, n: usize, file: &Attachment) -> Self {
        Self {
            file: file.clone(),
            n,
            by: Owner::Channel(message.into()),
        }
    }
    pub(crate) fn file(&self) -> &Attachment {
        &self.file
    }
    /// Whether its message is one the server does not have yet.
    fn unsent(&self) -> bool {
        matches!(&self.by, Owner::Channel(id) if crate::outgoing::is_outgoing(id))
    }
}

struct Player {
    clip: Clip,
    /// The channel it was started in; none in a private conversation.
    room: Option<usize>,
    /// Whether the last look at it found anything new to show.
    moved: bool,
    /// Started on the viewer's page, and stops with it.
    paged: bool,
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

/// A video that has the viewer's page or the whole window to itself: its
/// file, the part the keyboard is on and the part the pointer pressed.
pub(crate) struct Screen {
    of: Carried,
    pub(crate) focus: Option<Part>,
    pressed: Option<Part>,
}
impl Screen {
    pub(crate) fn new(of: Carried) -> Self {
        Self {
            of,
            focus: None,
            pressed: None,
        }
    }
    pub(crate) fn carried(&self) -> &Carried {
        &self.of
    }
    pub(crate) fn file(&self) -> &Attachment {
        &self.of.file
    }
}

#[derive(Default)]
pub(crate) struct Clips {
    players: std::collections::HashMap<String, Player>,
    drag: Option<Drag>,
    /// The video over the whole window.
    full: Option<Screen>,
    /// When the players were last followed, for the next frame's time.
    at: u64,
    /// The file asked for last, until the worker says it is on its way.
    asked: Option<String>,
    waves: waves::Waves,
    /// Where sound goes in tests, which have no speaker.
    #[cfg(test)]
    pub(crate) route: Option<Route>,
}

impl Clips {
    /// The pointer holds a player's place or its volume.
    pub(crate) fn held(&self) -> bool {
        self.drag.is_some()
    }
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

/// How the panel sets a sound's card: `.cp-list` draws it together in any
/// window, in the page's own lines.
fn beside(style: Type) -> Type {
    Type {
        slim: true,
        touch: style.touch,
        ..Type::default()
    }
}
/// How tall a sound's card is in the panel's media.
pub(crate) fn beside_tall(f: &Attachment, style: Type) -> u32 {
    Rows::of(f, beside(style)).tall().round() as u32
}

/// A player's card in a column `w` wide, whose height may end between two
/// pixels as the web's does.
pub(crate) fn card_size(f: &Attachment, w: u32, style: Type) -> Option<(u32, f64)> {
    Some(match plays(f)? {
        Kind::Video => {
            let r = ratio(f);
            let most = f64::from(style.video_tall) * r;
            let width = f64::from(w.min(CARD)).min(most).max(4.);
            let border = 2. * style.edge();
            let tall = ((width - border) / r).max(1.) + border;
            (width.round() as u32, tall)
        }
        Kind::Sound => (w.min(CARD), Rows::of(f, style).tall()),
    })
}

/// How tall the parts of a sound's card are: play beside the waveform and
/// the time, the name and the tools under both.
struct Rows {
    play: u32,
    wave: u32,
    /// A line of 12 px words in the message's own leading.
    line: u32,
    /// The waveform with its time, under it in a small window.
    track: u32,
    tool: u32,
    foot: u32,
    /// What the card's lines and its border are over their whole pixels.
    rest: f64,
}
impl Rows {
    fn of(f: &Attachment, style: Type) -> Self {
        // The browser cuts a line to 1/64 px.
        let exact = (64. * 12. * style.measure().1 + 1e-6).floor() / 64.;
        let line = exact.round() as u32;
        let (play, wave, tool) = if style.touch {
            (44, 44, 44)
        } else {
            (32, 24, 26)
        };
        // Over its time the waveform is as tall as its tallest bar.
        let (wave, track) = if style.slim {
            (22, 22 + 4 + line)
        } else {
            (wave, wave.max(line))
        };
        let lines = u32::from(style.slim && track > play) + u32::from(f.is_voice_message);
        Self {
            play,
            wave,
            line,
            track,
            tool,
            foot: if f.is_voice_message { line } else { tool },
            rest: f64::from(lines) * (exact - f64::from(line)) + 2. * (style.edge() - 1.),
        }
    }
    fn first(&self) -> u32 {
        self.play.max(self.track)
    }
    fn tall(&self) -> f64 {
        f64::from(2 * 11 + self.first() + 9 + self.foot) + self.rest
    }
}

/// The time's figures, whose digits are all as wide.
const TIME: Face = Face::regular(12).tabular();

/// The room the time takes beside a waveform: its text, but never less than
/// `10ch`, ten of the face's plain zeros, so the waveform does not move while
/// the time changes.
fn time_width(text: &str) -> u32 {
    TIME.width(text).max(Face::regular(12).width("0000000000"))
}

/// Where each part of a sound's card lies, the time and the foot's words
/// among them.
struct Sound {
    parts: Vec<(Part, Rect)>,
    time: Rect,
    foot: Rect,
}
fn sound_parts(f: &Attachment, card: Rect, time: &str, style: Type) -> Sound {
    let rows = Rows::of(f, style);
    let (left, top) = (card.x + 13, card.y + 11);
    let right = card.x + card.width as i32 - 13;
    let middle = |tall: u32| top + (rows.first() - tall) as i32 / 2;
    let wide = |a: i32, b: i32| (b - a).max(0) as u32;
    let x = left + rows.play as i32 + 12;
    let play = Rect::new(left, middle(rows.play), rows.play, rows.play);
    let (wave, clock) = if style.slim {
        let y = middle(rows.track);
        let under = y + rows.wave as i32 + 4;
        (
            Rect::new(x, y, wide(x, right), rows.wave),
            Rect::new(x, under, wide(x, right), rows.line),
        )
    } else {
        let at = right - time_width(time) as i32;
        (
            Rect::new(x, middle(rows.wave), wide(x, at - 12), rows.wave),
            Rect::new(at, middle(rows.line), wide(at, right), rows.line),
        )
    };
    let mut parts = vec![(Part::Play, play), (Part::Seek, wave)];
    let foot = top + rows.first() as i32 + 9;
    let mut end = right;
    if !f.is_voice_message {
        let tool = rows.tool;
        let download = Rect::new(right - tool as i32, foot, tool, tool);
        let volume = Rect::new(download.x - 10 - 52, foot, 52, tool);
        let mute = Rect::new(volume.x - 3 - tool as i32, foot, tool, tool);
        parts.extend([
            (Part::Mute, mute),
            (Part::Volume, volume),
            (Part::Download, download),
        ]);
        end = mute.x - 10;
    }
    Sound {
        parts,
        time: clock,
        foot: Rect::new(left, foot, wide(left, end), rows.foot),
    }
}

/// Where each part of a video's stage lies: the picture, then the bar of
/// controls along its foot. A narrow stage drops the volume slider, then
/// the time, as the web's container queries do.
fn video_parts(stage: Rect, touch: bool) -> Vec<(Part, Rect)> {
    let (side, seek) = if touch { (44, 32) } else { (30, 20) };
    let gap = if stage.width < 210 { 2 } else { 5 };
    let x = stage.x + 8;
    let right = stage.x + stage.width as i32 - 8;
    let row = stage.y + stage.height as i32 - 8 - side;
    let square = |x: i32| Rect::new(x, row, side as u32, side as u32);
    let mut parts = vec![
        (Part::Surface, stage),
        (
            Part::Seek,
            Rect::new(
                x,
                row - 2 - seek,
                stage.width.saturating_sub(16),
                seek as u32,
            ),
        ),
        (Part::Play, square(x)),
    ];
    let expand = square(right - side);
    let mut at = expand.x - gap;
    let volume = (stage.width >= 260).then(|| Rect::new(at - 52, row, 52, side as u32));
    if let Some(volume) = volume {
        at = volume.x - 3
    }
    parts.push((Part::Mute, square(at - side)));
    parts.extend(volume.map(|r| (Part::Volume, r)));
    parts.push((Part::Full, expand));
    parts
}
/// `.video-controls`: the band the controls lie on, which takes the pointer
/// from the picture under it.
fn video_band(stage: Rect, touch: bool) -> Rect {
    let tall = if touch { 100 } else { 74 };
    let tall = tall.min(stage.height);
    let y = stage.y + (stage.height - tall) as i32;
    Rect::new(stage.x, y, stage.width, tall)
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

pub(super) fn download_label(name: &str) -> String {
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
    /// How the rows with the players are set.
    fn clip_style(&self) -> Type {
        let private = self.private_front();
        private.map_or(self.appearance.style, |front| front.style)
    }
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
    pub(crate) fn clip_seekable(&self, f: &Attachment) -> bool {
        self.clip(&f.id)
            .map_or(f.duration().is_some(), |c| c.state.seekable())
    }
    /// The part under `(x, y)` of a player drawn at `card`.
    fn clip_part_at(&self, f: &Attachment, card: Rect, x: i32, y: i32) -> Option<(Part, Rect)> {
        self.clip_parts(f, card)
            .into_iter()
            .rev()
            .find(|(_, r)| r.contains(x, y))
            .filter(|(part, r)| *part != Part::Surface || !self.clip_band(*r).contains(x, y))
    }
    fn clip_band(&self, stage: Rect) -> Rect {
        video_band(stage, self.clip_style().touch)
    }
    /// Where `part`, which lies on `r`, takes the pointer: a picture only
    /// over the band of its controls.
    pub(crate) fn clip_reach(&self, part: Part, r: Rect) -> Rect {
        let band = match part {
            Part::Surface => self.clip_band(r).height,
            _ => 0,
        };
        Rect::new(r.x, r.y, r.width, r.height - band)
    }
    /// Whether the pointer is on the band of a video in channel row `i`.
    fn clip_on_band(&self, i: usize, n: usize) -> bool {
        self.pointer.is_some_and(|(x, y)| {
            self.clip_cards(&self.front(), i)
                .into_iter()
                .any(|(at, card)| at == n && self.clip_band(inner(card)).contains(x, y))
        })
    }
    /// A press at `(x, y)` on the file drawn at `card`: none when the file
    /// has no player, else the part pressed, if any, and where along it.
    pub(crate) fn clip_hit(
        &self,
        f: &Attachment,
        card: Rect,
        (x, y): (i32, i32),
    ) -> Option<Option<(Part, f64)>> {
        plays(f)?;
        Some(
            self.clip_part_at(f, card, x, y)
                .map(|(part, r)| (part, along(r, x))),
        )
    }
    /// The parts of a player drawn at `card`, the picture first. A file that
    /// failed keeps only its download.
    pub(super) fn clip_parts(&self, f: &Attachment, card: Rect) -> Vec<(Part, Rect)> {
        self.clip_parts_in(f, card, self.clip_style())
    }
    /// The parts of a sound's card in the panel's media.
    pub(crate) fn clip_parts_beside(&self, f: &Attachment, card: Rect) -> Vec<(Part, Rect)> {
        self.clip_parts_in(f, card, beside(self.appearance.style))
    }
    fn clip_parts_in(&self, f: &Attachment, card: Rect, style: Type) -> Vec<(Part, Rect)> {
        let clip = self.clip(&f.id);
        let failed = clip.is_some_and(|c| c.state.failed);
        match plays(f) {
            Some(Kind::Video) if failed => {
                let fallback = self.clip_fallback(f, clip, inner(card));
                vec![(Part::Download, fallback.link)]
            }
            Some(Kind::Video) => video_parts(inner(card), style.touch),
            Some(Kind::Sound) => {
                let time = paint::sound_time(f, clip, None);
                let mut parts = sound_parts(f, card, &time, style).parts;
                if failed {
                    parts.retain(|(p, _)| *p == Part::Download);
                }
                parts
            }
            None => vec![],
        }
    }
    /// The cards of the players in row `i` of `front`, with their attachment.
    fn clip_cards(&self, front: &Front, i: usize) -> Vec<(usize, Rect)> {
        let row = &front.messages[i];
        let files = row.files();
        if !files.iter().any(|f| plays(f).is_some()) {
            return vec![];
        }
        front
            .parts(i)
            .filter(|p| plays(&files[p.first]).is_some())
            .map(|p| (p.first, p.rect))
            .collect()
    }
    /// The players' parts in row `i` of `front`, for the keyboard.
    pub(crate) fn clip_stops(&self, front: &Front, i: usize) -> Vec<(Control, Rect)> {
        let files = front.messages[i].files();
        self.clip_cards(front, i)
            .into_iter()
            .flat_map(|(n, card)| {
                self.clip_parts(&files[n], card)
                    .into_iter()
                    .map(move |(part, r)| (Control::Clip(i, n, part), r))
            })
            .collect()
    }

    /// The same in a row on screen, for the pointer too.
    pub(crate) fn clip_controls(&self, i: usize) -> Vec<(Control, Rect)> {
        self.clip_stops(&self.front(), i)
    }

    /// A press on a part, from the pointer, the keyboard or a thread row.
    /// `ratio` is where along the part it landed, for the sliders.
    pub(crate) fn clip_use(&mut self, of: &Carried, part: Part, ratio: Option<f64>) {
        let f = &of.file;
        if plays(f).is_none() {
            return;
        }
        let route = self.clip_route();
        match part {
            // The server finds a file by its message, which it has yet to get.
            Part::Surface | Part::Play if of.unsent() => {}
            Part::Surface | Part::Play => self.clip_toggle(of),
            Part::Seek => {
                if let Some(r) = ratio
                    && self.clip_seekable(f)
                {
                    let p = self.clip_player(f);
                    let at = r * p.clip.state.duration;
                    p.clip.seek(at, route);
                }
            }
            Part::Mute => self.clip_player(f).clip.toggle_mute(),
            Part::Volume => {
                if let Some(r) = ratio {
                    self.clip_player(f).clip.change_volume(r);
                }
            }
            Part::Full => self.clip_full(of),
            Part::Download => match &of.by {
                Owner::Channel(message) => self.start_save(message, &f.id),
                Owner::Private(id) => self.save_private_file(id, of.n),
            },
        }
    }
    /// The channel whose players are on screen; none for a conversation's.
    fn clip_room(&self) -> Option<usize> {
        (!self.social.open).then_some(self.active)
    }
    fn clip_player(&mut self, f: &Attachment) -> &mut Player {
        let kind = plays(f).unwrap_or(Kind::Sound);
        let room = self.clip_room();
        self.clips
            .players
            .entry(f.id.clone())
            .or_insert_with(|| Player {
                clip: Clip::new(kind, f.duration()),
                room,
                moved: false,
                paged: false,
            })
    }
    /// Play or pause. The first press asks for the file, which plays when
    /// it comes.
    fn clip_toggle(&mut self, of: &Carried) {
        use stellarr_client::social;
        let f = &of.file;
        let route = self.clip_route();
        let paged = self.viewed_clip().is_some_and(|v| v.id == f.id);
        let p = self.clip_player(f);
        p.paged = paged;
        if !p.clip.toggle(route) {
            return;
        }
        self.action = Some(match &of.by {
            Owner::Channel(message) => {
                self.clips.asked = Some(f.id.clone());
                let op = Op::Play(message.clone(), f.id.clone());
                Action::Chat(self.active, op)
            }
            // A refusal of this one names the file itself.
            Owner::Private(_) => Action::Social(social::Op::Play(Box::new(f.clone()))),
        });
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
    /// started in, while that room is open, or in the open thread; or in the
    /// open conversation.
    fn clip_shown(&self, id: &str, room: Option<usize>) -> bool {
        let has = |row: &Row| row.files().iter().any(|f| f.id == id);
        if room != self.clip_room() {
            return false;
        }
        if room.is_none() {
            let talk = self.social.talk_rows();
            return talk.is_some_and(|(rows, _)| rows.iter().any(has));
        }
        self.room().messages.iter().any(has)
            || self.panel.visible_thread_rows().any(has)
            || self.panel.sounds().any(|f| f.id == id)
            || self.viewed_clip().is_some_and(|f| f.id == id)
    }
    /// Plays the video on the viewer's page from its start.
    pub(crate) fn clip_onto_page(&mut self, of: &Carried) {
        let route = self.clip_route();
        let p = self.clip_player(&of.file);
        p.paged = true;
        p.clip.seek(0., route);
        if !p.clip.state.playing {
            self.clip_toggle(of);
        }
    }
    /// Stops the video whose page was closed: one on its way does not start.
    fn leave_clip_page(&mut self) -> bool {
        let shown = self.viewed_clip().map(|f| f.id.clone());
        let mut left = false;
        self.clips.players.retain(|id, p| {
            if !p.paged || shown.as_ref() == Some(id) {
                return true;
            }
            left = true;
            p.paged = false;
            p.clip.stop();
            !p.clip.state.loading
        });
        left
    }
    /// Follows every player; true when anything shown changed. A player
    /// whose message left the screen stops and goes, as the web's unmount.
    pub(crate) fn clip_tick(&mut self, now: u64) -> bool {
        self.clips.at = now;
        let measured = self.tick_waves();
        if self.clips.players.is_empty() {
            return false;
        }
        let left = self.leave_clip_page();
        let gone: Vec<String> = self
            .clips
            .players
            .iter()
            .filter(|(id, p)| !self.clip_shown(id, p.room))
            .map(|(id, _)| id.clone())
            .collect();
        let mut changed = measured || left || !gone.is_empty();
        for id in gone {
            self.clips.players.remove(&id);
            if self.clips.drag.as_ref().is_some_and(|d| d.id == id) {
                self.clips.drag = None;
            }
            if self.clip_full_id() == Some(id.as_str()) {
                self.clips.full = None;
            }
        }
        self.place_clips();
        let route = self.clip_route();
        for p in self.clips.players.values_mut() {
            p.moved = p.clip.tick(route.clone());
            changed |= p.moved;
        }
        changed
    }
    /// Tells the videos how large they are on the screen, those it matters to.
    fn place_clips(&mut self) {
        let clips = &self.clips.players;
        let large = clips.iter().filter(|(_, p)| p.clip.large());
        let places: Vec<_> = large
            .filter_map(|(id, _)| Some((id.clone(), self.clip_stage(id)?.0)))
            .collect();
        let scale = self.device_scale();
        let pixels = |side: u32| (side as f32 * scale).round() as u32;
        for (id, stage) in places {
            if let Some(p) = self.clips.players.get_mut(&id) {
                p.clip.place(pixels(stage.width), pixels(stage.height));
            }
        }
    }
    /// Whether a row on the view, or the whole window, shows a player that
    /// the last look moved on.
    pub(crate) fn clips_in_sight(&self) -> bool {
        if self.clip_viewer_open() || self.viewed_clip().is_some() {
            return true;
        }
        let new = |f: &Attachment| self.clips.players.get(&f.id).is_some_and(|p| p.moved);
        let moved = |row: &Row| row.files().iter().any(new);
        if self.social.open {
            let talk = self.social.talk_rows();
            return talk.is_some_and(|(rows, t)| rows[t.visible()].iter().any(moved));
        }
        let room = self.rooms.get(self.active);
        room.into_iter()
            .flat_map(|r| &r.messages[r.timeline.visible()])
            .chain(self.panel.visible_thread_rows())
            .any(moved)
            || self.sounds_beside(0).any(new)
    }
    /// Whether anything in a message plays aloud.
    pub fn clip_heard(&self) -> bool {
        self.clips.players.values().any(|p| p.clip.heard())
    }
    /// The videos that play, in a window that is `visible` or not.
    pub(crate) fn clip_videos(&self, visible: bool) -> impl Iterator<Item = Video> {
        let plays = |c: &Clip| c.kind == Kind::Video && c.state.playing && c.picture.is_some();
        let players = self.clips.players.iter();
        players
            .filter(move |(_, p)| plays(&p.clip))
            .map(move |(id, p)| {
                let heard = p.clip.heard();
                // Only a silent one has to be looked for.
                let place = (visible && !heard).then(|| self.clip_place(id)).flatten();
                let (in_sight, fills) = place.unwrap_or_default();
                Video {
                    visible,
                    heard,
                    in_sight,
                    fills,
                    ..Video::default()
                }
            })
    }
    /// How much of a video can be seen, and how much of the window that is,
    /// both from 0 to 1.
    fn clip_place(&self, id: &str) -> Option<(f32, f32)> {
        let window = Rect::new(0, 0, self.geometry.w, self.geometry.h);
        let (stage, view) = self.clip_stage(id)?;
        let area = |r: Rect| r.width as f32 * r.height as f32;
        let seen = stage.intersection(view).map_or(0., area);
        Some((seen / area(stage).max(1.), seen / area(window).max(1.)))
    }
    /// A video's place on the screen, and the part of the window it may show
    /// in.
    fn clip_stage(&self, id: &str) -> Option<(Rect, Rect)> {
        let window = Rect::new(0, 0, self.geometry.w, self.geometry.h);
        if self.clip_screen().is_some_and(|s| s.file().id == id) {
            return Some((self.clip_screen_stage()?, window));
        }
        let thread = self.thread_front();
        std::iter::once(self.front())
            .chain(thread)
            .find_map(|front| {
                front.timeline.visible().find_map(|i| {
                    let files = front.messages[i].files();
                    let cards = self.clip_cards(&front, i);
                    let (_, card) = cards.into_iter().find(|(n, _)| files[*n].id == id)?;
                    Some((inner(card), front.view))
                })
            })
    }
    /// Stops what plays out of an encrypted message and lets go of its
    /// bytes.
    pub(crate) fn forget_sealed_clips(&mut self) {
        let stays = |id: &str| !id.starts_with(stellarr_client::social::SEALED);
        let clips = &mut self.clips;
        clips.players.retain(|id, _| stays(id));
        clips.waves.keep(stays);
        if clips.drag.as_ref().is_some_and(|d| !stays(&d.id)) {
            clips.drag = None;
        }
        if clips.full.as_ref().is_some_and(|v| !stays(&v.of.file.id)) {
            clips.full = None;
        }
    }
    /// When to follow the players next: for a video's next picture, the next
    /// step of a sound's time, as often as a browser says it, or news of a
    /// file under way.
    pub(crate) fn clip_deadline(&self) -> Option<u64> {
        let clips = self.clips.players.values().map(|p| &p.clip);
        let step = clips.filter(|c| c.busy()).map(Clip::rest).min()?;
        Some(self.clips.at + step)
    }

    fn clip_full_id(&self) -> Option<&str> {
        Some(self.clips.full.as_ref()?.of.file.id.as_str())
    }
    pub(crate) fn clip_viewer_open(&self) -> bool {
        self.clips.full.is_some()
    }
    /// Whether the window is to be full screen for a message's video or for
    /// a player in its card.
    pub fn clip_fullscreen(&self) -> bool {
        self.clip_viewer_open() || self.player_full()
    }
    /// Opens the video over the whole window, or closes it and gives the
    /// keyboard back to the card's button.
    fn clip_full(&mut self, of: &Carried) {
        if self.clips.full.take().is_none() {
            self.clips.full = Some(Screen::new(of.clone()));
            return;
        }
        // The page it filled the window from has the keyboard back there.
        if let Some(page) = self.clip_page_mut() {
            page.focus = Some(Part::Full);
            return;
        }
        match &of.by {
            Owner::Channel(id) => {
                let mut rows = self.room().messages.iter();
                let row = rows.position(|r| r.wire().is_some_and(|w| w.id == *id));
                // The open thread kept its place.
                if let Some(i) = row.filter(|_| !self.panel_has_focus()) {
                    self.focus.focused = Some(Control::Clip(i, of.n, Part::Full));
                }
            }
            Owner::Private(id) => self.focus_private_clip(id, of.n, Part::Full),
        }
    }

    /// Press, drag and keys over the players in the room. True when used.
    pub(crate) fn clip_event(&mut self, event: &Event) -> bool {
        match event {
            Event::Move(x, y) if self.clips.drag.is_some() => {
                // One held in the panel leaves the pointer with the panel.
                match &mut self.pointer {
                    Some(at) => *at = (*x, *y),
                    None => self.panel.point(*x, *y),
                }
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
                let Some(Control::Clip(i, n, part)) = self.hit() else {
                    return false;
                };
                if part == Part::Surface && self.clip_on_band(i, n) {
                    // Between the controls their band takes the press.
                    self.focus.pressed = None;
                    self.panel.keys(Keys::Elsewhere);
                    return true;
                }
                let Some((_, track)) = self
                    .clip_controls(i)
                    .into_iter()
                    .find(|(c, _)| *c == Control::Clip(i, n, part))
                else {
                    return false;
                };
                let Some(of) = self.channel_front().messages[i].carried(n) else {
                    return false;
                };
                if !self.clip_grab(&of, part, track) {
                    return false;
                }
                self.focus.focused = Some(Control::Clip(i, n, part));
                self.focus.pressed = None;
                self.panel.keys(Keys::Elsewhere);
                true
            }
            Event::Key(key) => {
                let Some(Control::Clip(i, n, part)) = self.focus.focused else {
                    return false;
                };
                let row = self.channel_front().messages.get(i);
                let Some(of) = row.and_then(|row| row.carried(n)) else {
                    return false;
                };
                self.clip_key(&of, part, *key)
            }
            _ => false,
        }
    }
    /// Takes hold of a slider that lies on `track`, where the pointer is.
    /// False when that part is none, or cannot be moved.
    pub(crate) fn clip_grab(&mut self, of: &Carried, part: Part, track: Rect) -> bool {
        let slides = match part {
            Part::Seek => self.clip_seekable(&of.file),
            part => part == Part::Volume,
        };
        if slides {
            // Over the panel it is the panel that has the pointer.
            let at = self.pointer.or(self.panel.pointed());
            let x = at.map_or(track.x, |p| p.0);
            self.clips.drag = Some(Drag {
                id: of.file.id.clone(),
                part,
                track,
                ratio: along(track, x),
            });
        }
        slides
    }
    /// The pointer holds a slider.
    pub(crate) fn clip_dragged(&self) -> bool {
        self.clips.drag.is_some()
    }
    /// The pointer let go of a slider: the file moves there, or the level
    /// changes.
    fn clip_drop(&mut self, d: Drag) {
        let route = self.clip_route();
        let p = match self.clip_attachment(&d.id) {
            Some(f) => self.clip_player(&f),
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
        self.front()
            .messages
            .iter()
            .chain(self.panel.visible_thread_rows())
            .flat_map(Row::files)
            .chain(self.panel.sounds())
            .chain(self.viewed_clip())
            .find(|f| f.id == id)
            .cloned()
    }
    /// The web's slider keys: five seconds along a waveform, a hundredth
    /// of the length along a video's bar and a tenth with Page Up and Page
    /// Down, one percent of the volume and ten with the page keys.
    pub(crate) fn clip_key(&mut self, of: &Carried, part: Part, key: Key) -> bool {
        let f = &of.file;
        let kind = plays(f);
        let route = self.clip_route();
        match part {
            Part::Seek => {
                if !self.clip_seekable(f) {
                    return matches!(key, Key::Left | Key::Right | Key::Home | Key::End);
                }
                let p = self.clip_player(f);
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
                let p = self.clip_player(f);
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
        let row = self.channel_front().messages.get(i);
        if let Some(of) = row.and_then(|row| row.carried(n)) {
            self.clip_press(&of, part);
        }
    }
    /// The same for a file of either world.
    pub(crate) fn clip_press(&mut self, of: &Carried, part: Part) {
        // A slider takes its point from the pointer; Enter changes nothing.
        if !matches!(part, Part::Seek | Part::Volume) {
            self.clip_use(of, part, None);
        }
    }
}

impl ChatScene {
    /// The video that has the window to itself, or else the viewer's page.
    fn clip_screen(&self) -> Option<&Screen> {
        self.clips.full.as_ref().or(self.clip_page())
    }
    fn clip_screen_mut(&mut self) -> Option<&mut Screen> {
        if self.clips.full.is_some() {
            return self.clips.full.as_mut();
        }
        self.clip_page_mut()
    }
    /// The file of the video on the viewer's page.
    fn viewed_clip(&self) -> Option<&Attachment> {
        Some(self.clip_page()?.file())
    }
    /// Its stage: as large as the window, or the page's `room`, allows at the
    /// picture's shape.
    fn clip_screen_stage(&self) -> Option<Rect> {
        let f = self.clip_screen()?.file();
        let r = self
            .clip(&f.id)
            .and_then(|c| c.picture.as_ref())
            .map_or_else(|| ratio(f), |p| p.width() as f64 / p.height() as f64);
        let room = if self.clip_viewer_open() {
            Rect::new(0, 0, self.geometry.w, self.geometry.h)
        } else {
            self.gallery_room()
        };
        let (w, h) = (room.width as f64, room.height as f64);
        let (sw, sh) = if w / h > r { (h * r, h) } else { (w, w / r) };
        Some(Rect::new(
            room.x + ((w - sw) / 2.).round() as i32,
            room.y + ((h - sh) / 2.).round() as i32,
            sw.round().max(1.) as u32,
            sh.round().max(1.) as u32,
        ))
    }
    /// Its controls; one that cannot be played has none.
    pub(crate) fn clip_screen_parts(&self) -> Vec<(Part, Rect)> {
        let Some((screen, stage)) = self.clip_screen().zip(self.clip_screen_stage()) else {
            return vec![];
        };
        let failed = self.clip(&screen.file().id).is_some_and(|c| c.state.failed);
        if failed {
            vec![]
        } else {
            video_parts(stage, self.appearance.style.touch)
        }
    }
    /// What the video on the screen takes of the input: a press or a drag on
    /// one of its controls, and the keys of the one that has the keyboard.
    pub(crate) fn clip_screen_event(&mut self, event: &Event) -> bool {
        let Some(of) = self.clip_screen().map(|screen| screen.of.clone()) else {
            return false;
        };
        let parts = self.clip_screen_parts();
        let band = self
            .clip_screen_stage()
            .map(|stage| video_band(stage, self.appearance.style.touch));
        let hit = self.pointer.and_then(|(x, y)| {
            let hit = parts.iter().rev().find(|(_, r)| r.contains(x, y))?;
            let bare = hit.0 == Part::Surface && band.is_some_and(|band| band.contains(x, y));
            (!bare).then_some(*hit)
        });
        let Some(screen) = self.clip_screen_mut() else {
            return false;
        };
        let focus = screen.focus;
        match event {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                let Some(d) = &mut self.clips.drag else {
                    return false;
                };
                d.ratio = along(d.track, *x);
            }
            Event::Down => {
                screen.pressed = hit.map(|(part, _)| part);
                screen.focus = screen.pressed;
                self.clips.drag = None;
                let Some((part, track)) = hit else {
                    return false;
                };
                self.clip_grab(&of, part, track);
            }
            Event::Up => {
                let pressed = screen.pressed.take();
                if let Some(d) = self.clips.drag.take() {
                    self.clip_drop(d);
                } else if pressed.is_some() && hit.map(|(part, _)| part) == pressed {
                    self.clip_press(&of, pressed.unwrap_or(Part::Surface));
                } else {
                    return pressed.is_some();
                }
            }
            Event::Leave | Event::Blur => {
                self.pointer = None;
                if matches!(event, Event::Blur) {
                    self.clips.drag = None;
                }
                return false;
            }
            Event::Key(Key::Enter) if focus.is_some() => {
                self.clip_press(&of, focus.unwrap_or(Part::Surface));
            }
            Event::Text(text) if text == " " && focus.is_some() => {
                self.clip_press(&of, focus.unwrap_or(Part::Surface));
            }
            Event::Key(key) => {
                return focus.is_some_and(|part| self.clip_key(&of, part, *key));
            }
            _ => return false,
        }
        true
    }
    /// Every input while a video fills the window. Escape or the button
    /// leaves; Tab walks its controls.
    pub(crate) fn clip_viewer_event(&mut self, event: &Event) -> bool {
        let Some(of) = self.clips.full.as_ref().map(|full| full.of.clone()) else {
            return false;
        };
        if self.clip_screen_event(event) {
            return true;
        }
        match event {
            Event::Key(Key::Escape) => self.clip_full(&of),
            Event::Tab { reverse } => {
                let order: Vec<Part> = self.clip_screen_parts().iter().map(|p| p.0).collect();
                if let Some(full) = &mut self.clips.full
                    && !order.is_empty()
                {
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
    use crate::accessibility::{Snapshot, Target};
    use accesskit::{Node, Role};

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
        /// A part's name and role.
        fn clip_name(
            &self,
            f: &Attachment,
            clip: Option<&Clip>,
            part: Part,
            full: bool,
        ) -> (String, Role) {
            let name = spoken_name(f);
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
                Part::Download => (self.save_name(&f.id, &name), Role::Button),
            }
        }
        /// The players of row `i` of `front`.
        pub(crate) fn accessible_clips(&self, tree: &mut Snapshot, front: &Front, i: usize) {
            let files = front.messages[i].files();
            for (c, r) in self.clip_stops(front, i) {
                let Control::Clip(_, n, part) = c else {
                    continue;
                };
                let Some(r) = r.intersection(front.view) else {
                    continue;
                };
                let f = &files[n];
                let (name, role) = self.clip_words(f, part);
                let (at, focused) = self.row_node(front, c);
                let node = tree.control(at, r, role, &name, focused);
                self.clip_node(node, f, part);
            }
        }
        /// The name and the role of a part of the player of `f`.
        pub(crate) fn clip_words(&self, f: &Attachment, part: Part) -> (String, Role) {
            self.clip_name(f, self.clip(&f.id), part, false)
        }
        /// What that part's node says besides them.
        pub(crate) fn clip_node(&self, node: &mut Node, f: &Attachment, part: Part) {
            values(node, f, self.clip(&f.id), part);
            if part == Part::Download {
                self.save_node(node, &f.id);
            }
        }
        /// Why something that was to play does not, as the web says it as it
        /// happens: a video politely, a sound at once.
        pub(crate) fn unplayed(&self) -> (String, &'static str) {
            let (mut videos, mut sound) = (vec![], "");
            for (id, player) in &self.clips.players {
                let (clip, state) = (&player.clip, &player.clip.state);
                if clip.kind == Kind::Sound && (state.failed || state.fetch_failed) {
                    sound = web!("attachment.playbackError");
                } else if state.failed
                    && let Some(f) = self.clip_attachment(id)
                {
                    let why = if state.unsupported {
                        web!("attachment.formatUnsupported").into()
                    } else {
                        play_label(Some(clip), &spoken_name(&f))
                    };
                    videos.push(why);
                } else if state.fetch_failed {
                    videos.push(web!("attachment.playbackError").into());
                }
            }
            videos.sort();
            (videos.join("\n"), sound)
        }
        /// The video over the whole window: a dialog named for it and its
        /// controls, the one the keyboard is on marked.
        pub(crate) fn accessible_clip_viewer(&self, tree: &mut Snapshot) {
            let Some((screen, stage)) = self.clip_screen().zip(self.clip_screen_stage()) else {
                return;
            };
            let mut dialog = Node::new(Role::Dialog);
            dialog.set_label(spoken_name(screen.file()));
            dialog.set_modal();
            tree.plain(Target::Read, stage, dialog);
            let outer = tree.enter();
            self.accessible_clip_screen(tree, 0);
            tree.leave(outer);
        }
        /// The controls of the video that has the window or the page, the
        /// first of them the viewer's `from`th.
        pub(crate) fn accessible_clip_screen(&self, tree: &mut Snapshot, from: usize) {
            let Some(screen) = self.clip_screen() else {
                return;
            };
            let (f, full) = (screen.file(), self.clip_viewer_open());
            let clip = self.clip(&f.id);
            for (k, (part, r)) in self.clip_screen_parts().into_iter().enumerate() {
                let (name, role) = self.clip_name(f, clip, part, full);
                let on = screen.focus == Some(part);
                let node = tree.control(Target::Viewer(from + k), r, role, &name, on);
                values(node, f, clip, part);
            }
        }
        /// Puts the keyboard on control `k` of that video.
        pub(crate) fn focus_clip_screen(&mut self, k: usize) -> bool {
            let part = self.clip_screen_parts().get(k).map(|(part, _)| *part);
            if let (Some(_), Some(screen)) = (part, self.clip_screen_mut()) {
                screen.focus = part;
            }
            part.is_some()
        }
    }
}
