//! "Skróty klawiszowe", after the web's `KeybindsPane.tsx`: the call's own
//! shortcuts, each recorded in its row, and under them the ones nobody can
//! change. The voice pane has a row for the talk key too, so a key is
//! recorded here for both.
use super::checks::ACTION;
use super::*;
use crate::appearance::rows::{NOTE, Rows, SENTENCE, Seat, TITLE, Words, px, snap};
use crate::controls::{Place, State};
use std::borrow::Cow;
use stellarr_client::voice::keys::{Chord, Refusal};
use stellarr_ui::motion::FAST;
use stellarr_ui::text::{LineBox, mono};

const DETAIL: Words = SENTENCE.within(58).cut();
const WHAT: Words = SENTENCE.tint(BODY).cut();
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
            web!("keybinds.toggleMuteDetail"),
        ),
        1 => (
            web!("keybinds.toggleDeafen"),
            web!("keybinds.toggleDeafenDetail"),
        ),
        2 => (
            web!("keybinds.toggleCamera"),
            web!("keybinds.toggleCameraDetail"),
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
/// What the shortcut at that place does, for a desktop that lists it.
pub fn shortcut_name(i: usize) -> &'static str {
    action(i).0
}
/// `FIXED_SHORTCUTS`.
fn fixed() -> [(&'static str, Vec<(Keys, &'static str)>); 4] {
    [
        (
            web!("keybinds.everywhere"),
            vec![
                (&["Esc"], web!("keybinds.closeSurface")),
                (
                    &["Tab"],
                    tr!(
                        "Przechodzi między polami tekstowymi formularza",
                        "Moves between the text fields of a form",
                        "Wechselt zwischen den Textfeldern eines Formulars"
                    ),
                ),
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

/// The width of a key's cap, `.kb-key`, in 64ths of a pixel.
fn cap(key: &str) -> i32 {
    (mono::run_advance(key, 12) as i32 + px(18)).max(px(28))
}
/// The width of keys beside each other, 4 px apart, in 64ths.
fn caps<'a>(keys: impl Iterator<Item = &'a str>) -> i32 {
    (keys.map(|key| cap(key) + px(4)).sum::<i32>() - px(4)).max(0)
}
/// Draws the keys from `x` and `top`, in 64ths: each cap keeps to whole
/// pixels, its letters to where they fall between them.
fn draw_caps<'a>(
    s: &mut Surface,
    (mut x, top): (i32, i32),
    high: u32,
    fill: Color,
    keys: impl Iterator<Item = &'a str>,
) {
    let y = snap(top);
    let line = LineBox::centred(12, y, high).lowered(top - px(y));
    for key in keys {
        let (wide, word) = (cap(key), mono::run_advance(key, 12) as i32);
        let r = Rect::new(snap(x), y, (snap(x + wide) - snap(x)) as u32, high);
        s.rounded(r, 6, fill);
        s.border(r, 6, 1, LINE);
        let at = x + (wide - word) / 2;
        mono::draw_run(s, at.into(), line, key, 12, BODY);
        x += wide + px(4);
    }
}
/// The width of `.kb-record` around a shortcut.
pub(super) fn record_width(chord: Option<&Chord>) -> u32 {
    let keys = chord.map(Chord::label).unwrap_or_default();
    snap(caps(keys.split('+')) + px(22)).max(176) as u32
}
/// Where the words of a `.kb-record` without a shortcut are drawn: their
/// line is cut to 64ths of a pixel, and half of what that leaves counts.
pub(super) fn words_in(Seat { at, rest }: Seat) -> LineBox {
    const WORDS: Words = Words::new(12, 550, 160, DIM);
    WORDS.at(px(at.y) + rest + (px(at.height as i32) - WORDS.line()) / 2)
}
/// How far right of its pixel `.kb-record` begins, in 64ths: "Wyczyść" at
/// its side is as wide as its word, which ends between two pixels.
fn aside() -> i32 {
    let clear = clear_button();
    if Place::Sheet.width(&clear) < 70 {
        return 0;
    }
    let face = Place::Sheet.face(&clear);
    px(face.width(clear.label) as i32) - face.run_advance(clear.label) as i32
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
        let given = keys.0[i].is_some();
        self.keep_keys(keys, Some(i));
        if let Some(v) = self.voice.as_mut().filter(|_| given) {
            v.outside_rebound(i)
        }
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
        self.outside_rows(&mut r, v);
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
        let record = Seat::new(x, y, (wide, tall as u32));
        r.control(record, Target::Voice(Knob::Record(i)), name);
        let y = y + (px(tall) - px(high as i32)) / 2;
        let unbind = Seat::new(end - least as i32, y, (least, high));
        r.control(unbind, Target::Voice(Knob::Unbind(i)), clear.label);
        if let Some(why) = self.appearance.voice.key_trouble(Some(i)) {
            r.skip(10);
            r.say(why, TROUBLE);
        }
        if let Some(what) = outside::writes(v).filter(|_| i == TALK) {
            r.skip(10);
            r.say(what, SENTENCE.tint(BODY));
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
        let at = Seat::new(left, y, (wide, high));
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
    let wide = snap(caps(keys.iter().copied())) as u32;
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
    let Seat { at, rest } = Seat::new(x, y, (wide, KEY));
    r.decor(Decor::Voice(at, Part::Keys(keys, rest)));
    r.skip(10);
}

impl ChatScene {
    pub(super) fn paint_keys(&self, s: &mut Surface, Seat { at, rest }: Seat, keys: Keys) {
        let fill = self.appearance.tones.surface_pop;
        let from = (px(at.x), px(at.y) + rest);
        draw_caps(s, from, at.height, fill, keys.iter().copied());
    }
    /// `.kb-record`: the shortcut's keys, or what the box waits for.
    pub(super) fn paint_record(&self, s: &mut Surface, seat: Seat, i: usize, state: State) {
        let Seat { at: r, rest } = seat;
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
        // On a phone the box takes the room that is left, so its other side
        // moves instead.
        let aside = aside() / if self.geometry.w < 768 { 2 } else { 1 };
        let centre = |wide: i32| px(r.x) + aside + (px(r.width as i32) - wide) / 2;
        if let Some((text, ink)) = words {
            let x = centre(ACTION.run_advance(text) as i32);
            ACTION.draw_run(s, x.into(), words_in(seat), text, ink);
        } else if let Some(label) = chord.map(Chord::label) {
            let x = centre(caps(label.split('+')));
            let y = px(r.y) + rest + px((r.height - SET_KEY) as i32) / 2;
            draw_caps(s, (x, y), SET_KEY, PANEL, label.split('+'));
        }
        if state.focus {
            self.kit(Place::Sheet, ROOM).ring(s, r, 10);
        }
    }
}
