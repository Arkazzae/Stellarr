//! Activities as the web client shows them: the picker, the running
//! activity in its window, the room or the whole screen, and its bar. Only
//! declared native kinds run here; every other package says why not.
use super::*;
use stellarr_client::chat_ops::activities::window as kept_window;
use stellarr_client::chat_ops::activities::{
    Content, Entry, Handle, Input, Library, Move, Phase, Presence, Request, State, Support, View,
};
use stellarr_client::live::Target;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, LineBox};

mod access;
mod body;
mod call;
mod consent;
mod end;
mod foot;
mod full;
mod hint;
mod keyboard;
mod page;
mod picker;
mod question;
mod quiz;
mod rail;
mod running;
mod settings;
mod stage;
mod swap;
#[cfg(test)]
mod tests;
mod window;
pub(crate) use access::{Layer, Stop};
pub(super) use body::{Ask, Dock};
pub(crate) use body::{Body, Tab};
#[cfg(test)]
pub(super) use page::stand_in::StandIn;
pub(super) use page::{Failure, PageBody};
pub(crate) use stage::ActivityPart;

pub(super) const PERSONAL: &str = "personal";
/// The live read nonce that belongs to the picker.
pub(super) const WATCH: &str = "activities";
/// How long the word that an activity ended, or could not be joined, stays.
const NOTICE_MS: u64 = 6000;
/// How long the app waits for an activity to load before it says so. The
/// web client has no such limit: its frame shows what the page draws.
const LOAD_MS: u64 = 20_000;
/// `ACTIVITY_WINDOW_MEDIA`: narrower, the rail is a drawer and your own
/// activity has the room instead of a window.
const WINDOWS_FIT: u32 = 768;

#[derive(Default)]
pub(crate) struct Activities {
    picker: Option<Box<picker::Picker>>,
    sessions: Sessions,
    /// A launch the worker has not answered yet: place and install.
    launching: Option<(String, String)>,
    /// The room a swap ends; it goes without a word.
    replacing: Option<String>,
    /// What runs on the server's voice channels, by their ids.
    running: stellarr_client::chat_ops::activities::Running,
    /// Icons the lists named, by install, for marks outside the picker.
    icons: std::collections::HashMap<String, String>,
    notice: Option<Notice>,
    /// What runs on the channel of the call you are in, and what became of
    /// the activity there.
    call: call::Call,
    /// The channel whose activity you are on your way into.
    toward: Option<call::Toward>,
    /// Where the personal window stood last, and the file that keeps it.
    frame: Option<Rect>,
    frame_file: Option<std::path::PathBuf>,
    /// The room as an event last left it, for one that opens another, and
    /// whether the call's view was behind it.
    shown: u64,
    called: bool,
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
    /// Whose page the app keeps the pointer for.
    locked: Option<Side>,
    /// The keyboard of the activity in full screen.
    keyboard: keyboard::Keyboard,
    /// The rail's footer keeps a row for your own activity, as laid out.
    rail_row: bool,
    /// The engine package pages run in, and how they wake the app.
    pages: page::Pages,
    /// Where the control with a `title` under the pointer is.
    hinted: Option<Rect>,
}
/// Whose activity: your own, in its window or in the room, or the one of the
/// call you are in, on its stage. The two run side by side, as the web's
/// `personal` and `voice` sessions do.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Side {
    Own,
    Call,
}
impl Side {
    /// In the order they take the input: your own window lies over the stage.
    pub(super) const BOTH: [Self; 2] = [Self::Own, Self::Call];
    pub(super) fn of(place: &str) -> Self {
        if place == PERSONAL {
            Self::Own
        } else {
            Self::Call
        }
    }
}
/// What runs on either side.
#[derive(Default)]
struct Sessions {
    own: Option<Box<Session>>,
    call: Option<Box<Session>>,
}
impl Sessions {
    fn on(&self, side: Side) -> Option<&Session> {
        match side {
            Side::Own => self.own.as_deref(),
            Side::Call => self.call.as_deref(),
        }
    }
    fn on_mut(&mut self, side: Side) -> Option<&mut Session> {
        self.kept(side).as_deref_mut()
    }
    fn kept(&mut self, side: Side) -> &mut Option<Box<Session>> {
        match side {
            Side::Own => &mut self.own,
            Side::Call => &mut self.call,
        }
    }
    /// What runs in this place, [PERSONAL] or a voice channel.
    fn at(&self, place: &str) -> Option<&Session> {
        self.on(Side::of(place)).filter(|s| s.place == place)
    }
    fn both(&self) -> impl Iterator<Item = &Session> {
        self.own.as_deref().into_iter().chain(self.call.as_deref())
    }
    fn both_mut(&mut self) -> impl Iterator<Item = &mut Session> {
        let own = self.own.as_deref_mut();
        own.into_iter().chain(self.call.as_deref_mut())
    }
    /// The side the room with this id runs on.
    fn side(&self, id: &str) -> Option<Side> {
        self.both().find(|s| s.handle.id == id).map(Session::side)
    }
}
/// A line that stays for [NOTICE_MS] from the first tick that sees it.
struct Notice {
    text: String,
    until: Option<u64>,
}
impl Notice {
    fn new(text: String) -> Self {
        Self { text, until: None }
    }
    /// Counts it down in `slot`, and takes it away once its time is over.
    /// True when it went.
    fn tick(slot: &mut Option<Self>, now: u64) -> bool {
        match slot.as_mut() {
            Some(n) if n.until.is_none() => {
                n.until = Some(now + NOTICE_MS);
                false
            }
            Some(n) if n.until.is_some_and(|t| t <= now) => {
                *slot = None;
                true
            }
            _ => false,
        }
    }
}
impl Activities {
    /// See [`crate::controls::Screen::edge`].
    pub(crate) fn edge(&self) -> i32 {
        self.scale.map_or(64, stellarr_ui::paint::border_tall)
    }
    /// See [`crate::controls::Screen::fine`].
    pub(crate) fn fine(&self) -> bool {
        self.scale.is_some_and(|scale| scale != 1.)
    }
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
            self.remember_icon(install, icon);
        }
    }
    fn remember_icon(&mut self, install: &str, icon: &Option<String>) {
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
    /// Every line that is counting down.
    fn notices(&self) -> impl Iterator<Item = &Notice> {
        self.notice.iter().chain(self.call.notices())
    }
    /// An activity ended that you did not leave: your own is told of over
    /// the app, the call's over the call's stage.
    fn ended(&mut self, s: &Session) {
        let title = &s.handle.title;
        let words = tr_fmt!(
            "Aktywność {} się zakończyła.",
            "{} has ended.",
            "{} ist zu Ende.",
            title
        );
        if s.voice() {
            self.call.ended(&s.place, words)
        } else {
            self.say(&words)
        }
    }
    fn say(&mut self, text: &str) {
        self.notice = Some(Notice::new(text.into()))
    }
}

