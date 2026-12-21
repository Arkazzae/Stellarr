//! Channel and section settings and the dialogs that create them, on the
//! same sheet as server settings. The rail, its menus and the channels pane
//! open them through the entry points below.
use super::*;
use panes::{Block, Control, Mark, Tone, button, edit, hex};
use roles::permission;
use stellarr_client::chat_ops::admin::{ChannelChange, Pace, Role, Room, access::Section};

/// The slow mode steps, in seconds; 0 is off.
const SLOW: [u32; 8] = [0, 5, 10, 30, 60, 300, 900, 3600];
/// How many people a call takes; 0 means no limit.
const LIMITS: [u32; 9] = [0, 2, 4, 6, 8, 10, 16, 25, 50];
/// Hours of silence before a channel leaves the rail; 0 means never.
const HIDE: [u32; 5] = [0, 1, 24, 72, 168];
/// What a channel or section can allow or deny, in the web's order. Server
/// wide powers have no exceptions.
pub(super) const OVERRIDABLE: [&str; 15] = [
    "viewChannel",
    "manageServer",
    "manageChannels",
    "manageRoles",
    "manageMembers",
    "manageMessages",
    "moderateMembers",
    "manageBans",
    "viewAuditLog",
    "sendMessages",
    "attachFiles",
    "addReactions",
    "mentionEveryone",
    "connect",
    "createInvite",
];

/// A rail group of the create dialog: caption, section, kind outside
/// sections, and its rows as voice flags and names.
type Group = (String, Option<String>, &'static str, Vec<(bool, String)>);

fn slow_label(n: u32) -> String {
    match n {
        0 => web!("channel.slowMode.off"),
        5 => web!("channel.slowMode.5"),
        10 => web!("channel.slowMode.10"),
        30 => web!("channel.slowMode.30"),
        60 => web!("channel.slowMode.60"),
        300 => web!("channel.slowMode.300"),
        900 => web!("channel.slowMode.900"),
        3600 => web!("channel.slowMode.3600"),
        n => return format!("{n} s"),
    }
    .into()
}
fn limit_label(n: u32) -> String {
    if n == 0 {
        web!("channel.unlimited").into()
    } else {
        tr_fmt!("{n} osób", "{n} people", "{n} Personen")
    }
}
fn hide_label(n: u32) -> String {
    match n {
        0 => web!("channel.hideAfter.0"),
        1 => web!("channel.hideAfter.1"),
        24 => web!("channel.hideAfter.24"),
        72 => web!("channel.hideAfter.72"),
        168 => web!("channel.hideAfter.168"),
        n => return format!("{n} h"),
    }
    .into()
}
/// One option of a picked value: whether it is the one chosen, its words and
/// what is picked with it.
pub(super) struct Picked {
    pub on: bool,
    pub label: String,
    pub value: String,
}
/// A typed channel name as the rail spells it, as the web makes it.
pub(super) fn slug(typed: &str) -> String {
    let mut out = String::new();
    for c in typed.trim().to_lowercase().chars() {
        let c = if c.is_whitespace() { '-' } else { c };
        let kept = c.is_ascii_lowercase() || c.is_ascii_digit() || "ąćęłńóśźż-".contains(c);
        if kept && !(c == '-' && out.ends_with('-')) {
            out.push(c);
        }
    }
    out
}
fn summary(rule: Option<&Rule>) -> String {
    let (allow, deny) = rule.map_or((0, 0), |r| (r.allow.len(), r.deny.len()));
    let mut parts = vec![];
    if allow > 0 {
        parts.push(tr_fmt!(
            "+{allow} zezwoleń",
            "+{allow} allowed",
            "+{allow} erlaubt"
        ));
    }
    if deny > 0 {
        parts.push(tr_fmt!(
            "−{deny} odmów",
            "−{deny} denied",
            "−{deny} verweigert"
        ));
    }
    if parts.is_empty() {
        web!("settings.permission.inheritsAll").into()
    } else {
        parts.join(" · ")
    }
}
fn role_rule<'a>(rules: &'a [Rule], id: &str) -> Option<&'a Rule> {
    rules
        .iter()
        .find(|r| matches!(&r.subject, Subject::Role { role_id } if role_id == id))
}
fn room<'a>(c: &'a Context, id: &str) -> Option<&'a Room> {
    c.menu.channels.iter().find(|r| r.id == id)
}
fn section<'a>(c: &'a Context, id: &str) -> Option<&'a Section> {
    c.menu.sections.iter().find(|s| s.id == id)
}

