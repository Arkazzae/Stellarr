//! Server, channel and section settings and their dialogs for assistive
//! technology. While the sheet takes the input it is all the tree holds: a
//! dialog named as the sheet is, then every control it offers in Tab order,
//! named from the same layout that is drawn.
use super::*;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Action as Request, HasPopup, Live, Node, Role, Toggled};
use frame::{Frame, Paint};

impl ChatScene {
    /// Whether the sheet takes the input: open, and nothing drawn over it
    /// takes the events first, in `handle_event`'s order.
    pub(crate) fn server_sheet_in_front(&self) -> bool {
        (self.sheet.open && !self.tools.is_open() || self.importing())
            && !self.appearance.open
            && !self.shell.share_warning
            && !self.menu_here()
            && !self.stage_fullscreen()
            && !self.gallery_open()
            && !self.gifs.open()
            && self.banner().is_none()
            && self.activity_layer() != crate::chat_ops::ActivityLayer::Alone
    }

    /// The controls a reader reaches, in the order Tab walks them: only the
    /// question's while one is asked, and only the items of an open menu.
    fn sheet_stops(f: &Frame) -> Vec<(Rect, Hit, bool)> {
        f.targets
            .iter()
            .filter(|(_, h, _)| f.reaches(h))
            .cloned()
            .collect()
    }

    /// Moves the sheet's focus to its k-th control, as assistive technology
    /// asks, and brings it into view.
    pub(crate) fn server_sheet_focus(&mut self, k: usize) -> bool {
        if !self.server_sheet_in_front() {
            return false;
        }
        if self.importing() {
            return self.import_focus(k);
        }
        if self.dialog_here() {
            return self.dialog_focus(k);
        }
        let f = self.sheet_frame();
        let Some((r, hit, scrolls)) = Self::sheet_stops(&f).into_iter().nth(k) else {
            return false;
        };
        self.sheet.pressed = None;
        if let (Hit::Item(i), Some(menu)) = (&hit, &f.menu) {
            self.light_sheet_item(menu, *i);
            return true;
        }
        self.reach_sheet_stop(&f, r, hit, scrolls);
        true
    }

