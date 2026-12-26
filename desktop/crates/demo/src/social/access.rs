//! Friends and messages in the accessibility tree: the controls in their hit
//! order, named as the web client names them, the open step's words and the
//! conversation's history. A typed PIN or code never enters the tree; a
//! code shown on a step's card is read, as on web.
use super::talk::RowPart;
use super::*;
use crate::accessibility::groups::Groups;
use crate::accessibility::live::{Line, Log, Place, TAIL};
use crate::accessibility::parts::Part as Area;
use crate::accessibility::states::{current, refuse};
use crate::accessibility::typed::Wrap;
use crate::accessibility::{Snapshot, Target};
use crate::chat_ops::ActivityLayer;
use crate::chat_ops::agenda::picker::Part;
use crate::chat_ops::agenda::when::Spot;
use crate::inline::access::{headed, spoken};
use crate::shell::into_view_beside;
use crate::transcript::access::{attached, file_words, word};
use accesskit::{HasPopup, Live, Node, Role, Toggled};
mod parts;
use parts::Sides;

/// What is read next of the messages side.
enum Step {
    /// The conversation's row, and what it scrolls in.
    Message(usize, Rect),
    /// A control by its place in the hit list, and whether it stands among
    /// the messages.
    Control(usize, bool),
}

/// Icon buttons carry a glyph name where a label would be; it is never read.
fn glyph(label: &str) -> bool {
    label.is_empty()
        || label.starts_with(|c: char| c.is_ascii_lowercase())
            && label.chars().all(|c| c.is_ascii_alphanumeric())
}

impl Panel {
    /// A message's words and its files, after its author and the time when
    /// `whose` asks for them.
    fn spoken(&self, message: &Message, whose: bool) -> String {
        let mut body = if message.encrypted.is_some() && !message.decrypted {
            sealed_words().to_owned()
        } else {
            spoken(&message.content)
        };
        let private = message.downloads().map(|(name, _)| file_words(name));
        for file in private.chain(message.plain_files().map(|f| attached(&f))) {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(&file);
        }
        if whose {
            let time = stellarr_client::chat_ops::agenda::clock::stamp(&message.created_at);
            headed(&[&message.author.display_name, &time], &body)
        } else {
            body
        }
    }
}

impl ChatScene {
    /// Whether the tree reads the panel. Layers it does not describe yet
    /// (the scheduled list, a person's card, the gallery and an activity
    /// alone or in the room) leave the tree empty, as they do over a channel.
    fn social_readable(&self) -> bool {
        self.social.open
            && !self.appearance.open
            && self.shell.card.is_none()
            && !self.gallery_open()
            && !self.shell.share_warning
            && !self.stage_fullscreen()
            && !matches!(
                self.activity_layer(),
                ActivityLayer::Alone | ActivityLayer::Room
            )
    }

