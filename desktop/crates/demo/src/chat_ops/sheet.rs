//! Server, channel and section settings as the web's pane sheet, plus the
//! dialogs that create a channel or a section. The navigation offers only the
//! panes the viewer's permissions can use. Every write goes through the same
//! client operations as the member menu and the list dialogs, and the API
//! checks permissions and role hierarchy again.
use super::*;
mod access;
mod audit;
mod bans;
mod bot_pane;
mod channels;
mod dialog;
mod directory;
mod emoji;
mod exceptions;
mod form;
mod frame;
mod hooks;
mod invite;
mod invites_pane;
mod making;
mod members;
mod menu;
mod overview;
mod panes;
mod picks;
mod piece;
mod preview;
mod prose;
mod roles;
mod rows;
mod scope;
mod sorting;
mod sounds;
#[cfg(test)]
mod tests;
mod unread;
use crate::settings_frame::{Grip, flashed};
use frame::Hit;
use panes::Act;
use stellarr_client::chat_ops::admin::{
    Context, Panel, Request,
    access::{Action as Access, Entry, Rule, Subject, Target, View as Rules},
    assets::{self, Action as Assets, Emoji, Image},
    notices::{Edit as Notice, Source},
    ownership::{self, Change as Handover, ServerKey},
    webhooks::{self, Hook},
};
use stellarr_client::chat_ops::moderation::{Ban, Invite, View as Moderated};
use stellarr_client::social::Secret;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Pane {
    #[default]
    Overview,
    Channels,
    Emoji,
    Sounds,
    Members,
    Roles,
    Invites,
    Bans,
    Audit,
    Webhooks,
    Bots,
    /// A channel's or section's name and behaviour.
    Room,
    /// The viewer's own notifications for a text channel.
    Alerts,
    /// Per-role exceptions on a channel or section.
    Access,
}
/// What the sheet is open on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    Server,
    Channel(String),
    Section(String),
    /// The dialog that names a new channel where it will sit.
    NewChannel,
    NewSection,
    /// Finding a server to join: not about the server open now.
    Discover,
    /// Inviting friends to the server, and its link.
    Invite,
    /// Creating a server, then the invite screen on it.
    NewServer,
}
impl Scope {
    /// The short centred dialogs, without navigation.
    fn dialog(&self) -> bool {
        self.creates() || matches!(self, Self::Discover | Self::Invite | Self::NewServer)
    }
    /// The create dialogs, which have one form and no navigation.
    fn creates(&self) -> bool {
        matches!(self, Self::NewChannel | Self::NewSection)
    }
    /// What role exceptions are read and saved for.
    fn target(&self) -> Option<Target> {
        match self {
            Self::Channel(id) => Some(Target::Channel(id.clone())),
            Self::Section(id) => Some(Target::Section(id.clone())),
            _ => None,
        }
    }
}
impl Pane {
    pub(crate) const ALL: [Self; 11] = [
        Self::Overview,
        Self::Channels,
        Self::Emoji,
        Self::Sounds,
        Self::Members,
        Self::Roles,
        Self::Invites,
        Self::Bans,
        Self::Audit,
        Self::Webhooks,
        Self::Bots,
    ];
    fn group(self) -> usize {
        match self {
            Self::Overview | Self::Channels | Self::Emoji | Self::Sounds => 0,
            Self::Webhooks | Self::Bots => 2,
            Self::Room | Self::Alerts => 3,
            Self::Access => 4,
            _ => 1,
        }
    }
    fn caption(group: usize) -> &'static str {
        [
            web!("srv.group.server"),
            web!("srv.group.people"),
            web!("srv.group.integrations"),
            web!("server.general"),
            web!("server.management"),
        ][group]
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Overview => web!("srv.nav.overview"),
            Self::Channels => web!("srv.nav.channels"),
            Self::Emoji => web!("srv.nav.emoji"),
            Self::Sounds => web!("srv.nav.soundboard"),
            Self::Members => web!("srv.nav.members"),
            Self::Roles => web!("srv.nav.roles"),
            Self::Invites => web!("srv.nav.invites"),
            Self::Bans => web!("srv.nav.bans"),
            Self::Audit => web!("srv.nav.audit"),
            Self::Webhooks => web!("srv.nav.webhooks"),
            Self::Bots => web!("srv.nav.bots"),
            Self::Room => web!("server.overview"),
            Self::Alerts => web!("channel.notifications"),
            Self::Access => web!("channel.permissions"),
        }
    }
    fn detail(self) -> &'static str {
        match self {
            Self::Overview => web!("srv.detail.overview"),
            Self::Channels => web!("srv.detail.channels"),
            Self::Emoji => web!("srv.detail.emoji"),
            Self::Sounds => web!("srv.detail.soundboard"),
            Self::Members => web!("srv.detail.members"),
            Self::Roles => web!("srv.detail.roles"),
            Self::Invites => web!("srv.detail.invites"),
            Self::Bans => web!("srv.detail.bans"),
            Self::Audit => web!("srv.detail.audit"),
            Self::Webhooks => web!("srv.detail.webhooks"),
            Self::Bots => web!("srv.detail.bots"),
            Self::Room => web!("channel.nameTopicVisibility"),
            Self::Alerts => web!("channel.notificationsDetail"),
            Self::Access => web!("channel.permissionsDetail"),
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Overview => "server",
            Self::Channels => "hash2",
            Self::Emoji => "smiley",
            Self::Sounds => "board",
            Self::Members => "users",
            Self::Roles => "shield",
            Self::Invites => "link",
            Self::Bans => "ban",
            Self::Audit => "clipboard",
            Self::Webhooks => "plug",
            Self::Bots => "bot",
            Self::Room => "hash2",
            Self::Alerts => "bell",
            Self::Access => "shield",
        }
    }
}

