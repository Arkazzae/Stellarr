//! "Głos i wideo", "Dźwięki" and "Skróty": the call's settings, the same in
//! a call as outside one. What is changed here reaches a running call at once,
//! and the account a moment later. The microphone and the camera are open only
//! while the pane checks them.
use super::pane::{Decor, Item, Layout, Pane, Target};
use super::switches::Ask;
use super::*;
use crate::controls::{Choice, Pick, Range, SWITCH, Select, Spot};
use crate::shell::{noise_hint, noise_label, opus_ceiling, opus_hint, opus_label};
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_client::voice::board::{Request, View};
use stellarr_client::voice::check::{Check, Reading, Shown};
use stellarr_client::voice::keys::{Bindings, TALK};
use stellarr_client::voice::outside::Which;
use stellarr_client::voice::{Controller, DeviceKind, Dial, Switch};
mod access;
mod checks;
mod keys;
mod outside;
mod paint;
mod rows;
mod sounds;
#[cfg(test)]
mod tests;
pub(super) use access::role;
use checks::CHECKS;
pub use keys::shortcut_name;
pub(super) use paint::Part;
use sounds::{Sounds, audition_button};

/// What stands in the web's field for a quality left to the connection.
const PREMIUM: u8 = 4;

/// A control of these panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Knob {
    Device(DeviceKind),
    /// Push to talk, or voice activity.
    Talk(bool),
    /// Records the shortcut at that place, or stops recording it.
    Record(usize),
    Unbind(usize),
    /// Brings back the shortcuts everybody starts with.
    Defaults,
    /// Whether some of the shortcuts work outside the app's window.
    Outside(Which),
    /// Opens the system's settings where that is allowed.
    Permit,
    Dial(Dial),
    Switch(Switch),
    Noise(u8),
    /// The bitrate left to the connection.
    Auto,
    Quality,
    Profile(u8),
    /// Asks about the defaults, takes the question back, or answers it.
    Reset,
    Keep,
    Restore,
    /// Starts a check, or stops it.
    Check(DeviceKind),
    /// Starts one again after it failed.
    Again(DeviceKind),
    JoinSound,
    /// Plays the join sound to its chooser alone.
    Audition,
    /// Asks for the sounds again.
    Reload,
}
impl Knob {
    pub fn range(self) -> Option<Range> {
        let (min, max, step) = match self {
            Self::Dial(dial) => dial.range(),
            Self::Quality => (0, 4, 1),
            _ => return None,
        };
        Some(Range { min, max, step })
    }
    /// A field with a list of choices.
    pub fn list(self) -> bool {
        matches!(self, Self::Device(_) | Self::JoinSound)
    }
    /// One of the choices beside each other in a ladder.
    pub fn rung(self) -> bool {
        matches!(self, Self::Talk(_) | Self::Noise(_) | Self::Profile(_))
    }
}

/// A change the panes asked the server for, or something to fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wish {
    Keys,
    Choose,
    Library,
    Audition,
}
impl Wish {
    pub fn answered(self, view: &View) -> bool {
        match view {
            View::Keys(_) => self == Self::Keys,
            View::Library(_) => matches!(self, Self::Choose | Self::Library),
            View::Preview(_) => self == Self::Audition,
            _ => false,
        }
    }
}

#[derive(Default)]
pub(super) struct Voice {
    /// The pane on screen, of these three. The devices are followed and the
    /// checks run only while it is.
    shown: Option<Page>,
    list: Select,
    /// Whose list it is.
    field: Option<Knob>,
    /// The slider under a pressed pointer.
    held: Option<Knob>,
    /// The foot asks whether to go back to the defaults.
    asking: bool,
    /// The shortcut that waits for its key.
    recording: Option<usize>,
    trouble: Option<keys::Trouble>,
    /// The keys still to be saved, and the ones the account has.
    keys: Option<Bindings>,
    saved: Option<Bindings>,
    /// Which of them changed last; none when all went back to the defaults.
    changed: Option<usize>,
    /// A switch pressed while the account was busy with one of these.
    later: Option<Target>,
    sounds: Sounds,
}

