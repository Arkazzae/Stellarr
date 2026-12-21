//! Activities as the web client shows them: the picker, the running
//! activity in its window, the room or the whole screen, and its bar. Only
//! declared native kinds run here; every other package says why not.
use super::*;
use stellarr_client::chat_ops::activities::{
    Content, Entry, Handle, Input, Library, Move, Phase, Presence, Request, State, Support, View,
};
use stellarr_client::live::Target;
use stellarr_ui::icons::draw as icon;

mod access;
mod body;
mod page;
mod picker;
mod quiz;
mod rail;
mod stage;
mod swap;
#[cfg(test)]
mod tests;
mod window;
pub(crate) use access::{Layer, Stop};
pub(crate) use body::{Body, Tab};
pub(crate) use stage::ActivityPart;

pub(super) const PERSONAL: &str = "personal";
/// The live read nonce that belongs to the picker.
pub(super) const WATCH: &str = "activities";
const NOTICE_MS: u64 = 5000;
/// How long the app waits for an activity to load before it says so. The
/// web client has no such limit: its frame shows what the page draws.
const LOAD_MS: u64 = 20_000;

#[derive(Clone)]
pub(super) enum Step {
    /// Open the picker for a place: `personal` or a voice channel ID, and
    /// the channel's name.
    Open(String, String),
}

