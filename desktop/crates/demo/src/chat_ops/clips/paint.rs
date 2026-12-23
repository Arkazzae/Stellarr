//! How a player looks, after the web's `.att-audio` and `.att-video`: a
//! sound's card with its waveform and time, a video's picture with the bar
//! of controls along its foot, shown while the pointer or the keyboard is
//! on it.
use super::*;
use crate::channel_panel::Target as PanelTarget;
use crate::chat_ops::saves::Save;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Pose, STANDARD, Timing};
use stellarr_ui::paint::Fit;
use stellarr_ui::text::{LineBox, baseline, centred};

/// `--veil`, `--veil-strong`, `--on-veil`, the same under every theme.
const VEIL: Color = Color::rgba(10, 10, 10, 191);
const VEIL_STRONG: Color = Color::rgba(6, 6, 6, 235);
const ON_VEIL: Color = rgb(242, 242, 242);
/// The mark's edge, 24% of `--on-veil`, and a pointed control's ground, 20%.
const EDGE: Color = Color::rgba(242, 242, 242, 61);
const LIT: Color = Color::rgba(242, 242, 242, 51);

/// The waveform's bars: a floor that keeps silence a line, and the range
/// above it.
const BAR_FLOOR: f32 = 3.;
const BAR_RANGE: f32 = 19.;
/// `.wave i`'s own transition.
const BARS: Timing = Timing::new(120, STANDARD);
/// The mark and the controls of a video, which reduced motion shows at once.
const SHOWN: Timing = FAST.calm(Calm::None);
const NAME: Face = Face::new(12, 500);
const NEWS: Face = Face::new(11, 500);

/// The words in a sound's time slot: why it does not play, that it is on
/// its way, or the time against the length. At `preview`, the time a click
/// there would go to.
pub(super) fn sound_time(f: &Attachment, clip: Option<&Clip>, preview: Option<f64>) -> String {
    let state = clip.map(|c| &c.state);
    if state.is_some_and(|s| s.failed || s.fetch_failed) {
        return web!("attachment.playbackError").into();
    }
    if state.is_some_and(|s| s.loading) {
        return web!("common.loading").into();
    }
    let Some(total) = total(f, clip) else {
        return String::new();
    };
    let now = match (preview, clip) {
        (Some(at), _) => at,
        (None, Some(c)) => c.state.position,
        (None, None) => 0.,
    };
    format!("{} / {total}", clock(now))
}

/// `.video-fallback`: why a video does not play, in the middle of its
/// stage over the download.
pub(super) struct Fallback {
    words: String,
    room: u32,
    lines: usize,
    top: i32,
    pub(super) link: Rect,
    /// The download's own words: how it goes, or what a press does.
    press: String,
}
impl Fallback {
    const LINE: u32 = 21;

    fn new(words: String, press: String, stage: Rect) -> Self {
        let room = stage.width.saturating_sub(24);
        let lines = wrap(&words, 13, room).take(4).count();
        let tall = Self::LINE as i32 * (lines as i32 + 1);
        let top = stage.y + (stage.height as i32 - tall) / 2;
        let w = width(&press, 13).min(room);
        Self {
            press,
            words,
            room,
            lines,
            top,
            link: Rect::new(
                stage.x + (stage.width as i32 - w as i32) / 2,
                top + tall - Self::LINE as i32,
                w,
                Self::LINE,
            ),
        }
    }
    fn draw(&self, s: &mut Surface, stage: Rect, link: bool) {
        let over = centred(13, Self::LINE);
        let cx = stage.x + stage.width as i32 / 2;
        let lines = wrap(&self.words, 13, self.room).take(self.lines);
        for (n, line) in lines.enumerate() {
            let y = self.top + Self::LINE as i32 * n as i32 + over;
            draw(s, cx - width(line, 13) as i32 / 2, y, line, 13, ON_VEIL)
        }
        if link {
            let r = self.link;
            let end = r.x + r.width as i32;
            view::label(s, r.x, r.y + over, end, &self.press, 13, ON_VEIL);
            let under = r.y + over + baseline(13) + 1;
            s.fill(Rect::new(r.x, under, r.width, 1), ON_VEIL);
        }
    }
}

