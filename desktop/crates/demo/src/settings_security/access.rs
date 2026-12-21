//! Account security for assistive technology. The pane's controls in the
//! sheet and the step dialog over it are read from the pieces that are
//! drawn: each control by its role, the words on it and the row it acts on.
//! Of what is typed only a new address and a passkey's name are read. The
//! setup key and the recovery codes never leave: they are drawn as text
//! pieces of their own, and nothing here reads those.
use super::layout::Tone;
use super::*;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Live, Node, Role, Toggled};

/// What one control is to a screen reader.
struct Spoken {
    role: Role,
    name: String,
    about: Option<String>,
    toggled: Option<bool>,
    off: bool,
}

impl Pane {
    /// Reads a new address and a passkey's name as they are typed. The other
    /// fields hold a password, a code or a link that lets someone in.
    fn typed(&self, tree: &mut Snapshot, target: Target) {
        let read = match target {
            Target::Input(0) => matches!(self.editing, Some(Editing::Email)),
            Target::Step(1) => matches!(self.step, Some(Step::Passkey)),
            _ => false,
        };
        if read && let Some((draft, false)) = self.draft(target) {
            tree.typed(draft, Wrap::One);
        }
    }
}

impl ChatScene {
    /// The control `target` among `list`; None when it is not there.
    fn spoken(&self, list: &[Piece], target: Target) -> Option<Spoken> {
        let (rect, _) = list
            .iter()
            .filter_map(Piece::target)
            .find(|(_, t)| *t == target)?;
        let about = list.iter().find_map(|p| match p {
            Piece::Said(Said::About(t), text) if *t == target => Some(text.clone()),
            _ => None,
        });
        let mut s = Spoken {
            role: Role::Button,
            name: String::new(),
            about,
            toggled: None,
            off: false,
        };
        for piece in list {
            match piece {
                Piece::Button(_, t, label, tone) if *t == target => {
                    s.off = *tone == Tone::Off;
                    s.name = label.clone();
                }
                Piece::Field(_, t, hint) if *t == target => {
                    s.role = if self.account.masked(target) {
                        Role::PasswordInput
                    } else {
                        Role::TextInput
                    };
                    s.name = hint.clone();
                }
                Piece::Cells(_, t, count) if *t == target => {
                    s.role = Role::TextInput;
                    s.name = if *count == 0 {
                        web!("auth.mfa.recoveryCode")
                    } else {
                        web!("auth.mfa.code")
                    }
                    .into();
                }
                Piece::Check(_, t, on, label) if *t == target => {
                    s.role = Role::CheckBox;
                    s.toggled = Some(*on);
                    s.name = label.clone();
                }
                _ => {}
            }
        }
        if s.name.is_empty() {
            // A card button: the first words drawn inside it name it, the
            // rest say more.
            let mut words = list.iter().filter_map(|p| match p {
                Piece::Text(x, y, text, ..) if rect.contains(*x, *y) => Some(text.as_str()),
                _ => None,
            });
            s.name = words.next().unwrap_or_default().to_owned();
            let rest = words.collect::<Vec<&str>>().join(" ");
            if !rest.is_empty() && s.about.is_none() {
                s.about = Some(rest);
            }
        }
        // A name given for a screen reader replaces the drawn words. One
        // that already names the row leaves the row out, so it is not read
        // twice.
        if let Some(name) = list.iter().find_map(|p| match p {
            Piece::Said(Said::Name(t), text) if *t == target => Some(text),
            _ => None,
        }) {
            s.name = name.clone();
            if s.about
                .as_ref()
                .is_some_and(|about| name.contains(about.as_str()))
            {
                s.about = None;
            }
        }
        Some(s)
    }

    fn speak(tree: &mut Snapshot, at: Access, r: Rect, s: Spoken, focused: bool) {
        let node = tree.control(at, r, s.role, &s.name, focused);
        if let Some(about) = s.about {
            node.set_description(about);
        }
        if let Some(on) = s.toggled {
            node.set_toggled(Toggled::from(on));
            node.add_action(accesskit::Action::Click);
        }
        if s.off {
            node.set_disabled();
        }
    }

    /// The pane's control with the sheet's number `id` at `r`, as the sheet
    /// laid it out last; false when the pane has no such control.
    pub(crate) fn accessible_security_control(
        &self,
        tree: &mut Snapshot,
        at: Access,
        r: Rect,
        id: u16,
        focused: bool,
    ) -> bool {
        let Some(target) = Target::from_id(id) else {
            return false;
        };
        let laid = self.account.laid.borrow();
        let Some(spoken) = self.spoken(&laid, target) else {
            return false;
        };
        Self::speak(tree, at, r, spoken, focused);
        self.account.typed(tree, target);
        true
    }

    /// What the pane last said on top, read as it appears: a problem at
    /// once, a done change politely.
    pub(crate) fn security_note(&self) -> Option<(bool, &'static str)> {
        self.security_page()?;
        self.account
            .note
            .map(|(bad, text)| (bad, language::worker_message(text)))
    }

    /// An open step as a dialog of its own in front of the sheet: its title,
    /// lead and problem, then its controls in tab order. False when no step
    /// is open; the sheet is not read while one is.
    pub(crate) fn accessible_security_step(&self, tree: &mut Snapshot) -> bool {
        let a = &self.account;
        let Some(step) = &a.step else {
            return false;
        };
        let Some((frame, list)) = self.step_pieces() else {
            return true;
        };
        let said = |kind: Said| {
            list.iter().find_map(|p| match p {
                Piece::Said(k, text) if *k == kind => Some(text.as_str()),
                _ => None,
            })
        };
        let (title, lead) = (said(Said::Title), said(Said::Lead));
        let mut dialog = Node::new(match step {
            Step::Confirm(_) => Role::AlertDialog,
            _ => Role::Dialog,
        });
        dialog.set_modal();
        match (title, lead) {
            (Some(title), lead) => {
                dialog.set_label(title);
                if let Some(lead) = lead {
                    dialog.set_description(lead);
                }
            }
            (None, Some(lead)) => dialog.set_label(lead),
            (None, None) => {}
        }
        if matches!(step, Step::Waiting) {
            dialog.set_busy();
        }
        tree.plain(Access::SecurityStep, frame, dialog);
        if let Some(problem) = said(Said::Problem) {
            tree.notice(frame, problem, Live::Assertive);
        }
        for (k, (r, target)) in list.iter().filter_map(Piece::target).enumerate() {
            if let Some(spoken) = self.spoken(&list, target) {
                let focused = a.focus == Some(target);
                Self::speak(tree, Access::SecurityStepControl(k), r, spoken, focused);
                a.typed(tree, target);
            }
        }
        true
    }

    /// Moves the step's focus to its `k`-th control, as assistive
    /// technology asks, and scrolls it into view.
    pub(crate) fn security_step_focus(&mut self, k: usize) -> bool {
        let Some((frame, list)) = self.step_pieces() else {
            return false;
        };
        let Some((r, target)) = list.iter().filter_map(Piece::target).nth(k) else {
            return false;
        };
        let a = &mut self.account;
        a.focus = Some(target);
        a.pressed = None;
        if let Some(d) = a.draft_mut(target) {
            d.caret = d.body.len();
            d.anchor = None;
        }
        let (top, bottom) = (frame.y + 12, frame.y + frame.height as i32 - 12);
        let end = r.y + r.height as i32;
        if r.y < top {
            a.step_scroll = (a.step_scroll - (top - r.y)).max(0);
        } else if end > bottom {
            a.step_scroll += end - bottom;
        }
        true
    }
}