/// Where an activity's body stands, and the pixels its picture asks for.
#[derive(Clone, Copy)]
struct Stand {
    full: bool,
    shown: bool,
    area: Rect,
    scale: f32,
    pixels: f64,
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
    /// Your own is in its window wherever the room does not show it, and
    /// comes back there when the room is given back.
    windowed: bool,
    /// The mode full screen returns to.
    before: Mode,
    /// The window's own box.
    pub(super) frame: Rect,
    pub(super) menu: bool,
    /// The question before it ends for everyone, while it is open.
    end: Option<end::End>,
    /// It asks for a device and waits for the person's word.
    consent: Option<consent::Consent>,
    /// Keys go to the activity.
    pub(super) focused: bool,
    focus: Option<window::Target>,
    pressed: Option<window::Target>,
    /// What the pointer carries, the window or its corner, and from where.
    /// When and where its title bar was last pressed, for a second press.
    grabbed: Option<(u64, (i32, i32))>,
    drag: Option<(window::Target, (i32, i32), Rect)>,
    /// The full-screen dock is up, and until when it stays while nothing of
    /// it is in use; 0 while something is.
    dock: bool,
    dock_until: u64,
    /// How far the settings are scrolled.
    scroll: u32,
    /// It was last shown in full screen.
    full: bool,
    /// The activity keeps full screen's bottom edge for itself.
    held: bool,
    /// The pointer is on the dock, or at the edge that brings it up.
    near: bool,
}
impl Session {
    pub(super) fn side(&self) -> Side {
        Side::of(&self.place)
    }
    pub(super) fn voice(&self) -> bool {
        self.side() == Side::Call
    }
    /// The keyboard is somebody else's now.
    fn let_keys_go(&mut self) {
        self.focused = false;
        self.focus = None;
        self.body.blur();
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

/// Where an activity's page stands in the box it is given: between 16:9 and
/// 16:10, in the middle, as the web's `.act-panel .activity-viewport iframe`.
/// A small upright box it fills, for its own phone layout. What is left of
/// the box is the ground around it.
pub(crate) fn page_rect(r: Rect) -> Rect {
    if r.width <= 550 && r.height >= r.width {
        return r;
    }
    let w = r.width.min(r.height * 16 / 9);
    let h = r.height.min(r.width * 10 / 16);
    Rect::new(
        r.x + (r.width - w) as i32 / 2,
        r.y + (r.height - h) as i32 / 2,
        w,
        h,
    )
}

/// The hue an activity without art wears, the same for the same install.
pub(super) fn tone(install: &str) -> u32 {
    install
        .chars()
        .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(c as u32))
        % 360
}
/// An OKLCH colour in sRGB, for the tones the web client names that way.
pub(crate) fn oklch(l: f32, c: f32, hue: u32) -> Color {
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
/// The web's `initials`: two letters of one word, or the first of two.
pub(crate) fn initials(name: &str) -> String {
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
pub(super) const LIGHT: Color = rgb(245, 245, 245);
/// An activity's mark: its initials on its own tone.
pub(super) fn mark(s: &mut Surface, install: &str, name: &str, x: i32, y: i32, size: u32) {
    s.rounded(
        Rect::new(x, y, size, size),
        size * 28 / 100,
        oklch(0.5, 0.08, tone(install)),
    );
    let text = initials(name);
    // `.act-icon-tone`: 0.42 of the side, to half a pixel.
    let halves = (size * 84 + 50) / 100;
    let px = halves / 2;
    let mut face = Face::new(px, 700).tracking(20);
    if halves % 2 == 1 {
        face = face.and_a_half()
    }
    let x = x + (size.saturating_sub(face.width(&text)) / 2) as i32;
    face.draw(s, x, LineBox::centred(px, y, size), &text, LIGHT);
}
impl ChatScene {
    /// An activity's mark: its icon once it arrived, its initials on its
    /// tone until then, as the web client draws `ActivityIcon`.
    pub(crate) fn activity_mark(
        &self,
        s: &mut Surface,
        install: &str,
        name: &str,
        x: i32,
        y: i32,
        size: u32,
    ) {
        // `.act-icon`: covered, its corners rounded by 0.28 of its side.
        let radius = (size * 28 + 50) / 100;
        if let Some(picture) = self.activity_icon(install)
            && s.kept_cover(Rect::new(x, y, size, size), picture, radius)
        {
            return;
        }
        mark(s, install, name, x, y, size)
    }
    /// An activity's icon, once it has arrived.
    fn activity_icon(&self, install: &str) -> Option<stellarr_ui::paint::Picture<'_>> {
        let url = self.activity.icons.get(&install.to_ascii_lowercase())?;
        self.kept_picture(url)
    }
    /// A picture cropped to cover `r`, as the web's `object-fit: cover`.
    /// False when it has not arrived or did not fit this frame.
    pub(super) fn paint_cover(&self, s: &mut Surface, url: &str, r: Rect) -> bool {
        let Some(picture) = self.kept_picture(url) else {
            return false;
        };
        let (w, h) = (picture.width, picture.height);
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
        s.with_clip(r, |s| s.kept_bitmap(dest, picture, false))
    }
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
impl ChatScene {
    /// The voice channel you are in, as (ID, name), when activities can run there.
    pub(super) fn voice_place(&self) -> Option<(String, String)> {
        let room = self.voice_channel()?;
        Some((room.id.clone(), room.name.clone()))
    }
    fn voice_channel(&self) -> Option<&stellarr_client::Channel> {
        let v = self.voice.as_ref()?;
        if !v.connected || v.direct().is_some() {
            return None;
        }
        v.current.and_then(|i| v.rooms.get(i))
    }
    /// Open the picker for a place, [PERSONAL] or a voice channel's ID with
    /// the channel's name, and ask for its list.
    pub(crate) fn open_activities(&mut self, place: String, channel: String) {
        if self.live.is_none() || self.appearance.open {
            return;
        }
        self.focus.focused = None;
        self.action = Some(Action::Chat(
            self.active,
            Op::Activity(Request::List(place.clone())),
        ));
        let picker = Box::new(picker::Picker::new(place, channel));
        self.activity.picker = Some(picker);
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
        if self.activity.sessions.at(&room).is_some() {
            return;
        }
        if let Some(v) = self.voice.as_mut() {
            v.stop_talking();
        }
        self.leave_full_screen();
        self.open_activities(room, name);
    }
    /// A worker result for any activity request, whichever channel is open.
    pub(super) fn activity_result(&mut self, view: View) {
        match view {
            View::Catalogue(place, library) => {
                self.activity.remember_icons(&library);
                self.activity.call.listed(&place, &library);
                self.follow_toward();
                if let Some(p) = self
                    .activity
                    .picker
                    .as_deref_mut()
                    .filter(|p| p.place == place)
                {
                    p.listed(library)
                }
            }
            View::Refused(place, install, reason) => {
                let a = &mut self.activity;
                if a.launching.as_ref() == Some(&(place.clone(), install.clone())) {
                    a.launching = None;
                    a.replacing = None;
                }
                match a.picker.as_deref_mut() {
                    Some(p) => {
                        p.refuse(install, reason);
                        // The refusal may mean the catalogue changed.
                        p.due = Some(0);
                    }
                    None if a.call.runs(&place, &install) => {
                        a.call.refused(language::worker_message(reason));
                        self.pending_changes.activity = true;
                    }
                    None => a.say(language::worker_message(reason)),
                }
            }
            View::Unlisted(place, status, reason) => {
                if let Some(p) = self
                    .activity
                    .picker
                    .as_deref_mut()
                    .filter(|p| p.place == place)
                {
                    p.failed(status, reason)
                }
            }
            View::Playing(place, handle, state) => self.play(place, handle, *state),
            View::Update(id, mut state) => {
                let running = &mut self.activity.sessions;
                if let Some(s) = running.both_mut().find(|s| s.handle.id == id) {
                    if let Some(end) = &mut s.end {
                        end.heard(&mut state.presence);
                    }
                    if s.presence != state.presence {
                        s.body.presence(&state.presence);
                    }
                    s.presence = state.presence;
                    s.phase = state.phase;
                    s.body.update(state.content);
                }
            }
            View::Closed(id, _) => {
                let a = &mut self.activity;
                let side = a.sessions.side(&id);
                let gone = side.and_then(|side| a.sessions.kept(side).take());
                if a.replacing.as_ref() == Some(&id) {
                    a.replacing = None;
                } else if let Some(s) = gone {
                    a.ended(&s)
                }
                // One left on purpose goes without a word.
            }
        }
        self.sync_body();
    }
    fn play(&mut self, place: String, handle: Handle, state: State) {
        let window = place == PERSONAL && self.geometry.w >= 768;
        let frame = self.own_window_box();
        let channel = self
            .voice_place()
            .filter(|(id, _)| *id == place)
            .map(|(_, name)| name)
            .unwrap_or_default();
        let a = &mut self.activity;
        a.launching = None;
        a.picker = None;
        a.notice = None;
        a.call.started();
        let side = Side::of(&place);
        // The other side's goes on beside it.
        if let Some(old) = a.sessions.kept(side).take() {
            old.handle.submit(Input::Leave);
        }
        let voice = side == Side::Call;
        let mode = match () {
            _ if voice => Mode::Stage,
            _ if window => Mode::Window,
            _ => Mode::Room,
        };
        let mut body = body::body(state.content, &handle, &a.pages);
        body.presence(&state.presence);
        body.volume(1.0);
        // The keyboard is the new one's.
        for s in a.sessions.both_mut() {
            s.let_keys_go()
        }
        *a.sessions.kept(side) = Some(Box::new(Session {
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
            windowed: mode == Mode::Window,
            before: mode,
            frame,
            menu: false,
            end: None,
            consent: None,
            focused: true,
            focus: None,
            pressed: None,
            grabbed: None,
            drag: None,
            dock: false,
            dock_until: 0,
            scroll: 0,
            full: false,
            held: false,
            near: false,
        }));
        self.focus.focused = None;
        if voice {
            // Inside, the call's view is the activity's, as the web goes
            // back to the channel once the activity plays.
            self.sync_stage_activity();
            self.open_call_view();
        } else {
            self.stage_lets_go();
            if !window {
                self.fill_room();
            }
        }
        self.sync_body();
    }
    /// A start the worker would not take from the room that is open, asked
    /// for in the picker or from the call's bar. True when one was waiting.
    /// A list is refused under its place instead, so what fails beside the
    /// picker is never taken for its list.
    pub(super) fn activity_error(&mut self, error: &'static str) -> bool {
        let a = &mut self.activity;
        let Some(p) = a.picker.as_deref_mut() else {
            let Some((place, install)) = a.launching.take() else {
                return false;
            };
            a.replacing = None;
            if a.call.runs(&place, &install) {
                a.call.refused(language::worker_message(error))
            } else {
                a.say(language::worker_message(error))
            }
            return true;
        };
        if let Some((_, install)) = a.launching.take() {
            a.replacing = None;
            p.refuse(install, error);
            return true;
        }
        false
    }
    /// The live read that keeps an open voice picker current, and what the
    /// call's bar offers to join.
    pub(super) fn activity_watch(&self) -> Option<Target> {
        let a = &self.activity;
        let open = a.picker.as_deref().filter(|p| p.library.is_some());
        open.map(|p| p.place.as_str())
            .filter(|p| *p != PERSONAL)
            .or_else(|| a.call.watched())
            .map(|p| Target::Activities(p.into()))
    }
    pub(super) fn activity_listed(&mut self, place: &str, result: Result<Library, &'static str>) {
        if let Ok(library) = &result {
            self.activity.remember_icons(library);
            self.activity.call.listed(place, library);
            self.follow_toward();
        }
        if let Some(p) = self
            .activity
            .picker
            .as_deref_mut()
            .filter(|p| p.place == place)
        {
            match result {
                Ok(library) => p.listed(library),
                Err(error) => p.failed(0, error),
            }
        }
    }
    /// The hub says an activity changed: the room checks who hosts now.
    pub(super) fn activity_changed(&mut self) {
        if let Some(s) = self.activity.sessions.on(Side::Call) {
            s.handle.submit(Input::Check);
        }
    }
    /// A scheduled list: the picker's retry, or a refresh after a refusal.
    pub fn poll_activity(&mut self, now: u64) -> Option<(usize, Op)> {
        let offline = self.activity_offline();
        let p = self.activity.picker.as_deref_mut()?;
        // The list is asked for as soon as the connection is back.
        if offline {
            p.offline = true;
            return None;
        }
        if std::mem::take(&mut p.offline) {
            p.due = Some(now);
        }
        if self.live.is_none() || now < p.due? {
            return None;
        }
        p.due = None;
        p.loading = true;
        Some((self.active, Op::Activity(Request::List(p.place.clone()))))
    }
    pub(crate) fn activity_deadline(&self) -> Option<u64> {
        let a = &self.activity;
        let p = a.picker.as_deref();
        let counting = p
            .and_then(|p| p.failure.as_ref())
            .is_some_and(|f| f.retry_at.is_some_and(|t| t > a.clock));
        p.and_then(|p| p.due)
            .into_iter()
            // The retry countdown counts whole seconds.
            .chain(counting.then(|| a.clock + 1000 - a.clock % 1000))
            .chain(a.notices().map(|n| n.until.unwrap_or(a.clock)))
            .chain(a.toward.as_ref().map(|t| t.until))
            .chain(a.keyboard.deadline(a.clock))
            .chain(a.sessions.both().flat_map(|s| {
                let dock = Some(s.dock_until).filter(|t| (1..u64::MAX).contains(t));
                let load = s.loading.map(|t| t + LOAD_MS);
                dock.into_iter().chain(load.filter(|t| *t > a.clock))
            }))
            .min()
    }
    pub(crate) fn activity_tick(&mut self, now: u64) -> bool {
        let a = &mut self.activity;
        let before = a.clock;
        let second = before / 1000 != now / 1000;
        a.clock = now;
        let mut redraw = false;
        if let Some(p) = a.picker.as_deref_mut() {
            if let Some(f) = p.failure.as_mut()
                && f.retry_at.is_none()
            {
                f.retry_at = Some(now + picker::retry_delay(f.count));
                p.due = f.retry_at;
                redraw = true;
            }
            redraw |= p.failure.is_some() && second;
        }
        redraw |= Notice::tick(&mut a.notice, now) | a.call.tick(now);
        let up = self.docks_up();
        for s in self.activity.sessions.both_mut() {
            // Nothing of the dock was in use since its time began.
            if (1..=now).contains(&s.dock_until) {
                s.dock = false;
                s.dock_until = 0;
            }
            // The loading timeout passed since the last tick: the failure
            // shows.
            let late = |t: u64| (before..=now).contains(&(t + LOAD_MS));
            redraw |= s.loading.is_some_and(late);
        }
        redraw |= self.tick_keyboard_lock(before);
        self.sync_body();
        redraw | (self.docks_up() != up)
    }
    /// Which full-screen docks are up.
    fn docks_up(&self) -> [bool; 2] {
        Side::BOTH.map(|side| self.activity.sessions.on(side).is_some_and(|s| s.dock))
    }
    /// Where the player's answer about the full-screen dock is kept, read
    /// once; none keeps it only while the app runs.
    pub fn activity_dock(&mut self, file: Option<std::path::PathBuf>) {
        self.activity.dock_always = file
            .as_deref()
            .is_some_and(stellarr_client::chat_ops::activities::dock::always);
        let frame = file.as_deref().map(kept_window::beside);
        self.activity.frame = frame
            .as_deref()
            .and_then(kept_window::kept)
            .map(|[x, y, w, h]| Rect::new(x, y, w as u32, h as u32));
        self.activity.frame_file = frame;
        self.activity.dock_file = file;
    }
    /// Whatever changed around the running activities, each hears where it is
    /// now: after each input, and when the window shows, hides or has the
    /// keyboard again.
    pub(crate) fn place_activity(&mut self) {
        self.sync_body();
    }
    pub(crate) fn activity_runs(&self) -> bool {
        let on = |side| self.activity.sessions.on(side).is_some();
        Side::BOTH.into_iter().any(on)
    }
    /// Tells the activities' pages whether the main window shows.
    pub(crate) fn activities_seen(&mut self, seen: bool) {
        for side in Side::BOTH {
            if let Some(s) = self.activity.sessions.on_mut(side) {
                s.body.seen(seen)
            }
        }
    }
    /// The window's pixels in one of the scene's.
    pub(super) fn device_scale(&self) -> f32 {
        self.activity.scale.unwrap_or(1.)
    }
    /// The display scale changed, or the window said it for the first time.
    pub fn rescale(&mut self, scale: f32) {
        if self.activity.scale != Some(scale) {
            let laid = |a: &Activities| (a.edge(), a.fine());
            let old = laid(&self.activity);
            self.activity.scale = Some(scale);
            // What has a border is as tall as that is drawn.
            if laid(&self.activity) != old {
                self.relayout();
            }
            self.sync_body();
        }
    }
    /// Tells the bodies what changed around them: the box, the scale, whether
    /// it shows. Starts and stops the loading timeout. On the call's stage the
    /// stage says all three, and which activity it holds is kept here.
    pub(super) fn sync_body(&mut self) {
        self.sync_stage_activity();
        self.sync_devices();
        self.follow_room();
        self.follow_call();
        self.follow_toward();
        self.follow_stage_keys();
        self.follow_rail_row();
        self.follow_keyboard_lock();
        let stands = Side::BOTH.map(|side| self.stand_on(side));
        let shares = page::shares(stands.map(|k| k.map_or(0., |k| k.pixels)));
        for (side, share) in Side::BOTH.into_iter().zip(shares) {
            if let Some(stand) = stands[side as usize] {
                self.place_side(side, stand, share)
            }
        }
    }
    /// How the activity on a side stands on the screen now.
    fn stand_on(&self, side: Side) -> Option<Stand> {
        let s = self.activity.sessions.on(side)?;
        let mode = self.mode_on(side);
        let area = self.parts_on(side).map(|p| p.page()).unwrap_or_default();
        let staged = side == Side::Call && self.activity.staged;
        let slot = staged.then(|| self.activity_slot()).flatten();
        let shown = mode.is_some_and(|m| m != Mode::Hidden)
            && !slot.is_some_and(|k| k.hidden)
            && !(side == Side::Call && self.call_page_covered());
        let scale = slot.map_or(self.activity.scale.unwrap_or(1.0), |k| k.scale);
        let pixels = if shown && s.body.pictured() {
            page::asked(area, scale)
        } else {
            0.
        };
        Some(Stand {
            full: mode == Some(Mode::Full),
            shown,
            area,
            scale,
            pixels,
        })
    }
    /// Your own activity lies over all of the call's, in full screen or in
    /// its window: that one goes on, but nothing of it is drawn, so that
    /// yours has the pixels of the frame to itself.
    pub(super) fn call_page_covered(&self) -> bool {
        match self.mode_on(Side::Own) {
            Some(Mode::Full) => true,
            Some(Mode::Window) if !self.window_under_panel() => {
                let sides = Side::BOTH.map(|side| self.parts_on(side));
                let [Some(own), Some(call)] = sides else {
                    return false;
                };
                let page = call.page();
                own.frame.intersection(page) == Some(page)
            }
            _ => false,
        }
    }
    fn place_side(&mut self, side: Side, stand: Stand, share: f64) {
        let Stand {
            full,
            shown,
            area,
            scale,
            ..
        } = stand;
        let now = self.activity.clock;
        self.follow_dock(side, full);
        let dock_height = if full {
            (self.geometry.h as i32 - self.dock_on(side).0.y).max(0) as u32
        } else {
            0
        };
        let always = self.activity.dock_always;
        let locked = self.keyboard_locked() == Some(side);
        let Some(s) = self.activity.sessions.on_mut(side) else {
            return;
        };
        let before = s.placed;
        s.body.share(share);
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
            locked,
        });
        let loading = s.phase == Phase::Loading || !s.body.ready();
        if loading != s.loading.is_some() {
            s.loading = loading.then_some(now);
        }
    }
    /// The call banner and the call's open panel are drawn over the activity
    /// too: the pointer over them is theirs.
    pub(crate) fn under_banner(&self, at: Option<(i32, i32)>) -> bool {
        at.is_some_and(|(x, y)| {
            self.banner().is_some_and(|(r, ..)| r.contains(x, y)) || self.pop_covers(x, y)
        })
    }
    /// The gallery replaces the scene the picker sits on.
    fn picker_shown(&self) -> bool {
        self.activity.picker.is_some() && !self.gallery_open()
    }
    /// A surface the app draws over the activity takes the input first.
    /// The call's stage keeps its own account of that.
    pub(super) fn activity_covered(&self, mode: Mode) -> bool {
        if mode == Mode::Stage {
            return self.call_covered();
        }
        mode != Mode::Full
            && (self.tools.is_open()
                || self.appearance.open
                || self.sheet.open
                || self.shell.menu.is_some()
                || self.shell.share_warning
                || (self.social.open && self.covered_in_messages())
                || self.window_under_panel()
                || (mode == Mode::Room
                    && (self.shell.drawer
                        || self.overlay()
                        || (!self.social.open && self.drawn_over(self.room_frame())))))
    }
    /// What the messages side draws over an activity: its rail as a drawer, a
    /// step's card, a tool of its composer, a dialog, the inbox and a
    /// person's card.
    fn covered_in_messages(&self) -> bool {
        self.dm_rail_covered()
            || self.tools.is_open()
            || self.shell.card.is_some()
            || (self.geometry.w < 768 && self.dm_rail_shown())
    }
    /// The composer's surfaces and a person's card count only where they are
    /// drawn over the activity. The emoji and GIF pickers, the suggestions,
    /// the card and the account's panel with its own emoji grid are painted
    /// after a room activity and before the window,
    /// so they cover a room activity where they reach into its column, and
    /// never a window. The formatting bar sits inside the composer, which a
    /// room activity is painted over, so it covers neither.
    pub(crate) fn drawn_over(&self, room: Rect) -> bool {
        let over = |r: Rect| r.intersection(room).is_some();
        (self.emoji.field().is_some() && over(self.field_emoji_place().rect))
            || self.gif_panel().is_some_and(over)
            || (self.suggesting() && over(self.suggestion_rect()))
            || self.card_rect().is_some_and(over)
            || self.account_over().is_some_and(over)
    }
    pub(crate) fn activity_cursor(&self) -> Option<Cursor> {
        // The question about a device lies over everything but a call coming in.
        if self.consent_open() {
            return self.consent_cursor();
        }
        // The member menu is drawn over everything and takes input first.
        if self.shell.menu.is_some() || self.under_banner(self.pointer) {
            return None;
        }
        if self.picker_shown() {
            return Some(self.picker_cursor());
        }
        if let Some((words, asking)) = self.end_asked() {
            return Some(words.cursor(&asking, self.screen(), self.pointer));
        }
        let mut sides = Side::BOTH.into_iter();
        sides.find_map(|side| self.session_cursor(side))
    }
    pub(crate) fn activity_event(&mut self, event: &Event, now: u64) -> bool {
        self.activity.clock = now;
        let at = match event {
            Event::Move(x, y) => Some((*x, *y)),
            Event::Down | Event::Up | Event::Scroll(_) => self.pointer,
            _ => None,
        };
        let dragging = self.activity.sessions.both().any(|s| s.drag.is_some());
        if !dragging && self.under_banner(at) {
            return false;
        }
        if self.picker_shown() {
            self.picker_event(event);
            self.sync_body();
            return true;
        }
        let used = if self.end_asked().is_some() {
            self.end_event(event);
            true
        } else {
            self.sides_event(event)
        };
        self.sync_body();
        used
    }
    /// Your own window lies over the stage, so it is asked first, but for a
    /// pointer that a press on the stage still holds.
    fn sides_event(&mut self, event: &Event) -> bool {
        let slides = |s: &Session| s.drag.is_some();
        let held = self.slot_held() || self.activity.sessions.on(Side::Call).is_some_and(slides);
        let moves = matches!(event, Event::Move(..) | Event::Up);
        if !(held && moves) && self.session_event(Side::Own, event) {
            match event {
                Event::Move(..) => self.slot_pointer_left(),
                Event::Down => self.stage_lets_go(),
                _ => {}
            }
            return true;
        }
        self.session_event(Side::Call, event)
    }
    /// Leave on purpose: the activity goes at once, its outcome follows.
    pub(super) fn leave_on(&mut self, side: Side) {
        if let Some(s) = self.activity.sessions.kept(side).take() {
            s.handle.submit(Input::Leave);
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
        if let Some(p) = a.picker.as_deref_mut() {
            p.refused.retain(|(i, _)| *i != entry.install);
        }
        a.launching = Some((place.clone(), entry.install.clone()));
        let entry = Box::new(entry.clone());
        let request = if replace {
            a.replacing = a.sessions.at(&place).map(|s| s.handle.id.clone());
            Request::Replace(place, entry)
        } else {
            Request::Launch(place, entry)
        };
        self.action = Some(Action::Chat(self.active, Op::Activity(request)));
    }
    /// The host's "Change activity": the picker, to swap what runs here.
    pub(super) fn change_activity(&mut self) {
        let Some(s) = self.activity.sessions.on_mut(Side::Call) else {
            return;
        };
        if !s.presence.host {
            return;
        }
        s.menu = false;
        let (place, channel) = (s.place.clone(), s.channel.clone());
        self.open_activities(place, channel);
        if let Some(p) = self.activity.picker.as_deref_mut() {
            p.change = true;
        }
    }
    /// The names of the others inside the activity that runs where the
    /// picker is, as the channel list has them.
    fn others_inside(&self, p: &picker::Picker) -> Vec<String> {
        let Some(s) = self.activity.sessions.at(&p.place) else {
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
    /// The room's column, where the window may stand.
    pub(super) fn room_column(&self) -> Rect {
        let g = &self.geometry;
        let (from, to) = if self.social.open {
            self.room_span()
        } else {
            (g.viewport.x, g.end())
        };
        Rect::new(from, 0, (to - from).max(0) as u32, g.h)
    }
    /// What an enlarged activity fills: the room, and what stood beside it on
    /// the right, which the web leaves out meanwhile.
    pub(super) fn room_frame(&self) -> Rect {
        let column = self.room_column();
        let width = (self.geometry.w as i32 - column.x).max(0) as u32;
        Rect { width, ..column }
    }
    /// The web's `showActivityWindow`: your own activity in its window, or in
    /// the room where the rail is a drawer.
    pub(super) fn show_window(&mut self) {
        let fits = self.geometry.w >= WINDOWS_FIT;
        let place = self.own_window_box();
        if let Some(s) = self.activity.sessions.on_mut(Side::Own) {
            if fits && s.mode != Mode::Window {
                s.frame = place;
            }
            s.windowed = fits;
            s.mode = if fits { Mode::Window } else { Mode::Room };
        }
        if !fits {
            self.fill_room();
        }
    }
    /// The room is the activity's now: the drawers over it close, and the
    /// call's view gives way.
    fn fill_room(&mut self) {
        self.close_drawers();
        self.dm_drawer(false);
        self.emoji.close();
        self.gifs.close();
        self.leave_call_view();
        self.activity.shown = self.room_shown();
        self.activity.called = self.call_behind();
    }
    /// Another place was opened, or the one behind the activity: enlarged, it
    /// gives the room back, to its window if it had one.
    pub(crate) fn activity_gives_way(&mut self) {
        let fits = self.geometry.w >= WINDOWS_FIT;
        let place = self.own_window_box();
        let Some(s) = self.activity.sessions.on_mut(Side::Own) else {
            return;
        };
        let behind = if s.windowed && fits {
            Mode::Window
        } else {
            Mode::Hidden
        };
        if s.mode == Mode::Full && s.before == Mode::Room {
            s.before = behind;
        }
        if s.mode == Mode::Room {
            s.frame = place;
            s.mode = behind;
            s.settings = false;
            s.let_keys_go();
        }
    }
    /// Which room stands behind the activity, as one number.
    fn room_shown(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        match self.social.open {
            true => self.dm_open_id().hash(&mut h),
            false => {
                self.live.as_ref().map(|l| &l.server).hash(&mut h);
                self.channel(self.active).hash(&mut h)
            }
        }
        h.finish()
    }
    /// Follows what became of the room round your own activity: another one
    /// opened takes it out of the room, and a window grown too narrow for
    /// windows takes it in for good.
    fn follow_room(&mut self) {
        let Some(mode) = self.activity.sessions.on(Side::Own).map(|s| s.mode) else {
            return;
        };
        if mode == Mode::Window {
            if self.geometry.w < WINDOWS_FIT {
                return self.show_window();
            }
            // A column that narrowed moves the window in, and it stays there
            // when the column widens; only a hand's move is remembered.
            let area = self.window_area();
            if let Some(s) = self.activity.sessions.on_mut(Side::Own) {
                s.frame = window::fit_box(s.frame, area);
            }
        }
        let (shown, called) = (self.room_shown(), self.call_behind());
        let a = &mut self.activity;
        let moved = std::mem::replace(&mut a.shown, shown) != shown;
        // A call that opens its view takes the room; one that ends does not.
        let rung = !std::mem::replace(&mut a.called, called) && called;
        if moved || rung {
            self.activity_gives_way();
        }
    }
    /// The window stands here now, and the next one of it starts here.
    pub(super) fn keep_window(&mut self) {
        let a = &mut self.activity;
        let Some(r) = a.sessions.on(Side::Own).map(|s| s.frame) else {
            return;
        };
        a.frame = Some(r);
        if let Some(path) = &a.frame_file {
            // A refused write keeps it until the app closes.
            let _ = kept_window::keep(path, [r.x, r.y, r.width as i32, r.height as i32]);
        }
    }
    /// Where a window that opens stands: where it was left, or in the middle
    /// of the room the first time.
    fn own_window_box(&self) -> Rect {
        self.activity.frame.unwrap_or_else(|| self.default_window())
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
    /// How the activity on a side shows now, if it shows at all.
    pub(super) fn mode_on(&self, side: Side) -> Option<Mode> {
        let s = self.activity.sessions.on(side)?;
        // A call's activity shows only on the call's stage, as the web's
        // `CallStage` keeps a place for it there. The stage's full screen
        // is then the activity's alone, as the web's call bar asks it of
        // the activity's panel.
        if side == Side::Call {
            self.activity_rect()?;
            let full = self.activity_slot()?.full;
            return Some(if full { Mode::Full } else { Mode::Stage });
        }
        // The gallery replaces the whole scene, full screen included; the
        // stage's own window has only the stage.
        if self.gallery_open() || self.in_popout() {
            return None;
        }
        // The call's activity in full screen is alone, as the browser leaves
        // out all but the one panel.
        if self.mode_on(Side::Call) == Some(Mode::Full) {
            return None;
        }
        match s.mode {
            Mode::Window if self.geometry.w >= WINDOWS_FIT => Some(Mode::Window),
            Mode::Window | Mode::Room => Some(Mode::Room),
            mode => Some(mode),
        }
    }
    /// Your own activity has the room, or gets it back after full screen. The
    /// call's view, a private call's too, is then out of sight as if another
    /// place were open, so this asks nothing of that view.
    pub(crate) fn activity_fills_room(&self) -> bool {
        let fills = |s: &Session| match (s.mode, s.before) {
            (Mode::Room, _) | (Mode::Full, Mode::Room) => true,
            (Mode::Window, _) => self.geometry.w < WINDOWS_FIT,
            _ => false,
        };
        self.activity.sessions.on(Side::Own).is_some_and(fills)
    }
    /// The channel's panel as a drawer slides over the window, as on the
    /// web, where the window floats lower than the drawers.
    fn window_under_panel(&self) -> bool {
        self.mode_on(Side::Own) == Some(Mode::Window)
            && self.panel.open
            && !self.panel.docked(self.geometry.w)
            && !self.social.open
            && !self.stage_shown()
    }
    /// The picker and everything over the app: the window, full screen and
    /// the notice.
    pub(crate) fn paint_activity_overlay(&self, s: &mut Surface) {
        if self.mode_on(Side::Call) == Some(Mode::Full) {
            self.paint_session(s, Side::Call)
        }
        let own = self.mode_on(Side::Own);
        if matches!(own, Some(Mode::Window | Mode::Full)) && !self.window_under_panel() {
            self.paint_session(s, Side::Own)
        }
        self.paint_activity_top(s);
    }
    /// On the messages side your own stands under the dialogs of that side,
    /// in its window or in the room.
    pub(crate) fn paint_dm_activity(&self, s: &mut Surface) {
        let drawer = self.geometry.w < 768 && self.dm_rail_shown();
        if self.mode_on(Side::Own).is_some() && !drawer {
            self.paint_session(s, Side::Own)
        }
    }
    /// The notice, the picker and the question before ending, over all.
    pub(crate) fn paint_activity_top(&self, s: &mut Surface) {
        if let Some(n) = &self.activity.notice {
            self.paint_notice(s, &n.text);
        }
        self.paint_picker(s);
        self.paint_swap(s);
        self.paint_end(s);
        self.paint_activity_hint(s);
    }
    /// An enlarged activity has the room, and the column beside it.
    pub(crate) fn activity_enlarged(&self) -> bool {
        self.mode_on(Side::Own) == Some(Mode::Room)
    }
    /// The activity in the room column, under the rails and drawers, and a
    /// window that a drawer covers.
    pub(crate) fn paint_activity_room(&self, s: &mut Surface) {
        if self.activity_enlarged() || self.window_under_panel() {
            self.paint_session(s, Side::Own)
        }
    }
    /// `.act-personal-ended`, over the foot of the window.
    fn paint_notice(&self, s: &mut Surface, text: &str) {
        let g = &self.geometry;
        let face = Face::regular(13);
        let space = g.w.saturating_sub(32 + 24);
        let lines: Vec<_> = face.wrap(text, space).collect();
        let wide = lines.iter().map(|l| face.width(l)).max().unwrap_or(0) + 24;
        // Its lines are 20.8 px apart.
        let row = |i: usize| (i as u32 * 104 + 2) / 5;
        let h = row(lines.len()) + 16;
        let x = (g.w.saturating_sub(wide) / 2) as i32;
        let r = Rect::new(x, g.h as i32 - 16 - h as i32, wide, h);
        s.shadow(r, 10, 34, 90, self.appearance.tones.elev_modal);
        s.rounded(r, 10, PANEL);
        for (i, line) in lines.iter().enumerate() {
            let y = LineBox::centred(13, r.y + 8 + row(i) as i32, 21);
            face.draw(s, r.x + 12, y, line, INK);
        }
    }
}