/// A 3 px bar with what has passed in the accent and a round thumb, as the
/// web's range inputs.
fn slider(s: &mut Surface, r: Rect, value: f64, rest: Color) {
    let value = value.clamp(0., 1.);
    let mid = r.y + r.height as i32 / 2;
    let done = (value * r.width as f64).round() as u32;
    s.fill(Rect::new(r.x, mid - 1, done, 3), BRAND);
    s.fill(
        Rect::new(r.x + done as i32, mid - 1, r.width - done, 3),
        rest,
    );
    let along = (value * f64::from(r.width.saturating_sub(10))).round() as i32;
    s.rounded(Rect::new(r.x + along, mid - 5, 10, 10), 5, LILAC);
}

/// `picture`'s place inside `area` at its own shape, as `object-fit:
/// contain`.
fn contain(area: Rect, w: u32, h: u32) -> Rect {
    let scale = (area.width as f64 / w.max(1) as f64).min(area.height as f64 / h.max(1) as f64);
    let (dw, dh) = (
        (w as f64 * scale).round().max(1.) as u32,
        (h as f64 * scale).round().max(1.) as u32,
    );
    Rect::new(
        area.x + (area.width as i32 - dw as i32) / 2,
        area.y + (area.height as i32 - dh as i32) / 2,
        dw,
        dh,
    )
}

/// The controls' fade: clear at the top of `band`, the veil from 46% down,
/// inside the stage's lower corners.
fn shade(s: &mut Surface, band: Rect, radius: u32) {
    let full = f64::from(band.height) * 0.46;
    for row in 0..band.height {
        let share = ((f64::from(row) + 0.5) / full).min(1.);
        let alpha = (share * f64::from(VEIL_STRONG.a)).round() as u8;
        let left = band.height - row;
        let inset = if left > radius {
            0
        } else {
            let (r, up) = (f64::from(radius), f64::from(radius - left) + 0.5);
            (r - (r * r - up * up).max(0.).sqrt()).round() as u32
        };
        let line = Rect::new(
            band.x + inset as i32,
            band.y + row as i32,
            band.width.saturating_sub(2 * inset),
            1,
        );
        s.fill(
            line,
            Color::rgba(VEIL_STRONG.r, VEIL_STRONG.g, VEIL_STRONG.b, alpha),
        );
    }
}

/// Where a player shows, which says whose pointer and keyboard it answers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Home {
    /// A row on the view and the file in it, whose parts take the keyboard.
    Row(usize, usize),
    /// A message of the open thread.
    Thread,
    /// An item of the panel's media.
    Panel(usize),
    /// The viewer's page.
    Page,
    /// The whole window.
    Window,
}
impl Home {
    /// Over the page or the window, with nothing of the room beside it.
    fn alone(self) -> bool {
        matches!(self, Home::Page | Home::Window)
    }
}
/// A player as it is drawn.
#[derive(Clone, Copy)]
struct Shown<'a> {
    f: &'a Attachment,
    clip: Option<&'a Clip>,
    home: Home,
    style: Type,
}
impl<'a> Shown<'a> {
    /// A part's own name among the moving things: a file may show in its
    /// channel, in a thread and in the panel at once.
    fn id(self, part: Part) -> (&'a str, u8, Part) {
        let home = match self.home {
            Home::Row(..) => 0,
            Home::Thread => 1,
            Home::Panel(_) => 2,
            Home::Page => 3,
            Home::Window => 4,
        };
        (&self.f.id, home, part)
    }
    fn state(self) -> Option<&'a media::Playback> {
        self.clip.map(|c| &c.state)
    }
}