/// Inputs at and above this index are a pane's own fields, such as a new
/// webhook's name. They are not a draft: leaving the pane drops them and
/// they never hold the save bar.
pub(super) const LOOSE: usize = 100;
/// `--set-sheet`, what the settings lie on, and `--set-group`, their cards'.
const SHEET: Color = PANEL;
const CARD: Color = ROOM;

/// The owner's webhooks, their limit and the text channels they post to.
pub(super) struct HookList {
    list: Vec<Hook>,
    enabled: bool,
    limit: usize,
    rooms: Vec<stellarr_client::chat_ops::admin::Room>,
}
/// An address the server said once. It lives here until the card closes or
/// the pane changes.
pub(super) struct Issued {
    hook: Hook,
    secret: Secret,
    rotated: bool,
    copied: bool,
}

/// What a request in flight was for. The worker answers chat operations in
/// the order they were sent, so the sheet pairs answers with this queue. The
/// scene hands the app one operation at a time, so requests wait in an
/// outbox until the action slot is free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Load,
    List(Pane),
    /// The audit entries before the last one shown.
    Older,
    /// A channel or section moved in the channels pane.
    Order,
    Save,
    Write,
    /// A recording decoded for the sound's page.
    Wave,
    /// A saved sound's clip, read to be heard.
    Listen,
    /// The public servers, read for the directory.
    Directory,
    /// Joining a server from the directory.
    Join,
    /// An invitation sent to a friend.
    Send,
    /// A new invite link.
    Mint,
    /// A new server.
    Create,
    /// A request an earlier dialog sent. Its answer is not this dialog's:
    /// it would close a dialog that asked nothing, or report on another.
    Stale,
}

/// A typed form: the drafts, what is saved, and the role editor's extras.
#[derive(Default)]
pub(super) struct Form {
    fields: Vec<Draft>,
    base: Vec<String>,
    perms: Vec<String>,
    base_perms: Vec<String>,
    color: String,
    base_color: String,
    /// Picked values, such as slow mode seconds, and an override's denials.
    numbers: Vec<u32>,
    base_numbers: Vec<u32>,
    deny: Vec<String>,
    base_deny: Vec<String>,
}
impl Form {
    fn new(values: Vec<String>, perms: Vec<String>, color: String) -> Self {
        let mut form = Self {
            base: values,
            base_perms: perms,
            base_color: color,
            ..Self::default()
        };
        form.reset();
        form
    }
    fn reset(&mut self) {
        self.fields = self
            .base
            .iter()
            .map(|v| Draft {
                caret: v.len(),
                body: v.clone(),
                anchor: None,
            })
            .collect();
        self.perms.clone_from(&self.base_perms);
        self.color.clone_from(&self.base_color);
        self.numbers.clone_from(&self.base_numbers);
        self.deny.clone_from(&self.base_deny);
    }
    /// A form whose picked values or denials start from what is saved.
    fn with(mut self, numbers: Vec<u32>, deny: Vec<String>) -> Self {
        self.base_numbers = numbers;
        self.base_deny = deny;
        self.reset();
        self
    }
    fn dirty(&self) -> bool {
        let sorted = |v: &[String]| {
            let mut v = v.to_vec();
            v.sort();
            v
        };
        // Spaces round a text are not kept, and are no change.
        self.fields
            .iter()
            .map(|f| f.body.trim())
            .ne(self.base.iter().map(|v| v.trim()))
            || self.color != self.base_color
            || sorted(&self.perms) != sorted(&self.base_perms)
            || self.numbers != self.base_numbers
            || sorted(&self.deny) != sorted(&self.base_deny)
    }
    fn value(&self, i: usize) -> &str {
        self.fields.get(i).map_or("", |f| f.body.trim())
    }
}

/// A question card over the sheet. Nothing is sent until it is confirmed.
pub(super) struct Confirm {
    title: String,
    detail: String,
    button: String,
    act: Act,
    /// The exact text that must be typed first, such as the server's name.
    typed: Option<String>,
    field: Draft,
}
impl Confirm {
    /// Whether the confirm button does anything yet: a typed name must
    /// match, and the transfer card needs someone picked.
    fn ready(&self) -> bool {
        let typed = self
            .typed
            .as_ref()
            .is_none_or(|t| t.is_empty() || self.field.body.trim() == t);
        typed && !matches!(self.act, Act::HandOver(None))
    }
}

