//! "Skróty klawiszowe", after the web's `KeybindsPane.tsx`: the call's own
//! shortcuts, each recorded in its row, and under them the ones nobody can
//! change. The voice pane has a row for the talk key too, so a key is
//! recorded here for both.
use super::checks::ACTION;
use super::paint::middle;
use super::*;
use crate::appearance::rows::{NOTE, Rows, SENTENCE, TITLE, Words, px, snap};
use crate::controls::{Place, State};
use std::borrow::Cow;
use stellarr_client::voice::keys::{Chord, Refusal};
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{LineBox, mono};

const DETAIL: Words = SENTENCE.within(58);
const WHAT: Words = SENTENCE.tint(BODY);
const HINT: Words = Words::new(12, 400, 140, DIM);
const TROUBLE: Words = Words::new(13, 400, 140, RED);
/// The height of a key among the fixed shortcuts, and in a box that records.
const KEY: u32 = 26;
const SET_KEY: u32 = 24;

/// Why the keys are not as asked, and whose row says so: nobody's when the
/// defaults were asked for.
pub(super) type Trouble = (Option<usize>, Cow<'static, str>);
pub(in crate::appearance) type Keys = &'static [&'static str];

/// What the call does with the shortcut at that place: its name and more.
pub(super) fn action(i: usize) -> (&'static str, &'static str) {
    match i {
        0 => (
            web!("keybinds.toggleMute"),
            tr!(
                "Przełącza wysyłanie dźwięku z mikrofonu podczas rozmowy. Dopóki mikrofon jest wyciszony, klawisz mówienia nic nie wysyła.",
                "Toggles microphone audio sent during a call. While the microphone is muted, the talk key sends nothing.",
                "Schaltet den Mikrofonton während eines Anrufs ein oder aus. Solange das Mikrofon stumm ist, sendet die Sprechtaste nichts."
            ),
        ),
        1 => (
            web!("keybinds.toggleDeafen"),
            web!("keybinds.toggleDeafenDetail"),
        ),
        2 => (
            web!("keybinds.toggleCamera"),
            tr!(
                "Pokazuje podgląd wybranej kamery, a włączoną kamerę wyłącza.",
                "Opens a preview of the selected camera, or stops the camera that is on.",
                "Öffnet die Vorschau der ausgewählten Kamera oder schaltet die laufende Kamera aus."
            ),
        ),
        3 => (
            web!("keybinds.disconnect"),
            web!("keybinds.disconnectDetail"),
        ),
        _ => (
            web!("keybinds.pushToTalk"),
            web!("keybinds.pushToTalkDetail"),
        ),
    }
}
/// `FIXED_SHORTCUTS`.
fn fixed() -> [(&'static str, Vec<(Keys, &'static str)>); 4] {
    [
        (
            web!("keybinds.everywhere"),
            vec![
                (&["Esc"], web!("keybinds.closeSurface")),
                (&["Tab"], web!("keybinds.dialogFocus")),
            ],
        ),
        (
            web!("keybinds.typing"),
            vec![
                (&["Enter"], web!("keybinds.sendMessage")),
                (&["Shift", "Enter"], web!("keybinds.newLine")),
            ],
        ),
        (
            web!("keybinds.lists"),
            vec![
                (&["↑", "↓"], web!("keybinds.reorderChannel")),
                (&["←", "→"], web!("keybinds.seekMedia")),
                (&["Home", "End"], web!("keybinds.jumpRecording")),
            ],
        ),
        (
            web!("keybinds.mediaPreview"),
            vec![(&["←", "→"], web!("keybinds.previousNextImage"))],
        ),
    ]
}
/// Whether only a modifier is down, and the chord's own key still to come.
fn modifier_alone(chord: &Chord) -> bool {
    ["Shift", "Control", "Alt", "Meta"].iter().any(|m| {
        let side = chord.code.strip_prefix(m);
        side.is_some_and(|s| s == "Left" || s == "Right")
    })
}
/// Why a chord was not taken.
fn refusal(why: Refusal) -> Cow<'static, str> {
    match why {
        Refusal::NeedsModifier => web!("keybinds.needsModifier").into(),
        Refusal::Reserved => web!("keybinds.reserved").into(),
        Refusal::Conflict(n) => {
            let form = web_form!("keybinds.conflict");
            language::filled(form, &[("action", action(n).0)]).into()
        }
    }
}
pub(super) fn clear_button() -> Button<'static> {
    Button::new(Look::Plain, web!("keybinds.clear"))
}
pub(super) fn defaults_button() -> Button<'static> {
    Button::new(Look::Plain, web!("keybinds.reset"))
}

