//! Channel and section settings and the dialogs that create them, on the
//! same sheet as server settings. The rail, its menus and the channels pane
//! open them through the entry points below.
use super::*;
use panes::{Block, Control};
use stellarr_client::chat_ops::admin::{ChannelChange, Pace, Role, Room, access::Section};

/// The slow mode steps, in seconds; 0 is off.
const SLOW: [u32; 8] = [0, 5, 10, 30, 60, 300, 900, 3600];
/// How many people a call takes; 0 means no limit.
const LIMITS: [u32; 9] = [0, 2, 4, 6, 8, 10, 16, 25, 50];
/// Hours of silence before a channel leaves the rail; 0 means never.
const HIDE: [u32; 5] = [0, 1, 24, 72, 168];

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
/// What a picked value of the room's form can be, with its words.
pub(super) fn steps(slot: usize) -> Vec<(u32, String)> {
    let (steps, label): (&[u32], fn(u32) -> String) = match slot {
        0 => (&SLOW, slow_label),
        1 => (&LIMITS, limit_label),
        _ => (&HIDE, hide_label),
    };
    steps.iter().map(|n| (*n, label(*n))).collect()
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
            (Some(id), Some((_, rules))) => {
                let rule = exceptions::role_rule(rules, id);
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
            self.show_new_row();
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
            self.show_new_row();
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
    /// The side panel's name and caption.
    pub(super) fn sheet_heading(&self) -> (String, &'static str) {
        let c = self.sheet.context.as_deref();
        match &self.sheet.scope {
            Scope::Channel(id) => {
                let name = |r: &Room| {
                    let sign = if r.kind == "voice" { "" } else { "#" };
                    format!("{sign}{}", r.name)
                };
                let room = c.and_then(|c| room(c, id));
                (
                    room.map_or_else(String::new, name),
                    web!("channel.settings"),
                )
            }
            Scope::Section(id) => (
                c.and_then(|c| section(c, id))
                    .map_or_else(String::new, |s| s.name.clone()),
                web!("section.settings"),
            ),
            _ => (
                self.live
                    .as_ref()
                    .map_or_else(String::new, |l| l.server.clone()),
                web!("server.settings"),
            ),
        }
    }
    /// The title over the open pane and what it says.
    pub(super) fn bar_words(&self) -> (&'static str, &'static str) {
        let s = &self.sheet;
        let voice = matches!(&s.scope, Scope::Channel(id)
            if s.context.as_deref().and_then(|c| room(c, id)).is_some_and(|r| r.kind == "voice"));
        match (&s.scope, s.pane) {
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
    /// What the server makes of a new channel's name, once that is something
    /// else, or how to name one.
    pub(super) fn channel_hint(&self) -> String {
        let s = &self.sheet;
        let typed = s.form.value(0);
        let made = slug(typed);
        if made.is_empty() || made == typed {
            return web!("channel.placeHow").into();
        }
        let mark = if s.kind == "voice" { "" } else { "#" };
        tr_fmt!(
            "Powstanie {mark}{made}",
            "Will create {mark}{made}",
            "Wird erstellt: {mark}{made}"
        )
    }

    pub(super) fn scope_blocks(&self, c: &Context, b: &mut Vec<Block>) {
        let s = &self.sheet;
        match (&s.scope, s.pane) {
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
                        Control::Area(1, web!("channel.topicPlaceholder")),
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
                s.refused(b);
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
                s.refused(b);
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
            _ => {}
        }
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
                (Some(target), Some(role)) => Request::Access(Access::Save(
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
        let lost = matches!(&s.role, Some(id) if !roles.iter().any(|r| &r.id == id));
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