/// The form of the scope's open pane, from what is saved.
pub(super) fn form(s: &Sheet) -> Form {
    let blank = || Form::new(vec![String::new()], vec![], String::new());
    match (&s.scope, s.pane, &s.context) {
        (Scope::NewChannel | Scope::NewSection, ..) => blank(),
        (Scope::Channel(id), Pane::Room, Some(c)) => match room(c, id) {
            Some(r) => {
                let pace = c.paces.iter().find(|p| &p.id == id);
                Form::new(vec![r.name.clone(), r.topic.clone()], vec![], String::new()).with(
                    vec![
                        pace.map_or(0, |p| p.slow_mode_seconds),
                        r.user_limit as u32,
                        pace.map_or(0, |p| p.hide_after_inactivity_hours),
                    ],
                    vec![],
                )
            }
            None => Form::default(),
        },
        (Scope::Section(id), Pane::Room, Some(c)) => match section(c, id) {
            Some(x) => Form::new(vec![x.name.clone()], vec![], String::new()),
            None => Form::default(),
        },
        (_, Pane::Access, _) => match (&s.role, &s.rules) {
            (Some(Some(id)), Some((_, rules))) => {
                let rule = role_rule(rules, id);
                Form::new(
                    vec![],
                    rule.map_or_else(Vec::new, |r| r.allow.clone()),
                    String::new(),
                )
                .with(vec![], rule.map_or_else(Vec::new, |r| r.deny.clone()))
            }
            _ => Form::default(),
        },
        _ => Form::default(),
    }
}
/// What to say when the channel or section the sheet is open on is gone.
pub(super) fn gone(s: &Sheet) -> Option<&'static str> {
    let c = s.context.as_ref()?;
    match &s.scope {
        Scope::Channel(id) if room(c, id).is_none() => Some(tr!(
            "Ten kanał został usunięty.",
            "This channel was deleted.",
            "Dieser Kanal wurde gelöscht."
        )),
        Scope::Section(id) if section(c, id).is_none() => Some(tr!(
            "Ta sekcja została usunięta.",
            "This section was deleted.",
            "Dieser Bereich wurde gelöscht."
        )),
        _ => None,
    }
}