/// The width of a key's cap, `.kb-key`.
fn cap(key: &str) -> u32 {
    (mono::width(key, 12) + 18).max(28)
}
/// The width of keys beside each other, 4 px apart.
fn caps<'a>(keys: impl Iterator<Item = &'a str>) -> u32 {
    keys.map(|key| cap(key) + 4).sum::<u32>().saturating_sub(4)
}
fn draw_caps<'a>(
    s: &mut Surface,
    (mut x, y): (i32, i32),
    high: u32,
    fill: Color,
    keys: impl Iterator<Item = &'a str>,
) {
    for key in keys {
        let r = Rect::new(x, y, cap(key), high);
        s.rounded(r, 6, fill);
        s.border(r, 6, 1, LINE);
        let (at, _) = middle(r, mono::width(key, 12), 0);
        mono::draw(s, at, LineBox::centred(12, y, high), key, 12, BODY);
        x += r.width as i32 + 4;
    }
}
/// The width of `.kb-record` around a shortcut.
pub(super) fn record_width(chord: Option<&Chord>) -> u32 {
    let keys = chord.map(Chord::label).unwrap_or_default();
    (caps(keys.split('+')) + 22).max(176)
}

/// Recording, and what is kept.
impl Voice {
    /// Ends the recording and what it said, and gives whose it was.
    pub(super) fn stop_recording(&mut self) -> Option<usize> {
        let was = self.recording.take();
        if was.is_some() {
            self.trouble = None;
        }
        was
    }
    /// What the row of an action has to say, or the foot.
    pub(super) fn key_trouble(&self, row: Option<usize>) -> Option<&str> {
        let trouble = self.trouble.as_ref().filter(|t| t.0 == row);
        trouble.map(|t| t.1.as_ref())
    }
}
impl ChatScene {
    /// Takes the key a shortcut waits for. False when none does, and in the
    /// stage's own window, which does not show the settings that ask.
    pub fn record_key(&mut self, chord: &Chord) -> bool {
        if self.in_popout() {
            return false;
        }
        let voice = &mut self.appearance.voice;
        let Some(i) = voice.recording else {
            return false;
        };
        if voice.shown.is_none() || self.tools.is_open() {
            return false;
        }
        if modifier_alone(chord) {
            return true;
        }
        voice.stop_recording();
        if chord.code != "Escape" {
            let clear = matches!(chord.code.as_str(), "Backspace" | "Delete");
            if let Err(why) = self.bind_key(i, (!clear).then(|| chord.clone())) {
                // As on the web, a refused chord leaves the recording open.
                let voice = &mut self.appearance.voice;
                voice.trouble = Some((Some(i), refusal(why)));
                voice.recording = Some(i);
            }
        }
        true
    }
    pub(super) fn bind_key(&mut self, i: usize, key: Option<Chord>) -> Result<(), Refusal> {
        let Some(v) = &self.voice else { return Ok(()) };
        let mut keys = v.keys.clone();
        keys.assign(i, key)?;
        self.keep_keys(keys, Some(i));
        Ok(())
    }
    /// The call has the keys at once, the account a moment later.
    pub(super) fn keep_keys(&mut self, keys: Bindings, row: Option<usize>) {
        let Some(v) = self.voice.as_mut().filter(|v| v.keys != keys) else {
            return;
        };
        v.stop_talking();
        let before = std::mem::replace(&mut v.keys, keys.clone());
        let state = &mut self.appearance.voice;
        state.saved.get_or_insert(before);
        state.keys = Some(keys);
        state.changed = row;
    }
}