#[derive(Default)]
pub(crate) struct Sheet {
    pub(crate) open: bool,
    scope: Scope,
    /// The server sheet to return to once a channel or section closes.
    parent: bool,
    pane: Pane,
    /// The connection the sheet's requests went to.
    chat: usize,
    /// The room the sheet's requests went through before it was lost: the
    /// answers to what was sent then still come back under it.
    moved_from: Option<usize>,
    queue: std::collections::VecDeque<Wait>,
    outbox: std::collections::VecDeque<(Wait, Op)>,
    context: Option<Box<Context>>,
    invites: Option<Vec<Invite>>,
    bans: Option<Vec<Ban>>,
    audit: Option<Vec<Entry>>,
    audit_more: bool,
    log: audit::Log,
    picks: picks::Picks,
    menu: Option<menu::Menu>,
    /// What was copied last from the open pane, which says so.
    copied: Option<String>,
    emoji: Option<Vec<Emoji>>,
    adding: emoji::Adding,
    board: Option<Arc<stellarr_client::voice::board::Board>>,
    /// The roles and their exceptions on the open channel or section.
    rules: Option<(Vec<stellarr_client::chat_ops::admin::Role>, Vec<Rule>)>,
    /// Whether the viewer muted the open channel.
    muted: Option<bool>,
    /// The kind and section of the channel being created.
    kind: &'static str,
    place: Option<String>,
    /// The role in the editor, or the one whose exceptions are edited.
    role: Option<String>,
    /// The card for a role's own colour.
    colour: Option<crate::controls::Colour>,
    form: Form,
    blocked: bool,
    nudges: u32,
    saved: bool,
    /// When it stops saying so.
    saved_until: Option<u64>,
    error: String,
    /// What the pane says when the write on its way is refused, where the
    /// web has words for it.
    refusal: Option<&'static str>,
    confirm: Option<Confirm>,
    focus: Option<Hit>,
    pressed: Option<Hit>,
    scroll: i32,
    /// How far the list of panes is scrolled; none shows the open pane.
    strip: Option<i32>,
    /// The scrollbar the pointer holds, on a dialog's card too.
    pub(super) grip: Grip,
    query: Draft,
    picking: Option<Image>,
    /// A pane asked for before the sheet knew whether the viewer owns the
    /// server.
    wanted: Option<Pane>,
    /// The people the server can be handed to, read when the transfer card
    /// opens.
    heirs: Option<(ServerKey, Vec<ownership::Member>)>,
    /// The pane's own fields, from `LOOSE` up.
    loose: Vec<Draft>,
    hooks: Option<HookList>,
    issued: Option<Issued>,
    /// The webhook renamed in its row.
    renaming: Option<String>,
    /// The text channel a new webhook posts to, as an index into the rooms.
    hook_room: usize,
    bots: bot_pane::BotView,
    /// A channel, section or sound carried by its handle.
    drag: Option<sorting::Drag>,
    /// The channel or section let go of last, on its way to its place.
    settling: Option<channels::Settling>,
    /// What a reader hears of the last move by hand.
    told: String,
    /// The sound on its own page.
    sound: Option<sounds::SoundDraft>,
    /// The clip the soundboard pane plays.
    playing: Option<sounds::Playing>,
    /// The saved sound whose clip is being read to be heard.
    listening: Option<String>,
    /// The directory's public servers.
    listing: directory::Listed,
    /// The public server being joined; none while an invite is.
    joining: Option<String>,
    /// Where the server list put the server just joined.
    joined_at: Option<usize>,
    /// The invite dialog's progress.
    inviting: invite::Inviting,
    /// The create dialog's steps and choices.
    making: making::Making,
    /// The server the create dialog made, its place and what it was given,
    /// until the app takes it to reopen the dialog there.
    created: Option<(usize, String, String)>,
}
impl Sheet {
    /// Lets the save bar's "Saved" go in time.
    pub(crate) fn saved_tick(&mut self, now: u64) -> bool {
        flashed(&mut self.saved, &mut self.saved_until, now)
    }
    pub(crate) fn saved_deadline(&self) -> Option<u64> {
        self.saved.then(|| self.saved_until.unwrap_or(0))
    }
    /// The draft behind an input: the pane's own fields from `LOOSE` up,
    /// the form below.
    fn field(&self, i: usize) -> Option<&Draft> {
        if i >= LOOSE {
            self.loose.get(i - LOOSE)
        } else {
            self.form.fields.get(i)
        }
    }
    fn waits(&self) -> impl Iterator<Item = Wait> + '_ {
        self.queue
            .iter()
            .copied()
            .chain(self.outbox.iter().map(|o| o.0))
    }
    fn waiting(&self, wait: Wait) -> bool {
        self.waits().any(|w| w == wait)
    }
    fn busy(&self) -> bool {
        self.waits().any(|w| matches!(w, Wait::Save | Wait::Write))
    }
    fn dirty(&self) -> bool {
        self.form.dirty()
    }
    /// Why the last change was refused, among the pane's rows.
    fn refused(&self, b: &mut Vec<panes::Block>) {
        if !self.error.is_empty() {
            b.push(panes::Block::Alert(self.error.clone()));
        }
    }
    /// The role in the editor, unless it is gone.
    fn open_role(&self) -> Option<&stellarr_client::chat_ops::admin::Role> {
        self.role(self.role.as_ref()?)
    }
    fn role(&self, id: &str) -> Option<&stellarr_client::chat_ops::admin::Role> {
        self.context.as_ref()?.roles.iter().find(|r| r.id == id)
    }
}