impl ChatScene {
    /// A channel's panes: its overview and role exceptions for someone who
    /// manages channels, and the viewer's own mute for a text channel.
    pub(super) fn channel_panes(&self, id: &str) -> Vec<Pane> {
        let voice = match &self.sheet.context {
            Some(c) => match room(c, id) {
                Some(r) => r.kind == "voice",
                None => return vec![],
            },
            // Before the first read, voice channels are the ones the call
            // controller knows.
            None => self
                .voice
                .as_ref()
                .is_some_and(|v| v.rooms.iter().any(|r| r.id == id)),
        };
        match (self.can("manageChannels"), voice) {
            (true, false) => vec![Pane::Room, Pane::Alerts, Pane::Access],
            (true, true) => vec![Pane::Room, Pane::Access],
            (false, false) => vec![Pane::Alerts],
            (false, true) => vec![],
        }
    }
    fn open_on(&mut self, scope: Scope, pane: Pane) -> bool {
        if self.live.is_none() || !valid_key(&scope) {
            return false;
        }
        let saved = std::mem::replace(&mut self.sheet.scope, scope.clone());
        let offered = self.offered();
        self.sheet.scope = saved;
        if offered.is_empty() {
            return false;
        }
        if self.sheet.open && self.sheet.dirty() {
            self.sheet.blocked = true;
            self.sheet.nudges += 1;
            return true;
        }
        let pane = if offered.contains(&pane) {
            pane
        } else {
            offered[0]
        };
        self.open_scope(scope, pane)
    }
    /// Channel settings for `id`, on its overview when the viewer manages
    /// channels. False when nothing on it is for the viewer.
    pub(crate) fn open_channel_settings(&mut self, id: &str) -> bool {
        self.open_on(Scope::Channel(id.into()), Pane::Room)
    }
    /// Section settings for `id`, for someone who manages channels.
    pub(crate) fn open_section_settings(&mut self, id: &str) -> bool {
        self.open_on(Scope::Section(id.into()), Pane::Room)
    }
    /// The dialog that names a new channel where it will sit: among the
    /// channels of `kind` outside sections, or in `section`.
    pub(crate) fn open_channel_create(
        &mut self,
        kind: &'static str,
        section: Option<String>,
    ) -> bool {
        if !self.open_on(Scope::NewChannel, Pane::Room) {
            return false;
        }
        if self.sheet.scope == Scope::NewChannel {
            self.sheet.kind = if kind == "voice" { "voice" } else { "text" };
            self.sheet.place = section;
            self.sheet.focus = Some(Hit::Field(0));
        }
        true
    }
    /// The dialog that names a new section under the others.
    pub(crate) fn open_section_create(&mut self) -> bool {
        if !self.open_on(Scope::NewSection, Pane::Room) {
            return false;
        }
        if self.sheet.scope == Scope::NewSection {
            self.sheet.focus = Some(Hit::Field(0));
        }
        true
    }
    /// The deletion at the foot of the navigation, if the viewer may.
    pub(super) fn sheet_delete(&self) -> Option<(&'static str, Act)> {
        match &self.sheet.scope {
            Scope::Server if self.owner() && self.can("manageServer") => {
                Some((web!("srv.delete.button"), Act::DeleteServer))
            }
            Scope::Channel(id) if self.can("manageChannels") => {
                Some((web!("channel.delete"), Act::DeleteChannel(id.clone())))
            }
            Scope::Section(id) if self.can("manageChannels") => {
                Some((web!("section.delete"), Act::DeleteSection(id.clone())))
            }
            _ => None,
        }
    }
    /// The side panel's name, caption and mark.
    pub(super) fn sheet_heading(&self) -> (String, &'static str, Option<&'static str>) {
        let c = self.sheet.context.as_deref();
        match &self.sheet.scope {
            Scope::Channel(id) => {
                let r = c.and_then(|c| room(c, id));
                (
                    r.map_or_else(String::new, |r| r.name.clone()),
                    web!("channel.settings"),
                    Some(if r.is_some_and(|r| r.kind == "voice") {
                        "speaker"
                    } else {
                        "hash2"
                    }),
                )
            }
            Scope::Section(id) => (
                c.and_then(|c| section(c, id))
                    .map_or_else(String::new, |s| s.name.clone()),
                web!("section.settings"),
                Some("folder"),
            ),
            _ => (
                self.live
                    .as_ref()
                    .map_or_else(String::new, |l| l.server.clone()),
                web!("server.settings"),
                None,
            ),
        }
    }
    /// The bar's title and detail.
    pub(super) fn bar_text(&self) -> (String, &'static str) {
        if self.sheet.scope == Scope::Invite {
            return (self.invite_title(), self.invite_detail());
        }
        if self.sheet.scope == Scope::NewServer {
            let (_, label, name) = self.making_steps();
            return (format!("{label} · {name}"), "");
        }
        let (title, detail) = self.bar_words();
        (title.into(), detail)
    }
    fn bar_words(&self) -> (&'static str, &'static str) {
        let s = &self.sheet;
        let voice = matches!(&s.scope, Scope::Channel(id)
            if s.context.as_deref().and_then(|c| room(c, id)).is_some_and(|r| r.kind == "voice"));
        match (&s.scope, s.pane) {
            (Scope::NewChannel, _) => (web!("channel.new"), web!("channel.placeHint")),
            (Scope::Discover, _) => (web!("shell.findServers"), web!("shell.findServersDetail")),
            (Scope::NewSection, _) => (web!("section.newTitle"), web!("section.newDetail")),
            (Scope::Section(_), Pane::Room) => {
                (web!("server.overview"), web!("section.overviewDetail"))
            }
            (Scope::Section(_), Pane::Access) => (
                web!("channel.permissions"),
                web!("section.permissionsDetail"),
            ),
            (_, Pane::Room) if voice => {
                (web!("server.overview"), web!("channel.nameLimitVisibility"))
            }
            (_, pane) => (pane.label(), pane.detail()),
        }
    }
    /// The footer of a create dialog: its hint, Cancel and the action.
    pub(super) fn create_footer(&self) -> (String, &'static str) {
        let s = &self.sheet;
        if s.scope == Scope::NewSection {
            return (web!("section.moveHint").into(), web!("section.new"));
        }
        let typed = s.form.value(0);
        let made = slug(typed);
        let hint = if made.is_empty() || made == typed {
            web!("channel.placeHow").into()
        } else {
            let mark = if s.kind == "voice" { "" } else { "#" };
            tr_fmt!(
                "Powstanie {mark}{made}",
                "Will create {mark}{made}",
                "Wird erstellt: {mark}{made}"
            )
        };
        (hint, web!("channel.create"))
    }

