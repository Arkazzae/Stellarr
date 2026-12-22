//! "Głos i wideo" and "Dźwięki": the call's settings, the same in a call as
//! outside one. What is changed here reaches a running call at once, and the
//! account a moment later. The microphone and the camera are open only while
//! the pane checks them.
use super::pane::{Decor, Item, Layout, Pane, Target};
use super::switches::Ask;
use super::*;
use crate::controls::{Choice, Pick, Range, SWITCH, Select, Spot};
use crate::shell::{noise_hint, noise_label};
use std::borrow::Cow;
use stellarr_client::chat_ops::{Op, ResultView};
use stellarr_client::voice::board::{Request, View};
use stellarr_client::voice::check::{Check, Reading, Shown};
use stellarr_client::voice::keys::{Bindings, Chord, Refusal, TALK, labels};
use stellarr_client::voice::{Controller, DeviceKind, Dial, Switch};
mod access;
mod checks;
mod paint;
mod rows;
mod sounds;
#[cfg(test)]
mod tests;
pub(super) use access::role;
use checks::CHECKS;
pub(super) use paint::Part;
use sounds::{Sounds, audition_button};

/// What stands in the web's field for a quality left to the connection.
const PREMIUM: u8 = 4;

/// A control of the two panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Knob {
    Device(DeviceKind),
    /// Push to talk, or voice activity.
    Talk(bool),
    /// Records the talk key, or stops recording it.
    Record,
    Unbind,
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
    /// The pane on screen, of these two. The devices are followed and the
    /// checks run only while it is.
    shown: Option<Page>,
    list: Select,
    /// Whose list it is.
    field: Option<Knob>,
    /// The slider under a pressed pointer.
    held: Option<Knob>,
    /// The foot asks whether to go back to the defaults.
    asking: bool,
    recording: bool,
    /// Why the last key recorded was not taken.
    refused: Option<Cow<'static, str>>,
    /// The call's stage opened the settings, and comes back after them.
    pub stage: bool,
    /// The keys still to be saved, and the ones the account has.
    keys: Option<Bindings>,
    saved: Option<Bindings>,
    /// A switch pressed while the account was busy with one of these.
    later: Option<Target>,
    sounds: Sounds,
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
        0 => tr!("do 128 kb/s", "up to 128 kb/s", "bis zu 128 kbit/s"),
        1 => web!("voice.profile.economy"),
        2 => web!("voice.profile.balanced"),
        3 => web!("voice.profile.clarity"),
        4 => web!("voice.profile.premium"),
        _ => web!("voice.profile.studio"),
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
fn quality_hint(chosen: u8) -> &'static str {
    match chosen {
        0 => tr!(
            "Dobiera się do łącza, od 128 kb/s w dół.",
            "Follows your connection, from 128 kb/s down.",
            "Folgen Sie Ihrer Verbindung, von 128 kb/s nach unten."
        ),
        1 => web!("voice.profile.economyHint"),
        2 => web!("voice.profile.balancedHint"),
        3 => web!("voice.profile.clarityHint"),
        4 => web!("voice.profile.premiumHint"),
        _ => web!("voice.profile.studioHint"),
    }
}
/// What a choice of a ladder would mean.
fn rung_hint(knob: Knob) -> &'static str {
    match knob {
        Knob::Talk(false) => web!("voice.inputMode.voiceActivityHint"),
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
fn clear_button() -> Button<'static> {
    Button::new(Look::Plain, web!("keybinds.clear"))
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
/// Whether only a modifier is down, and the chord's own key still to come.
pub(crate) fn modifier_alone(chord: &Chord) -> bool {
    ["Shift", "Control", "Alt", "Meta"].iter().any(|m| {
        let side = chord.code.strip_prefix(m);
        side.is_some_and(|s| s == "Left" || s == "Right")
    })
}
/// Why a chord was not taken.
pub(crate) fn refusal(why: Refusal) -> Cow<'static, str> {
    match why {
        Refusal::NeedsModifier => web!("keybinds.needsModifier").into(),
        Refusal::Reserved => web!("keybinds.reserved").into(),
        Refusal::Conflict(n) => tr_fmt!(
            "Ta kombinacja jest już przypisana do: {}.",
            "That shortcut is already assigned to: {}.",
            "Diese Verknüpfung ist bereits zugeordnet: {}.",
            labels()[n]
        )
        .into(),
    }
}