impl Voice {
    /// The list of a field is open.
    pub fn listing(&self) -> bool {
        self.list.is_open()
    }
}

/// What a field offers, and what it shows.
#[derive(Default)]
struct Offer {
    rows: Vec<Row>,
    chosen: Option<usize>,
    /// What stands in the field when what is chosen is not offered.
    hint: String,
}
struct Row {
    label: String,
    /// The caption over the row that begins a group.
    group: Option<String>,
    /// Empty for the row that chooses nothing: the system's device, or no
    /// sound.
    id: String,
}
impl Offer {
    fn choices<'a>(&'a self) -> Vec<Choice<'a>> {
        let choice = |row: &'a Row| Choice {
            group: row.group.as_deref(),
            ..Choice::new(&row.label)
        };
        self.rows.iter().map(choice).collect()
    }
}

/// A slider's value.
fn dial_value(v: &Controller, knob: Knob) -> i32 {
    match knob {
        Knob::Dial(dial) => v.dial(dial),
        // Left to the connection it rests on the stop it starts from.
        Knob::Quality => match v.choice(3) {
            0 => i32::from(PREMIUM) - 1,
            chosen => i32::from(chosen) - 1,
        },
        _ => 0,
    }
}
fn is_chosen(v: &Controller, knob: Knob) -> bool {
    match knob {
        Knob::Talk(on) => v.push_to_talk() == on,
        Knob::Noise(i) => v.choice(4) == i,
        Knob::Profile(i) => v.choice(9) == i,
        _ => false,
    }
}
/// Half decibels as the web writes them: "+3 dB", "-0.5 dB", "0 dB".
fn decibels(halves: i32) -> String {
    let sign = match halves.signum() {
        1 => "+",
        -1 => "-",
        _ => "",
    };
    let n = halves.unsigned_abs();
    let half = if n % 2 == 1 { ".5" } else { "" };
    format!("{sign}{}{half} dB", n / 2)
}
/// What stands beside a slider.
fn reading(v: &Controller, knob: Knob) -> String {
    match knob {
        Knob::Dial(dial) => {
            let n = v.dial(dial);
            match dial {
                Dial::Gain => decibels(2 * n),
                Dial::Warmth | Dial::Mud | Dial::Presence | Dial::Air => decibels(n),
                Dial::Sensitivity => n.to_string(),
                _ => format!("{n}%"),
            }
        }
        _ => quality_name(v.choice(3)).into(),
    }
}
fn quality_name(chosen: u8) -> &'static str {
    match chosen {
        0 => opus_ceiling(),
        i => opus_label(i),
    }
}
/// The quality as a screen reader says it: its name and its bitrate.
fn quality_said(chosen: u8) -> String {
    let name = quality_name(chosen);
    match chosen {
        0 => format!("{}, {name}", web!("voice.profile.auto")),
        i => {
            let rate = [32, 64, 96, 128, 256][usize::from(i - 1).min(4)];
            format!("{name}, {rate} kb/s")
        }
    }
}
/// What a choice of a ladder would mean.
fn rung_hint(v: &Controller, knob: Knob) -> &'static str {
    match knob {
        Knob::Talk(false) => web!("voice.inputMode.voiceActivityHint"),
        Knob::Talk(true) if v.talks_outside() => tr!(
            "Wysyła tylko, gdy trzymasz klawisz mówienia. Klawisz działa także poza oknem Stellarr.",
            "Sends only while you hold the talk key. The key works outside the Stellarr window as well.",
            "Sendet nur, solange du die Sprechtaste hältst. Die Taste wirkt auch außerhalb des Stellarr-Fensters."
        ),
        // The web's own ends by saying that this app is not out yet.
        Knob::Talk(true) => tr!(
            "Wysyła tylko, gdy trzymasz klawisz mówienia. Klawisz działa, gdy okno Stellarr jest na wierzchu.",
            "Sends only while you hold the talk key. The key works while the Stellarr window is in front.",
            "Sendet nur, solange du die Sprechtaste hältst. Die Taste wirkt, solange das Stellarr-Fenster im Vordergrund ist."
        ),
        Knob::Noise(i) => noise_hint(i),
        Knob::Profile(0) => web!("voice.playbackProfile.offHint"),
        Knob::Profile(1) => web!("voice.playbackProfile.naturalHint"),
        Knob::Profile(2) => web!("voice.playbackProfile.studioHint"),
        Knob::Profile(3) => web!("voice.playbackProfile.broadcastHint"),
        Knob::Profile(_) => web!("voice.playbackProfile.customHint"),
        _ => "",
    }
}
/// Whether a page of the settings is one of these.
fn is_ours(page: Page) -> bool {
    matches!(page, Page::Sounds | Page::Voice | Page::Shortcuts)
}
fn foot_button(knob: Knob) -> Option<Button<'static>> {
    let button = match knob {
        Knob::Reset => Button::new(Look::Quiet, web!("common.resetDefaults")).icon("refresh", 15),
        Knob::Keep => Button::new(Look::Quiet, web!("common.cancel")),
        Knob::Restore => Button::new(Look::Danger, web!("voice.resetConfirm")),
        _ => return None,
    };
    Some(button.small())
}
/// What the keyboard, the pointer and a press do.
impl ChatScene {
    /// An event of the settings sheet: these panes' first, then the sheet's.
    pub(crate) fn settings_event(&mut self, e: Event, now_ms: u64) {
        if matches!(e, Event::Down) {
            self.appearance.beside = self.pressed_beside();
        }
        if !self.account_sheet_composing(&e) && !self.voice_pane_event(&e, now_ms) {
            self.appearance_event(e);
        }
        if let Some(delta) = self.appearance.paged.take() {
            let l = self.settings_layout();
            let over = (
                l.view.x + l.view.width as i32 / 2,
                l.view.y + l.view.height as i32 / 2,
            );
            self.key_scroll_over(over, (l.offset, l.max), delta, now_ms);
        }
    }
    fn voice_pane_event(&mut self, e: &Event, now_ms: u64) -> bool {
        if !is_ours(self.appearance.page) {
            return false;
        }
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        let l = self.settings_layout();
        self.drag(e, &l) || self.list_event(e, &l, now_ms) || self.knob_event(e, &l)
    }
    /// The pointer holds one of the settings' sliders.
    pub(crate) fn dial_held(&self) -> bool {
        self.appearance.voice.held.is_some()
    }
    /// A slider follows the pointer that pressed it, wherever it goes.
    fn drag(&mut self, e: &Event, l: &Layout) -> bool {
        let Some(knob) = self.appearance.voice.held else {
            return false;
        };
        match e {
            Event::Move(x, _) => {
                self.slide_to(knob, l, *x);
                true
            }
            Event::Up | Event::Blur => {
                self.let_go(knob);
                matches!(e, Event::Up)
            }
            _ => false,
        }
    }
    fn slide_to(&mut self, knob: Knob, l: &Layout, x: i32) {
        let item = l.items.iter().find(|i| i.target == Target::Voice(knob));
        if let (Some(range), Some(item)) = (knob.range(), item) {
            self.turn(knob, range.at(item.rect, x));
        }
    }
    fn turn(&mut self, knob: Knob, value: i32) {
        let Some(v) = self.voice.as_mut().filter(|v| dial_value(v, knob) != value) else {
            return;
        };
        match knob {
            Knob::Dial(dial) => v.set_dial(dial, value),
            Knob::Quality => v.choose(3, value as u8 + 1),
            _ => {}
        }
    }
    fn let_go(&mut self, knob: Knob) {
        self.appearance.voice.held = None;
        // The detector learns a new sensitivity once the hand lets go.
        if let (Knob::Dial(Dial::Sensitivity), Some(v)) = (knob, &self.voice) {
            v.release_sensitivity();
        }
    }
    /// The open list has every event first; the field with the keyboard has
    /// the keys that open its list.
    fn list_event(&mut self, e: &Event, l: &Layout, now_ms: u64) -> bool {
        let voice = &self.appearance.voice;
        let was = voice.list.is_open();
        let knob = if was {
            voice.field
        } else {
            match self.appearance.focus {
                Some(Target::Voice(k)) if k.list() && !self.knob_off(k) => Some(k),
                _ => None,
            }
        };
        let Some(knob) = knob else { return false };
        let item = l.items.iter().find(|i| i.target == Target::Voice(knob));
        let Some(item) = item else {
            self.appearance.voice.list.close();
            return false;
        };
        let offer = self.offer(knob);
        let choices = offer.choices();
        let at = Spot {
            field: item.rect,
            choices: &choices,
            chosen: offer.chosen,
            screen: self.screen(),
            pointer: self.pointer,
        };
        let voice = &mut self.appearance.voice;
        let pick = voice.list.event(e, &at, now_ms);
        voice.field = Some(knob);
        match pick {
            Pick::Ignored => {
                // The pane is about to scroll the field away from its list.
                if matches!(e, Event::Scroll(_) | Event::Wheel(_)) {
                    voice.list.close();
                }
                false
            }
            Pick::Used | Pick::Closed => true,
            Pick::Chosen(i) => {
                let id = offer.rows[i].id.clone();
                match knob {
                    Knob::Device(kind) => {
                        if let Some(v) = &mut self.voice {
                            v.choose_device(kind, Some(id.as_str()).filter(|id| !id.is_empty()))
                        }
                    }
                    _ => self.choose_sound(id),
                }
                true
            }
        }
    }
    fn knob_event(&mut self, e: &Event, l: &Layout) -> bool {
        if matches!(e, Event::Down) {
            let hit = self
                .pointer
                .and_then(|(x, y)| Some((l.under((x, y))?.target, x)));
            let a = &mut self.appearance;
            if !matches!(hit, Some((Target::Voice(Knob::Record(_)), _))) {
                a.voice.stop_recording();
            }
            let Some((target @ Target::Voice(knob), x)) = hit else {
                return false;
            };
            if self.knob_off(knob) {
                return true;
            }
            if knob.range().is_none() && !knob.list() {
                return false;
            }
            self.appearance.focus = Some(target);
            if knob.list() {
                self.voice_action(knob);
            } else {
                self.appearance.voice.held = Some(knob);
                self.slide_to(knob, l, x);
            }
            return true;
        }
        let Some(Target::Voice(knob)) = self.appearance.focus else {
            return false;
        };
        if self.knob_off(knob) {
            return false;
        }
        if let (Event::Key(key), Some(range), Some(v)) = (e, knob.range(), &self.voice) {
            let Some(value) = range.key(dial_value(v, knob), *key) else {
                return false;
            };
            self.turn(knob, value);
            self.let_go(knob);
            return true;
        }
        let Event::Key(key) = e else {
            return false;
        };
        if !knob.rung() {
            return false;
        }
        let same = std::mem::discriminant(&knob);
        let rungs: Vec<_> = (l.items.iter())
            .filter_map(|i| match i.target {
                Target::Voice(k) if std::mem::discriminant(&k) == same => Some(k),
                _ => None,
            })
            .collect();
        let from = rungs.iter().position(|k| *k == knob);
        let Some(to) = from.and_then(|i| rove(*key, i, rungs.len())) else {
            return false;
        };
        self.appearance.focus = Some(Target::Voice(rungs[to]));
        self.voice_action(rungs[to]);
        true
    }
    /// Whether the arrows stop at a control: not at one that cannot be used, and
    /// of a ladder only at the choice in use.
    pub(super) fn voice_stop(&self, knob: Knob) -> bool {
        let chosen = || self.voice.as_ref().is_some_and(|v| is_chosen(v, knob));
        !self.knob_off(knob) && (!knob.rung() || chosen())
    }
    /// Whether a control cannot be used now.
    fn knob_off(&self, knob: Knob) -> bool {
        let sounds = &self.appearance.voice.sounds;
        match knob {
            Knob::JoinSound => sounds.library.is_none(),
            Knob::Audition => self.voice.is_none() || !sounds.can_audition(),
            Knob::Reload => false,
            _ => self.voice.as_ref().is_none_or(|v| match knob {
                Knob::Quality => v.choice(3) == 0,
                Knob::Unbind(i) => v.keys.0[i].is_none(),
                Knob::Defaults => v.keys == Bindings::default(),
                Knob::Check(DeviceKind::Microphone) => v.checks().microphone == Check::Opening,
                Knob::Check(DeviceKind::Camera) => v.checks().camera == Check::Opening,
                _ => false,
            }),
        }
    }
    pub(super) fn voice_action(&mut self, knob: Knob) {
        if self.knob_off(knob) {
            return;
        }
        let state = &mut self.appearance.voice;
        let recording = state.stop_recording();
        if knob.list() {
            let chosen = self.offer(knob).chosen;
            let state = &mut self.appearance.voice;
            state.field = Some(knob);
            state.list.show(chosen);
            return;
        }
        match knob {
            Knob::Record(i) => {
                state.recording = (recording != Some(i)).then_some(i);
                state.trouble = None;
            }
            Knob::Unbind(i) => {
                state.trouble = None;
                let _ = self.bind_key(i, None);
            }
            Knob::Defaults => {
                state.trouble = None;
                self.keep_keys(Bindings::default(), None);
            }
            Knob::Reset | Knob::Keep | Knob::Restore => {
                state.asking = knob == Knob::Reset;
                // The pressed button is gone; the keyboard goes on from the
                // one in its place.
                let next = if state.asking {
                    Knob::Keep
                } else {
                    Knob::Reset
                };
                self.appearance.focus = Some(Target::Voice(next));
                if let (Knob::Restore, Some(v)) = (knob, &mut self.voice) {
                    v.reset_voice_settings();
                }
            }
            Knob::Check(kind) | Knob::Again(kind) => {
                let Some(v) = &mut self.voice else { return };
                let shown = v.checks();
                match kind {
                    DeviceKind::Microphone => v.check_microphone(!shown.microphone.running()),
                    DeviceKind::Speaker => v.check_speaker(!shown.speaker.running()),
                    DeviceKind::Camera => v.check_camera(!shown.camera.running()),
                }
                if matches!(knob, Knob::Again(_)) {
                    self.appearance.focus = Some(Target::Voice(Knob::Check(kind)));
                }
            }
            Knob::Audition => state.sounds.audition = state.sounds.chosen().map(str::to_owned),
            Knob::Reload => state.sounds.reload(),
            _ => {
                let Some(v) = self.voice.as_mut().filter(|v| !is_chosen(v, knob)) else {
                    return;
                };
                match knob {
                    Knob::Talk(on) => v.set_push_to_talk(on),
                    Knob::Switch(which) => v.flip(which),
                    Knob::Outside(which) => v.set_outside(which, !v.works_outside(which)),
                    Knob::Permit => v.open_outside_settings(),
                    Knob::Noise(i) => v.choose(4, i),
                    Knob::Profile(i) => v.choose(9, i),
                    // Taken from the connection it stays where it was resting.
                    Knob::Auto => v.choose(3, if v.choice(3) == 0 { PREMIUM } else { 0 }),
                    _ => {}
                }
            }
        }
    }
    /// What a field's list offers.
    fn offer(&self, knob: Knob) -> Offer {
        let (Knob::Device(kind), Some(v)) = (knob, &self.voice) else {
            return self.appearance.voice.sounds.offer();
        };
        let system = if kind == DeviceKind::Speaker {
            web!("voice.defaultSystem")
        } else {
            web!("voice.systemDefault")
        };
        let row = |label: &str, id: &str| Row {
            label: label.into(),
            group: None,
            id: id.into(),
        };
        let mut rows = vec![row(system, "")];
        let devices = v.devices(kind).into_iter();
        rows.extend(devices.map(|(name, label)| row(label, name)));
        let chosen = v.chosen_device(kind).unwrap_or_default();
        Offer {
            chosen: rows.iter().position(|row| row.id == chosen),
            hint: v.chosen_label(kind).unwrap_or_default().into(),
            rows,
        }
    }
}

