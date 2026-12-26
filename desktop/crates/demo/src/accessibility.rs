//! An allowlist of semantics for the current foreground surface. Never scrape
//! draw commands: they also contain background panels, secrets and drafts.
//!
//! Words are read as they are drawn, as the web's page gives them. What a
//! reader must not have is left out by the field it is in, a password, a
//! code or a key, and never by what the text looks like.
use super::*;
use accesskit::{Action as Request, HasPopup, Live, Node, Role, Toggled};
use chat_ops::ActivityLayer;
use groups::Groups;
use parts::Part;

pub(crate) mod groups;
pub(crate) mod live;
pub(crate) mod parts;
pub(crate) mod states;
pub(crate) mod typed;
pub(crate) mod words;

pub(super) fn fresh_scope() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(PartialEq)]
pub(super) enum Target {
    Login(usize),
    /// Words of the sign-in page beside its controls, by their place among
    /// the ones of their kind.
    LoginWords(live::Kind, usize),
    Shell(Control),
    Message(String),
    /// A line over a message: the day, the unread mark, what it answers.
    MessageLine(String, transcript::access::Line),
    /// The same two in a private conversation, whose messages a channel's
    /// operation must never find.
    Private(social::PrivateId),
    PrivateLine(social::PrivateId, transcript::access::Line),
    /// A line that speaks for itself.
    Live(live::Line),
    /// The member menu, and a stop in it by position.
    Menu,
    MenuStop(usize),
    Status,
    Panel(channel_panel::Target),
    PanelStatus,
    /// A stop of the thread reader, by its place in the reader's order.
    Thread(usize),
    /// A control of one of the thread's messages, by its row.
    ThreadEntry(Control),
    /// A name on the call stage that takes no click.
    Stage,
    /// The settings sheet, and a control of its open pane by position.
    Settings,
    Setting(usize),
    Activity(chat_ops::ActivityStop),
    /// A control of Friends and messages, by its place in the hit order.
    Social(usize),
    /// A control of the panel over the account row.
    Account(shell::AccountPart),
    /// A control of the open soundboard.
    Board(chat_ops::BoardPart),
    /// A row of another panel of the call.
    Pop(shell::Call),
    /// Words read beside the controls, never pressed.
    Read,
    /// A row of the list a slash or an "@" opens over the message field.
    Suggestion(usize),
    /// A field or a button of the command in the message field, and a stop
    /// of the sheet the phone's plus opens.
    Argument(suggestions::Part),
    CommandSheet(suggestions::Stop),
    /// The card of a new time, named by the month it shows.
    Month,
    /// A control of that card, or a day in it, over the field of a private
    /// conversation.
    TalkTime(chat_ops::agenda::when::Spot),
    /// The card of an incoming call, and its two buttons: `true` declines.
    Ringing,
    Ring(bool),
    /// A part of the window, such as its list of people.
    Part(parts::Part),
    /// A row of the list dialog.
    Tool(usize),
    /// A place in the panel of GIFs, and one in the grid of emoji.
    Gif(gifs::GifStop),
    Emoji(social::EmojiStop),
    /// A place in the inbox, and one in the list of scheduled messages.
    Notice(chat_ops::agenda::NoticeStop),
    Scheduled(chat_ops::agenda::ScheduledStop),
    EventForm(chat_ops::agenda::EventStop),
    PollForm(chat_ops::agenda::PollStop),
    /// A control of an event's window or of the list of events, by its place
    /// from the top.
    Meeting(usize),
    /// A step of a security change over the sheet, and its control by position.
    SecurityStep,
    SecurityStepControl(usize),
    /// The question before a security change, and its answers.
    SecurityQuestion(Option<crate::controls::Stop>),
    /// A dialog of the encryption pane, and its control by its place in it.
    EncryptionDialog,
    EncryptionStop(usize),
    /// Server, channel or section settings or one of their dialogs, and a
    /// control of it by its place in it.
    ServerSheet,
    SheetStop(usize),
    /// The card that frames a picture over either settings, and its controls.
    CropCard,
    CropStop(crop::Stop),
    /// The question before a message is deleted, and its buttons.
    DeleteQuestion(Option<crate::controls::Stop>),
    /// The question over the room, and its answers.
    Question(Option<crate::controls::Stop>),
    /// The question before a restart, and its answers.
    Restart(Option<crate::controls::Stop>),
    /// The phone's sheet of a message's actions, and its stops.
    ActionSheet,
    ActionStop(usize),
    /// The menu of a field, and one of its entries.
    FieldMenu(Option<usize>),
    /// A control of a person's card, by its place in the hit order.
    Card(usize),
    /// A control of the picture or video over the whole window, or an entry
    /// of the picture's menu.
    Viewer(usize),
}

#[derive(PartialEq)]
pub struct Item {
    target: Target,
    pub node: Node,
    pub focused: bool,
    identity: Option<String>,
    /// What is typed, when it is a field whose words a reader may have.
    pub typed: Option<typed::Typed>,
    /// The place of the item the arrow keys are on while this one is typed
    /// in. It stands before this one.
    pub leads: Option<usize>,
    /// The place of the dialog, menu, list or group it stands in, before it.
    pub inside: Option<usize>,
}

#[derive(PartialEq)]
pub struct Snapshot {
    pub items: Vec<Item>,
    logs: Vec<live::Log>,
    scale: f64,
    scope: (u64, usize),
    /// Where the next item stands.
    inside: Option<usize>,
}

impl Snapshot {
    pub fn new(scale: f64, login: Option<&Login>, chat: Option<&ChatScene>) -> Self {
        let mut tree = Self {
            items: Vec::new(),
            logs: Vec::new(),
            scale,
            scope: (0, 0),
            inside: None,
        };
        if let Some(login) = login {
            tree.scope.0 = login.access_scope;
            login.accessible_login(&mut tree);
            login.describe_field_menu(&mut tree);
        } else if let Some(chat) = chat {
            tree.scope = (chat.shell.access_scope, chat.active);
            chat.accessible_chat(&mut tree);
            tree.inside = None;
            chat.accessible_ring(&mut tree);
            chat.accessible_live(&mut tree);
            chat.describe_field_menu(&mut tree);
        }
        tree
    }

    /// While the app opens on another server and its outline stands for it.
    pub fn opening(scale: f64, w: u32, h: u32) -> Self {
        let mut tree = Self::new(scale, None, None);
        tree.opens(w, h);
        tree
    }
    pub(super) fn opens(&mut self, w: u32, h: u32) {
        self.notice(Rect::new(0, 0, w, h), web!("app.loading"), Live::Polite)
    }
    /// The name of the dialog or menu that everything but the live lines
    /// stands in.
    #[cfg(test)]
    pub(crate) fn around(&self) -> Option<&str> {
        let live = |i: &&Item| matches!(i.target, Target::Live(_) | Target::PanelStatus);
        let mut rest = self.items[1..].iter().filter(|i| !live(i));
        let all = rest.all(|i| i.inside.is_some());
        self.items[0].node.label().filter(|_| all)
    }

    pub fn same_scope(&self, other: &Self) -> bool {
        self.scope == other.scope
    }