    pub(super) fn scope_blocks(&self, c: &Context, b: &mut Vec<Block>) {
        let s = &self.sheet;
        match (&s.scope, s.pane) {
            (Scope::NewChannel, _) => self.place_channel(c, b),
            (Scope::NewSection, _) => self.place_section(c, b),
            (Scope::Channel(id), Pane::Room) => {
                let Some(r) = room(c, id) else { return };
                let f = &s.form;
                let number = |i: usize| f.numbers.get(i).copied().unwrap_or(0);
                if let Some(p) = self.channel_preview(c, id) {
                    b.push(Block::Preview(Box::new(p)));
                }
                b.push(Block::Section(web!("channel.channel").into()));
                b.push(Block::Row(
                    web!("channel.name").into(),
                    web!("channel.nameDetail").into(),
                    Control::Input(0, ""),
                ));
                if r.kind == "voice" {
                    b.push(Block::Row(
                        web!("channel.personLimit").into(),
                        web!("channel.personLimitDetail").into(),
                        Control::Choice(1, limit_label(number(1))),
                    ));
                } else {
                    b.push(Block::Row(
                        web!("channel.topic").into(),
                        web!("channel.topicDetail").into(),
                        Control::Input(1, web!("channel.topicPlaceholder")),
                    ));
                    b.push(Block::Row(
                        web!("channel.slowMode").into(),
                        web!("channel.slowModeDetail").into(),
                        Control::Choice(0, slow_label(number(0))),
                    ));
                }
                b.push(Block::Row(
                    web!("channel.hideAfterInactivity").into(),
                    web!("channel.hideAfterInactivityDetail").into(),
                    Control::Choice(2, hide_label(number(2))),
                ));
            }
            (Scope::Section(id), Pane::Room) => {
                if let Some(p) = self.section_preview(c, id) {
                    b.push(Block::Preview(Box::new(p)));
                }
                b.push(Block::Section(web!("section.title").into()));
                b.push(Block::Row(
                    web!("section.name").into(),
                    web!("section.nameDetail").into(),
                    Control::Input(0, ""),
                ));
            }
            (_, Pane::Alerts) => {
                let title = web!("channel.notifications");
                let Some(muted) = s.muted else {
                    return s.unread(title, b);
                };
                b.push(Block::Section(title.into()));
                b.push(Block::Row(
                    web!("channel.muteNotifications").into(),
                    web!("channel.muteNotificationsDetail").into(),
                    Control::Switch(muted, Some(Act::Mute(!muted))),
                ));
            }
            (scope, Pane::Access) => {
                let Some((roles, rules)) = &s.rules else {
                    return s.unread(web!("channel.channelPermissions"), b);
                };
                if let Some(Some(id)) = &s.role
                    && let Some(r) = roles.iter().find(|r| &r.id == id)
                {
                    return self.grants(r, b);
                }
                b.push(Block::Note(
                    if matches!(scope, Scope::Section(_)) {
                        web!("section.permissionsDetailText")
                    } else {
                        web!("channel.permissionsDetailText")
                    }
                    .into(),
                ));
                if self.can("manageRoles") {
                    b.push(Block::Head(vec![button(
                        web!("channel.openServerRoles"),
                        Act::ServerRoles,
                        Tone::Plain,
                    )]));
                }
                b.push(Block::Section(web!("channel.channelPermissions").into()));
                if roles.is_empty() {
                    b.push(Block::Note(web!("channel.noRoles").into()));
                }
                for r in roles {
                    b.push(Block::Item {
                        mark: Mark::Color(hex(&r.color).unwrap_or(BRAND)),
                        title: r.name.clone(),
                        detail: summary(role_rule(rules, &r.id)),
                        tag: None,
                        buttons: vec![button(edit(), Act::Role(Some(r.id.clone())), Tone::Plain)],
                    });
                }
            }
            _ => {}
        }
    }
    /// One role's exceptions, inherit, allow or deny for each permission.
    fn grants(&self, role: &Role, b: &mut Vec<Block>) {
        let f = &self.sheet.form;
        b.push(Block::Back(
            tr!("Wszystkie role", "All roles", "Alle Rollen").into(),
        ));
        b.push(Block::Note(web!("settings.permission.legend").into()));
        let name = &role.name;
        b.push(Block::Section(tr_fmt!(
            "Wyjątki dla roli {name}",
            "Exceptions for {name}",
            "Ausnahmen für {name}"
        )));
        for key in OVERRIDABLE {
            let (label, detail) = permission(key);
            let grant = if f.perms.iter().any(|p| p == key) {
                1
            } else if f.deny.iter().any(|p| p == key) {
                2
            } else {
                0
            };
            b.push(Block::Row(
                label.into(),
                detail.into(),
                Control::Tri(key, grant),
            ));
        }
    }
    /// The rail as it is, with the new channel's row where it will sit.
    fn place_channel(&self, c: &Context, b: &mut Vec<Block>) {
        let s = &self.sheet;
        let voice = s.kind == "voice";
        b.push(Block::Server(c.menu.server.name.clone()));
        let rows = |section: Option<&str>, kind: Option<&str>| -> Vec<(bool, String)> {
            let mut v: Vec<_> = c
                .menu
                .channels
                .iter()
                .filter(|r| r.section_id.as_deref() == section)
                .filter(|r| kind.is_none_or(|k| (r.kind == "voice") == (k == "voice")))
                .map(|r| (r.kind == "voice", r.name.clone()))
                .collect();
            // The rail lists a section's text channels before its voice ones.
            v.sort_by_key(|r| r.0);
            v
        };
        let mut groups: Vec<Group> = vec![
            (
                web!("shell.textChannels").into(),
                None,
                "text",
                rows(None, Some("text")),
            ),
            (
                web!("shell.voiceChannels").into(),
                None,
                "voice",
                rows(None, Some("voice")),
            ),
        ];
        for x in &c.menu.sections {
            groups.push((
                x.name.clone(),
                Some(x.id.clone()),
                "",
                rows(Some(&x.id), None),
            ));
        }
        for (caption, section, kind, list) in groups {
            let here = match &s.place {
                Some(id) => section.as_ref() == Some(id),
                None => section.is_none() && kind == s.kind,
            };
            let kind = if kind.is_empty() { s.kind } else { kind };
            b.push(Block::Caption(
                caption,
                (!here).then(|| Act::Move(section.clone(), kind)),
            ));
            let at = if !here {
                usize::MAX
            } else if section.is_some() && !voice {
                list.iter().filter(|r| !r.0).count()
            } else {
                list.len()
            };
            for (i, (v, name)) in list.into_iter().enumerate() {
                if i == at {
                    b.push(Block::Fresh(voice));
                }
                b.push(Block::Rail(v, name));
            }
            if here && !b.iter().any(|x| matches!(x, Block::Fresh(_))) {
                b.push(Block::Fresh(voice));
            }
        }
    }
    /// The rail's groups, each with one channel for context, and the new
    /// section's caption under them.
    fn place_section(&self, c: &Context, b: &mut Vec<Block>) {
        b.push(Block::Server(c.menu.server.name.clone()));
        let first = |section: Option<&str>, kind: Option<&str>| {
            c.menu
                .channels
                .iter()
                .filter(|r| r.section_id.as_deref() == section)
                .find(|r| kind.is_none_or(|k| r.kind == k))
                .map(|r| Block::Rail(r.kind == "voice", r.name.clone()))
        };
        if c.menu.sections.is_empty() {
            for (caption, kind) in [
                (web!("shell.textChannels"), "text"),
                (web!("shell.voiceChannels"), "voice"),
            ] {
                b.push(Block::Caption(caption.into(), None));
                b.extend(first(None, Some(kind)));
            }
        } else {
            for x in &c.menu.sections {
                b.push(Block::Caption(x.name.clone(), None));
                b.extend(first(Some(&x.id), None));
            }
        }
        b.push(Block::FreshCaption);
        b.push(Block::Note(web!("section.emptyYet").into()));
    }