#[derive(Default)]
pub(crate) struct Activities {
    picker: Option<Box<picker::Picker>>,
    session: Option<Box<Session>>,
    /// A launch the worker has not answered yet: place and install.
    launching: Option<(String, String)>,
    /// Sessions left on purpose; their outcome is shown once.
    leaving: Vec<String>,
    /// The room a swap ends; it goes without a word.
    replacing: Option<String>,
    /// Icons the lists named, by install, for marks outside the picker.
    icons: std::collections::HashMap<String, String>,
    notice: Option<Notice>,
    /// Where the personal window stood last.
    frame: Option<Rect>,
    /// The last time a tick or an event saw.
    clock: u64,
    /// The display scale; None until the window says.
    scale: Option<f32>,
    /// The full-screen dock comes up at the edge even where the activity
    /// keeps it, and the file that keeps this answer.
    dock_always: bool,
    dock_file: Option<std::path::PathBuf>,
    /// The stage's activity is the session's, put there by this view.
    staged: bool,
    /// The rail's footer keeps a row for your own activity, as laid out.
    rail_row: bool,
}
struct Notice {
    text: String,
    until: Option<u64>,
}
impl Activities {
    /// The picker is open.
    pub(crate) fn picking(&self) -> bool {
        self.picker.is_some()
    }
    fn remember_icons(&mut self, library: &Library) {
        let named = library
            .activities
            .iter()
            .map(|e| (&e.install, &e.artwork.icon))
            .chain(library.live.iter().map(|l| (&l.install, &l.icon)));
        for (install, icon) in named {
            let key = install.to_ascii_lowercase();
            match icon {
                Some(url) if self.icons.len() < 256 || self.icons.contains_key(&key) => {
                    self.icons.insert(key, url.clone());
                }
                Some(_) => {}
                None => {
                    self.icons.remove(&key);
                }
            }
        }
    }
    fn say(&mut self, text: &str) {
        self.notice = Some(Notice {
            text: text.into(),
            until: None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    /// Your own activity in a window over the app.
    Window,
    /// The activity takes the room column, its bar under it.
    Room,
    /// The whole window, with a small dock.
    Full,
    /// Running in the background; the rail's row brings it back.
    Hidden,
    /// A call's activity: on the call's stage, in the part the stage keeps
    /// for it, its controls in the call's bar. Out of sight it runs on.
    Stage,
}

pub(super) struct Session {
    pub(super) place: String,
    pub(super) channel: String,
    pub(super) handle: Handle,
    /// Who is inside and who hosts; the bar and the host rule read only this.
    pub(super) presence: Presence,
    /// What the activity itself shows, inside the box the app gives it.
    pub(super) body: Box<dyn Body>,
    /// What the room task says of the content.
    pub(super) phase: Phase,
    /// Since when the content has been loading.
    loading: Option<u64>,
    /// What the body was last told: its box, the scale, and whether it shows.
    placed: Option<(Rect, f32, bool)>,
    /// The game's sound, 0 to 100, and whether it is muted, as on the web.
    pub(super) volume: u8,
    pub(super) muted: bool,
    /// The activity's settings are open.
    pub(super) settings: bool,
    pub(super) mode: Mode,
    /// The mode full screen returns to.
    before: Mode,
    /// The window's own box.
    pub(super) frame: Rect,
    pub(super) menu: bool,
    pub(super) confirm: bool,
    pub(super) ending: bool,
    /// Keys go to the activity.
    pub(super) focused: bool,
    focus: Option<window::Target>,
    pressed: Option<window::Target>,
    /// What the pointer carries, the window or its corner, and from where.
    drag: Option<(window::Target, (i32, i32), Rect)>,
    /// The full-screen dock is up, and until when it stays without the pointer.
    dock: bool,
    dock_until: u64,
    /// It was last shown in full screen.
    full: bool,
    /// The pointer is at the bottom edge in full screen.
    near: bool,
}
impl Session {
    pub(super) fn voice(&self) -> bool {
        self.place != PERSONAL
    }
    /// The sound the body plays at.
    fn level(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            f32::from(self.volume) / 100.0
        }
    }
    /// Where the content stands now: what the room task says, the body's own
    /// load, and the app's patience with it. A failure carries its words.
    pub(super) fn state(&self, now: u64) -> Option<Result<(), String>> {
        if !matches!(self.phase, Phase::Failed(_))
            && let Some(trouble) = self.body.trouble()
        {
            return Some(Err(trouble));
        }
        match self.phase {
            Phase::Failed(reason) => Some(Err(language::worker_message(reason).into())),
            _ if self.loading.is_some_and(|t| now >= t + LOAD_MS) => Some(Err(tr!(
                "Aktywność nie odpowiada.",
                "The activity is not responding.",
                "Die Aktivität antwortet nicht."
            )
            .into())),
            Phase::Loading => Some(Ok(())),
            Phase::Ready if !self.body.ready() => Some(Ok(())),
            Phase::Ready => None,
        }
    }
}

fn open(label: String, place: String, channel: String) -> Choice {
    (label, Pick::Activity(Box::new(Step::Open(place, channel))))
}
/// The composer menu's entries; each opens the picker for its place.
pub(super) fn menu(scene: &ChatScene) -> Vec<Choice> {
    let mut rows = vec![open(
        tr!(
            "Aktywności   ·   dla mnie",
            "Activities   ·   for me",
            "Aktivitäten   ·   für mich"
        )
        .into(),
        PERSONAL.into(),
        String::new(),
    )];
    if let Some((id, name)) = scene.voice_place() {
        rows.push(open(
            tr_fmt!(
                "Aktywności   ·   {}",
                "Activities   ·   {}",
                "Aktivitäten   ·   {}",
                name
            ),
            id,
            name,
        ));
    }
    rows
}

/// The hue an activity without art wears, the same for the same install.
pub(super) fn tone(install: &str) -> u32 {
    install
        .chars()
        .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(c as u32))
        % 360
}
/// An OKLCH colour in sRGB, for the tones the web client names that way.
pub(super) fn oklch(l: f32, c: f32, hue: u32) -> Color {
    let h = (hue as f32).to_radians();
    let (a, b) = (c * h.cos(), c * h.sin());
    let l_ = (l + 0.396_337_8 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_35 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let linear = [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ];
    let [r, g, b] = linear.map(|x| {
        let x = x.clamp(0.0, 1.0);
        let v = if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    });
    rgb(r, g, b)
}
pub(super) fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    match (words.next(), words.next()) {
        (None, _) => "?".into(),
        (Some(w), None) => w.chars().take(2).collect::<String>().to_uppercase(),
        (Some(a), Some(b)) => a
            .chars()
            .take(1)
            .chain(b.chars().take(1))
            .collect::<String>()
            .to_uppercase(),
    }
}
/// The nearest size the glyph atlas holds.
pub(super) fn font(px: u32) -> u32 {
    [12u32, 13, 14, 15, 16, 18, 19, 20, 25, 28]
        .into_iter()
        .min_by_key(|s| s.abs_diff(px))
        .unwrap()
}
pub(super) const LIGHT: Color = rgb(245, 245, 245);
/// An activity's mark: its initials on its own tone.
pub(super) fn mark(s: &mut Surface, install: &str, name: &str, x: i32, y: i32, size: u32) {
    s.rounded(
        Rect::new(x, y, size, size),
        size * 28 / 100,
        oklch(0.5, 0.08, tone(install)),
    );
    let text = initials(name);
    let f = font(size * 42 / 100);
    draw(
        s,
        x + (size.saturating_sub(width(&text, f)) / 2) as i32,
        // The line box is four pixels taller than the font.
        y + (size as i32 - f as i32 - 4) / 2,
        &text,
        f,
        LIGHT,
    );
}
impl ChatScene {
    /// An activity's mark: its icon once it arrived, its initials on its
    /// tone until then, as the web client draws `ActivityIcon`.
    pub(super) fn activity_mark(
        &self,
        s: &mut Surface,
        install: &str,
        name: &str,
        x: i32,
        y: i32,
        size: u32,
    ) {
        let picture = self
            .activity
            .icons
            .get(&install.to_ascii_lowercase())
            .and_then(|url| self.cached_picture(url));
        if let Some((w, h, data)) = picture
            && s.bitmap(
                Rect::new(x, y, size, size),
                w,
                h,
                &round_corners(w, h, data, 28),
                false,
            )
        {
            return;
        }
        mark(s, install, name, x, y, size)
    }
    /// A picture cropped to cover `r`, as the web's `object-fit: cover`.
    /// False when it has not arrived or did not fit this frame.
    pub(super) fn paint_cover(&self, s: &mut Surface, url: &str, r: Rect) -> bool {
        let Some((w, h, data)) = self.cached_picture(url) else {
            return false;
        };
        let scale = (r.width as f32 / w as f32).max(r.height as f32 / h as f32);
        let (dw, dh) = (
            (w as f32 * scale).round().max(1.0) as u32,
            (h as f32 * scale).round().max(1.0) as u32,
        );
        let dest = Rect::new(
            r.x + (r.width as i32 - dw as i32) / 2,
            r.y + (r.height as i32 - dh as i32) / 2,
            dw,
            dh,
        );
        s.with_clip(r, |s| s.bitmap(dest, w, h, data, false))
    }
}
/// A copy of a picture with its corners cut round, the radius a share of
/// its shorter side, so it holds at any size it is drawn at.
pub(super) fn round_corners(w: u32, h: u32, data: &[u8], percent: u32) -> Vec<u8> {
    let mut out = data.to_vec();
    let r = (w.min(h) * percent / 100) as f32;
    let (fw, fh) = (w as f32, h as f32);
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let cx = if px < r {
                r
            } else if px > fw - r {
                fw - r
            } else {
                continue;
            };
            let cy = if py < r {
                r
            } else if py > fh - r {
                fh - r
            } else {
                continue;
            };
            let cover = (r - ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() + 0.5).clamp(0.0, 1.0);
            let a = &mut out[((y * w + x) * 4 + 3) as usize];
            *a = (f32::from(*a) * cover) as u8;
        }
    }
    out
}
/// What lies outside a quarter circle in a square corner of `side` pixels,
/// as coverage: the top-left corner, or mirrored the top-right one.
pub(super) fn outside_corner(side: u32, right: bool) -> Vec<u8> {
    let r = side as f32;
    let mut out = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        for x in 0..side {
            let x = if right { side - 1 - x } else { x };
            let d = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt();
            out.push(((d - r + 0.5).clamp(0.0, 1.0) * 255.0) as u8);
        }
    }
    out
}
/// Text cut to a width, with an ellipsis.
pub(super) fn fit(text: &str, size: u32, space: u32) -> String {
    if width(text, size) <= space {
        return text.into();
    }
    let mut out = String::new();
    for c in text.chars() {
        out.push(c);
        if width(&out, size) + width("…", size) > space {
            out.pop();
            break;
        }
    }
    out.push('…');
    out
}
/// Names joined the way each language lists them.
pub(super) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => tr_fmt!("{} i {}", "{} and {}", "{} und {}", first, second),
        [rest @ .., last] => {
            let head = rest.join(", ");
            tr_fmt!("{} i {}", "{}, and {}", "{} und {}", head, last)
        }
    }
}
pub(super) fn inside(count: usize) -> String {
    tr_fmt!("{} os. w środku", "{} inside", "{} dabei", count)
}
/// What a card cannot do here, in words; None when it runs.
pub(super) fn unsupported(entry: &Entry) -> Option<&'static str> {
    match entry.support() {
        Support::Ready => None,
        Support::Device => Some(web!("activities.unsupported.desktop")),
        other => Some(language::worker_message(other.reason())),
    }
}

