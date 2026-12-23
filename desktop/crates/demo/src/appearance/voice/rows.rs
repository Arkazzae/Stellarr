//! Where the parts of a pane stand, one under another as the web's boxes
//! are. A line of text there is seldom a whole number of pixels high, so
//! the column counts in hundredths and rounds each part where it is put.
use super::*;
use crate::appearance::rows::Seat;
use crate::controls::{Button, Place, Screen, native_height};
use stellarr_ui::text::{Face, LineBox};

/// The line heights, in hundredths of a pixel: a row's name and a
/// section's, the sentence under it, `.pf-count` and `.ladder-note`.
pub(super) const TITLE: u32 = 2240;
const DETAIL: u32 = 1885;
pub(super) const COUNT: u32 = 1920;
const NOTE: u32 = 1740;

pub(super) fn px(hundredths: i32) -> i32 {
    (hundredths + 50).div_euclid(100)
}

/// What a line of that height takes, in hundredths: Chrome cuts it to 64ths
/// of a pixel, which a column of them adds up.
pub(super) const fn laid(line: u32) -> i32 {
    ((line * 64 / 100 * 100 + 32) / 64) as i32
}

pub(super) struct Column {
    pub left: i32,
    pub room: u32,
    /// Where the next part goes, in hundredths of a pixel.
    pub y: i32,
    pub screen: Screen,
    /// The next row has no rule over it.
    first: bool,
    group: Option<usize>,
    pub items: Vec<Item>,
    pub decor: Vec<Decor>,
}
impl Column {
    pub fn new(left: i32, room: u32, y: i32, screen: Screen) -> Self {
        Self {
            left,
            room,
            y,
            screen,
            first: true,
            group: None,
            items: vec![],
            decor: vec![],
        }
    }
    pub fn phone(&self) -> bool {
        self.screen.phone()
    }
    pub fn end(&self) -> i32 {
        self.left + self.room as i32
    }
    /// What a line of one pixel takes, see [Screen::edge].
    pub fn edge(&self) -> i32 {
        self.screen.edge * 100 / 64
    }
    pub fn item(&mut self, seat: impl Into<Seat>, target: Target, label: &'static str) {
        let Seat { at: rect, rest } = seat.into();
        self.items.push(Item {
            rect,
            rest,
            target,
            scrolling: true,
            label,
            icon: "",
        });
    }
    /// Text wrapped to the column, each line `line` hundredths high.
    pub fn text(&mut self, text: &str, face: Face, line: u32, color: Color) {
        if text.is_empty() {
            return;
        }
        for row in face.wrap(text, self.room) {
            self.line(self.left, self.y, row, face, line, color);
            self.y += laid(line);
        }
    }
    /// As [Self::text], but a word wider than the column runs on past its
    /// end: the web cuts one only in a paragraph.
    pub fn words(&mut self, text: &str, face: Face, line: u32, color: Color) {
        let room = self.room;
        for row in face.wrap_words(text, room) {
            self.room = room.max(face.fit(row));
            self.line(self.left, self.y, row, face, line, color);
            self.y += laid(line);
        }
        self.room = room;
    }
    /// One line whose box begins at `y`, in hundredths, cut at the column's
    /// end.
    pub fn line(&mut self, x: i32, y: i32, text: &str, face: Face, line: u32, color: Color) {
        let y = LineBox::below(face.size(), line, px(y), y - 100 * px(y));
        let text = text.to_owned().into();
        self.decor
            .push(Decor::Text(x, y, self.end(), text, face, color));
    }
    /// `.sc-h`.
    pub fn heading(&mut self, text: &str) {
        let lead = if self.phone() { 2 } else { 4 };
        let face = Face::new(14, 600);
        self.line(self.left + lead, self.y, text, face, TITLE, INK);
        self.y += laid(TITLE) + 800;
    }
    fn inset(&self) -> i32 {
        if self.phone() { 17 } else { 21 }
    }
    /// The lifted box of a section's rows.
    pub fn open(&mut self) {
        let r = Rect::new(self.left, px(self.y), self.room, 0);
        self.group = Some(self.decor.len());
        self.decor.push(Decor::Group(r));
        self.left += self.inset();
        self.room = self.room.saturating_sub(2 * self.inset() as u32);
        self.y += self.edge();
        self.first = true;
    }
    pub fn close(&mut self) {
        self.y += self.edge();
        self.left -= self.inset();
        self.room += 2 * self.inset() as u32;
        let end = px(self.y);
        if let Some(Decor::Group(r)) = self.group.take().and_then(|i| self.decor.get_mut(i)) {
            r.height = (end - r.y).max(0) as u32;
        }
        self.y += if self.phone() { 2400 } else { 3000 };
    }
    pub fn rule(&mut self) {
        self.decor
            .push(Decor::Rule(Rect::new(self.left, px(self.y), self.room, 1)));
        self.y += self.edge();
    }
    /// Begins a row, under a rule where there is one above it.
    pub fn begin(&mut self) {
        if !std::mem::take(&mut self.first) {
            self.rule();
        }
        self.y += 1600;
    }
    pub fn finish(&mut self) {
        self.y += 1600;
    }
    /// `.frm-lab`: the row's name and its sentence.
    pub fn label(&mut self, title: &str, detail: &str) {
        self.words(title, Face::new(14, 500), TITLE, INK);
        if !detail.is_empty() {
            self.y += 400;
            self.words(detail, Face::regular(13), DETAIL, DIM);
        }
    }
    /// A row whose control stands under its label.
    pub fn stacked(&mut self, title: &str, detail: &str) {
        self.begin();
        self.label(title, detail);
        self.y += 1000;
    }
    /// A row with its label beside its control, which stands under it in a
    /// narrow window.
    pub fn paired(&mut self, title: &str, detail: &str, control: impl FnOnce(&mut Self)) {
        self.begin();
        if self.screen.w <= 760 {
            self.label(title, detail);
            self.y += 1000;
            control(self);
        } else {
            // `1fr 1.25fr`, the label 9 px down to a field's text.
            let (left, room, top) = (self.left, self.room, self.y);
            self.room = room.saturating_sub(28) * 4 / 9;
            self.y += 900;
            self.label(title, detail);
            let foot = std::mem::replace(&mut self.y, top);
            let across = (room.saturating_sub(28) * 8 + 9) / 18 + 28;
            self.left += across as i32;
            self.room = room.saturating_sub(across);
            control(self);
            self.y = self.y.max(foot);
            (self.left, self.room) = (left, room);
        }
        self.finish();
    }
    /// A row with a switch at its end, and why the last change did not take.
    pub fn switch(
        &mut self,
        target: Target,
        title: &'static str,
        detail: &str,
        failed: Option<&str>,
    ) {
        self.begin();
        let (top, room, end) = (self.y, self.room, self.end());
        let gap = if self.screen.w <= 760 { 10 } else { 28 };
        self.room = room.saturating_sub(SWITCH.0 + gap);
        self.label(title, detail);
        if let Some(why) = failed {
            self.y += 400;
            self.text(why, Face::regular(13), DETAIL, RED);
        }
        self.room = room;
        let tall = (self.y - top).max(100 * SWITCH.1 as i32);
        let y = px(top + (tall - 100 * SWITCH.1 as i32) / 2);
        let (w, h) = SWITCH;
        self.item(Rect::new(end - w as i32, y - 9, w, h + 18), target, title);
        self.y = top + tall + 1600;
    }
    /// `.vad-row`: a slider and its reading, which keeps at least `least`
    /// pixels so that the track does not move under the hand.
    pub fn slider(&mut self, knob: Knob, label: &'static str, reading: &str, least: u32) {
        let face = Face::regular(13).tabular();
        let words = face.width(reading);
        let (line, tall) = if self.screen.large() {
            (4400, 44)
        } else {
            (laid(2080), 20)
        };
        let r = Rect::new(
            self.left,
            px(self.y + (line - 100 * tall) / 2),
            self.room.saturating_sub(12 + words.max(least)),
            tall as u32,
        );
        self.item(r, Target::Voice(knob), label);
        let y = self.y + (line - laid(2080)) / 2;
        self.line(self.end() - words as i32, y, reading, face, 2080, BODY);
        self.y += line;
    }
    /// `.ladder`: a pill of choices that wraps where they no longer fit in a
    /// row, and what the chosen one means.
    pub fn ladder(&mut self, rungs: &[(Knob, &'static str)], hint: &str) {
        let inner = self.room.saturating_sub(6);
        // `minmax(10ch, 1fr)`.
        let least = Face::regular(12).width("0000000000").max(1);
        let count = rungs.len() as u32;
        let columns = (inner / least).clamp(1, count.max(1));
        let tall = if self.screen.touch { 4400 } else { 2720 };
        let rows = count.div_ceil(columns) as i32;
        let top = px(self.y);
        let foot = px(self.y + rows * tall + 600);
        let track = Rect::new(self.left, top, self.room, (foot - top) as u32);
        self.decor.push(Decor::Voice(track, Part::Track));
        let across = |i: u32| self.left + 3 + (inner * i / columns) as i32;
        let down = |i: i32| px(self.y + 300 + i * tall);
        let cells: Vec<_> = (0..count)
            .map(|i| {
                let (row, x) = ((i / columns) as i32, i % columns);
                Rect::new(
                    across(x),
                    down(row),
                    (across(x + 1) - across(x)) as u32,
                    (down(row + 1) - down(row)) as u32,
                )
            })
            .collect();
        for (r, &(knob, label)) in cells.into_iter().zip(rungs) {
            self.item(r, Target::Voice(knob), label);
        }
        self.y += rows * tall + 600;
        self.note(hint);
    }
    pub fn note(&mut self, hint: &str) {
        self.y += 1000;
        self.text(hint, Face::regular(12), NOTE, DIM);
    }
    /// A list's closed field.
    pub fn select(&mut self, knob: Knob, label: &'static str) {
        let tall = native_height(self.screen.large(), self.screen.edge) * 100 / 64;
        let (top, foot) = (px(self.y), px(self.y + tall));
        let r = Rect::new(self.left, top, self.room, (foot - top) as u32);
        self.item(r, Target::Voice(knob), label);
        self.y += tall;
    }
    /// How tall a button is.
    pub fn high(&self, button: &Button) -> u32 {
        self.screen.button(Place::Sheet.height(button))
    }
    /// A button as wide as its words, at the column's start.
    pub fn button(&mut self, knob: Knob, button: &Button<'static>) {
        let wide = Place::Sheet.width(button).min(self.room);
        let high = self.high(button);
        let seat = Seat::new(self.left, self.y * 16 / 25, (wide, high));
        self.item(seat, Target::Voice(knob), button.label);
        self.y += 100 * high as i32;
    }
}

impl ChatScene {
    pub(in crate::appearance) fn voice_pane(&self, p: &mut Pane) {
        let Some(v) = &self.voice else {
            self.account_missing(p);
            return;
        };
        let window = self.geometry.w;
        let top = p.fine() * 100 / 64;
        // Beside the settings where there is room, before them otherwise.
        let beside = window > 1000;
        let width = if beside {
            p.width.saturating_sub(CHECKS + 20)
        } else {
            p.width
        };
        let over = if beside { top + 3000 } else { top };
        let x = if beside { p.x + width as i32 + 20 } else { p.x };
        let shown = v.checks();
        let checks = self.checks_panel(&shown, x, if beside { CHECKS } else { p.width }, over);
        let under = if beside { top } else { checks.y + 5000 };
        let mut c = Column::new(p.x, width, under, self.screen());
        self.your_voice(v, &shown, &mut c);
        self.what_you_hear(v, &mut c);
        self.voice_foot(&mut c);
        let end = c.y;
        p.items.append(&mut c.items);
        p.decor.append(&mut c.decor);
        // After the settings for the keyboard, as in the web's document.
        let (items, decor) = (p.items.len(), p.decor.len());
        p.items.extend(checks.items);
        p.decor.extend(checks.decor);
        if beside {
            p.pinned = Some(super::super::pane::Pinned {
                items: items..p.items.len(),
                decor: decor..p.decor.len(),
                top: px(over),
                room: (px(end) - px(checks.y)).max(0),
            });
        }
        p.set_fine(end.max(checks.y) * 16 / 25);
    }
    fn your_voice(&self, v: &Controller, shown: &Shown, c: &mut Column) {
        c.heading(web!("voice.yourVoice"));
        c.open();
        c.stacked(web!("voice.device"), web!("voice.deviceImmediateDetail"));
        c.select(
            Knob::Device(DeviceKind::Microphone),
            web!("voice.microphone"),
        );
        // The system's default is a rule, not a microphone: while the check
        // is open it has picked one, and that is what surprises people.
        if v.chosen_device(DeviceKind::Microphone).is_none()
            && matches!(shown.microphone, Check::On(_))
            && let Some(name) = v.system_device(DeviceKind::Microphone)
        {
            c.y += 400;
            let text = tr_fmt!("Teraz to: {}", "Currently: {}", "Derzeit: {}", name);
            c.text(&text, Face::regular(12), COUNT, DIM);
        }
        c.finish();
        c.stacked(web!("voice.inputMode"), "");
        let talk = v.push_to_talk();
        c.ladder(
            &[
                (Knob::Talk(false), web!("voice.inputMode.voiceActivity")),
                (Knob::Talk(true), web!("voice.inputMode.pushToTalk")),
            ],
            rung_hint(v, Knob::Talk(talk)),
        );
        c.finish();
        if talk {
            self.talk_key(v, c);
        }
        for (dial, title, detail) in [
            (
                Dial::Sensitivity,
                web!("voice.speechSensitivity"),
                web!("voice.speechSensitivityDetail"),
            ),
            (
                Dial::Gain,
                web!("voice.inputGain"),
                web!("voice.inputGainDetail"),
            ),
        ] {
            c.stacked(title, detail);
            let knob = Knob::Dial(dial);
            c.slider(knob, title, &reading(v, knob), 44);
            c.finish();
        }
        if !talk {
            c.switch(
                Target::Voice(Knob::Switch(Switch::Gate)),
                web!("voice.inputGate"),
                web!("voice.inputGateDetail"),
                None,
            );
        }
        c.stacked(web!("voice.noiseReduction"), "");
        c.ladder(
            &[0, 1, 2, 3, 4].map(|i| (Knob::Noise(i), noise_label(i))),
            noise_hint(v.choice(4)),
        );
        c.finish();
        for (switch, title, detail) in [
            (
                Switch::Echo,
                web!("voice.echoCancellation"),
                web!("voice.echoCancellationDetail"),
            ),
            (
                Switch::Leveller,
                web!("voice.autoGain"),
                web!("voice.autoGainDetail"),
            ),
        ] {
            c.switch(Target::Voice(Knob::Switch(switch)), title, detail, None);
        }
        self.voice_quality(v, c);
        c.close();
    }
    /// The talk key, recorded here as among the shortcuts.
    fn talk_key(&self, v: &Controller, c: &mut Column) {
        let state = &self.appearance.voice;
        c.stacked(web!("voice.talkKey"), web!("voice.talkKeyDetail"));
        let clear = keys::clear_button();
        let least = Place::Sheet.width(&clear).max(70);
        let tall = if c.screen.large() { 44 } else { 38 };
        let wide = if c.phone() {
            c.room.saturating_sub(8 + least)
        } else {
            keys::record_width(v.keys.talk())
        };
        let x = c.end() - (wide + 8 + least) as i32;
        let record = Seat::new(x, c.y * 16 / 25, (wide, tall));
        let knob = Target::Voice(Knob::Record(TALK));
        c.item(record, knob, web!("voice.talkKey"));
        let high = c.high(&clear);
        let y = c.y + 50 * (tall as i32 - high as i32);
        let unbind = Seat::new(c.end() - least as i32, y * 16 / 25, (least, high));
        c.item(unbind, Target::Voice(Knob::Unbind(TALK)), clear.label);
        c.y += 100 * tall as i32;
        if let Some(why) = state.key_trouble(Some(TALK)) {
            c.text(why, Face::regular(13), 1820, RED);
        }
        if let Some(what) = outside::writes(v) {
            c.y += 1000;
            c.text(what, Face::regular(13), DETAIL, BODY);
        }
        c.finish();
        // Push to talk without a key sends nothing at all.
        if v.keys.talk().is_none() && state.recording != Some(TALK) {
            c.rule();
            c.y += 1200;
            let text = web!("voice.talkKeyMissing");
            c.text(text, Face::regular(13), 1950, RED);
            c.first = true;
        }
    }
    /// The bitrate on a slider of five stops, or left to the connection.
    fn voice_quality(&self, v: &Controller, c: &mut Column) {
        let title = web!("voice.audioQuality");
        c.stacked(title, web!("voice.audioQualityNote"));
        let auto = web!("voice.profile.auto");
        let (left, y) = (c.left, c.y + (2600 - 2080) / 2);
        c.line(left, y, auto, Face::regular(13), 2080, BODY);
        let r = Rect::new(left, px(c.y) - 9, c.room, SWITCH.1 + 18);
        c.item(r, Target::Voice(Knob::Auto), auto);
        c.y += 2600 + 1200;
        let track = c.room.saturating_sub(116) as i32;
        c.slider(Knob::Quality, title, &reading(v, Knob::Quality), 104);
        // The bitrates, each where the thumb stops.
        let face = Face::new(11, 400).tabular();
        for (i, rate) in ["32", "64", "96", "128", "256"].into_iter().enumerate() {
            let middle = left + 9 + (track - 18) * i as i32 / 4;
            let x = middle - face.width(rate) as i32 / 2;
            c.line(x, c.y - 600, rate, face, 1760, DIM);
        }
        c.y += 800;
        c.note(opus_hint(v.choice(3)));
        c.finish();
    }
    fn what_you_hear(&self, v: &Controller, c: &mut Column) {
        c.heading(web!("voice.whatYouHear"));
        c.open();
        let title = web!("voice.outputDevice");
        c.stacked(title, web!("voice.outputDeviceDetail"));
        c.select(Knob::Device(DeviceKind::Speaker), title);
        c.finish();
        let title = web!("voice.playbackVolume");
        c.stacked(title, web!("voice.playbackVolumeDetail"));
        let volume = Knob::Dial(Dial::Volume);
        c.slider(volume, title, &reading(v, volume), 44);
        c.finish();
        c.stacked(
            web!("voice.playbackProfile"),
            web!("voice.playbackProfileDetail"),
        );
        let profile = v.choice(9);
        c.ladder(
            &[
                (Knob::Profile(0), web!("voice.playbackProfile.off")),
                (Knob::Profile(1), web!("voice.playbackProfile.natural")),
                (Knob::Profile(2), web!("voice.playbackProfile.studio")),
                (Knob::Profile(3), web!("voice.playbackProfile.broadcast")),
                (Knob::Profile(4), web!("voice.playbackProfile.custom")),
            ],
            rung_hint(v, Knob::Profile(profile)),
        );
        c.finish();
        if profile == 4 {
            self.equaliser(v, c);
        }
        c.close();
    }
    /// The four bands, two in a row, and the compression under them.
    fn equaliser(&self, v: &Controller, c: &mut Column) {
        c.stacked(web!("voice.eq.title"), web!("voice.eq.detail"));
        let bands = [
            (
                Dial::Warmth,
                web!("voice.eq.warmth"),
                web!("voice.eq.warmthHint"),
            ),
            (Dial::Mud, web!("voice.eq.mud"), web!("voice.eq.mudHint")),
            (
                Dial::Presence,
                web!("voice.eq.presence"),
                web!("voice.eq.presenceHint"),
            ),
            (Dial::Air, web!("voice.eq.air"), web!("voice.eq.airHint")),
            (
                Dial::Compression,
                web!("voice.eq.compression"),
                web!("voice.eq.compressionHint"),
            ),
        ];
        let (left, room, phone) = (c.left, c.room, c.phone());
        let half = room.saturating_sub(24) / 2;
        let mut foot = c.y;
        let mut top = c.y;
        for (i, (dial, title, hint)) in bands.into_iter().enumerate() {
            let knob = Knob::Dial(dial);
            let right = !phone && i % 2 == 1;
            if !right {
                top = foot;
            }
            c.y = top;
            if !phone && i < 4 {
                c.left = if right { c.end() - half as i32 } else { left };
                c.room = half;
            }
            if i >= if phone { 1 } else { 2 } {
                c.rule();
                c.y += 1500;
            } else {
                c.y += 300;
            }
            let held = self.appearance.focus == Some(Target::Voice(knob));
            let ink = if held { LILAC } else { INK };
            c.text(title, Face::new(14, 550), TITLE, ink);
            c.y += 200;
            let small = Face::regular(12);
            if phone {
                c.text(hint, small, 1620, DIM);
            } else {
                c.line(c.left, c.y, hint, small, 1620, DIM);
                c.y += 1620;
            }
            c.y += 1000;
            c.slider(knob, title, &reading(v, knob), 44);
            c.y += 1500;
            foot = foot.max(c.y);
            (c.left, c.room) = (left, room);
        }
        c.y = foot;
        c.finish();
    }
    /// Where the settings are kept, and the way back to the defaults, asked
    /// about in the same place.
    fn voice_foot(&self, c: &mut Column) {
        c.y -= 1200;
        c.left += 4;
        c.room = c.room.saturating_sub(8);
        let (note, knobs): (_, &[Knob]) = if self.appearance.voice.asking {
            (
                web!("voice.resetSettingsDetail"),
                &[Knob::Keep, Knob::Restore],
            )
        } else {
            (web!("voice.settingsNote"), &[Knob::Reset])
        };
        let buttons: Vec<_> = knobs
            .iter()
            .filter_map(|&k| Some((k, foot_button(k)?)))
            .collect();
        let widths = buttons.iter().map(|(_, b)| Place::Sheet.width(b));
        let wide = widths.sum::<u32>() + 8 * (buttons.len() as u32 - 1);
        let face = Face::regular(13);
        let high = c.screen.button(32);
        let row = 100 * high as i32;
        let end = if c.phone() {
            c.text(note, face, DETAIL, DIM);
            c.y += 800;
            c.y + row
        } else {
            let (top, room) = (c.y, c.room);
            c.room = room.saturating_sub(16 + wide);
            let words = face.line_count(note, c.room) as i32 * laid(DETAIL);
            let tall = words.max(row);
            c.y = top + (tall - words) / 2;
            c.text(note, face, DETAIL, DIM);
            c.room = room;
            c.y = top + (tall - row) / 2;
            top + tall
        };
        let mut x = if c.phone() {
            c.left
        } else {
            c.end() - wide as i32
        };
        let y = px(c.y);
        for (knob, button) in buttons {
            let w = Place::Sheet.width(&button);
            c.item(Rect::new(x, y, w, high), Target::Voice(knob), button.label);
            x += w as i32 + 8;
        }
        c.y = end;
    }
}
