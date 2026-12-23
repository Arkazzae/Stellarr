//! The settings sheet for assistive technology: a dialog named after the
//! sheet, the pane tabs, and every control of the open pane with its state
//! and what is typed in it, built from the same layout that is drawn.
use super::notifications::Cell;
use super::notifications::access::Table;
use super::pane::{Decor, Layout, Target};
use super::voice::Knob as Voice;
use super::*;
use crate::accessibility::groups::{Group, Groups};
use crate::accessibility::states::current;
use crate::accessibility::typed::Wrap;
use crate::accessibility::words::{Word, Words};
use crate::accessibility::{Snapshot, Target as Access};
use accesskit::{Live, Node, Role, Toggled};
use stellarr_ui::text::Face;

/// The words of a pane's layout, in reading order. A paragraph is laid out
/// line by line and read as one.
fn words(l: &Layout) -> Vec<Word> {
    let mut all: Vec<Word> = vec![];
    let mut set = None;
    for (i, d) in l.decor.iter().enumerate() {
        let (r, words, face) = match d {
            Decor::Text(x, y, end, words, face, _) => {
                let y = y.top(face.size(), 1.);
                let r = Rect::new(*x, y, (end - x).max(0) as u32, face.size() + 4);
                (r, words, *face)
            }
            _ => continue,
        };
        let r = Rect::new(r.x, r.y - l.lift(i), r.width, r.height);
        let end = r.y + r.height as i32;
        match all.last_mut() {
            Some(last)
                if set == Some(face)
                    && last.r.x == r.x
                    && (0..8).contains(&(r.y - last.r.y - last.r.height as i32)) =>
            {
                last.r.height = (end - last.r.y) as u32;
                last.words.push(' ');
                last.words.push_str(words);
            }
            _ => all.push(Word {
                r,
                words: words.clone().into_owned(),
                title: face == Face::new(14, 600),
            }),
        }
        set = Some(face);
    }
    all
}

/// The web's named group a control of a pane stands in.
fn group(target: Target) -> Option<Group> {
    use stellarr_client::voice::Dial::{Air, Compression, Mud, Presence, Warmth};
    Some(match target {
        Target::Nav(_) => (Role::Navigation, web!("settings.sections")),
        Target::Language(_) => (Role::RadioGroup, web!("language.interface.title")),
        Target::Translation(knob) => return super::languages::group(knob),
        Target::Format(_) => (Role::Toolbar, web!("account.formatting")),
        Target::Voice(Voice::Talk(_)) => (Role::RadioGroup, web!("voice.inputMode")),
        Target::Voice(Voice::Noise(_)) => (Role::RadioGroup, web!("voice.noiseReduction")),
        Target::Voice(Voice::Profile(_)) => (Role::RadioGroup, web!("voice.playbackProfile")),
        Target::Voice(Voice::Dial(Warmth | Mud | Presence | Air | Compression)) => {
            (Role::Group, web!("voice.eq.title"))
        }
        Target::Looks(knob) => return super::looks::group(knob),
        _ => return None,
    })
}

