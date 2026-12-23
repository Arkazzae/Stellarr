//! Server, channel and section settings and their dialogs for assistive
//! technology. While the sheet takes the input it is all the tree holds: a
//! dialog named as the sheet is, then every control it offers in Tab order,
//! named from the same layout that is drawn.
use super::*;
use crate::accessibility::groups::{Group, Groups};
use crate::accessibility::states::{current, refuse};
use crate::accessibility::typed::Wrap;
use crate::accessibility::words::{Word, Words};
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Action as Request, HasPopup, Live, Node, Role, Toggled};
use frame::{Frame, Paint};
use roles::{permission, permission_group};
use sorting::Sort;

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
            && !self.in_popout()
            && self.activity_layer() != crate::chat_ops::ActivityLayer::Alone
    }

    pub(crate) fn sound_emoji_place(&self) -> Option<crate::social::EmojiPlace> {
        let picking = self.sheet.sound.as_ref().is_some_and(|d| d.picking);
        if !picking || !self.emoji.is_open() {
            return None;
        }
        let area = self.sound_picker_area(&self.sheet_frame())?;
        Some(self.emoji_place(area, false))
    }

    /// The controls a reader reaches, in the order Tab walks them: only the
    /// items of an open menu.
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
        if !self.server_sheet_in_front() || self.sheet.confirm.is_some() {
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
        if self.accessible_sheet_question(tree) {
            return;
        }
        // The grid of a sound's symbol takes every key.
        if let Some(place) = self.sound_emoji_place() {
            let name = web!("settings.chooseSoundEmoji");
            return self.emoji.read(tree, place, name);
        }
        let f = self.sheet_frame();
        let s = &self.sheet;
        let mut dialog = Node::new(Role::Dialog);
        dialog.set_modal();
        let (name, kind) = self.sheet_heading();
        dialog.set_label(kind);
        if !name.is_empty() {
            dialog.set_description(name);
        }
        tree.plain(Access::ServerSheet, f.dialog, dialog);
        tree.enter();
        let inside = tree.enter();
        // An open menu is all there is to read.
        let beside = f.menu.is_none().then(|| Self::frame_words(&f));
        let (title, about) = self.bar_words();
        let head = beside.is_some().then_some((f.bar, title, about));
        let mut beside = beside.unwrap_or_default();
        // An alert on the web, under its field.
        let refused = (LOOSE..LOOSE + 2).find_map(|at| self.hook_refusal(at));
        beside.retain(|word| Some(&word.words) != refused.as_ref());
        let mut words = Words::on(inside, head, beside);
        let mut groups = Groups::default();
        for (k, (r, hit, scrolls)) in Self::sheet_stops(&f).into_iter().enumerate() {
            groups.turn(tree, self.sheet_group(&hit));
            if scrolls {
                words.over(tree, r.y + r.height as i32);
            } else if matches!(hit, Hit::Save | Hit::Reset) {
                words.rest(tree);
            }
            groups.hold(tree, r);
            let focused = s.focus.as_ref() == Some(&hit);
            let painted = f.paint.iter().find(|p| p.stop() == Some(r));
            let title = Self::sheet_row_title(&f, r);
            let (role, name, click) = match (&hit, painted) {
                (Hit::Nav(p), _) => (Role::Button, p.label().to_owned(), true),
                (Hit::Close, _) => (Role::Button, web!("common.close").to_owned(), true),
                (Hit::Save, _) => (Role::Button, web!("common.saveChanges").to_owned(), true),
                (Hit::Reset, _) => (Role::Button, web!("common.reset").to_owned(), true),
                (Hit::Delete, _) => (
                    Role::Button,
                    self.sheet_delete()
                        .map_or("", |(label, _)| label)
                        .to_owned(),
                    true,
                ),
                (Hit::Query, _) => (
                    Role::SearchInput,
                    tr!("Szukaj", "Search", "Suchen").to_owned(),
                    false,
                ),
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
                (Hit::Grip(_), _) => (Role::Button, String::new(), false),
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
                (Hit::Act(_) | Hit::Now | Hit::Out, _) => {
                    (Role::Button, title.clone().unwrap_or_default(), true)
                }
            };
            let node = tree.control(Access::SheetStop(k), r, role, &name, focused);
            match (&hit, painted) {
                (Hit::Nav(p), _) => current(node, *p == s.pane),
                (_, Some(Paint::Button(_, b))) if b.off => node.set_disabled(),
                (_, Some(Paint::Switch(_, on, enabled))) => {
                    node.set_toggled(Toggled::from(*on));
                    if !*enabled {
                        node.set_disabled();
                    }
                }
                (_, Some(Paint::Segment(_, _, _, picked))) => {
                    node.set_toggled(Toggled::from(*picked))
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
            match &hit {
                Hit::Field(i) => {
                    if let Some(why) = self.hook_refusal(*i) {
                        refuse(node, &why)
                    }
                }
                Hit::Grip(Sort::Room(_)) => {
                    node.set_role_description(web!("shell.reorderHandle"));
                }
                Hit::Grip(Sort::Section(_)) => {
                    node.set_role_description(web!("shell.sectionHandle"));
                }
                _ => {}
            }
            if let (Hit::Act(Act::Role(id)), Pane::Access) = (&hit, s.pane) {
                node.set_expanded(s.role.as_ref() == Some(id));
            }
            if matches!(hit, Hit::Act(Act::RoleMenu(_) | Act::MemberMenu(_))) {
                node.set_has_popup(HasPopup::Menu);
            }
            // Enter acts on these as a click does; a field's Enter joins or
            // creates, if anything, so a field never offers a click.
            if click && !matches!(role, Role::Button | Role::Tab) {
                node.add_action(Request::Click);
            }
            let empty = Draft::default();
            let typed = match &hit {
                Hit::Field(i) => Some(s.field(*i).unwrap_or(&empty)),
                Hit::Query => Some(&s.query),
                _ => None,
            };
            if let Some(draft) = typed {
                let area = role == Role::MultilineTextInput;
                tree.typed(draft, if area { Wrap::Paragraphs } else { Wrap::One });
            }
        }
        groups.turn(tree, None);
        words.rest(tree);
        if let Some(why) = refused {
            tree.notice(f.bar, &why, Live::Assertive);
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

    /// The web's named group a control of the sheet stands in.
    fn sheet_group(&self, hit: &Hit) -> Option<Group> {
        Some(match hit {
            Hit::Nav(_) => {
                let name = match self.sheet.scope {
                    Scope::Channel(_) => web!("channel.settingsSections"),
                    Scope::Section(_) => web!("section.settingsSections"),
                    _ => web!("server.sections"),
                };
                (Role::Navigation, name)
            }
            Hit::Act(Act::Grant(key, _)) => (Role::RadioGroup, permission(key).0),
            Hit::Act(Act::Permission(key)) => (Role::Group, permission_group(key)?),
            Hit::Act(Act::Color(_)) => (Role::RadioGroup, web!("srv.roles.color")),
            Hit::Act(Act::Pick(audit::WHO | audit::WHAT)) => (Role::Group, web!("srv.nav.audit")),
            _ => return None,
        })
    }

    /// What the open pane writes beside its controls, from the top down.
    fn frame_words(f: &Frame) -> Vec<Word> {
        let mut all: Vec<Word> = vec![];
        let mut push = |r: Rect, text: &str, title: bool| {
            if !text.trim().is_empty() {
                let words = text.to_owned();
                all.push(Word { r, words, title });
            }
        };
        for p in &f.paint {
            match p {
                Paint::Heading(x, y, title) => {
                    push(Rect::new(*x, y.top(14, 1.), f.body.width, 20), title, true)
                }
                Paint::Copy(r, title, detail, _) => {
                    push(*r, title, false);
                    push(*r, detail, false);
                }
                Paint::Label(r, label) => {
                    push(*r, label.title(), false);
                    push(*r, label.detail(), false);
                }
                Paint::Faced(r, text, ..) => push(*r, text, false),
                // A control says it itself.
                Paint::Own(r, own) if !f.targets.iter().any(|(at, ..)| at == r) => {
                    let own = own.said();
                    push(*r, &own.name, false);
                    push(*r, &own.detail, false);
                }
                _ => {}
            }
        }
        all.sort_by_key(|word| word.r.y);
        all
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
