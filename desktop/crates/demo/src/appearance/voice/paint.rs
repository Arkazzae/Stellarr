//! The panes' parts painted: the shared controls where there is one, and
//! what only these panes have beside them.
use super::checks::{ACTION, check_button};
use super::*;
use crate::controls::{Button, Place, State};
use crate::shell::video;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Curve, FAST, Pose, STANDARD, Timing};
use stellarr_ui::paint::Fit;
use stellarr_ui::text::{Face, LineBox, centred, centred_in, mono};

/// What a pane draws that is not a control.
pub(in crate::appearance) enum Part {
    /// The box of a ladder, which is square where a pill is round.
    Track,
    Meter,
    Preview,
    Notice,
    Tile(&'static str),
}

/// The width of a key's cap, `.kc`.
fn cap(key: &str) -> u32 {
    (mono::width(key, 12) + 18).max(28)
}
/// The width of a shortcut's keys, 4 px apart.
pub(super) fn caps(label: &str) -> u32 {
    let wide: u32 = label.split('+').map(|key| cap(key) + 4).sum();
    wide.saturating_sub(4)
}
fn middle(r: Rect, w: u32, h: u32) -> (i32, i32) {
    (
        r.x + (r.width as i32 - w as i32) / 2,
        r.y + (r.height as i32 - h as i32) / 2,
    )
}

impl ChatScene {
    pub(in crate::appearance) fn paint_voice_part(&self, s: &mut Surface, r: Rect, part: &Part) {
        let tones = &self.appearance.tones;
        match part {
            Part::Track => {
                s.rounded(r, 10, FIELD);
                s.border(r, 10, 1, tones.line_subtle);
            }
            Part::Meter => self.paint_meter(s, r),
            Part::Preview => self.paint_preview(s, r),
            Part::Notice => {
                s.rounded(r, 10, tones.danger_soft);
                s.border(r, 10, 1, tones.danger_line);
            }
            Part::Tile(name) => {
                s.rounded(r, 6, ROOM);
                let (x, y) = middle(r, 17, 17);
                icon(s, name, x, y, 17, RED);
            }
        }
    }
    /// The level, in the accent while the call would send it, and the
    /// loudest moment ahead of it.
    fn paint_meter(&self, s: &mut Surface, r: Rect) {
        let radius = r.height / 2;
        s.rounded(r, radius, FIELD);
        let heard = match self.voice.as_ref().map(|v| v.checks().microphone) {
            Some(Check::On(reading)) => reading,
            _ => Reading::default(),
        };
        let wide = r.width as f32;
        let level = heard.level.clamp(0., 1.) * wide;
        let level = s.ease("meter", 0, level, Timing::new(90, Curve::Linear));
        let (fill, mark) = if heard.speaking {
            (BRAND, LILAC)
        } else {
            (self.appearance.tones.line_strong, DIM)
        };
        let fill = s.ease("meter fill", 0, fill, FAST);
        s.with_clip(r, |s| {
            let filled = level.round() as u32;
            if filled > 0 {
                s.rounded(Rect::new(r.x, r.y, filled, r.height), radius, fill);
            }
            if heard.peak > 0. {
                let peak = heard.peak.clamp(0., 1.) * wide;
                let peak = s.ease("meter peak", 0, peak, Timing::new(120, STANDARD));
                let x = r.x + peak.round() as i32 - 2;
                s.rounded(Rect::new(x, r.y, 2, r.height), 1, mark);
            }
        });
    }
    fn paint_preview(&self, s: &mut Surface, r: Rect) {
        s.rounded(r, 10, FIELD);
        let camera = self.voice.as_ref().map(|v| v.checks().camera);
        if let Some(Check::On(Some(picture))) = &camera {
            let inside = Rect::new(
                r.x + 1,
                r.y + 1,
                r.width.saturating_sub(2),
                r.height.saturating_sub(2),
            );
            video(s, inside, picture, Fit::Cover, 9);
        } else {
            let text = if camera.is_some_and(|c| c.running()) {
                web!("voice.openCamera")
            } else {
                web!("voice.previewOff")
            };
            let face = Face::regular(12);
            // The icon, 6 px and a line of 19.2.
            let (x, y) = middle(r, 24, 49);
            icon(s, "camera", x, y, 24, BODY);
            let (x, _) = middle(r, face.width(text), 0);
            face.draw(s, x, y + 30 + centred_in(12, 1920, 19), text, DIM);
        }
        s.border(r, 10, 1, self.appearance.tones.line_subtle);
    }
    pub(in crate::appearance) fn paint_voice_item(
        &self,
        s: &mut Surface,
        item: &Item,
        state: State,
    ) -> bool {
        let Target::Voice(knob) = item.target else {
            return false;
        };
        let Some(v) = &self.voice else { return true };
        let r = item.rect;
        let state = State {
            off: self.knob_off(knob),
            ..state
        };
        let kit = self.kit(Place::Sheet, ROOM);
        let switch = |s: &mut Surface, on| {
            let at = Rect::new(r.x + r.width as i32 - 44, r.y + 9, 44, 26);
            let state = State {
                focus: state.focus,
                ..State::default()
            };
            kit.switch(s, at, on, state);
        };
        match knob {
            Knob::Dial(_) | Knob::Quality => {
                if let Some(range) = knob.range() {
                    let held = self.appearance.voice.held == Some(knob);
                    let state = State {
                        hot: state.hot || held,
                        ..state
                    };
                    kit.slider(s, r, range, dial_value(v, knob), state);
                }
            }
            Knob::Switch(which) => switch(s, v.switched(which)),
            Knob::Auto => switch(s, v.choice(3) == 0),
            Knob::Talk(_) | Knob::Noise(_) | Knob::Profile(_) => {
                kit.cell(s, r, item.label, is_chosen(v, knob), None, state)
            }
            Knob::Device(_) | Knob::JoinSound => {
                let voice = &self.appearance.voice;
                let open = voice.list.is_open() && voice.field == Some(knob);
                let offer = self.offer(knob);
                let shown = offer.chosen.map(|i| Choice::new(&offer.rows[i].label));
                kit.select(s, r, shown.as_ref(), &offer.hint, open, state);
            }
            Knob::Record => self.paint_record(s, r, state),
            Knob::Check(kind) => {
                let shown = v.checks();
                let button = check_button(kind, &shown);
                let running = match kind {
                    DeviceKind::Microphone => matches!(shown.microphone, Check::On(_)),
                    DeviceKind::Speaker => shown.speaker.running(),
                    DeviceKind::Camera => matches!(shown.camera, Check::On(_)),
                };
                if running {
                    self.paint_running(s, r, &button, state)
                } else {
                    kit.button(s, r, &button, state)
                }
            }
            Knob::Again(_) | Knob::Reload => self.paint_answer(s, r, item.label, state),
            Knob::Unbind => kit.button(s, r, &clear_button(), state),
            Knob::Audition => kit.button(s, r, &audition_button(), state),
            Knob::Reset | Knob::Keep | Knob::Restore => {
                if let Some(button) = foot_button(knob) {
                    self.kit(Place::Sheet, PANEL).button(s, r, &button, state)
                }
            }
        }
        true
    }
    /// The talk key's box: its keys, drawn by the pane, or what it waits for.
    fn paint_record(&self, s: &mut Surface, r: Rect, state: State) {
        let tones = &self.appearance.tones;
        let recording = self.appearance.voice.recording;
        let (fill, line, ink) = match (recording, state.hot) {
            (true, _) => (SOFT, BRAND, LILAC),
            (_, true) => (OVER, tones.line_strong, INK),
            _ => (tones.surface_pop, LINE, BODY),
        };
        let fill = s.ease("record fill", 0, fill, FAST);
        let line = s.ease("record line", 0, line, FAST);
        s.rounded(r, 10, fill);
        s.border(r, 10, 1, line);
        let bound = self.voice.as_ref().is_some_and(|v| v.keys.talk().is_some());
        let words = match (recording, bound) {
            (true, _) => Some((web!("keybinds.pressShortcut"), ink)),
            (_, false) => Some((web!("keybinds.unassigned"), DIM)),
            _ => None,
        };
        if let Some((text, ink)) = words {
            let (x, _) = middle(r, ACTION.width(text), 0);
            ACTION.draw(s, x, r.y + centred(12, r.height), text, ink);
        } else {
            self.paint_talk_key(s, r);
        }
        if state.focus {
            self.kit(Place::Sheet, ROOM).ring(s, r, 10);
        }
    }
    fn paint_talk_key(&self, s: &mut Surface, r: Rect) {
        let Some(label) = (self.voice.as_ref())
            .and_then(|v| v.keys.talk())
            .map(Chord::label)
        else {
            return;
        };
        let (mut x, y) = middle(r, caps(&label), 24);
        for key in label.split('+') {
            let r = Rect::new(x, y, cap(key), 24);
            s.rounded(r, 6, ROOM);
            s.border(r, 6, 1, LINE);
            let (at, _) = middle(r, mono::width(key, 12), 0);
            mono::draw(s, at, LineBox::centred(12, r.y, r.height), key, 12, BODY);
            x += r.width as i32 + 4;
        }
    }
    /// `.test-toggle.on`: while a check runs its button is the only thing
    /// that holds the device open, and looks like a state.
    fn paint_running(&self, s: &mut Surface, r: Rect, button: &Button, state: State) {
        let tones = &self.appearance.tones;
        let sink = if state.hot && state.down { 2 } else { 0 };
        let face = Rect::new(r.x, r.y + sink, r.width, r.height);
        if sink == 0 {
            let under = Rect::new(r.x, r.y + 2, r.width, r.height);
            s.rounded(under, 8, tones.neutral_edge);
        }
        s.rounded(face, 8, SOFT);
        s.border(face, 8, 1, tones.accent_quiet);
        let font = Face::new(13, 550);
        let (x, y) = middle(face, 15 + 7 + font.width(button.label), 15);
        icon(s, "pause", x, y, 15, LILAC);
        let y = face.y + centred(13, face.height);
        let end = face.x + face.width as i32 - 8;
        view::label_face(s, x + 22, y, end, button.label, font, LILAC);
        if state.focus {
            self.kit(Place::Sheet, ROOM).ring(s, face, 8);
        }
    }
    /// `.error-notice-action.primary`.
    fn paint_answer(&self, s: &mut Surface, r: Rect, label: &str, state: State) {
        let tones = &self.appearance.tones;
        let sunk = state.hot && state.down;
        let (fill, line) = match (sunk, state.hot) {
            (true, _) => (ROOM, tones.line_strong),
            (_, true) => (OVER, tones.line_strong),
            _ => (ROOM, tones.danger_line),
        };
        let id = (r.x, r.y);
        let fill = s.ease("answer fill", id, fill, FAST);
        let line = s.ease("answer line", id, line, FAST);
        let face = Rect::new(r.x, r.y + if sunk { 2 } else { 0 }, r.width, r.height);
        if !sunk {
            let under = Rect::new(r.x, r.y + 2, r.width, r.height);
            s.rounded(under, 6, tones.neutral_edge);
        }
        s.rounded(face, 6, fill);
        s.border(face, 6, 1, line);
        let (x, _) = middle(face, ACTION.width(label), 0);
        let end = face.x + face.width as i32 - 4;
        view::label_face(
            s,
            x.max(face.x + 4),
            face.y + centred(12, face.height),
            end,
            label,
            ACTION,
            INK,
        );
        if state.focus {
            self.kit(Place::Sheet, ROOM).ring(s, face, 6);
        }
    }
    /// What lies over the pane: a field's open list, or what the choice
    /// under the pointer would mean.
    pub(in crate::appearance) fn draw_voice_layers(&self, s: &mut Surface, l: &Layout) {
        let voice = &self.appearance.voice;
        let window = (self.geometry.w, self.geometry.h);
        let find = |knob| l.items.iter().find(|i| i.target == Target::Voice(knob));
        if let Some(item) = voice.field.filter(|_| voice.list.is_open()).and_then(find) {
            let offer = voice.field.map(|knob| self.offer(knob)).unwrap_or_default();
            let choices = offer.choices();
            let at = Spot {
                field: item.rect,
                choices: &choices,
                chosen: offer.chosen,
                window,
                pointer: self.pointer,
            };
            self.kit(Place::Sheet, ROOM).list(s, &voice.list, &at);
            return;
        }
        let Some((x, y)) = self.pointer.filter(|_| self.appearance.pressed.is_none()) else {
            return;
        };
        let under = |i: &&Item| i.rect.contains(x, y) && l.clip(i).contains(x, y);
        let Some(item) = l.items.iter().find(under) else {
            return;
        };
        let Target::Voice(knob @ (Knob::Talk(_) | Knob::Noise(_) | Knob::Profile(_))) = item.target
        else {
            return;
        };
        // As long as a browser's own takes.
        let shown = s.ease_in("rung", (item.rect.x, item.rect.y), 0., 1., FAST.after(500));
        if shown > 0. {
            let all = Rect::new(0, 0, window.0, window.1);
            s.group(Pose::faded(shown), all, |s| {
                self.kit(Place::Sheet, ROOM)
                    .tip(s, item.rect, rung_hint(knob), window)
            });
        }
    }
}