impl ChatScene {
    /// The bio's emoji grid, which takes every key while it is open.
    pub(crate) fn accessible_bio_emoji(&self, tree: &mut Snapshot) -> bool {
        let place = self.bio_emoji_place();
        if let Some(place) = place {
            self.emoji.read(tree, place, web!("account.chooseEmoji"));
        }
        place.is_some()
    }
    pub(crate) fn bio_emoji_place(&self) -> Option<crate::social::EmojiPlace> {
        let open = self.appearance.profile.emoji && self.emoji.is_open();
        let area = self.bio_picker_area().filter(|_| open)?;
        Some(self.emoji_place(area, false))
    }
    pub(crate) fn accessible_settings(&self, tree: &mut Snapshot) {
        // A question, a step of a security change, a picture being framed or
        // an encryption dialog holds the sheet; only that is read.
        if self.accessible_theme_question(tree)
            || self.accessible_css(tree)
            || self.accessible_bring(tree)
            || self.accessible_security_step(tree)
            || self.accessible_crop_card(tree)
            || self.accessible_encryption(tree)
        {
            return;
        }
        let a = &self.appearance;
        let l = self.settings_layout();
        let mut dialog = Node::new(Role::Dialog);
        dialog.set_label(web!("settings.userSettings"));
        dialog.set_modal();
        dialog.set_description(a.page.labels().0);
        tree.plain(Access::Settings, l.dialog, dialog);
        tree.enter();
        let sheet = tree.enter();
        // The pane's own title stands over what scrolls.
        let (title, about, _) = a.page.labels();
        let top = (l.view.y - l.dialog.y).max(0) as u32;
        let head = Rect::new(l.view.x, l.dialog.y, l.view.width, top);
        let mut words = Words::on(sheet, Some((head, title, about)), words(&l));
        let mut groups = Groups::default();
        let mut table = None;
        for (k, item) in l.items.iter().enumerate() {
            groups.turn(tree, group(item.target));
            match item.target {
                Target::Cell(i) | Target::Fact(i) => table
                    .get_or_insert_with(|| Table::open(tree, &l, &mut words))
                    .go(tree, i, item.rect),
                target => {
                    if table.take().is_some() {
                        tree.leave(sheet);
                    }
                    if item.scrolling {
                        let end = item.rect.y + item.rect.height as i32;
                        words.over(tree, end);
                    } else if matches!(target, Target::Revert | Target::Commit) {
                        words.rest(tree);
                    }
                }
            }
            groups.hold(tree, item.rect);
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
                Target::Nav(_) => current(node, self.setting_active(item.target)),
                Target::Language(_) => {
                    node.set_toggled(Toggled::from(self.setting_active(item.target)))
                }
                Target::Switch(_) | Target::Giphy | Target::Startup => {
                    if let Some(on) = self.switch_value(item.target) {
                        node.set_toggled(Toggled::from(on))
                    }
                    if self.switch_off(item.target) {
                        node.set_disabled()
                    }
                }
                Target::Automatic => {
                    if let Some(on) = self.switch_value(item.target) {
                        node.set_toggled(Toggled::from(on))
                    }
                }
                Target::Update if self.update_busy() => node.set_disabled(),
                Target::Slot(Page::Notifications, id) => {
                    if let Some(name) = self.slot_name(id) {
                        node.set_label(name)
                    }
                }
                Target::Cell(i) | Target::Fact(i) => {
                    let name = Self::cell_name(i);
                    // A label is told by its value.
                    if role == Role::Label {
                        node.set_value(name.as_str());
                    }
                    node.set_label(name);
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
                Target::Translation(knob) => self.accessible_translation(node, knob),
                Target::Voice(knob) => self.accessible_knob(node, knob),
                Target::Looks(knob) => self.accessible_look(node, knob),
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
                Target::Looks(knob) => {
                    kept = self.look_words(knob);
                    kept.as_ref().map(|words| (words, Wrap::One))
                }
                _ => None,
            };
            if let Some((draft, wrap)) = typed {
                tree.typed(draft, wrap);
            }
        }
        words.rest(tree);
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
        let own = a.error.or(a.profile.refused).or(a.profile.error);
        let own = own.or(status);
        let advanced = a.page == Page::Advanced;
        let logs = || a.switches.logs.said().filter(|_| advanced);
        if let Some(text) = own.map(str::to_owned).or(said).or_else(logs) {
            let mut node = Node::new(Role::Status);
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
        self.accessible_looks_status(tree, &l);
        self.accessible_translation_status(tree, &l);
    }
    /// What a control is to a screen reader, and its name where the sheet
    /// draws an icon or a box instead of words.
    fn setting_role(&self, target: Target, label: &'static str) -> (Role, &'static str) {
        let named = |fallback: &'static str| if label.is_empty() { fallback } else { label };
        match target {
            Target::Nav(page) => (Role::Button, named(page.labels().0)),
            Target::Language(_) => (Role::RadioButton, label),
            Target::Translation(knob) => (super::languages::role(knob), label),
            Target::Switch(_)
            | Target::Giphy
            | Target::Startup
            | Target::Automatic
            | Target::Cell(_) => (Role::Switch, label),
            Target::Fact(_) => (Role::Label, label),
            Target::Voice(knob) => (super::voice::role(knob), label),
            Target::Looks(knob) => (super::looks::role(knob), label),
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
            Target::Logout => (Role::Button, named(web!("settings.logout"))),
            Target::Close => (Role::Button, named(tr!("Zamknij", "Close", "Schließen"))),
            Target::Format(_)
            | Target::Picture(_)
            | Target::Unpicture(_)
            | Target::Revert
            | Target::Commit
            | Target::Reload
            | Target::Unblock(_)
            | Target::Sound
            | Target::TestPopup
            | Target::Update
            | Target::Logs
            | Target::Slot(..) => (Role::Button, label),
        }
    }
    /// Moves the sheet's focus to the n-th control, as assistive technology
    /// asks, and brings it into view.
    pub(crate) fn settings_focus(&mut self, k: usize) -> bool {
        if !self.appearance.open {
            return false;
        }
        let over = self.theme_question_focus(k).or_else(|| self.css_focus(k));
        if let Some(moved) = over.or_else(|| self.bring_focus(k)) {
            return moved;
        }
        let l = self.settings_layout();
        let Some(item) = l.items.get(k) else {
            return false;
        };
        let a = &mut self.appearance;
        let before = a.focus.replace(item.target);
        a.pressed = None;
        if matches!(item.target, Target::Nav(_)) {
            a.nav_scroll = l.reveal(item.rect);
        }
        if item.scrolling {
            a.scroll = l.bring(item.rect);
        }
        self.look_moved(before);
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

    /// What stands in the group of this role and name.
    fn within<'a>(t: &'a Snapshot, role: Role, name: &str) -> Vec<&'a crate::accessibility::Item> {
        let named =
            |i: &crate::accessibility::Item| i.node.role() == role && i.node.label() == Some(name);
        let at = t.items.iter().position(named);
        let at = at.unwrap_or_else(|| panic!("{role:?} {name}"));
        let own = t.items.iter().filter(|i| i.inside == Some(at));
        own.filter(|i| matches!(i.node.role(), Role::Button | Role::RadioButton))
            .collect()
    }