    pub(super) fn push(
        &mut self,
        target: Target,
        r: Rect,
        mut node: Node,
        focused: bool,
    ) -> &mut Node {
        node.set_bounds(self.bounds(r));
        self.add(target, node, focused);
        &mut self.items.last_mut().unwrap().node
    }
    fn bounds(&self, r: Rect) -> accesskit::Rect {
        let k = self.scale;
        accesskit::Rect::new(
            r.x as f64 * k,
            r.y as f64 * k,
            (r.x as f64 + r.width as f64) * k,
            (r.y as f64 + r.height as f64) * k,
        )
    }
    /// The item at `place` covers `r`, as what it holds goes on.
    fn stretch(&mut self, place: usize, r: Rect) {
        let r = self.bounds(r);
        self.items[place].node.set_bounds(r);
    }
    fn add(&mut self, target: Target, node: Node, focused: bool) {
        self.items.push(Item {
            target,
            node,
            focused,
            identity: None,
            typed: None,
            leads: None,
            inside: self.inside,
        });
    }

    /// What is pushed from here on stands in the item pushed last: in its
    /// dialog, menu, list or group. A reader says the name of that as the
    /// keyboard comes in. What it gives back goes to `leave`, which a layer
    /// that is all there is can do without.
    pub(super) fn enter(&mut self) -> Option<usize> {
        let last = self.items.len().checked_sub(1);
        std::mem::replace(&mut self.inside, last)
    }
    /// What follows stands beside what was entered.
    pub(super) fn leave(&mut self, outer: Option<usize>) {
        self.inside = outer;
    }

    /// A node that is not a control, such as a dialog or a status line.
    pub(super) fn plain(&mut self, target: Target, r: Rect, node: Node) {
        self.push(target, r, node, false);
    }

    pub(super) fn control(
        &mut self,
        target: Target,
        r: Rect,
        role: Role,
        name: &str,
        focused: bool,
    ) -> &mut Node {
        let mut node = Node::new(role);
        node.set_label(name);
        node.add_action(Request::Focus);
        // A press starts a recording, a call or a share as a pointer's does. A
        // share still asks first, and a recording is sent by a press of its
        // own. A person in a call is carried or has a menu: a press does
        // nothing to them.
        let pressed = matches!(role, Role::Button | Role::Tab);
        if pressed && !matches!(target, Target::Shell(Control::Occupant(..))) {
            node.add_action(Request::Click);
        }
        self.push(target, r, node, focused)
    }

    /// The field pushed last leads to the item at `place`, before it.
    pub(super) fn leads(&mut self, place: Option<usize>) {
        self.items.last_mut().unwrap().leads = place;
    }

    /// The field pushed last is the web's `combobox`: it offers people after
    /// "@" and commands after a slash, `open` while the list is there.
    pub(super) fn offers(&mut self, open: bool) {
        let node = &mut self.items.last_mut().unwrap().node;
        node.set_has_popup(HasPopup::Listbox);
        node.set_expanded(open);
    }

    /// A live status line, read when its text changes.
    pub(super) fn notice(&mut self, r: Rect, text: &str, live: Live) {
        let mut node = Node::new(Role::Status);
        node.set_live(live);
        node.set_live_atomic();
        node.set_label(text);
        self.push(Target::PanelStatus, r, node, false);
    }
}

impl Item {
    pub(crate) fn target(&self) -> &Target {
        &self.target
    }
    pub fn same_target(&self, other: &Self) -> bool {
        self.target == other.target
            && self.identity == other.identity
            && (matches!(
                self.target,
                Target::Status
                    | Target::PanelStatus
                    | Target::Live(_)
                    | Target::LoginWords(..)
                    | Target::Month
            ) || self.node.label() == other.node.label())
    }
    /// The key a reader's press stands for once the item has the keyboard:
    /// Space for a box to tick, in which Enter may send the form it is in.
    pub fn press(&self) -> Event {
        if self.node.role() == Role::CheckBox {
            Event::Text(" ".into())
        } else {
            Event::Key(Key::Enter)
        }
    }
    // The host validates this item against a fresh snapshot before dispatch.
    pub fn focus(&self, login: Option<&mut Login>, chat: Option<&mut ChatScene>) -> bool {
        match (&self.target, login, chat) {
            (Target::FieldMenu(Some(i)), Some(login), _) => return login.point_field_menu(*i),
            (Target::FieldMenu(Some(i)), None, Some(chat)) => return chat.field_menu.point(*i),
            (_, Some(login), _) if login.field_menu_open() => return false,
            (_, None, Some(chat)) if chat.field_menu.is_open() => return false,
            (Target::Login(i), Some(login), _) => login.focus_login(*i),
            (Target::CropStop(stop), None, Some(chat)) => return chat.crop_focus(*stop),
            (Target::Ring(decline), None, Some(chat)) => return chat.take_ring(*decline),
            (Target::SheetStop(k), None, Some(chat)) => return chat.server_sheet_focus(*k),
            (Target::Question(Some(stop)), None, Some(chat)) => return chat.ask_focus(*stop),
            (Target::Restart(Some(stop)), None, Some(chat)) => return chat.restart_focus(*stop),
            (Target::Emoji(stop), None, Some(chat)) => return chat.focus_emoji(stop),
            // Nothing behind the sheet takes a reader's focus, or the click
            // that follows it, while the sheet holds the input.
            (_, None, Some(chat)) if chat.server_sheet_in_front() => return false,
            (Target::MenuStop(k), None, Some(chat)) => return chat.menu_focus(*k),
            (Target::Suggestion(i), None, Some(chat)) => return chat.focus_suggestion(*i),
            (Target::Argument(part), None, Some(chat)) => return chat.focus_argument(*part),
            (Target::CommandSheet(stop), None, Some(chat)) => {
                return chat.focus_command_sheet(*stop);
            }
            (Target::Tool(i), None, Some(chat)) => return chat.focus_tool(*i),
            (Target::Gif(stop), None, Some(chat)) => return chat.focus_gif(*stop),
            (Target::Notice(stop), None, Some(chat)) => return chat.focus_notice(*stop),
            (Target::Scheduled(stop), None, Some(chat)) => return chat.focus_scheduled(*stop),
            (Target::TalkTime(spot), None, Some(chat)) => return chat.talk_time_focus(*spot),
            (Target::EventForm(stop), None, Some(chat)) => return chat.focus_event_form(*stop),
            (Target::PollForm(stop), None, Some(chat)) => return chat.focus_poll_form(*stop),
            (Target::Meeting(k), None, Some(chat)) => return chat.focus_meeting(*k),
            (Target::Setting(k), None, Some(chat)) => return chat.settings_focus(*k),
            (Target::SecurityStepControl(k), None, Some(chat)) => {
                return chat.security_step_focus(*k);
            }
            (Target::SecurityQuestion(Some(stop)), None, Some(chat)) => {
                return chat.security_question_focus(*stop);
            }
            (Target::EncryptionStop(k), None, Some(chat)) => return chat.encryption_focus(*k),
            (Target::DeleteQuestion(Some(stop)), None, Some(chat)) => {
                return chat.delete_question_focus(*stop);
            }
            (Target::Account(part), None, Some(chat)) => return chat.account_focus(*part),
            (Target::ActionStop(k), None, Some(chat)) => return chat.action_sheet_focus(*k),
            (Target::Board(part), None, Some(chat)) => return chat.board_focus(*part),
            (Target::Card(k), None, Some(chat)) => return chat.card_focus(*k),
            (Target::Pop(row), None, Some(chat)) => return chat.focus_pop(*row),
            (Target::Viewer(k), None, Some(chat)) => return chat.focus_viewer(*k),
            // Nor does a control behind the question before a share.
            (Target::Shell(c), None, Some(chat)) if chat.shell.share_warning => {
                return chat.focus_share(*c);
            }
            (Target::Shell(Control::EntryMenu(k)), None, Some(chat))
                if chat.entries.menu.is_some() =>
            {
                return chat.message_menu_point(*k);
            }
            (
                Target::Shell(c @ (Control::TimeSpot(_) | Control::LaterRow(_))),
                None,
                Some(chat),
            ) => {
                return chat.channel_timing_focus(*c);
            }
            (Target::Shell(c), None, Some(chat))
                if chat.stage_panel() && !chat.menu_here() && chat.stage_has(*c) =>
            {
                chat.focus_stage(*c);
                chat.bring_read_tile(*c);
            }
            (Target::Shell(c), None, Some(chat))
                if !chat.dragging_rail()
                    && chat.preedit.is_empty()
                    && chat.shell.menu.is_none() =>
            {
                chat.emoji.rest();
                chat.blur_panel();
                chat.blur_activity();
                chat.drop_stage_keys();
                chat.focus.focused = Some(*c);
                chat.focus.pressed = None;
                chat.bring_read_row(*c);
            }
            (Target::Panel(t), None, Some(chat))
                if chat.preedit.is_empty() && chat.shell.menu.is_none() =>
            {
                chat.blur_activity();
                return chat.focus_panel(*t);
            }
            (Target::Thread(i), None, Some(chat))
                if chat.preedit.is_empty() && chat.shell.menu.is_none() =>
            {
                chat.emoji.rest();
                chat.blur_activity();
                return chat.focus_thread_stop(*i);
            }
            (Target::ThreadEntry(c), None, Some(chat))
                if chat.preedit.is_empty() && chat.shell.menu.is_none() =>
            {
                chat.emoji.rest();
                chat.blur_activity();
                return chat.focus_thread_entry(*c);
            }
            (Target::Activity(stop), None, Some(chat))
                if chat.preedit.is_empty() && chat.shell.menu.is_none() =>
            {
                return chat.focus_activity(*stop);
            }
            (Target::Social(i), None, Some(chat))
                if chat.preedit.is_empty() && chat.shell.menu.is_none() =>
            {
                chat.blur_activity();
                chat.drop_stage_keys();
                return chat.social_focus(*i);
            }
            _ => return false,
        }
        true
    }
}