impl ChatScene {
    fn can(&self, key: &str) -> bool {
        self.suggestions.allowed(key) || self.suggestions.allowed("administrator")
    }
    fn owner(&self) -> bool {
        self.sheet
            .context
            .as_ref()
            .and_then(|c| c.owner())
            .is_some_and(|m| !self.shell.me_id.is_empty() && m.user.id == self.shell.me_id)
    }
    /// Whether the viewer can use anything on a server pane. Integrations are
    /// the owner's, as on the web.
    fn server_pane(&self, pane: Pane) -> bool {
        use Pane::*;
        match pane {
            Overview | Emoji | Sounds | Invites => self.can("manageServer"),
            Channels => self.can("manageChannels"),
            Members => {
                self.can("manageMembers") || self.can("moderateMembers") || self.can("manageBans")
            }
            Roles => self.can("manageRoles"),
            Bans => self.can("manageBans"),
            Audit => self.can("viewAuditLog"),
            Webhooks | Bots => self.can("manageServer") && self.owner(),
            Room | Alerts | Access => false,
        }
    }
    pub(crate) fn pane_offered(&self, pane: Pane) -> bool {
        self.offered().contains(&pane)
    }
    pub(crate) fn can_open_server_settings(&self) -> bool {
        Pane::ALL.into_iter().any(|p| self.server_pane(p))
    }
    /// The panes of what the sheet is open on, in the web's order.
    fn offered(&self) -> Vec<Pane> {
        self.scope_panes(&self.sheet.scope)
    }
    fn scope_panes(&self, scope: &Scope) -> Vec<Pane> {
        match scope {
            Scope::Server => Pane::ALL
                .into_iter()
                .filter(|p| self.server_pane(*p))
                .collect(),
            Scope::Channel(id) => self.channel_panes(id),
            Scope::Discover => vec![Pane::Room],
            Scope::Invite if self.can("manageServer") => vec![Pane::Room],
            Scope::Invite => vec![],
            Scope::NewServer => vec![Pane::Room],
            _ if !self.can("manageChannels") => vec![],
            Scope::Section(_) => vec![Pane::Room, Pane::Access],
            Scope::NewChannel | Scope::NewSection => vec![Pane::Room],
        }
    }
    /// Opens server settings on a pane, or on the first pane the viewer can
    /// use. A member with nothing to manage gets no dialog, and the answer is
    /// false. While a list dialog waits for its answer nothing opens.
    pub(crate) fn open_server_settings(&mut self, pane: Pane) -> bool {
        if self.live.is_none() || !self.can_open_server_settings() {
            return false;
        }
        self.open_scope(Scope::Server, pane)
    }
    /// Starts the sheet on `scope`. The caller checked that something on it
    /// is offered.
    fn open_scope(&mut self, scope: Scope, pane: Pane) -> bool {
        if self.tools.busy {
            self.notice(wait_first());
            return true;
        }
        self.stop_sound();
        let mut queue = std::mem::take(&mut self.sheet.queue);
        let mut moved_from = self.sheet.moved_from;
        if self.sheet.chat != self.active {
            queue.clear();
            moved_from = None;
        }
        // Reads fill any sheet on this server; what was sent to save, make
        // or join answers the dialog that sent it, never this one.
        for wait in &mut queue {
            if !matches!(wait, Wait::Load | Wait::List(_)) {
                *wait = Wait::Stale;
            }
        }
        let parent = self.sheet.open && self.sheet.scope == Scope::Server && scope != Scope::Server;
        // What the open sheet read stays on screen until the new read lands.
        let old = std::mem::take(&mut self.sheet);
        let keep = old.open && old.chat == self.active;
        self.sheet = Sheet {
            open: true,
            scope,
            parent: parent || (keep && old.parent),
            chat: self.active,
            moved_from,
            queue,
            kind: "text",
            ..Sheet::default()
        };
        if keep {
            let s = &mut self.sheet;
            (s.context, s.invites, s.bans) = (old.context, old.invites, old.bans);
            (s.audit, s.audit_more, s.emoji, s.board) =
                (old.audit, old.audit_more, old.emoji, old.board);
        }
        self.tools = Tools::default();
        self.appearance.open = false;
        self.shell.drawer = false;
        self.shell.menu = None;
        let offered = self.offered();
        self.sheet.pane = if offered.contains(&pane) {
            pane
        } else {
            self.sheet.wanted = Some(pane);
            offered.first().copied().unwrap_or(pane)
        };
        self.sheet_send(Wait::Load, Op::Admin(Request::Sheet));
        self.load_form();
        self.flush_sheet();
        true
    }
    /// Closes the sheet. A channel or section opened from server settings
    /// goes back to the channels pane.
    pub(crate) fn close_server_settings(&mut self) {
        // A sound's symbol grid is shared with the composer; it closes too.
        self.close_sound();
        self.stop_sound();
        let back = self.sheet.parent && self.live.is_some();
        let queue = std::mem::take(&mut self.sheet.queue);
        self.sheet = Sheet {
            chat: self.sheet.chat,
            moved_from: self.sheet.moved_from,
            queue,
            ..Sheet::default()
        };
        if back {
            self.open_server_settings(Pane::Channels);
        }
    }
    fn sheet_send(&mut self, wait: Wait, op: Op) {
        if matches!(wait, Wait::Save | Wait::Write) {
            self.sheet.error.clear();
            self.sheet.refusal = None;
            self.sheet.saved = false;
        }
        self.sheet.outbox.push_back((wait, op));
    }
    /// Hands the next request to the app once nothing else holds the action
    /// slot and no list dialog waits for its own answer.
    pub(crate) fn flush_sheet(&mut self) {
        if self.action.is_some() || self.tools.busy || !self.sheet.open {
            return;
        }
        if let Some((wait, op)) = self.sheet.outbox.pop_front() {
            self.sheet.queue.push_back(wait);
            self.action = Some(Action::Chat(self.sheet.chat, op));
        }
    }
    fn enter_pane(&mut self) {
        self.load_form();
        self.request_list();
        if self.sheet.pane == Pane::Audit {
            self.refresh_audit();
        }
    }
    /// Asks again for a list the pane shows when the sheet's own read left
    /// it out, such as one that failed to load.
    fn request_list(&mut self) {
        use Pane::{Alerts, Audit, Bans, Emoji, Invites, Sounds};
        let s = &self.sheet;
        if s.context.is_none() || s.waiting(Wait::Load) {
            return;
        }
        let (wait, op) = match s.pane {
            Pane::Bots if s.bots.list.is_none() => (
                Wait::List(Pane::Bots),
                Op::Admin(Request::Bots(
                    stellarr_client::chat_ops::admin::bots::Action::List,
                )),
            ),
            Pane::Webhooks if s.hooks.is_none() => (
                Wait::List(Pane::Webhooks),
                Op::Admin(Request::Webhooks(webhooks::Action::List)),
            ),
            Invites if s.invites.is_none() => (Wait::List(Invites), Op::Moderate(Task::Invites)),
            Bans if s.bans.is_none() => (Wait::List(Bans), Op::Moderate(Task::Bans)),
            Audit if s.audit.is_none() => (
                Wait::List(Audit),
                Op::Admin(Request::Access(Access::Audit(None))),
            ),
            Emoji if s.emoji.is_none() => {
                (Wait::List(Emoji), Op::Admin(Request::Assets(Assets::List)))
            }
            Sounds if s.board.is_none() => (
                Wait::List(Sounds),
                Op::Board(Box::new(stellarr_client::voice::board::Request::Load)),
            ),
            Alerts if s.muted.is_none() => (
                Wait::List(Alerts),
                Op::Admin(Request::Notices(Source::Personal, None)),
            ),
            Pane::Access if s.rules.is_none() => match s.scope.target() {
                Some(target) => (
                    Wait::List(Pane::Access),
                    Op::Admin(Request::Access(Access::List(target))),
                ),
                None => return,
            },
            _ => return,
        };
        if !s.waiting(wait) {
            self.sheet_send(wait, op)
        }
    }
    /// Starts the pane's form from what is saved.
    fn load_form(&mut self) {
        let s = &mut self.sheet;
        s.form = match (s.pane, &s.role, &s.context) {
            (Pane::Overview, _, Some(c)) => Form::new(
                vec![
                    c.menu.server.name.clone(),
                    c.menu.server.description.clone(),
                ],
                vec![],
                String::new(),
            ),
            (Pane::Roles, Some(id), Some(c)) => match c.roles.iter().find(|r| &r.id == id) {
                Some(r) => Form::new(vec![r.name.clone()], r.permissions.clone(), r.color.clone()),
                None => Form::default(),
            },
            (Pane::Room, ..) | (Pane::Access, ..) => scope::form(s),
            _ => Form::default(),
        };
        s.blocked = false;
        s.nudges = 0;
    }
    /// Runs `then` unless a draft would be lost; the save bar says why.
    fn guarded(&mut self, then: impl FnOnce(&mut Self)) {
        if self.sheet.dirty() {
            self.sheet.blocked = true;
            self.sheet.nudges += 1;
            if self.sheet.pane == Pane::Access {
                self.show_exceptions_foot();
            }
            return;
        }
        then(self)
    }
    fn select_pane(&mut self, pane: Pane) {
        self.guarded(|c| {
            if c.sheet.pane == pane && c.sheet.role.is_none() {
                return;
            }
            c.sheet.pane = pane;
            c.sheet.role = None;
            c.sheet.scroll = 0;
            c.sheet.error.clear();
            c.sheet.saved = false;
            c.sheet.confirm = None;
            c.sheet.picking = None;
            c.sheet.adding = emoji::Adding::default();
            // A pane's own fields and a shown address go with it.
            c.sheet.loose.clear();
            c.sheet.issued = None;
            c.sheet.renaming = None;
            c.sheet.bots.open = None;
            c.sheet.bots.done = None;
            c.sheet.log = audit::Log::default();
            c.sheet.picks = picks::Picks::default();
            c.sheet.menu = None;
            c.sheet.colour = None;
            c.sheet.copied = None;
            c.sheet.query = Draft::default();
            c.sheet.drag = None;
            c.sheet.settling = None;
            c.sheet.told.clear();
            c.close_sound();
            c.stop_sound();
            c.enter_pane();
        })
    }
    /// Keeps the open sheet within what the viewer may still do. A pane whose
    /// permission went away closes with its draft; no pane left closes all.
    pub(crate) fn recheck_sheet(&mut self) {
        if !self.sheet.open {
            return;
        }
        if self.pane_offered(self.sheet.pane) {
            return;
        }
        let offered = self.offered();
        let Some(first) = offered.first() else {
            if self.sheet.scope == Scope::Invite {
                // As on the web, the dialog is gone with the right to it.
                return self.close_server_settings();
            }
            let message = match self.sheet.scope {
                Scope::Server => tr!(
                    "Nie masz już dostępu do ustawień serwera.",
                    "You no longer have access to server settings.",
                    "Kein Zugriff mehr auf die Servereinstellungen."
                ),
                Scope::Channel(_) => tr!(
                    "Nie masz już dostępu do ustawień tego kanału.",
                    "You no longer have access to this channel's settings.",
                    "Kein Zugriff mehr auf die Einstellungen dieses Kanals."
                ),
                _ => tr!(
                    "Nie możesz już zarządzać kanałami.",
                    "You can no longer manage channels.",
                    "Du kannst keine Kanäle mehr verwalten."
                ),
            };
            self.close_server_settings();
            self.notice(message);
            return;
        };
        let error = if self.sheet.form.dirty() {
            tr!(
                "Twoje uprawnienia się zmieniły. Niezapisane zmiany odrzucono.",
                "Your permissions changed. Unsaved changes were discarded.",
                "Deine Rechte haben sich geändert. Ungespeicherte Änderungen wurden verworfen."
            )
        } else {
            tr!(
                "Twoje uprawnienia się zmieniły.",
                "Your permissions changed.",
                "Deine Rechte haben sich geändert."
            )
        };
        // The draft goes first, so the move is not held for it; the rest of
        // the pane goes as when it is left by hand, a shown address with it.
        self.sheet.form = Form::default();
        self.select_pane(*first);
        self.sheet.error = error.into();
    }
    /// Reads the webhooks again, keeping the list on screen meanwhile.
    fn refresh_hooks(&mut self) {
        let wait = Wait::List(Pane::Webhooks);
        if !self.sheet.waiting(wait) {
            self.sheet_send(wait, Op::Admin(Request::Webhooks(webhooks::Action::List)));
        }
    }
    fn hooks_read(&mut self, view: webhooks::View) {
        let s = &mut self.sheet;
        match view {
            webhooks::View::List(listing, rooms) => {
                if let Some(id) = &s.renaming
                    && !listing.webhooks.iter().any(|h| &h.id == id)
                {
                    s.renaming = None;
                }
                if s.issued
                    .as_ref()
                    .is_some_and(|i| !listing.webhooks.iter().any(|h| h.id == i.hook.id))
                {
                    s.issued = None;
                }
                s.hook_room = s.hook_room.min(rooms.len().saturating_sub(1));
                s.hooks = Some(HookList {
                    list: listing.webhooks,
                    enabled: listing.enabled,
                    limit: listing.limit,
                    rooms,
                });
            }
            webhooks::View::Issued(hook, secret) => {
                let mut rotated = false;
                if let Some(h) = &mut s.hooks {
                    match h.list.iter_mut().find(|x| x.id == hook.id) {
                        Some(x) => {
                            *x = hook.clone();
                            rotated = true;
                        }
                        None => h.list.push(hook.clone()),
                    }
                }
                if !rotated && let Some(d) = s.loose.get_mut(0) {
                    *d = Draft::default();
                }
                s.issued = Some(Issued {
                    hook,
                    secret,
                    rotated,
                    copied: false,
                });
            }
            webhooks::View::Saved => {
                s.renaming = None;
                return self.refresh_hooks();
            }
        }
        // A form that cannot be used now keeps no caret.
        let locked = s.hooks.as_ref().is_some_and(|h| !h.creatable());
        if locked && s.focus == Some(Hit::Field(LOOSE)) {
            s.focus = None;
        }
    }
    /// Reads the sheet again when the rail no longer holds the channel or
    /// section it is open on; the answer closes it with a word on why.
    pub(crate) fn recheck_sheet_scope(
        &mut self,
        layout: &stellarr_client::chat_ops::admin::order::Layout,
    ) {
        if !self.sheet.open {
            return;
        }
        let gone = match &self.sheet.scope {
            Scope::Channel(id) => !layout.rooms.iter().any(|r| r.id == *id),
            Scope::Section(id) => !layout.sections.iter().any(|x| x.id == *id),
            _ => false,
        };
        if gone {
            self.reload_sheet();
        }
    }
    /// Moves an open sheet off the room it went through when that room is
    /// lost: what it sends next goes through the room shown now, and what
    /// it sent before is answered under the old room and only reads again.
    pub(crate) fn move_sheet_off_lost_room(&mut self, lost: usize, now: usize) {
        if self.sheet.chat != lost {
            return;
        }
        self.sheet.chat = now;
        if !self.sheet.queue.is_empty() {
            self.sheet.moved_from = Some(lost);
        }
        for wait in &mut self.sheet.queue {
            *wait = Wait::Stale;
        }
    }
    /// Reads everything again. Lists stay on screen until the answer.
    fn reload_sheet(&mut self) {
        if !self.sheet.outbox.iter().any(|o| o.0 == Wait::Load) {
            self.sheet_send(Wait::Load, Op::Admin(Request::Sheet));
        }
    }
    /// Takes the answer to a request the sheet sent; anything else is left
    /// for the list dialogs.
    pub(super) fn sheet_result(&mut self, i: usize, result: ResultView) -> Option<ResultView> {
        if self.sheet.chat != i && self.sheet.moved_from != Some(i) {
            return Some(result);
        }
        let Some(wait) = self.sheet.queue.pop_front() else {
            return Some(result);
        };
        if self.sheet.queue.is_empty() {
            self.sheet.moved_from = None;
        }
        if !self.sheet.open {
            return None;
        }
        if wait == Wait::Stale {
            // What an earlier dialog changed, or a read that went through a
            // lost room, shows in a fresh read.
            self.reload_sheet();
            return None;
        }
        let s = &mut self.sheet;
        match (wait, result) {
            (Wait::Create, result) => self.making_read(result),
            (Wait::Mint, result) if s.scope == Scope::NewServer => self.made_link(result),
            (Wait::Send | Wait::Mint, result) => self.invite_read(wait, result),
            (Wait::List(Pane::Invites), ResultView::Error(_)) if s.scope == Scope::Invite => {
                // Without its links the dialog offers to make one.
                s.invites = Some(vec![]);
            }
            (Wait::Directory | Wait::Join, ResultView::Servers(view)) => {
                self.directory_read(wait, Ok(view))
            }
            (Wait::Directory | Wait::Join, ResultView::Error(e)) => {
                self.directory_read(wait, Err(e))
            }
            (Wait::Order, ResultView::Error(_)) if s.pane == Pane::Sounds => {
                // The order shown first goes back to the server's.
                s.error = web!("settings.soundOrderFailed").into();
                self.reload_sheet();
            }
            (Wait::Order, ResultView::Error(_)) => {
                // Read the order again: someone may have changed it first.
                s.error = web!("srv.channels.moveFailed").into();
                self.reload_sheet();
            }
            (Wait::Wave, ResultView::Error(_)) => self.wave_failed(),
            (Wait::Wave, ResultView::Waveform(wave)) => self.wave_read(*wave),
            (Wait::Listen, ResultView::Board(view)) => self.sound_heard(*view),
            (Wait::Listen, ResultView::Error(e)) => self.sound_unheard(e),
            (Wait::Save, ResultView::Error(_)) if s.sound.is_some() => {
                // The page stays; the read after it closes the page if the
                // sound went away meanwhile.
                s.error = web!("settings.soundSaveFailed").into();
                self.reload_sheet();
            }
            (Wait::Older, ResultView::Error(_)) => s.older_failed(),
            // The pane says so where its list would be. What was read of the
            // log before stays.
            (Wait::Load, ResultView::Error(_)) if s.context.is_none() => {}
            (Wait::List(pane), ResultView::Error(_)) if pane == Pane::Audit || s.missing(pane) => {}
            (_, ResultView::Error(e)) => {
                let own = s.refusal;
                let own = own.filter(|_| matches!(wait, Wait::Save | Wait::Write));
                s.error = own.unwrap_or(language::worker_message(e)).into();
                if matches!(wait, Wait::Save | Wait::Write) {
                    s.adding.sending = false;
                    // Undo what was shown early. A role deleted elsewhere
                    // also answers with an error; the reload closes its editor.
                    self.reload_sheet();
                    if self.sheet.pane == Pane::Webhooks {
                        self.refresh_hooks();
                    }
                    if self.sheet.bots.sent.take().is_some() {
                        self.refresh_bots();
                    }
                }
            }
            (_, ResultView::Admin(Panel::Webhooks(view))) => self.hooks_read(view),
            (_, ResultView::Admin(Panel::Bots(list))) => self.bots_read(list),
            (_, ResultView::Admin(Panel::Order(layout))) => self.order_read(layout),
            (_, ResultView::Admin(Panel::Sheet(mut context))) => {
                // A move on its way still says where everything goes.
                if s.waiting(Wait::Order)
                    && let Some(shown) = s.context.take()
                {
                    context.menu.channels = shown.menu.channels;
                    context.menu.sections = shown.menu.sections;
                }
                let editing = s.role.clone();
                s.invites = context.invites.take();
                s.bans = context.bans.take();
                if let Some(page) = context.audit.take() {
                    s.newest_entries(page);
                }
                s.emoji = context.emoji.take();
                s.board = context.board.take().map(Arc::new);
                s.context = Some(context);
                self.recheck_sounds();
                self.recheck_channels();
                let s = &mut self.sheet;
                if let Some(gone) = scope::gone(s) {
                    self.close_server_settings();
                    self.notice(gone);
                    return None;
                }
                if s.pane == Pane::Access && !s.form.dirty() {
                    // Exceptions are read with their own request.
                    s.rules = None;
                }
                // Exceptions name roles from their own read; only the role
                // editor checks the bundled list.
                if let Some(id) = editing
                    && s.pane == Pane::Roles
                    && s.role(&id).is_none()
                {
                    s.role = None;
                    s.form = Form::default();
                    s.error = tr!(
                        "Tę rolę usunięto. Zmiany odrzucono.",
                        "This role was deleted. Changes were discarded.",
                        "Diese Rolle wurde gelöscht. Änderungen verworfen."
                    )
                    .into();
                } else if !s.form.dirty() {
                    self.load_form();
                }
                if let Some(pane) = self.sheet.wanted.take()
                    && self.pane_offered(pane)
                    && !self.sheet.dirty()
                {
                    self.sheet.pane = pane;
                    self.load_form();
                }
                self.recheck_sheet();
                self.request_list();
            }
            (_, ResultView::Admin(Panel::UpdatedServer(server))) => {
                self.rename_server(self.shell.server, server.name.clone());
                if let Some(c) = &mut self.sheet.context {
                    c.menu.server = server;
                }
                self.sheet.saved = wait == Wait::Save;
                self.load_form();
            }
            (_, ResultView::Admin(Panel::UpdatedRole(role))) => {
                s.saved = wait == Wait::Save;
                let id = role.id.clone();
                if let Some(c) = &mut s.context {
                    match c.roles.iter_mut().find(|r| r.id == id) {
                        Some(r) => *r = role,
                        None => c.roles.push(role),
                    }
                }
                if s.pane == Pane::Roles {
                    if s.role.is_none() {
                        // One just made opens to be named.
                        (s.scroll, s.focus) = (0, Some(Hit::Back));
                    }
                    s.role = Some(id);
                    self.load_form();
                }
            }
            (_, ResultView::Admin(Panel::Assets(view))) => {
                s.emoji = Some(view.emoji);
                if let Some(c) = &mut s.context {
                    c.menu.server.icon_url = view.server.icon_url.clone();
                }
                let i = self.shell.server;
                self.server_icon(i, view.server.icon_url);
                if wait == Wait::Write && self.sheet.adding.sending {
                    self.emoji_added();
                }
            }
            (
                _,
                ResultView::Admin(Panel::Access(
                    stellarr_client::chat_ops::admin::access::View::Audit(rows),
                )),
            ) => {
                if wait == Wait::Older {
                    s.older_entries(rows);
                } else {
                    s.newest_entries(rows);
                }
            }
            (_, ResultView::Moderated(Moderated::Invites(list))) => s.invites = Some(list),
            (_, ResultView::Moderated(Moderated::Bans(list))) => s.bans = Some(list),
            (_, ResultView::Moderated(Moderated::Created(invite))) => {
                s.invites.get_or_insert_with(Vec::new).insert(0, invite)
            }
            (_, ResultView::Moderated(Moderated::ChannelDeleted))
            | (_, ResultView::Admin(Panel::Access(Rules::Deleted))) => {
                if self.sheet.scope.target().is_some() {
                    self.close_server_settings();
                    self.notice(tr!("Usunięto.", "Deleted.", "Gelöscht."));
                } else {
                    self.reload_sheet();
                }
            }
            (_, ResultView::Admin(Panel::UpdatedChannel(room))) => self.channel_saved(room),
            (_, ResultView::Admin(Panel::Access(Rules::Section(section)))) => {
                self.section_saved(section)
            }
            (_, ResultView::Admin(Panel::Access(Rules::Rules(target, _, roles, rules)))) => {
                self.rules_read(target, roles, rules)
            }
            (_, ResultView::Admin(Panel::Access(Rules::Saved(target, subject)))) => {
                self.rule_saved(target, subject)
            }
            (_, ResultView::Admin(Panel::Notices(view))) => {
                if let Scope::Channel(id) = &s.scope {
                    s.muted = view.channels.iter().find(|r| &r.0.id == id).map(|r| r.1);
                }
            }
            (_, ResultView::Moderated(_) | ResultView::Done) => {
                // A write landed; read again what it may have changed.
                self.reload_sheet();
            }
            (_, ResultView::Admin(Panel::Ownership(ownership::View::Review(people)))) => {
                self.offer_heirs(people)
            }
            (_, ResultView::Admin(Panel::Ownership(ownership::View::Changed { deleted }))) => {
                if deleted {
                    self.close_server_settings();
                    self.notice(tr!(
                        "Serwer został usunięty.",
                        "The server was deleted.",
                        "Der Server wurde gelöscht."
                    ));
                } else {
                    // The viewer now holds the default role; the read that
                    // follows closes what they may no longer open.
                    s.heirs = None;
                    self.notice(tr!(
                        "Przekazano serwer.",
                        "Ownership was transferred.",
                        "Eigentum übertragen."
                    ));
                    self.reload_sheet();
                }
            }
            (_, ResultView::Board(view)) => {
                if let stellarr_client::voice::board::View::Board(board) = *view {
                    self.board_read(board, wait);
                }
            }
            // Answers the sheet does not show.
            _ => {}
        }
        None
    }
    /// The image picker's answer: an emoji goes to its editor, and the
    /// server's icon is framed first.
    pub(super) fn sheet_image(
        &mut self,
        path: PathBuf,
        wake: impl FnOnce() + Send + 'static,
    ) -> bool {
        if !self.sheet.open {
            return false;
        }
        if self.emoji_picked(&path) {
            return true;
        }
        if self.sheet.picking.take().is_none() {
            return false;
        }
        let refused = self.crop_picture(assets::Place::Icon, path, wake).err();
        self.sheet.error = refused.unwrap_or_default().into();
        true
    }
    /// The server's icon, just replaced, shown before it is read again.
    pub(crate) fn sheet_icon(&mut self, url: String) {
        if let Some(c) = &mut self.sheet.context {
            c.menu.server.icon_url = Some(url.clone());
        }
        self.server_icon(self.shell.server, Some(url));
    }
    pub(crate) fn sheet_close_requested(&mut self) {
        if self.sheet.confirm.take().is_some() || self.close_sheet_menu() {
            return;
        }
        if self.sheet.scope.creates() {
            return self.close_unless_making();
        }
        if self.sheet.scope == Scope::NewServer {
            // A server being made keeps the dialog, as on the web.
            if !self.creating() {
                self.close_server_settings();
            }
            return;
        }
        if self.sheet.scope == Scope::Discover {
            // A join under way keeps the dialog, as on the web.
            if !self.sheet.waiting(Wait::Join) {
                self.close_server_settings();
            }
            return;
        }
        if self.sheet.bots.open.is_some() {
            self.sheet.bots.open = None;
            self.sheet.bots.done = None;
            return;
        }
        if self.sheet.sound.is_some() {
            if !self.sheet.waiting(Wait::Save) {
                self.leave_sound();
            }
            return;
        }
        if self.sheet.role.is_some() && self.sheet.pane == Pane::Roles {
            self.guarded(|c| {
                c.sheet.role = None;
                c.sheet.form = Form::default();
                c.sheet.error.clear();
            });
            return;
        }
        self.guarded(Self::close_server_settings)
    }
    /// Cancels a create dialog, unless what it makes is on its way: the
    /// dialog then waits for the answer, as the web's does.
    pub(super) fn close_unless_making(&mut self) {
        if !self.sheet.busy() {
            self.close_server_settings();
        }
    }
    fn save_sheet(&mut self) {
        if self.sheet.busy() {
            return;
        }
        let f = &self.sheet.form;
        let request = match (self.sheet.pane, &self.sheet.role) {
            (Pane::Overview, _) => {
                if f.value(0).is_empty() {
                    self.sheet.error =
                        tr!("Wpisz nazwę.", "Enter a name.", "Namen eingeben.").into();
                    return;
                }
                Request::Server(f.value(0).into(), f.value(1).into())
            }
            (Pane::Roles, Some(id)) => {
                if f.value(0).is_empty() {
                    self.sheet.error =
                        tr!("Wpisz nazwę.", "Enter a name.", "Namen eingeben.").into();
                    return;
                }
                Request::Role(
                    Some(id.clone()),
                    f.value(0).into(),
                    f.color.clone(),
                    f.perms.clone(),
                )
            }
            (Pane::Room | Pane::Access, _) => match self.scope_request() {
                Ok(request) => request,
                Err(e) => {
                    self.sheet.error = e.into();
                    return;
                }
            },
            _ => return,
        };
        self.sheet.blocked = false;
        self.sheet_send(Wait::Save, Op::Admin(request));
        self.sheet.refusal = match (&self.sheet.scope, self.sheet.pane) {
            (Scope::Server, Pane::Overview) => Some(web!("settings.serverSaveFailed")),
            (Scope::Channel(_), Pane::Room) => Some(web!("channel.settingsSaveFailed")),
            (Scope::Section(_), Pane::Room) => Some(web!("section.saveFailed")),
            _ => None,
        };
    }
    fn sheet_ask(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        button: impl Into<String>,
        act: Act,
    ) {
        self.sheet.confirm = Some(Confirm {
            title: title.into(),
            detail: detail.into(),
            button: button.into(),
            act,
            typed: None,
            field: Draft::default(),
        });
    }
}
fn wait_first() -> &'static str {
    tr!(
        "Poczekaj na zakończenie poprzedniej zmiany.",
        "Wait for the previous change to finish.",
        "Warte, bis die vorige Änderung fertig ist."
    )
}
#[cfg(test)]
impl ChatScene {
    /// What the open sheet is on, its pane, and the kind and section of a
    /// channel being created, for tests outside this module.
    pub(crate) fn sheet_target(&self) -> Option<(Scope, Pane, &'static str, Option<String>)> {
        let s = &self.sheet;
        s.open
            .then(|| (s.scope.clone(), s.pane, s.kind, s.place.clone()))
    }
}