    #[test]
    fn the_sheet_is_a_dialog_of_panes_and_controls_with_their_state() {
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
        // The panes are the web's navigation, with the open one marked.
        let panes = within(&t, Role::Navigation, web!("settings.sections"));
        assert_eq!(panes.len(), 12);
        let open: Vec<_> = (panes.iter())
            .filter(|i| i.node.aria_current() == Some(accesskit::AriaCurrent::Page))
            .map(|i| i.node.label())
            .collect();
        assert_eq!(open, [Some(Page::Privacy.labels().0)]);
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
        // The switch shows the value it is saving, and a pane's name opens it.
        assert_eq!(
            find(&tree(&c), Role::Switch, name("showPresence"))
                .node
                .toggled(),
            Some(Toggled::True)
        );
        let t = tree(&c);
        let notifications = find(&t, Role::Button, Page::Notifications.labels().0);
        assert!(notifications.focus(None, Some(&mut c)));
        c.event(Event::Key(Key::Enter), 0);
        assert_eq!(c.appearance.page, Page::Notifications);
    }

    #[test]
    fn a_panes_words_stand_in_their_section_before_the_control_they_explain() {
        let c = sheet(Page::Privacy, &[]);
        let items = tree(&c).items;
        let name = web!("preference.directMessages");
        let on = |i: &crate::accessibility::Item| {
            i.node.role() == Role::Switch && i.node.label() == Some(name)
        };
        let switch = items.iter().position(on).unwrap();
        let section = items[switch].inside.unwrap();
        assert_eq!(items[section].node.role(), Role::Region);
        assert_eq!(items[section].inside, Some(0));
        // The row's title, then its explanation in one piece.
        let words: Vec<_> = items[section + 1..switch]
            .iter()
            .filter_map(|i| i.node.value())
            .collect();
        assert_eq!(words[0], name);
        assert!(
            words.contains(&web!("preference.directMessagesDetail")),
            "{words:?}"
        );
    }