    pub(crate) fn accessible_social(&self, tree: &mut Snapshot) {
        if !self.social_readable() {
            return;
        }
        self.accessible_dm_emoji(tree);
        // The sheet behind the phone's plus is modal.
        if self.accessible_command_sheet(tree) {
            return;
        }
        let p = &self.social;
        let window = Rect::new(0, 0, self.geometry.w, self.geometry.h);
        if p.security.is_some()
            && let Some((title, detail, code)) = p.words()
        {
            let mut node = Node::new(Role::Dialog);
            node.set_label(title);
            node.set_description(detail);
            node.set_modal();
            tree.push(Target::Read, window, node, false);
            tree.enter();
            // The safety code is compared aloud and the recovery code is
            // written down, so both are read, as on web. Only the code's own
            // characters pass.
            if let Some((name, code)) = code.filter(|(_, c)| {
                c.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-')
            }) {
                for words in [name, &code] {
                    let mut node = Node::new(Role::Label);
                    node.set_value(words);
                    tree.push(Target::Read, window, node, false);
                }
            }
        }
        self.accessible_private_question(tree);
        // The time popover over the field is a modal dialog named by its
        // month, as on the web; its controls follow.
        if let (Some(when), Some(card)) = (self.dm_when(), self.dm_when_card()) {
            when.read(tree, &card, Target::TalkTime);
        }
        // The send button's menu, named as the web names it; its rows follow.
        if let Some(layout) = self.dm_menu_layout() {
            let mut node = Node::new(Role::Menu);
            node.set_label(web!("composer.schedule.menu"));
            tree.push(Target::Read, layout.card, node, false);
            tree.enter();
        }
        let ring = self.accessible_banner(tree);
        let menu = self.accessible_row_menu(tree);
        let page = tree.enter();
        let mut sides = Sides::new(page);
        let mut picked = None;
        let mut offered = false;
        let rows = self.shown_person().map(|u| self.profile_rows(u));
        let rows = rows.unwrap_or_default();
        let controls = self.social_buttons();
        let front = self.private_front();
        let mut groups = Groups::default();
        for step in self.reading_order(&controls) {
            let (i, within) = match step {
                Step::Message(i, clip) => {
                    groups.turn(tree, None);
                    self.go_to_side(tree, &mut sides, Area::Log);
                    if let Some(front) = &front {
                        self.accessible_message(tree, front, i, &[]);
                        self.accessible_pictures(tree, front, i, clip);
                        self.accessible_notes(tree, front, i);
                    }
                    continue;
                }
                Step::Control(i, within) => (i, within),
            };
            let (b, r, label) = &controls[i];
            // Read with their popover.
            if matches!(b, Button::When(_)) {
                continue;
            }
            groups.turn(tree, self.tools_of(b, label));
            use Button::{Browse, Emoji, Input, Write};
            if self.dm_composing() && matches!(b, Browse | Emoji | Input | Write(_)) {
                self.go_to_side(tree, &mut sides, self.talk_side());
                // The commands stand over the row they are written in.
                if !std::mem::replace(&mut offered, true) {
                    picked = self.accessible_suggestions(tree);
                }
            }
            // A command stands in the field in place of the draft.
            if *b == Button::Input && self.accessible_arguments(tree, picked) {
                continue;
            }
            let Some(r) = r.intersection(window) else {
                continue;
            };
            let area = self.side_of(b, r);
            let mut rows = rows.iter().filter(|_| area == Area::Profile);
            let row = rows.find(|row| row.button == *b);
            let Some(name) = self.social_name(b, label) else {
                continue;
            };
            let role = match b {
                Button::Tab(t) if *t != Tab::Add => Role::Tab,
                Button::Input if p.security.is_some() => Role::PasswordInput,
                Button::Input if p.conversation.is_none() && p.home.tab != Tab::Add => {
                    Role::SearchInput
                }
                Button::Input if self.dm_composing() => Role::MultilineTextInput,
                Button::Input => Role::TextInput,
                Button::SendLater(_) => Role::MenuItem,
                Button::Find => Role::SearchInput,
                Button::Saved => Role::CheckBox,
                Button::Row(id, RowPart::Clip(n, part)) => match p.private_file(id, *n) {
                    Some(f) => self.clip_words(f, *part).1,
                    None => continue,
                },
                Button::Row(_, RowPart::Card(_)) | Button::Operator => Role::Link,
                Button::Row(_, RowPart::Picture(_)) => Role::Image,
                _ if row.is_some_and(|row| row.switch.is_some()) => Role::Switch,
                _ => Role::Button,
            };
            // Typing goes to the field while nothing else holds the focus.
            let focused = match b {
                Button::Input if p.conversation.is_none() && p.security.is_none() => p.home.typing,
                Button::Input => {
                    (p.home.focus.is_none() && self.field_has_keys() && !self.grid_has_keys()
                        || p.home.focus == Some(Button::Input))
                        && !p.home.find
                }
                Button::SendLater(i) => self.dm_menu().is_some_and(|m| m.cursor == *i),
                Button::Find => {
                    p.home.find && p.home.focus.as_ref().is_none_or(|f| *f == Button::Find)
                }
                _ => p.home.focus.as_ref() == Some(b),
            };
            // The answers stand in the call's card and what a friend's menu
            // offers in the menu, the rest beside them.
            let place = (b, r, area);
            match b {
                Button::Answer | Button::Run(Op::Decline(_)) => tree.leave(ring),
                _ if menu.is_some() && self.in_row_menu(b, r) => tree.leave(menu),
                _ if within => self.go_to_side(tree, &mut sides, Area::Log),
                _ => self.words_before(tree, &mut sides, place),
            }
            if let Button::Footer(c) = b
                && let Some((r, line)) = self.dock_words(*c, r)
            {
                tree.plain(Target::Read, r, line);
            }
            if let Button::Row(id, RowPart::Word(stop)) = b {
                if let Some((row, lit)) = self.talk_word(id, *stop) {
                    word(tree, Target::Social(i), r, row, *stop, focused, lit);
                }
                continue;
            }
            groups.hold(tree, r);
            let node = tree.control(Target::Social(i), r, role, &name, focused);
            match b {
                Button::Tab(t) if *t != Tab::Add => {
                    node.set_selected(p.conversation.is_none() && p.home.tab == *t)
                }
                Button::Exit => current(node, true),
                Button::Friends => current(node, p.conversation.is_none()),
                Button::Run(Op::Read(id, None)) => {
                    current(node, p.current().is_some_and(|c| &c.id == id))
                }
                Button::Drawer => node.set_expanded(p.home.drawer),
                Button::Write(Control::Format) => node.set_expanded(p.format),
                Button::Write(c) => self.code_state(*c, node),
                Button::Browse if p.as_code() => self.code_state(Control::Attach, node),
                Button::Browse => {
                    node.set_has_popup(if self.phone_row() {
                        HasPopup::Dialog
                    } else {
                        HasPopup::Listbox
                    });
                    node.set_expanded(self.plus_open());
                }
                Button::Who => node.set_expanded(self.profile_open()),
                Button::Profile(_) if *label == "channelPanel" => {
                    node.set_toggled(Toggled::from(self.profile_open()))
                }
                Button::Chat => node.set_toggled(Toggled::from(self.chat_open())),
                Button::Call => node.set_toggled(Toggled::from(self.in_this_call())),
                Button::Camera => node.set_toggled(Toggled::from(self.camera_on())),
                Button::Saved => {
                    node.set_toggled(Toggled::from(p.saved));
                    if p.pending {
                        node.set_disabled()
                    } else {
                        node.add_action(accesskit::Action::Click)
                    }
                }
                Button::Refused(_) => node.set_description(web!("voiceError.titleEncryption")),
                Button::Row(id, RowPart::Clip(n, part)) => {
                    if let Some(f) = p.private_file(id, *n) {
                        self.clip_node(node, f, *part)
                    }
                }
                Button::Row(id, RowPart::Fetch(n)) => {
                    if let Some(f) = p.private_file(id, *n) {
                        self.save_node(node, &f.id)
                    }
                }
                Button::Chip(n, _) => {
                    if let Some(about) = self.chip_words(*n) {
                        node.set_description(about)
                    }
                }
                // Web: the send button offers its menu wherever the field
                // can schedule; open, the menu is all a reader is given.
                Button::Submit => {
                    if self.dm_schedule_place().is_some() {
                        node.set_has_popup(HasPopup::Menu);
                        node.set_expanded(false);
                    }
                    if p.sending() {
                        node.set_busy();
                        node.set_disabled();
                    }
                }
                Button::Footer(c) => {
                    if let Some((_, Some(about))) = self.footer_words(*c) {
                        node.set_description(about)
                    }
                    self.call_state(*c, node);
                    if !self.opens_panel(*c, node) && *c == Control::Directory {
                        node.set_expanded(self.launcher_open());
                    }
                }
                _ => {}
            }
            if let Some(about) = self.social_about(b) {
                node.set_description(about);
            }
            if let Some(row) = row {
                if !row.detail.is_empty() {
                    node.set_description(row.detail.as_str());
                }
                if let Some(on) = row.switch {
                    node.set_toggled(Toggled::from(on));
                    node.add_action(accesskit::Action::Click);
                }
            }
            match b {
                Button::Input => {
                    if let Some(why) = p.field_refusal().or_else(|| p.invite_refusal()) {
                        refuse(node, &why)
                    }
                }
                Button::Row(_, RowPart::Author(_)) => node.set_has_popup(HasPopup::Dialog),
                Button::Row(_, RowPart::More) => {
                    node.set_has_popup(HasPopup::Dialog);
                    node.set_expanded(false);
                }
                Button::Row(_, RowPart::Picture(_)) => node.add_action(accesskit::Action::Click),
                Button::Profile(_) if *label != "channelPanel" => {
                    node.set_has_popup(HasPopup::Dialog)
                }
                Button::Near(_) => node.set_has_popup(HasPopup::Dialog),
                Button::Menu(id) => {
                    node.set_has_popup(HasPopup::Dialog);
                    node.set_expanded(p.friends.menu.as_ref() == Some(id));
                }
                _ => {}
            }
            // A PIN or a recovery code goes into the same field and is left
            // out: only a message, a search and a name are read.
            let typed = match b {
                Button::Input if self.dm_composing() => {
                    let area = self.social_area();
                    let text = self.dm_row(area.x, area.width).text;
                    Some((&p.field, Wrap::Message(text, self.dm_hand())))
                }
                Button::Input if p.security.is_some() || p.conversation.is_some() => None,
                Button::Input if p.home.tab == Tab::Add => Some((&p.friends.add, Wrap::One)),
                Button::Input => Some((&p.home.query, Wrap::One)),
                Button::Find => Some((&p.home.recent, Wrap::One)),
                _ => None,
            };
            if let Some((draft, wrap)) = typed {
                tree.typed(draft, wrap);
            }
            if *b == Button::Input {
                if p.as_code() {
                    let told = crate::code::head::told(&p.field);
                    tree.items.last_mut().unwrap().node.set_description(told);
                }
                tree.leads(picked);
            }
            if !within {
                self.words_after(tree, &mut sides, place);
            }
        }
        groups.turn(tree, None);
        // Over a question there is a call coming in at most.
        if p.friends.ask.is_some() {
            return tree.leave(None);
        }
        self.nobody_near(tree, &mut sides);
        // A note in place of the composer says why writing waits.
        if p.security.is_none()
            && let Some((text, _)) = self.composer_off()
            && !text.is_empty()
            && let Some((r, _)) = self.composer_off_layout()
        {
            self.go_to_side(tree, &mut sides, self.talk_side());
            let mut node = Node::new(Role::Label);
            node.set_value(text);
            tree.push(Target::Read, r, node, false);
        }
        tree.leave(None);
        // One live line: the step's warning, else the panel's notice. Both
        // are our own words.
        let (notice, live): (std::borrow::Cow<str>, _) = if p.security.is_some() && p.differs() {
            (web!("e2ee.safety.mismatch").into(), Live::Assertive)
        } else if p.security.is_some() {
            (p.refusal(), Live::Assertive)
        } else {
            (p.notice.into(), Live::Polite)
        };
        if !notice.is_empty() {
            // No place of its own, so it lies over nothing that is pointed at.
            tree.notice(Rect::new(0, 0, 0, 0), &notice, live);
        }
        let unsent = self.dm_told();
        if !unsent.is_empty() && self.dm_composing() {
            tree.live(Line::Refusal, unsent, Live::Assertive);
        }
        if let Some(why) = self.call_refused().filter(|_| p.security.is_none()) {
            let words = format!("{}\n{why}", web!("voiceError.titleEncryption"));
            tree.live(Line::Uncalled, words, Live::Assertive);
        }
        // What became of an invitation, as the add page draws it.
        if let Some((answer, who)) = &p.friends.answer
            && p.conversation.is_none()
            && p.home.tab == Tab::Add
        {
            let live = if *answer == stellarr_client::social::Invite::Sent {
                Live::Polite
            } else {
                Live::Assertive
            };
            tree.live(Line::Invite, friends::invite_text(*answer, who), live);
        }
    }

