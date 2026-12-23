//! The check panel: the microphone's level, a sound for the speakers and
//! the camera's picture, each with why it could not go on. It stays in
//! view beside the settings, so the level answers while they are changed.
use super::rows::{COUNT, Column, TITLE, laid, px};
use super::*;
use crate::controls::{Button, Look};
use crate::lines::pretty;
use stellarr_client::voice::check::Trouble;
use stellarr_ui::text::Face;

/// The panel's width beside the settings.
pub(super) const CHECKS: u32 = 272;
/// Under this a notice's answer goes below its words: the web keeps it
/// beside them in this panel, where it leaves them a third of the width.
const NOTICE: u32 = 360;

/// The button that starts a check, or stops it.
pub(super) fn check_button(kind: DeviceKind, shown: &Shown) -> Button<'static> {
    let (state, [start, opening, stop], icon) = match kind {
        DeviceKind::Microphone => (
            stage(&shown.microphone),
            [
                web!("voice.checkMicrophone"),
                web!("voice.opening"),
                web!("voice.stop"),
            ],
            "mic",
        ),
        DeviceKind::Speaker => (
            stage(&shown.speaker),
            [
                web!("voice.playSound"),
                web!("voice.stopSound"),
                web!("voice.stopSound"),
            ],
            "play",
        ),
        DeviceKind::Camera => (
            stage(&shown.camera),
            [
                web!("voice.checkCamera"),
                web!("voice.openCamera"),
                web!("voice.stopPreview"),
            ],
            "camera",
        ),
    };
    let (label, icon) = match state {
        Stage::Off => (start, icon),
        Stage::Opening if kind == DeviceKind::Speaker => (opening, "pause"),
        Stage::Opening => (opening, icon),
        Stage::On => (stop, "pause"),
    };
    Button::new(Look::Plain, label).small().icon(icon, 15)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Off,
    Opening,
    On,
}
fn stage<T>(check: &Check<T>) -> Stage {
    match check {
        Check::Off | Check::Failed(_) => Stage::Off,
        Check::Opening => Stage::Opening,
        Check::On(_) => Stage::On,
    }
}
fn trouble<T>(check: &Check<T>) -> Option<Trouble> {
    match check {
        Check::Failed(why) => Some(*why),
        _ => None,
    }
}
/// The line under the microphone's button.
pub(super) fn microphone_status(check: &Check<Reading>, talk: bool) -> &'static str {
    match check {
        Check::Off | Check::Opening => web!("voice.testOff"),
        Check::On(r) if !r.speaking => web!("voice.silence"),
        Check::On(_) if talk => web!("voice.hearYouPushToTalk"),
        Check::On(_) => web!("voice.hearYou"),
        Check::Failed(_) => "",
    }
}
fn speaker_status(check: &Check<()>) -> &'static str {
    match check {
        Check::Off => web!("voice.testReady"),
        Check::Opening | Check::On(()) => web!("voice.playingOnDevice"),
        Check::Failed(_) => "",
    }
}
/// What a check that could not go on says, and its icon. Where the web
/// sends the person to the browser's settings, this names the system's.
pub(super) fn refusal(kind: DeviceKind, why: Trouble, chosen: bool) -> [&'static str; 3] {
    let (title, icon) = match kind {
        DeviceKind::Microphone => (web!("voice.microphoneNotWorking"), "micSlash"),
        DeviceKind::Speaker => (web!("voice.testSoundNotHear"), "speaker"),
        DeviceKind::Camera => (web!("voice.cameraNotWorking"), "camera"),
    };
    let message = match (kind, why) {
        (DeviceKind::Microphone, Trouble::Denied) => tr!(
            "Dostęp do mikrofonu został zablokowany. Zezwól na niego w ustawieniach systemu i spróbuj ponownie.",
            "Microphone access was blocked. Allow it in your system settings and try again.",
            "Der Mikrofonzugriff wurde blockiert. Erlaube ihn in den Systemeinstellungen und versuche es erneut."
        ),
        (DeviceKind::Microphone, Trouble::Missing) if chosen => web!("voiceClient.micGone"),
        (DeviceKind::Microphone, Trouble::Missing) => tr!(
            "Brak dostępnego mikrofonu. Podłącz go i spróbuj ponownie.",
            "No microphone is available. Plug one in and try again.",
            "Kein Mikrofon verfügbar. Schließe eines an und versuche es erneut."
        ),
        (DeviceKind::Microphone, Trouble::Failed) => web!("voiceTest.micFailed"),
        (DeviceKind::Speaker, Trouble::Denied) => tr!(
            "System nie zezwolił na użycie wybranego głośnika.",
            "The system did not allow the selected speaker.",
            "Das System hat den ausgewählten Lautsprecher nicht erlaubt."
        ),
        (DeviceKind::Speaker, Trouble::Missing) => web!("voiceTest.outputMissing"),
        (DeviceKind::Speaker, Trouble::Failed) => web!("voiceTest.outputFailed"),
        (DeviceKind::Camera, Trouble::Denied) => tr!(
            "Dostęp do kamery został zablokowany. Zezwól na niego w ustawieniach systemu.",
            "Camera access was blocked. Allow it in your system settings.",
            "Der Kamerazugriff wurde blockiert. Erlaube ihn in den Systemeinstellungen."
        ),
        (DeviceKind::Camera, Trouble::Missing) => web!("voiceTest.cameraMissing"),
        (DeviceKind::Camera, Trouble::Failed) => web!("voiceTest.cameraFailed"),
    };
    [title, message, icon]
}
/// The answer in a notice, and the line under a control.
pub(super) const ACTION: Face = Face::new(12, 550);
pub(super) const STATUS: Face = Face::regular(12);