/// What the keyboard, the pointer and a press do.
impl ChatScene {
    /// An event of the settings sheet: these panes' first, then the sheet's.
    pub(crate) fn settings_event(&mut self, e: Event, now_ms: u64) {
        if !self.voice_pane_event(&e, now_ms) {
            self.appearance_event(e);
        }
        if self.appearance.open || !std::mem::take(&mut self.appearance.voice.stage) {
            return;
        }
        let call = self.voice.as_ref().is_some_and(|v| v.connected);
        let free = !self.shell.media_open && !self.popped() && !self.tools.is_open();
        // The sheet's own reads may still wait to be sent; only signing out
        // leaves nothing to come back to.
        if call && free && !matches!(self.action, Some(Action::Logout)) {
            self.media_action(Control::Media);
        }
    }
    fn voice_pane_event(&mut self, e: &Event, now_ms: u64) -> bool {
        if !matches!(self.appearance.page, Page::Sounds | Page::Voice) {
            return false;
        }
        if let Event::Move(x, y) = e {
            self.pointer = Some((*x, *y));
        }
        let l = self.settings_layout();
        self.drag(e, &l) || self.list_event(e, &l, now_ms) || self.knob_event(e, &l)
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
            window: (self.geometry.w, self.geometry.h),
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
            let hit = self.pointer.and_then(|(x, y)| {
                let under = |i: &&Item| i.rect.contains(x, y) && l.clip(i).contains(x, y);
                Some((l.items.iter().find(under)?.target, x))
            });
            let a = &mut self.appearance;
            if !matches!(hit, Some((Target::Voice(Knob::Record), _))) {
                a.voice.recording = false;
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
        match e {
            Event::Text(text) if text == " " => {
                self.voice_action(knob);
                true
            }
            Event::Key(key @ (Key::Left | Key::Up | Key::Right | Key::Down)) if knob.rung() => {
                let same = std::mem::discriminant(&knob);
                let rungs: Vec<_> = (l.items.iter())
                    .filter_map(|i| match i.target {
                        Target::Voice(k) if std::mem::discriminant(&k) == same => Some(k),
                        _ => None,
                    })
                    .collect();
                let n = rungs.len();
                if let Some(i) = rungs.iter().position(|k| *k == knob) {
                    let back = matches!(key, Key::Left | Key::Up);
                    let next = rungs[(i + if back { n - 1 } else { 1 }) % n];
                    self.appearance.focus = Some(Target::Voice(next));
                    self.voice_action(next);
                }
                true
            }
            _ => false,
        }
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
                Knob::Unbind => v.keys.talk().is_none(),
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
        let recording = std::mem::take(&mut state.recording);
        if knob.list() {
            let chosen = self.offer(knob).chosen;
            let state = &mut self.appearance.voice;
            state.field = Some(knob);
            state.list.show(chosen);
            return;
        }
        match knob {
            Knob::Record => {
                state.recording = !recording;
                state.refused = None;
            }
            Knob::Unbind => {
                state.refused = None;
                let _ = self.bind_talk(None);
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
                    Knob::Noise(i) => v.choose(4, i),
                    Knob::Profile(i) => v.choose(9, i),
                    // Taken from the connection it stays where it was resting.
                    Knob::Auto => v.choose(3, if v.choice(3) == 0 { PREMIUM } else { 0 }),
                    _ => {}
                }
            }
        }
    }
    /// Takes the key being recorded. False when none is.
    pub(crate) fn record_talk_key(&mut self, chord: &Chord) -> bool {
        let voice = &mut self.appearance.voice;
        if !voice.recording || voice.shown != Some(Page::Voice) || self.tools.is_open() {
            return false;
        }
        if modifier_alone(chord) {
            return true;
        }
        voice.refused = None;
        voice.recording = false;
        if chord.code != "Escape" {
            let clear = matches!(chord.code.as_str(), "Backspace" | "Delete");
            if let Err(why) = self.bind_talk((!clear).then(|| chord.clone())) {
                // As on the web, a refused chord leaves the recording open.
                let voice = &mut self.appearance.voice;
                voice.refused = Some(refusal(why));
                voice.recording = true;
            }
        }
        true
    }
    fn bind_talk(&mut self, key: Option<Chord>) -> Result<(), Refusal> {
        let Some(v) = &mut self.voice else {
            return Ok(());
        };
        let mut keys = v.keys.clone();
        keys.assign(TALK, key)?;
        if keys != v.keys {
            v.stop_talking();
            let before = std::mem::replace(&mut v.keys, keys.clone());
            let state = &mut self.appearance.voice;
            state.saved.get_or_insert(before);
            state.keys = Some(keys);
        }
        Ok(())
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
        rows.extend(v.devices(kind).iter().map(|name| row(name, name)));
        let chosen = v.chosen_device(kind).unwrap_or_default();
        Offer {
            chosen: rows.iter().position(|row| row.id == chosen),
            hint: chosen.into(),
            rows,
        }
    }
}

/// What the panes have open, and what they ask the server for.
impl ChatScene {
    /// Opens the voice settings, or turns the open settings to them. After
    /// `stage`, the call's stage comes back when they close.
    pub(crate) fn open_voice_settings(&mut self, stage: bool) {
        if self.appearance.open {
            self.activate_setting(Target::Nav(Page::Voice))
        } else {
            self.open_settings(Some(Page::Voice))
        }
        self.appearance.voice.stage = stage;
    }
    /// Opens and closes what the pane on screen needs. Called after every
    /// event and tick, so no way out of the pane is missed.
    pub(crate) fn follow_voice_pane(&mut self) {
        let a = &mut self.appearance;
        let seen = a.open && !self.shell.media_open;
        let page = Some(a.page).filter(|p| seen && matches!(p, Page::Sounds | Page::Voice));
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
            state.recording = false;
            state.refused = None;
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
                        state.refused = Some(language::worker_message(e).into());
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