    /// The end of the open conversation, as far as arrivals are told from it.
    pub(crate) fn dm_log(&self) -> Option<Log> {
        let p = &self.social;
        let (id, page) = p.conversation.as_ref()?;
        let from = page.messages.len().saturating_sub(TAIL);
        let told = |m: &Message| p.note_words(&m.id).unwrap_or_else(|| p.spoken(m, true));
        Some(Log {
            place: Place::Direct(id.clone()),
            rows: page.messages[from..]
                .iter()
                .map(|m| (m.id.clone(), told(m)))
                .collect(),
        })
    }

    /// The controls in the keyboard's order, and the open conversation's
    /// messages as far as they show, each with what is pressed in it after
    /// it: under the header, before the field, as on the web. No messages
    /// while a card or a menu lies over them.
    fn reading_order(&self, controls: &[(Button, Rect, &'static str)]) -> Vec<Step> {
        let buttons: Vec<_> = controls.iter().map(|(b, ..)| b).collect();
        let mut rest = super::keys::field_order(&buttons, self.dm_composing());
        let covered = self.rail_only() || self.talk_covered() || self.social.security.is_some();
        let Some(front) = self.private_front().filter(|_| !covered) else {
            return rest.into_iter().map(|k| Step::Control(k, false)).collect();
        };
        let mut rows = vec![];
        for i in front.timeline.visible() {
            rows.push(Step::Message(i, front.view));
            let id = front.messages[i].private().map(|p| p.id());
            let notice = self.notice_controls(i);
            rest.retain(|&k| {
                let (b, r, _) = &controls[k];
                let own = match b {
                    Button::Row(of, _) => Some(of) == id,
                    // The note in place of the field may offer the same.
                    b => (notice.iter())
                        .any(|(own, at, _)| own == b && at.intersection(front.view) == Some(*r)),
                };
                if own {
                    rows.push(Step::Control(k, true));
                }
                !own
            });
        }
        // The one way to write again stands in place of the field.
        let off = self.composer_off().and_then(|(_, act)| act);
        let off = off.as_ref().map(|(b, _)| b);
        let after = |b: &Button| {
            use Button::*;
            let own = matches!(b, Latest | ShowScheduled | Browse | Emoji | Chip(..));
            own || matches!(b, Write(_)) || Some(b) == off
        };
        let at = rest.iter().position(|&k| after(buttons[k]));
        let at = at.unwrap_or(rest.len());
        let tail = rest.split_off(at);
        let control = |k| Step::Control(k, false);
        let mut order: Vec<_> = rest.into_iter().map(control).collect();
        order.extend(rows);
        order.extend(tail.into_iter().map(control));
        order
    }
    /// Whose messages the open conversation has.
    pub(crate) fn talk_name(&self) -> Option<&str> {
        Some(self.social.current()?.peer.display_name.as_str())
    }

    fn camera_on(&self) -> bool {
        self.in_this_call() && self.voice.as_ref().is_some_and(|v| v.camera())
    }

    /// The name a control is read by: its label, or for an icon button the
    /// web client's name for it. None leaves the control out: the scrim, a
    /// face that only enlarges and anything with nothing to call it.
    pub(super) fn social_name(&self, b: &Button, label: &'static str) -> Option<String> {
        let p = &self.social;
        let person = |id: &str| -> String {
            p.user(id)
                .map(|u| u.display_name.clone())
                .unwrap_or_default()
        };
        let asker = |request: &str| -> String {
            p.list
                .requests
                .iter()
                .find(|r| r.id == request)
                .map(|r| r.user.display_name.clone())
                .unwrap_or_default()
        };
        let peer = || p.current().map(|c| person(&c.peer.id)).unwrap_or_default();
        if !glyph(label) {
            return Some(label.to_owned());
        }
        Some(match b {
            Button::Scrim | Button::Card => return None,
            // Read as the server rail reads its footer.
            Button::Footer(c) => self.footer_words(*c)?.0,
            Button::Back | Button::HideProfile | Button::Dismiss => web!("common.close").into(),
            Button::Chat => self.chat_name(),
            Button::HideChat => web!("dm.closeChat").into(),
            Button::Exit => web!("shell.friendsAndMessages").into(),
            Button::Server(i) => self.shell.servers.get(*i)?.clone(),
            Button::Friends => web!("friends.title").into(),
            Button::Find => web!("shell.findConversation").into(),
            Button::Input if p.conversation.is_none() && p.home.tab == Tab::Add => {
                web!("friends.username").into()
            }
            Button::Input if p.conversation.is_none() => web!("friends.searchFriends").into(),
            // Web: the field is named by its placeholder.
            Button::Input => {
                let name = peer();
                tr_fmt!(
                    "Napisz do @{name}",
                    "Message @{name}",
                    "Nachricht an @{name}"
                )
            }
            Button::Submit if p.sending() => web!("composer.sending").into(),
            Button::Submit if !p.files_up() => web!("composer.waitForAttachments").into(),
            Button::Submit if self.dm_later_at().is_some() => web!("composer.schedule.send").into(),
            Button::Submit => web!("composer.send").into(),
            Button::DropTime => web!("composer.schedule.remove").into(),
            Button::When(Spot::Pick(Part::Grid)) => self.dm_when_day()?,
            Button::SendLater(i) => self.dm_menu()?.name(*i)?,
            Button::Emoji => web!("emoji.open").into(),
            Button::Write(c) => crate::composer::writing_name(*c)?.into(),
            Button::ShowScheduled => web!("scheduled.bar.show").into(),
            Button::Browse if p.as_code() => web!("composer.addAttachment").into(),
            Button::Browse => web!("composer.commands.open").into(),
            Button::Drawer => web!("dm.showConversations").into(),
            Button::Who => peer(),
            Button::Profile(_) if label == "channelPanel" => self.dm_title(b)?.into(),
            Button::Operator => p.operator_page()?.0,
            Button::Profile(id) => person(id),
            Button::Near(id) => {
                let name = person(id);
                tr_fmt!("Profil: {name}", "Profile: {name}", "Profil: {name}")
            }
            Button::Call | Button::Refused("phone") if self.in_this_call() => {
                let name = peer();
                tr_fmt!(
                    "Rozmowa z {name} jest połączona",
                    "Your call with {name} is connected",
                    "Ihr Anruf bei {name} ist verbunden"
                )
            }
            Button::Call | Button::Refused("phone") => {
                let name = peer();
                tr_fmt!("Zadzwoń do {name}", "Call {name}", "{name} anrufen")
            }
            Button::Camera | Button::Refused(_) if self.camera_on() => {
                web!("voiceBar.cameraStop").into()
            }
            Button::Camera | Button::Refused(_) => web!("voiceBar.cameraStart").into(),
            Button::Menu(id) => {
                let name = person(id);
                tr_fmt!(
                    "Więcej działań: {name}",
                    "More actions: {name}",
                    "Weitere Aktionen: {name}"
                )
            }
            Button::CallPerson(id) => {
                let name = person(id);
                tr_fmt!("Zadzwoń do {name}", "Call {name}", "{name} anrufen")
            }
            Button::Run(Op::Open(id)) | Button::WriteNear(id) => {
                let name = person(id);
                tr_fmt!("Napisz do {name}", "Write to {name}", "{name} schreiben")
            }
            Button::Run(Op::Accept(r)) => {
                let name = asker(r);
                tr_fmt!(
                    "Przyjmij zaproszenie od {name}",
                    "Accept invite from {name}",
                    "Akzeptieren Sie die Einladung von {name}"
                )
            }
            Button::Run(Op::Dismiss(r)) => {
                let name = asker(r);
                tr_fmt!(
                    "Odrzuć zaproszenie od {name}",
                    "Decline invite from {name}",
                    "Einladung von {name} ablehnen"
                )
            }
            Button::Answer => web!("dm.answer").into(),
            Button::Run(Op::Decline(_)) => web!("dm.decline").into(),
            Button::Row(id, part) => return self.row_part_name(id, *part),
            Button::Run(Op::Read(id, None)) => {
                let c = p.list.conversations.iter().find(|c| &c.id == id)?;
                person(&c.peer.id)
            }
            Button::Preview(_) => tr!("Pokaż podgląd", "Show preview", "Vorschau anzeigen").into(),
            Button::Chip(n, part) => self.waiting_name(*n, *part),
            Button::ClearSearch => web!("friends.clearSearch").into(),
            Button::Latest if self.dm_missed() => web!("message.unread").into(),
            Button::Latest => web!("message.goLatest").into(),
            _ => return None,
        })
    }

    /// What a row says beside its name, in the order the web's page has it.
    fn social_about(&self, b: &Button) -> Option<String> {
        let p = &self.social;
        let lock = |c: &Conversation| self.wears_lock(c).then(|| web!("e2ee.lock").to_owned());
        let words: Vec<String> = match b {
            Button::Run(Op::Read(id, None)) => {
                let c = p.list.conversations.iter().find(|c| c.id == *id)?;
                let call = self.dm_in_call(id);
                let state = p.state_of(c);
                let mark = if c.unread > 0 {
                    Some(format!("{}{}", c.unread, web!("shell.unreadConversation")))
                } else {
                    call.then(|| web!("shell.activeCall").into())
                };
                let last = c.last_message.as_ref();
                let ago = last.map(|m| stellarr_client::social::short_ago(&m.created_at));
                let said = [Some(state.into()), ago, Some(self.preview(c, call)), mark];
                lock(c)
                    .into_iter()
                    .chain(said.into_iter().flatten())
                    .collect()
            }
            Button::Who => {
                let c = p.current()?;
                let state = p.state_of(c);
                [state.to_owned()].into_iter().chain(lock(c)).collect()
            }
            Button::Profile(id) if p.conversation.is_none() => {
                let row = p.matches().into_iter().find(|row| row.user.id == *id)?;
                let handle = if row.user.is_bot() {
                    bot::tag().to_owned()
                } else {
                    format!("@{}", row.user.username)
                };
                vec![handle, self.state_line(&row)]
            }
            Button::Near(id) => vec![self.nearby_line(p.user(id)?)],
            _ => return None,
        };
        let words: Vec<_> = words.into_iter().filter(|w| !w.is_empty()).collect();
        (!words.is_empty()).then(|| words.join(", "))
    }

    /// Moves the keyboard focus to the control at `i`. The field takes no focus of its own: typing reaches it while nothing else
    /// holds the focus.
    pub(crate) fn social_focus(&mut self, i: usize) -> bool {
        if !self.social_readable() {
            return false;
        }
        let Some((b, ..)) = self.social_buttons().into_iter().nth(i) else {
            return false;
        };
        self.give_field_keys(b == Button::Input);
        let p = &mut self.social;
        match b {
            Button::Scrim | Button::Card => return false,
            Button::Row(_, part) if !part.stop() => return false,
            Button::SendLater(i) => {
                if let Some(menu) = p.later.menu.as_deref_mut() {
                    menu.cursor = i;
                }
            }
            Button::Input if p.conversation.is_some() || p.security.is_some() => {
                p.home.find = false;
                p.home.focus = None;
            }
            b => {
                self.focus_on(b.clone());
                self.bring_in(&b, into_view_beside)
            }
        }
        self.social.hover = None;
        true
    }
    /// The same of a control or a day of the popover that picks a time.
    pub(crate) fn talk_time_focus(&mut self, spot: Spot) -> bool {
        let when = self.social.later.when.as_deref_mut();
        when.is_some_and(|when| when.aim(spot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::Item;
    use crate::social::tests::{chat, friends, page, state};
    use stellarr_client::social::{Encryption, Secret};

    fn tree(scene: &ChatScene) -> Snapshot {
        Snapshot::new(1., None, Some(scene))
    }
    fn words(item: &Item) -> String {
        [
            item.node.label(),
            item.node.value(),
            item.node.description(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
    }
    fn named<'a>(tree: &'a Snapshot, name: &str) -> &'a Item {
        tree.items
            .iter()
            .find(|i| i.node.label() == Some(name))
            .unwrap_or_else(|| panic!("{name}"))
    }
    /// The code a step shows, read after its name.
    fn read_code<'a>(tree: &'a Snapshot, name: &str) -> Option<&'a str> {
        let mut read = tree.items.iter().map(|i| i.node.value());
        read.find(|words| *words == Some(name))?;
        read.next()?
    }
    fn clean(tree: &Snapshot) -> bool {
        tree.items.iter().all(|i| !words(i).contains("CANARY"))
    }
    /// Focus from the tree, then Enter, as the window does for a click.
    fn press(scene: &mut ChatScene, name: &str) {
        let t = tree(scene);
        let item = named(&t, name);
        assert!(item.focus(None, Some(&mut *scene)), "{name}");
        scene.event(item.press(), 0);
    }

    #[test]
    fn a_day_is_picked_from_the_month_over_a_private_field() {
        crate::language::sign_in(crate::language::Locale::Pl);
        let mut scene = crate::social::composer::dm_plain(1280, 800);
        scene.event(Event::Text("Do jutra".into()), 0);
        let when = crate::chat_ops::agenda::when::When::sample();
        scene.social.later.when = Some(Box::new(when));
        press(&mut scene, "czwartek, 24 grudnia 2026");
        let t = tree(&scene);
        assert!(named(&t, "czwartek, 24 grudnia 2026").focused);
        // An arrow that leads nowhere is there all the same.
        let back = named(&t, web!("composer.schedule.previousMonth"));
        assert!(back.node.is_disabled());
        press(&mut scene, web!("common.cancel"));
        assert!(scene.dm_when().is_none());
    }

    #[test]
    fn friends_read_as_web_names_them_and_a_tab_selects_on_click() {
        let mut scene = chat();
        scene.resize(1280, 720);
        scene.open_social();
        scene.take_action();
        let mut list = friends();
        list.friends[1].user.display_name = "zofia.example".into();
        scene.social_result(View::List(list));
        let t = tree(&scene);
        // Every node has a name, and no glyph stands in for one.
        assert!(
            t.items
                .iter()
                .filter(|i| matches!(i.target(), Target::Social(_)))
                .all(|i| !glyph(i.node.label().unwrap_or_default()))
        );
        assert!(t.items.iter().any(|i| words(i).contains("zofia.example")));
        let online = named(&t, web!("friends.tabOnline"));
        assert_eq!(online.node.role(), Role::Tab);
        assert_eq!(online.node.is_selected(), Some(true));
        let search = named(&t, web!("friends.searchFriends"));
        assert_eq!(search.node.role(), Role::SearchInput);
        assert!(!search.focused, "nothing has the keyboard at first");
        assert_eq!(search.node.value(), Some(""));
        // A row's buttons carry the person's name, as on web.
        let maja: Vec<&str> = t
            .items
            .iter()
            .filter_map(|i| i.node.label())
            .filter(|l| l.contains("Maja Nowak"))
            .collect();
        assert!(maja.len() >= 4, "{maja:?}");
        // Her conversation says what is drawn on its row, and her own row
        // what stands under her name.
        let row = format!(
            "{}, {}, {}, 2{}",
            web!("e2ee.lock"),
            web!("presence.online"),
            web!("dm.firstMessage"),
            web!("shell.unreadConversation")
        );
        for about in [row.as_str(), "@maja, W górach"] {
            let says = |i: &&Item| i.node.description() == Some(about);
            let item = t.items.iter().find(says).expect(about);
            assert_eq!(item.node.label(), Some("Maja Nowak"));
        }
        press(&mut scene, web!("friends.tabAll"));
        assert!(scene.social.home.tab == Tab::All);
        let t = tree(&scene);
        let all = named(&t, web!("friends.tabAll"));
        assert_eq!(all.node.is_selected(), Some(true));
        assert_eq!(
            named(&t, web!("friends.tabOnline")).node.is_selected(),
            Some(false)
        );
        // Typing after the field is focused from the tree reaches the field.
        let search = named(&t, web!("friends.searchFriends"));
        assert!(search.focus(None, Some(&mut scene)));
        assert!(named(&tree(&scene), web!("friends.searchFriends")).focused);
        scene.event(Event::Text("ma".into()), 0);
        assert_eq!(scene.social.home.query.body, "ma");
        let t = tree(&scene);
        let search = named(&t, web!("friends.searchFriends"));
        assert_eq!(search.node.value(), Some("ma"));
    }

    /// The part an item stands in, by the name the web gives it, and the
    /// parts around that one.
    fn around<'a>(tree: &'a Snapshot, item: &Item) -> Vec<&'a str> {
        let mut at = item.inside;
        let mut names = vec![];
        while let Some(i) = at {
            names.push(tree.items[i].node.label().unwrap_or_default());
            at = tree.items[i].inside;
        }
        names
    }

    #[test]
    fn the_messages_side_is_read_part_by_part_with_its_headings() {
        let mut scene = chat();
        scene.resize(1280, 720);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(friends()));
        let t = tree(&scene);
        let place = |name| around(&t, named(&t, name));
        assert_eq!(
            place(web!("shell.findConversation")),
            [web!("shell.friendsAndMessages")]
        );
        assert_eq!(
            place(web!("friends.tabAll")),
            [web!("friends.tabListLabel"), ""]
        );
        assert_eq!(
            place(web!("friends.searchFriends")),
            [web!("friends.tabOnline"), ""]
        );
        // The list's heading counts what the list holds.
        let count = scene.social.matches().len();
        let heading = named(&t, &format!("{} {count}", web!("friends.tabOnline")));
        assert_eq!(heading.node.role(), Role::Heading);
        // Each part is there once.
        let part = |i: &&Item| matches!(i.target(), Target::Part(_));
        for item in t.items.iter().filter(part) {
            let same = t.items.iter().filter(|i| i.target() == item.target());
            assert_eq!(same.count(), 1, "{:?}", item.node.label());
        }

        // A search that finds nobody says so.
        let search = named(&t, web!("friends.searchFriends"));
        assert!(search.focus(None, Some(&mut scene)));
        scene.event(Event::Text("zzz".into()), 0);
        let nobody = scene.empty_words().0;
        let t = tree(&scene);
        assert!(t.items.iter().any(|i| i.node.value() == Some(nobody)));
    }