    pub(crate) fn accessible_server_sheet(&self, tree: &mut Snapshot) {
        if self.accessible_crop_card(tree) {
            return;
        }
        if self.importing() {
            return self.accessible_import(tree);
        }
        if self.dialog_here() {
            return self.accessible_dialog(tree);
        }
        let f = self.sheet_frame();
        let s = &self.sheet;
        let mut dialog = Node::new(Role::Dialog);
        dialog.set_modal();
        if s.scope.dialog() {
            let (title, detail) = self.bar_text();
            dialog.set_label(title);
            if !detail.is_empty() {
                dialog.set_description(detail);
            }
        } else {
            let (name, kind) = self.sheet_heading();
            dialog.set_label(kind);
            if !name.is_empty() {
                dialog.set_description(name);
            }
        }
        tree.plain(Access::ServerSheet, f.dialog, dialog);
        if let (Some(card), Some(q)) = (f.card, &s.confirm) {
            let mut node = Node::new(Role::AlertDialog);
            node.set_modal();
            node.set_label(q.title.as_str());
            if !q.detail.is_empty() {
                node.set_description(q.detail.as_str());
            }
            tree.plain(Access::ServerSheet, card, node);
        }
        let choices = self.card_choices();
        for (k, (r, hit, _)) in Self::sheet_stops(&f).into_iter().enumerate() {
            let focused = s.focus.as_ref() == Some(&hit);
            let painted = f.paint.iter().find(|p| p.stop() == Some(r));
            let title = Self::sheet_row_title(&f, r);
            let (role, name, click) = match (&hit, painted) {
                (Hit::Nav(p), _) => (Role::Tab, p.label().to_owned(), true),
                (Hit::Close, _) => (Role::Button, web!("common.close").to_owned(), true),
                (Hit::Save | Hit::Reset | Hit::Now, _)
                    if s.scope == Scope::NewServer || hit == Hit::Now =>
                {
                    let foot = self.making_footer();
                    let name = match hit {
                        Hit::Save => foot.next.to_owned(),
                        Hit::Now => foot.now.unwrap_or_default().to_owned(),
                        _ => foot.back.unwrap_or_default(),
                    };
                    (Role::Button, name, true)
                }
                (Hit::Save | Hit::Reset | Hit::Now, _) => {
                    let (reset, save) = self.bar_labels();
                    let name = if hit == Hit::Save { save } else { reset };
                    (Role::Button, name.to_owned(), true)
                }
                (Hit::Delete, _) => (
                    Role::Button,
                    self.sheet_delete()
                        .map_or("", |(label, _)| label)
                        .to_owned(),
                    true,
                ),
                (Hit::Yes, _) => (
                    Role::Button,
                    s.confirm
                        .as_ref()
                        .map(|q| q.button.clone())
                        .unwrap_or_default(),
                    true,
                ),
                (Hit::No, _) => (Role::Button, web!("common.cancel").to_owned(), true),
                (Hit::Typed, _) => (
                    Role::TextInput,
                    tr!(
                        "Wpisz, aby potwierdzić",
                        "Type to confirm",
                        "Zum Bestätigen eingeben"
                    )
                    .to_owned(),
                    false,
                ),
                (Hit::Choice(i), _) => (
                    Role::MenuItemRadio,
                    choices
                        .get(*i)
                        .map(|(name, _)| name.clone())
                        .unwrap_or_default(),
                    true,
                ),
                (Hit::Query, _) => (
                    Role::SearchInput,
                    tr!("Szukaj", "Search", "Suchen").to_owned(),
                    false,
                ),
                (Hit::Field(0), _) if s.scope == Scope::NewChannel => {
                    (Role::TextInput, web!("channel.name").to_owned(), false)
                }
                (Hit::Field(_), Some(Paint::Field(_, _, area, hint, _))) => (
                    if *area {
                        Role::MultilineTextInput
                    } else {
                        Role::TextInput
                    },
                    title.clone().unwrap_or_else(|| (*hint).to_owned()),
                    false,
                ),
                (Hit::Field(_), Some(Paint::Own(_, own))) => {
                    (Role::TextInput, own.said().name, false)
                }
                (Hit::Field(_), _) => (Role::TextInput, title.clone().unwrap_or_default(), false),
                (Hit::Grip(_), Some(Paint::Own(_, own))) => (Role::Button, own.said().name, false),
                (Hit::Trim(_), Some(Paint::Own(_, own))) => (Role::Slider, own.said().name, false),
                (Hit::Grip(_), _) => (
                    Role::Button,
                    tr_fmt!(
                        "Przenieś: {}",
                        "Move: {}",
                        "Verschieben: {}",
                        title.clone().unwrap_or_default()
                    ),
                    false,
                ),
                (Hit::Trim(_), _) => (Role::Slider, String::new(), false),
                (Hit::Back, Some(Paint::Own(_, own))) => (Role::Button, own.said().name, true),
                (Hit::Back, _) => (Role::Button, web!("activities.back").to_owned(), true),
                (Hit::Act(_), Some(Paint::Button(_, b))) if !b.said.is_empty() => {
                    (Role::Button, b.said.clone(), true)
                }
                (Hit::Act(_), Some(Paint::Button(_, b))) => (Role::Button, b.label.clone(), true),
                (Hit::Item(i), _) => {
                    let item = f.menu.as_ref().and_then(|m| m.items.get(*i));
                    let role = if item.is_some_and(|i| i.chosen.is_some()) {
                        Role::MenuItemRadio
                    } else {
                        Role::MenuItem
                    };
                    let name = item.map_or_else(String::new, |i| i.label.clone());
                    (role, name, true)
                }
                (Hit::Act(_), Some(Paint::Switch(..))) => {
                    (Role::Switch, title.clone().unwrap_or_default(), true)
                }
                (Hit::Act(_), Some(Paint::Radio(..))) => {
                    (Role::RadioButton, title.clone().unwrap_or_default(), true)
                }
                (Hit::Act(_), Some(Paint::Segment(_, label, ..))) => {
                    (Role::RadioButton, label.clone(), true)
                }
                (Hit::Act(Act::Pick(audit::WHO)), _) => {
                    (Role::ComboBox, web!("srv.audit.who").to_owned(), true)
                }
                (Hit::Act(Act::Pick(audit::WHAT)), _) => {
                    (Role::ComboBox, web!("srv.audit.what").to_owned(), true)
                }
                (Hit::Act(_), Some(Paint::Choice(..))) => {
                    (Role::ComboBox, title.clone().unwrap_or_default(), true)
                }
                (Hit::Act(_), Some(Paint::Own(_, own))) => {
                    let own = own.said();
                    let role = if matches!(hit, Hit::Act(Act::Visit(_))) {
                        Role::Link
                    } else if own.ticked.is_some() {
                        Role::CheckBox
                    } else if own.chosen.is_some() {
                        Role::RadioButton
                    } else {
                        Role::Button
                    };
                    (role, own.name, true)
                }
                (Hit::Act(_), Some(Paint::Glyph(_, voice))) => (
                    Role::Button,
                    if *voice {
                        web!("channel.makeText")
                    } else {
                        web!("channel.makeVoice")
                    }
                    .to_owned(),
                    true,
                ),
                (Hit::Act(_), Some(Paint::Plus(_))) => {
                    let group = f.paint.iter().find_map(|p| match p {
                        Paint::Caption(at, text) if at.y == r.y => Some(text.as_str()),
                        _ => None,
                    });
                    let group = group.unwrap_or_default();
                    let name = tr_fmt!(
                        "Przenieś nowy kanał do grupy {group}",
                        "Move the new channel to {group}",
                        "Den neuen Kanal nach {group} verschieben"
                    );
                    (Role::Button, name, true)
                }
                (Hit::Act(_), _) => (Role::Button, title.clone().unwrap_or_default(), true),
            };
            let node = tree.control(Access::SheetStop(k), r, role, &name, focused);
            match (&hit, painted) {
                (Hit::Nav(p), _) => node.set_selected(*p == s.pane),
                // What is being made holds its dialog until the answer.
                (Hit::Close | Hit::Reset, _) if s.scope.creates() && s.busy() => {
                    node.set_disabled()
                }
                (_, Some(Paint::Button(_, b))) if b.off => node.set_disabled(),
                (_, Some(Paint::Switch(_, on, enabled))) => {
                    node.set_toggled(Toggled::from(*on));
                    if !*enabled {
                        node.set_disabled();
                    }
                }
                (_, Some(Paint::Radio(_, on))) => node.set_toggled(Toggled::from(*on)),
                (_, Some(Paint::Segment(_, _, _, picked))) => {
                    node.set_toggled(Toggled::from(*picked));
                    if let Some(row) = &title {
                        node.set_description(row.as_str());
                    }
                }
                (Hit::Act(Act::Pick(slot)), Some(Paint::Choice(_, value))) => {
                    let lit = self.open_pick().filter(|(open, _)| open == slot);
                    node.set_expanded(lit.is_some());
                    let options = lit.map(|(slot, i)| (self.pick_options(slot), i));
                    let on = options.as_ref().and_then(|(o, i)| o.get(*i));
                    node.set_value(on.map_or(value.as_str(), |o| o.label.as_str()));
                }
                (Hit::Trim(_), Some(Paint::Own(_, own))) => node.set_value(own.said().detail),
                (_, Some(Paint::Own(_, own))) => {
                    let own = own.said();
                    if let Some(open) = own.open {
                        node.set_expanded(open);
                    }
                    if let Some(chosen) = own.chosen.or(own.ticked) {
                        node.set_toggled(Toggled::from(chosen));
                    }
                    if !own.detail.is_empty() {
                        node.set_description(own.detail);
                    }
                    if own.off {
                        node.set_disabled();
                    }
                }
                (Hit::Item(i), _) => {
                    let item = f.menu.as_ref().and_then(|m| m.items.get(*i));
                    if let Some(chosen) = item.and_then(|i| i.chosen) {
                        node.set_toggled(Toggled::from(chosen));
                    }
                }
                _ => {}
            }
            if let (Hit::Act(Act::Role(id)), Pane::Access) = (&hit, s.pane) {
                node.set_expanded(s.role.as_ref() == Some(id));
            }
            if matches!(hit, Hit::Act(Act::RoleMenu(_) | Act::MemberMenu(_))) {
                node.set_has_popup(HasPopup::Menu);
            }
            // Enter acts on these as a click does; a field's Enter saves,
            // joins or creates, so a field never offers a click.
            if click && !matches!(role, Role::Button | Role::Tab) {
                node.add_action(Request::Click);
            }
            let empty = Draft::default();
            let typed = match &hit {
                Hit::Field(i) => Some(s.field(*i).unwrap_or(&empty)),
                Hit::Query => Some(&s.query),
                Hit::Typed => s.confirm.as_ref().map(|q| &q.field),
                _ => None,
            };
            if let Some(draft) = typed {
                let area = role == Role::MultilineTextInput;
                tree.typed(draft, if area { Wrap::Paragraphs } else { Wrap::One });
            }
        }
        // A refusal is read at once, a save as it lands.
        let status = if !s.error.is_empty() {
            Some((s.error.clone(), Live::Assertive))
        } else if let Some(why) = s.failure().or(s.log.refusal()) {
            Some((why.to_owned(), Live::Assertive))
        } else if s.saved {
            Some((web!("common.saved").to_owned(), Live::Polite))
        } else if !s.told.is_empty() {
            Some((s.told.clone(), Live::Polite))
        } else {
            None
        };
        if let Some((text, live)) = status {
            tree.notice(f.save.unwrap_or(f.bar), &text, live);
        }
    }

    /// The title of the row a control sits in, from the copy drawn beside or
    /// above it.
    fn sheet_row_title(f: &Frame, r: Rect) -> Option<String> {
        let middle = r.y + r.height as i32 / 2;
        f.paint
            .iter()
            .filter_map(|p| match p {
                Paint::Copy(at, title, _, _) if !title.is_empty() => Some((*at, title.as_str())),
                Paint::Label(at, label) => Some((*at, label.title())),
                _ => None,
            })
            .filter(|(at, _)| at.y <= middle && at.y + at.height as i32 + 12 >= r.y)
            .max_by_key(|(at, _)| at.y)
            .map(|(_, title)| title.to_owned())
    }
}
