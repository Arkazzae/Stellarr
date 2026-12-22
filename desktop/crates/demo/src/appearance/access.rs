//! The settings sheet for assistive technology: a dialog named after the
//! sheet, the pane tabs, and every control of the open pane with its state
//! and what is typed in it, built from the same layout that is drawn.
use super::notifications::Cell;
use super::pane::{Target, role_label};
use super::*;
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Live, Role, Toggled};

impl ChatScene {
    pub(crate) fn accessible_settings(&self, tree: &mut Snapshot) {
        // A question or a step of a security change holds the sheet; only
        // that is read.
        if self.accessible_question(tree) || self.accessible_security_step(tree) {
            return;
        }
        let a = &self.appearance;
        let l = self.settings_layout();
        let mut dialog = accesskit::Node::new(Role::Dialog);
        dialog.set_label(web!("settings.userSettings"));
        dialog.set_description(a.page.labels().0);
        tree.plain(Access::Settings, l.dialog, dialog);
        for (k, item) in l.items.iter().enumerate() {
            let focused = a.focus == Some(item.target);
            // The security panes name their controls from what they drew.
            if let Target::Slot(Page::Security | Page::Sessions, id) = item.target
                && self.accessible_security_control(
                    tree,
                    Access::Setting(k),
                    item.rect,
                    id,
                    focused,
                )
            {
                continue;
            }
            let (role, name) = self.setting_role(item.target, item.label);
            let node = tree.control(Access::Setting(k), item.rect, role, name, focused);
            match item.target {
                Target::Nav(_) => node.set_selected(self.setting_active(item.target)),
                Target::Language(_)
                | Target::Scheme(_)
                | Target::Preset(_)
                | Target::Size(_)
                | Target::Density(_)
                | Target::Contrast
                | Target::Own => node.set_toggled(Toggled::from(self.setting_active(item.target))),
                Target::Switch(_) | Target::Giphy | Target::Startup => {
                    if let Some(on) = self.switch_value(item.target) {
                        node.set_toggled(Toggled::from(on))
                    }
                    if self.switch_off(item.target) {
                        node.set_disabled()
                    }
                }
                Target::Slot(Page::Notifications, id) => {
                    if let Some(name) = self.slot_name(id) {
                        node.set_label(name)
                    }
                }
                Target::Cell(i) | Target::Fact(i) => {
                    node.set_label(Self::cell_name(i));
                    match self.cells()[i as usize] {
                        Cell::Switch(on) => node.set_toggled(Toggled::from(on)),
                        Cell::Fact(on, reason) => {
                            let said = if on {
                                web!("notifications.stage.yes")
                            } else {
                                web!("notifications.stage.no")
                            };
                            node.set_description(format!("{said}. {reason}"))
                        }
                    }
                }
                Target::Voice(knob) => self.accessible_knob(node, knob),
                Target::Launch(link) => node.set_description(link.detail_in(self.voice.is_some())),
                // Formatting waits while the bio shows as the card will.
                Target::Format(k) if k < 4 && a.profile.preview => node.set_disabled(),
                Target::Format(3) => node.set_expanded(a.profile.emoji),
                Target::Format(4) => node.set_toggled(Toggled::from(a.profile.preview)),
                Target::Unblock(i) => {
                    if let Some(user) = self.blocked().nth(i as usize) {
                        node.set_description(user.display_name.as_str())
                    }
                }
                _ => {}
            }
            // Only buttons take a click from the base; these act on Enter too.
            if matches!(
                role,
                Role::Tab | Role::RadioButton | Role::Switch | Role::CheckBox | Role::ComboBox
            ) {
                node.add_action(accesskit::Action::Click);
            }
            let kept;
            let typed = match item.target {
                Target::Field(2) => Some((&a.profile.fields[2], Wrap::Paragraphs)),
                Target::Field(i) => a.profile.fields.get(i as usize).map(|d| (d, Wrap::One)),
                Target::Name => Some((&a.board.name, Wrap::One)),
                Target::Css => Some((&a.board.css, Wrap::Message(item.input(), false))),
                Target::Hex => {
                    kept = Draft::kept(&format!("#{}", a.hex));
                    Some((&kept, Wrap::One))
                }
                Target::Role(i) => {
                    let new = a.board.role.as_ref().filter(|(j, _)| *j == i);
                    let new = new.map(|(_, hex)| hex.clone());
                    let set = || a.current.custom.as_ref().map(|c| c.hex(i));
                    kept = Draft::kept(&format!("#{}", new.or_else(set).unwrap_or_default()));
                    Some((&kept, Wrap::One))
                }
                _ => None,
            };
            if let Some((draft, wrap)) = typed {
                tree.typed(draft, wrap);
            }
        }
        // What the save bar or a refused change says, read as it appears.
        let status = if a.profile.saved {
            Some(web!("common.saved"))
        } else if l.bar.is_some() && a.profile.blocked {
            Some(web!("settings.unsaved.blocked"))
        } else if l.bar.is_some() {
            Some(web!("settings.unsaved.title"))
        } else {
            None
        };
        // The security panes say whether a change was done or refused.
        let (refused, said) = self.security_note().unzip();
        let own = a.error.or(a.profile.error).or(status);
        if let Some(text) = own.map(str::to_owned).or(said) {
            let mut node = accesskit::Node::new(Role::Status);
            let refused = refused.unwrap_or(false);
            node.set_live(if a.error.is_some() || a.profile.blocked || refused {
                Live::Assertive
            } else {
                Live::Polite
            });
            node.set_label(text);
            tree.plain(Access::Status, l.bar.unwrap_or(l.body), node);
        }
        self.accessible_voice_status(tree, &l);
    }
    /// What a control is to a screen reader, and its name where the sheet
    /// draws an icon or a box instead of words.
    fn setting_role(&self, target: Target, label: &'static str) -> (Role, &'static str) {
        let named = |fallback: &'static str| if label.is_empty() { fallback } else { label };
        match target {
            Target::Nav(page) => (Role::Tab, named(page.labels().0)),
            Target::Language(_)
            | Target::Scheme(_)
            | Target::Preset(_)
            | Target::Size(_)
            | Target::Density(_) => (Role::RadioButton, label),
            Target::Contrast => (Role::Switch, label),
            Target::Own => (
                Role::RadioButton,
                named(tr!("Moja paleta", "My palette", "Meine Palette")),
            ),
            Target::Switch(_) | Target::Giphy | Target::Startup | Target::Cell(_) => {
                (Role::Switch, label)
            }
            Target::Fact(_) => (Role::Label, label),
            Target::Voice(knob) => (super::voice::role(knob), label),
            Target::Field(i) => (
                if i == 2 {
                    Role::MultilineTextInput
                } else {
                    Role::TextInput
                },
                [
                    web!("account.displayName"),
                    web!("account.pronouns"),
                    web!("account.aboutMe"),
                ][i.min(2) as usize],
            ),
            Target::Name => (
                Role::TextInput,
                named(tr!("Nazwa palety", "Palette name", "Palettenname")),
            ),
            Target::Hex => (
                Role::TextInput,
                named(tr!("Kolor akcentu", "Accent colour", "Akzentfarbe")),
            ),
            Target::Role(i) => (Role::TextInput, named(role_label(i))),
            Target::Css => (
                Role::MultilineTextInput,
                named(tr!("Kolory CSS", "CSS colors", "CSS-Farben")),
            ),
            Target::Rail => (
                Role::Button,
                named(if self.appearance.collapsed {
                    tr!("Rozwiń listę", "Expand the list", "Liste ausklappen")
                } else {
                    tr!("Zwiń listę", "Collapse the list", "Liste einklappen")
                }),
            ),
            Target::Logout => (Role::Button, named(web!("settings.logout"))),
            Target::Close => (Role::Button, named(tr!("Zamknij", "Close", "Schließen"))),
            Target::Launch(_)
            | Target::Edit
            | Target::Import
            | Target::Export
            | Target::Apply
            | Target::Undo
            | Target::Shade(_)
            | Target::Blur(_)
            | Target::Reset
            | Target::Save
            | Target::Format(_)
            | Target::Picture(_)
            | Target::Unpicture(_)
            | Target::Revert
            | Target::Commit
            | Target::Reload
            | Target::Unblock(_)
            | Target::Shortcut(_)
            | Target::Sound
            | Target::TestPopup
            | Target::Slot(..) => (Role::Button, label),
        }
    }
    /// Moves the sheet's focus to the n-th control, as assistive technology
    /// asks, and brings it into view.
    pub(crate) fn settings_focus(&mut self, k: usize) -> bool {
        if !self.appearance.open {
            return false;
        }
        if let Some(moved) = self.question_focus(k) {
            return moved;
        }
        let l = self.settings_layout();
        let Some(item) = l.items.get(k) else {
            return false;
        };
        let a = &mut self.appearance;
        a.focus = Some(item.target);
        a.pressed = None;
        if matches!(item.target, Target::Nav(_)) {
            a.nav_scroll = l.reveal(item.rect);
        }
        if item.scrolling {
            a.scroll = l.bring(item.rect);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::pages::Page;
    use super::*;
    use stellarr_client::chat_ops::admin::{Account, Panel, Request};
    use stellarr_client::chat_ops::{Op, ResultView};

    fn sheet(page: Page, on: &[&str]) -> ChatScene {
        let mut c = ChatScene::connected(
            1280,
            800,
            "Klub".into(),
            "Ada".into(),
            vec!["ogólny".into()],
        );
        c.open_settings(Some(page));
        c.take_action();
        let me = Account::fixture("me", "Ada", "ada", "", "").with_preferences(on);
        c.chat_result(0, ResultView::Admin(Panel::Account(me)));
        c
    }
    fn tree(c: &ChatScene) -> Snapshot {
        Snapshot::new(1., None, Some(c))
    }
    fn find<'a>(t: &'a Snapshot, role: Role, name: &str) -> &'a crate::accessibility::Item {
        t.items
            .iter()
            .find(|i| i.node.role() == role && i.node.label() == Some(name))
            .unwrap_or_else(|| panic!("{role:?} {name}"))
    }

