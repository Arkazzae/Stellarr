mod access;
mod beside;
pub(crate) use beside::Beside;
#[cfg(test)]
pub(crate) use beside::tests::call as in_call;
mod composer;
pub(crate) use composer::EmojiPicker;
mod dialogs;
mod drafts;
mod emoji;
mod field;
pub(crate) mod follow;
mod friends;
pub(crate) use friends::anchored;
mod home;
mod incoming;
mod keys;
mod later;
mod latest;
mod lines;
mod message_menu;
mod notices;
mod order;
mod panel;
mod person;
mod profile;
mod question;
mod room;
use super::*;
use drafts::{Outgoing, Parked};
use home::{Home, Tab};
use stellarr_client::chat_ops::uploads::{Source, Waiting};
use stellarr_client::encryption::{Backup, NO_KEPT_KEY, Report, Task, Verification};
use stellarr_client::social::{Conversation, Message, Op, Page, Secret, State, View};
use stellarr_ui::text::{centred, centred_in, in_input};
use view::label;

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    home: Home,
    extra: composer::Composer,
    /// The draft's time and the popover choosing it.
    later: later::Later,
    call_pointer: Option<(i32, i32)>,
    call_press: Option<(String, bool)>,
    /// The conversation whose call was declined, until its caller hangs up.
    declined: Option<String>,
    ringing: std::collections::HashMap<String, (i64, Option<String>)>,
    /// Who is in each private call that has anyone in it, by conversation.
    calls: std::collections::HashMap<String, Vec<String>>,
    pub(super) list: State,
    conversation: Option<(String, Page)>,
    field: Draft,
    /// The drafts of conversations not open now, by conversation, as the
    /// web keeps one per conversation. A field that holds a code or a
    /// password is never kept here.
    parked: std::collections::HashMap<String, Parked>,
    unlocked: bool,
    history: bool,
    files: Vec<Waiting>,
    security: Option<Security>,
    /// What this device keeps about each person's safety code, as the core
    /// last answered. A code said to differ blocks writing and calls until
    /// it is compared again; new keys do not lift it, as on web.
    standing: std::collections::HashMap<String, Verification>,
    /// The account's key backup as last read: an old six-digit PIN backup,
    /// and the unlock attempts left.
    backup: Option<Backup>,
    /// An unlock with the key kept on this device is under way.
    kept: Option<Kept>,
    /// This device keeps no account key: unlocking asks for the code.
    keyless: bool,
    /// The open conversation's unlock or send was refused because its
    /// safety code changed: it is compared before anything else.
    changed: bool,
    profile: Option<profile::Pending>,
    profile_send: Option<Op>,
    pending: bool,
    transferring: bool,
    retry: Option<String>,
    /// The message that waits for the server's answer.
    out: Option<Outgoing>,
    notice: &'static str,
    scroll: i32,
    /// The newest message when the reader left the end; anything after it
    /// arrived below them (`useArrivals`).
    left_at: Option<String>,
    pressed: Option<Button>,
    hover: Option<Button>,
    confirm: Option<Op>,
    /// New account keys are being made: the settings' answer is for the step.
    resetting: bool,
    /// The account has no key backup, so no code opens what is sealed.
    gone: bool,
    /// The encryption switch was pressed and its answer is on the way, or
    /// it failed: the switch's row says so.
    switching: Option<Switching>,
    /// The body scrolled last, a profile or a card, by its name, and how
    /// far: whatever opens next starts at its top.
    slid: (String, i32),
    /// What the call waiting in `friends.call` is besides a call.
    wanted: Option<Wanted>,
    friends: friends::Friends,
    /// The new recovery code on screen was ticked as saved.
    saved: bool,
    /// The open safety card was answered "the numbers differ".
    differed: bool,
}
/// What was pressed for a call that waits for the conversation's keys.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    /// The camera's button: the camera page opens once it connects.
    Camera,
    /// Their call is being answered: it is joined only while it rings.
    Answer,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Switching {
    UnderWay,
    Failed,
}
/// Why a conversation is being unlocked with the key kept on this device.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kept {
    /// It was opened: without a kept key it waits behind its button.
    Open,
    /// The person asked: without a kept key the card asks for the code.
    Ask,
}
enum Security {
    History,
    /// The recovery code that opens a locked conversation.
    Unlock,
    Review(String),
    /// A new recovery code, its ticket and whether it replaces a PIN.
    Replacement(Secret, String, bool),
    /// What new account keys cost, said before they are made.
    Forgot,
    /// The code of new account keys, its ticket and whether the account's
    /// password confirms them.
    Reset(Secret, String, bool),
    Backup(Secret),
    /// The safety code, empty while it is worked out.
    Compare(String),
}
#[derive(Clone, PartialEq, Eq)]
enum Button {
    Preview(String),
    Tab(Tab),
    Drawer,
    Server(usize),
    Find,
    Profile(String),
    HideProfile,
    /// The conversation beside its call.
    Chat,
    HideChat,
    /// "Pełny profil" in a conversation's profile: the person's card.
    FullProfile,
    Exit,
    NewChat,
    Friends,
    History,
    Disable,
    Back,
    Call,
    Browse,
    RemoveFile(usize),
    Emoji,
    Category(usize),
    Queue,
    /// **Pokaż** on the bar of scheduled messages over the field.
    ShowScheduled,
    Cancel,
    /// The × on the draft's time: it goes out at once again.
    DropTime,
    /// A control of the time popover over the field.
    When(later::Spot),
    /// A row of the send button's **Wyślij później** menu.
    SendLater(usize),
    Item(usize),
    Confirm,
    Refresh,
    Submit,
    Input,
    Run(Op),
    Menu(String),
    Ask(Op),
    Agree,
    Dismiss,
    Scrim,
    /// To what new account keys cost, and on to making them.
    Forgot,
    Fresh,
    ClearSearch,
    Invite,
    CallPerson(String),
    /// A person in the activity column, and the way to write to them.
    Near(String),
    WriteNear(String),
    /// The ground of a menu or a card, which only keeps a press from what lies
    /// under it.
    Card,
    Who,
    Camera,
    /// The green button of the incoming call's card.
    Answer,
    /// A call pill of a conversation whose call cannot be made: pressing it
    /// says why.
    Refused(&'static str),
    CloseNotice,
    /// "Not now" on the other person's request card, by its line id.
    Later(String),
    /// Opens the card that unlocks the conversation.
    Unlock,
    /// The safety code's numbers differ.
    Differ,
    /// The box that says the new recovery code was saved.
    Saved,
    /// A control of the server side's that stands here too: the rail's
    /// footer, with your own activity's row, the call's dock and the panel
    /// it opens, the launcher under the servers, and the header's bell.
    Footer(Control),
    /// The way back to the newest message (`.tr-jump`).
    Latest,
}
struct BoxArea {
    x: i32,
    width: u32,
    end: i32,
    bottom: i32,
}

impl BoxArea {
    fn file_grid(&self, n: usize) -> (usize, i32, i32) {
        let available = (self.bottom - room::TOP - 22).max(1);
        let rows = (available / 22).max(1) as usize;
        let columns = (self.width as usize / 185)
            .clamp(1, 4)
            .max(n.div_ceil(rows))
            .min(n.max(1));
        let height = n.div_ceil(columns) as i32 * 22;
        (
            columns,
            self.bottom - 22 - height,
            (available - height).max(0),
        )
    }
}
impl Panel {
    pub(super) fn private_fields(&self) -> bool {
        self.open && (self.security.is_some() || self.code() || self.busy() || self.extra.open())
    }
    fn can_call(&self, c: &Conversation) -> bool {
        !self.history && c.plain()
            || self.unlocked && c.encryption.as_ref().is_some_and(|e| e.state == "on")
    }
    fn current(&self) -> Option<&Conversation> {
        let id = &self.conversation.as_ref()?.0;
        self.list.conversations.iter().find(|c| &c.id == id)
    }
    fn code(&self) -> bool {
        !self.unlocked
            && self
                .current()
                .and_then(|c| c.encryption.as_ref())
                .is_some_and(|e| e.state == "on")
    }
    fn backup_input(&self) -> bool {
        matches!(
            self.security,
            Some(
                Security::Replacement(..)
                    | Security::Reset(_, _, true)
                    | Security::History
                    | Security::Unlock
            )
        )
    }
    fn editable(&self) -> bool {
        self.backup_input() || self.security.is_none() && self.writable()
    }
    /// The conversation takes a message, whatever step lies over it.
    pub(super) fn writable(&self) -> bool {
        if self.history || self.code() {
            return false;
        }
        if self.current().is_some_and(|c| self.differs_from(c)) {
            return false;
        }
        if self.unlocked {
            return true;
        }
        self.conversation.is_none() || self.current().is_some_and(Conversation::plain)
    }
    /// This encrypted conversation's safety code is not the one confirmed:
    /// the person said the numbers differ, or the unlock opened it read only
    /// because the code changed. As on web, this only counts while
    /// encryption is on; a plain conversation goes through its own question
    /// about sending in the clear.
    pub(super) fn differs_from(&self, c: &Conversation) -> bool {
        encrypted(c)
            && (self.standing.get(&c.peer.id) == Some(&Verification::Differs)
                || (self.history || self.changed)
                    && self
                        .conversation
                        .as_ref()
                        .is_some_and(|(id, _)| *id == c.id))
    }
    /// A call may start here: the conversation allows it and, when it is
    /// encrypted, its safety code was not said to differ.
    pub(super) fn callable(&self, c: &Conversation) -> bool {
        self.can_call(c) && !self.differs_from(c)
    }
    /// How the last thing asked for went, in the line over the field.
    pub(super) fn told(&self) -> &'static str {
        self.notice
    }
    /// The open card's refusal, with the attempts left after a wrong code.
    pub(super) fn refusal(&self) -> std::borrow::Cow<'static, str> {
        let wrong = language::worker_message(stellarr_client::encryption::WRONG_CODE);
        match self.backup.and_then(|b| b.remaining) {
            Some(n) if self.notice == wrong && self.backup_input() => wrong_code(n).into(),
            _ => self.notice.into(),
        }
    }
    /// Drops what the device decrypted on the open page.
    fn seal_page(&mut self) {
        if let Some((_, page)) = &mut self.conversation {
            for message in page.messages.iter_mut().filter(|m| m.decrypted) {
                message.decrypted = false;
                drop(Secret::new(std::mem::take(&mut message.content)));
                message.attachments.clear();
            }
        }
    }
    /// Drops what the device decrypted for the rail's rows.
    fn seal_rail(&mut self) {
        for c in &mut self.list.conversations {
            if let Some(last) = c.last_message.as_mut().filter(|m| m.decrypted) {
                last.decrypted = false;
                drop(Secret::new(std::mem::take(&mut last.content)));
                last.attachments.clear();
            }
        }
    }
    /// A row of the rail whose newest message `read` is reads as it does.
    fn read_in_rail(&mut self, read: &Message) {
        let rows = self.list.conversations.iter_mut();
        for last in rows.filter_map(|c| c.last_message.as_mut()) {
            if last.id == read.id && read.decrypted {
                *last = read.clone();
            }
        }
    }
    /// What the side keeps while it is away.
    fn kept(&mut self) -> Self {
        Self {
            list: std::mem::take(&mut self.list),
            ringing: std::mem::take(&mut self.ringing),
            calls: std::mem::take(&mut self.calls),
            declined: self.declined.take(),
            parked: std::mem::take(&mut self.parked),
            out: self.out.take(),
            keyless: self.keyless,
            home: Home::on(self.home.tab),
            ..Default::default()
        }
    }
    /// The open conversation goes with all that was open in it; its draft
    /// waits for it.
    fn leave_conversation(&mut self) {
        self.park_dm_draft();
        self.profile = None;
        self.home.profile = None;
        self.home.drawer = false;
        self.home.find = false;
        self.unlocked = false;
        self.history = false;
        self.security = None;
        self.kept = None;
        self.changed = false;
        self.conversation = None;
        self.extra = Default::default();
        self.later = Default::default();
        self.scroll = 0;
        self.field = Draft::default();
        self.retry = None;
        self.files.clear();
        self.friends.call = None;
        stellarr_ui::text::clear_cache();
    }
    pub fn cursor(&self) -> Cursor {
        match self.hover {
            Some(Button::Input | Button::Find) => Cursor::Text,
            Some(Button::Scrim | Button::Card) => Cursor::Default,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    fn read_local(&mut self, id: &str) {
        if let Some(c) = self.list.conversations.iter_mut().find(|c| c.id == id) {
            c.unread = 0
        }
    }
    /// `shown` says whether the open conversation is on screen: beside its
    /// call it may be shut away, and then what arrives in it is unread too.
    fn append(&mut self, message: Message, shown: bool) {
        // Lines about someone's keys stay in the history but are not news:
        // they neither lift a conversation nor count. Of the other lines only
        // a request to switch encryption on counts, since it waits for an
        // answer. Your own from another device move it, uncounted.
        let line = notices::kind(&message);
        let quiet = matches!(line, Some("device_added" | "keys_reset"));
        let counts = line.is_none_or(|kind| kind == "encryption_requested")
            && (self.list.conversations.iter())
                .any(|c| c.id == message.channel_id && c.peer.id == message.author.id);
        if let Some(i) = self
            .list
            .conversations
            .iter()
            .position(|c| c.id == message.channel_id)
            .filter(|_| !quiet)
        {
            let last = &mut self.list.conversations[i].last_message;
            if last
                .as_ref()
                .is_none_or(|m| m.created_at <= message.created_at)
            {
                *last = Some(message.clone());
            }
            self.list.conversations[..=i].rotate_right(1);
        }
        if let Some((id, page)) = &mut self.conversation
            && *id == message.channel_id
        {
            if page.messages.iter().any(|m| m.id == message.id) {
                return;
            }
            let channel = message.channel_id.clone();
            page.messages.push(message);
            if counts && !shown {
                self.count_unread(&channel)
            }
        } else if counts {
            self.count_unread(&message.channel_id)
        }
    }
    fn count_unread(&mut self, id: &str) {
        if let Some(c) = self.list.conversations.iter_mut().find(|c| c.id == id) {
            c.unread = c.unread.saturating_add(1)
        }
    }
    fn lines(&self, w: u32) -> Vec<(String, Color, Option<&str>)> {
        self.owned_lines(w)
            .into_iter()
            .map(|(text, color, user, _)| (text, color, user))
            .collect()
    }
    /// The lines with the message each belongs to; notes belong to none.
    fn owned_lines(&self, w: u32) -> Vec<OwnedLine<'_>> {
        let mut rows = Vec::new();
        if let Some((_, page)) = &self.conversation {
            // The intro opens a history read to its beginning.
            if page.next_cursor.is_none() {
                rows.extend(
                    self.note_rows(page, None, w)
                        .unwrap_or_default()
                        .into_iter()
                        .map(unowned),
                );
            }
            // The entry before, when it is a message another may join.
            let mut before: Option<&Message> = None;
            let mut day = String::new();
            for (i, message) in page.messages.iter().enumerate() {
                let note = self.note_rows(page, Some(i), w);
                if note.as_ref().is_some_and(Vec::is_empty) {
                    continue;
                }
                if let Some(first) = notices::new_day(&mut day, message) {
                    rows.extend(first.into_iter().map(unowned));
                    before = None;
                }
                if let Some(note) = note {
                    rows.extend(note.into_iter().map(unowned));
                    before = None;
                    continue;
                }
                let mut own = Vec::new();
                if before.is_some_and(|b| notices::same_block(b, message)) {
                    // It goes on under the same name: no head, and no room
                    // after the message before it.
                    rows.pop();
                } else {
                    own.push((
                        message.author.display_name.clone(),
                        LILAC,
                        Some(message.author.id.as_str()),
                    ));
                }
                before = Some(message);
                let body = if message.encrypted.is_some() && !message.decrypted {
                    sealed_words()
                } else {
                    &message.content
                };
                for paragraph in body.split('\n') {
                    own.extend(
                        wrap(paragraph, 15, w.saturating_sub(notices::TEXT as u32)).map(|s| {
                            (
                                s.to_owned(),
                                if message.encrypted.is_some() && !message.decrypted {
                                    DIM
                                } else {
                                    INK
                                },
                                None,
                            )
                        }),
                    );
                }
                if message.decrypted {
                    for (name, _) in message.private_previews() {
                        own.push((
                            tr_fmt!(
                                "Podgląd   ·   {name}",
                                "Preview   ·   {name}",
                                "Vorschau   ·   {name}"
                            ),
                            MINT,
                            None,
                        ))
                    }
                    for (name, _) in message.downloads() {
                        own.push((
                            tr_fmt!(
                                "Pobierz   ·   {name}",
                                "Download   ·   {name}",
                                "Herunterladen   ·   {name}"
                            ),
                            MINT,
                            None,
                        ))
                    }
                } else if message.encrypted.is_none() {
                    for file in message.plain_files() {
                        if let Some(path) = Message::preview(&file) {
                            own.push((path, SOFT, None));
                            own.extend((0..4).map(|_| (String::new(), DIM, None)));
                        }
                        own.push((
                            tr_fmt!(
                                "Pobierz   ·   {}",
                                "Download   ·   {}",
                                "Herunterladen   ·   {}",
                                file.name
                            ),
                            MINT,
                            None,
                        ))
                    }
                }
                own.push((String::new(), DIM, None));
                rows.extend(
                    own.into_iter()
                        .map(|(text, color, user)| (text, color, user, Some(i))),
                );
            }
        }
        rows
    }
}