impl Column {
    /// `ErrorNotice compact`: a tile with an icon, what is wrong and what
    /// to do, and a way to try again.
    pub fn notice(&mut self, [title, message, icon]: [&'static str; 3], again: Knob) {
        self.y += 800;
        let (left, room, top) = (self.left, self.room, self.y);
        let small = self.screen.w <= 620;
        let below = small || room < NOTICE;
        let tile: u32 = if small { 32 } else { 28 };
        let label = web!("common.tryAgain");
        let wide = ACTION.width(label) + 22;
        let high = self.screen.button(32);
        let at = self.decor.len();
        let r = Rect::new(left, px(top), room, 0);
        self.decor.push(Decor::Voice(r, Part::Notice));
        self.left = left + 21 + tile as i32;
        self.room = room.saturating_sub(32 + tile + if below { 0 } else { 10 + wide });
        let (bold, plain) = (Face::new(12, 600), STATUS);
        let message = pretty(plain, message, self.room);
        let words = bold.wrap_words(title, self.room).count() as i32 * laid(1680)
            + 200
            + message.len() as i32 * laid(1800);
        let least = if below { tile } else { tile.max(high) };
        let row = words.max(100 * least as i32);
        self.y = top + 1100 + (row - words) / 2;
        self.words(title, bold, 1680, RED);
        self.y += 200;
        for line in message {
            self.text(line, plain, 1800, INK);
        }
        let y = top + 1100 + (row - 100 * tile as i32) / 2;
        let r = Rect::new(left + 11, px(y), tile, tile);
        self.decor.push(Decor::Voice(r, Part::Tile(icon)));
        self.y = top + 1100 + row;
        let answer = if below {
            let y = px(self.y + 1000);
            self.y += 1000 + 100 * high as i32;
            Rect::new(self.left, y, wide.min(self.room), high)
        } else {
            let y = px(top + 1100 + (row - 100 * high as i32) / 2);
            Rect::new(left + (room - 11 - wide) as i32, y, wide, high)
        };
        self.item(answer, Target::Voice(again), label);
        self.y += 1100;
        (self.left, self.room) = (left, room);
        if let Some(Decor::Voice(r, _)) = self.decor.get_mut(at) {
            r.height = (px(self.y) - r.y).max(0) as u32;
        }
    }
}

impl ChatScene {
    /// The three checks from `top`: one under another, or side by side
    /// where the panel is as wide as the pane and there is room for it.
    pub(super) fn checks_panel(&self, shown: &Shown, x: i32, width: u32, top: i32) -> Column {
        let window = self.geometry.w;
        let mut c = Column::new(x, width, top, self.screen());
        c.y += c.edge();
        c.decor.push(Decor::Group(Rect::new(x, px(top), width, 0)));
        let kinds = [
            DeviceKind::Microphone,
            DeviceKind::Speaker,
            DeviceKind::Camera,
        ];
        let inner = width.saturating_sub(2);
        if (768..=1000).contains(&window) {
            let at = |i: u32| x + 1 + (inner * i / 3) as i32;
            let mut foot = c.y;
            for (i, kind) in (0..).zip(kinds) {
                let line = i32::from(i > 0);
                c.left = at(i) + line + 16;
                c.room = (at(i + 1) - at(i) - line - 32).max(0) as u32;
                c.y = top + c.edge() + 1600;
                self.check(kind, shown, &mut c);
                foot = foot.max(c.y + 1600);
            }
            let tall = (px(foot) - px(top) - 1).max(0) as u32;
            for i in 1..3 {
                let r = Rect::new(at(i), px(top) + 1, 1, tall);
                c.decor.push(Decor::Rule(r));
            }
            c.y = foot;
        } else {
            for (i, kind) in kinds.into_iter().enumerate() {
                (c.left, c.room) = (x + 1, inner);
                if i > 0 {
                    c.rule();
                }
                (c.left, c.room) = (x + 17, inner.saturating_sub(32));
                c.y += 1600;
                self.check(kind, shown, &mut c);
                c.y += 1600;
            }
        }
        c.y += c.edge();
        (c.left, c.room) = (x, width);
        if let Some(Decor::Group(r)) = c.decor.first_mut() {
            r.height = (px(c.y) - r.y).max(0) as u32;
        }
        c
    }
    fn check(&self, kind: DeviceKind, shown: &Shown, c: &mut Column) {
        let Some(v) = &self.voice else { return };
        let (title, why) = match kind {
            DeviceKind::Microphone => (web!("voice.microphone"), trouble(&shown.microphone)),
            DeviceKind::Speaker => (web!("voice.speakers"), trouble(&shown.speaker)),
            DeviceKind::Camera => (web!("voice.camera"), trouble(&shown.camera)),
        };
        let notice = why.map(|why| refusal(kind, why, v.chosen_device(kind).is_some()));
        // `tall` in hundredths of a pixel.
        let part = |c: &mut Column, tall: i32, part: Part| {
            let (top, foot) = (px(c.y), px(c.y + tall));
            let r = Rect::new(c.left, top, c.room, (foot - top) as u32);
            c.decor.push(Decor::Voice(r, part));
            c.y += tall + 1000;
        };
        c.text(title, Face::new(14, 600), TITLE, INK);
        c.y += 1000;
        match kind {
            DeviceKind::Microphone => part(c, 1000, Part::Meter),
            DeviceKind::Speaker => {}
            DeviceKind::Camera => {
                part(c, (c.room * 900 / 16) as i32, Part::Preview);
                c.select(Knob::Device(kind), title);
                c.y += 1000;
            }
        }
        c.button(Knob::Check(kind), &check_button(kind, shown));
        c.y += 1000;
        let status = match kind {
            DeviceKind::Microphone => microphone_status(&shown.microphone, v.push_to_talk()),
            DeviceKind::Speaker => speaker_status(&shown.speaker),
            // The camera's line stands whatever happens, after the notice.
            DeviceKind::Camera => "",
        };
        c.text(status, STATUS, COUNT, DIM);
        if let Some(notice) = notice {
            c.y += if kind == DeviceKind::Camera { 0 } else { 1000 };
            c.notice(notice, Knob::Again(kind));
            c.y += if kind == DeviceKind::Camera { 1000 } else { 0 };
        }
        if kind == DeviceKind::Camera {
            c.text(web!("voice.cameraPreviewDetail"), STATUS, COUNT, DIM);
        }
    }
    /// What a check that failed says, for a screen reader.
    pub(super) fn check_trouble(&self) -> Option<&'static str> {
        let v = self.voice.as_ref()?;
        let shown = v.checks();
        [
            (DeviceKind::Microphone, trouble(&shown.microphone)),
            (DeviceKind::Speaker, trouble(&shown.speaker)),
            (DeviceKind::Camera, trouble(&shown.camera)),
        ]
        .into_iter()
        .find_map(|(kind, why)| Some(refusal(kind, why?, v.chosen_device(kind).is_some())[1]))
    }
}