impl ChatScene {
    /// What stands on the stage of a video that does not play: why, or why
    /// it could not be saved, and the download as it goes.
    pub(super) fn clip_fallback(
        &self,
        f: &Attachment,
        clip: Option<&Clip>,
        stage: Rect,
    ) -> Fallback {
        if let Some(Save::Failed(reason)) = self.save_of(&f.id) {
            return Fallback::new(reason.into(), web!("attachment.retry").into(), stage);
        }
        // A format no FFmpeg here reads says so.
        let words = if clip.is_some_and(|c| c.state.unsupported) {
            web!("attachment.formatUnsupported").to_owned()
        } else {
            play_label(clip, &spoken_name(f))
        };
        let save = || self.save_words(&f.id).map(|(words, _)| words);
        let press = self.stop_label(&f.id).or_else(save);
        let press = press.unwrap_or_else(|| web!("common.download").into());
        Fallback::new(words, press, stage)
    }
    /// Draws a player in place of the file card; false when the file is
    /// not one that plays. `key` is the row and attachment of a channel
    /// row; an open thread's has none.
    pub(crate) fn draw_clip_card(
        &self,
        s: &mut Surface,
        f: &Attachment,
        key: Option<(usize, usize)>,
        card: Rect,
    ) -> bool {
        let Some(kind) = plays(f) else {
            return false;
        };
        let shown = Shown {
            f,
            clip: self.clip(&f.id),
            home: key.map_or(Home::Thread, |(i, n)| Home::Row(i, n)),
            style: self.clip_style(),
        };
        match kind {
            Kind::Video => self.paint_clip_video(s, shown, card),
            Kind::Sound => self.paint_clip_sound(s, shown, card),
        }
        true
    }
    /// Draws the sound of item `i` of the panel's media at `card`.
    pub(crate) fn draw_clip_beside(&self, s: &mut Surface, f: &Attachment, i: usize, card: Rect) {
        let shown = Shown {
            f,
            clip: self.clip(&f.id),
            home: Home::Panel(i),
            style: beside(self.appearance.style),
        };
        self.paint_clip_sound(s, shown, card);
    }
    /// Whether `part` shows that it has the keyboard.
    fn clip_focused(&self, c: Shown, part: Part) -> bool {
        match c.home {
            Home::Panel(i) => self.panel.keyed(PanelTarget::Sound(i, part)),
            _ if !self.keyboard_led() => false,
            Home::Row(i, n) => self.on_row(Control::Clip(i, n, part)).1,
            Home::Thread => {
                let held = self.thread_file_keyed(c.f);
                matches!(held, Some(Control::Clip(_, _, at)) if at == part)
            }
            Home::Page | Home::Window => self.clip_screen().is_some_and(|v| v.focus == Some(part)),
        }
    }
    /// The pointer where this player shows.
    fn clip_pointer(&self, c: Shown) -> Option<(i32, i32)> {
        if c.home == Home::Page && self.gallery_menu_open() {
            return None;
        }
        self.pointed(!matches!(c.home, Home::Thread | Home::Panel(_)))
    }
    /// Whether the pointer is on `part`, drawn at `r`.
    fn clip_hot(&self, c: Shown, part: Part, r: Rect) -> bool {
        self.clip_pointer(c).is_some_and(|(x, y)| r.contains(x, y))
            && match c.home {
                Home::Row(i, n) => self.on_row(Control::Clip(i, n, part)).0,
                Home::Panel(i) => self.panel_hover() == Some(PanelTarget::Sound(i, part)),
                Home::Thread | Home::Page | Home::Window => true,
            }
    }
    /// Where a slider the pointer holds would go.
    fn clip_held(&self, c: Shown, part: Part) -> Option<f64> {
        let drag = self.clips.drag.as_ref()?;
        (drag.id == c.f.id && drag.part == part).then_some(drag.ratio)
    }