/// A reader's own press on a control of the window, as the app's window takes
/// it: the keyboard goes there and the press follows.
#[cfg(test)]
pub(crate) fn press_by_reader(c: &mut ChatScene, on: Control) {
    let items = Snapshot::new(1., None, Some(c)).items;
    let item = items.iter().find(|i| i.target == Target::Shell(on));
    let item = item.unwrap_or_else(|| panic!("no {on:?}"));
    assert!(item.node.supports_action(Request::Click), "{on:?}");
    assert!(item.focus(None, Some(c)), "{on:?}");
    c.event(item.press(), 0);
}

/// A reader moves the keyboard to the last thing of that name.
#[cfg(test)]
pub(crate) fn read_to(c: &mut ChatScene, name: &str) {
    let items = Snapshot::new(1., None, Some(c)).items;
    let mut named = items.iter().rev().filter(|i| i.node.label() == Some(name));
    assert!(named.any(|i| i.focus(None, Some(c))), "no {name}");
}
/// A reader moves the keyboard to the window's own control.
#[cfg(test)]
pub(crate) fn read_control(c: &mut ChatScene, on: Control) {
    let items = Snapshot::new(1., None, Some(c)).items;
    let mut of = items.iter().filter(|i| i.target == Target::Shell(on));
    assert!(of.any(|i| i.focus(None, Some(c))), "no {on:?}");
}
/// A reader moves the keyboard to the last button there is: a question's yes,
/// a card's save.
#[cfg(test)]
pub(crate) fn read_to_end(c: &mut ChatScene) {
    let items = Snapshot::new(1., None, Some(c)).items;
    let mut buttons = items.iter().rev().filter(|i| i.node.role() == Role::Button);
    assert!(buttons.next().is_some_and(|i| i.focus(None, Some(c))));
}
/// Goes from row to row of a list as a reader does, finding only what is in
/// the tree, and gives the name of each.
#[cfg(test)]
pub(crate) fn read_through(
    c: &mut ChatScene,
    back: bool,
    of: impl Fn(&Target) -> bool,
) -> Vec<String> {
    let mut names = vec![];
    while names.len() < 500 {
        let mut items = Snapshot::new(1., None, Some(c)).items;
        items.retain(|i| of(&i.target));
        if back {
            items.reverse()
        }
        let at = items.iter().position(|i| i.focused);
        let Some(next) = items.get(at.map_or(0, |i| i + 1)) else {
            return names;
        };
        assert!(next.focus(None, Some(c)));
        names.push(next.node.label().unwrap_or_default().to_owned());
    }
    panic!("a reader goes round and round");
}
/// The window's own controls in the order a reader finds them.
#[cfg(test)]
pub(crate) fn reading_order(c: &ChatScene) -> Vec<Control> {
    let shell = |i: Item| match i.target {
        Target::Shell(on) => Some(on),
        _ => None,
    };
    let items = Snapshot::new(1., None, Some(c)).items.into_iter();
    items.filter_map(shell).collect()
}

impl ChatScene {
    /// A control of a rail's footer as a screen reader has it: its name,
    /// and what pressing it does where the name does not say. Both rails
    /// read their footers here.
    pub(crate) fn footer_words(&self, c: Control) -> Option<(String, Option<String>)> {
        match c {
            Control::RailUpdate => Some((self.rail_update_names()?.0, None)),
            Control::RailUpdateClose => Some((self.rail_update_names()?.1.into(), None)),
            Control::RailActivity | Control::RailActivityClose => {
                let (row, action, close) = self.rail_activity_words()?;
                Some(if c == Control::RailActivity {
                    (row, Some(action))
                } else {
                    (close, None)
                })
            }
            // The dock's line leads back to the call's activity out of view.
            Control::Call(shell::Call::Status) if self.activity_away().is_some() => {
                let name = self.activity_away()?;
                Some((
                    tr_fmt!("Wróć do {}", "Back to {}", "Zurück zu {}", name),
                    shell::link_words(self.voice.as_ref()?),
                ))
            }
            // The open panel's background takes presses, not a name, and the
            // clock is told with the line it stands in.
            c if c.rests() => None,
            Control::Call(call) if call.in_panel() => None,
            Control::Call(call) => {
                let v = self.voice.as_ref()?;
                Some(match call {
                    // The line itself names the room and says how the call is.
                    shell::Call::Status => (self.call_words()?, Some(self.line_about(v))),
                    _ => (call.label(v).to_owned(), call.about(v)),
                })
            }
            Control::Admin => Some((web!("common.openSettings").to_owned(), None)),
            Control::Notifications => Some((self.bell_words(), None)),
            Control::Directory => Some((web!("shell.addServerMore").to_owned(), None)),
            Control::Launch(k) => {
                let (_, name, hint) = Self::launch_item(k);
                Some((name.to_owned(), hint.map(str::to_owned)))
            }
            Control::AccountMenu => {
                let (name, state) = self.account_words();
                let state = (!state.is_empty()).then(|| state.to_owned());
                Some((name.to_owned(), state))
            }
            _ => None,
        }
    }
    /// The bell's name, with what waits in the inbox.
    pub(super) fn bell_words(&self) -> String {
        match self.inbox_unread {
            0 => web!("notifications.open").to_owned(),
            n => tr_fmt!(
                "Otwórz powiadomienia (nieprzeczytane: {n})",
                "Open notifications (unread: {n})",
                "Benachrichtigungen öffnen (ungelesen: {n})"
            ),
        }
    }
    /// Whether the panel that hangs off `c` is out; None where none does.
    pub(crate) fn popover_open(&self, c: Control) -> Option<bool> {
        match c {
            Control::AccountMenu => Some(self.account_open()),
            Control::Notifications => Some(self.inbox_open()),
            Control::Call(shell::Call::Board | shell::Call::Menu(_)) | Control::Tune(24, _) => {
                Some(self.pop_open_at(c))
            }
            _ => None,
        }
    }
    /// The panel over the account row. What it stands over stays in reach,
    /// as on the web.
    fn accessible_account(&self, tree: &mut Snapshot) {
        let Some((panel, parts)) = self.account_spoken() else {
            return;
        };
        let mut node = Node::new(Role::Dialog);
        node.set_label(web!("settings.group.account"));
        tree.push(Target::Read, panel, node, false);
        let outer = tree.enter();
        for spoken in parts {
            let role = match spoken.part {
                shell::AccountPart::Field => Role::TextInput,
                _ => Role::Button,
            };
            let target = Target::Account(spoken.part);
            let node = tree.control(target, spoken.rect, role, spoken.name, spoken.focused);
            match (spoken.part, spoken.on) {
                (shell::AccountPart::Emoji, Some(open)) => {
                    node.set_has_popup(HasPopup::Dialog);
                    node.set_expanded(open);
                }
                (_, Some(on)) => node.set_toggled(Toggled::from(on)),
                _ => {}
            }
            if spoken.part == shell::AccountPart::Field {
                tree.typed(self.account_typed(), typed::Wrap::One);
            }
        }
        tree.leave(outer);
        self.accessible_status_emoji(tree);
    }
    fn accessible_drag(&self, tree: &mut Snapshot) {
        let mut node = Node::new(Role::Status);
        node.set_live(Live::Assertive);
        node.set_live_atomic();
        if let Some(status) = self
            .rail_drag_status()
            .or_else(|| self.shell.drag_result.clone())
        {
            node.set_label(status);
        }
        tree.add(Target::Status, node, false);
    }