    /// The write the open scope's save bar sends.
    pub(super) fn scope_request(&self) -> Result<Request, &'static str> {
        let s = &self.sheet;
        let f = &s.form;
        let name = f.value(0);
        let number = |i: usize| f.numbers.get(i).copied().unwrap_or(0);
        let missing = tr!("Wpisz nazwę.", "Enter a name.", "Namen eingeben.");
        let c = s.context.as_deref();
        Ok(match (&s.scope, s.pane) {
            (Scope::NewChannel, _) => {
                let name = slug(name);
                if name.is_empty() {
                    return Err(missing);
                }
                Request::Channel(Box::new(ChannelChange {
                    name,
                    kind: s.kind,
                    section: s.place.clone(),
                    ..ChannelChange::default()
                }))
            }
            (Scope::NewSection, _) if name.is_empty() => return Err(missing),
            (Scope::NewSection, _) => Request::Access(Access::Section(None, name.into())),
            (_, Pane::Room) if name.is_empty() => return Err(missing),
            (Scope::Channel(id), Pane::Room) => {
                let r = c.and_then(|c| room(c, id)).ok_or(wait_first())?;
                Request::Channel(Box::new(ChannelChange {
                    id: Some(id.clone()),
                    name: name.into(),
                    kind: if r.kind == "voice" { "voice" } else { "text" },
                    section: None,
                    topic: f.value(1).into(),
                    slow_mode_seconds: number(0),
                    user_limit: number(1),
                    hide_after_inactivity_hours: number(2),
                }))
            }
            (Scope::Section(id), Pane::Room) => {
                Request::Access(Access::Section(Some(id.clone()), name.into()))
            }
            (scope, Pane::Access) => match (scope.target(), &s.role) {
                (Some(target), Some(Some(role))) => Request::Access(Access::Save(
                    target,
                    Rule {
                        subject: Subject::Role {
                            role_id: role.clone(),
                        },
                        allow: f.perms.clone(),
                        deny: f.deny.clone(),
                    },
                )),
                _ => return Err(""),
            },
            _ => return Err(""),
        })
    }
    pub(super) fn channel_saved(&mut self, saved: Room) {
        match &self.sheet.scope {
            Scope::NewChannel => {
                let name = saved.name;
                self.close_server_settings();
                self.notice(&tr_fmt!(
                    "Utworzono kanał {name}.",
                    "Channel {name} created.",
                    "Kanal {name} erstellt."
                ));
            }
            Scope::Channel(id) if *id == saved.id => {
                let s = &mut self.sheet;
                let numbers = s.form.numbers.clone();
                if let Some(c) = &mut s.context {
                    if let Some(p) = c.paces.iter_mut().find(|p| p.id == saved.id) {
                        p.slow_mode_seconds = numbers.first().copied().unwrap_or(0);
                        p.hide_after_inactivity_hours = numbers.get(2).copied().unwrap_or(0);
                    } else {
                        c.paces.push(Pace {
                            id: saved.id.clone(),
                            slow_mode_seconds: numbers.first().copied().unwrap_or(0),
                            hide_after_inactivity_hours: numbers.get(2).copied().unwrap_or(0),
                        });
                    }
                    if let Some(r) = c.menu.channels.iter_mut().find(|r| r.id == saved.id) {
                        *r = saved;
                    }
                }
                s.saved = true;
                self.load_form();
            }
            _ => self.reload_sheet(),
        }
    }
    pub(super) fn section_saved(&mut self, saved: Section) {
        match &self.sheet.scope {
            Scope::NewSection => {
                let name = saved.name;
                self.close_server_settings();
                self.notice(&tr_fmt!(
                    "Utworzono sekcję {name}.",
                    "Section {name} created.",
                    "Bereich {name} erstellt."
                ));
            }
            Scope::Section(id) if *id == saved.id => {
                let s = &mut self.sheet;
                if let Some(x) = s
                    .context
                    .as_mut()
                    .and_then(|c| c.menu.sections.iter_mut().find(|x| x.id == saved.id))
                {
                    *x = saved;
                }
                s.saved = true;
                self.load_form();
            }
            _ => self.reload_sheet(),
        }
    }
    pub(super) fn rules_read(&mut self, target: Target, roles: Vec<Role>, rules: Vec<Rule>) {
        let s = &mut self.sheet;
        if s.scope.target() != Some(target) {
            return;
        }
        let roles: Vec<_> = roles.into_iter().filter(|r| !r.is_owner).collect();
        let lost = matches!(&s.role, Some(Some(id)) if !roles.iter().any(|r| &r.id == id));
        s.rules = Some((roles, rules));
        if lost {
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
    }
    pub(super) fn rule_saved(&mut self, target: Target, subject: Subject) {
        let s = &mut self.sheet;
        if s.scope.target() != Some(target) {
            return self.reload_sheet();
        }
        if let Some((_, rules)) = &mut s.rules {
            rules.retain(|r| r.subject != subject);
            if !s.form.perms.is_empty() || !s.form.deny.is_empty() {
                rules.push(Rule {
                    subject,
                    allow: s.form.perms.clone(),
                    deny: s.form.deny.clone(),
                });
            }
        }
        s.saved = true;
        self.load_form();
    }
    /// The options of a picked value, on a card over the sheet.
    pub(super) fn pick(&mut self, slot: usize) {
        if slot == audit::WHO || slot == audit::WHAT {
            let title = if slot == audit::WHO {
                web!("srv.audit.who")
            } else {
                web!("srv.audit.what")
            };
            let options = self.audit_options(slot);
            return self.offer(slot, title, options);
        }
        if slot == hooks::HOOK_ROOM {
            let Some(h) = &self.sheet.hooks else { return };
            let options = h.rooms.iter().enumerate().map(|(i, r)| Picked {
                on: i == self.sheet.hook_room,
                label: format!("#{}", r.name),
                value: i.to_string(),
            });
            let options = options.collect();
            return self.offer(slot, web!("srv.webhooks.channel"), options);
        }
        let (title, options): (&str, Vec<(String, u32)>) = match slot {
            0 => (
                web!("channel.slowMode"),
                SLOW.iter().map(|n| (slow_label(*n), *n)).collect(),
            ),
            1 => (
                web!("channel.personLimit"),
                LIMITS.iter().map(|n| (limit_label(*n), *n)).collect(),
            ),
            _ => (
                web!("channel.hideAfterInactivity"),
                HIDE.iter().map(|n| (hide_label(*n), *n)).collect(),
            ),
        };
        let current = self.sheet.form.numbers.get(slot).copied();
        let options = options.into_iter().map(|(label, n)| Picked {
            on: Some(n) == current,
            label,
            value: n.to_string(),
        });
        let options = options.collect();
        self.offer(slot, title, options);
    }
    /// Opens the options of a picked value, the chosen one ticked.
    fn offer(&mut self, slot: usize, title: &str, options: Vec<Picked>) {
        self.sheet.confirm = Some(Confirm {
            title: title.into(),
            detail: String::new(),
            button: String::new(),
            act: Act::Number(slot),
            typed: None,
            field: Draft::default(),
        });
        self.sheet.choices = options
            .into_iter()
            .map(|o| {
                let mark = if o.on { "✓  " } else { "" };
                (format!("{mark}{}", o.label), o.value)
            })
            .collect();
    }
    /// Sets a picked value from its card.
    pub(super) fn picked(&mut self, slot: usize, value: &str) {
        if slot == audit::WHO || slot == audit::WHAT {
            return self.audit_picked(slot, value);
        }
        if slot == hooks::HOOK_ROOM {
            if let Ok(i) = value.parse() {
                self.sheet.hook_room = i;
            }
            return;
        }
        if let (Some(n), Some(at)) = (value.parse().ok(), self.sheet.form.numbers.get_mut(slot)) {
            *at = n;
            self.sheet.saved = false;
        }
    }
    /// The viewer's own mute for the open channel; it saves at once.
    pub(super) fn mute(&mut self, muted: bool) {
        let Scope::Channel(id) = &self.sheet.scope else {
            return;
        };
        let op = Op::Admin(Request::Notices(
            Source::Personal,
            Some(Notice::Mute(id.clone(), muted)),
        ));
        self.sheet.muted = Some(muted);
        self.sheet_send(Wait::Write, op);
    }
    /// Only an empty section can be deleted; the API refuses the rest.
    pub(super) fn ask_section_delete(&mut self, id: String) {
        let used = self.sheet.context.as_ref().is_some_and(|c| {
            c.menu
                .channels
                .iter()
                .any(|r| r.section_id.as_deref() == Some(id.as_str()))
        });
        if used {
            self.sheet.error = tr!(
                "Można usunąć tylko pustą sekcję. Najpierw przenieś z niej kanały.",
                "Only an empty section can be deleted. Move its channels out first.",
                "Nur ein leerer Bereich kann gelöscht werden. Verschiebe zuerst seine Kanäle."
            )
            .into();
            return;
        }
        self.sheet_ask(
            web!("confirm.deleteSectionTitle"),
            web!("section.deleteWarning"),
            web!("section.delete"),
            Act::DeleteSection(id),
        );
    }
}
/// IDs the client accepts in a request path.
fn valid_key(scope: &Scope) -> bool {
    match scope {
        Scope::Channel(id) | Scope::Section(id) => {
            !id.is_empty()
                && id.len() <= 128
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        }
        _ => true,
    }
}
