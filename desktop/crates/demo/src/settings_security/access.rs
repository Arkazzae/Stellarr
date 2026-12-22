//! Account security for assistive technology. The pane's controls in the
//! sheet are read from the pieces that are drawn: each control by its role,
//! the words on it and the row it acts on. Of what is typed only a new
//! address is read.
use super::*;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::Role;

/// What one control is to a screen reader.
struct Spoken {
    role: Role,
    name: String,
    about: Option<String>,
    off: bool,
}

impl Pane {
    /// Reads a new address as it is typed. The other fields hold a password
    /// or a link that lets someone in.
    fn typed(&self, tree: &mut Snapshot, target: Target) {
        if target == Target::Input(0)
            && self.editing == Some(Editing::Email)
            && let Some((draft, false)) = self.draft(target)
        {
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
            off: self.security_off(target),
        };
        for piece in list {
            match piece {
                Piece::Button(_, t, label, _) if *t == target => {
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

    /// What the pane last said about a change, read as it appears: a problem
    /// at once, a done change politely.
    pub(crate) fn security_note(&self) -> Option<(bool, String)> {
        self.security_page()?;
        self.account.note.map(|note| (note.1, self.answer(note)))
    }
}