    /// The delete question, the phone's action sheet or the message menu,
    /// when one is open.
    fn accessible_entry_layers(&self, tree: &mut Snapshot) -> bool {
        if self.accessible_delete_question(tree) {
            return true;
        }
        if let Some((card, stops)) = self.action_sheet_nodes() {
            let mut node = Node::new(Role::Dialog);
            node.set_label(web!("message.actions"));
            node.set_modal();
            tree.push(Target::ActionSheet, card, node, false);
            tree.enter();
            for (k, (r, name, pressed, focused)) in stops.into_iter().enumerate() {
                let mut node = Node::new(Role::Button);
                node.set_label(name);
                if let Some(pressed) = pressed {
                    node.set_toggled(Toggled::from(pressed));
                }
                node.add_action(Request::Focus);
                node.add_action(Request::Click);
                tree.push(Target::ActionStop(k), r, node, focused);
            }
            return true;
        }
        let Some((card, items)) = self.message_menu_nodes() else {
            return false;
        };
        let mut node = Node::new(Role::Menu);
        node.set_label(web!("message.actions"));
        tree.push(Target::Menu, card, node, false);
        tree.enter();
        for (k, r, name, focused) in items {
            let mut node = Node::new(Role::MenuItem);
            node.set_label(name);
            node.add_action(Request::Focus);
            node.add_action(Request::Click);
            tree.push(Target::Shell(Control::EntryMenu(k)), r, node, focused);
        }
        true
    }

    /// The open member menu replaces the tree: a menu named after the person
    /// with its volume slider, its two switches and items, focus on the
    /// keyboard cursor.
    fn accessible_menu(&self, tree: &mut Snapshot) {
        let Some(menu) = &self.shell.menu else { return };
        let Some(l) = self.menu_layout(menu) else {
            return;
        };
        let name = match menu.origin {
            roster::Origin::Event => web!("event.manage"),
            _ => self.person_name(&menu.id).unwrap_or_default(),
        };
        let mut node = Node::new(Role::Menu);
        node.set_label(name);
        tree.push(Target::Menu, l.rect, node, false);
        tree.enter();
        let slots = self.menu_slots(&menu.id, menu.origin);
        for (r, slot) in &l.rows {
            let Some(slot) = slot else { continue };
            let Some(k) = slots.iter().position(|s| s == slot) else {
                continue;
            };
            let mut node = match slot {
                roster::Slot::Volume => {
                    let mut node = Node::new(Role::Slider);
                    let label = tr_fmt!("Głośność: {name}", "Volume: {name}", "Lautstärke: {name}");
                    node.set_label(label);
                    node.set_numeric_value(f64::from(self.menu_volume(&menu.id).unwrap_or(100)));
                    node.set_min_numeric_value(0.);
                    node.set_max_numeric_value(200.);
                    node.set_numeric_value_step(5.);
                    node
                }
                roster::Slot::Gate | roster::Slot::Suppression => {
                    let mut node = Node::new(Role::Switch);
                    let label = if *slot == roster::Slot::Gate {
                        tr_fmt!(
                            "Bramka szumów: {name}",
                            "Noise gate: {name}",
                            "Noise-Gate: {name}"
                        )
                    } else {
                        tr_fmt!(
                            "Odszumianie u Ciebie: {name}",
                            "Noise removal on your side: {name}",
                            "Geräuschentfernung auf Ihrer Seite: {name}"
                        )
                    };
                    node.set_label(label);
                    node.set_toggled(Toggled::from(self.menu_switch_on(&menu.id, *slot)));
                    node.add_action(Request::Click);
                    node
                }
                roster::Slot::Item(item) => {
                    let mut node = Node::new(Role::MenuItem);
                    node.set_label(item.label());
                    node.add_action(Request::Click);
                    node
                }
            };
            node.add_action(Request::Focus);
            tree.push(Target::MenuStop(k), *r, node, menu.cursor == *slot);
        }
    }

    /// The call's stage: its tiles and controls.
    fn accessible_stage(&self, tree: &mut Snapshot) {
        let window = Rect::new(0, 0, self.geometry.w, self.geometry.h);
        if let Some((r, words)) = self.stage_trouble() {
            tree.plain(Target::Stage, r, words);
        }
        for mut item in self.stage_nodes() {
            if matches!(item.control, Some(Control::Call(c)) if c.in_panel()) {
                continue;
            }
            let Some(r) = item.rect.intersection(window) else {
                continue;
            };
            let outer = tree.inside;
            let node = match item.control {
                Some(c) => {
                    let focused = self.shell.media_focus == Some(c);
                    let role = if item.value.is_some() {
                        // The web has a share's volume in a group of its name.
                        let mut node = Node::new(Role::Group);
                        node.set_label(item.label.as_str());
                        tree.plain(Target::Stage, r, node);
                        tree.enter();
                        Role::Slider
                    } else {
                        Role::Button
                    };
                    if let Some((name, about)) = self.stage_words(c) {
                        item.label = name.to_owned();
                        item.description = about;
                    }
                    let node = tree.control(Target::Shell(c), r, role, &item.label, focused);
                    if matches!(c, Control::TileMore(_)) {
                        node.set_has_popup(HasPopup::Menu);
                    }
                    if let Some(level) = item.value {
                        node.set_numeric_value(f64::from(level));
                        node.set_min_numeric_value(0.);
                        node.set_max_numeric_value(200.);
                        node.set_numeric_value_step(5.);
                    }
                    self.call_state(c, node);
                    self.opens_panel(c, node);
                    node
                }
                None => {
                    let mut node = Node::new(Role::Label);
                    node.set_value(item.label.as_str());
                    tree.push(Target::Stage, r, node, false)
                }
            };
            if let Some(about) = &item.description {
                node.set_description(about.as_str());
            }
            tree.items.last_mut().unwrap().identity = item.identity;
            tree.leave(outer);
        }
        self.accessible_pop(tree);
        self.accessible_board(tree);
    }