    fn paint_clip_sound(&self, s: &mut Surface, c: Shown, card: Rect) {
        let tones = self.appearance.tones;
        let (f, state) = (c.f, c.state());
        s.rounded(card, 10, PANEL);
        s.border(card, 10, 1, tones.line_subtle);
        let at = sound_parts(f, card, &sound_time(f, c.clip, None), c.style);
        let failed = state.is_some_and(|s| s.failed);
        let playing = state.is_some_and(|s| s.playing);
        for &(part, r) in &at.parts {
            let right = !matches!(part, Part::Play | Part::Seek);
            s.inside((right, false), |s| match part {
                Part::Play => {
                    let off = failed || state.is_some_and(|s| s.loading);
                    self.paint_clip_play(s, c, r, playing, off);
                }
                Part::Seek => self.paint_clip_wave(s, c, r, at.time),
                Part::Mute | Part::Volume if failed => {}
                Part::Mute | Part::Volume => self.paint_clip_volume(s, c, part, r, false),
                _ => self.paint_clip_download(s, c, r),
            })
        }
        s.inside((false, false), |s| self.clip_foot(s, c, &at, failed))
    }
    /// The last line of a sound's card.
    fn clip_foot(&self, s: &mut Surface, c: Shown, at: &Sound, failed: bool) {
        let f = c.f;
        // What the file is: a name that gives way, then its size.
        let mut end = at.foot.x + at.foot.width as i32;
        if failed && let Some((_, r)) = at.parts.iter().find(|(p, _)| *p == Part::Download) {
            end = r.x - 10
        }
        let mut x = at.foot.x;
        let y = LineBox::centred(12, at.foot.y, at.foot.height);
        let name = if f.is_voice_message {
            let top = y.top(12, s.scale()) + baseline(12) - 12;
            icon(s, "mic", x, top, 12, DIM);
            x += 12 + 7;
            web!("attachment.voiceMessageLabel")
        } else {
            f.name.as_str()
        };
        // A voice message has no button to show how its saving goes, and a
        // failure needs the room of the whole line.
        let unsaved = matches!(self.save_of(&f.id), Some(Save::Failed(_)));
        if let Some((words, ink)) = self.save_words(&f.id)
            && (unsaved || f.is_voice_message)
        {
            view::label_face(s, x, y, end, &words, NAME, ink);
            return;
        }
        let size = (!f.is_voice_message).then(|| channel_panel::bytes(f.size));
        let dot = TIME.width("·") as i32 + 7;
        let wide = size.as_ref().map_or(0, |v| 7 + dot + TIME.width(v) as i32);
        view::label_face(s, x, y, end - wide, name, NAME, BODY);
        if let Some(size) = size {
            let after = (x + NAME.width(name) as i32).min(end - wide) + 7;
            TIME.draw(s, after, y, "·", DIM);
            TIME.draw(s, after + dot, y, &size, DIM);
        }
    }
    /// `.play-btn`: the accent circle, which grows a little under the
    /// pointer and pales when a press does nothing.
    fn paint_clip_play(&self, s: &mut Surface, c: Shown, r: Rect, playing: bool, off: bool) {
        let hot = !off && self.clip_hot(c, Part::Play, r);
        let id = c.id(Part::Play);
        let ground = if hot {
            self.appearance.tones.accent_hover
        } else {
            self.rail_tone(BRAND)
        };
        let ground = s.ease("clip play", id, ground, FAST);
        let grown = s.ease("clip play size", id, if hot { 1.05 } else { 1. }, FAST);
        let pose = Pose::faded(if off { 0.5 } else { 1. }).scaled(grown);
        s.group(pose, r, |s| {
            s.rounded(r, r.width / 2, ground);
            let inset = (r.width as i32 - 12) / 2;
            let name = if playing { "pause" } else { "play" };
            icon(s, name, r.x + inset, r.y + inset, 13, ON_BRAND);
        });
        if self.clip_focused(c, Part::Play) {
            self.rail_ring(s, r, r.width / 2, 2, false);
        }
    }
    /// `.media-tool`: a quiet icon whose round ground comes with the
    /// pointer.
    fn paint_clip_tool(
        &self,
        s: &mut Surface,
        c: Shown,
        part: Part,
        r: Rect,
        name: &str,
        size: u32,
    ) {
        let hot = self.clip_hot(c, part, r);
        let ink = self.paint_clip_ground(s, c, part, r, hot);
        // Half a pixel goes down and to the right, as in the browser.
        let inset = (r.width as i32 - size as i32 + 1) / 2;
        icon(s, name, r.x + inset, r.y + inset, size, ink);
    }
    /// The ground and the ring under a quiet icon, and the icon's colour.
    fn paint_clip_ground(
        &self,
        s: &mut Surface,
        c: Shown,
        part: Part,
        r: Rect,
        hot: bool,
    ) -> Color {
        let over = self.rail_tone(OVER);
        let ground = if hot { over } else { faint(over) };
        let ground = s.ease("clip tool ground", c.id(part), ground, FAST);
        s.rounded(r, r.width / 2, ground);
        if self.clip_focused(c, part) {
            self.rail_ring(s, r, r.width / 2, 2, false);
        }
        let ink = self.rail_tone(if hot { INK } else { DIM });
        s.ease("clip tool", c.id(part), ink, FAST)
    }
    /// The button that saves a sound, which shows how that goes.
    fn paint_clip_download(&self, s: &mut Surface, c: Shown, r: Rect) {
        let hot = self.clip_hot(c, Part::Download, r);
        let ink = self.paint_clip_ground(s, c, Part::Download, r, hot);
        let lit = hot || self.clip_focused(c, Part::Download);
        self.save_mark(s, &c.f.id, c.id(Part::Download), r, 14, (lit, ink));
    }
    /// The waveform: what has played, what a click would add, what is
    /// ahead, a line where the pointer is, and the time.
    fn paint_clip_wave(&self, s: &mut Surface, c: Shown, wave: Rect, time: Rect) {
        let (f, state, style) = (c.f, c.state(), c.style);
        let tones = self.appearance.tones;
        let seekable = self.clip_seekable(f);
        let hover = self.clip_held(c, Part::Seek).or_else(|| {
            let (x, _) = self.clip_pointer(c)?;
            (seekable && self.clip_hot(c, Part::Seek, wave)).then(|| along(wave, x))
        });
        let flat = [media::peaks::PLACEHOLDER; media::peaks::BAR_COUNT];
        let peaks = c.clip.and_then(|c| c.peaks.as_deref()).unwrap_or(&flat);
        let bars = peaks.len().max(1) as f64;
        let reach = |share: f64| (share * bars).round() as usize;
        let played = reach(state.map_or(0., |s| s.progress()));
        let previewed = hover.map_or(0, reach);
        let gap = if style.slim { 1. } else { 2. };
        let step = (f64::from(wave.width) + gap) / bars;
        let done = self.rail_tone(BRAND);
        for (k, peak) in peaks.iter().enumerate() {
            let left = wave.x + (k as f64 * step).round() as i32;
            let right = wave.x + ((k + 1) as f64 * step - gap).round() as i32;
            let h = (BAR_FLOOR + (peak.clamp(0., 1.) * BAR_RANGE).round()) as u32;
            let color = if k < played {
                done
            } else if k < previewed {
                tones.accent_quiet
            } else {
                tones.line_strong
            };
            let color = s.ease("clip bar", (c.id(Part::Seek), k), color, BARS);
            let bar = Rect::new(
                left,
                wave.y + (wave.height as i32 - h as i32) / 2,
                (right - left).max(1) as u32,
                h,
            );
            s.rounded(bar, 1, color);
        }
        if let Some(h) = hover {
            let x = wave.x + (h * wave.width as f64).round() as i32 - 1;
            s.rounded(Rect::new(x, wave.y, 2, wave.height), 1, INK);
        }
        if seekable && self.clip_focused(c, Part::Seek) {
            self.rail_ring(s, wave, 3, 3, false);
        }
        let ahead = hover.filter(|_| seekable);
        let preview = ahead.map(|h| h * state.map_or(0., |s| s.duration));
        let shown = sound_time(f, c.clip, preview);
        let broken = state.is_some_and(|s| s.failed || s.fetch_failed);
        let (face, color) = match ahead {
            _ if broken => (Face::regular(11), RED),
            Some(_) => (TIME, LILAC),
            None => (TIME, DIM),
        };
        let x = if style.slim {
            time.x
        } else {
            time.x + time.width as i32 - face.width(&shown) as i32
        };
        let y = LineBox::centred(face.size(), time.y, time.height);
        face.draw(s, x, y, &shown, color);
    }