/// What the panes have open, and what they ask the server for.
impl ChatScene {
    /// Opens the voice settings, or turns the open settings to them.
    pub(crate) fn open_voice_settings(&mut self) {
        if self.appearance.open {
            self.activate_setting(Target::Nav(Page::Voice))
        } else {
            self.open_settings(Some(Page::Voice))
        }
    }
    /// Opens and closes what the pane on screen needs. Called after every
    /// event and tick, so no way out of the pane is missed.
    pub(crate) fn follow_voice_pane(&mut self) {
        let a = &mut self.appearance;
        let seen = a.open && !self.shell.share_warning;
        let page = Some(a.page).filter(|p| seen && is_ours(*p));
        let state = &mut a.voice;
        let before = std::mem::replace(&mut state.shown, page);
        if let (Some(Page::Voice), Some(v)) = (page, &mut self.voice) {
            v.watch_devices(true);
        }
        if before == page {
            return;
        }
        if before.is_some() {
            state.list.close();
            state.held = None;
            state.asking = false;
            state.recording = None;
            state.trouble = None;
            state.sounds.left();
            if let Some(v) = &mut self.voice {
                if before == Some(Page::Voice) {
                    v.end_checks();
                    v.watch_devices(false);
                }
                v.write_settings();
            }
        }
        if page == Some(Page::Sounds) {
            state.sounds.load = true;
        }
    }
    /// The window went out of sight: the microphone and the camera are let
    /// go of, as on the web. A sound for the speakers plays to its end.
    pub(crate) fn hide_voice_pane(&mut self) {
        if let (Some(Page::Voice), Some(v)) = (self.appearance.voice.shown, &mut self.voice) {
            v.check_microphone(false);
            v.check_camera(false);
        }
    }
    /// Asks for one thing at a time once nothing else is waiting. What was
    /// changed is still saved after the settings are closed.
    pub(crate) fn settle_voice(&mut self) {
        let a = &mut self.appearance;
        if self.live.is_none() || self.action.is_some() || a.profile.waiting.is_some() {
            return;
        }
        let state = &mut a.voice;
        if let Some(target) = state.later.take() {
            return self.switch_action(target);
        }
        let (wish, request) = if let Some(keys) = state.keys.take() {
            (Wish::Keys, Request::Bindings(keys))
        } else if let Some(id) = state.sounds.wanted.take() {
            state.sounds.sending = Some(id.clone());
            (Wish::Choose, Request::Choose(id))
        } else if std::mem::take(&mut state.sounds.load) {
            (Wish::Library, Request::Arrivals)
        } else if let Some(id) = state.sounds.audition.take() {
            (Wish::Audition, Request::Preview(id, true))
        } else {
            return;
        };
        self.ask(Ask::Voice(wish), Op::Board(Box::new(request)));
    }
    /// Keeps a switch pressed while one of these is on its way, which would
    /// otherwise be lost: the sheet asks for one thing at a time.
    pub(super) fn switch_later(&mut self, target: Target) -> bool {
        let busy = matches!(self.appearance.switches.asked, Some(Ask::Voice(_)));
        if busy {
            self.appearance.voice.later = Some(target);
        }
        busy
    }
    pub(super) fn voice_answer(&mut self, wish: Wish, result: ResultView) {
        let state = &mut self.appearance.voice;
        let view = match result {
            ResultView::Board(view) => *view,
            ResultView::Error(e) => {
                match wish {
                    Wish::Keys => {
                        // A later change is still to be saved, whole.
                        if state.keys.is_none()
                            && let Some(before) = state.saved.take()
                            && let Some(v) = &mut self.voice
                        {
                            v.stop_talking();
                            v.keys = before;
                        }
                        let why = language::worker_message(e).into();
                        state.trouble = Some((state.changed, why));
                    }
                    Wish::Choose => state.sounds.sending = None,
                    Wish::Library => state.sounds.refused(),
                    Wish::Audition => {}
                }
                return;
            }
            _ => return,
        };
        match view {
            View::Keys(keys) => {
                if state.keys.is_some() {
                    state.saved = Some(keys);
                    return;
                }
                state.saved = None;
                if let Some(v) = self.voice.as_mut().filter(|v| v.keys != keys) {
                    v.stop_talking();
                    v.keys = keys;
                }
            }
            View::Library(library) => state.sounds.arrived(library, wish == Wish::Choose),
            View::Preview(pcm) => {
                if let (Some(Page::Sounds), Some(v)) = (state.shown, &self.voice) {
                    state.sounds.playback = v.join_preview(pcm).ok();
                }
            }
            _ => {}
        }
    }
}