    #[test]
    fn the_sheet_is_a_dialog_of_tabs_and_controls_with_their_state() {
        let mut c = sheet(Page::Privacy, &["allowDirectMessages"]);
        let t = tree(&c);
        assert_eq!(t.items[0].node.role(), Role::Dialog);
        assert_eq!(t.items[0].node.label(), Some(web!("settings.userSettings")));
        // Nothing behind the sheet is in the tree.
        assert!(
            t.items[1..]
                .iter()
                .all(|i| i.node.role() != Role::Dialog && i.node.role() != Role::Window)
        );
        let tabs: Vec<_> = t
            .items
            .iter()
            .filter(|i| i.node.role() == Role::Tab)
            .collect();
        assert_eq!(tabs.len(), 12);
        assert_eq!(
            tabs.iter()
                .filter(|i| i.node.is_selected() == Some(true))
                .count(),
            1
        );
        // The pane names its switches with its own row titles.
        let name = |key: &str| match key {
            "allowDirectMessages" => web!("preference.directMessages"),
            _ => web!("preference.showPresence"),
        };
        let dm = find(&t, Role::Switch, name("allowDirectMessages"));
        assert_eq!(dm.node.toggled(), Some(Toggled::True));
        let presence = find(&t, Role::Switch, name("showPresence"));
        assert_eq!(presence.node.toggled(), Some(Toggled::False));
        assert!(presence.node.supports_action(accesskit::Action::Click));
        // Focus follows the keyboard.
        c.event(Event::Tab { reverse: false }, 0);
        let focused: Vec<_> = tree(&c).items.into_iter().filter(|i| i.focused).collect();
        assert_eq!(focused.len(), 1);
        // A screen reader's focus and click (Enter) work the switch.
        assert!(presence.focus(None, Some(&mut c)));
        assert!(
            tree(&c)
                .items
                .iter()
                .any(|i| i.focused && i.node.label() == Some(name("showPresence")))
        );
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(
            c.take_action(),
            Some(Action::Chat(
                0,
                Op::Admin(Request::Preference("showPresence", true))
            ))
        );
        // The switch shows the value it is saving, and the tab moves the pane.
        assert_eq!(
            find(&tree(&c), Role::Switch, name("showPresence"))
                .node
                .toggled(),
            Some(Toggled::True)
        );
        let t = tree(&c);
        let notifications = find(&t, Role::Tab, Page::Notifications.labels().0);
        assert!(notifications.focus(None, Some(&mut c)));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.appearance.page, Page::Notifications);
    }

    #[test]
    fn the_notifications_table_reads_as_switches_and_rules() {
        let mut c = sheet(Page::Notifications, &["callRingtone"]);
        c.set_popups(super::super::notifications::Popups::Ready);
        let t = tree(&c);
        let ring = find(&t, Role::Switch, &ChatScene::cell_name(0));
        assert_eq!(ring.node.toggled(), Some(Toggled::True));
        let inbox = find(&t, Role::Label, &ChatScene::cell_name(5));
        assert!(
            inbox
                .node
                .description()
                .is_some_and(|d| d.contains(web!("notifications.stage.inboxAlways")))
        );
        assert!(
            !find(
                &t,
                Role::Button,
                web!("preference.desktopNotificationsTest")
            )
            .focused
        );
    }

    #[test]
    fn the_call_panels_drawn_over_the_sheet_have_the_tree_until_they_close() {
        let mut c = sheet(Page::Privacy, &[]);
        c.voice = Some(stellarr_client::voice::fixture());
        c.voice.as_mut().unwrap().select(Some(0));
        c.voice_update(stellarr_client::voice::Update::Connected(1));
        let dialog = |c: &ChatScene| {
            tree(c).items.iter().any(|i| {
                i.node.role() == Role::Dialog
                    && i.node.label() == Some(web!("settings.userSettings"))
            })
        };
        assert!(dialog(&c));
        // A voice shortcut opens the stage while the sheet is open. The stage
        // is in the room under the sheet, which keeps the reader and the keys.
        c.open_call_view();
        assert!(c.stage_panel());
        assert!(dialog(&c));
        c.appearance.focus = None;
        c.event(Event::Tab { reverse: false }, 0);
        assert!(c.appearance.focus.is_some() && c.shell.media_focus.is_none());
        // The call's question lies over the whole window, the sheet included.
        c.shell.share_warning = true;
        assert!(!c.stage_panel());
        assert!(!dialog(&c));
        assert!(tree(&c).items.iter().all(|i| i.node.role() != Role::Switch));
        c.event(Event::Key(Key::Escape), 0);
        assert!(!c.shell.share_warning && c.appearance.open);
        assert!(dialog(&c));
    }

    #[test]
    fn a_profile_reads_as_it_is_typed_and_its_changes_ask_to_be_saved() {
        let mut c = sheet(Page::Account, &[]);
        c.appearance.focus = Some(Target::Field(2));
        c.event(Event::Text("Gram na basie\nw piwnicy".into()), 0);
        c.appearance.focus = Some(Target::Field(0));
        c.event(Event::Text("Basista".into()), 0);
        let t = tree(&c);
        let bio = find(&t, Role::MultilineTextInput, web!("account.aboutMe"));
        let read =
            |i: &crate::accessibility::Item, words: &str| i.node.value().unwrap().contains(words);
        assert!(read(bio, "Gram na basie\nw piwnicy"));
        let name = find(&t, Role::TextInput, web!("account.displayName"));
        assert!(read(name, "Basista"));
        // The unsaved bar is read out as it appears.
        assert!(t.items.iter().any(|i| i.node.role() == Role::Status
            && i.node.label() == Some(web!("settings.unsaved.title"))));
        // The bio's own tools say what they are and how they stand.
        let preview = find(&t, Role::Button, web!("account.showPreview"));
        assert_eq!(preview.node.toggled(), Some(Toggled::False));
        assert_eq!(
            find(&t, Role::Button, web!("account.addEmoji"))
                .node
                .is_expanded(),
            Some(false)
        );
    }
}
