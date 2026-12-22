//! What each pane shows, as blocks the frame lays out, and what its controls do.
use super::*;
use crate::chat_ops::person::Moderation;
use crate::controls::{self, Look};
use stellarr_client::voice::board::Request as Board;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Public(bool),
    PickIcon,
    RemoveIcon(String),
    Upload(Image, PathBuf),
    Transfer,
    /// The transfer card's pick: who the server goes to.
    HandOver(Option<String>),
    /// Asks again for a list that did not come.
    Reread,
    CreateHook,
    RenameHook(String),
    SaveRename,
    CancelRename,
    RotateHook(String),
    DeleteHook(String),
    CopyHook,
    CloseIssued,
    BotOpen(String),
    BotBack,
    BotRoom(String),
    BotInstall,
    BotChannels,
    BotAcceptVersion,
    BotAcceptOperator,
    BotUninstall,
    /// Opens a page of whoever wrote or runs a bot.
    Visit(String),
    NewChannel(&'static str),
    EditChannel(String),
    NewSection,
    EditSection(String),
    /// Opens a role, or what it is allowed on a channel or in a section.
    Role(String),
    NewRole,
    Color(&'static str),
    /// Opens the card for a role's colour other than those offered.
    OwnColor,
    Permission(&'static str),
    DeleteRole(String),
    /// Opens the roles a member can be given.
    RoleMenu(String),
    /// Opens what else can be done to a member.
    MemberMenu(String),
    Assign(String, String),
    Kick(String, String),
    Ban(String, String),
    CreateInvite,
    /// Opens the guide on letting friends reach the instance.
    OpenAccess,
    Copy(String),
    Revoke(String),
    Unban(String, String),
    UploadEmoji,
    SaveEmoji,
    /// Closes the editor of an emoji being added.
    CancelEmoji,
    DeleteEmoji(Emoji),
    Older,
    /// Opens a line of the audit log to what changed, or closes it.
    OpenEntry(String),
    ClearFilters,
    Rules(bool, bool),
    RemoveSound(String, String),
    AddSound,
    EditSound(String),
    /// Plays a saved sound's clip, or stops it while it plays.
    PlaySound(String),
    /// Plays the edited stretch, or stops it while it plays.
    PreviewDraft,
    SoundGlyph,
    SaveSound,
    CloseSound,
    JoinServer(String),
    JoinInvite,
    /// Sends the server's link to a friend.
    SendInvite(String),
    /// The create dialog's Discord import.
    ImportDiscord,
    /// Whether the new server gets a voice channel.
    StarterVoice,
    /// Whether the new server is listed publicly.
    Access(bool),
    /// The new server's default: mentions only, or every message.
    Mentions(bool),
    JoinSound,
    RetryDirectory,
    CloseDialog,
    DeleteServer,
    DeleteChannel(String),
    DeleteSection(String),
    /// Opens the options of a picked value, such as slow mode.
    Pick(usize),
    Mute(bool),
    /// A permission's exception: inherit, allow or deny.
    Grant(&'static str, u8),
    /// Puts the open role's exceptions back as they are saved.
    DropGrants,
    SaveGrants,
    /// Switches the new channel between text and voice.
    Kind,
    /// Moves the new channel to a section, or out of sections for a kind.
    Move(Option<String>, &'static str),
    ServerRoles,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone {
    Primary,
    Plain,
    Danger,
    /// Bare until pointed at.
    Quiet,
    /// `.inv-send`: the accent's soft pill, faded while it cannot be used.
    Soft(bool),
    /// `.inv-send.sent`: done, a tick and the faint label on no ground.
    Sent,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Button {
    pub label: String,
    pub act: Act,
    pub tone: Tone,
    /// A button that does nothing now, such as one waiting for a link.
    pub off: bool,
    /// The web's `size="sm"`, which a pane's buttons are.
    pub small: bool,
    /// An icon before the label and its size, or alone without one.
    pub icon: Option<(&'static str, u32)>,
    /// Its name for a reader when its label is not enough.
    pub said: String,
}
impl Button {
    pub fn off(self, off: bool) -> Self {
        Self { off, ..self }
    }
    pub fn icon(self, name: &'static str, size: u32) -> Self {
        Self {
            icon: Some((name, size)),
            ..self
        }
    }
    pub fn said(self, said: String) -> Self {
        Self { said, ..self }
    }
    /// At its full height, as in a dialog's foot.
    pub fn full(self) -> Self {
        Self {
            small: false,
            ..self
        }
    }
    /// The shared control it is, unless it is `.inv-send`.
    pub fn control(&self) -> controls::Button<'_> {
        let look = match self.tone {
            Tone::Primary => Look::Primary,
            Tone::Danger => Look::Danger,
            Tone::Quiet => Look::Quiet,
            Tone::Plain | Tone::Soft(_) | Tone::Sent => Look::Plain,
        };
        controls::Button {
            small: self.small,
            icon: self.icon,
            ..controls::Button::new(look, &self.label)
        }
    }
}
pub(super) fn button(label: impl Into<String>, act: Act, tone: Tone) -> Button {
    Button {
        label: label.into(),
        act,
        tone,
        off: false,
        small: true,
        icon: None,
        said: String::new(),
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Mark {
    None,
    Avatar(String),
    /// A person's face with the web's status dot: their id and presence.
    Person(String, String),
    Icon(&'static str),
    /// A server by its name and picture: the picture once it has loaded,
    /// the initials of its name until then or without one.
    Server(String, Option<String>),
}
pub(super) enum Control {
    Input(usize, &'static str),
    /// A field that cannot be typed in now.
    Locked(usize),
    Area(usize, &'static str),
    Switch(bool, Option<Act>),
    Buttons(Vec<Button>),
    /// A picked value shown as a field that opens its options.
    Choice(usize, String),
    /// One choice of a group: picked or not, and what picks it.
    Radio(bool, Act),
}
pub(super) enum Block {
    /// A heading over a lifted group; the rows after it sit in the group.
    Section(String),
    /// One whose heading starts with an icon in a colour.
    Marked(&'static str, Color, String),
    /// One with a button at the end of its heading.
    Headed(String, Button),
    Row(String, String, Control),
    Item {
        mark: Mark,
        title: String,
        detail: String,
        tag: Option<String>,
        buttons: Vec<Button>,
    },
    /// Buttons above the groups, aligned to the end of the column.
    Head(Vec<Button>),
    Back(String),
    Search,
    Note(String),
    Alert(String),
    /// The rail slice of the create dialogs: the server's name, a caption
    /// with the "+" that moves the new row there, an existing row, the new
    /// channel's row and the new section's caption.
    Server(String),
    Caption(String, Option<Act>),
    Rail(bool, String),
    Fresh(bool),
    FreshCaption,
    /// The channel or section where it lives, following the draft.
    Preview(Box<super::preview::Preview>),
    /// A block the channels pane sorts: rows get a handle and every one
    /// is a place to drop on.
    Sorted(super::sorting::Sort, Box<Block>),
    /// Ends a card without a heading over the next one.
    Break,
    /// A page's own heading, outside the cards.
    Title(String),
    /// The last row of a card: a muted note with buttons at its end.
    Foot(String, Vec<Button>),
    /// One of the web's stickers, over a page's title.
    Sticker(&'static str),
    /// A row of a card that lays itself out.
    Own(Box<dyn super::piece::Piece>),
    /// One that stands between the cards.
    Loose(Box<dyn super::piece::Piece>),
}
/// A role's colour as the server keeps it, free text that the web hands to
/// the browser: `#rrggbb`, `#rgb`, or `oklch(l c h)` as a new server's own
/// roles have it.
pub(super) fn tint(value: &str) -> Option<Color> {
    let value = value.trim();
    if let Some(v) = value.strip_prefix('#') {
        let n = u32::from_str_radix(v, 16).ok()?;
        let part = |at: u32| match v.len() {
            6 => Some((n >> (8 * at)) as u8),
            3 => Some((n >> (4 * at)) as u8 % 16 * 17),
            _ => None,
        };
        return Some(rgb(part(2)?, part(1)?, part(0)?));
    }
    let parts = value.strip_prefix("oklch(")?.strip_suffix(')')?;
    let mut parts = parts.split_whitespace().map(str::parse::<f32>);
    let mut part = || parts.next()?.ok().filter(|n| n.is_finite());
    let (l, c, hue) = (part()?, part()?, part()?);
    let hue = hue.rem_euclid(360.).round() as u32;
    parts
        .next()
        .is_none()
        .then(|| super::super::oklch(l, c, hue))
}
pub(super) fn edit() -> &'static str {
    web!("settings.permission.edit")
}

impl ChatScene {
    pub(super) fn blocks(&self) -> Vec<Block> {
        let s = &self.sheet;
        if s.scope == Scope::Discover {
            return self.discover_blocks();
        }
        if s.scope == Scope::Invite {
            return self.invite_blocks();
        }
        if s.scope == Scope::NewServer {
            return self.making_blocks();
        }
        let mut b = vec![];
        let Some(c) = &s.context else {
            let dialog = s.scope.creates();
            s.unread(if dialog { "" } else { s.pane.label() }, &mut b);
            return b;
        };
        // These say it in their list, once they have it.
        let own = match s.pane {
            Pane::Members | Pane::Invites | Pane::Bans => true,
            Pane::Access => s.role.is_some(),
            _ => false,
        };
        if !own || s.missing(s.pane) {
            s.refused(&mut b);
        }
        match s.pane {
            Pane::Overview => self.overview(c, &mut b),
            Pane::Channels => self.channels_pane(c, &mut b),
            Pane::Emoji => self.emoji_pane(&mut b),
            Pane::Sounds => self.soundboard_pane(&mut b),
            Pane::Members => self.member_rows(c, &mut b),
            Pane::Roles => match s.open_role() {
                Some(role) => self.role_editor(c, role, &mut b),
                None => roles::roles(c, s.busy(), &mut b),
            },
            Pane::Invites => self.invites(&mut b),
            Pane::Bans => self.bans_pane(&mut b),
            Pane::Audit => self.audit_pane(&mut b),
            Pane::Room | Pane::Alerts => self.scope_blocks(c, &mut b),
            Pane::Access => self.exceptions_pane(&mut b),
            Pane::Webhooks => self.webhooks_pane(&mut b),
            Pane::Bots => self.bots_pane(&mut b),
        }
        b
    }
    fn overview(&self, c: &Context, b: &mut Vec<Block>) {
        let server = &c.menu.server;
        b.push(Block::Section(web!("srv.profile").into()));
        b.push(Block::Row(
            web!("srv.name").into(),
            web!("settings.serverNameDetail").into(),
            Control::Input(0, ""),
        ));
        let mut icon = vec![button(
            if server.icon_url.is_some() {
                web!("srv.iconChange")
            } else {
                web!("srv.iconAdd")
            },
            Act::PickIcon,
            Tone::Plain,
        )];
        if let Some(url) = &server.icon_url {
            icon.push(button(
                web!("common.remove"),
                Act::RemoveIcon(url.clone()),
                Tone::Danger,
            ))
        }
        b.push(Block::Row(
            web!("srv.icon").into(),
            web!("srv.iconDetail").into(),
            Control::Buttons(icon),
        ));
        b.push(Block::Row(
            web!("settings.description").into(),
            web!("srv.descriptionDetail").into(),
            Control::Area(1, web!("settings.serverDescriptionPlaceholder")),
        ));
        b.push(Block::Section(web!("srv.visibility").into()));
        b.push(Block::Row(
            web!("settings.publicServer").into(),
            web!("srv.publicDetail").into(),
            Control::Switch(server.is_public, Some(Act::Public(!server.is_public))),
        ));
        if let Some(owner) = c.owner() {
            let me = self.owner();
            b.push(Block::Section(web!("srv.ownership").into()));
            b.push(Block::Item {
                mark: Mark::Avatar(owner.user.id.clone()),
                title: if me {
                    web!("srv.ownerYou").into()
                } else {
                    tr_fmt!(
                        "Właściciel: {}",
                        "Owner: {}",
                        "Eigentümer: {}",
                        owner.user.display_name
                    )
                },
                detail: web!("srv.ownerDetail").into(),
                tag: None,
                buttons: if me {
                    vec![button(
                        web!("srv.transfer.button"),
                        Act::Transfer,
                        Tone::Plain,
                    )]
                } else {
                    vec![]
                },
            });
        }
    }

    pub(super) fn sheet_act(&mut self, act: Act) {
        if self.sheet.scope == Scope::Invite {
            return self.invite_acts(act);
        }
        if self.sheet.scope == Scope::NewServer {
            return self.making_acts(act);
        }
        let busy = self.sheet.busy();
        match act {
            Act::Public(public) if !busy => {
                self.sheet_send(Wait::Write, Op::Admin(Request::Visibility(public)))
            }
            Act::PickIcon => {
                let current = self
                    .sheet
                    .context
                    .as_ref()
                    .and_then(|c| c.menu.server.icon_url.clone());
                self.sheet.picking = Some(Image::Icon(current));
                self.action = Some(Action::BrowseImage);
            }
            Act::UploadEmoji | Act::SaveEmoji if !busy => self.emoji_acts(act),
            Act::CancelEmoji => self.emoji_acts(act),
            Act::RemoveIcon(url) => self.sheet_ask(
                tr!(
                    "Usunąć ikonę serwera?",
                    "Delete server icon?",
                    "Serversymbol löschen?"
                ),
                tr!(
                    "Serwer będzie pokazywany z inicjałami.",
                    "The server will show its initials instead.",
                    "Der Server zeigt dann seine Initialen."
                ),
                tr!("Usuń ikonę", "Delete icon", "Symbol löschen"),
                Act::Upload(Image::Icon(Some(url)), PathBuf::new()),
            ),
            Act::DeleteEmoji(e) => self.sheet_ask(
                tr_fmt!("Usunąć :{}:?", "Delete :{}:?", ":{}: löschen?", e.shortcode),
                tr!(
                    "Wiadomości z tym emoji pokażą jego kod.",
                    "Messages with this emoji will show its code.",
                    "Nachrichten mit diesem Emoji zeigen dann den Code."
                ),
                web!("common.remove"),
                Act::DeleteEmoji(e),
            ),
            Act::DeleteRole(id) => {
                let Some(c) = &self.sheet.context else { return };
                self.sheet_ask(
                    web!("srv.roles.deleteTitle"),
                    roles::after_delete(c, &id),
                    web!("settings.deleteRole"),
                    Act::DeleteRole(id),
                )
            }
            Act::Kick(id, name) => self.sheet_ask(
                tr_fmt!("Wyrzucić {name}?", "Kick {name}?", "{name} entfernen?"),
                tr!(
                    "Ta osoba może wrócić z nowym zaproszeniem.",
                    "They can come back with a new invite.",
                    "Diese Person kann mit einer neuen Einladung zurückkehren."
                ),
                web!("common.kick"),
                Act::Kick(id, name),
            ),
            Act::Ban(id, name) => {
                self.sheet_ask(
                    tr_fmt!("Zbanować {name}?", "Ban {name}?", "{name} sperren?"),
                    tr!(
                        "Ta osoba nie wróci, dopóki ban nie zostanie zdjęty. Powód jest opcjonalny.",
                        "They cannot come back until the ban is lifted. The reason is optional.",
                        "Diese Person kann erst nach Aufhebung der Sperre zurückkehren. Der Grund ist optional."
                    ),
                    web!("common.ban"),
                    Act::Ban(id, name),
                );
                if let Some(q) = &mut self.sheet.confirm {
                    q.typed = Some(String::new());
                }
            }
            Act::Revoke(id) if !busy => {
                self.apply_locally(&Act::Revoke(id.clone()));
                self.sheet_send(Wait::Write, Op::Moderate(Task::Revoke(id)));
                self.sheet.refusal = Some(web!("settings.inviteActionFailed"));
            }
            Act::RemoveSound(id, name) if !self.sounds_busy() => {
                let Some(sound) = self
                    .sheet
                    .board
                    .as_ref()
                    .and_then(|b| b.sounds.iter().find(|s| s.id == id))
                else {
                    return;
                };
                let detail = format!(
                    "{}  {} · {}. {}",
                    sound.glyph,
                    sound.name,
                    sounds::seconds(sound.trim_end_seconds - sound.trim_start_seconds),
                    web!("settings.deleteSoundDescription")
                );
                self.sheet_ask(
                    web!("settings.deleteSoundTitle"),
                    detail,
                    web!("common.remove"),
                    Act::RemoveSound(id, name),
                )
            }
            Act::Unban(id, name) if !busy => {
                self.apply_locally(&Act::Unban(id.clone(), name));
                self.sheet_send(Wait::Write, Op::Moderate(Task::Unban(id)));
                self.sheet.refusal = Some(web!("settings.unbanFailed"));
            }
            Act::MemberMenu(_) => self.open_sheet_menu(act),
            Act::RoleMenu(_) if !busy => self.open_sheet_menu(act),
            Act::Assign(user, role) if !busy => {
                self.apply_locally(&Act::Assign(user.clone(), role.clone()));
                self.sheet_send(Wait::Write, Op::Moderate(Task::Assign(user, role)));
                self.sheet.refusal = Some(web!("settings.memberActionFailed"));
            }
            Act::CreateInvite if !busy => {
                self.sheet_send(Wait::Write, Op::Moderate(Task::CreateInvite));
                self.sheet.refusal = Some(web!("settings.inviteActionFailed"));
            }
            Act::Copy(url) => {
                self.sheet.copied = Some(url.clone());
                self.action = Some(Action::Copy(url));
            }
            Act::Older | Act::OpenEntry(_) | Act::ClearFilters => self.audit_acts(act),
            Act::Rules(everyone, limited) if !busy => self.sheet_send(
                Wait::Write,
                Op::Board(Box::new(Board::Rules(everyone, limited))),
            ),
            Act::Role(id) if self.sheet.pane == Pane::Access => self.open_exceptions(id),
            Act::Role(id) => {
                self.sheet.role = Some(id);
                self.sheet.scroll = 0;
                self.sheet.error.clear();
                self.sheet.saved = false;
                self.sheet.focus = Some(Hit::Back);
                self.load_form();
            }
            Act::NewRole if !busy => self.role_acts(act),
            Act::Color(_) | Act::OwnColor => self.role_acts(act),
            Act::Permission(key) => {
                let perms = &mut self.sheet.form.perms;
                if perms.iter().any(|p| p == key) {
                    perms.retain(|p| p != key)
                } else {
                    perms.push(key.into())
                }
            }
            // The people are read again, so the card offers who is there now.
            Act::Transfer if !busy => {
                let wait = Wait::List(Pane::Overview);
                if !self.sheet.waiting(wait) {
                    self.sheet_send(wait, Op::Admin(Request::Ownership(None)))
                }
            }
            Act::DeleteServer if !busy => {
                let Some(c) = &self.sheet.context else { return };
                self.sheet.confirm = Some(Confirm {
                    title: web!("srv.delete.title").into(),
                    detail: web!("srv.delete.detail").into(),
                    button: web!("srv.delete.button").into(),
                    act: Act::DeleteServer,
                    typed: Some(c.menu.server.name.clone()),
                    field: Draft::default(),
                });
                self.sheet.focus = Some(Hit::Typed);
            }
            Act::Reread => self.reread_sheet(),
            Act::CreateHook
            | Act::RenameHook(_)
            | Act::SaveRename
            | Act::CancelRename
            | Act::CopyHook
            | Act::CloseIssued => self.hook_acts(act),
            Act::RotateHook(_) | Act::DeleteHook(_) if !busy => self.hook_acts(act),
            Act::BotOpen(_)
            | Act::BotBack
            | Act::BotRoom(_)
            | Act::BotInstall
            | Act::BotChannels
            | Act::BotAcceptVersion
            | Act::BotAcceptOperator
            | Act::BotUninstall
            | Act::Visit(_) => self.bot_acts(act),
            Act::AddSound
            | Act::EditSound(_)
            | Act::PlaySound(_)
            | Act::PreviewDraft
            | Act::SoundGlyph
            | Act::SaveSound
            | Act::CloseSound => self.sound_acts(act),
            Act::JoinServer(_) | Act::JoinInvite | Act::RetryDirectory | Act::CloseDialog => {
                self.directory_acts(act)
            }
            Act::NewChannel(kind) => {
                self.open_channel_create(kind, None);
            }
            Act::NewSection => {
                self.open_section_create();
            }
            Act::EditSection(id) => {
                self.open_section_settings(&id);
            }
            Act::EditChannel(id) => {
                self.open_channel_settings(&id);
            }
            Act::DeleteChannel(id) => self.sheet_ask(
                web!("confirm.deleteChannelTitle"),
                web!("confirm.deleteChannelDescription"),
                web!("channel.delete"),
                Act::DeleteChannel(id),
            ),
            Act::DeleteSection(id) => self.ask_section_delete(id),
            Act::Pick(slot) => self.pick(slot),
            Act::Mute(muted) if !busy => self.mute(muted),
            Act::Grant(key, grant) => {
                let f = &mut self.sheet.form;
                f.perms.retain(|p| p != key);
                f.deny.retain(|p| p != key);
                match grant {
                    1 => f.perms.push(key.into()),
                    2 => f.deny.push(key.into()),
                    _ => {}
                }
            }
            Act::DropGrants => self.sheet_activate(Hit::Reset),
            Act::SaveGrants if self.sheet.dirty() => self.save_sheet(),
            // What is being made keeps its kind and place until the answer.
            Act::Kind if !busy => {
                self.sheet.kind = if self.sheet.kind == "voice" {
                    "text"
                } else {
                    "voice"
                };
            }
            Act::Move(section, kind) if !busy => {
                if section.is_none() {
                    self.sheet.kind = kind;
                }
                self.sheet.place = section;
                self.sheet.focus = Some(Hit::Field(0));
            }
            Act::ServerRoles => self.guarded(|c| {
                c.sheet.parent = false;
                c.open_server_settings(Pane::Roles);
            }),
            _ => {}
        }
    }
    /// Sends what a question card confirmed.
    pub(super) fn confirmed(&mut self) {
        let Some(q) = self.sheet.confirm.take() else {
            return;
        };
        let reason = q.field.body.trim().to_owned();
        if !q.ready() {
            self.sheet.confirm = Some(q);
            return;
        }
        if q.act == Act::BotUninstall {
            return self.bot_uninstall();
        }
        self.apply_locally(&q.act);
        let (wait, op) = match q.act {
            Act::Upload(Image::Icon(Some(url)), path) if path.as_os_str().is_empty() => (
                Wait::Write,
                Op::Admin(Request::Assets(Assets::RemoveIcon(url))),
            ),
            Act::Upload(image, path) => (
                Wait::Write,
                Op::Admin(Request::Assets(Assets::Upload(image, path))),
            ),
            Act::DeleteEmoji(e) => (
                Wait::Write,
                Op::Admin(Request::Assets(Assets::DeleteEmoji(e))),
            ),
            Act::DeleteRole(id) => {
                self.sheet.role = None;
                self.sheet.form = Form::default();
                (Wait::Write, Op::Moderate(Task::DeleteRole(id)))
            }
            // The member menu's path, which trims the reason as the web does.
            Act::Kick(id, _) => match self.moderation_op(&id, Moderation::Kick) {
                Some(op) => (Wait::Write, op),
                None => return,
            },
            Act::Ban(id, _) => match self.moderation_op(&id, Moderation::Ban(reason)) {
                Some(op) => (Wait::Write, op),
                None => return,
            },
            Act::RotateHook(id) => match self.hook(&id) {
                Some(hook) => (
                    Wait::Write,
                    Op::Admin(Request::Webhooks(webhooks::Action::Rotate(hook))),
                ),
                None => return,
            },
            Act::DeleteHook(id) => match self.hook(&id) {
                Some(hook) => {
                    if let Some(h) = &mut self.sheet.hooks {
                        h.list.retain(|x| x.id != id)
                    }
                    if self.sheet.issued.as_ref().is_some_and(|i| i.hook.id == id) {
                        self.sheet.issued = None;
                    }
                    (
                        Wait::Write,
                        Op::Admin(Request::Webhooks(webhooks::Action::Delete(hook))),
                    )
                }
                None => return,
            },
            // The card is the confirmation the web asks for, so the phrase
            // the client checks is the change's own.
            Act::DeleteServer => {
                let Some(c) = &self.sheet.context else { return };
                let server = &c.menu.server;
                let change = Handover::Delete(ServerKey {
                    id: server.id.clone(),
                    name: server.name.clone(),
                });
                (Wait::Save, ownership_op(change))
            }
            Act::HandOver(Some(id)) => {
                let Some((key, people)) = &self.sheet.heirs else {
                    return;
                };
                let Some(heir) = people.iter().find(|m| m.user.id == id) else {
                    return;
                };
                (
                    Wait::Save,
                    ownership_op(Handover::Transfer(key.clone(), heir.clone())),
                )
            }
            Act::RemoveSound(id, _) => {
                self.sheet_send(Wait::Write, Op::Board(Box::new(Board::Remove(id))));
                self.sheet.refusal = Some(web!("settings.soundDeleteFailed"));
                return;
            }
            Act::DeleteChannel(id) => (Wait::Write, Op::Moderate(Task::DeleteChannel(id))),
            Act::DeleteSection(id) => {
                let Some(section) = self
                    .sheet
                    .context
                    .as_ref()
                    .and_then(|c| c.menu.sections.iter().find(|s| s.id == id).cloned())
                else {
                    return;
                };
                (
                    Wait::Write,
                    Op::Admin(Request::Access(Access::Delete(section))),
                )
            }
            _ => return,
        };
        self.sheet_send(wait, op)
    }
    /// Shows a confirmed removal or change before the server answers. An
    /// error reloads the sheet, which puts back what the server kept.
    fn apply_locally(&mut self, act: &Act) {
        let s = &mut self.sheet;
        match act {
            Act::Kick(id, _) | Act::Ban(id, _) => {
                if let Some(c) = &mut s.context {
                    c.members.retain(|m| &m.user.id != id)
                }
            }
            Act::Assign(user, role) => {
                if let Some(m) = s
                    .context
                    .as_mut()
                    .and_then(|c| c.members.iter_mut().find(|m| &m.user.id == user))
                {
                    m.role_id.clone_from(role);
                    m.role_ids = vec![role.clone()];
                }
            }
            Act::DeleteRole(id) => {
                if let Some(c) = &mut s.context {
                    c.roles.retain(|r| &r.id != id)
                }
            }
            Act::Revoke(id) => {
                if let Some(list) = &mut s.invites {
                    list.retain(|i| &i.id != id)
                }
            }
            Act::Unban(id, _) => {
                if let Some(list) = &mut s.bans {
                    list.retain(|b| &b.user_id != id)
                }
            }
            Act::DeleteEmoji(e) => {
                if let Some(list) = &mut s.emoji {
                    list.retain(|x| x.id != e.id)
                }
            }
            Act::RemoveSound(id, _) => {
                if let Some(board) = &mut s.board {
                    Arc::make_mut(board).sounds.retain(|x| &x.id != id)
                }
            }
            _ => {}
        }
    }
    /// Opens the transfer card on the people just read.
    pub(super) fn offer_heirs(&mut self, people: ownership::Directory) {
        // Answers that land after the viewer moved on open nothing.
        if self.sheet.pane != Pane::Overview || self.sheet.confirm.is_some() {
            return;
        }
        if people.people.is_empty() {
            self.sheet.error = tr!(
                "Na serwerze nie ma nikogo, komu można go przekazać.",
                "There is no one on the server to hand it to.",
                "Auf dem Server ist niemand, dem er übergeben werden kann."
            )
            .into();
            return;
        }
        self.sheet.heirs = Some((people.server, people.people));
        self.sheet.confirm = Some(Confirm {
            title: web!("srv.transfer.title").into(),
            detail: web!("srv.transfer.detail").into(),
            button: web!("srv.transfer.confirm").into(),
            act: Act::HandOver(None),
            typed: Some(String::new()),
            field: Draft::default(),
        });
        self.sheet.focus = Some(Hit::Typed);
    }
    /// The open card's options. The transfer card lists the people whose
    /// name matches what is typed, a few at a time, with the pick ticked.
    pub(super) fn card_choices(&self) -> Vec<(String, String)> {
        let s = &self.sheet;
        let Some(Confirm {
            act: Act::HandOver(picked),
            field,
            ..
        }) = &s.confirm
        else {
            return vec![];
        };
        let Some((_, people)) = &s.heirs else {
            return vec![];
        };
        let query = field.body.trim().to_lowercase();
        let role = |id: &str| {
            let c = s.context.as_ref()?;
            let member = c.members.iter().find(|m| m.user.id == id)?;
            c.roles
                .iter()
                .find(|r| r.id == member.role_id)
                .map(|r| r.name.clone())
        };
        people
            .iter()
            .filter(|m| {
                query.is_empty()
                    || m.user.display_name.to_lowercase().contains(&query)
                    || m.user.username.to_lowercase().contains(&query)
            })
            .take(HEIRS_SHOWN)
            .map(|m| {
                let mark = if picked.as_deref() == Some(m.user.id.as_str()) {
                    "✓  "
                } else {
                    ""
                };
                let label = match role(&m.user.id) {
                    Some(role) => format!("{mark}{}  ·  {role}", m.user.display_name),
                    None => format!("{mark}{}", m.user.display_name),
                };
                (label, m.user.id.clone())
            })
            .collect()
    }
}
/// How many people the transfer card lists at once; typing narrows them.
pub(super) const HEIRS_SHOWN: usize = 5;
fn ownership_op(change: Handover) -> Op {
    let phrase = change.phrase();
    let verified = change.verify(&phrase).map(Box::new);
    Op::Admin(Request::Ownership(verified))
}
