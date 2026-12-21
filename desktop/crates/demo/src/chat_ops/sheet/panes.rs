//! What each pane shows, as blocks the frame lays out, and what its controls do.
use super::*;
use crate::chat_ops::person::Moderation;
use stellarr_client::chat_ops::admin::bots;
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
    Webhooks,
    CreateHook,
    RenameHook(String),
    SaveRename,
    CancelRename,
    RotateHook(String),
    DeleteHook(String),
    CopyHook,
    CloseIssued,
    Bots,
    NewChannel(&'static str),
    EditChannel(String),
    NewSection,
    EditSection(String),
    Order,
    Role(Option<String>),
    Color(&'static str),
    Permission(&'static str),
    DeleteRole(String),
    Assign(String, String),
    Kick(String, String),
    Ban(String, String),
    CreateInvite,
    Copy(String),
    Revoke(String),
    Friends(String),
    Unban(String, String),
    UploadEmoji,
    DeleteEmoji(Emoji),
    Older,
    Rules(bool, bool),
    RemoveSound(String, String),
    Sounds,
    DeleteServer,
    DeleteChannel(String),
    DeleteSection(String),
    /// Opens the options of a picked value, such as slow mode.
    Pick(usize),
    /// The picked value's slot while its options are open.
    Number(usize),
    Mute(bool),
    /// A permission's exception: inherit, allow or deny.
    Grant(&'static str, u8),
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
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Button {
    pub label: String,
    pub act: Act,
    pub tone: Tone,
}
pub(super) fn button(label: impl Into<String>, act: Act, tone: Tone) -> Button {
    Button {
        label: label.into(),
        act,
        tone,
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Mark {
    None,
    Avatar(String),
    Color(Color),
    Icon(&'static str),
    Emoji(String),
}
pub(super) enum Control {
    Input(usize, &'static str),
    Area(usize, &'static str),
    Switch(bool, Option<Act>),
    Buttons(Vec<Button>),
    Swatches(Vec<(Color, Act, bool)>),
    Value(String),
    /// A picked value shown as a field that opens its options.
    Choice(usize, String),
    /// Inherit, allow or deny for one permission.
    Tri(&'static str, u8),
}
pub(super) enum Block {
    /// A heading over a lifted group; the rows after it sit in the group.
    Section(String),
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
}
pub(super) const SWATCHES: [&str; 9] = [
    "#8b7cf6", "#9146ff", "#e93d82", "#e5484d", "#f76b15", "#1db954", "#12a594", "#1a9fff",
    "#58a6ff",
];
pub(super) fn hex(value: &str) -> Option<Color> {
    let v = value.strip_prefix('#')?;
    let n = u32::from_str_radix(v, 16).ok().filter(|_| v.len() == 6)?;
    Some(rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}
/// The web's permission groups, in its order.
fn groups() -> [(&'static str, &'static [&'static str]); 7] {
    [
        (
            web!("srv.roles.groupServer"),
            &["manageServer", "manageChannels", "viewChannel"],
        ),
        (
            web!("srv.roles.groupPeople"),
            &["manageRoles", "manageMembers", "createInvite"],
        ),
        (
            web!("srv.roles.groupModeration"),
            &[
                "manageMessages",
                "moderateMembers",
                "manageBans",
                "viewAuditLog",
            ],
        ),
        (
            web!("srv.roles.groupText"),
            &[
                "sendMessages",
                "attachFiles",
                "addReactions",
                "mentionEveryone",
            ],
        ),
        (web!("srv.roles.groupVoice"), &["connect"]),
        (
            web!("srv.roles.groupEvents"),
            &["createEvents", "manageEvents"],
        ),
        (web!("srv.roles.groupAdvanced"), &["administrator"]),
    ]
}
pub(super) fn permission(key: &str) -> (&'static str, &'static str) {
    match key {
        "manageServer" => (
            web!("settings.permission.manageServer"),
            web!("srv.perm.manageServer"),
        ),
        "manageChannels" => (
            web!("settings.permission.manageChannels"),
            web!("srv.perm.manageChannels"),
        ),
        "viewChannel" => (
            web!("settings.permission.viewChannel"),
            web!("srv.perm.viewChannel"),
        ),
        "manageRoles" => (
            web!("settings.permission.manageRoles"),
            web!("srv.perm.manageRoles"),
        ),
        "manageMembers" => (
            web!("settings.permission.manageMembers"),
            web!("srv.perm.manageMembers"),
        ),
        "createInvite" => (
            web!("settings.permission.createInvite"),
            web!("srv.perm.createInvite"),
        ),
        "manageMessages" => (
            web!("settings.permission.manageMessages"),
            web!("srv.perm.manageMessages"),
        ),
        "moderateMembers" => (
            web!("settings.permission.moderateMembers"),
            web!("srv.perm.moderateMembers"),
        ),
        "manageBans" => (
            web!("settings.permission.manageBans"),
            web!("srv.perm.manageBans"),
        ),
        "viewAuditLog" => (
            web!("settings.permission.viewAuditLog"),
            web!("srv.perm.viewAuditLog"),
        ),
        "sendMessages" => (
            web!("settings.permission.sendMessages"),
            web!("srv.perm.sendMessages"),
        ),
        "attachFiles" => (
            web!("settings.permission.attachFiles"),
            web!("srv.perm.attachFiles"),
        ),
        "addReactions" => (
            web!("settings.permission.addReactions"),
            web!("srv.perm.addReactions"),
        ),
        "mentionEveryone" => (
            web!("settings.permission.mentionEveryone"),
            web!("srv.perm.mentionEveryone"),
        ),
        "connect" => (
            web!("settings.permission.connect"),
            web!("srv.perm.connect"),
        ),
        "createEvents" => (
            web!("settings.permission.createEvents"),
            web!("srv.perm.createEvents"),
        ),
        "manageEvents" => (
            web!("settings.permission.manageEvents"),
            web!("srv.perm.manageEvents"),
        ),
        _ => (
            web!("settings.permission.administrator"),
            web!("srv.perm.administrator"),
        ),
    }
}
fn date(at: &str) -> &str {
    at.get(..10).unwrap_or(at)
}
pub(super) fn loading() -> Block {
    Block::Note(web!("common.loading").into())
}
pub(super) fn edit() -> &'static str {
    web!("settings.permission.edit")
}

impl ChatScene {
    pub(super) fn blocks(&self) -> Vec<Block> {
        let s = &self.sheet;
        let Some(c) = &s.context else {
            return vec![loading()];
        };
        let mut b = vec![];
        if !s.error.is_empty() {
            b.push(Block::Alert(s.error.clone()));
        }
        match s.pane {
            Pane::Overview => self.overview(c, &mut b),
            Pane::Channels => channels(c, &mut b),
            Pane::Emoji => self.emoji_pane(&mut b),
            Pane::Sounds => self.sounds(&mut b),
            Pane::Members => self.member_rows(c, &mut b),
            Pane::Roles => match &s.role {
                Some(id) => self.role_editor(c, id.as_deref(), &mut b),
                None => roles(c, &mut b),
            },
            Pane::Invites => self.invites(&mut b),
            Pane::Bans => match &s.bans {
                None => b.push(loading()),
                Some(list) => {
                    b.push(Block::Section(web!("srv.bans.title").into()));
                    if list.is_empty() {
                        b.push(Block::Note(web!("srv.bans.empty").into()))
                    }
                    for ban in list {
                        b.push(Block::Item {
                            mark: Mark::Avatar(ban.user_id.clone()),
                            title: ban.display_name.clone(),
                            detail: ban.reason.clone(),
                            tag: None,
                            buttons: vec![button(
                                web!("srv.bans.unban"),
                                Act::Unban(ban.user_id.clone(), ban.display_name.clone()),
                                Tone::Plain,
                            )],
                        })
                    }
                }
            },
            Pane::Audit => match &s.audit {
                None => b.push(loading()),
                Some(rows) => {
                    b.push(Block::Section(web!("srv.nav.audit").into()));
                    if rows.is_empty() {
                        b.push(Block::Note(web!("srv.audit.empty").into()))
                    }
                    for row in rows {
                        let who = row.actor.as_ref().map_or("", |a| a.display_name.as_str());
                        b.push(Block::Item {
                            mark: Mark::Icon("clipboard"),
                            title: row.summary.clone(),
                            detail: if who.is_empty() {
                                row.at.replace('T', " ").chars().take(16).collect()
                            } else {
                                format!(
                                    "{who} · {}",
                                    row.at
                                        .replace('T', " ")
                                        .chars()
                                        .take(16)
                                        .collect::<String>()
                                )
                            },
                            tag: None,
                            buttons: vec![],
                        })
                    }
                    if s.audit_more {
                        b.push(Block::Head(vec![button(
                            web!("srv.audit.older"),
                            Act::Older,
                            Tone::Plain,
                        )]))
                    }
                }
            },
            Pane::Room | Pane::Alerts | Pane::Access => self.scope_blocks(c, &mut b),
            Pane::Webhooks => self.webhooks_pane(&mut b),
            Pane::Bots => {
                b.push(Block::Section(web!("srv.nav.bots").into()));
                b.push(Block::Row(
                    tr!("Boty serwera", "Server bots", "Server-Bots").into(),
                    tr!(
                        "Instaluj boty z katalogu instancji, zmieniaj ich kanały i przyjmuj nowe wersje.",
                        "Install bots from the instance catalogue, change their channels and accept new versions.",
                        "Bots aus dem Katalog der Instanz installieren, Kanäle ändern und neue Versionen annehmen."
                    )
                    .into(),
                    Control::Buttons(vec![button(edit(), Act::Bots, Tone::Plain)]),
                ));
            }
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
    fn webhooks_pane(&self, b: &mut Vec<Block>) {
        let s = &self.sheet;
        let Some(h) = &s.hooks else {
            if s.waiting(Wait::List(Pane::Webhooks)) {
                b.push(Block::Section(web!("srv.webhooks.title").into()));
                b.push(Block::Note(web!("srv.webhooks.loading").into()));
            } else {
                b.push(Block::Alert(web!("srv.webhooks.loadFailed").into()));
                b.push(Block::Head(vec![button(
                    web!("common.retry"),
                    Act::Webhooks,
                    Tone::Plain,
                )]));
            }
            return;
        };
        let channel = |id: &str| {
            h.rooms.iter().find(|r| r.id == id).map_or_else(
                || format!("#{}", web!("srv.webhooks.channelUnknown")),
                |r| format!("#{}", r.name),
            )
        };
        if !h.enabled {
            b.push(Block::Note(web!("srv.webhooks.off").into()));
        }
        if let Some(i) = &s.issued {
            let name = &i.hook.name;
            b.push(Block::Section(if i.rotated {
                tr_fmt!(
                    "Nowy adres webhooka {name}",
                    "New URL for {name}",
                    "Neue URL für {name}"
                )
            } else {
                tr_fmt!(
                    "Webhook {name} jest gotowy",
                    "{name} is ready",
                    "{name} ist bereit"
                )
            }));
            b.push(Block::Row(
                web!("srv.webhooks.issued.url").into(),
                String::new(),
                Control::Value(masked(i.secret.reveal())),
            ));
            let room = channel(&i.hook.channel_id);
            b.push(Block::Note(tr_fmt!(
                "Ten adres pokazujemy tylko raz i nie pokażemy go ponownie, więc skopiuj go teraz. Każdy, kto go ma, może pisać na kanale {room} jako {name}.",
                "This is the only time the URL is shown: it will not be shown again, so copy it now. Anyone who has it can post to {room} as {name}.",
                "Die URL wird nur dieses eine Mal gezeigt, kopiere sie jetzt. Wer sie hat, kann in {room} als {name} posten."
            )));
            b.push(Block::Head(vec![
                button(
                    if i.copied {
                        web!("invite.copied")
                    } else {
                        web!("srv.webhooks.issued.copy")
                    },
                    Act::CopyHook,
                    Tone::Plain,
                ),
                button(web!("common.close"), Act::CloseIssued, Tone::Plain),
            ]));
        }
        b.push(Block::Section(format!(
            "{} · {}",
            web!("srv.webhooks.title"),
            tr_fmt!("{} z {}", "{} of {}", "{} von {}", h.list.len(), h.limit)
        )));
        if h.list.is_empty() {
            b.push(Block::Note(web!("srv.webhooks.empty").into()));
        }
        for hook in &h.list {
            if s.renaming.as_deref() == Some(hook.id.as_str()) {
                b.push(Block::Row(
                    hook.name.clone(),
                    tr_fmt!(
                        "Nowa nazwa dla: {}",
                        "New name for {}",
                        "Neuer Name für {}",
                        hook.name
                    ),
                    Control::Input(LOOSE + 1, ""),
                ));
                b.push(Block::Row(
                    String::new(),
                    String::new(),
                    Control::Buttons(vec![
                        button(web!("common.cancel"), Act::CancelRename, Tone::Plain),
                        button(web!("common.save"), Act::SaveRename, Tone::Primary),
                    ]),
                ));
                continue;
            }
            let room = channel(&hook.channel_id);
            let made = date(&hook.created_at);
            b.push(Block::Item {
                mark: Mark::Icon("plug"),
                title: hook.name.clone(),
                detail: match &hook.rotated_at {
                    None => tr_fmt!(
                        "{room} · utworzony {made}",
                        "{room} · made {made}",
                        "{room} · erstellt {made}"
                    ),
                    Some(at) => {
                        let at = date(at);
                        tr_fmt!(
                            "{room} · utworzony {made} · adres wymieniony {at}",
                            "{room} · made {made} · URL replaced {at}",
                            "{room} · erstellt {made} · URL ersetzt {at}"
                        )
                    }
                },
                tag: None,
                buttons: vec![
                    button(
                        web!("srv.webhooks.rename"),
                        Act::RenameHook(hook.id.clone()),
                        Tone::Plain,
                    ),
                    button(
                        web!("srv.webhooks.rotate"),
                        Act::RotateHook(hook.id.clone()),
                        Tone::Plain,
                    ),
                    button(
                        web!("common.remove"),
                        Act::DeleteHook(hook.id.clone()),
                        Tone::Danger,
                    ),
                ],
            });
        }
        b.push(Block::Note(web!("srv.webhooks.note").into()));
        b.push(Block::Section(web!("srv.webhooks.new").into()));
        let full = h.list.len() >= h.limit;
        if full {
            b.push(Block::Note(tr_fmt!(
                "Ten serwer osiągnął limit {} webhooków. Usuń jeden, aby utworzyć kolejny.",
                "This server has reached its limit of {} webhooks. Delete one to make another.",
                "Dieser Server hat sein Limit von {} Webhooks erreicht. Lösche einen, um einen neuen zu erstellen.",
                h.limit
            )));
        }
        if h.rooms.is_empty() {
            b.push(Block::Note(web!("srv.webhooks.noChannels").into()));
        }
        if !h.enabled || full || h.rooms.is_empty() {
            return;
        }
        b.push(Block::Row(
            web!("srv.webhooks.name").into(),
            tr_fmt!(
                "Widoczna jako autor wysyłanych wiadomości. Do {} bajtów.",
                "Shown as the author of what it posts. Up to {} bytes.",
                "Wird als Absender angezeigt. Bis zu {} Bytes.",
                HOOK_NAME_BYTES
            ),
            Control::Input(LOOSE, ""),
        ));
        b.push(Block::Row(
            web!("srv.webhooks.channel").into(),
            String::new(),
            Control::Choice(
                HOOK_ROOM,
                h.rooms
                    .get(s.hook_room)
                    .map_or_else(String::new, |r| format!("#{}", r.name)),
            ),
        ));
        b.push(Block::Head(vec![button(
            web!("srv.webhooks.create"),
            Act::CreateHook,
            Tone::Primary,
        )]));
    }
    /// The webhook name the server takes: 1 to 64 bytes, no control
    /// characters.
    fn hook_name(&self, slot: usize) -> Option<String> {
        let name = self.sheet.loose.get(slot)?.body.trim();
        (!name.is_empty() && name.len() <= HOOK_NAME_BYTES && !name.chars().any(char::is_control))
            .then(|| name.to_owned())
    }
    fn hook(&self, id: &str) -> Option<webhooks::Hook> {
        let h = self.sheet.hooks.as_ref()?;
        h.list.iter().find(|x| x.id == id).cloned()
    }
    fn hook_acts(&mut self, act: Act) {
        let busy = self.sheet.busy();
        let name_error = || {
            tr_fmt!(
                "Podaj nazwę do {} bajtów, bez znaków sterujących.",
                "Give it a name of at most {} bytes, without control characters.",
                "Gib einen Namen mit höchstens {} Bytes ohne Steuerzeichen an.",
                HOOK_NAME_BYTES
            )
        };
        match act {
            Act::Webhooks => self.refresh_hooks(),
            Act::CreateHook if !busy => {
                let Some(h) = &self.sheet.hooks else { return };
                let Some(room) = h.rooms.get(self.sheet.hook_room).map(|r| r.id.clone()) else {
                    self.sheet.error = web!("srv.webhooks.err.channel").into();
                    return;
                };
                let Some(name) = self.hook_name(0) else {
                    self.sheet.error = name_error();
                    self.sheet.focus = Some(Hit::Field(LOOSE));
                    return;
                };
                self.sheet.issued = None;
                self.sheet_send(
                    Wait::Write,
                    Op::Admin(Request::Webhooks(webhooks::Action::Create(room, name))),
                );
            }
            Act::RenameHook(id) => {
                let Some(hook) = self.hook(&id) else { return };
                let s = &mut self.sheet;
                s.loose.resize_with(2, Draft::default);
                s.loose[1] = Draft::default();
                s.loose[1].insert(&hook.name);
                s.renaming = Some(id);
                s.focus = Some(Hit::Field(LOOSE + 1));
            }
            Act::CancelRename => {
                self.sheet.renaming = None;
                self.sheet.focus = None;
            }
            Act::SaveRename if !busy => {
                let Some(hook) = self.sheet.renaming.clone().and_then(|id| self.hook(&id)) else {
                    return;
                };
                let Some(name) = self.hook_name(1) else {
                    self.sheet.error = name_error();
                    return;
                };
                if name == hook.name {
                    self.sheet.renaming = None;
                    return;
                }
                self.sheet_send(
                    Wait::Write,
                    Op::Admin(Request::Webhooks(webhooks::Action::Rename(hook, name))),
                );
            }
            Act::RotateHook(id) => {
                let Some(hook) = self.hook(&id) else { return };
                self.sheet_ask(
                    web!("srv.webhooks.rotate.title"),
                    format!(
                        "{} · {}",
                        hook.name,
                        web!("srv.webhooks.rotate.description")
                    ),
                    web!("srv.webhooks.rotate.confirm"),
                    Act::RotateHook(id),
                );
            }
            Act::DeleteHook(id) => {
                let Some(hook) = self.hook(&id) else { return };
                self.sheet_ask(
                    web!("srv.webhooks.delete.title"),
                    format!(
                        "{} · {}",
                        hook.name,
                        web!("srv.webhooks.delete.description")
                    ),
                    web!("common.remove"),
                    Act::DeleteHook(id),
                );
            }
            // The address leaves only by an explicit copy, and not while the
            // screen is shared.
            Act::CopyHook => {
                let sharing = self
                    .voice
                    .as_ref()
                    .is_some_and(|v| v.source() == Some(stellarr_client::voice::Source::Screen));
                let Some(i) = &mut self.sheet.issued else {
                    return;
                };
                if sharing {
                    self.sheet.error = tr!(
                        "Zakończ udostępnianie ekranu, aby skopiować adres.",
                        "Stop sharing your screen to copy the URL.",
                        "Beende die Bildschirmfreigabe, um die URL zu kopieren."
                    )
                    .into();
                    return;
                }
                i.copied = true;
                self.action = Some(Action::Copy(i.secret.reveal().to_owned()));
            }
            Act::CloseIssued => self.sheet.issued = None,
            _ => {}
        }
    }
    fn emoji_pane(&self, b: &mut Vec<Block>) {
        let Some(list) = &self.sheet.emoji else {
            return b.push(loading());
        };
        b.push(Block::Section(tr_fmt!(
            "Emoji · {}",
            "Emoji · {}",
            "Emoji · {}",
            list.len()
        )));
        b.push(Block::Row(
            tr!("Kod emoji", "Emoji code", "Emoji-Code").into(),
            web!("srv.emoji.note").into(),
            Control::Input(0, ":party_frog:"),
        ));
        b.push(Block::Row(
            String::new(),
            String::new(),
            Control::Buttons(vec![button(
                web!("srv.emoji.upload"),
                Act::UploadEmoji,
                Tone::Primary,
            )]),
        ));
        if list.is_empty() {
            b.push(Block::Note(web!("srv.emoji.empty").into()))
        }
        for e in list {
            b.push(Block::Item {
                mark: Mark::Emoji(e.shortcode.clone()),
                title: format!(":{}:", e.shortcode),
                detail: String::new(),
                tag: None,
                buttons: vec![button(
                    web!("common.remove"),
                    Act::DeleteEmoji(e.clone()),
                    Tone::Danger,
                )],
            })
        }
    }
    fn sounds(&self, b: &mut Vec<Block>) {
        let Some(board) = &self.sheet.board else {
            return b.push(loading());
        };
        let rules = &board.settings;
        b.push(Block::Section(web!("srv.sounds.playback").into()));
        b.push(Block::Row(
            tr!(
                "Każdy może odtwarzać",
                "Everyone can play",
                "Alle dürfen abspielen"
            )
            .into(),
            tr!(
                "Wyłączone: odtwarzać mogą tylko osoby zarządzające serwerem.",
                "Off: only people who manage the server can play.",
                "Aus: Nur Personen, die den Server verwalten, können abspielen."
            )
            .into(),
            Control::Switch(
                rules.everyone_can_play,
                Some(Act::Rules(!rules.everyone_can_play, rules.rate_limited)),
            ),
        ));
        b.push(Block::Row(
            web!("srv.sounds.rateLimit").into(),
            web!("srv.sounds.rateLimitDetail").into(),
            Control::Switch(
                rules.rate_limited,
                Some(Act::Rules(rules.everyone_can_play, !rules.rate_limited)),
            ),
        ));
        b.push(Block::Section(tr_fmt!(
            "{} · {}",
            "{} · {}",
            "{} · {}",
            web!("srv.sounds.title"),
            board.sounds.len()
        )));
        if board.sounds.is_empty() {
            b.push(Block::Note(web!("srv.sounds.empty").into()))
        }
        for sound in &board.sounds {
            b.push(Block::Item {
                mark: Mark::None,
                title: format!("{}  {}", sound.glyph, sound.name),
                detail: format!("{:.1} s", sound.trim_end_seconds - sound.trim_start_seconds),
                tag: None,
                buttons: vec![button(
                    web!("common.remove"),
                    Act::RemoveSound(sound.id.clone(), sound.name.clone()),
                    Tone::Danger,
                )],
            })
        }
        b.push(Block::Note(web!("srv.sounds.note").into()));
        b.push(Block::Head(vec![button(
            tr!(
                "Dodaj lub przytnij dźwięki",
                "Add or trim sounds",
                "Klänge hinzufügen oder kürzen"
            ),
            Act::Sounds,
            Tone::Plain,
        )]));
    }
    fn member_rows(&self, c: &Context, b: &mut Vec<Block>) {
        let query = self.sheet.query.body.trim().to_lowercase();
        let owner = c.roles.iter().find(|r| r.is_owner).map(|r| r.id.as_str());
        b.push(Block::Search);
        let shown: Vec<_> = c
            .members
            .iter()
            .filter(|m| query.is_empty() || m.user.display_name.to_lowercase().contains(&query))
            .collect();
        b.push(Block::Section(tr_fmt!(
            "{} · {}",
            "{} · {}",
            "{} · {}",
            web!("srv.nav.members"),
            c.members.len()
        )));
        if shown.is_empty() {
            b.push(Block::Note(web!("srv.members.none").into()));
        }
        for m in shown {
            let me = m.user.id == self.shell.me_id;
            let held_by_owner = owner.is_some_and(|o| o == m.role_id);
            let role = c.roles.iter().find(|r| r.id == m.role_id);
            let mut buttons = vec![];
            if !me && !held_by_owner {
                if self.can("manageMembers") {
                    buttons.push(button(
                        role.map_or("—", |r| r.name.as_str()),
                        Act::Assign(m.user.id.clone(), m.role_id.clone()),
                        Tone::Plain,
                    ))
                }
                if self.can("moderateMembers") {
                    buttons.push(button(
                        web!("common.kick"),
                        Act::Kick(m.user.id.clone(), m.user.display_name.clone()),
                        Tone::Plain,
                    ))
                }
                if self.can("manageBans") {
                    buttons.push(button(
                        web!("common.ban"),
                        Act::Ban(m.user.id.clone(), m.user.display_name.clone()),
                        Tone::Danger,
                    ))
                }
            }
            b.push(Block::Item {
                mark: Mark::Avatar(m.user.id.clone()),
                title: m.user.display_name.clone(),
                detail: if buttons.is_empty() || !self.can("manageMembers") {
                    let role = role.map_or("", |r| r.name.as_str());
                    if m.joined_at.is_empty() {
                        role.into()
                    } else {
                        format!("{role} · {}", date(&m.joined_at))
                    }
                } else if m.joined_at.is_empty() {
                    String::new()
                } else {
                    date(&m.joined_at).into()
                },
                tag: me.then(|| web!("srv.members.you").into()),
                buttons,
            });
        }
    }
    fn role_editor(&self, c: &Context, id: Option<&str>, b: &mut Vec<Block>) {
        let role = id.and_then(|id| c.roles.iter().find(|r| r.id == id));
        let locked = role.is_some_and(|r| r.is_owner);
        b.push(Block::Back(web!("srv.roles.back").into()));
        if locked {
            b.push(Block::Note(web!("srv.roles.ownerLock").into()))
        } else if role.is_some_and(|r| r.is_system) {
            b.push(Block::Note(web!("srv.roles.defaultLock").into()))
        }
        let f = &self.sheet.form;
        b.push(Block::Section(if f.value(0).is_empty() {
            web!("settings.newRole").into()
        } else {
            f.value(0).into()
        }));
        b.push(Block::Row(
            web!("srv.name").into(),
            web!("srv.roles.nameDetail").into(),
            if locked {
                Control::Value(f.value(0).into())
            } else {
                Control::Input(0, "")
            },
        ));
        let mut swatches: Vec<_> = SWATCHES
            .iter()
            .map(|h| {
                (
                    hex(h).unwrap_or(BRAND),
                    Act::Color(h),
                    h.eq_ignore_ascii_case(&f.color),
                )
            })
            .collect();
        if !SWATCHES.iter().any(|h| h.eq_ignore_ascii_case(&f.color))
            && let Some(own) = hex(&f.color)
        {
            swatches.push((own, Act::Color(""), true))
        }
        b.push(Block::Row(
            web!("srv.roles.color").into(),
            web!("srv.roles.colorDetail").into(),
            if locked {
                Control::Value(f.color.clone())
            } else {
                Control::Swatches(swatches)
            },
        ));
        if let Some(r) = role {
            let holders = c
                .members
                .iter()
                .filter(|m| m.role_id == r.id || m.role_ids.contains(&r.id))
                .count();
            b.push(Block::Row(
                web!("srv.roles.people").into(),
                web!("srv.roles.giveInMembers").into(),
                Control::Value(if holders == 0 {
                    web!("srv.roles.nobody").into()
                } else {
                    language::counted(
                        holders as u32,
                        ["osoba", "osoby", "osób"],
                        ["person", "people"],
                        ["Person", "Personen"],
                    )
                }),
            ));
        }
        b.push(Block::Section(web!("srv.roles.permissions").into()));
        for (caption, keys) in groups() {
            b.push(Block::Row(
                caption.into(),
                String::new(),
                Control::Value(String::new()),
            ));
            for key in keys {
                let (label, detail) = permission(key);
                b.push(Block::Row(
                    label.into(),
                    detail.into(),
                    Control::Switch(
                        locked || f.perms.iter().any(|p| p == key),
                        (!locked).then_some(Act::Permission(key)),
                    ),
                ))
            }
        }
        if let Some(r) = role.filter(|r| !r.is_owner && !r.is_system) {
            b.push(Block::Section(web!("srv.roles.deleteSection").into()));
            b.push(Block::Item {
                mark: Mark::None,
                title: web!("srv.roles.deleteRow").into(),
                detail: String::new(),
                tag: None,
                buttons: vec![button(
                    web!("common.remove"),
                    Act::DeleteRole(r.id.clone()),
                    Tone::Danger,
                )],
            })
        }
    }
    fn invites(&self, b: &mut Vec<Block>) {
        let Some(list) = &self.sheet.invites else {
            return b.push(loading());
        };
        b.push(Block::Head(vec![button(
            web!("settings.newInvite"),
            Act::CreateInvite,
            Tone::Primary,
        )]));
        b.push(Block::Section(tr_fmt!(
            "{} · {}",
            "{} · {}",
            "{} · {}",
            web!("srv.invites.title"),
            list.len()
        )));
        if list.is_empty() {
            b.push(Block::Note(web!("srv.invites.empty").into()))
        }
        for invite in list {
            let uses = language::counted(
                invite.uses as u32,
                ["użycie", "użycia", "użyć"],
                ["use", "uses"],
                ["Nutzung", "Nutzungen"],
            );
            b.push(Block::Item {
                mark: Mark::Icon("link"),
                title: invite.url.clone(),
                detail: match &invite.expires_at {
                    Some(at) => format!("{} · {uses} · {}", invite.created_by_name, date(at)),
                    None => format!("{} · {uses}", invite.created_by_name),
                },
                tag: None,
                buttons: vec![
                    button(
                        web!("srv.invites.copy"),
                        Act::Copy(invite.url.clone()),
                        Tone::Plain,
                    ),
                    button(
                        web!("common.inviteFriends"),
                        Act::Friends(invite.id.clone()),
                        Tone::Plain,
                    ),
                    button(
                        web!("settings.revoke"),
                        Act::Revoke(invite.id.clone()),
                        Tone::Danger,
                    ),
                ],
            })
        }
        b.push(Block::Note(web!("srv.invites.note").into()));
    }

    pub(super) fn sheet_act(&mut self, act: Act) {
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
            Act::UploadEmoji => match assets::shortcode(self.sheet.form.value(0)) {
                Ok(code) => {
                    self.sheet.picking = Some(Image::Emoji(code));
                    self.action = Some(Action::BrowseImage);
                }
                Err(e) => self.sheet.error = language::worker_message(e).into(),
            },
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
                let holders = self
                    .sheet
                    .context
                    .as_ref()
                    .map_or(0, |c| c.members.iter().filter(|m| m.role_id == id).count());
                self.sheet_ask(
                    web!("srv.roles.deleteTitle"),
                    if holders == 0 {
                        web!("srv.roles.deleteNobody").to_owned()
                    } else {
                        tr_fmt!(
                            "Osoby z tą rolą ({holders}) dostaną rolę domyślną.",
                            "People with this role ({holders}) get the default role.",
                            "Personen mit dieser Rolle ({holders}) erhalten die Standardrolle."
                        )
                    },
                    web!("common.remove"),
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
            Act::Revoke(id) => self.sheet_ask(
                tr!("Unieważnić link?", "Revoke this link?", "Link widerrufen?"),
                tr!(
                    "Nikt już przez niego nie dołączy.",
                    "Nobody can join through it any more.",
                    "Niemand kann mehr darüber beitreten."
                ),
                web!("settings.revoke"),
                Act::Revoke(id),
            ),
            Act::RemoveSound(id, name) => self.sheet_ask(
                tr_fmt!("Usunąć {name}?", "Delete {name}?", "{name} löschen?"),
                tr!(
                    "Dźwięk zniknie z soundboardu na każdym kanale.",
                    "The sound leaves the soundboard in every channel.",
                    "Der Klang verschwindet aus dem Soundboard in jedem Kanal."
                ),
                web!("common.remove"),
                Act::RemoveSound(id, name),
            ),
            Act::Unban(id, name) if !busy => {
                self.apply_locally(&Act::Unban(id.clone(), name));
                self.sheet_send(Wait::Write, Op::Moderate(Task::Unban(id)))
            }
            Act::Assign(user, current) => self.role_menu(user, current),
            Act::CreateInvite if !busy => {
                self.sheet_send(Wait::Write, Op::Moderate(Task::CreateInvite))
            }
            Act::Copy(url) => self.action = Some(Action::Copy(url)),
            Act::Friends(id) if !busy => {
                self.sheet_send(Wait::Write, Op::Moderate(Task::InviteFriends(id)))
            }
            Act::Older if !busy => {
                let before = self
                    .sheet
                    .audit
                    .as_ref()
                    .and_then(|r| r.last())
                    .map(|e| e.at.clone());
                self.sheet_send(
                    Wait::Write,
                    Op::Admin(Request::Access(Access::Audit(before))),
                )
            }
            Act::Rules(everyone, limited) if !busy => self.sheet_send(
                Wait::Write,
                Op::Board(Box::new(Board::Rules(everyone, limited))),
            ),
            Act::Role(id) => {
                self.sheet.role = Some(id);
                self.sheet.scroll = 0;
                self.sheet.error.clear();
                self.sheet.saved = false;
                self.load_form();
            }
            Act::Color(h) => {
                if !h.is_empty() {
                    self.sheet.form.color = h.into()
                }
            }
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
            Act::Webhooks
            | Act::CreateHook
            | Act::RenameHook(_)
            | Act::SaveRename
            | Act::CancelRename
            | Act::CopyHook
            | Act::CloseIssued => self.hook_acts(act),
            Act::RotateHook(_) | Act::DeleteHook(_) if !busy => self.hook_acts(act),
            Act::Bots => self.hand_off(Request::Bots(bots::Action::List)),
            Act::Order => self.hand_off(Request::Order(None)),
            Act::Sounds => {
                self.sheet.stale = true;
                self.sound_menu(false)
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
            Act::Kind => {
                self.sheet.kind = if self.sheet.kind == "voice" {
                    "text"
                } else {
                    "voice"
                };
            }
            Act::Move(section, kind) => {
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
        self.sheet.choices.clear();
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
            Act::Revoke(id) => (Wait::Write, Op::Moderate(Task::Revoke(id))),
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
            Act::Assign(user, role) => (Wait::Write, Op::Moderate(Task::Assign(user, role))),
            Act::RemoveSound(id, _) => (Wait::Write, Op::Board(Box::new(Board::Remove(id)))),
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
    /// The member's role, picked from the server's roles below the owner.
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
        self.sheet.choices.clear();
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
            return s.choices.clone();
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
    fn role_menu(&mut self, user: String, current: String) {
        let Some(c) = &self.sheet.context else { return };
        let name = c
            .members
            .iter()
            .find(|m| m.user.id == user)
            .map_or_else(String::new, |m| m.user.display_name.clone());
        let options: Vec<_> = c
            .roles
            .iter()
            .filter(|r| !r.is_owner && r.id != current)
            .map(|r| (r.name.clone(), r.id.clone()))
            .collect();
        self.sheet.confirm = Some(Confirm {
            title: tr_fmt!("Rola: {name}", "Role: {name}", "Rolle: {name}"),
            detail: tr!(
                "Nowa rola zastąpi obecny wybór ról tej osoby.",
                "The new role replaces this person's role selection.",
                "Die neue Rolle ersetzt die Rollenauswahl dieser Person."
            )
            .into(),
            button: String::new(),
            act: Act::Assign(user, String::new()),
            typed: None,
            field: Draft::default(),
        });
        self.sheet.choices = options;
    }
}
/// How many people the transfer card lists at once; typing narrows them.
pub(super) const HEIRS_SHOWN: usize = 5;
/// The longest webhook name the server takes, in bytes.
const HOOK_NAME_BYTES: usize = 64;
/// The picked-value slot of a new webhook's channel.
pub(super) const HOOK_ROOM: usize = 10;
/// The issued address with its secret part hidden: it is copied, not shown,
/// so it stays out of screenshots and the accessibility tree.
fn masked(url: &str) -> String {
    let keep = url.rfind('/').map_or(0, |i| i + 1);
    format!("{}{}", &url[..keep], "•".repeat(12))
}
fn ownership_op(change: Handover) -> Op {
    let phrase = change.phrase();
    let verified = change.verify(&phrase).map(Box::new);
    Op::Admin(Request::Ownership(verified))
}
fn channels(c: &Context, b: &mut Vec<Block>) {
    b.push(Block::Head(vec![
        button(
            web!("srv.channels.newSection"),
            Act::NewSection,
            Tone::Plain,
        ),
        button(
            web!("srv.channels.newChannel"),
            Act::NewChannel("text"),
            Tone::Primary,
        ),
    ]));
    let item = |r: &stellarr_client::chat_ops::admin::Room| Block::Item {
        mark: Mark::Icon(if r.kind == "voice" {
            "speaker"
        } else {
            "hash2"
        }),
        title: r.name.clone(),
        detail: r.topic.clone(),
        tag: None,
        buttons: vec![button(edit(), Act::EditChannel(r.id.clone()), Tone::Plain)],
    };
    let loose: Vec<_> = c
        .menu
        .channels
        .iter()
        .filter(|r| r.section_id.is_none())
        .collect();
    if !loose.is_empty() {
        b.push(Block::Section(web!("srv.channels.loose").into()));
        b.extend(loose.into_iter().map(item));
    }
    for section in &c.menu.sections {
        b.push(Block::Section(section.name.clone()));
        b.push(Block::Item {
            mark: Mark::Icon("folder"),
            title: section.name.clone(),
            detail: web!("server.sectionsDetail").into(),
            tag: None,
            buttons: vec![button(
                edit(),
                Act::EditSection(section.id.clone()),
                Tone::Plain,
            )],
        });
        let rooms: Vec<_> = c
            .menu
            .channels
            .iter()
            .filter(|r| r.section_id.as_deref() == Some(section.id.as_str()))
            .collect();
        if rooms.is_empty() {
            b.push(Block::Note(web!("srv.channels.sectionEmpty").into()))
        }
        b.extend(rooms.into_iter().map(item));
    }
    b.push(Block::Head(vec![button(
        tr!(
            "Kolejność i sekcje kanałów",
            "Channel order and sections",
            "Kanalreihenfolge und Bereiche"
        ),
        Act::Order,
        Tone::Plain,
    )]));
}
fn roles(c: &Context, b: &mut Vec<Block>) {
    let count = |id: &str| {
        c.members
            .iter()
            .filter(|m| m.role_id == id || m.role_ids.iter().any(|r| r == id))
            .count() as u32
    };
    let row = |r: &stellarr_client::chat_ops::admin::Role, detail: String| Block::Item {
        mark: Mark::Color(hex(&r.color).unwrap_or(BRAND)),
        title: r.name.clone(),
        detail,
        tag: None,
        buttons: vec![button(edit(), Act::Role(Some(r.id.clone())), Tone::Plain)],
    };
    let people = |n| {
        language::counted(
            n,
            ["osoba", "osoby", "osób"],
            ["person", "people"],
            ["Person", "Personen"],
        )
    };
    if let Some(fallback) = c.roles.iter().find(|r| r.is_system && !r.is_owner) {
        b.push(Block::Section(web!("srv.roles.default").into()));
        b.push(row(fallback, web!("srv.roles.defaultDetail").into()));
    }
    b.push(Block::Section(web!("server.roles").into()));
    for r in c.roles.iter().filter(|r| !r.is_system || r.is_owner) {
        b.push(row(
            r,
            if r.is_owner {
                web!("srv.roles.summaryOwner").into()
            } else {
                people(count(&r.id))
            },
        ));
    }
    b.push(Block::Note(web!("srv.roles.note").into()));
    b.push(Block::Head(vec![button(
        web!("settings.newRole"),
        Act::Role(None),
        Tone::Primary,
    )]));
}