/// Where everything stands.
impl ChatScene {
    pub(in crate::appearance) fn shortcuts_pane(&self, p: &mut Pane) {
        let Some(v) = &self.voice else {
            self.account_missing(p);
            return;
        };
        let mut r = Rows::new(p, self.geometry.w);
        note(&mut r, web!("keybinds.customNote"));
        boxed(&mut r, web!("keybinds.voiceControls"), |r| {
            for i in 0..v.keys.0.len() {
                if i > 0 {
                    r.rule();
                }
                self.key_row(r, v, i);
            }
            r.rule();
            self.keys_foot(r);
        });
        note(&mut r, web!("keybinds.fixedNote"));
        for (heading, rows) in fixed() {
            boxed(&mut r, heading, |r| {
                for (i, (keys, what)) in rows.into_iter().enumerate() {
                    if i > 0 {
                        r.rule();
                    }
                    fixed_row(r, keys, what);
                }
            });
        }
        r.done();
    }
    /// `.kb-edit-row`.
    fn key_row(&self, r: &mut Rows, v: &Controller, i: usize) {
        let (name, detail) = action(i);
        let clear = clear_button();
        let least = Place::Sheet.width(&clear).max(70);
        let high = r.tall(Place::Sheet.height(&clear));
        let tall = if r.large() { 44 } else { 38 };
        let copy = |r: &mut Rows, y: i32, room: u32| {
            let x = r.x();
            let y = r.set(x, y, room, name, TITLE) + px(3);
            r.set(x, y, room, detail, DETAIL)
        };
        r.skip(14);
        let (w, top) = (r.w(), r.fine());
        let (y, wide) = if r.phone() {
            let y = copy(r, top, w) + px(10);
            r.resume(y + px(tall));
            (y, w.saturating_sub(8 + least))
        } else {
            let wide = record_width(v.keys.0[i].as_ref());
            let room = w.saturating_sub(20 + wide + 8 + least);
            let words = TITLE.tall(name, room) + px(3) + DETAIL.tall(detail, room);
            let all = words.max(px(tall));
            copy(r, top + (all - words) / 2, room);
            r.resume(top + all);
            (top + (all - px(tall)) / 2, wide)
        };
        let end = r.x() + w as i32;
        let x = end - (wide + 8 + least) as i32;
        let record = Rect::new(x, snap(y), wide, tall as u32);
        r.control(record, Target::Voice(Knob::Record(i)), name);
        let y = snap(y + (px(tall) - px(high as i32)) / 2);
        let unbind = Rect::new(end - least as i32, y, least, high);
        r.control(unbind, Target::Voice(Knob::Unbind(i)), clear.label);
        if let Some(why) = self.appearance.voice.key_trouble(Some(i)) {
            r.skip(10);
            r.say(why, TROUBLE);
        }
        r.skip(14);
    }
    /// `.kb-reset-row`.
    fn keys_foot(&self, r: &mut Rows) {
        let button = defaults_button();
        let wide = Place::Sheet.width(&button);
        let high = r.tall(Place::Sheet.height(&button));
        let hint = web!("keybinds.recordingHint");
        r.skip(14);
        let (x, w, top) = (r.x(), r.w(), r.fine());
        let tall = px(high as i32);
        let (left, y) = if r.phone() {
            let y = r.set(x, top, w, hint, HINT) + px(16);
            r.resume(y + tall);
            (x, y)
        } else {
            let room = w.saturating_sub(16 + wide);
            let words = HINT.tall(hint, room);
            let all = words.max(tall);
            r.set(x, top + (all - words) / 2, room, hint, HINT);
            r.resume(top + all);
            (x + w.saturating_sub(wide) as i32, top + (all - tall) / 2)
        };
        let at = Rect::new(left, snap(y), wide, high);
        r.control(at, Target::Voice(Knob::Defaults), button.label);
        if let Some(why) = self.appearance.voice.key_trouble(None) {
            r.skip(10);
            r.say(why, TROUBLE);
        }
    }
}
/// `.sc-b`, whose padding comes on top of the rows' own.
fn boxed(r: &mut Rows, heading: &'static str, rows: impl FnOnce(&mut Rows)) {
    r.group(heading, |r| {
        let pad = if r.phone() { 16 } else { 20 };
        r.skip(pad);
        rows(r);
        r.skip(pad);
    })
}
/// `.set-note`.
fn note(r: &mut Rows, text: &str) {
    r.skip(-4);
    r.loose(text, NOTE);
    r.skip(14);
}
/// `.kb-row`: keys nobody can change, and what they do.
fn fixed_row(r: &mut Rows, keys: Keys, what: &str) {
    let wide = caps(keys.iter().copied());
    r.skip(10);
    let (x, w, top) = (r.x(), r.w(), r.fine());
    let y = if r.phone() {
        r.skip(KEY as i32 + 6);
        r.say(what, WHAT);
        top
    } else {
        let lead = wide.max(128) + 16;
        let room = w.saturating_sub(lead);
        let words = WHAT.tall(what, room);
        let all = words.max(px(KEY as i32));
        r.set(x + lead as i32, top + (all - words) / 2, room, what, WHAT);
        r.resume(top + all);
        top + (all - px(KEY as i32)) / 2
    };
    let at = Rect::new(x, snap(y), wide, KEY);
    r.decor(Decor::Voice(at, Part::Keys(keys)));
    r.skip(10);
}

impl ChatScene {
    pub(super) fn paint_keys(&self, s: &mut Surface, r: Rect, keys: Keys) {
        let fill = self.appearance.tones.surface_pop;
        draw_caps(s, (r.x, r.y), r.height, fill, keys.iter().copied());
    }
    /// `.kb-record`: the shortcut's keys, or what the box waits for.
    pub(super) fn paint_record(&self, s: &mut Surface, r: Rect, i: usize, state: State) {
        let tones = &self.appearance.tones;
        let recording = self.appearance.voice.recording == Some(i);
        let (fill, line, ink) = match (recording, state.hot) {
            (true, _) => (SOFT, BRAND, LILAC),
            (_, true) => (OVER, tones.line_strong, INK),
            _ => (tones.surface_pop, LINE, BODY),
        };
        let fill = s.ease("record fill", i, fill, FAST);
        let line = s.ease("record line", i, line, FAST);
        s.rounded(r, 10, fill);
        s.border(r, 10, 1, line);
        let chord = self.voice.as_ref().and_then(|v| v.keys.0[i].as_ref());
        let words = match (recording, chord) {
            (true, _) => Some((web!("keybinds.pressShortcut"), ink)),
            (_, None) => Some((web!("keybinds.unassigned"), DIM)),
            _ => None,
        };
        if let Some((text, ink)) = words {
            let (x, _) = middle(r, ACTION.width(text), 0);
            ACTION.draw(s, x, LineBox::centred(12, r.y, r.height), text, ink);
        } else if let Some(label) = chord.map(Chord::label) {
            let at = middle(r, caps(label.split('+')), SET_KEY);
            draw_caps(s, at, SET_KEY, PANEL, label.split('+'));
        }
        if state.focus {
            self.kit(Place::Sheet, ROOM).ring(s, r, 10);
        }
    }
}
