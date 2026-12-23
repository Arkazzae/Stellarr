//! The panes for assistive technology: what each control is, what it holds,
//! and what a check or the list of sounds says as it changes.
use super::*;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Live, Node, Role, Toggled};
use stellarr_client::voice::keys::Chord;

pub(in crate::appearance) fn role(knob: Knob) -> Role {
    match knob {
        Knob::Device(_) | Knob::JoinSound => Role::ComboBox,
        Knob::Talk(_) | Knob::Noise(_) | Knob::Profile(_) => Role::RadioButton,
        Knob::Dial(_) | Knob::Quality => Role::Slider,
        Knob::Switch(_) | Knob::Auto | Knob::Outside(_) => Role::Switch,
        _ => Role::Button,
    }
}

impl ChatScene {
    pub(in crate::appearance) fn accessible_knob(&self, node: &mut Node, knob: Knob) {
        if self.knob_off(knob) {
            node.set_disabled();
        }
        let named = |form, i| language::filled(form, &[("action", keys::action(i).0)]);
        match knob {
            Knob::Record(i) => {
                let recording = self.appearance.voice.recording == Some(i);
                let form = if recording {
                    web_form!("keybinds.cancelRecording")
                } else {
                    web_form!("keybinds.change")
                };
                node.set_label(named(form, i));
                node.set_toggled(Toggled::from(recording));
            }
            Knob::Unbind(i) => node.set_label(named(web_form!("keybinds.clearOne"), i)),
            _ => {}
        }
        if knob.list() {
            let voice = &self.appearance.voice;
            let offer = self.offer(knob);
            let open = voice.list.is_open() && voice.field == Some(knob);
            // The arrows move through the open list; its row is the value.
            let row = if open {
                Some(voice.list.lit())
            } else {
                offer.chosen
            };
            let value = row.and_then(|i| offer.rows.get(i));
            let value = value.map_or(offer.hint.as_str(), |row| &row.label);
            node.set_value(value);
            node.set_expanded(open);
        }
        let Some(v) = &self.voice else { return };
        match knob {
            Knob::Switch(which) => node.set_toggled(Toggled::from(v.switched(which))),
            Knob::Auto => node.set_toggled(Toggled::from(v.choice(3) == 0)),
            Knob::Outside(which) => {
                node.set_toggled(Toggled::from(v.works_outside(which)));
                node.set_description(outside::detail(which));
            }
            Knob::Record(i) => {
                let key = v.keys.0[i].as_ref().map(Chord::label);
                node.set_description(key.unwrap_or_else(|| web!("keybinds.unassigned").into()));
            }
            _ if knob.rung() => {
                node.set_toggled(Toggled::from(is_chosen(v, knob)));
                node.set_description(rung_hint(v, knob));
            }
            _ => {}
        }
        if let Some(range) = knob.range() {
            node.set_numeric_value(f64::from(dial_value(v, knob)));
            node.set_min_numeric_value(f64::from(range.min));
            node.set_max_numeric_value(f64::from(range.max));
            node.set_numeric_value_step(f64::from(range.step));
            node.set_value(match knob {
                Knob::Quality => quality_said(v.choice(3)),
                _ => reading(v, knob),
            });
        }
    }
    /// What a check says now, or the list of sounds.
    pub(in crate::appearance) fn accessible_voice_status(&self, tree: &mut Snapshot, l: &Layout) {
        let voice = &self.appearance.voice;
        let trouble = voice.trouble.as_ref().map(|(_, why)| why.as_ref());
        let (text, live) = match self.appearance.page {
            Page::Voice | Page::Shortcuts if trouble.is_some() => {
                (trouble.unwrap_or_default(), Live::Assertive)
            }
            Page::Shortcuts if self.voice.as_ref().is_some_and(|v| v.was_outside_refused()) => {
                (outside::refused(), Live::Assertive)
            }
            Page::Voice => {
                let shown = self.voice.as_ref().map(|v| (v.checks(), v.push_to_talk()));
                if let Some(why) = self.check_trouble() {
                    (why, Live::Assertive)
                } else if let Some((shown, talk)) = shown.filter(|(s, _)| s.microphone.running()) {
                    let status = checks::microphone_status(&shown.microphone, talk);
                    (status, Live::Polite)
                } else {
                    return;
                }
            }
            Page::Sounds => (voice.sounds.status(), Live::Polite),
            _ => return,
        };
        if !text.is_empty() {
            tree.notice(l.body, text, live);
        }
        for (i, d) in l.decor.iter().enumerate() {
            let (Decor::Voice(r, Part::Meter), Some(v)) = (d, &self.voice) else {
                continue;
            };
            let Check::On(heard) = v.checks().microphone else {
                continue;
            };
            let mut node = Node::new(Role::Meter);
            node.set_label(web!("voice.microphoneLevel"));
            node.set_min_numeric_value(0.);
            node.set_max_numeric_value(100.);
            node.set_numeric_value(f64::from((100. * heard.level).round()));
            let r = Rect::new(r.x, r.y - l.lift(i), r.width, r.height);
            tree.plain(Access::Read, r, node);
        }
    }
}