    /// The mute button or the volume slider, on the card or on the veil.
    fn paint_clip_volume(&self, s: &mut Surface, c: Shown, part: Part, r: Rect, veil: bool) {
        let level = self
            .clip_held(c, Part::Volume)
            .unwrap_or_else(|| c.state().map_or(1., |s| s.volume()));
        if part == Part::Volume {
            slider(s, r, level, self.appearance.tones.line_strong);
            if self.clip_focused(c, part) {
                self.rail_ring(s, r, 0, 2, false);
            }
            return;
        }
        let name = if (level * 100.).round() == 0. {
            "volumeCross"
        } else {
            "speaker"
        };
        if veil {
            self.paint_clip_button(s, c, part, r, name, 15);
        } else {
            self.paint_clip_tool(s, c, part, r, name, 15);
        }
    }

    fn paint_clip_video(&self, s: &mut Surface, c: Shown, card: Rect) {
        let tones = self.appearance.tones;
        s.rounded(card, 10, tones.surface_stage);
        let stage = inner(card);
        s.with_clip(stage, |s| self.paint_clip_stage(s, c, stage));
        s.border(card, 10, 1, tones.line_subtle);
    }

    /// A video's picture and, while pointed at or reached by the keyboard,
    /// its controls; or why it cannot be played.
    fn paint_clip_stage(&self, s: &mut Surface, c: Shown, stage: Rect) {
        let state = c.state();
        // The corners inside the card's edge.
        let radius = if c.home.alone() { 0 } else { 9 };
        let round = |r: Rect| if r == stage { radius } else { 0 };
        // The newest picture, else the uploader's poster.
        if let Some(p) = c.clip.and_then(|c| c.picture.as_ref()) {
            let r = contain(stage, p.width(), p.height());
            crate::shell::video(s, r, p, Fit::Cover, round(r));
        } else if let Some(p) = self.clip_poster(c.f) {
            let r = contain(stage, p.width, p.height);
            s.kept_cover(r, p, round(r));
        }
        if state.is_some_and(|s| s.failed) {
            s.rounded(stage, radius, VEIL);
            let fallback = self.clip_fallback(c.f, c.clip, stage);
            fallback.draw(s, stage, !c.home.alone());
            if self.clip_focused(c, Part::Download) {
                self.rail_ring(s, fallback.link, 0, 2, false);
            }
            return;
        }
        let touch = self.appearance.style.touch;
        let parts = video_parts(stage, touch);
        let band = video_band(stage, touch);
        let playing = state.is_some_and(|s| s.playing);
        let on_band = self
            .clip_pointer(c)
            .is_some_and(|(x, y)| band.contains(x, y));
        // The round mark in the middle, hidden while it plays unless the
        // picture itself has the keyboard.
        let reached = self.clip_focused(c, Part::Surface);
        if !playing || reached {
            let mark = Rect::new(
                stage.x + (stage.width as i32 - 58) / 2,
                stage.y + (stage.height as i32 - 58) / 2,
                58,
                58,
            );
            let hot = reached || !on_band && self.clip_hot(c, Part::Surface, stage);
            let id = c.id(Part::Surface);
            let ground = if hot {
                self.rail_tone(BRAND)
            } else {
                VEIL_STRONG
            };
            let ground = s.ease("clip mark", id, ground, SHOWN);
            let ink = if hot {
                self.rail_tone(ON_BRAND)
            } else {
                ON_VEIL
            };
            let ink = s.ease("clip mark icon", id, ink, SHOWN);
            self.rail_pop_shadow(s, mark, 29, 255);
            s.rounded(mark, 29, ground);
            s.border(mark, 29, 1, EDGE);
            let name = if playing { "pause" } else { "play" };
            icon(s, name, mark.x + 17, mark.y + 17, 25, ink);
        }
        if reached {
            self.rail_ring(s, stage, radius, -3, false);
        }
        // News of the file under way, in the corner.
        if let Some(words) = state.and_then(|s| {
            if s.loading {
                Some(web!("common.loading"))
            } else if s.fetch_failed {
                Some(web!("attachment.playbackError"))
            } else {
                None
            }
        }) {
            let w = NEWS.width(words) + 12;
            let badge = Rect::new(
                stage.x + stage.width as i32 - 8 - w as i32,
                stage.y + stage.height as i32 - 8 - 20,
                w,
                20,
            );
            s.rounded(badge, 6, Color::rgba(10, 10, 10, 204));
            NEWS.draw(
                s,
                badge.x + 6,
                LineBox::centred(11, badge.y, 20),
                words,
                ON_VEIL,
            );
        }
        // The controls come with the pointer, and at once with the keyboard.
        let near = self.clip_pointer(c).is_some_and(|(x, y)| {
            stage.contains(x, y)
                && match (c.home, self.focus.hovered) {
                    (Home::Row(i, _), _) if self.social.open => {
                        self.private_row_at(x, y) == Some(i)
                    }
                    (Home::Row(i, n), Some(Control::Clip(a, b, _))) => (a, b) == (i, n),
                    (Home::Row(..), _) => false,
                    _ => true,
                }
        });
        let held = self.clips.drag.as_ref().is_some_and(|d| d.id == c.f.id);
        let reached = parts.iter().any(|(p, _)| self.clip_focused(c, *p));
        let level = s.ease(
            "clip controls",
            c.id(Part::Full),
            if near || held || reached { 1. } else { 0. },
            if reached {
                Timing::new(0, STANDARD)
            } else {
                SHOWN
            },
        );
        if level > 0. {
            s.group(Pose::faded(level), band, |s| {
                shade(s, band, radius);
                self.paint_clip_controls(s, c, stage, &parts);
            });
        }
    }
    /// `.video-controls`: the seek bar over play, the time, the volume and
    /// the full window.
    fn paint_clip_controls(&self, s: &mut Surface, c: Shown, stage: Rect, parts: &[(Part, Rect)]) {
        let state = c.state();
        let playing = state.is_some_and(|s| s.playing);
        let mut start = stage.x;
        for &(part, r) in parts {
            match part {
                Part::Seek => {
                    let value = self
                        .clip_held(c, Part::Seek)
                        .unwrap_or_else(|| state.map_or(0., |s| s.progress()));
                    slider(s, r, value, self.appearance.tones.line_strong);
                    if self.clip_focused(c, part) {
                        self.rail_ring(s, r, 0, 2, false);
                    }
                }
                Part::Play => {
                    start = r.x + r.width as i32 + 5;
                    let name = if playing { "pause" } else { "play" };
                    self.paint_clip_button(s, c, part, r, name, 13);
                }
                Part::Mute => {
                    self.paint_clip_volume(s, c, part, r, true);
                    // The time, unless the stage is too narrow for it.
                    if stage.width >= 210 {
                        let now = clock(state.map_or(0., |s| s.position));
                        let time = match total(c.f, c.clip) {
                            Some(total) => format!("{now} / {total}"),
                            None => now,
                        };
                        let y = LineBox::centred(12, r.y, r.height);
                        view::label_face(s, start, y, r.x - 5, &time, TIME, ON_VEIL);
                    }
                }
                Part::Volume => self.paint_clip_volume(s, c, part, r, true),
                Part::Full => {
                    let name = if c.home == Home::Window {
                        "collapse"
                    } else {
                        "expand"
                    };
                    self.paint_clip_button(s, c, part, r, name, 16);
                }
                Part::Surface | Part::Download => {}
            }
        }
    }
    /// A control on the veil, a light ground under the pointer or the
    /// keyboard.
    fn paint_clip_button(
        &self,
        s: &mut Surface,
        c: Shown,
        part: Part,
        r: Rect,
        name: &str,
        size: u32,
    ) {
        let reached = self.clip_focused(c, part);
        let hot = reached || self.clip_hot(c, part, r);
        let ground = if hot { LIT } else { faint(LIT) };
        let ground = s.ease("clip button", c.id(part), ground, FAST);
        s.rounded(r, 6, ground);
        let inset = (r.width as i32 - size as i32) / 2;
        icon(s, name, r.x + inset, r.y + inset, size, ON_VEIL);
        if reached {
            self.rail_ring(s, r, 6, 2, false);
        }
    }

    /// The video over the whole window, a message's own or a provider's,
    /// while it is open.
    pub(crate) fn paint_clip_viewer(&self, s: &mut Surface) -> bool {
        if self.paint_full_player(s) {
            return true;
        }
        if !self.clip_viewer_open() {
            return false;
        }
        s.clear(self.appearance.tones.surface_stage);
        self.paint_clip_screen(s);
        true
    }
    /// The video that has the window, or the viewer's page, on its stage.
    pub(crate) fn paint_clip_screen(&self, s: &mut Surface) {
        let Some((screen, stage)) = self.clip_screen().zip(self.clip_screen_stage()) else {
            return;
        };
        let f = screen.file();
        let shown = Shown {
            f,
            clip: self.clip(&f.id),
            home: if self.clip_viewer_open() {
                Home::Window
            } else {
                Home::Page
            },
            style: self.appearance.style,
        };
        s.with_clip(stage, |s| self.paint_clip_stage(s, shown, stage));
    }
}

/// `c` with nothing of it left, what a ground fades from.
fn faint(c: Color) -> Color {
    Color::rgba(c.r, c.g, c.b, 0)
}