    #[test]
    fn a_pane_with_nothing_to_press_is_read_with_its_title() {
        // The devices are not here yet.
        let c = sheet(Page::Sessions, &[]);
        assert!(!c.settings_layout().items.iter().any(|i| i.scrolling));
        let t = tree(&c);
        let (title, about, _) = Page::Sessions.labels();
        let head = t.items.iter().position(|i| i.node.role() == Role::Heading);
        let head = head.unwrap();
        assert_eq!(t.items[head].node.label(), Some(title));
        assert_eq!(t.items[head + 1].node.value(), Some(about));
        // It comes after the panes' names, where the pane begins.
        let last = Page::Advanced.labels().0;
        let last = |i: &crate::accessibility::Item| i.node.label() == Some(last);
        assert!(t.items.iter().position(last).unwrap() < head);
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
        // Each stands in its cell, under a head and after its event's name.
        let tables = t.items.iter().filter(|i| i.node.role() == Role::Table);
        assert_eq!(tables.count(), 1);
        let place = |i: &crate::accessibility::Item| {
            let cell = i.inside.unwrap();
            assert_eq!(t.items[cell].node.role(), Role::Cell);
            t.items[cell].inside.unwrap()
        };
        let row = place(ring);
        assert_eq!(t.items[row].node.role(), Role::Row);
        assert_ne!(row, place(inbox), "another event has another row");
        let mine = |role: Role| {
            let own = t.items.iter().filter(move |i| i.inside == Some(row));
            own.filter(move |i| i.node.role() == role)
        };
        assert_eq!(mine(Role::Cell).count(), 3);
        let heads: Vec<_> = mine(Role::RowHeader).collect();
        let event = ChatScene::cell_name(0);
        let event = event.split_once(": ").unwrap().1;
        assert!(heads.len() == 1 && heads[0].node.label().unwrap().starts_with(event));
        let columns = t.items.iter();
        let columns = columns.filter(|i| i.node.role() == Role::ColumnHeader);
        assert_eq!(columns.count(), 4);
        // The names over and beside the cells are not read a second time.
        let loose = |i: &&crate::accessibility::Item| i.node.value() == Some(event);
        assert!(!t.items.iter().any(|i| loose(&i)));
    }

    /// The choices of one question are its group, and a colour that is none
    /// says how it is written.
    #[test]
    fn choices_stand_in_their_question_and_a_wrong_colour_says_so() {
        use super::super::looks::Knob;
        let mut c = sheet(Page::Appearance, &[]);
        c.looks_action(Knob::Board);
        let t = tree(&c);
        for name in ["theme.theme", "theme.accentColor", "theme.density"] {
            let name = match name {
                "theme.theme" => web!("theme.theme"),
                "theme.accentColor" => web!("theme.accentColor"),
                _ => web!("theme.density"),
            };
            let all = within(&t, Role::RadioGroup, name);
            assert!(all.len() > 1, "{name}");
            let on = |i: &&crate::accessibility::Item| i.node.toggled() == Some(Toggled::True);
            assert!(all.into_iter().filter(on).count() <= 1, "{name}");
        }
        let code = Target::Looks(Knob::Code(0));
        let at = c.settings_layout().items;
        let at = at.iter().position(|i| i.target == code).unwrap();
        let field = |c: &ChatScene| {
            let node = tree(c).items.into_iter();
            let mut node = node.filter(|i| *i.target() == Access::Setting(at));
            node.next().unwrap().node
        };
        assert_eq!(field(&c).invalid(), None);
        c.appearance.focus = Some(code);
        c.event(Event::Key(Key::SelectAll), 0);
        c.event(Event::Text("zielony".into()), 0);
        let field = field(&c);
        assert_eq!(field.invalid(), Some(accesskit::Invalid::True));
        assert_eq!(field.description(), Some(web!("theme.colorHexHint")));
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
