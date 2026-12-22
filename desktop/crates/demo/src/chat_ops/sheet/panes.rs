//! What each pane shows, as blocks the frame lays out, and what its controls do.
use super::*;
use crate::controls::{self, Look};
use stellarr_client::voice::board::Request as Board;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Public(bool),
    PickIcon,
    Transfer,
    /// Who the server goes to, once picked.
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
    /// One that says how much of its most is typed.
    Counted(usize, &'static str, usize),
    /// The server's picture, and what a press on it does.
    Picture(Act),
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
    /// One with how many there are after its heading.
    Counted(String, String),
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
            // These say it under what was refused.
            Pane::Overview | Pane::Room => !s.scope.dialog(),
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
                self.sheet_send(Wait::Write, Op::Admin(Request::Visibility(public)));
                self.sheet.refusal = Some(web!("srv.visibilityFailed"));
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
            Act::DeleteEmoji(_)
            | Act::DeleteRole(_)
            | Act::Kick(..)
            | Act::Ban(..)
            | Act::DeleteChannel(_)
            | Act::DeleteSection(_) => self.ask_in_sheet(act),
            Act::RemoveSound(..) if !self.sounds_busy() => self.ask_in_sheet(act),
            Act::RotateHook(_) | Act::DeleteHook(_) | Act::BotUninstall | Act::DeleteServer
                if !busy =>
            {
                self.ask_in_sheet(act)
            }
            Act::Transfer if !busy && !self.heirs().is_empty() => {
                self.ask_in_sheet(Act::HandOver(None))
            }
            Act::Revoke(id) if !busy => {
                self.apply_locally(&Act::Revoke(id.clone()));
                self.sheet_send(Wait::Write, Op::Moderate(Task::Revoke(id)));
                self.sheet.refusal = Some(web!("settings.inviteActionFailed"));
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
            Act::Reread => self.reread_sheet(),
            Act::CreateHook
            | Act::RenameHook(_)
            | Act::SaveRename
            | Act::CancelRename
            | Act::CopyHook
            | Act::CloseIssued => self.hook_acts(act),
            Act::BotOpen(_)
            | Act::BotBack
            | Act::BotRoom(_)
            | Act::BotInstall
            | Act::BotChannels
            | Act::BotAcceptVersion
            | Act::BotAcceptOperator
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
}