    /// The stage where it stands, unless something lies over it or it is not
    /// on screen.
    fn accessible_call(&self, tree: &mut Snapshot) {
        if !self.stage_panel() || self.call_covered() {
            return;
        }
        self.accessible_stage(tree);
        self.accessible_stage_activity(tree);
    }

    fn accessible_chat(&self, tree: &mut Snapshot) {
        use Control::*;
        // A question about an activity's device lies over everything.
        if self.consent_open() && !self.in_popout() {
            return self.accessible_activity(tree);
        }
        if self.accessible_restart(tree) {
            return;
        }
        if self.menu_here() {
            return self.accessible_menu(tree);
        }
        // The question before a screen is shared takes every key as well.
        if self.accessible_share(tree) {
            return;
        }
        // The stage's own window holds the stage alone. Of the call's panels
        // over it only the soundboard is described, as in the main window.
        if self.in_popout() {
            if self.stage_panel() {
                self.accessible_stage(tree);
            }
            return;
        }
        // The question before a deletion and the message menu lie over
        // everything and take every key, so they are all there is.
        if self.accessible_entry_layers(tree) || self.accessible_reaction_emoji(tree) {
            return;
        }
        // The picker, a question or full screen is all there is; a window, the
        // pill or an activity in the room column is read before the chat.
        let layer = self.activity_layer();
        if layer == ActivityLayer::Alone {
            return self.accessible_activity(tree);
        }
        // In full screen the stage is drawn over everything but an incoming
        // call and your own activity's window.
        if self.stage_fullscreen() {
            self.accessible_call(tree);
            if layer == ActivityLayer::Beside {
                self.accessible_activity(tree);
            }
            return;
        }
        // A picture or a message's video over the whole window is all there is.
        if self.accessible_full_player(tree) {
            return;
        }
        if self.clip_viewer_open() {
            return self.accessible_clip_viewer(tree);
        }
        if self.gallery_open() && !self.shell.media_open {
            return self.accessible_gallery(tree);
        }
        // The sheet is in front when its events reach it and nothing drawn
        // over it, the call's panels included, takes them first.
        if self.appearance.open
            && !self.shell.share_warning
            && !self.tools.is_open()
            && !self.gallery_open()
            && !self.gifs.open()
            && !self.emoji.is_open()
        {
            return self.accessible_settings(tree);
        }
        if self.appearance.open && self.accessible_bio_emoji(tree) {
            return;
        }
        // Server, channel and section settings and their dialogs are all
        // there is while their events reach them.
        if self.server_sheet_in_front() {
            return self.accessible_server_sheet(tree);
        }
        if self.accessible_ask(tree) {
            return;
        }
        if matches!(layer, ActivityLayer::Room | ActivityLayer::Beside) {
            self.accessible_activity(tree);
        }
        self.accessible_account(tree);
        // The call's view describes the one over it itself.
        if !self.stage_shown() {
            self.accessible_pop(tree);
            self.accessible_board(tree);
        }
        // A person's card holds the keyboard over the messages and the room.
        if self.card_rect().is_some()
            && !self.tools.is_open()
            && !self.stage_panel()
            && !self.gallery_open()
        {
            return self.accessible_card(tree);
        }
        // A dialog opened on the messages side lies over it.
        if self.direct_in_front() && !self.tools.is_open() {
            self.accessible_social(tree);
            return self.accessible_call(tree);
        }
        if self.shell.share_warning || self.gallery_open() || self.shell.card.is_some() {
            return;
        }
        // The panel of GIFs and the list dialog take every key, so either is
        // all there is, over the settings too.
        if self.gifs.open() {
            return self.accessible_gifs(tree);
        }
        if self.tools.is_open() {
            return self.accessible_tools(tree);
        }
        if self.appearance.open {
            return;
        }
        // The schedule popover and the send-later menu are modal.
        if self.accessible_channel_timing(tree) {
            return;
        }
        // So is the sheet behind the phone's plus.
        if !self.shell.drawer && !self.overlay() && self.accessible_command_sheet(tree) {
            return;
        }
        let call = self.room_in_call();
        let g = &self.geometry;
        // What the rail or the people cover as a drawer does not have the
        // keyboard either.
        let aside = self.panel.open && !call && !self.shell.drawer && !self.overlay();
        let aside = aside && self.panel_has_focus();
        let window = Rect::new(0, 0, g.w, g.h);
        let mut controls = self.controls();
        // The open panel of the call reads its own.
        controls.retain(|(c, _)| !matches!(c, Call(k) if k.in_panel()));
        self.page_order(&mut controls);
        let shifted = self.shifted_rail(&controls);
        let list = shifted.as_deref().unwrap_or(&controls);
        let hint = self.drag_hint();
        // An activity in the room column lies over the room's own controls;
        // the drawer lies over it, the rail's footer included.
        let under = self.activity_room().filter(|_| !self.shell.drawer);
        let members = self.roster_shown();
        let parts = self.accessible_parts(tree, list);
        let room = parts.at(Part::Room);
        let talk = room.is_some() && !call && !self.no_text() && under.is_none();
        if room.is_some() && under.is_none() {
            tree.inside = room;
            self.accessible_title(tree);
        }
        let heads = self.roster_heads();
        let (mut log, mut picked, mut listed) = (None, None, false);
        let mut groups = Groups::default();
        for &(c, mut r) in list {
            let part = Part::of(c, members);
            let tools = groups::toolbar(c, self.code_box().is_some());
            groups.turn(tree, tools.filter(|_| part == Part::Room));
            // The messages stand under the header, before the field and the
            // list over it.
            if talk
                && part == Part::Room
                && log.is_none()
                && !matches!(
                    c,
                    Menu | Notifications
                        | History
                        | Roster
                        | Search
                        | Query
                        | Prev
                        | Next
                        | Close
                        | OldServerClose
                )
            {
                tree.inside = room;
                log = Some(self.accessible_part(tree, Part::Log, g.viewport));
                if !self.panel.reading() {
                    let before = tree.items.len();
                    picked = self.accessible_suggestions(tree);
                    listed = tree.items.len() > before;
                }
            }
            tree.inside = parts.at(part);
            if let Some((r, line)) = self.dock_words(c, r) {
                tree.plain(Target::Read, r, line);
            }
            if let Some((_, r, words)) = heads.iter().find(|(i, ..)| c == Person(*i)) {
                let mut node = Node::new(Role::Heading);
                node.set_level(4);
                node.set_label(words.as_str());
                tree.plain(Target::Read, *r, node);
            }
            if c == OldServerClose
                && under.is_none()
                && let Some((r, words)) = self.old_server_words()
            {
                let mut node = Node::new(Role::Label);
                node.set_value(words);
                tree.plain(Target::Read, r, node);
            }
            // A command stands in the field in place of the draft.
            if c == Input && self.accessible_arguments(tree, picked) {
                continue;
            }
            let clip = match c {
                Events | Group(_) | VoiceGroup | Voice(_) | Occupant(..) | Channel(_)
                | ThreadList(_) | ThreadRow(..) | ChannelCog(_) | VoiceCog(_) | VoiceMark(_) => {
                    g.rail
                }
                Server(_) => self.server_clip(),
                Person(_) | PersonMore(_) => Rect::new(
                    g.roster.x,
                    self.roster_top(),
                    g.roster.width,
                    g.h.saturating_sub(self.roster_top() as u32),
                ),
                _ => window,
            };
            let mut identity = None;
            let mut about = None;
            let more;
            let item: String;
            let name = match c {
                Events => {
                    about = self.events_words();
                    web!("event.rail")
                }
                Group(i) => self.group(i),
                VoiceGroup => web!("shell.voiceChannels"),
                Server(i) => &self.shell.servers[i],
                Channel(i) => self.channel(i),
                Voice(i) => {
                    r.height = self.rail_sizes().row;
                    let v = self.voice.as_ref().unwrap();
                    if v.direct().is_some() && v.current == Some(i) {
                        continue;
                    }
                    identity = Some(v.rooms[i].id.clone());
                    &v.rooms[i].name
                }
                Occupant(i, n) => {
                    let Some(v) = &self.voice else { continue };
                    let Some(m) = v.members.get(&v.rooms[i].id).and_then(|ms| ms.get(n)) else {
                        continue;
                    };
                    if v.direct().is_some() && v.current == Some(i) {
                        continue;
                    }
                    identity = Some(m.user_id.clone());
                    &m.display_name
                }
                Person(i) => {
                    identity = Some(self.shell.members[i].id.clone());
                    &self.shell.members[i].display_name
                }
                PersonMore(i) => {
                    let m = &self.shell.members[i];
                    identity = Some(m.id.clone());
                    let name = &m.display_name;
                    more = tr_fmt!(
                        "Więcej działań: {name}",
                        "More actions: {name}",
                        "Weitere Aktionen: {name}"
                    );
                    &more
                }
                ThreadList(i) => {
                    let name = self.channel(i);
                    item = if self.listed_threads(i) > 0 {
                        tr_fmt!(
                            "Ukryj wątki kanału {name}",
                            "Hide threads in {name}",
                            "Threads in {name} ausblenden"
                        )
                    } else {
                        tr_fmt!(
                            "Pokaż wątki kanału {name}",
                            "Show threads in {name}",
                            "Threads in {name} anzeigen"
                        )
                    };
                    &item
                }
                ThreadRow(i, n) => {
                    let Some((preview, about)) = self.thread_words(i, n) else {
                        continue;
                    };
                    identity = self.thread_root(i, n).map(str::to_owned);
                    let about = about.join(", ");
                    item = tr_fmt!(
                        "Otwórz wątek „{preview}”, {about}",
                        "Open thread “{preview}”, {about}",
                        "Thread „{preview}“ öffnen, {about}"
                    );
                    &item
                }
                Menu => web!("room.showChannels"),
                Manage => web!("shell.editServer"),
                Invite => web!("shell.inviteToServer"),
                RailSettings(None) => web!("channel.create"),
                RailSettings(Some(i)) => match self.loose_kind(i) {
                    Some("voice") => web!("shell.createVoiceChannel"),
                    Some(_) => web!("shell.createTextChannel"),
                    None => {
                        item = tr_fmt!(
                            "Ustawienia sekcji {}",
                            "{} section settings",
                            "Einstellungen für den Bereich {}",
                            self.group(i)
                        );
                        &item
                    }
                },
                ChannelCog(_) | VoiceCog(_) => {
                    let name = match (c, &self.voice) {
                        (ChannelCog(i), _) => self.channel(i),
                        (VoiceCog(i), Some(v)) => &v.rooms[i].name,
                        _ => continue,
                    };
                    item = tr_fmt!(
                        "Ustawienia kanału: {name}",
                        "Channel settings: {name}",
                        "Kanaleinstellungen: {name}"
                    );
                    &item
                }
                VoiceMark(i) => {
                    let Some(words) = self.voice_mark_words(i) else {
                        continue;
                    };
                    item = words;
                    &item
                }
                RailMenu(k) => {
                    let Some(Some(entry)) = self.channel_entries().get(usize::from(k)).copied()
                    else {
                        continue;
                    };
                    item = self.channel_item_label(entry);
                    &item
                }
                RailUpdate | RailUpdateClose | RailActivity | RailActivityClose | Call(_)
                | AccountMenu | Admin => {
                    let Some((name, action)) = self.footer_words(c) else {
                        continue;
                    };
                    about = action;
                    item = name;
                    &item
                }
                Social => web!("shell.friendsAndMessages"),
                Directory => web!("shell.addServerMore"),
                Launch(k) => Self::launch_item(k).1,
                History => web!("room.channelPanel"),
                Notifications => {
                    item = self.bell_words();
                    &item
                }
                Search | Query => tr!("Szukaj", "Search", "Suchen"),
                Prev => tr!("Poprzedni", "Previous", "Zurück"),
                Next => tr!("Następny", "Next", "Weiter"),
                Close if r.height == 30 => tr!("Zamknij", "Close", "Schließen"),
                Roster => web!("room.showPeople"),
                Latest if self.live.as_ref().is_some_and(|l| l.reading.missed()) => {
                    web!("message.unread")
                }
                Latest => web!("message.goLatest"),
                OldServerClose => web!("common.close"),
                Input => {
                    r = g.text;
                    about = self.reply_calls().map(Into::into);
                    item = self.composer_name();
                    &item
                }
                // Web: the button says what it waits for.
                Send if self.message_going() => web!("composer.sending"),
                Send if self.chips_go() && self.chips.blocked(self.active) => {
                    web!("composer.waitForAttachments")
                }
                Send if self.channel_later_at().is_some() => web!("composer.schedule.send"),
                Send => web!("composer.send"),
                DropTime => web!("composer.schedule.remove"),
                Attach if self.code_box().is_some() => web!("composer.addAttachment"),
                Attach => web!("composer.commands.open"),
                Record => web!("composer.recordVoice"),
                Tape(knob) => self.tape_name(knob),
                Emoji => web!("emoji.open"),
                Gif => web!("gif.browse"),
                Cancel if matches!(self.room().mode, Some(Mode::Reply(..))) => {
                    web!("composer.cancelReply")
                }
                Cancel => tr!("Anuluj", "Cancel", "Abbrechen"),
                ShowScheduled => web!("scheduled.bar.show"),
                // A server without a text channel offers these two.
                Welcome(true) => web!("srv.audit.kind.server"),
                Welcome(false) => web!("friends.title"),
                Chip(i, part) => {
                    item = self.waiting_name(i, part);
                    about = self.chip_words(i);
                    &item
                }
                _ => match crate::composer::writing_name(c) {
                    Some(name) => name,
                    None => continue,
                },
            };
            if under.is_some_and(|column| r.intersection(column) == Some(r)) {
                continue;
            }
            let Some(r) = r.intersection(clip).and_then(|r| r.intersection(window)) else {
                continue;
            };
            let role = match c {
                Input => Role::MultilineTextInput,
                Query => Role::SearchInput,
                RailMenu(_) => Role::MenuItem,
                // A full activity is a picture on the web.
                VoiceMark(i) if self.voice_mark_full(i) => Role::Image,
                _ => Role::Button,
            };
            let focused = match self.channel_menu_lit() {
                Some(k) => c == RailMenu(k as u8),
                None => self.focus.focused == Some(c) && !aside,
            };
            groups.hold(tree, r);
            let node = tree.control(Target::Shell(c), r, role, name, focused);
            match c {
                Input if self.room().draft.body.is_empty() => {
                    node.set_placeholder(self.composer_hint())
                }
                Group(i) => node.set_expanded(!self.shell.collapsed.contains(&i)),
                VoiceGroup => node.set_expanded(!self.shell.voice_folded),
                Events => {
                    node.set_has_popup(HasPopup::Dialog);
                    node.set_expanded(self.events_listed());
                }
                VoiceMark(_) if role == Role::Image => node.remove_action(Request::Focus),
                Server(i) => states::current(node, self.shell.server == i),
                Channel(i) => states::current(node, self.channel_shown(i)),
                ThreadList(i) => node.set_expanded(self.listed_threads(i) > 0),
                ThreadRow(i, n) => {
                    let root = self.thread_root(i, n);
                    let shown = root.and_then(|id| self.shows_thread(i, id));
                    states::current(node, shown == Some(true));
                    if shown == Some(false) {
                        node.set_busy()
                    }
                }
                Menu => node.set_expanded(self.shell.drawer),
                Attach if self.code_box().is_none() => {
                    node.set_has_popup(HasPopup::Listbox);
                    node.set_expanded(self.plus_open());
                }
                Attach | CodeMode | Language => self.code_state(c, node),
                AccountMenu => {
                    node.set_has_popup(HasPopup::Dialog);
                    node.set_expanded(self.account_open());
                }
                // Open, each is all a reader is given.
                Gif | Emoji => {
                    node.set_has_popup(HasPopup::Dialog);
                    node.set_expanded(false);
                }
                History => node.set_toggled(Toggled::from(self.panel_pressed())),
                Roster => node.set_toggled(Toggled::from(self.roster_shown())),
                Person(_) => node.set_has_popup(HasPopup::Dialog),
                PersonMore(_) => {
                    node.set_has_popup(HasPopup::Menu);
                    node.set_expanded(false);
                }
                Directory => node.set_expanded(self.launcher_open()),
                Call(_) => {
                    self.call_state(c, node);
                    self.opens_panel(c, node);
                }
                Social if self.direct_unread() > 0 => node.set_description(format!(
                    "{}{}",
                    self.direct_unread(),
                    web!("shell.unreadMessages")
                )),
                Launch(k) => {
                    if let Some(hint) = Self::launch_item(k).2 {
                        node.set_description(hint)
                    }
                }
                ShowScheduled => {
                    if let Some((count, rest)) = self.waiting_words() {
                        node.set_description(format!("{count} {rest}"))
                    }
                }
                // Web: the send button offers its menu wherever the field
                // can schedule; open, the menu is all a reader is given.
                Send => {
                    if self.channel_schedules() {
                        node.set_has_popup(HasPopup::Menu);
                        node.set_expanded(false);
                    }
                    if self.message_going() {
                        node.set_busy();
                        node.set_disabled();
                    }
                }
                _ => {}
            }
            let about = about.or_else(|| self.row_state(c));
            let told = [about.as_deref(), hint.filter(|_| focused)];
            let told: Vec<&str> = told.into_iter().flatten().collect();
            if !told.is_empty() {
                node.set_description(told.join(". "));
            }
            tree.items.last_mut().unwrap().identity = identity;
            match c {
                Input => {
                    let room = self.room();
                    if room.draft.is_code() {
                        let told = code::head::told(&room.draft);
                        tree.items.last_mut().unwrap().node.set_description(told);
                    }
                    let hand = self.channel_hand(g.w);
                    tree.typed(&room.draft, typed::Wrap::Message(g.text, hand));
                    tree.leads(picked);
                    if !room.draft.is_code() {
                        tree.offers(listed);
                    }
                }
                Query => tree.typed(&self.shell.query, typed::Wrap::One),
                _ => {}
            }
        }
        groups.turn(tree, None);
        if self.rail_shown() {
            tree.inside = parts.at(Part::Rail);
            self.accessible_drag(tree);
        }
        if call {
            tree.inside = room;
            return self.accessible_call(tree);
        }
        if let Some(thread) = parts.at(Part::Thread) {
            tree.inside = Some(thread);
            self.accessible_thread(tree);
        } else if let Some(panel) = parts.at(Part::Panel) {
            tree.inside = Some(panel);
            self.accessible_panel(tree);
        }
        if !talk {
            return;
        }
        tree.inside = room;
        self.accessible_field_emoji(tree, false);
        tree.inside = log.or_else(|| Some(self.accessible_part(tree, Part::Log, g.viewport)));
        // The older-history button and what the messages have to press.
        let mut stops = vec![];
        self.entry_stops(&mut stops);
        self.accessible_rows(tree, &self.channel_front(), &stops);
        self.accessible_given(tree, g.viewport);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Control::*;

    #[test]
    fn names_read_as_they_are_and_the_conversations_replace_the_channel() {
        let mut scene = crate::roster::tests::people(1440, 900);
        scene.shell.members[1].display_name = "ala.kot@example.test".into();
        let tree = Snapshot::new(1., None, Some(&scene));
        let named = |label: &str| tree.items.iter().any(|i| i.node.label() == Some(label));
        assert!(named("ala.kot@example.test"));
        assert!(named("Więcej działań: ala.kot@example.test"));
        let mut scene = ChatScene::new(1280, 800, 4);
        let room = &mut scene.rooms[scene.active];
        room.messages[0].body = "Hasło do sieci jest na https://example.test/a?x=1".into();
        room.draft.body = "Szkic do kanału".into();
        let tree = Snapshot::new(1., None, Some(&scene));
        let reads = |tree: &Snapshot, words: &str| {
            tree.items
                .iter()
                .any(|i| i.node.value().is_some_and(|s| s.contains(words)))
        };
        assert!(reads(
            &tree,
            "Hasło do sieci jest na https://example.test/a?x=1"
        ));
        assert!(reads(&tree, "Szkic do kanału"));
        // Friends and messages replace the channel: its rows and draft are
        // gone from the tree, the panel's controls take their place.
        scene.open_social();
        let social = Snapshot::new(1., None, Some(&scene));
        assert!(!social.items.is_empty());
        assert!(!reads(&social, "Hasło do sieci") && !reads(&social, "Szkic do"));
    }

    #[test]
    fn narrow_layers_and_focus() {
        let mut scene = ChatScene::new(480, 600, 40);
        let snapshot = |s: &ChatScene| Snapshot::new(2., None, Some(s));
        let base = snapshot(&scene);
        assert!(
            base.items
                .iter()
                .all(|item| !matches!(item.target, Target::Shell(Channel(_))))
        );
        let input = base
            .items
            .iter()
            .find(|i| i.target == Target::Shell(Input))
            .unwrap();
        assert_eq!(
            input.node.bounds().unwrap().x0,
            2. * scene.geometry.text.x as f64
        );
        assert!(input.focus(None, Some(&mut scene)));
        assert_eq!(scene.focus.focused, Some(Input));
        scene.activate(Menu);
        let rail = snapshot(&scene);
        assert!(
            rail.items
                .iter()
                .any(|i| matches!(i.target, Target::Shell(Channel(_))))
        );
        assert!(
            rail.items
                .iter()
                .all(|i| !matches!(i.target, Target::Message(_) | Target::Shell(Input)))
        );
        scene.shell.drawer = false;
        scene.activate(Roster);
        let roster = snapshot(&scene);
        assert!(
            roster
                .items
                .iter()
                .any(|i| matches!(i.target, Target::Shell(Person(_))))
        );
        assert!(roster.items.iter().all(|i| matches!(
            i.target,
            Target::Shell(Roster | Person(_)) | Target::Part(_) | Target::Read
        )));
    }

    #[test]
    fn member_menu_replaces_the_tree_and_follows_its_cursor() {
        let mut scene = crate::roster::tests::people(1440, 900);
        let rows = Snapshot::new(1., None, Some(&scene));
        let more = rows
            .items
            .iter()
            .find(|i| i.target == Target::Shell(PersonMore(1)))
            .unwrap();
        assert_eq!(more.node.label(), Some("Więcej działań: Emil Polak"));
        scene.voice.as_mut().unwrap().current = Some(0);
        scene.activate(PersonMore(2));
        let tree = Snapshot::new(1., None, Some(&scene));
        let roles: Vec<_> = tree.items.iter().map(|i| i.node.role()).collect();
        assert_eq!(
            roles[..4],
            [Role::Menu, Role::Slider, Role::Switch, Role::Switch]
        );
        // The call's line goes on speaking behind the menu.
        let (line, items) = roles[4..].split_last().unwrap();
        assert!(*line == Role::Status && items.iter().all(|r| *r == Role::MenuItem));
        assert_eq!(tree.items[0].node.label(), Some("Mira Lis"));
        let slider = &tree.items[1];
        assert!(slider.focused);
        assert_eq!(slider.node.numeric_value(), Some(100.));
        assert_eq!(slider.node.max_numeric_value(), Some(200.));
        // The web's spoken names for the two switches, off until set.
        let switches: Vec<_> = tree.items[2..4]
            .iter()
            .map(|i| (i.node.label().unwrap(), i.node.toggled()))
            .collect();
        assert_eq!(
            switches,
            [
                ("Bramka szumów: Mira Lis", Some(Toggled::False)),
                ("Odszumianie u Ciebie: Mira Lis", Some(Toggled::False)),
            ]
        );
        assert!(tree.items[3].node.supports_action(Request::Click));
        assert!(
            tree.items
                .iter()
                .all(|i| !matches!(i.target, Target::Shell(_) | Target::Message(_)))
        );
        // A click from assistive technology focuses the stop, then presses
        // Enter on it, which flips the switch and keeps the menu open.
        assert!(tree.items[3].focus(None, Some(&mut scene)));
        scene.event(Event::Key(Key::Enter), 0);
        let again = Snapshot::new(1., None, Some(&scene));
        assert!(again.items[3].focused && !again.items[1].focused);
        assert_eq!(again.items[3].node.toggled(), Some(Toggled::True));
        assert!(scene.voice.as_ref().unwrap().suppressed("Mira Lis"));
        assert!(again.items[5].focus(None, Some(&mut scene)));
        let again = Snapshot::new(1., None, Some(&scene));
        assert!(again.items[5].focused && !again.items[3].focused);
        scene.event(Event::Key(Key::Escape), 0);
        assert_eq!(scene.focus.focused, Some(PersonMore(2)));
        assert!(
            Snapshot::new(1., None, Some(&scene))
                .items
                .iter()
                .any(|i| i.target == Target::Shell(Person(2)))
        );
    }

    /// Every word of a node.
    fn words(i: &Item) -> String {
        let of = [i.node.label(), i.node.value(), i.node.description()];
        of.into_iter().flatten().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn login_reads_who_signs_in_and_no_secret() {
        let mut login = Login::new(320, 300, "https://klub.example".into());
        login.event(Event::Text("ada.nowak".into()));
        login.event(Event::Tab { reverse: false });
        login.event(Event::Text("CANARY".into()));
        let tree = Snapshot::new(1., Some(&login), None);
        assert!(tree.items.iter().all(|i| !words(i).contains("CANARY")));
        assert!(
            tree.items
                .iter()
                .any(|i| i.node.value() == Some("ada.nowak"))
        );
        // The page's own words are read around its controls.
        assert!(tree.items.iter().any(|i| i.node.role() == Role::Heading));
        assert!(tree.items.iter().any(|i| words(i).contains("klub.example")));
        assert!(
            tree.items
                .iter()
                .any(|i| i.focused && i.node.role() == Role::PasswordInput)
        );
        assert!(login.event(Event::Key(Key::Enter)).is_some());
        let way = |kind, name: &str| stellarr_client::Way {
            kind,
            name: name.into(),
            address: Some("ada@example.test".into()),
        };
        login.challenge(vec![
            way(stellarr_client::WayKind::App, "Telefon"),
            way(stellarr_client::WayKind::Email, ""),
            way(stellarr_client::WayKind::Recovery, ""),
        ]);
        login.event(Event::Text("73519".into()));
        let tree = Snapshot::new(1., Some(&login), None);
        let named = |label: &str| tree.items.iter().find(|i| i.node.label() == Some(label));
        assert!(tree.items.iter().all(|i| !words(i).contains("73519")));
        let cells = named(web!("auth.mfa.code")).unwrap();
        assert!(cells.focused && cells.node.role() == Role::TextInput);
        // Another way says where its code comes from, as on its button.
        let email = named(web!("auth.mfa.wayEmail")).unwrap();
        assert_eq!(email.node.description(), Some("Na adres ada@example.test"));
        // The other ways stand in a part named by their heading.
        let ways = &tree.items[email.inside.unwrap()].node;
        assert_eq!(ways.role(), Role::Region);
        assert_eq!(ways.label(), Some(web!("auth.mfa.otherWays")));
        // A recovery code is typed like a password.
        assert!(
            named(web!("auth.mfa.wayRecovery"))
                .unwrap()
                .focus(Some(&mut login), None)
        );
        login.event(Event::Key(Key::Enter));
        let tree = Snapshot::new(1., Some(&login), None);
        assert!(tree.items.iter().any(|i| i.focused
            && i.node.role() == Role::PasswordInput
            && i.node.label() == Some(web!("auth.mfa.recoveryCode"))));
        login.challenge_message("");
        login.event(Event::Text("CANARY-RECOVERY".into()));
        let tree = Snapshot::new(1., Some(&login), None);
        assert!(tree.items.iter().all(|i| !words(i).contains("CANARY")));
        // A refusal speaks at once, as the web's alert.
        login.challenge_message("Kod jest nieprawidłowy.");
        let tree = Snapshot::new(1., Some(&login), None);
        let alert = tree.items.iter().find(|i| i.node.role() == Role::Alert);
        let alert = alert.unwrap();
        assert_eq!(alert.node.label(), Some("Kod jest nieprawidłowy."));
        assert_eq!(alert.node.live(), Some(Live::Assertive));
    }

    #[test]
    fn the_first_page_ends_with_the_language() {
        let login = Login::new(420, 680, String::new());
        let tree = Snapshot::new(1., Some(&login), None);
        let last = &tree.items.last().unwrap().node;
        assert_eq!(last.role(), Role::Button);
        assert_eq!(last.label(), Some(crate::language::current().name()));
    }

    #[test]
    fn new_codes_are_a_list_and_their_box_a_toggle() {
        let mut login = Login::new(320, 640, String::new());
        login.enrollment(stellarr_client::Enrollment::Save(vec![
            stellarr_client::social::Secret::new("CANARY-CODE".into()),
        ]));
        let tree = Snapshot::new(1., Some(&login), None);
        let saved = tree
            .items
            .iter()
            .find(|i| i.node.role() == Role::CheckBox)
            .unwrap();
        assert_eq!(saved.node.toggled(), Some(accesskit::Toggled::False));
        assert!(saved.node.supports_action(Request::Click));
        // The codes are shown this once, in a list by the page's name.
        let holds = |i: &&Item| words(i).contains("CANARY");
        let codes: Vec<_> = tree.items.iter().filter(holds).collect();
        assert_eq!(codes.len(), 1);
        assert_eq!(codes[0].node.role(), Role::ListItem);
        assert_eq!(codes[0].node.label(), Some("CANARY-CODE"));
        let list = &tree.items[codes[0].inside.unwrap()].node;
        assert_eq!(list.role(), Role::List);
        assert_eq!(list.label(), Some(web!("auth.codes.title")));
        assert!(saved.inside != codes[0].inside);
    }
}