    #[test]
    fn a_refused_call_is_told_at_once_and_its_reason_closes() {
        let mut scene = chat();
        scene.resize(1280, 720);
        scene.voice = Some(stellarr_client::voice::fixture());
        scene.open_social();
        scene.take_action();
        let mut list = friends();
        list.conversations[0].encryption = Some(Encryption {
            state: "requested".into(),
            requested_by_id: Some("leon".into()),
            enabled_at: None,
            current_epoch_id: None,
        });
        // Encrypted before, and not agreed to go on without it.
        list.conversations[0].held = true;
        scene.social_result(View::Conversation(list, "dm".into(), page(false)));
        scene.take_action();
        let told = |scene: &ChatScene| {
            let t = tree(scene);
            let line = |i: &&Item| *i.target() == Target::Live(Line::Uncalled);
            t.items.iter().find(line).map(|i| i.node.live())
        };
        assert!(told(&scene).is_none());
        press(&mut scene, web!("voiceBar.cameraStart"));
        assert_eq!(told(&scene), Some(Some(Live::Assertive)));
        press(&mut scene, web!("common.close"));
        assert!(told(&scene).is_none());
    }

    #[test]
    fn the_send_button_says_that_a_message_is_on_its_way() {
        let mut scene = chat();
        scene.resize(1280, 720);
        scene.voice = Some(stellarr_client::voice::fixture());
        scene.open_social();
        scene.take_action();
        let mut list = state();
        list.conversations[0].encryption = Some(Encryption {
            state: "off".into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        scene.social_result(View::Conversation(list, "dm".into(), page(true)));
        scene.give_field_keys(true);
        scene.take_action();
        scene.event(Event::Text("Będę o ósmej".into()), 0);
        let t = tree(&scene);
        let send = named(&t, web!("composer.send"));
        assert!(!send.node.is_busy() && !send.node.is_disabled());
        // The tools at the field and in the header are toolbars.
        let around = |name| around(&t, named(&t, name))[0];
        assert_eq!(around(web!("emoji.open")), web!("composer.moreActions"));
        assert_eq!(around(web!("voiceBar.cameraStart")), web!("dm.toolbar"));
        scene.event(Event::Key(Key::Enter), 0);
        let t = tree(&scene);
        let send = named(&t, web!("composer.sending"));
        assert!(send.node.is_busy() && send.node.is_disabled());
        // It did not go: told at once, and the button sends again.
        scene.social_result(View::Error("offline"));
        let t = tree(&scene);
        assert!(!named(&t, web!("composer.send")).node.is_busy());
        let told = (t.items.iter()).find(|i| *i.target() == Target::Live(Line::Refusal));
        let told = &told.expect("the refusal").node;
        assert_eq!(told.live(), Some(Live::Assertive));
    }

    #[test]
    fn a_draft_and_a_shown_code_are_read_and_a_typed_code_is_not() {
        let mut scene = chat();
        scene.resize(1280, 720);
        scene.open_social();
        scene.take_action();
        let mut list = state();
        list.conversations[0].encryption = Some(Encryption {
            state: "off".into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        scene.social_result(View::Conversation(list, "dm".into(), page(true)));
        scene.give_field_keys(true);
        assert!(scene.social.editable());
        scene.event(Event::Text("Będę o ósmej".into()), 0);
        let t = tree(&scene);
        // The history is read: whose, when and what.
        assert!(t.items.iter().any(|i| {
            let said = i.node.value().unwrap_or_default();
            said.starts_with("Maja Nowak, ")
                && said.ends_with(": Tych z poranka nad Czarnym Stawem.")
        }));
        let composer = t
            .items
            .iter()
            .find(|i| i.node.role() == Role::MultilineTextInput)
            .expect("composer");
        assert!(composer.focused);
        assert_eq!(composer.node.value(), Some("Będę o ósmej"));
        // The name in the header raises the profile.
        assert!(
            t.items.iter().any(|i| {
                i.node.label() == Some("Maja Nowak") && i.node.is_expanded().is_some()
            })
        );

        // The locked conversation opens its card from the tree.
        let mut scene = chat();
        scene.resize(1280, 720);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        scene.take_action();
        press(&mut scene, web!("e2ee.composer.unlock"));
        assert!(matches!(scene.social.security, Some(Security::Unlock)));
        assert_eq!(scene.take_action(), Some(Action::Social(Op::BackupState)));
        scene.event(Event::Text("CANARY-1234".into()), 0);
        assert_eq!(scene.social.field.body, "CANARY-1234");
        let t = tree(&scene);
        assert!(clean(&t));
        assert!(t.items.iter().any(|i| i.node.role() == Role::Dialog));
        let field = t
            .items
            .iter()
            .find(|i| i.node.role() == Role::PasswordInput)
            .expect("field");
        assert!(field.focused && field.node.value().is_none());

        // A new recovery code is shown to be saved, so it is read as on
        // web; the code typed before is gone and its box ticks.
        scene.social.field = Default::default();
        let shown = "ABCDEF12-".repeat(7) + "ABCDEF12";
        scene.social.security = Some(Security::Backup(Secret::new(shown.clone())));
        let t = tree(&scene);
        assert!(clean(&t));
        assert_eq!(
            read_code(&t, web!("e2ee.recovery.label")),
            Some(shown.as_str())
        );
        let tick = named(&t, web!("e2ee.recovery.saved"));
        assert_eq!(tick.node.role(), Role::CheckBox);
        assert_eq!(tick.node.toggled(), Some(Toggled::False));
        assert!(tick.node.supports_action(accesskit::Action::Click));
        press(&mut scene, web!("e2ee.recovery.saved"));
        assert!(scene.social.saved);
        assert_eq!(
            named(&tree(&scene), web!("e2ee.recovery.saved"))
                .node
                .toggled(),
            Some(Toggled::True)
        );
        assert!(scene.take_action().is_none(), "nothing was sent");
    }

    #[test]
    fn the_safety_code_is_read_and_its_answer_told() {
        let mut scene = chat();
        scene.resize(1280, 720);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        let code = "12345 67890 12345 67890 12345 67890 12345 67890 12345 67890 12345 67890";
        scene.social.security = Some(Security::Compare(code.into()));
        let t = tree(&scene);
        assert_eq!(read_code(&t, web!("e2ee.safety.title")), Some(code));
        press(&mut scene, web!("e2ee.safety.differ"));
        let t = tree(&scene);
        assert!(t.items.iter().any(|i| {
            i.node.role() == Role::Status && i.node.label() == Some(web!("e2ee.safety.mismatch"))
        }));
    }
}