impl ChatScene {
    pub(super) fn incoming_call(&mut self, update: &stellarr_client::voice::Update) {
        let stellarr_client::voice::Update::Roster(roster) = update else {
            return;
        };
        if self.voice.as_ref().is_some_and(|v| {
            v.rooms.iter().any(|r| r.id == roster.channel_id)
                && v.direct() != Some(&roster.channel_id)
        }) {
            return;
        }
        let p = &mut self.social;
        if p.ringing
            .get(&roster.channel_id)
            .is_some_and(|(seq, _)| *seq >= roster.sequence)
        {
            return;
        }
        let caller = match roster.participants.as_slice() {
            [peer] if peer.user_id != self.shell.me_id => Some(peer.user_id.clone()),
            _ => None,
        };
        if caller.is_none() && p.declined.as_ref() == Some(&roster.channel_id) {
            p.declined = None;
        }
        if caller.is_none()
            && p.call_press
                .as_ref()
                .is_some_and(|(id, _)| id == &roster.channel_id)
        {
            p.call_press = None;
        }
        p.ringing
            .insert(roster.channel_id.clone(), (roster.sequence, caller));
        let people: Vec<_> = (roster.participants.iter())
            .map(|m| m.user_id.clone())
            .collect();
        if people.is_empty() {
            p.calls.remove(&roster.channel_id);
        } else {
            p.calls.insert(roster.channel_id.clone(), people);
        }
    }
    pub(super) fn open_social(&mut self) {
        stellarr_ui::text::clear_cache();
        self.shell.drawer = false;
        self.focus = Focus::default();
        self.social.park_dm_draft();
        let mut p = self.social.kept();
        p.open = true;
        p.pending = true;
        p.friends.asked.push(Op::Refresh);
        // What is known already shows at once; an empty side waits to hear
        // that it is empty.
        let list = &p.list;
        p.home.waiting = list.friends.is_empty()
            && list.conversations.is_empty()
            && list.requests.is_empty()
            && list.blocked.is_empty();
        self.social = p;
        self.action = Some(Action::Social(Op::Refresh));
    }
    pub fn social_presence(&mut self, id: &str, status: &str) {
        let s = &mut self.social.list;
        for u in s
            .friends
            .iter_mut()
            .map(|f| &mut f.user)
            .chain(s.conversations.iter_mut().map(|c| &mut c.peer))
            .chain(s.requests.iter_mut().map(|r| &mut r.user))
        {
            if u.id == id {
                u.profile.presence = status.to_owned();
            }
        }
    }
    pub fn incoming(&mut self, message: Message) -> Option<String> {
        let width = self.social_area().width;
        let shown = self.talk_shown();
        let p = &mut self.social;
        // What arrives in the open conversation is read at once, as the web
        // reads the open conversation whenever its newest message changes:
        // wherever the reader is in its history, and under the gallery, a
        // person's card, the drawer or a security card alike. Only a panel
        // that is not on screen leaves it unread, or a call that has the
        // room while its chat is shut.
        let mark = p.open
            && shown
            && p.current().is_some_and(|c| {
                c.id == message.channel_id && c.peer.id == message.author.id && p.can_call(c)
            })
            && (message.encrypted.is_none() || message.decrypted);
        let id = message.channel_id.clone();
        let before = (p.scroll > 0).then(|| p.lines(width).len());
        p.append(message, shown);
        // A reader up in the history stays where they are; the web's list
        // follows the end only for a reader at it.
        if let Some(before) = before {
            p.scroll += 22 * p.lines(width).len().saturating_sub(before) as i32;
        }
        self.settle_side();
        mark.then_some(id)
    }
    pub fn social_result(&mut self, view: View) -> Option<String> {
        if let View::Encryption(report) = view {
            // The settings may have put the account key on this device.
            if matches!(&report, stellarr_client::encryption::Report::Status(s) if s.unlocked) {
                self.social.keyless = false;
            }
            let mine = std::mem::take(&mut self.social.resetting);
            if let Some(report) = self.reset_report(report, mine) {
                self.encryption_report(report);
            }
            return None;
        }
        let read = self.social_view(view);
        self.settle_side();
        // A security step that opens takes over from a person's card.
        if self.social.open && self.social.security.is_some() {
            self.shell.card = None;
        }
        read
    }
    fn social_view(&mut self, mut view: View) -> Option<String> {
        if let View::Profile(id, _, facts) = view {
            self.profile_facts(&id, facts);
            return None;
        }
        // Lookups nothing waits on: they leave the notice and the pending
        // state alone.
        if let View::Verification(peer, kept) = view {
            self.social.standing.insert(peer, kept);
            return None;
        }
        // The card went when it was pressed. What is under way in the open
        // conversation goes on.
        if let View::Declined(_) = view {
            return None;
        }
        if let View::BackupState(backup) = view {
            let p = &mut self.social;
            let pin = p.pin();
            p.backup = Some(backup);
            p.gone = backup.remaining.is_none();
            if p.pin() != pin {
                // The field changes kind: what was typed for the other goes.
                drop(Secret::new(std::mem::take(&mut p.field).body));
            }
            return None;
        }
        if let View::Error(msg) = view
            && let Some(why) = self.social.kept.take()
        {
            self.kept_refused(msg, why);
            return None;
        }
        if matches!(view, View::AccountChanged | View::Changed(..)) {
            self.clear_profile_input();
            self.social.seal_rail();
        }
        // Shaped runs can contain an entire decrypted line or private draft.
        // Evict before early returns, including stale or background key events.
        if let View::Newest(message) = view {
            let list = &mut self.social.list.conversations;
            let last = (list.iter_mut().find(|c| c.id == message.channel_id))
                .and_then(|c| c.last_message.as_mut());
            if let Some(last) = last.filter(|last| last.id == message.id) {
                *last = message;
            }
            return None;
        }
        if matches!(
            &view,
            View::AccountChanged
                | View::Changed(..)
                | View::History(..)
                | View::List(_)
                | View::Invited(..)
                | View::Conversation(..)
                | View::Unlocked(..)
                | View::BackupSaved
        ) {
            stellarr_ui::text::clear_cache();
        }
        if let View::List(list)
        | View::Conversation(list, ..)
        | View::Sync(list)
        | View::Invited(_, _, list) = &mut view
        {
            // The keys at hand open one conversation at a time. What was read
            // before stays readable until the keys go.
            for c in &mut list.conversations {
                let read = (self.social.list.conversations.iter())
                    .filter_map(|c| c.last_message.as_ref())
                    .find(|m| m.decrypted && c.last_message.as_ref().is_some_and(|n| n.id == m.id));
                if let Some(read) = read {
                    c.last_message = Some(read.clone());
                }
            }
            for user in list
                .friends
                .iter()
                .map(|f| &f.user)
                .chain(list.conversations.iter().map(|c| &c.peer))
                .chain(list.requests.iter().map(|r| &r.user))
            {
                if let Some(url) = &user.avatar_url {
                    self.avatar_url(user.id.clone(), url.clone());
                }
            }
        }
        if !self.social.open
            && matches!(view, View::List(_) | View::Error(_) | View::Invited(..))
            && self.shell.relation.take().is_some()
        {
            // A friendship change sent from the member menu, panel closed.
            match view {
                View::List(list) => self.social.list = list,
                View::Invited(name, answer, list) => {
                    self.social.list = list;
                    self.notice(&friends::invite_text(answer, &name));
                }
                View::Error(e) => self.notice(language::worker_message(e)),
                _ => {}
            }
            return None;
        }
        let shown = self.talk_shown();
        let p = &mut self.social;
        if let View::Sync(mut list) = view {
            if p.profile
                .as_ref()
                .is_some_and(|draft| list.blocked.iter().any(|u| u.id == draft.peer))
            {
                p.profile = None;
            }
            if !p.open {
                p.list = list;
                return None;
            }
            // A list read before the open conversation's own receipt still has
            // it unread. Its newest message is on screen, so it is read, as
            // the web reads the open conversation whenever its count changes.
            // Beside its call it is so only while its chat is open.
            let mut seen = None;
            if shown
                && let Some((id, page)) = &p.conversation
                && let Some(c) = list.conversations.iter_mut().find(|c| &c.id == id)
                && c.unread > 0
                && let (Some(newest), Some(last)) = (page.messages.last(), &c.last_message)
                && newest.id == last.id
                && (newest.encrypted.is_none() || newest.decrypted)
            {
                c.unread = 0;
                seen = Some(id.clone());
            }
            // This refresh updates the directory, never the active trust state,
            // composer, pending operations, unlock prompt or transcript.
            if let Some(current) = p.current() {
                if let Some(c) = list
                    .conversations
                    .iter_mut()
                    .find(|c| c.id == current.id && c.peer.id == current.peer.id)
                {
                    c.encryption = current.encryption.clone();
                } else {
                    // The conversation disappeared (e.g. a block). Its draft
                    // waits for it to come back. Never reinterpret private
                    // input as a username or another DM.
                    stellarr_ui::text::clear_cache();
                    if let Some(v) = self
                        .voice
                        .as_mut()
                        .filter(|v| v.direct() == Some(current.id.as_str()))
                    {
                        v.select(None)
                    }
                    p.park_dm_draft();
                    drop(Secret::new(std::mem::take(&mut p.field).body));
                    self.images.gallery = None;
                    p.profile = None;
                    p.home.profile = None;
                    p.home.find = false;
                    p.home.focus = None;
                    p.confirm = None;
                    p.friends.menu = None;
                    p.friends.ask = None;
                    p.friends.call = None;
                    p.conversation = None;
                    p.unlocked = false;
                    p.history = false;
                    p.security = None;
                    p.kept = None;
                    p.changed = false;
                    p.extra = Default::default();
                    p.later = Default::default();
                    p.files.clear();
                    p.retry = None;
                    p.notice = tr!(
                        "Rozmowa jest już niedostępna.",
                        "Chat no longer available.",
                        "Chat nicht mehr verfügbar."
                    );
                }
            }
            p.list = list;
            p.home.waiting = false;
            p.pressed = None;
            self.friends_synced();
            return seen;
        }
        if matches!(view, View::AccountChanged) {
            // The account key changed: this device may keep the new one.
            p.keyless = false;
            if let Some(c) = p
                .current()
                .filter(|c| !c.plain() || p.history || p.unlocked)
            {
                let changed = View::Changed(c.id.clone(), c.encryption.clone());
                return self.social_result(changed);
            }
            let code = p.backup_input();
            if p.security.take().is_some() {
                if code {
                    drop(Secret::new(std::mem::take(&mut p.field).body));
                }
                p.hover = None;
                p.pressed = None;
                p.confirm = None;
                p.notice = tr!(
                    "Zmiana zabezpieczeń konta.",
                    "Account security changed.",
                    "Kontosicherheit geändert."
                );
                p.resume_dm_draft();
            }
            return None;
        }
        match &view {
            // What went out leaves its draft, wherever the reader is now.
            View::Sent(message) => p.draft_arrived(&message.channel_id),
            View::Queued(id) => p.draft_arrived(id),
            _ => {}
        }
        if let View::Changed(id, _) = &view
            && let Some(v) = self
                .voice
                .as_mut()
                .filter(|v| v.direct() == Some(id.as_str()))
        {
            v.select(None);
        }
        if !p.open {
            // An unblock from the settings answers with fresh lists; they wait
            // here for the panel.
            if let View::List(list) = view {
                p.list = list;
            }
            return None;
        }
        // A shared screen stops before the side shows a recovery key or a
        // safety code. The web stops nothing here: conversations, encrypted
        // ones too, leave the call as it was, the camera always.
        let secret = matches!(
            view,
            View::Prepared(_) | View::Replacement(..) | View::Safety(_)
        );
        if secret && let Some(v) = self.voice.as_mut().filter(|v| v.sharing()) {
            v.stop(stellarr_client::voice::Source::Screen);
        }
        if let View::Changed(id, encryption) = view {
            if let Some(c) = p.list.conversations.iter_mut().find(|c| c.id == id) {
                c.encryption = encryption;
            }
            if p.current().is_some_and(|c| c.id == id) {
                self.images.gallery = None;
                p.park_dm_draft();
                drop(Secret::new(std::mem::take(&mut p.field).body));
                if matches!(
                    self.action,
                    Some(Action::Social(_) | Action::Browse | Action::Photo(_))
                ) {
                    self.action = None;
                    p.pending = false;
                    p.transferring = false;
                    p.resetting = false;
                }
                p.security = None;
                p.switching = None;
                p.friends.ask = None;
                p.retry = None;
                p.files.clear();
                p.unlocked = false;
                p.history = false;
                p.kept = None;
                p.changed = false;
                p.extra = Default::default();
                p.later = Default::default();
                p.hover = None;
                p.pressed = None;
                p.confirm = None;
                p.home.focus = None;
                p.seal_page();
                p.resume_dm_draft();
                p.notice = tr!(
                    "Zmiana zabezpieczeń rozmowy.",
                    "Chat security changed.",
                    "Chat-Sicherheit geändert."
                );
            }
            return None;
        }
        let preview_allowed = p.pending && p.transferring && (p.unlocked || p.history);
        let asked = p.friends.answered(&view);
        let under_way = p.switching == Some(Switching::UnderWay);
        p.switching = match (&view, p.switching) {
            (View::Error(_), Some(_)) => Some(Switching::Failed),
            _ => None,
        };
        p.pending = !p.friends.asked.is_empty();
        p.transferring = false;
        // An answer to the lists leaves the keyboard, and what another one
        // said, where they are.
        if asked.is_none() || !matches!(view, View::List(_) | View::Invited(..)) {
            p.home.focus = None;
            p.notice = "";
        }
        match view {
            View::AccountChanged
            | View::Changed(..)
            | View::Sync(_)
            | View::Newest(_)
            | View::Profile(..)
            | View::Encryption(_)
            | View::BackupState(_)
            | View::Declined(_)
            | View::Verification(..) => {
                unreachable!()
            }
            View::Invited(name, answer, list) => {
                if p.conversation.is_none() {
                    if answer == stellarr_client::social::Invite::Sent {
                        p.friends.add = Draft::default();
                    }
                    p.friends.answer = Some((answer, name));
                }
                p.list = list;
                self.friends_synced();
            }
            View::Queued(id) => {
                if p.current().is_some_and(|c| c.id == id && c.plain()) {
                    p.extra = Default::default();
                    p.later = Default::default();
                    p.notice = tr!(
                        "Wiadomość zaplanowana.",
                        "Message scheduled.",
                        "Nachricht geplant."
                    );
                }
            }
            // The chat it was asked from may have been shut since.
            View::Emoji(values) if shown => {
                if p.current().is_some_and(|c| p.can_call(c)) && p.security.is_none() {
                    p.extra.emoji(values);
                    p.extra.recent(&self.entries.recent);
                }
            }
            View::Emoji(_) => {}
            View::Preview(room, file, picture) => {
                if preview_allowed
                    && let Some((id, page)) = &p.conversation
                    && *id == room
                {
                    let found = page.messages.iter().filter(|m| m.decrypted).find_map(|m| {
                        let f = m.attachments.iter().find(|f| f["id"] == file)?;
                        let save = m
                            .downloads()
                            .map(|(_, op)| op)
                            .find(|op| matches!(op, Op::Download(.., id) if *id == file));
                        Some((f["name"].as_str()?.to_owned(), save))
                    });
                    if let Some((name, save)) = found {
                        self.private_gallery(name, picture, save);
                    }
                }
            }
            View::Saved => {
                p.notice = tr!(
                    "Zapisano plik w folderze Pobrane.",
                    "Saved the file to Downloads.",
                    "Datei im Download-Ordner gespeichert."
                )
            }
            View::Prepared(code) => {
                p.saved = false;
                // Keys set up here may be kept on this device.
                p.keyless &= code.is_some();
                p.security = code.map(Security::Backup);
                // As web, the keys are all it waited for: the request or
                // the consent goes at once, unless what it was pressed for
                // has changed meanwhile.
                if p.security.is_none()
                    && under_way
                    && let Some(c) = p.current().filter(|c| !encrypted(c))
                {
                    // Their request is confirmed; without one, ours is sent.
                    let theirs = c.encryption.as_ref().is_some_and(|e| {
                        e.state == "requested" && e.requested_by_id.as_ref() == Some(&c.peer.id)
                    });
                    let op = Op::Enable(c.id.clone(), theirs);
                    if self.quietly(op) {
                        self.social.pending = true;
                        self.social.switching = Some(Switching::UnderWay);
                    }
                }
            }
            View::Reviewed(code, false) => {
                p.differed = false;
                p.security = Some(Security::Review(code))
            }
            View::Reviewed(_, true) => {
                // The device keeps the match. A locked or read-only
                // conversation opens next, with the kept key or the code.
                p.differed = false;
                p.security = None;
                p.changed = false;
                if let Some(peer) = p.current().map(|c| c.peer.id.clone()) {
                    p.standing.remove(&peer);
                }
                if p.code() {
                    self.unlock_kept(Kept::Ask);
                } else {
                    p.notice = tr!("Kod zgodny.", "Codes match.", "Codes stimmen überein.");
                    self.look_up();
                }
            }
            View::History(id, page) => {
                p.kept = None;
                if let Some(c) = p.current().filter(|c| c.id == id) {
                    // An encrypted conversation answers read only when its
                    // safety code changed or was said to differ.
                    let changed = encrypted(c);
                    // The account key opened it, so this device keeps it.
                    p.keyless &= !changed;
                    p.history = true;
                    p.unlocked = false;
                    p.security = None;
                    p.scroll = 0;
                    p.notice = if changed {
                        p.friends.call = None;
                        p.wanted = None;
                        language::worker_message(stellarr_client::encryption::CODE_CHANGED)
                    } else {
                        tr!(
                            "Tylko historia · otwórz rozmowę ponownie, aby wrócić.",
                            "History only · reopen the chat to return.",
                            "Nur Verlauf · Chat erneut öffnen, um zurückzukehren."
                        )
                    };
                    p.conversation = Some((id, page));
                    if changed {
                        self.look_up();
                    }
                }
            }
            View::Safety(code) => {
                p.differed = false;
                p.security = Some(Security::Compare(code))
            }
            View::Error(msg) => {
                if !p.friends.opening() {
                    // A mistyped code leaves the card open, and the call waits
                    // for the right one.
                    if !matches!(p.security, Some(Security::Unlock)) {
                        p.friends.call = None;
                        p.wanted = None;
                    }
                    if p.conversation.is_none() {
                        p.profile = None;
                    }
                }
                // A card stays open with the refusal in it; what was typed
                // went with the attempt.
                p.notice = match &p.security {
                    Some(Security::Compare(code)) if code.is_empty() => {
                        web!("e2ee.safety.failed")
                    }
                    _ => language::worker_message(msg),
                };
                if matches!(p.security, Some(Security::Replacement(..))) {
                    // One try is all a new code is good for: another one is
                    // made from the old PIN again.
                    p.security = Some(if p.code() {
                        Security::Unlock
                    } else {
                        Security::History
                    });
                    p.saved = false;
                }
                if msg == stellarr_client::encryption::WRONG_CODE {
                    // The attempts left come with the backup's state.
                    if let Some(b) = &mut p.backup {
                        b.remaining = None;
                    }
                    self.quietly(Op::BackupState);
                } else if msg == stellarr_client::encryption::BACKUP_DELETED {
                    p.gone = true;
                } else if msg == stellarr_client::encryption::CODE_CHANGED {
                    // An unlock or a send refused because the code changed:
                    // the note under the transcript offers the comparison.
                    p.changed = p.current().is_some_and(encrypted);
                    self.look_up();
                }
            }
            View::Replacement(code, ticket, legacy) => {
                p.saved = false;
                p.security = Some(Security::Replacement(code, ticket, legacy))
            }
            View::BackupSaved => {
                p.notice = tr!(
                    "Zmieniono kod odzyskiwania.",
                    "Recovery code changed.",
                    "Wiederherstellungscode geändert."
                );
                p.security = None;
                p.gone = false;
                // The new backup's key is kept here: a locked conversation
                // opens with it.
                p.keyless = false;
                if p.code() && !p.history {
                    self.unlock_kept(Kept::Open);
                } else {
                    p.resume_dm_draft();
                }
            }
            View::Unlocked(id, page) => {
                p.kept = None;
                if p.current().is_some_and(|c| c.id == id) {
                    // A code typed now is kept on this device.
                    p.keyless = false;
                    p.unlocked = true;
                    p.history = false;
                    p.changed = false;
                    p.security = None;
                    p.scroll = 0;
                    let mark = page
                        .messages
                        .iter()
                        .all(|m| m.encrypted.is_none() || m.decrypted);
                    if let Some(newest) = page.messages.last() {
                        p.read_in_rail(newest);
                    }
                    p.conversation = Some((id.clone(), page));
                    p.resume_dm_draft();
                    p.restore_profile(true);
                    // A call may have waited for the key.
                    self.call_waited();
                    self.look_up();
                    if mark && self.talk_shown() {
                        self.social.read_local(&id);
                        return Some(id);
                    }
                }
            }
            View::List(list) => {
                // News for the lists change nothing else; an answer to what
                // was pressed in a conversation leaves it.
                if asked.is_none() && p.conversation.is_some() {
                    p.leave_conversation();
                }
                p.list = list;
                p.home.waiting = false;
                let blocked = |peer: &str| p.list.blocked.iter().any(|u| u.id == peer);
                if p.profile.as_ref().is_some_and(|draft| blocked(&draft.peer)) {
                    p.profile = None;
                }
                self.friends_synced();
            }
            // Another one was pressed since, and that one opens.
            View::Conversation(list, ..) if p.friends.opening() => {
                p.list = list;
                self.friends_synced();
            }
            View::Conversation(list, id, page) => {
                p.park_dm_draft();
                p.home.leave_page();
                p.home.waiting = false;
                p.friends.add = Draft::default();
                p.friends.answer = None;
                p.home.drawer = false;
                p.home.find = false;
                p.home.profile = None;
                p.unlocked = false;
                p.history = false;
                p.security = None;
                p.kept = None;
                p.changed = false;
                p.field = Draft::default();
                p.later = Default::default();
                p.retry = None;
                p.files.clear();
                p.list = list;
                p.scroll = 0;
                let mark = p
                    .list
                    .conversations
                    .iter()
                    .any(|c| c.id == id && c.unread > 0 && c.plain());
                p.conversation = Some((id.clone(), page));
                p.resume_dm_draft();
                p.restore_profile(false);
                p.friends.menu = None;
                p.friends.ask = None;
                // A call from a Friends row, or theirs being answered, waited
                // for the verified conversation. An encrypted one opens with
                // the key kept on this device first; a call that waits for
                // it asks for the code where no key is kept.
                let calls = p.friends.call.is_some()
                    && p.current().map(|c| &c.peer.id) == p.friends.call.as_ref();
                if !p.code() {
                    self.call_waited();
                } else if calls {
                    self.unlock_kept(Kept::Ask);
                } else {
                    p.friends.call = None;
                    p.wanted = None;
                    self.unlock_kept(Kept::Open);
                }
                if mark && self.talk_shown() {
                    self.social.read_local(&id);
                    return Some(id);
                }
            }
            View::Older(id, mut older) => {
                if let Some((current, page)) = &mut p.conversation
                    && *current == id
                {
                    older.messages.append(&mut page.messages);
                    *page = older;
                }
            }
            View::Sent(message) => {
                let here = p.conversation.as_ref().map(|(id, _)| id.as_str());
                if here == Some(message.channel_id.as_str()) {
                    p.scroll = 0;
                }
                p.append(message, true);
            }
            View::Marked(id) => p.read_local(&id),
        }
        None
    }
    fn social_area(&self) -> BoxArea {
        let (x, w) = self.talk_span();
        // A taller message row lifts the transcript, file list and status.
        let lift = if self.row_shown() {
            let row = self.dm_row(x, w);
            row.frame.height as i32 - 42 + row.strip + self.dm_waiting_reserve()
        } else {
            // A note whose button label wraps.
            self.composer_off_lift(w)
        };
        BoxArea {
            x,
            width: w,
            end: x + w as i32,
            bottom: self.geometry.h as i32 - 57 - self.field_foot() - lift,
        }
    }
    fn social_buttons(&self) -> Vec<(Button, Rect, &'static str)> {
        if self.social.extra.picking() {
            return self.dm_grid_buttons();
        }
        if let Some(list) = self.dm_when_controls() {
            return list;
        }
        if let Some(list) = self.dm_menu_controls() {
            return list;
        }
        if self.social.security.is_some() {
            return self.dialog_controls();
        }
        let mut list = self
            .overlay_controls()
            .unwrap_or_else(|| self.social_layer());
        // The dock's open panel lies over everything, its background last,
        // and an incoming call's card over that.
        list.splice(0..0, self.dm_pop_controls());
        list.splice(0..0, self.banner_controls());
        list
    }
    /// The room's controls under any menu, drawer or confirmation.
    fn social_layer(&self) -> Vec<(Button, Rect, &'static str)> {
        let BoxArea { x, end, .. } = self.social_area();

        let mut controls = vec![
            (
                Button::Back,
                Rect::new(x, 14, 66, 34),
                web!("activities.back"),
            ),
            (
                Button::Refresh,
                Rect::new(end - 76, 14, 76, 34),
                tr!("Odśwież", "Refresh", "Neu laden"),
            ),
        ];
        // An open step's card takes the input (`dialog_controls`); this
        // layer is what it covers.
        if !self.home_controls(&mut controls) {
            self.talk_controls(&mut controls);
        }
        controls
    }
    /// The conversation's own controls, wherever it stands: its messages,
    /// its field and the note in place of the field.
    fn talk_controls(&self, controls: &mut Vec<(Button, Rect, &'static str)>) {
        let p = &self.social;
        let BoxArea {
            x,
            width,
            end,
            bottom,
        } = self.social_area();
        // The encryption controls live in the profile's rows; with the
        // profile off screen, the note in place of the composer keeps the
        // one action that unblocks writing.
        if let Some((_, Some(r))) = self.composer_off_layout()
            && let Some((_, Some((b, t)))) = self.composer_off()
        {
            controls.push((b, r, t));
        }
        if self.dm_composing() {
            let row = self.dm_row(x, width);
            if let Some(r) = self.dm_waiting_show(row.base()) {
                controls.push((Button::ShowScheduled, r, web!("scheduled.bar.show")));
            }
            controls.push((Button::Browse, row.lead, "plus"));
            if let Some((_, remove)) = row.chip {
                controls.push((Button::DropTime, remove, "x"));
            }
            for (button, r) in row.slots {
                if let Some(button) = button {
                    let icon = if button == Button::Emoji {
                        "smiley"
                    } else {
                        "clock"
                    };
                    controls.push((button, r, icon));
                }
            }
            if let Some(r) = row.send {
                controls.push((Button::Submit, r, "send"));
            }
            controls.push((Button::Input, row.frame, ""));
        } else if p.editable() && p.security.is_none() {
            let plain = p.current().is_some_and(Conversation::plain);
            controls.push((
                Button::Emoji,
                Rect::new(end - 82, bottom + 15, 36, 42),
                "smiley",
            ));
            if plain {
                controls.push((
                    Button::Queue,
                    Rect::new(end - 122, bottom + 15, 36, 42),
                    "clock",
                ))
            }
            controls.push((
                Button::Browse,
                Rect::new(x, bottom + 15, 38, 42),
                "paperclip",
            ));
            controls.push((
                Button::Input,
                Rect::new(
                    x + 42,
                    bottom + 15,
                    width.saturating_sub(if plain { 168 } else { 128 }),
                    42,
                ),
                "",
            ));
            controls.push((
                Button::Submit,
                Rect::new(end - 42, bottom + 15, 42, 42),
                "send",
            ));
        }
        if let Some((id, page)) = &p.conversation {
            if let Some(r) = self.dm_latest_rect() {
                controls.push((Button::Latest, r, "caret"));
            }
            {
                let (columns, start, visible) = self.social_area().file_grid(p.files.len());
                let cell = width / columns as u32;
                for i in 0..p.files.len() {
                    let left = x + (i % columns) as i32 * cell as i32;
                    let top = start + (i / columns) as i32 * 22;
                    controls.push((
                        Button::RemoveFile(i),
                        Rect::new(left, top, cell.saturating_sub(3), 20),
                        "",
                    ));
                }
                let lines = p.lines(width);
                let top = room::TOP + visible - 22 * lines.len() as i32 + p.scroll;
                for (i, (path, _, _)) in lines
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, color, _))| *color == SOFT)
                {
                    let rect = Rect::new(x + notices::TEXT, top + i as i32 * 22 + 2, 104, 104);
                    if let Some(r) =
                        rect.intersection(Rect::new(x, room::TOP, width, visible as u32))
                    {
                        controls.push((
                            Button::Preview(path.strip_suffix("/preview").unwrap_or(path).into()),
                            r,
                            "",
                        ))
                    }
                }
                let shown = Rect::new(x, room::TOP, width, (start - room::TOP).max(0) as u32);
                for (i, (id, ..)) in lines
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, color, _))| *color == notices::NOTE)
                {
                    for (b, r, t) in self.note_controls(id, x, width, top + i as i32 * 22) {
                        if r.intersection(shown) == Some(r) {
                            controls.push((b, r, t));
                        }
                    }
                }
                for ((i, _), op) in lines
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, color, _))| *color == MINT)
                    .zip(page.messages.iter().flat_map(|m| {
                        m.private_previews()
                            .chain(m.downloads())
                            .map(|(_, op)| op)
                            .chain(m.plain_files().map(|file| Op::SaveFile(Box::new(file))))
                    }))
                {
                    let y = top + i as i32 * 22;
                    if y >= room::TOP && y + 22 <= start {
                        controls.push((
                            Button::Run(op),
                            Rect::new(
                                x + notices::TEXT,
                                y,
                                width.saturating_sub(notices::TEXT as u32),
                                22,
                            ),
                            "",
                        ));
                    }
                }
            }
            if let Some(cursor) = &page.next_cursor {
                controls.push((
                    Button::Run(Op::Read(id.clone(), Some(cursor.clone()))),
                    Rect::new(end - 36, room::TOP, 36, 28),
                    "history",
                ))
            }
        }
    }
    pub(super) fn social_event(&mut self, event: Event) {
        match event {
            Event::Move(x, y) => self.social.home.mouse = Some((x, y)),
            Event::Leave => self.social.home.mouse = None,
            _ => {}
        }
        if self.social.extra.picking() {
            self.dm_picker_event(&event);
            return;
        }
        if self.social.later.when.is_some() && self.dm_when_event(&event) {
            return;
        }
        // An open message menu takes every input, the send button's too.
        if self.dm_menu_open() && self.dm_message_menu_event(&event) {
            return;
        }
        if self.social.later.menu.is_some() && self.dm_send_menu_event(&event) {
            return;
        }
        if self.dm_send_menu_opens(&event) {
            return;
        }
        if self.dm_message_menu_event(&event) {
            return;
        }
        if self.slide_event(&event) {
            return;
        }
        let area = self.social_area();
        let controls = self.social_buttons();
        let composing = self.dm_composing();
        let text = composing.then(|| self.dm_row(area.x, area.width).text);
        let over_talk = self.talk_place() == beside::Place::Room
            || self
                .chat_rect()
                .zip(self.pointer)
                .is_some_and(|(r, (x, y))| r.contains(x, y));
        let shown = self.talk_shown() && !self.floating();
        let event = match self.home_event(event, &controls) {
            Some(e) => e,
            None => return self.follow_row(),
        };
        let p = &mut self.social;
        let action = match event {
            Event::Move(x, y) => {
                // Kept for a person's card, which closes on a press outside
                // what it hangs off.
                self.pointer = Some((x, y));
                p.hover = controls
                    .iter()
                    .find(|(_, r, _)| r.contains(x, y))
                    .map(|(b, _, _)| b.clone());
                return;
            }
            Event::Down => {
                p.pressed = p
                    .hover
                    .clone()
                    .filter(|b| controls.iter().any(|(c, ..)| c == b));
                return;
            }
            Event::Up => match p.pressed.take() {
                Some(b) if p.hover.as_ref() == Some(&b) => b,
                _ => return,
            },
            Event::Leave | Event::Blur => {
                p.hover = None;
                p.pressed = None;
                return;
            }
            // As on the web, Escape closes what lies over a conversation and
            // never leaves it, so its draft and files stay as they are.
            Event::Key(Key::Escape)
                if p.conversation.is_some()
                    && p.confirm.is_none()
                    && p.security.is_none()
                    && !p.extra.open()
                    && !(p.pending && p.transferring) =>
            {
                return;
            }
            Event::Key(Key::Escape) => Button::Back,
            Event::Key(Key::Enter) => p
                .home
                .focus
                .clone()
                .filter(|b| controls.iter().any(|(c, ..)| c == b))
                .unwrap_or(Button::Submit),
            // The wheel turns the conversation where it is; over its call it
            // does nothing to it.
            Event::Scroll(_) if !over_talk => return,
            Event::Scroll(delta) => {
                let visible = area.file_grid(p.files.len()).2;
                if let Some((_, page)) = &p.conversation {
                    let lines = p.lines(area.width).len() as i32;
                    let was = p.scroll;
                    p.scroll = (p.scroll - delta.clamp(-640, 640) as i32)
                        .clamp(0, (22 * lines - visible).max(0));
                    if was == 0 && p.scroll > 0 {
                        p.left_at = page.messages.last().map(|m| m.id.clone());
                    }
                }
                p.hover = None;
                return;
            }
            Event::Drop(path)
                if !p.pending
                    && p.security.is_none()
                    && p.current().is_some_and(|c| p.can_call(c))
                    && p.editable()
                    && !p.home.drawer
                    && !p.home.find
                    && shown =>
            {
                p.add_file(Source::Path(path));
                return;
            }
            Event::Text(text) if p.takes_words() => {
                let text = if p.pin() {
                    let room = 6usize.saturating_sub(p.field.body.len());
                    text.chars()
                        .filter(char::is_ascii_digit)
                        .take(room)
                        .collect()
                } else if composing {
                    // Shift+Enter and pasted lines stay in a message, as on web.
                    text.replace("\r\n", "\n").replace('\r', "\n")
                } else {
                    text.replace(['\n', '\r'], " ")
                };
                if p.backup_input() && p.field.body.len() + text.len() > 128 {
                    return;
                }
                p.field.insert(&text);
                p.retry = None;
                p.notice = "";
                return;
            }
            Event::Key(key) if p.takes_words() => {
                // The message row moves by visual line like the channel field.
                if let Some(r) = text {
                    if let Some(data) = p.field.key_at(r, true, false, key, false) {
                        self.action = Some(Action::Copy(data))
                    }
                } else {
                    p.field.edit(key);
                }
                if matches!(key, Key::Delete | Key::Backspace) {
                    p.retry = None;
                }
                return;
            }
            _ => return,
        };
        // The call's dock and the activity's row answer while anything is
        // pending, as the voice strip always has.
        if let Button::Footer(c) = action {
            self.dm_footer_press(c);
            return;
        }
        // Nor does the chat beside the call wait for what is under way in it.
        if matches!(action, Button::Chat | Button::HideChat) {
            self.friends_nav(&action);
            return;
        }
        // A press on the card itself is nothing; beside it, or on its cross,
        // the step closes. Enter in a new code's password saves the code.
        let action = match action {
            Button::Card => return,
            Button::Scrim | Button::Dismiss if self.social.security.is_some() => Button::Back,
            Button::Submit
                if matches!(
                    self.social.security,
                    Some(Security::Backup(_) | Security::Replacement(..) | Security::Reset(..))
                ) =>
            {
                Button::Confirm
            }
            other => other,
        };
        // Nor does an incoming call wait for what is under way.
        if action == Button::Answer {
            self.answer_call();
            return;
        }
        if let Button::Run(Op::Decline(id)) = action {
            self.decline_call(id);
            return;
        }
        let p = &mut self.social;
        if p.busy() {
            if action == Button::Back && p.transferring {
                p.transferring = false;
                self.action = Some(Action::Social(Op::CancelTransfer));
            }
            return;
        }
        if action == Button::ShowScheduled {
            self.show_dm_scheduled();
            return;
        }
        if action == Button::DropTime {
            let p = &mut self.social;
            p.later.at = None;
            p.home.focus = None;
            p.notice = "";
            return;
        }
        if action == Button::Submit && self.schedule_dm_draft() {
            return;
        }
        if self.social.extra.open() || matches!(action, Button::Queue | Button::Emoji) {
            self.composer_action(action);
            return;
        }
        if let Button::Preview(source) = action {
            if let Some((_, page)) = &self.social.conversation {
                let items = page
                    .messages
                    .iter()
                    .flat_map(Message::plain_files)
                    .filter(|file| file.content_type.starts_with("image/"))
                    .map(|file| (format!("/assets/{}", file.id), file.name))
                    .collect();
                self.gallery(items, &source);
            }
            return;
        }
        if self.open_person_card(&action) || self.friends_nav(&action) || self.navigate(&action) {
            return;
        }
        let p = &mut self.social;
        let op = match action {
            Button::RemoveFile(index) if index < p.files.len() => {
                p.files.remove(index);
                p.notice = "";
                p.retry = None;
                p.hover = None;
                return;
            }
            Button::Disable => {
                let Some(c) = p.current().filter(|c| !c.plain()) else {
                    return;
                };
                if self.voice.as_ref().is_some_and(|v| v.current.is_some()) {
                    p.notice = tr!(
                        "Zakończ połączenie przed zmianą.",
                        "End the call before switching.",
                        "Vor dem Wechsel auflegen."
                    );
                    return;
                }
                let mine = c.encryption.as_ref().is_some_and(|e| {
                    e.state == "requested" && e.requested_by_id.as_ref() != Some(&c.peer.id)
                });
                let op = Op::Disable(c.id.clone(), c.peer.id.clone(), c.encryption.clone());
                if !mine {
                    p.friends.menu = None;
                    p.friends.ask = Some(op);
                    p.hover = None;
                    p.notice = "";
                    return;
                }
                // Our own request goes back without a question, as on web.
                op
            }
            Button::History => {
                if self.voice.as_ref().is_some_and(|v| v.current.is_some()) {
                    p.notice = tr!(
                        "Zakończ połączenie przed otwarciem historii.",
                        "End the call before opening the history.",
                        "Vor dem Öffnen des Verlaufs auflegen."
                    );
                    return;
                }
                // The card's code takes the field; the draft waits.
                p.park_dm_draft();
                p.security = Some(Security::History);
                p.notice = "";
                p.hover = None;
                // An old PIN backup asks for the PIN.
                self.quietly(Op::BackupState);
                return;
            }
            Button::Unlock => {
                if p.code() && !p.history && p.kept.is_none() {
                    self.unlock_kept(Kept::Ask);
                }
                return;
            }
            Button::Forgot => {
                if matches!(p.security, Some(Security::Unlock | Security::History)) {
                    drop(Secret::new(std::mem::take(&mut p.field).body));
                    // The call that waited for the old keys has none to
                    // start with.
                    p.friends.call = None;
                    p.wanted = None;
                    p.security = Some(Security::Forgot);
                    p.notice = "";
                    p.hover = None;
                    p.home.focus = None;
                }
                return;
            }
            Button::Fresh
                if self
                    .voice
                    .as_ref()
                    .is_some_and(|v| v.current.is_some() || v.source().is_some()) =>
            {
                p.notice = tr!(
                    "Zakończ połączenie przed zmianą kluczy.",
                    "End the call before changing the keys.",
                    "Vor dem Schlüsselwechsel auflegen."
                );
                return;
            }
            Button::Fresh => Op::Encryption(Task::PrepareReset),
            Button::Saved => {
                if matches!(
                    p.security,
                    Some(Security::Backup(_) | Security::Replacement(..) | Security::Reset(..))
                ) {
                    p.saved = !p.saved;
                }
                return;
            }
            Button::Differ => {
                if let (Some(Security::Compare(_) | Security::Review(_)), Some(c)) =
                    (&p.security, p.current())
                {
                    // Writing and calls wait until the numbers are compared
                    // again; the device keeps that across restarts.
                    let peer = c.peer.id.clone();
                    p.standing.insert(peer.clone(), Verification::Differs);
                    p.differed = true;
                    self.quietly(Op::Differ(peer));
                }
                return;
            }
            Button::Back if p.security.is_some() => {
                stellarr_ui::text::clear_cache();
                if p.backup_input() {
                    drop(Secret::new(std::mem::take(&mut p.field).body));
                }
                p.security = None;
                p.friends.call = None;
                p.wanted = None;
                p.resume_dm_draft();
                p.notice = "";
                return;
            }
            // The new code's button waits for the box that says it was saved.
            Button::Confirm
                if matches!(
                    p.security,
                    Some(Security::Backup(_) | Security::Replacement(..) | Security::Reset(..))
                ) && !p.code_ready() =>
            {
                return;
            }
            // Numbers said to differ are not confirmed from the same card.
            Button::Confirm if p.differs() => return,
            Button::Confirm => match &p.security {
                // Still being worked out.
                Some(Security::Compare(code)) if code.is_empty() => return,
                // The device keeps the confirmed code, as web does.
                Some(Security::Review(pin) | Security::Compare(pin)) => {
                    let Some(c) = p.current() else { return };
                    Op::Review(c.id.clone(), c.peer.id.clone(), Some(pin.clone()))
                }
                Some(Security::Replacement(_, ticket, _)) => {
                    let password = Secret::new(std::mem::take(&mut p.field).body);
                    Op::ReplaceBackup(ticket.clone(), password)
                }
                Some(Security::Reset(_, ticket, _)) => {
                    let password = Secret::new(std::mem::take(&mut p.field).body);
                    Op::Encryption(Task::Reset(ticket.clone(), password))
                }
                Some(Security::Forgot | Security::History | Security::Unlock) => return,
                Some(Security::Backup(code)) => Op::Setup(code.clone()),
                None => return,
            },
            Button::Browse if p.current().is_some_and(|c| p.can_call(c)) => {
                self.action = Some(Action::Browse);
                return;
            }
            Button::Call => {
                self.call_here(None);
                return;
            }
            Button::Refused(_) => {
                p.friends.refused = p.current().map(|c| c.peer.id.clone());
                return;
            }
            // Down to the end and back to the field, as the web's catch-up.
            Button::Latest => {
                p.scroll = 0;
                p.hover = None;
                p.home.focus = None;
                self.give_field_keys(true);
                return;
            }
            Button::CloseNotice => {
                p.friends.refused = None;
                return;
            }
            Button::Later(id) => {
                p.friends.dismissed.push(id);
                p.hover = None;
                return;
            }
            Button::Camera => {
                self.camera_pill();
                return;
            }

            Button::Back if p.confirm.is_some() => {
                p.confirm = None;
                p.notice = "";
                return;
            }
            Button::Back if p.conversation.is_none() => {
                stellarr_ui::text::clear_cache();
                *p = p.kept();
                self.focus.focused = Some(Control::Input);
                return;
            }
            Button::Back => Op::Refresh,
            Button::Refresh => p
                .current()
                .map_or(Op::Refresh, |c| Op::Read(c.id.clone(), None)),
            Button::Run(Op::Prepare)
                if self.voice.as_ref().is_some_and(|v| v.source().is_some()) =>
            {
                p.notice = tr!(
                    "Zakończ udostępnianie przed konfiguracją E2EE.",
                    "Stop sharing before E2EE setup.",
                    "Freigabe vor E2EE-Einrichtung beenden."
                );
                return;
            }
            Button::Run(op) => {
                if matches!(op, Op::Block(_) | Op::Remove(_)) && p.confirm.as_ref() != Some(&op) {
                    p.confirm = Some(op);
                    p.notice = tr!(
                        "Kliknij ponownie, aby potwierdzić.",
                        "Click again to confirm.",
                        "Zum Bestätigen erneut klicken."
                    );
                    return;
                }
                op
            }
            Button::Submit if p.backup_input() => {
                if !p.code_whole() {
                    return;
                }
                let value = Secret::new(std::mem::take(&mut p.field).body);
                match &p.security {
                    Some(Security::History) if !p.pin() => {
                        let Some(c) = p.current() else { return };
                        Op::History(c.id.clone(), c.peer.id.clone(), value)
                    }
                    // The core opens an old PIN backup only to move it to a
                    // recovery code, as web asks right after such an unlock.
                    Some(Security::Unlock | Security::History) if p.pin() => {
                        if self
                            .voice
                            .as_ref()
                            .is_some_and(|v| v.current.is_some() || v.source().is_some())
                        {
                            p.notice = tr!(
                                "Zakończ połączenie przed zmianą kodu.",
                                "End the call before changing the code.",
                                "Vor dem Codewechsel auflegen."
                            );
                            return;
                        }
                        // Moving the backup takes a while; the call does
                        // not wait for that.
                        p.friends.call = None;
                        p.wanted = None;
                        Op::RenewBackup(value)
                    }
                    Some(Security::Unlock) => {
                        let Some(c) = p.current() else { return };
                        Op::Unlock(c.id.clone(), c.peer.id.clone(), value)
                    }
                    _ => return,
                }
            }
            Button::Agree => match p.friends.ask.take() {
                Some(op) => {
                    if matches!(op, Op::Disable(..)) {
                        p.extra = Default::default();
                        p.later = Default::default();
                    }
                    op
                }
                None => return,
            },
            Button::CallPerson(id) => {
                p.friends.menu = None;
                p.friends.call = Some(id.clone());
                p.wanted = None;
                Op::Open(id)
            }
            Button::WriteNear(id) => Op::Open(id),
            Button::Submit if p.conversation.is_none() && p.home.tab == Tab::Add => {
                let name = p.friends.add.body.trim().trim_start_matches('@');
                if name.is_empty() {
                    return;
                }
                p.friends.answer = None;
                Op::Invite(name.into())
            }
            Button::Submit if p.conversation.is_none() => return,
            Button::Submit if p.editable() => {
                let text = p.field.body.trim().to_owned();
                if text.is_empty() && p.files.is_empty() {
                    return;
                }
                if let Some(c) = p.current() {
                    let conversation = c.id.clone();
                    let peer = c.peer.id.clone();
                    let key = p
                        .retry
                        .get_or_insert_with(stellarr_client::new_message_id)
                        .clone();
                    if p.unlocked {
                        Op::Sealed {
                            files: p.files.clone(),
                            conversation,
                            peer,
                            text,
                            key,
                        }
                    } else if !p.files.is_empty() {
                        Op::SendFile {
                            conversation,
                            peer,
                            text,
                            key,
                            files: p.files.clone(),
                        }
                    } else {
                        Op::Send {
                            conversation,
                            peer,
                            text,
                            key,
                        }
                    }
                } else {
                    Op::Invite(text.trim_start_matches('@').into())
                }
            }
            _ => return,
        };
        if p.conversation.is_none() && p.security.is_none() {
            // The lists stay live while they wait: each press goes on in its
            // turn, the same one only once.
            if p.friends.asked.contains(&op) {
                return;
            }
            p.friends.asked.push(op.clone());
        }
        p.confirm = None;
        p.notice = "";
        p.switching = matches!(op, Op::Prepare | Op::Enable(..) | Op::Disable(..))
            .then_some(Switching::UnderWay);
        if !matches!(op, Op::Unlock(..)) {
            p.profile = None;
        }
        if matches!(op, Op::Safety(_) | Op::Review(_, _, None)) {
            // The card opens at once and says that the code is on its way.
            p.security = Some(Security::Compare(String::new()));
            p.differed = false;
        }
        p.resetting = matches!(op, Op::Encryption(_));
        if matches!(
            op,
            Op::Send { .. } | Op::SendFile { .. } | Op::Sealed { .. }
        ) {
            p.draft_leaves();
        }
        p.pending = true;
        p.transferring =
            op.is_transfer() && !matches!(&op,Op::Sealed{files,..} if files.is_empty());
        // The lists stay lit under the pointer; a conversation shows that it
        // waits.
        if p.conversation.is_some() || p.security.is_some() {
            p.hover = None;
        }
        self.action = Some(Action::Social(op));
    }
    pub(super) fn draw_social(&self, s: &mut Surface) {
        let p = &self.social;
        let BoxArea {
            x,
            width: w,
            bottom,
            ..
        } = self.social_area();
        let place = self.talk_place();
        s.clear(ROOM);
        if !p.code() && place == beside::Place::Room {
            let top = room::TOP - 5;
            self.wallpaper(
                s,
                Rect::new(x - 8, top, w + 16, (bottom - top).max(0) as u32),
            );
        }
        if self.draw_home(s) {
            self.draw_dialog(s);
            return;
        }
        self.draw_room_head(s);
        self.paint_call_view(s);
        self.draw_chat_column(s);
        let controls = self.social_layer();
        if matches!(place, beside::Place::Room | beside::Place::Column) {
            self.draw_talk(s, controls);
        } else {
            self.draw_layer(s, controls);
        }
        self.paint_dm_activity(s);
        self.draw_chat_drawer(s);
        self.draw_overlays(s);
        self.paint_dm_when(s);
        self.paint_dm_send_menu(s);
        if p.extra.picking() {
            self.draw_composer_tool(s);
        }
        self.draw_dialog(s);
    }
    /// The conversation where it stands: its messages, the notices over
    /// them, its field, and the controls of its layer.
    fn draw_talk(&self, s: &mut Surface, controls: Vec<(Button, Rect, &'static str)>) {
        let p = &self.social;
        let BoxArea {
            x,
            width: w,
            end,
            bottom,
        } = self.social_area();
        let visible = self.social_area().file_grid(p.files.len()).2;
        let clip = Rect::new(x, room::TOP, w, visible as u32);
        s.with_clip(clip, |s| {
            if p.conversation.is_some() {
                let lines = p.owned_lines(w);
                let top = room::TOP + visible - 22 * lines.len() as i32 + p.scroll;
                for (i, (text, color, user, owner)) in lines.iter().enumerate() {
                    let y = top + i as i32 * 22;
                    if *color == notices::NOTE {
                        self.draw_note(s, text, x, w, y);
                        continue;
                    }
                    if *color == SOFT {
                        if y + 108 > room::TOP && y < bottom - 22 {
                            let rect = Rect::new(x + notices::TEXT, y + 2, 104, 104);
                            if !self.draw_image(s, text, rect, false) {
                                s.rounded(rect, 9, FIELD);
                                stellarr_ui::icons::draw(s, "image", rect.x + 40, y + 42, 24, DIM)
                            }
                        }
                        continue;
                    }
                    if y + 42 > room::TOP && y < bottom - 22 {
                        if user.is_some() {
                            self.draw_block_head(s, x, y, end, *owner);
                            continue;
                        }
                        let line = y + centred_in(15, 2200, 22);
                        label(s, x + notices::TEXT, line, end, text, 15, *color)
                    }
                }
                if lines.is_empty() {
                    draw(
                        s,
                        x,
                        room::TOP + 11,
                        tr!("Brak wiadomości", "No messages", "Keine Nachrichten"),
                        15,
                        DIM,
                    )
                }
            }
        });
        self.paint_dm_latest(s);
        self.draw_refusal(s);
        self.draw_composer_off(s);
        let filename = match p.hover.as_ref().or(p.home.focus.as_ref()) {
            Some(Button::RemoveFile(i)) => p.files.get(*i).map(|p| {
                tr_fmt!(
                    "Usuń · {}",
                    "Remove · {}",
                    "Entfernen · {}",
                    p.source.name()
                )
            }),
            _ if !p.files.is_empty() && p.security.is_none() => Some(tr_fmt!(
                "Pliki {}/10",
                "Files {}/10",
                "Dateien {}/10",
                p.files.len()
            )),
            _ => None,
        };
        label(
            s,
            x,
            bottom - 17,
            end,
            // An open card says its own errors.
            if p.security.is_some() {
                ""
            } else if p.transferring {
                tr!(
                    "Transfer… Esc · przerwij",
                    "Transfer… Esc to cancel",
                    "Übertragung… Esc zum Abbruch"
                )
            } else if p.pending || p.kept.is_some() {
                tr!("Łączenie…", "Connecting…", "Verbinde…")
            } else if p.notice.is_empty()
                && let Some(file) = &filename
            {
                file
            } else {
                p.notice
            },
            13,
            LILAC,
        );
        if self.row_shown() {
            self.paint_dm_row(s, &self.dm_row(x, w));
        }
        self.draw_layer(s, controls);
    }
    /// The controls that no part of the panel has painted by itself.
    fn draw_layer(&self, s: &mut Surface, controls: Vec<(Button, Rect, &'static str)>) {
        let p = &self.social;
        let area = self.social_area();
        let (x, w) = (area.x, area.width);
        let visible = area.file_grid(p.files.len()).2;
        let head = p.current().is_some();
        let off = self.composer_off_layout().and_then(|(_, b)| b);
        let transcript = Rect::new(x, room::TOP + 1, w, (visible - 1).max(0) as u32);
        let composing = self.dm_composing();
        for (button, r, text) in controls {
            if r.x >= self.geometry.w as i32 - self.profile_width() {
                continue;
            }
            // The header, its notice, the notices in the history and the
            // note under the transcript draw their own.
            let painted = !matches!(
                button,
                Button::Preview(_)
                    | Button::Run(Op::Preview(..) | Op::Download(..) | Op::SaveFile(_))
            ) && r.intersection(transcript) == Some(r);
            // The message row paints its own controls.
            let row = composing
                && matches!(
                    button,
                    Button::Browse
                        | Button::Emoji
                        | Button::Queue
                        | Button::Submit
                        | Button::Input
                        | Button::ShowScheduled
                        | Button::DropTime
                );
            if head && r.y < room::HEAD && r.x >= self.side_width()
                || off == Some(r)
                || matches!(button, Button::CloseNotice | Button::Scrim)
                || painted
                || row
            {
                continue;
            }
            if self.nav_button(s, &button, r) {
                continue;
            }
            let hovered =
                p.hover.as_ref() == Some(&button) || p.home.focus.as_ref() == Some(&button);
            if let Button::RemoveFile(i) = button {
                s.rounded(r, 6, if hovered { LINE } else { FIELD });
                let file = p.files[i].source.name();
                let right = r.x + r.width as i32;
                label(
                    s,
                    r.x + 6,
                    r.y + centred(12, r.height),
                    right - 21,
                    &file,
                    12,
                    INK,
                );
                stellarr_ui::icons::draw(s, "x", right - 18, r.y + 3, 14, LILAC);
                continue;
            }
            if matches!(
                button,
                Button::Preview(_)
                    | Button::Run(Op::Preview(..) | Op::Download(..) | Op::SaveFile(_))
            ) {
                if hovered {
                    s.border(r, 4, 1, MINT)
                }
                continue;
            }
            s.rounded(
                r,
                9,
                if button == Button::Submit {
                    BRAND
                } else if hovered {
                    LINE
                } else {
                    ROOM
                },
            );
            if matches!(
                text,
                "paperclip" | "x" | "send" | "smiley" | "clock" | "history" | "phone"
            ) {
                stellarr_ui::icons::draw(
                    s,
                    text,
                    r.x + (r.width as i32 - 18) / 2,
                    r.y + (r.height as i32 - 18) / 2,
                    18,
                    if text == "send" { ON_BRAND } else { LILAC },
                );
                continue;
            }
            if button == Button::Input {
                s.border(r, 9, 1, BRAND);
                let field = &p.field;
                let (value, at) = if p.backup_input() {
                    (
                        "•".repeat(field.body.chars().count()),
                        field.body[..field.caret].chars().count() * '•'.len_utf8(),
                    )
                } else {
                    (field.body.clone(), field.caret)
                };
                let offset = caret_x(&value, 15, at) as i32;
                let start = r.x + 9 - (offset + 22 - r.width as i32).max(0);
                let y = r.y + in_input(15, r.height);
                s.with_clip(r, |s| {
                    if field.body.is_empty() {
                        label(
                            s,
                            start,
                            y,
                            r.x + r.width as i32 - 5,
                            if p.conversation.is_some() {
                                web!("composer.commands.group.message")
                            } else {
                                web!("friends.username")
                            },
                            15,
                            DIM,
                        )
                    }
                    draw(s, start, y, &value, 15, INK);
                    s.fill(Rect::new(start + offset, y, 1, 19), INK)
                })
            } else {
                draw(
                    s,
                    r.x + (r.width as i32 - width(text, 13) as i32) / 2,
                    r.y + centred(13, r.height),
                    text,
                    13,
                    if p.pending { DIM } else { INK },
                );
            }
        }
    }
}

impl ChatScene {
    /// An unknown voice room is not sufficient proof of an incoming DM.
    pub fn ringing_channel(&self) -> Option<&str> {
        let direct = self.voice.as_ref()?.direct();
        self.social
            .list
            .conversations
            .iter()
            .find(|c| {
                direct != Some(&c.id)
                    && self.social.declined.as_ref() != Some(&c.id)
                    && self
                        .social
                        .ringing
                        .get(&c.id)
                        .is_some_and(|(_, id)| id.as_ref() == Some(&c.peer.id))
            })
            .map(|c| c.id.as_str())
    }
    pub fn clear_ringing(&mut self) {
        self.social.ringing.clear();
        self.social.calls.clear();
        self.social.declined = None;
        self.social.call_press = None;
    }
    pub fn alert_channel_open(&self, index: usize) -> bool {
        !self.social.open && self.active == index
    }
    /// Asks the core for something the panel only shows, unless another
    /// operation is about to leave. Nothing waits on it.
    fn quietly(&mut self, op: Op) -> bool {
        if self.action.is_some() {
            return false;
        }
        self.action = Some(Action::Social(op));
        true
    }
    /// Looks up what this device keeps about the open conversation's safety
    /// code.
    fn look_up(&mut self) {
        if let Some(c) = self.social.current().filter(|c| encrypted(c)) {
            let peer = c.peer.id.clone();
            self.quietly(Op::Verification(peer));
        }
    }
    /// Unlocks the open encrypted conversation with the key kept on this
    /// device, as web opens one once the account is unlocked. Without a kept
    /// key, `Kept::Ask` opens the card for the recovery code.
    fn unlock_kept(&mut self, why: Kept) {
        let p = &self.social;
        let Some(c) = p.current().filter(|c| encrypted(c)) else {
            return;
        };
        // An empty code is the core's way of saying "the kept key".
        let op = Op::Unlock(c.id.clone(), c.peer.id.clone(), Secret::new(String::new()));
        if !p.keyless && self.quietly(op) {
            self.social.kept = Some(why);
        } else if why == Kept::Ask {
            self.ask_code();
        } else {
            // Still locked: a code kept as differing shows at once.
            self.look_up();
        }
    }
    /// The card for the recovery code, or the old PIN once the backup says so.
    fn ask_code(&mut self) {
        let p = &mut self.social;
        // The composer is closed while the conversation is locked; the
        // card's field starts empty.
        drop(Secret::new(std::mem::take(&mut p.field).body));
        // Without a backup there is no code to type.
        p.security = Some(if p.gone {
            Security::Forgot
        } else {
            Security::Unlock
        });
        p.notice = "";
        p.hover = None;
        self.quietly(Op::BackupState);
    }
    /// An answer about the account's keys. One the step waits for makes its
    /// next card; the rest, and the new state of the account, are for the
    /// settings.
    fn reset_report(&mut self, report: Report, mine: bool) -> Option<Report> {
        if !mine {
            return Some(report);
        }
        let p = &mut self.social;
        p.pending = false;
        p.hover = None;
        p.home.focus = None;
        let open = p.open && matches!(p.security, Some(Security::Forgot | Security::Reset(..)));
        match report {
            Report::Code {
                code,
                ticket: Some(ticket),
                password,
                ..
            } => {
                if open {
                    p.security = Some(Security::Reset(code, ticket, password));
                    p.saved = false;
                    p.notice = "";
                    // Nobody else sees the code.
                    if let Some(v) = self.voice.as_mut().filter(|v| v.sharing()) {
                        v.stop(stellarr_client::voice::Source::Screen);
                    }
                }
                None
            }
            Report::Code { .. } => None,
            Report::Error(error) => {
                if open {
                    // One try is all a new code is good for: the next press
                    // makes another.
                    p.security = Some(Security::Forgot);
                    p.saved = false;
                    p.notice = language::worker_message(error);
                }
                None
            }
            Report::Status(status) => {
                p.gone = false;
                p.backup = None;
                p.keyless = false;
                if open {
                    p.security = None;
                    p.notice = "";
                }
                // The conversation opens with the new keys. What the old
                // ones sealed stays sealed.
                if p.code() && !p.history {
                    self.unlock_kept(Kept::Open);
                }
                Some(Report::Status(status))
            }
        }
    }
    /// The core refused the unlock with the kept key.
    fn kept_refused(&mut self, msg: &'static str, why: Kept) {
        let p = &mut self.social;
        let retried = [
            stellarr_client::encryption::CODE_CHANGED,
            stellarr_client::encryption::GAVE_UP,
        ];
        if why == Kept::Open || retried.contains(&msg) {
            // No card asks for the code now, so no call waits for it.
            p.friends.call = None;
            p.wanted = None;
        }
        if p.history && p.current().is_some_and(encrypted) {
            // The try locked the keys: what the read-only view decrypted
            // goes with them.
            p.history = false;
            p.seal_page();
        }
        if msg == stellarr_client::encryption::CODE_CHANGED {
            // The code is compared before any key opens it.
            p.changed = true;
            p.notice = language::worker_message(msg);
        } else if msg == stellarr_client::encryption::GAVE_UP {
            // Keys kept arriving from elsewhere: the kept key is fine and
            // the next press tries again, so no card asks for the code.
            p.notice = language::worker_message(msg);
        } else if why == Kept::Ask {
            // The card asks for the code, with any other refusal in it.
            p.keyless |= msg == NO_KEPT_KEY;
            self.ask_code();
            if msg != NO_KEPT_KEY {
                self.social.notice = language::worker_message(msg);
            }
            return;
        } else if msg == NO_KEPT_KEY {
            p.keyless = true;
        } else {
            p.notice = language::worker_message(msg);
        }
        self.look_up();
    }
}

/// In place of the words of a message this device cannot read.
fn sealed_words() -> &'static str {
    tr!(
        "Wiadomość zaszyfrowana",
        "Encrypted message",
        "Verschlüsselte Nachricht"
    )
}
/// Encryption is on in this conversation.
/// A note's line, which belongs to no message.
fn unowned((text, color, user): (String, Color, Option<&str>)) -> OwnedLine<'_> {
    (text, color, user, None)
}
/// A conversation's line with the message it belongs to.
type OwnedLine<'a> = (String, Color, Option<&'a str>, Option<usize>);
fn encrypted(c: &Conversation) -> bool {
    c.encryption.as_ref().is_some_and(|e| e.state == "on")
}
/// A wrong recovery code and the attempts left, as web words it.
fn wrong_code(count: u32) -> String {
    match count {
        1 => tr_fmt!(
            "Błędny kod. Została {count} próba, potem kopia kluczy zostanie usunięta.",
            "Wrong code. {count} attempt left, then the key backup is deleted.",
            "Falscher Code. Noch {count} Versuch, dann wird die Schlüsselsicherung gelöscht."
        ),
        n if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => tr_fmt!(
            "Błędny kod. Zostały {count} próby, potem kopia kluczy zostanie usunięta.",
            "Wrong code. {count} attempts left, then the key backup is deleted.",
            "Falscher Code. Noch {count} Versuche, dann wird die Schlüsselsicherung gelöscht."
        ),
        _ => tr_fmt!(
            "Błędny kod. Zostało {count} prób, potem kopia kluczy zostanie usunięta.",
            "Wrong code. {count} attempts left, then the key backup is deleted.",
            "Falscher Code. Noch {count} Versuche, dann wird die Schlüsselsicherung gelöscht."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::social::{Encryption, User};
    pub(super) fn person(id: &str) -> User {
        User {
            id: id.into(),
            username: id.into(),
            display_name: if id == "maja" {
                "Maja Nowak"
            } else {
                "Leon Król"
            }
            .into(),
            ..Default::default()
        }
    }
    pub(super) fn state() -> State {
        State {
            conversations: vec![Conversation {
                id: "dm".into(),
                peer: person("maja"),
                unread: 2,
                encryption: Some(Encryption {
                    state: "on".into(),
                    requested_by_id: None,
                    enabled_at: Some("2026".into()),
                    current_epoch_id: Some("epoch".into()),
                }),
                last_message: None,
            }],
            ..Default::default()
        }
    }
    pub(super) fn page(decrypted: bool) -> Page {
        let messages = [
            "Masz jeszcze zdjęcia z wyprawy w Tatry?",
            "Tak, właśnie je przeglądam. Których szukasz?",
            "Tych z poranka nad Czarnym Stawem.",
            "Znalazłem! Pamiętasz ten różowy świt?",
            "Jasne. Byliśmy tam zupełnie sami.",
            "Przyniosę odbitki na spotkanie w sobotę.",
        ]
        .iter()
        .enumerate()
        .map(|(i, text)| Message {
            id: i.to_string(),
            channel_id: "dm".into(),
            author: person(if i % 2 == 0 { "maja" } else { "leon" }),
            created_at: format!("2026-12-19T18:0{i}:00Z"),
            content: if decrypted {
                text.to_string()
            } else {
                String::new()
            },
            encrypted: Some(Default::default()),
            decrypted,
            system: None,
            attachments: vec![],
        })
        .collect();
        Page {
            messages,
            next_cursor: None,
        }
    }
    /// A device that keeps no account key: encrypted conversations wait for
    /// the recovery code. Tests of the kept key clear `keyless`.
    pub(super) fn chat() -> ChatScene {
        let mut scene = ChatScene::connected(
            960,
            640,
            "Klub".into(),
            "Leon".into(),
            vec!["ogólny".into(), "podróże".into()],
        );
        scene.social.keyless = true;
        scene
    }
    pub(super) fn click(scene: &mut ChatScene, rect: Rect) {
        for e in [Event::Move(rect.x + 3, rect.y + 4), Event::Down, Event::Up] {
            scene.event(e, 0);
        }
    }
    #[test]
    fn incoming_call_banner_observes_occupancy_and_never_joins() {
        use stellarr_client::voice::{self, Roster, Update};
        let mut scene = chat();
        scene.voice = Some(voice::fixture());
        let update = |sequence, peer: Option<&str>| {
            Update::Roster(Roster {
                channel_id: "dm".into(),
                sequence,
                participants: peer
                    .into_iter()
                    .map(|id| voice::Member {
                        user_id: id.into(),
                        display_name: "Private".into(),
                        muted: false,
                        ..Default::default()
                    })
                    .collect(),
            })
        };
        scene.social_result(View::Sync(state()));
        scene.incoming_call(&update(1, Some("unknown")));
        assert!(scene.ringing_channel().is_none());
        scene.incoming_call(&update(2, Some("maja")));
        scene.incoming_call(&update(1, None));
        assert_eq!(scene.ringing_channel(), Some("dm"));
        scene.resize(320, 300);
        let mut s = Surface::new(320, 300);
        scene.draw(&mut s);
        if let Ok(path) = std::env::var("STELLARR_NOTICE_FIXTURE") {
            let mut data = b"P6\n320 300\n255\n".to_vec();
            for px in s.pixels().as_chunks::<4>().0 {
                data.extend_from_slice(&px[..3])
            }
            std::fs::write(path, data).unwrap();
        }
        scene.event(Event::Move(270, 45), 0);
        scene.event(Event::Down, 0);
        scene.incoming_call(&update(3, None));
        scene.incoming_call(&update(4, Some("maja")));
        scene.event(Event::Up, 0);
        assert!(scene.take_action().is_none());
        // Locked, answering opens the conversation to unlock it first.
        click(&mut scene, Rect::new(212, 36, 20, 20));
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Read("dm".into(), None)))
        );
        assert!(!scene.social.unlocked);
        scene.clear_ringing();
        assert!(scene.ringing_channel().is_none());
    }
    #[test]
    fn encrypted_gallery_uses_only_guarded_frames_and_exits_on_trust_change() {
        for encrypted in [false, true] {
            let mut scene = chat();
            scene.resize(320, 300);
            scene.open_social();
            let mut messages = page(encrypted);
            messages.messages.truncate(1);
            let mut list = state();
            let message = &mut messages.messages[0];
            if !encrypted {
                message.encrypted = None;
                list.conversations[0].encryption = Some(Encryption {
                    state: "off".into(),
                    requested_by_id: None,
                    enabled_at: None,
                    current_epoch_id: None,
                });
            }
            message.attachments.push(Default::default());
            let file = &mut message.attachments[0];
            file["id"] = "photo".into();
            file["name"] = "morning.gif".into();
            file["contentType"] = "image/gif".into();
            file["size"] = 512.into();
            if encrypted {
                scene.social_result(View::Conversation(list, "dm".into(), page(false)));
                scene.social_result(View::Unlocked("dm".into(), messages));
            } else {
                scene.social_result(View::Conversation(list, "dm".into(), messages));
            }
            let hit = scene
                .social_buttons()
                .into_iter()
                .find(|(b, ..)| matches!(b, Button::Preview(_)));
            if encrypted {
                assert!(hit.is_none());
                let preview = scene
                    .social_buttons()
                    .into_iter()
                    .find(|(b, ..)| matches!(b, Button::Run(Op::Preview(..))))
                    .unwrap();
                click(&mut scene, preview.1);
                assert!(matches!(
                    scene.take_action(),
                    Some(Action::Social(Op::Preview(..)))
                ));
                let result = || {
                    View::Preview(
                        "dm".into(),
                        "photo".into(),
                        stellarr_client::images::Picture {
                            frames: vec![stellarr_client::images::Frame {
                                width: 1,
                                height: 1,
                                rgba: vec![255; 4],
                                delay_ms: 0,
                            }],
                            ..Default::default()
                        },
                    )
                };
                scene.social_result(result());
                assert!(scene.gallery_open() && scene.take_action().is_none());
                scene.social_result(View::AccountChanged);
                assert!(!scene.gallery_open());
                scene.social_result(result());
                assert!(!scene.gallery_open());
            } else {
                click(&mut scene, hit.unwrap().1);
                assert!(scene.gallery_open());
                assert!(
                    matches!(scene.take_action(),Some(Action::Photo(photo)) if photo.source=="/assets/photo" && photo.want == Default::default())
                );
                scene.social_result(View::Changed(
                    "dm".into(),
                    state().conversations.remove(0).encryption,
                ));
                assert!(!scene.gallery_open());
            }
        }
    }
    #[test]
    fn account_lock_clears_queued_send_history_and_recovery_fields() {
        let mut scene = chat();
        scene.open_social();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.event(Event::Text("draft".into()), 0);
        scene.event(Event::Drop("file".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.social.transferring);
        scene.social_result(View::AccountChanged);
        assert!(scene.take_action().is_none());
        assert!(!scene.social.pending && !scene.social.transferring);
        assert!(scene.social.files.is_empty() && scene.social.retry.is_none());
        assert!(scene.social.field.body.is_empty());
        assert!(!scene.social.unlocked);
        // The draft waits, out of the locked field, for the next unlock.
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert_eq!(scene.social.field.body, "draft");
        assert_eq!(scene.social.file_names(), ["file"]);
        scene.social_result(View::AccountChanged);
        scene.social_result(View::History("dm".into(), page(true)));
        scene.social_result(View::AccountChanged);
        assert!(!scene.social.history);
        assert!(
            scene
                .social
                .conversation
                .as_ref()
                .unwrap()
                .1
                .messages
                .iter()
                .all(|m| !m.decrypted && m.content.is_empty() && m.attachments.is_empty())
        );
        scene.social_result(View::List(state()));
        scene.social.security = Some(Security::Replacement(
            Secret::new("new".into()),
            "old-ticket".into(),
            false,
        ));
        scene.event(Event::Text("secret".into()), 0);
        scene.social_result(View::AccountChanged);
        assert!(scene.social.security.is_none() && scene.social.field.body.is_empty());
    }
    #[test]
    fn encrypted_chips_cap_deduplicate_and_remove_each_file_at_every_width() {
        for (w, h) in [(320, 300), (390, 844), (1280, 720)] {
            let mut scene = chat();
            scene.resize(w, h);
            scene.open_social();
            scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
            scene.social_result(View::Unlocked("dm".into(), page(true)));
            for i in 0..11 {
                for _ in 0..2 {
                    scene.event(Event::Drop(format!("photo-{i}.png").into()), 0);
                }
            }
            assert_eq!(scene.social.files.len(), 10);
            let controls = scene.social_buttons();
            for index in 0..10 {
                let (_, r, _) = controls
                    .iter()
                    .find(|(b, ..)| *b == Button::RemoveFile(index))
                    .unwrap();
                assert!(r.x >= 0 && r.y >= room::TOP && r.x + r.width as i32 <= w as i32);
                assert!(
                    !controls
                        .iter()
                        .any(|(b, other, _)| *b != Button::RemoveFile(index)
                            && r.intersection(*other).is_some())
                );
            }
            click(
                &mut scene,
                controls
                    .iter()
                    .find(|(b, ..)| *b == Button::RemoveFile(4))
                    .unwrap()
                    .1,
            );
            scene.event(Event::Key(Key::Enter), 0);
            let Some(Action::Social(Op::Sealed { files, key, .. })) = scene.take_action() else {
                panic!()
            };
            assert_eq!(files.len(), 9);
            assert!(files.iter().all(|f| f.source.name() != "photo-4.png"));
            scene.social_result(View::Error("cancelled"));
            scene.event(Event::Key(Key::Enter), 0);
            assert!(
                matches!(scene.take_action(),Some(Action::Social(Op::Sealed{key:retry,files:again,..})) if key == retry && files==again)
            );
        }
    }

    #[test]
    fn escape_cancels_an_encrypted_file_transfer_and_preserves_draft() {
        let mut scene = chat();
        scene.open_social();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.event(Event::Text("draft".into()), 0);
        scene.event(Event::Drop("file".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Sealed { files, .. })) if files.len() == 1
        ));
        scene.event(Event::Key(Key::Escape), 0);
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::CancelTransfer))
        );
        scene.social_result(View::Error("Transfer przerwany."));
        assert!(!scene.social.files.is_empty() && !scene.social.pending);
        assert_eq!(scene.social.field.body, "draft");
    }
    #[test]
    fn backup_replacement_requires_acknowledgement_and_takes_the_password() {
        let mut scene = chat();
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(state()));
        let action = |s: &mut ChatScene, b: Button| {
            let rect = s
                .social_buttons()
                .into_iter()
                .find(|item| item.0 == b)
                .unwrap()
                .1;
            click(s, rect);
        };
        scene.social_result(View::Replacement(
            Secret::new("new".into()),
            "ticket".into(),
            true,
        ));
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none());
        // The step's button waits for the box that says the code was saved.
        assert!(
            !scene
                .social_buttons()
                .iter()
                .any(|b| b.0 == Button::Confirm)
        );
        action(&mut scene, Button::Saved);
        // The account's password stands in the same card.
        assert!(scene.social.private_fields());
        scene.event(Event::Text("password".into()), 0);
        action(&mut scene, Button::Confirm);
        assert!(
            matches!(scene.take_action(),Some(Action::Social(Op::ReplaceBackup(t,pw))) if t=="ticket" && pw.reveal()=="password")
        );
        assert!(scene.social.field.body.is_empty());
        // A refusal spends the new code, so the next one starts over.
        scene.social_result(View::Error("x"));
        assert!(matches!(scene.social.security, Some(Security::History)));
    }
    #[test]
    fn switch_to_plaintext_requires_confirmation_and_discards_no_draft() {
        let mut scene = chat();
        scene.resize(320, 300);
        scene.open_social();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.take_action();
        let press = |s: &mut ChatScene, button: Button| {
            let rect = s
                .social_buttons()
                .into_iter()
                .find(|item| item.0 == button)
                .unwrap()
                .1;
            click(s, rect);
        };
        scene.event(Event::Text("draft".into()), 0);
        // The switch sits in the profile, a drawer on a small window.
        assert!(
            !scene
                .social_buttons()
                .iter()
                .any(|b| b.0 == Button::Disable)
        );
        press(&mut scene, Button::Who);
        press(&mut scene, Button::Disable);
        assert!(scene.take_action().is_none());
        assert_eq!(scene.social.field.body, "draft");
        // The question is about the person, as every confirm card is.
        assert!(scene.ask_question().is_some_and(|q| q.subject.is_some()));
        scene.event(Event::Text("x".into()), 0);
        assert_eq!(scene.social.field.body, "draft");
        press(&mut scene, Button::Agree);
        assert!(
            matches!(scene.take_action(),Some(Action::Social(Op::Disable(id,peer,Some(e)))) if id=="dm" && peer=="maja" && e.state=="on")
        );
    }
    #[test]
    fn encrypted_voice_requires_unlocked_conversation() {
        let mut scene = chat();
        scene.voice = Some(stellarr_client::voice::fixture());
        scene.open_social();
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        assert!(scene.social.private_fields());
        let call = scene
            .social_buttons()
            .into_iter()
            .find(|b| b.0 == Button::Call)
            .unwrap()
            .1;
        click(&mut scene, call);
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        let voice = scene.voice.as_ref().unwrap();
        assert_eq!(voice.direct(), Some("dm"));
        assert!(voice.encrypted() && voice.muted);
        scene.voice_update(stellarr_client::voice::Update::Connected(1));
        scene
            .voice
            .as_mut()
            .unwrap()
            .capture(Some(stellarr_client::voice::Source::Screen));
        scene.social_result(View::Changed(
            "dm".into(),
            state().conversations.remove(0).encryption,
        ));
        assert!(scene.voice.as_ref().unwrap().source().is_none());
        assert!(scene.voice.as_ref().unwrap().direct().is_none());
        assert!(!scene.social.unlocked);
        assert!(
            scene
                .social
                .conversation
                .unwrap()
                .1
                .messages
                .iter()
                .all(|m| !m.decrypted && m.content.is_empty())
        );
    }
    fn live_voice(w: u32, h: u32) -> ChatScene {
        let mut scene = chat();
        scene.resize(w, h);
        let mut voice = stellarr_client::voice::fixture();
        voice.select(Some(0));
        scene.voice = Some(voice);
        scene.voice_update(stellarr_client::voice::Update::Connected(1));
        scene.voice.as_mut().unwrap().mute();
        assert!(!scene.voice.as_ref().unwrap().muted);
        scene
    }

    #[test]
    fn the_calls_keys_work_over_a_busy_tool() {
        let mut scene = live_voice(420, 640);
        scene.panel_reply("thread".into());
        scene.event(Event::Text("tekst".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(matches!(scene.take_action(), Some(Action::Chat(..))));
        scene.event(Event::Key(Key::VoiceMute), 0);
        assert!(scene.voice.as_ref().unwrap().muted);
        for key in [Key::VoiceDeafen, Key::VoiceDeafen, Key::VoiceDeafen] {
            scene.event(Event::Key(key), 0);
        }
        assert!(scene.voice.as_ref().is_some_and(|v| v.muted && v.deaf));
        scene.event(Event::Key(Key::VoiceLeave), 0);
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        assert!(scene.tools.is_open());
        assert!(scene.take_action().is_none());
    }

    #[test]
    fn compact_social_voice_keeps_first_contact_and_shortcuts_reachable() {
        let mut scene = live_voice(320, 300);
        scene.activate(Control::Social);
        assert!(!scene.voice.as_ref().unwrap().muted);
        // The call waits in the rail's drawer, as on the server side.
        scene.social_result(View::List(state()));
        if scene.side_width() == 0 {
            let drawer = scene
                .social_buttons()
                .into_iter()
                .find(|(b, ..)| *b == Button::Drawer)
                .unwrap()
                .1;
            click(&mut scene, drawer);
        }
        let hang = Button::Footer(Control::Call(crate::shell::Call::Hang));
        assert!(scene.social_buttons().iter().any(|(b, ..)| *b == hang));
        // The dock leaves the list less room; the first contact scrolls in.
        scene.event(Event::Move(140, 120), 0);
        scene.event(Event::Scroll(120), 0);
        let read = scene
            .social_buttons()
            .into_iter()
            .find(|(button, _, _)| matches!(button, Button::Run(Op::Read(..))))
            .unwrap()
            .1;
        click(&mut scene, read);
        assert!(matches!(
            scene.take_action(),
            Some(Action::Social(Op::Read(..)))
        ));
        scene.event(Event::Key(Key::VoiceLeave), 0);
        assert!(scene.voice.as_ref().unwrap().current.is_none());
        assert!(scene.social.open);
    }

    #[test]
    fn the_messages_side_keeps_the_call_as_it_was() {
        use stellarr_client::voice::Source;
        let mut scene = live_voice(1280, 800);
        let v = scene.voice.as_mut().unwrap();
        v.capture(Some(Source::Camera));
        v.capture(Some(Source::Screen));
        scene.activate(Control::Social);
        assert_eq!(scene.take_action(), Some(Action::Social(Op::Refresh)));
        scene.social_result(View::List(state()));
        let v = scene.voice.as_ref().unwrap();
        assert!(v.current.is_some() && !v.muted && v.camera() && v.sharing());
        // An encrypted conversation leaves the share running, as the web does.
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        let v = scene.voice.as_ref().unwrap();
        assert!(v.current.is_some() && !v.muted && v.camera() && v.sharing());
        // A safety code stops a shared screen before it shows; the microphone
        // and camera stay.
        scene.social_result(View::Safety("12345 67890".into()));
        let v = scene.voice.as_ref().unwrap();
        assert!(v.current.is_some() && !v.muted && v.camera() && !v.sharing());
    }

    #[test]
    fn private_panel_isolates_channel_draft_recipient_and_recovery_input() {
        let mut scene = chat();
        scene.event(Event::Text("Szkic kanału".into()), 0);
        let control = |scene: &ChatScene, target| {
            scene
                .controls()
                .into_iter()
                .find(|(c, _)| *c == target)
                .unwrap()
                .1
        };
        click(&mut scene, control(&chat(), Control::Social));
        assert_eq!(scene.take_action(), Some(Action::Social(Op::Refresh)));
        scene.social_result(View::List(state()));
        if scene.side_width() == 0 {
            let drawer = scene
                .social_buttons()
                .into_iter()
                .find(|(b, ..)| *b == Button::Drawer)
                .unwrap()
                .1;
            click(&mut scene, drawer);
        }
        let read = scene
            .social_buttons()
            .into_iter()
            .find(|(button, _, _)| matches!(button, Button::Run(Op::Read(..))))
            .unwrap()
            .1;
        click(&mut scene, read);
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Read("dm".into(), None)))
        );
        scene.social_result(View::Conversation(state(), "dm".into(), page(false)));
        let unlock = scene
            .social_buttons()
            .into_iter()
            .find(|b| b.0 == Button::Unlock)
            .unwrap()
            .1;
        click(&mut scene, unlock);
        let pixels = |c: &ChatScene| {
            let mut s = Surface::new(960, 640);
            c.draw(&mut s);
            s.pixels().to_vec()
        };
        scene.event(Event::Text("A".repeat(64)), 0);
        let first = pixels(&scene);
        scene.social.field = Draft::default();
        scene.event(Event::Text("B".repeat(64)), 0);
        assert!(pixels(&scene) == first);
        scene.event(Event::Key(Key::Enter), 0);
        let unlock = scene.take_action().unwrap();
        assert!(!format!("{unlock:?}").contains("BBBB"));
        assert!(matches!(unlock,Action::Social(Op::Unlock(id,peer,_)) if id=="dm" && peer=="maja"));
        assert!(scene.social.field.body.is_empty());
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        scene.event(Event::Text("Zgoda".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(scene.take_action(),Some(Action::Social(Op::Sealed{conversation,peer,text,..})) if conversation=="dm" && peer=="maja" && text=="Zgoda")
        );
        scene.social_result(View::List(state()));
        // Escape leaves nothing on Friends; the way back is in the rail.
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.social.open);
        assert!(scene.leave_direct());
        assert!(!scene.social.open);
        assert_eq!(scene.room().draft.body, "Szkic kanału");
        let target = control(&scene, Control::Channel(1));
        click(&mut scene, target);
        assert_eq!(scene.take_action(), Some(Action::Select(1)));
        assert!(scene.room().draft.body.is_empty());
    }
    #[test]
    fn scheduling_and_emoji_keep_separate_drafts_and_refuse_encrypted_delays() {
        use stellarr_client::social::Plan;
        let mut scene = chat();
        scene.resize(320, 300);
        scene.open_social();
        scene.take_action();
        let press = |scene: &mut ChatScene, b: Button| {
            let rect = scene
                .social_buttons()
                .into_iter()
                .find(|item| item.0 == b)
                .unwrap()
                .1;
            click(scene, rect);
        };
        scene.social_result(View::Conversation(friends(), "dm".into(), page(false)));
        assert!(
            !scene
                .social_buttons()
                .iter()
                .any(|(b, ..)| matches!(b, Button::Queue | Button::Emoji))
        );
        scene.social_result(View::Unlocked("dm".into(), page(true)));
        assert!(
            !scene
                .social_buttons()
                .iter()
                .any(|(b, ..)| *b == Button::Queue)
        );
        press(&mut scene, Button::Emoji);
        assert_eq!(scene.take_action(), Some(Action::Social(Op::Emoji)));
        scene.social_result(View::Emoji(vec![":wave:".into()]));
        scene.event(Event::Text("wave".into()), 0);
        press(&mut scene, Button::Item(emoji::EMOJI.len()));
        assert_eq!(scene.social.field.body, ":wave:");
        let mut list = state();
        list.conversations[0].encryption = Some(Encryption {
            state: "off".into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        scene.social_result(View::Conversation(list, "dm".into(), page(false)));
        // What was written before encryption went off is still there.
        assert_eq!(scene.social.field.body, ":wave:");
        scene.event(Event::Text("test".into()), 0);
        scene.event(Event::Drop("file.png".into()), 0);
        // The clock opens the time over the field; nothing is read.
        press(&mut scene, Button::Queue);
        assert!(scene.take_action().is_none());
        press(&mut scene, Button::When(later::Spot::Confirm));
        press(&mut scene, Button::Submit);
        assert!(
            matches!(scene.take_action(),Some(Action::Social(Op::Plan(id,peer,Plan{content,files,..}))) if files.len()==1 && id=="dm"&&peer=="maja"&&content==":wave:test")
        );
        scene.social_result(View::Error("błąd"));
        assert!(!scene.social.files.is_empty());
        assert_eq!(scene.social.field.body, ":wave:test");
        // A refusal keeps the time with the words, as on the web.
        assert!(scene.social.later.at.is_some());
    }
    #[test]
    fn background_updates_preserve_unlock_inputs_and_presence() {
        let mut scene = chat();
        scene.open_social();
        scene.social_result(View::Conversation(friends(), "dm".into(), page(false)));
        let unlock = scene
            .social_buttons()
            .into_iter()
            .find(|b| b.0 == Button::Unlock)
            .unwrap()
            .1;
        click(&mut scene, unlock);
        scene.event(Event::Text("secret".into()), 0);
        scene.social_result(View::Sync(friends()));
        scene.social_presence("maja", "idle");
        assert!(scene.social.code() && matches!(scene.social.security, Some(Security::Unlock)));
        assert_eq!(scene.social.field.body, "secret");
        assert_eq!(scene.social.current().unwrap().peer.presence, "idle");
        assert_eq!(scene.social.list.friends[0].user.presence, "idle");
        scene.social_result(View::Sync(State::default()));
        assert!(scene.social.field.body.is_empty());
        assert!(scene.social.current().is_none());
    }
    #[test]
    fn keyboard_and_pointer_reach_last_recent_contact_on_small_window() {
        let mut scene = chat();
        scene.resize(320, 300);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(friends()));
        let r = scene
            .social_buttons()
            .into_iter()
            .find(|(b, ..)| *b == Button::Drawer)
            .unwrap()
            .1;
        click(&mut scene, r);
        scene.event(Event::Move(140, 184), 0);
        for _ in 0..6 {
            scene.event(Event::Scroll(52), 0);
        }
        let last = scene
            .social_buttons()
            .into_iter()
            .find(|(b, ..)| matches!(b,Button::Run(Op::Read(id,None)) if id=="dm3"))
            .unwrap()
            .1;
        assert!(last.y + last.height as i32 <= 300);
        scene.event(Event::Tab { reverse: false }, 0);
        assert!(scene.social.home.focus.is_some());
        click(&mut scene, last);
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Read("dm3".into(), None)))
        );
    }
    #[test]
    fn plain_room_picker_and_drop_keep_target_bound_and_private_draft_distinct() {
        let mut scene = chat();
        scene.resize(320, 300);
        scene.open_social();
        scene.take_action();
        let mut list = state();
        let c = &mut list.conversations[0];
        c.encryption = Some(Encryption {
            state: "off".into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        scene.social_result(View::Conversation(list, "dm".into(), page(false)));
        let r = scene
            .social_buttons()
            .into_iter()
            .find(|(b, ..)| *b == Button::Browse)
            .unwrap()
            .1;
        click(&mut scene, r);
        assert_eq!(scene.take_action(), Some(Action::Browse));
        scene.event(Event::Drop("first.png".into()), 0);
        scene.event(Event::Drop("second.png".into()), 0);
        scene.event(Event::Drop("third.png".into()), 0);
        // Escape keeps the files; a chip's own button takes one off.
        scene.event(Event::Key(Key::Escape), 0);
        assert_eq!(scene.social.files.len(), 3);
        let remove = scene
            .social_buttons()
            .into_iter()
            .find(|(b, ..)| *b == Button::RemoveFile(2))
            .unwrap()
            .1;
        click(&mut scene, remove);
        // A pasted picture goes in as a file, under the browser's name.
        assert!(scene.pastes_files() && scene.paste_picture(1, 1, vec![0; 4]));
        let names = ["first.png", "second.png", "image.png"];
        assert_eq!(scene.social.file_names(), names);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(
            matches!(scene.take_action(),Some(Action::Social(Op::SendFile{conversation,peer,files,..}))if conversation=="dm"&&peer=="maja"&&files==scene.social.files)
        );
        // They wait until the send is confirmed.
        assert_eq!(scene.social.file_names(), names);
        let mut sent = page(false).messages.remove(0);
        sent.channel_id = "dm".into();
        scene.social_result(View::Sent(sent));
        assert!(scene.social.files.is_empty());
    }
    #[test]
    fn escape_in_a_conversation_keeps_it_open_with_its_draft_and_files() {
        let mut scene = chat();
        scene.open_social();
        scene.take_action();
        let mut list = state();
        list.conversations[0].encryption = Some(Encryption {
            state: "off".into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        scene.social_result(View::Conversation(list, "dm".into(), page(false)));
        scene.event(Event::Text("szkic".into()), 0);
        scene.event(Event::Drop("a.png".into()), 0);
        scene.event(Event::Drop("b.png".into()), 0);
        for _ in 0..3 {
            scene.event(Event::Key(Key::Escape), 0);
        }
        assert!(scene.take_action().is_none());
        assert!(scene.social.open);
        assert_eq!(
            scene.social.conversation.as_ref().map(|c| c.0.as_str()),
            Some("dm")
        );
        assert_eq!(scene.social.field.body, "szkic");
        assert_eq!(scene.social.files.len(), 2);
        // What lies over it still closes on Escape, and it stays.
        scene.social.confirm = Some(Op::Block("maja".into()));
        scene.event(Event::Key(Key::Escape), 0);
        assert!(scene.social.confirm.is_none() && scene.social.conversation.is_some());
        assert_eq!(scene.social.field.body, "szkic");
    }
    #[test]
    fn search_and_invites_do_not_share_fields_or_submit_implicitly() {
        let mut scene = chat();
        scene.resize(320, 300);
        scene.open_social();
        scene.take_action();
        scene.social_result(View::List(friends()));
        let press = |scene: &mut ChatScene, b: Button| {
            let r = scene.social_buttons().into_iter().find(|c| c.0 == b);
            click(scene, r.unwrap().1);
        };
        press(&mut scene, Button::Input);
        scene.event(Event::Text("Maja".into()), 0);
        assert_eq!(scene.social.people().len(), 1);
        scene.event(Event::Key(Key::Enter), 0);
        assert!(scene.take_action().is_none(), "a search submits nothing");
        let r = scene
            .social_buttons()
            .into_iter()
            .find(|(b, ..)| *b == Button::Tab(Tab::Add))
            .unwrap()
            .1;
        click(&mut scene, r);
        assert!(scene.social.field.body.is_empty());
        press(&mut scene, Button::Input);
        scene.event(Event::Text("newuser".into()), 0);
        scene.event(Event::Key(Key::Enter), 0);
        assert_eq!(
            scene.take_action(),
            Some(Action::Social(Op::Invite("newuser".into())))
        );
    }
    pub(super) fn friends() -> State {
        use stellarr_client::social::{Friend, Request};
        let mut list = state();
        for (i, (id, name, status)) in [
            ("maja", "Maja Nowak", "W górach"),
            ("leon", "Leon Król", ""),
            ("amelia", "Amelia Mazur", "Gram w szachy"),
            ("julia", "Julia Kowalska", "Pracuję"),
            ("olaf", "Olaf Chmiel", ""),
            ("lena", "Lena Duda", ""),
            ("adam", "Adam Wójcik", ""),
        ]
        .into_iter()
        .enumerate()
        {
            let mut u = person(id);
            u.display_name = name.into();
            u.profile.presence = "online".into();
            u.profile.bio = Some("Fotografia i piesze wędrówki po górach.".into());
            u.profile.custom_status = Some(status.into());
            if i < 4 {
                list.conversations.push(Conversation {
                    id: format!("dm{i}"),
                    peer: u.clone(),
                    unread: if i == 2 { 3 } else { 0 },
                    encryption: None,
                    last_message: None,
                });
            }
            list.friends.push(Friend {
                user: u,
                since: None,
            });
        }
        list.conversations.remove(1);
        list.conversations[0].peer = list.friends[0].user.clone();
        list.requests.push(Request {
            id: "pending".into(),
            direction: "incoming".into(),
            user: person("ania"),
            sent_at: None,
        });
        list
    }
    #[test]
    #[ignore = "write synthetic social UI previews"]
    fn preview_dm() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(1280, 720), (390, 844), (320, 300)] {
            for name in [
                "friends", "dm", "files", "locked", "rail", "queue", "emoji", "empty",
            ] {
                let mut scene = chat();
                scene.resize(w, h);
                scene.voice = Some(stellarr_client::voice::fixture());
                scene.open_social();
                scene.social_result(View::List(friends()));
                if name == "dm" || name == "files" || name == "locked" {
                    scene.social_result(View::Conversation(friends(), "dm".into(), page(false)));
                    if name != "locked" {
                        scene.social_result(View::Unlocked("dm".into(), page(true)));
                        if name == "files" {
                            for n in 1..=10 {
                                scene.event(Event::Drop(format!("Kraków-{n}.png").into()), 0);
                            }
                        }
                    }
                } else if name == "queue" || name == "emoji" {
                    let mut list = friends();
                    list.conversations[0].encryption = Some(Encryption {
                        state: "off".into(),
                        requested_by_id: None,
                        enabled_at: None,
                        current_epoch_id: None,
                    });
                    scene.social_result(View::Conversation(list, "dm".into(), page(false)));
                    if name == "emoji" {
                        scene.social_result(View::Emoji(vec![]));
                    } else {
                        scene.event(Event::Text("Spotkamy się w sobotę?".into()), 0);
                        scene.composer_action(Button::Queue);
                    }
                } else if name == "empty" {
                    scene.social_result(View::List(State::default()));
                } else if name == "rail" {
                    scene.social.home.drawer = true
                }
                let mut s = Surface::new(w, h);
                scene.draw(&mut s);
                let mut out = std::io::BufWriter::new(
                    std::fs::File::create(dir.join(format!("dev-{name}-{w}.ppm"))).unwrap(),
                );
                write!(out, "P6\n{w} {h}\n255\n").unwrap();
                for px in s.pixels().as_chunks::<4>().0 {
                    out.write_all(&px[..3]).unwrap()
                }
            }
        }
    }
}
