//! The pane for assistive technology: what each control is, what it holds
//! and what a row says when something was done or refused.
use super::layout::{choice_name, group_name, role_name};
use super::paint::pick_name;
use super::*;
use crate::accessibility::Snapshot;
use crate::accessibility::groups::Group;
use accesskit::{Invalid, Live, Node, Role, Toggled};
use stellarr_client::chat_ops::appearance::ROLES;

pub(in crate::appearance) fn role(knob: Knob) -> Role {
    match knob {
        Knob::Contrast | Knob::Picture => Role::Switch,
        Knob::Name | Knob::Code(_) => Role::TextInput,
        Knob::Shade | Knob::Blur => Role::Slider,
        Knob::Tile(_) => Role::RadioButton,
        _ if knob.rung() => Role::RadioButton,
        _ => Role::Button,
    }
}

/// The web's named group a control stands in.
pub(in crate::appearance) fn group(knob: Knob) -> Option<Group> {
    let of = match knob {
        Knob::Tile(_) => web!("theme.theme"),
        Knob::Scheme(_) => web!("theme.brightness"),
        Knob::Accent(_) => web!("theme.accentColor"),
        Knob::Size(_) => web!("theme.textSize"),
        Knob::Density(_) => web!("theme.density"),
        Knob::Chip(i) | Knob::Code(i) => return Some((Role::Region, group_name(ROLES[i].0))),
        _ => return None,
    };
    Some((Role::RadioGroup, of))
}

impl ChatScene {
    pub(in crate::appearance) fn accessible_look(&self, node: &mut Node, knob: Knob) {
        let theme = &self.appearance.current;
        if self.look_off(knob) {
            node.set_disabled();
        }
        if matches!(role(knob), Role::RadioButton | Role::Switch) {
            node.set_toggled(Toggled::from(self.look_on(knob)));
        }
        match knob {
            Knob::Tile(OWN) => {
                if let Some(mine) = &theme.custom {
                    node.set_label(own_name(mine))
                }
            }
            Knob::Scheme(_) | Knob::Size(_) | Knob::Density(_) => node.set_label(choice_name(knob)),
            Knob::Any => node.set_value(format!("#{:06x}", accent_of(theme))),
            Knob::Board => {
                node.set_expanded(self.appearance.looks.open);
                node.set_description(own_name(in_use(theme)));
            }
            Knob::Chip(i) => {
                node.set_label(pick_name(i));
                node.set_value(self.look_kept(Knob::Code(i)));
            }
            Knob::Code(i) => {
                node.set_label(tr_fmt!(
                    "{}, kod koloru",
                    "{}, color code",
                    "{}, Farbcode",
                    role_name(i)
                ));
                let typed = self.appearance.looks.typed.as_ref();
                if typed.is_some_and(|(k, words)| *k == knob && code(&words.body).is_none()) {
                    node.set_invalid(Invalid::True);
                }
                node.set_description(web!("theme.colorHexHint"));
            }
            _ => {}
        }
        if let Some(range) = knob.range() {
            node.set_numeric_value(f64::from(self.look_value(knob)));
            node.set_min_numeric_value(f64::from(range.min));
            node.set_max_numeric_value(f64::from(range.max));
            node.set_numeric_value_step(f64::from(range.step));
            node.set_value(self.look_reading(knob));
        }
    }
    /// What stands in a field, with the caret where it is.
    pub(in crate::appearance) fn look_words(&self, knob: Knob) -> Option<Draft> {
        if !knob.typed() {
            return None;
        }
        let typed = self.appearance.looks.typed.as_ref();
        Some(match typed.filter(|(k, _)| *k == knob) {
            Some((_, words)) => words.clone(),
            None => Draft::kept(&self.look_kept(knob)),
        })
    }
    /// What the file's row or the picture's says instead of its sentence.
    pub(in crate::appearance) fn accessible_looks_status(&self, tree: &mut Snapshot, l: &Layout) {
        let a = &self.appearance;
        if a.page != Page::Appearance {
            return;
        }
        let (text, failed) = if a.picture.is_some() && !matches!(a.picture, Some(Task::Remove)) {
            (web!("theme.wallpaper.uploading"), false)
        } else if let Some(note) = a.looks.file_note.or(a.looks.picture_note) {
            note
        } else {
            return;
        };
        let live = if failed {
            Live::Assertive
        } else {
            Live::Polite
        };
        tree.notice(l.body, text, live);
    }
}
