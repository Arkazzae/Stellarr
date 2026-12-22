//! The panes' parts painted: the shared controls where there is one, and
//! what only these panes have beside them. The shortcuts' are in `keys.rs`.
use super::checks::{ACTION, check_button};
use super::rows::{COUNT, laid, px};
use super::*;
use crate::appearance::rows::Seat;
use crate::controls::{Button, Place, State};
use crate::shell::video;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, Curve, FAST, Pose, STANDARD, Timing};
use stellarr_ui::paint::Fit;
use stellarr_ui::text::{Face, LineBox};

/// What a pane draws that is not a control.
pub(in crate::appearance) enum Part {
    /// The box of a ladder, which is square where a pill is round.
    Track,
    Meter,
    Preview,
    Notice,
    Tile(&'static str),
    /// Keys of a keyboard, and how far under their whole pixel they begin,
    /// in 64ths.
    Keys(keys::Keys, i32),
}

const IDLE: Face = Face::regular(12);
/// `.camera-empty`: where the icon and each line of `text` stand in the
/// camera's frame, 6 px between them. Words too long for one line fill the
/// frame from its edge, and the icon gives up what they need.
pub(super) fn idle(r: Rect, text: &str) -> (Rect, Vec<(i32, LineBox, &str)>) {
    let room = r.width.saturating_sub(2);
    let lines: Vec<_> = IDLE.wrap(text, room).collect();
    // In hundredths of a pixel.
    let inside = 100 * (r.height as i32 - 2);
    let words = 600 + lines.len() as i32 * laid(COUNT);
    let size = (inside - words).clamp(0, 2400);
    let top = 100 + (inside - words - size) / 2;
    let wide = px(size) as u32;
    let (x, _) = middle(r, wide, 0);
    let sign = Rect::new(x, r.y + px(top), wide, wide);
    let left = match *lines {
        [one] => middle(r, IDLE.width(one), 0).0,
        _ => r.x + 1,
    };
    let first = top + size + 600;
    let lines = (0..).zip(lines).map(|(i, words)| {
        let line = IDLE.line_below(COUNT, r.y, first + i * laid(COUNT));
        (left, line, words)
    });
    (sign, lines.collect())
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
            Part::Keys(keys, rest) => self.paint_keys(s, Seat { at: r, rest: *rest }, keys),
            Part::Preview => self.paint_preview(s, r),
            Part::Notice => {
                s.rounded(r, 10, tones.danger_soft);
                s.border(r, 10, 1, tones.danger_line);
            }
            Part::Tile(name) => {
                s.rounded(r, 6, PANEL);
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
            let (sign, lines) = idle(r, text);
            s.with_clip(r, |s| {
                icon(s, "camera", sign.x, sign.y, sign.width, BODY);
                for (x, line, words) in lines {
                    IDLE.draw(s, x, line, words, DIM);
                }
            });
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
        let press = |s: &mut Surface, button: Button| {
            let rest = item.rest;
            kit.button(s, r, &Button { rest, ..button }, state)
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
            Knob::Outside(which) => switch(s, v.works_outside(which)),
            Knob::Talk(_) | Knob::Noise(_) | Knob::Profile(_) => {
                kit.cell(s, r, item.label, is_chosen(v, knob), None, state)
            }
            Knob::Device(_) | Knob::JoinSound => {
                let offer = self.offer(knob);
                let (label, ink) = match offer.chosen {
                    Some(i) => (&offer.rows[i].label, BODY),
                    None => (&offer.hint, DIM),
                };
                let large = self.screen().large();
                let face = Face::new(if large { 16 } else { 14 }, 400);
                kit.native(s, r, (label, face, ink), 32, state);
            }
            Knob::Record(i) => {
                let rest = item.rest;
                self.paint_record(s, Seat { at: r, rest }, i, state)
            }
            Knob::Check(kind) => {
                let shown = v.checks();
                let rest = item.rest;
                let button = Button {
                    rest,
                    ..check_button(kind, &shown)
                };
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
            Knob::Unbind(_) => press(s, keys::clear_button()),
            Knob::Defaults => press(s, keys::defaults_button()),
            Knob::Audition => press(s, audition_button()),
            Knob::Permit => press(s, outside::permit_button()),
            Knob::Reset | Knob::Keep | Knob::Restore => {
                if let Some(button) = foot_button(knob) {
                    self.kit(Place::Sheet, PANEL).button(s, r, &button, state)
                }
            }
        }
        true
    }
    /// `.test-toggle.on`: while a check runs its button is the only thing
    /// that holds the device open, and looks like a state.
    fn paint_running(&self, s: &mut Surface, r: Rect, button: &Button, state: State) {
        let tones = &self.appearance.tones;
        let sink = if state.hot && state.down { 2f32 } else { 0. };
        let sink = s.ease("running sink", s.spot(r), sink, FAST).round() as i32;
        let face = Rect::new(r.x, r.y + sink, r.width, r.height);
        if sink < 2 {
            let under = Rect::new(r.x, r.y + 2, r.width, r.height);
            s.rounded(under, 8, tones.neutral_edge);
        }
        // Under the pointer it is filled as the buttons beside it.
        let ink = self.appearance.colors[4];
        let fill = if state.hot {
            crate::shell::fade(ink, 33)
        } else {
            SOFT
        };
        let fill = s.ease("running", s.spot(r), fill, FAST);
        s.rounded(face, 8, fill);
        s.border(face, 8, 1, tones.accent_quiet);
        let font = Face::new(13, 550);
        let (x, y) = middle(face, 15 + 7 + font.width(button.label), 15);
        icon(s, "pause", x, y, 15, LILAC);
        let y = LineBox::centred(13, face.y, face.height);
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
            (true, _) => (PANEL, tones.line_strong),
            (_, true) => (OVER, tones.line_strong),
            _ => (PANEL, tones.danger_line),
        };
        let id = s.spot(r);
        let tint = FAST.calm(Calm::None);
        let fill = s.ease("answer fill", id, fill, tint);
        let line = s.ease("answer line", id, line, tint);
        let press = Timing::new(100, STANDARD).calm(Calm::None);
        let sink = s.ease("answer sink", id, if sunk { 2f32 } else { 0. }, press);
        let sink = sink.round() as i32;
        let face = Rect::new(r.x, r.y + sink, r.width, r.height);
        if sink < 2 {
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
            LineBox::centred(12, face.y, face.height),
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
                screen: self.screen(),
                pointer: self.pointer,
            };
            self.kit(Place::Sheet, ROOM).list(s, &voice.list, &at);
            return;
        }
        let pointer = self.pointer.filter(|_| self.appearance.pressed.is_none());
        let Some(item) = pointer.and_then(|at| l.under(at)) else {
            return;
        };
        let (Target::Voice(knob @ (Knob::Talk(_) | Knob::Noise(_) | Knob::Profile(_))), Some(v)) =
            (item.target, &self.voice)
        else {
            return;
        };
        // As long as a browser's own takes.
        let shown = s.ease_in("rung", (item.rect.x, item.rect.y), 0., 1., FAST.after(500));
        if shown > 0. {
            let all = Rect::new(0, 0, window.0, window.1);
            s.group(Pose::faded(shown), all, |s| {
                self.kit(Place::Sheet, ROOM)
                    .tip(s, item.rect, rung_hint(v, knob), window)
            });
        }
    }
}