impl ChatScene {
    /// The voice channel you are in, as (ID, name), when activities can run there.
    pub(super) fn voice_place(&self) -> Option<(String, String)> {
        let v = self.voice.as_ref()?;
        if !v.connected || v.direct().is_some() {
            return None;
        }
        let room = v.current.and_then(|i| v.rooms.get(i))?;
        Some((room.id.clone(), room.name.clone()))
    }
    pub(super) fn activity_step(&mut self, step: Step) {
        let Step::Open(place, channel) = step;
        self.tools = Tools::default();
        self.open_activities(place, channel);
    }
    /// Open the picker and ask for its list.
    pub(crate) fn open_activities(&mut self, place: String, channel: String) {
        if self.live.is_none() || self.social.open || self.appearance.open {
            return;
        }
        self.focus.focused = None;
        // The A/V panel's pages are drawn over everything; the picker takes
        // their place. The call's stage stays under it, as on the web.
        if !self.stage_panel() {
            self.shell.media_open = false;
        }
        self.action = Some(Action::Chat(
            self.active,
            Op::Activity(Request::List(place.clone())),
        ));
        self.activity.picker = Some(Box::new(picker::Picker::new(place, channel)));
    }
    /// The call's activity button, there only while you are not inside the
    /// call's activity, as the web's `CallStage`: the picker for the call.
    pub(crate) fn stage_activities(&mut self) {
        if self.tools.is_open() || self.social.open || self.live.is_none() {
            return;
        }
        let Some((room, name)) = self.voice_place() else {
            return;
        };
        if self
            .activity
            .session
            .as_ref()
            .is_some_and(|s| s.place == room)
        {
            return;
        }
        if let Some(v) = self.voice.as_mut() {
            v.stop_talking();
            v.monitor(false);
        }
        self.shell.stage_full = false;
        self.open_activities(room, name);
    }
    /// A worker result for any activity request, whichever channel is open.
    pub(super) fn activity_result(&mut self, view: View) {
        match view {
            View::Catalogue(place, library) => {
                self.activity.remember_icons(&library);
                if let Some(p) = self.activity.picker.as_mut().filter(|p| p.place == place) {
                    p.listed(library)
                }
            }
            View::Refused(place, Some(install), reason) => {
                let a = &mut self.activity;
                if a.launching.as_ref() == Some(&(place, install.clone())) {
                    a.launching = None;
                    a.replacing = None;
                }
                match a.picker.as_mut() {
                    Some(p) => {
                        p.refuse(install, reason);
                        // The refusal may mean the catalogue changed.
                        p.due = Some(0);
                    }
                    None => a.say(language::worker_message(reason)),
                }
            }
            View::Refused(place, None, reason) => {
                if let Some(p) = self.activity.picker.as_mut().filter(|p| p.place == place) {
                    p.failed(reason)
                }
            }
            View::Playing(place, handle, state) => self.play(place, handle, *state),
            View::Update(id, state) => {
                if let Some(s) = self.activity.session.as_mut().filter(|s| s.handle.id == id) {
                    if state.presence.warning.is_some() {
                        s.ending = false;
                        s.confirm = false;
                    }
                    if s.presence != state.presence {
                        s.body.presence(&state.presence);
                    }
                    s.presence = state.presence;
                    s.phase = state.phase;
                    s.body.update(state.content);
                }
            }
            View::Closed(id, reason) => {
                let a = &mut self.activity;
                if a.replacing.as_ref() == Some(&id) {
                    a.replacing = None;
                    if a.session.as_ref().is_some_and(|s| s.handle.id == id) {
                        a.session = None;
                    }
                } else if a.session.as_ref().is_some_and(|s| s.handle.id == id) {
                    a.session = None;
                    a.say(language::worker_message(reason));
                } else if let Some(i) = a.leaving.iter().position(|l| *l == id) {
                    a.leaving.remove(i);
                    a.say(language::worker_message(reason));
                }
            }
        }
        self.sync_body();
    }
    fn play(&mut self, place: String, handle: Handle, state: State) {
        let window = place == PERSONAL && self.geometry.w >= 768;
        let frame = self.activity.frame.unwrap_or_else(|| self.default_window());
        let channel = self
            .voice_place()
            .filter(|(id, _)| *id == place)
            .map(|(_, name)| name)
            .unwrap_or_default();
        let a = &mut self.activity;
        a.launching = None;
        a.picker = None;
        if let Some(old) = a.session.take() {
            old.handle.submit(Input::Leave);
            if a.replacing.as_ref() != Some(&old.handle.id) {
                a.leaving.push(old.handle.id.clone());
            }
        }
        let voice = place != PERSONAL;
        let mode = match () {
            _ if voice => Mode::Stage,
            _ if window => Mode::Window,
            _ => Mode::Room,
        };
        let mut body = body::body(state.content, &handle.title);
        body.presence(&state.presence);
        body.volume(1.0);
        a.session = Some(Box::new(Session {
            place,
            channel,
            handle,
            presence: state.presence,
            body,
            phase: state.phase,
            loading: None,
            placed: None,
            volume: 100,
            muted: false,
            settings: false,
            mode,
            before: mode,
            frame,
            menu: false,
            confirm: false,
            ending: false,
            focused: true,
            focus: None,
            pressed: None,
            drag: None,
            dock: false,
            dock_until: 0,
            full: false,
            near: false,
        }));
        self.focus.focused = None;
        if voice {
            // Inside, the call's view is the activity's, as the web goes
            // back to the channel once the activity plays.
            self.sync_stage_activity();
            self.open_call_view();
        } else {
            self.shell.media_open = false;
        }
        self.sync_body();
    }
    /// A request that never reached the worker. True when it was the picker's.
    pub(super) fn activity_error(&mut self, error: &'static str) -> bool {
        let a = &mut self.activity;
        let Some(p) = a.picker.as_mut() else {
            return false;
        };
        if let Some((_, install)) = a.launching.take() {
            a.replacing = None;
            p.refuse(install, error);
            return true;
        }
        if p.loading {
            p.failed(error);
            return true;
        }
        false
    }
    /// The live read that keeps an open voice picker current.
    pub(super) fn activity_watch(&self) -> Option<Target> {
        let p = self.activity.picker.as_ref()?;
        (p.place != PERSONAL && p.library.is_some()).then(|| Target::Activities(p.place.clone()))
    }
    pub(super) fn activity_listed(&mut self, place: &str, result: Result<Library, &'static str>) {
        if let Ok(library) = &result {
            self.activity.remember_icons(library);
        }
        if let Some(p) = self.activity.picker.as_mut().filter(|p| p.place == place) {
            match result {
                Ok(library) => p.listed(library),
                Err(error) => p.failed(error),
            }
        }
    }
    /// The hub says an activity changed: the room checks who hosts now.
    pub(super) fn activity_changed(&mut self) {
        if let Some(s) = &self.activity.session
            && s.voice()
        {
            s.handle.submit(Input::Check);
        }
    }
    /// A scheduled list: the picker's retry, or a refresh after a refusal.
    pub fn poll_activity(&mut self, now: u64) -> Option<(usize, Op)> {
        let p = self.activity.picker.as_mut()?;
        if self.live.is_none() || now < p.due? {
            return None;
        }
        p.due = None;
        p.loading = true;
        Some((self.active, Op::Activity(Request::List(p.place.clone()))))
    }
    pub(crate) fn activity_deadline(&self) -> Option<u64> {
        let a = &self.activity;
        let p = a.picker.as_ref();
        let counting = p
            .and_then(|p| p.failure.as_ref())
            .is_some_and(|f| f.retry_at.is_some_and(|t| t > a.clock));
        p.and_then(|p| p.due)
            .into_iter()
            // The retry countdown counts whole seconds.
            .chain(counting.then(|| a.clock + 1000 - a.clock % 1000))
            .chain(a.notice.as_ref().map(|n| n.until.unwrap_or(a.clock)))
            .chain(
                a.session
                    .as_ref()
                    .filter(|s| s.dock_until > 0)
                    .map(|s| s.dock_until),
            )
            .chain(
                a.session
                    .as_ref()
                    .and_then(|s| s.loading)
                    .map(|t| t + LOAD_MS)
                    .filter(|t| *t > a.clock),
            )
            .min()
    }
    pub(crate) fn activity_tick(&mut self, now: u64) -> bool {
        let a = &mut self.activity;
        let before = a.clock;
        let second = before / 1000 != now / 1000;
        a.clock = now;
        let mut redraw = false;
        if let Some(p) = a.picker.as_mut() {
            if let Some(f) = p.failure.as_mut()
                && f.retry_at.is_none()
            {
                f.retry_at = Some(now + picker::retry_delay(f.count));
                p.due = f.retry_at;
                redraw = true;
            }
            redraw |= p.failure.is_some() && second;
        }
        if let Some(n) = a.notice.as_mut() {
            match n.until {
                None => n.until = Some(now + NOTICE_MS),
                Some(t) if t <= now => {
                    a.notice = None;
                    redraw = true;
                }
                _ => {}
            }
        }
        let always = a.dock_always;
        if let Some(s) = a.session.as_mut()
            && s.dock_until > 0
            // An activity that keeps the edge ends the dock's moment at once.
            && (s.dock_until <= now || (s.body.holds_edge() && !always))
        {
            s.dock_until = 0;
            let dock = s.near || s.focus.is_some_and(window::Target::docked);
            redraw |= dock != s.dock;
            s.dock = dock;
        }
        // The loading timeout passed since the last tick: the failure shows.
        redraw |= a
            .session
            .as_ref()
            .and_then(|s| s.loading)
            .is_some_and(|t| (before..=now).contains(&(t + LOAD_MS)));
        self.sync_body();
        redraw
    }
    /// Where the player's answer about the full-screen dock is kept, read
    /// once; none keeps it only while the app runs.
    pub fn activity_dock(&mut self, file: Option<std::path::PathBuf>) {
        self.activity.dock_always = file
            .as_deref()
            .is_some_and(stellarr_client::chat_ops::activities::dock::always);
        self.activity.dock_file = file;
    }
    /// Whatever changed around a running activity, it hears where it is
    /// now: after each input, and when the window shows or hides.
    pub(crate) fn place_activity(&mut self) {
        self.sync_body();
    }
    /// The display scale changed, or the window said it for the first time.
    pub fn rescale(&mut self, scale: f32) {
        if self.activity.scale != Some(scale) {
            self.activity.scale = Some(scale);
            self.sync_body();
        }
    }
    /// Tells the body what changed around it: its box, the scale, whether it
    /// shows. Starts and stops the loading timeout. On the call's stage the
    /// stage says all three, and which activity it holds is kept here.
    pub(super) fn sync_body(&mut self) {
        self.sync_stage_activity();
        self.follow_stage_keys();
        self.follow_rail_row();
        if self.activity.session.is_none() {
            return;
        }
        let mode = self.activity_mode();
        let area = self.session_parts().map(|p| p.content).unwrap_or_default();
        let slot = self.activity.staged.then(|| self.activity_slot()).flatten();
        let shown = mode.is_some_and(|m| m != Mode::Hidden) && !slot.is_some_and(|k| k.hidden);
        let scale = slot.map_or(self.activity.scale.unwrap_or(1.0), |k| k.scale);
        let now = self.activity.clock;
        let dock_height = (self.geometry.h as i32 - self.dock_box().0.y).max(0) as u32;
        let always = self.activity.dock_always;
        let Some(s) = self.activity.session.as_mut() else {
            return;
        };
        // The stage's full screen shows the dock a moment on the way in,
        // as the activity's own does, unless the activity keeps the edge.
        let full = mode == Some(Mode::Full);
        if s.voice() && full != s.full {
            let held = s.body.holds_edge() && !always;
            s.dock = full && !held;
            s.dock_until = if full && !held { now + 2500 } else { 0 };
            s.near = false;
            s.focus = None;
        }
        s.full = full;
        let before = s.placed;
        if shown && before.is_none_or(|(r, k, _)| (r, k) != (area, scale)) {
            s.body.resize(area, scale);
        }
        if before.is_none_or(|(_, _, was)| was != shown) {
            s.body.shown(shown);
        }
        // A hidden body keeps the box it last had.
        let kept = before.map_or(area, |(r, _, _)| r);
        s.placed = Some((if shown { area } else { kept }, scale, shown));
        s.body.dock(body::Dock {
            full,
            visible: s.dock,
            height: dock_height,
            always,
        });
        let loading = s.phase == Phase::Loading || !s.body.ready();
        if loading != s.loading.is_some() {
            s.loading = loading.then_some(now);
        }
    }
    /// The call banner and the voice bar are drawn over everything, the
    /// activity included: the pointer over them is theirs.
    fn under_banner(&self, at: Option<(i32, i32)>) -> bool {
        at.is_some_and(|(x, y)| {
            self.banner().is_some_and(|(r, ..)| r.contains(x, y))
                || self.voice_overlay().is_some_and(|r| r.contains(x, y))
        })
    }
    /// The gallery and the social screen replace the scene the picker sits on.
    fn picker_shown(&self) -> bool {
        self.activity.picker.is_some() && !self.social.open && !self.gallery_open()
    }
    /// A surface the app draws over the activity takes the input first.
    /// Over the call's stage only the member menu is drawn.
    pub(super) fn activity_covered(&self, mode: Mode) -> bool {
        if mode == Mode::Stage {
            return self.shell.menu.is_some();
        }
        mode != Mode::Full
            && (self.tools.is_open()
                || self.appearance.open
                || self.sheet.open
                || self.shell.menu.is_some()
                || self.shell.media_open
                || (self.panel.open && !self.panel.docked(self.geometry.w))
                || (mode == Mode::Room
                    && (self.shell.drawer || self.overlay() || self.drawn_over_room())))
    }
    /// The composer's surfaces and a person's card count only where they are
    /// drawn over the activity. The emoji and GIF pickers, the suggestions
    /// and the card are painted after a room activity and before the window,
    /// so they cover a room activity where they reach into its column, and
    /// never a window. The formatting bar sits inside the composer, which a
    /// room activity is painted over, so it covers neither.
    fn drawn_over_room(&self) -> bool {
        let over = |r: Rect| r.intersection(self.room_column()).is_some();
        (self.emoji.is_open() && over(self.picker_area()))
            || self.gif_panel().is_some_and(over)
            || (self.suggesting() && over(self.suggestion_rect().0))
            || self.card_rect().is_some_and(over)
    }
    pub(crate) fn activity_cursor(&self) -> Option<Cursor> {
        // The member menu is drawn over everything and takes input first.
        if self.shell.menu.is_some() || self.under_banner(self.pointer) {
            return None;
        }
        if self.picker_shown() {
            return Some(self.picker_cursor());
        }
        self.session_cursor()
    }
    pub(crate) fn activity_event(&mut self, event: &Event, now: u64) -> bool {
        self.activity.clock = now;
        let at = match event {
            Event::Move(x, y) => Some((*x, *y)),
            Event::Down | Event::Up | Event::Scroll(_) => self.pointer,
            _ => None,
        };
        let dragging = self
            .activity
            .session
            .as_ref()
            .is_some_and(|s| s.drag.is_some());
        if !dragging && self.under_banner(at) {
            return false;
        }
        if self.picker_shown() {
            self.picker_event(event);
            self.sync_body();
            return true;
        }
        let used = self.activity.session.is_some() && self.session_event(event, now);
        self.sync_body();
        used
    }
    /// Leave on purpose: the activity goes at once, its outcome follows.
    pub(super) fn leave_activity(&mut self) {
        let a = &mut self.activity;
        if let Some(s) = a.session.take() {
            if s.mode == Mode::Window {
                a.frame = Some(s.frame);
            }
            s.handle.submit(Input::Leave);
            a.leaving.push(s.handle.id.clone());
        }
    }
    fn launch(&mut self, place: String, entry: &Entry) {
        self.request_launch(place, entry, false)
    }
    /// Launches here, or with `replace` swaps what runs here for it.
    fn request_launch(&mut self, place: String, entry: &Entry, replace: bool) {
        let a = &mut self.activity;
        if a.launching.is_some() || self.live.is_none() {
            return;
        }
        if let Some(p) = a.picker.as_mut() {
            p.refused.retain(|(i, _)| *i != entry.install);
        }
        a.launching = Some((place.clone(), entry.install.clone()));
        let entry = Box::new(entry.clone());
        let request = if replace {
            a.replacing = a
                .session
                .as_ref()
                .filter(|s| s.place == place)
                .map(|s| s.handle.id.clone());
            Request::Replace(place, entry)
        } else {
            Request::Launch(place, entry)
        };
        self.action = Some(Action::Chat(self.active, Op::Activity(request)));
    }
    /// The host's "Change activity": the picker, to swap what runs here.
    pub(super) fn change_activity(&mut self) {
        let Some(s) = self.activity.session.as_mut() else {
            return;
        };
        if !(s.voice() && s.presence.host) {
            return;
        }
        s.menu = false;
        let (place, channel) = (s.place.clone(), s.channel.clone());
        self.open_activities(place, channel);
        if let Some(p) = self.activity.picker.as_mut() {
            p.change = true;
        }
    }
    /// The names of the others inside the activity that runs where the
    /// picker is, as the channel list has them.
    fn others_inside(&self, p: &picker::Picker) -> Vec<String> {
        let Some(s) = self
            .activity
            .session
            .as_ref()
            .filter(|s| s.place == p.place)
        else {
            return vec![];
        };
        let me = &self.shell.me_id;
        let roster = &s.presence.roster;
        let live = p
            .library
            .as_ref()
            .and_then(|l| l.live.as_ref())
            .filter(|l| l.install.eq_ignore_ascii_case(&s.handle.install));
        match live {
            Some(l) => l
                .participants
                .iter()
                .filter(|id| *id != me)
                .filter_map(|id| roster.iter().find(|(i, _)| i == id))
                .map(|(_, n)| n.clone())
                .filter(|n| !n.is_empty())
                .collect(),
            None => roster
                .iter()
                .filter(|(id, n)| id != me && !n.is_empty())
                .map(|(_, n)| n.clone())
                .collect(),
        }
    }
    /// The room column, where the chat would be.
    pub(super) fn room_column(&self) -> Rect {
        let g = &self.geometry;
        Rect::new(g.viewport.x, 0, (g.end() - g.viewport.x).max(0) as u32, g.h)
    }
    fn default_window(&self) -> Rect {
        let r = self.room_column();
        let w = 820.min(r.width.saturating_sub(16));
        let h = 560.min(r.height.saturating_sub(16));
        Rect::new(
            r.x + (r.width.saturating_sub(w) / 2) as i32,
            r.y + (r.height.saturating_sub(h) / 2) as i32,
            w,
            h,
        )
    }
    /// How the running activity shows now, if it shows at all.
    pub(super) fn activity_mode(&self) -> Option<Mode> {
        let s = self.activity.session.as_ref()?;
        // A call's activity shows only on the call's stage, as the web's
        // `CallStage` keeps a place for it there. The stage's full screen
        // is then the activity's alone, as the web's call bar asks it of
        // the activity's panel.
        if s.voice() {
            self.activity_rect()?;
            let full = self.activity_slot()?.full;
            return Some(if full { Mode::Full } else { Mode::Stage });
        }
        // The gallery and the social screen replace the whole scene, full
        // screen included; the call stage keeps a full-screen activity.
        if self.gallery_open() || self.social.open {
            return None;
        }
        if s.mode == Mode::Full {
            return Some(Mode::Full);
        }
        if self.stage_panel() {
            return None;
        }
        Some(match s.mode {
            Mode::Window if self.geometry.w < 768 => Mode::Room,
            mode => mode,
        })
    }
    /// The picker and everything over the app: the window, full screen and
    /// the notice.
    pub(crate) fn paint_activity_overlay(&self, s: &mut Surface) {
        if matches!(self.activity_mode(), Some(Mode::Window | Mode::Full)) {
            self.paint_session(s)
        }
        if let Some(n) = &self.activity.notice {
            self.paint_notice(s, &n.text);
        }
        if self.activity.picker.is_some() {
            self.paint_picker(s);
        }
        if self.activity.session.as_ref().is_some_and(|s| s.confirm) {
            self.paint_confirm(s);
        }
    }
    /// The activity in the room column, under the rails and drawers.
    pub(crate) fn paint_activity_room(&self, s: &mut Surface) {
        if self.activity_mode() == Some(Mode::Room) {
            self.paint_session(s)
        }
    }
    fn paint_notice(&self, s: &mut Surface, text: &str) {
        let g = &self.geometry;
        let w = (width(text, 13) + 24).min(g.w.saturating_sub(32));
        let r = Rect::new((g.w.saturating_sub(w) / 2) as i32, g.h as i32 - 50, w, 34);
        s.rounded(
            Rect::new(r.x - 1, r.y + 1, r.width + 2, r.height + 3),
            11,
            Color::rgba(0, 0, 0, 80),
        );
        s.rounded(r, 10, OVER);
        s.border(r, 10, 1, LINE);
        view::label(
            s,
            r.x + 12,
            r.y + 9,
            r.x + r.width as i32 - 12,
            text,
            13,
            INK,
        );
    }
}
