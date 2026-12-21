mod motion;
mod navigation;
mod rows;
mod servers;
use super::*;
use Control::*;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
    Channel(usize),
    ThreadList(usize),
    ThreadRow(usize, usize),
    Group(usize),
    RailSettings(Option<usize>),
    VoiceGroup,
    Server(usize),
    Older,
    Latest,
    Social,
    AccountMenu,
    /// Your own activity's row in the rail's footer: shows its window, or
    /// minimises it while it shows.
    RailActivity,
    /// The cross beside that row, which closes the activity.
    RailActivityClose,
    Menu,
    Attach,
    Admin,
    Welcome(bool),
    Voice(usize),
    Level(usize),
    Occupant(usize, usize),
    Mute,
    Deafen,
    Hangup,
    Media,
    AudioPage,
    Tune(u8, bool),
    Devices,
    InputRoute,
    OutputRoute,
    CameraRoute,
    VideoQuality,
    StopVideo,
    Camera,
    PublishCamera,
    Share,
    ShareTarget,
    ShareAudio,
    ConfirmShare,
    Tile(usize),
    /// The activity's part of the stage, as a keyboard stop.
    Slot,
    /// One of the activity's own controls in the call's bar, or in its
    /// settings and menu over the bar.
    Act(chat_ops::ActivityPart),
    /// Cinema: the activity alone on the stage, nobody under it.
    Cinema,
    Grid,
    Strip,
    Unwatch,
    ScreenFull,
    FullStage,
    PopOut,
    Pip,
    StopCamera,
    StopScreen,
    ShareVolume,
    /// Your own share's preview: hides it from its chip, shows it again
    /// from the note that replaces it.
    SharePreview,
    /// Stops your share from its own tile.
    ShareStop,
    MicToggle,
    SoundToggle,
    Call(Call),
    Gif,
    Emoji,
    Spoiler,
    CodeMode,
    Language,
    Record,
    Format,
    Style(Key),
    More(usize),
    Person(usize),
    PersonMore(usize),
    Roster,
    Close,
    Search,
    History,
    Notifications,
    Directory,
    Launch(u8),
    Manage,
    Invite,
    ChannelCog(usize),
    VoiceCog(usize),
    RailMenu(u8),
    Query,
    Prev,
    Next,
    Cancel,
    Confirm,
    /// **Pokaż** on the bar of scheduled messages over the field.
    ShowScheduled,
    /// A button of a file's chip over the field, by the chip's place.
    Chip(usize, crate::composer::chips::Part),
    RowAt(usize),
    Preview(usize, usize),
    /// A part of the player of a row's attachment.
    Clip(usize, usize, chat_ops::ClipPart),
    Reply(usize),
    Copy(usize),
    Like(usize),
    Edit(usize),
    Delete(usize),
    Reaction(usize),
    #[default]
    Input,
    Send,
}

pub(super) enum Mode {
    Edit(String, Draft),
    Reply(String, String),
    Delete(String, String),
}
impl Room {
    pub fn cancel(&mut self) {
        if let Some(Mode::Edit(_, saved)) = self.mode.take() {
            self.draft = saved
        }
    }
}
impl Row {
    pub fn group(&mut self, prev: Option<&Row>) {
        if let Some(meta) = &mut self.remote {
            meta.day_start = self
                .time
                .get(..10)
                .is_some_and(|day| prev.and_then(|row| row.time.get(..10)) != Some(day));
        }
        self.grouped = prev.is_some_and(|p| {
            let same = match (&p.remote, &self.remote) {
                (Some(a), Some(b)) => a.author_id == b.author_id,
                _ => p.author == self.author,
            };
            let minutes = |s: &str| -> Option<i64> {
                let (h, m) = s.rsplit(' ').next()?.split_once(':')?;
                Some(i64::from(h.parse::<u8>().ok()?) * 60 + i64::from(m.parse::<u8>().ok()?))
            };
            same && self.reply.is_none()
                && p.time.get(..10) == self.time.get(..10)
                && (p.time == self.time
                    || minutes(&p.time)
                        .zip(minutes(&self.time))
                        .is_some_and(|(a, b)| (0..5).contains(&(b - a))))
        });
    }
}
#[derive(Default)]
pub(super) struct Shell {
    pub access_scope: u64,
    pub coarse: bool,
    pub drag_result: Option<&'static str>,
    navigation: Option<navigation::Navigation>,
    launcher: servers::Launcher,
    motion: motion::Motion,
    channel_menu: Option<navigation::ChannelMenu>,
    pub muted: std::collections::HashSet<String>,
    /// The rail's mute in flight: server, channel and its mark before.
    pub rail_quiet: Option<(usize, String, bool)>,
    pub media_open: bool,
    pub clock: media::Clock,
    pub pop: media::Pop,
    pub stage_full: bool,
    pub sound_page: Option<u8>,
    pub devices_open: bool,
    pub share_warning: bool,
    pub media_focus: Option<Control>,
    pub stage: media::StageView,
    /// The stage in a window of its own.
    pub popout: Option<media::Popout>,
    /// The picture-in-picture window's pointer and size.
    pub pip: media::PipView,
    pub drawer: bool,
    pub format: bool,
    /// Escape in code mode, where Tab indents, arms the next Tab to leave
    /// the field instead, as the web's composer does.
    pub release_tab: bool,
    /// The open room was lost and the scene moved to another: the app
    /// selects the room then open as soon as the action slot is free.
    pub reselect: bool,
    pub wrapped: crate::composer::LineMemo,
    pub roster: Option<bool>,
    pub search: bool,
    pub query: Draft,
    pub last_query: String,
    pub found: Option<usize>,
    pub servers: Vec<String>,
    pub server_icons: std::collections::HashMap<usize, String>,
    pub server: usize,
    pub channels: Vec<(String, String)>,
    pub me_id: String,
    pub members: Vec<stellarr_client::Member>,
    pub card: Option<roster::Card>,
    pub menu: Option<roster::Menu>,
    pub relation: Option<stellarr_client::social::Op>,
    pub developer: bool,
    pub unread: Vec<u32>,
    pub collapsed: Vec<usize>,
    pub voice_folded: bool,
    pub order: Vec<usize>,
    pub rail_y: i32,
    pub server_y: i32,
    pub roster_y: i32,
}
impl Shell {
    pub fn demo() -> Self {
        Self {
            access_scope: accessibility::fresh_scope(),
            servers: vec!["Klub Nocny".into()],
            members: PEOPLE
                .iter()
                .enumerate()
                .map(|(i, p)| roster::demo_member(p.0.into(), p.0.into(), i != 3))
                .collect(),
            channels: [
                ("Sprawy klubowe i spotkania", "Klub"),
                ("Trasy, zbiórki i zdjęcia z wypraw", "Klub"),
                ("Kadry, technika i inspiracje", "Sprzęt i zdjęcia"),
                ("Wymiana i sprzedaż", "Sprzęt i zdjęcia"),
            ]
            .map(|(a, b)| (a.into(), b.into()))
            .into(),
            ..Self::default()
        }
    }
}

pub(super) struct Geometry {
    pub compact_actions: bool,
    pub w: u32,
    pub h: u32,
    pub viewport: Rect,
    pub field: Rect,
    pub text: Rect,
    pub send: Rect,
    /// The plus at the start of the composer row.
    pub lead: Rect,
    /// Round actions between the field and send, in web order.
    pub slots: Vec<(Control, Rect)>,
    pub query: Rect,
    pub roster: Rect,
    pub rail: Rect,
    pub servers: Rect,
}
impl Geometry {
    pub fn new(w: u32, h: u32, expanded: bool, search: bool, mode: bool) -> Self {
        let x = if w >= 768 { SIDE } else { 0 };
        let roster = if expanded && w < 768 {
            (w * 3 / 5).clamp(232.min(w), w)
        } else if expanded {
            264
        } else if w >= 1024 {
            60
        } else {
            0
        };
        let width = w.saturating_sub(x as u32 + if w >= 1024 { roster } else { 0 });
        let pad = if w >= 768 {
            20
        } else if w >= 360 {
            16
        } else {
            12
        };
        let top = TOP + if search { 42 } else { 0 };
        let field = Rect::new(
            x + pad,
            h as i32 - 66,
            width.saturating_sub(2 * pad as u32),
            54,
        );
        let send = Rect::new(field.x + field.width as i32 - 47, field.y + 9, 36, 36);
        let text = Rect::new(
            field.x + 16,
            field.y + 16,
            field.width.saturating_sub(68),
            22,
        );
        let query = Rect::new(x + 20, TOP + 9, width.saturating_sub(148), 22);
        let viewport = Rect::new(
            x,
            top,
            width,
            h.saturating_sub((top + FOOTER + if mode { 42 } else { 0 }) as u32),
        );
        let (srv, rail) = if w < 360 { (60, 216) } else { (68, 248) };
        Self {
            compact_actions: false,
            w,
            h,
            viewport,
            field,
            text,
            send,
            lead: Rect::new(field.x + 17, field.y + 12, 30, 30),
            slots: Vec::new(),
            query,
            roster: Rect::new(w as i32 - roster as i32, 0, roster, h),
            rail: Rect::new(srv, TOP, rail, h.saturating_sub(130)),
            servers: Rect::new(0, 79, srv as u32, h.saturating_sub(79)),
        }
    }
    pub fn padding(&self) -> i32 {
        if self.viewport.x == 0 { 16 } else { 20 }
    }
    pub fn column(&self) -> u32 {
        self.viewport
            .width
            .saturating_sub(52 + 2 * self.padding() as u32 + 34 * u32::from(self.compact_actions))
            .min(72 * width("0", 15))
    }
    pub fn end(&self) -> i32 {
        self.viewport.x + self.viewport.width as i32
    }
}

impl ChatScene {
    pub fn me_id(&mut self, id: String) {
        self.shell.me_id = id
    }
    pub fn members(&mut self, m: Vec<(String, String, bool)>) {
        let members = m
            .into_iter()
            .map(|(id, name, online)| roster::demo_member(id, name, online))
            .collect::<Vec<_>>();
        self.roster_members(&members);
    }
    pub fn channels(&mut self, c: Vec<(String, String)>) {
        self.shell.channels = c;
        self.shell.collapsed.clear();
        self.shell.rail_y = 0;
    }
    pub fn servers(&mut self, s: Vec<String>, i: usize) {
        self.shell.server_icons.clear();
        self.shell.access_scope = accessibility::fresh_scope();
        self.shell.servers = s;
        self.shell.server = i;
        self.shell.server_y = 0
    }
    pub fn server_icon(&mut self, i: usize, path: Option<String>) {
        if let Some(path) =
            path.filter(|p| i < self.shell.servers.len() && stellarr_client::images::valid(p))
        {
            self.shell.server_icons.insert(i, path);
        } else {
            self.shell.server_icons.remove(&i);
        }
    }
    pub fn unread(&mut self, u: Vec<u32>) {
        self.shell.unread = u;
    }
    pub fn has_drafts(&self) -> bool {
        self.chips_waiting()
            || self.threads.has_drafts()
            || self.rooms.iter().any(|room| {
                !room.draft.body.is_empty()
                    || matches!(&room.mode,Some(Mode::Edit(_,saved)) if !saved.body.is_empty())
            })
    }
    pub(super) fn channel(&self, i: usize) -> &str {
        self.live
            .as_ref()
            .map_or_else(|| CHANNELS[i], |l| l.names[i].as_str())
    }
    pub(super) fn expanded(&self, w: u32) -> bool {
        self.shell.roster.unwrap_or(w >= 1440)
    }
    pub(super) fn overlay(&self) -> bool {
        self.geometry.w < 1024 && self.expanded(self.geometry.w)
    }
    pub(super) fn relayout(&mut self) {
        // The main window's layout waits while the stage's window has the scene.
        if let Some(p) = self.shell.popout.as_mut()
            && p.active
        {
            p.relayout = true;
            return;
        }
        self.resize(self.geometry.w, self.geometry.h)
    }
    /// Keeps the rail's scroll within its list once the rail grew.
    pub(super) fn clamp_rail_scroll(&mut self) {
        self.shell.rail_y = self
            .shell
            .rail_y
            .min((self.nav(|_, _| {}) - self.geometry.rail.height as i32).max(0));
    }
    pub(super) fn refresh(&mut self) {
        self.focus.hovered = self.hit();
        self.fade = Fade::settled(self.focus.hovered.is_some());
    }
    pub(super) fn editor_rect(&self) -> Rect {
        if self.focus.focused == Some(Query) {
            self.geometry.query
        } else {
            self.geometry.text
        }
    }
    pub(super) fn editor(&self) -> &Draft {
        if self.focus.focused == Some(Query) {
            &self.shell.query
        } else {
            &self.room().draft
        }
    }
    pub(super) fn editor_mut(&mut self) -> &mut Draft {
        if self.focus.focused == Some(Query) {
            &mut self.shell.query
        } else {
            &mut self.rooms[self.active].draft
        }
    }
    pub(super) fn row_y(&self, i: usize) -> i32 {
        let t = &self.room().timeline;
        let v = self.geometry.viewport;
        v.y + t.row_y(i) as i32 + (v.height as i64 - t.row_y(t.len())).max(0) as i32
    }
    pub(super) fn hover_row(&self) -> Option<usize> {
        let (x, y) = self.pointer?;
        if !self.geometry.viewport.contains(x, y)
            || self.overlay()
            || self.shell.drawer
            || self.format_pop().is_some_and(|r| r.contains(x, y))
        {
            return None;
        }
        self.room().timeline.visible().find(|&i| {
            y >= self.row_y(i) + self.room().messages[i].day_inset() as i32 && y < self.row_y(i + 1)
        })
    }
    pub(super) fn more_rect(&self, i: usize) -> Option<Rect> {
        if !self.geometry.compact_actions || self.room().messages[i].wire().is_none() {
            return None;
        }
        let row = &self.room().messages[i];
        let h = self
            .room()
            .timeline
            .height(i)
            .saturating_sub(row.day_inset());
        let y = self.row_y(i) + row.day_inset() as i32;
        Some(Rect::new(
            self.geometry.end() - 46,
            y + if row.grouped {
                0
            } else {
                18.min(h.saturating_sub(44)) as i32
            },
            44,
            h.min(44),
        ))
    }
    pub(super) fn tools(&self, i: usize) -> impl Iterator<Item = (Control, Rect)> {
        let y = (self.row_y(i) + self.room().messages[i].day_inset() as i32)
            .max(self.geometry.viewport.y);
        let right = self.geometry.end() - 16;
        let own = self.room().messages[i].own();
        let n = if own { 5 } else { 3 };
        let count = n + usize::from(self.live.is_some());
        [Like(i), Reply(i), Copy(i), Edit(i), Delete(i)]
            .into_iter()
            .take(n)
            .chain(self.live.is_some().then_some(More(i)))
            .enumerate()
            .map(move |(j, c)| (c, Rect::new(right - (count - j) as i32 * 30, y, 30, 30)))
    }
    pub(super) fn reaction(&self, i: usize) -> Rect {
        Rect::new(
            self.geometry.viewport.x + self.geometry.padding() + 52,
            self.row_y(i + 1)
                - 23
                - self.appearance.style.pad as i32
                - self.room().messages[i].extra_height(self.geometry.column()) as i32,
            54,
            24,
        )
    }
    pub(super) fn group(&self, i: usize) -> &str {
        if let Some(nav) = &self.shell.navigation {
            return nav.title(i);
        }
        self.shell
            .channels
            .get(i)
            .map(|p| p.1.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(web!("shell.textChannels"))
    }
    pub(super) fn server_clip(&self) -> Rect {
        let mut r = self.geometry.servers;
        if self.live.is_some() {
            r.height = r.height.saturating_sub(72);
        }
        r
    }
    fn nav(&self, mut visit: impl FnMut(Control, Rect)) -> i32 {
        if let Some(nav) = &self.shell.navigation {
            return self.section_rows(nav, visit);
        }
        let r = self.geometry.rail;
        let mut y = 12;
        let mut folded = false;
        let mut previous = None;
        let count = self
            .live
            .as_ref()
            .map_or(self.rooms.len(), |l| l.names.len());
        for pos in 0..count {
            let i = self.shell.order.get(pos).copied().unwrap_or(pos);
            let section = self.group(i);
            let new_group = previous != Some(section);
            previous = Some(section);
            if new_group {
                if pos > 0 {
                    y += 16;
                }
                folded = self.shell.collapsed.contains(&i);
                visit(
                    Group(i),
                    Rect::new(r.x + 8, r.y + y - self.shell.rail_y, r.width - 16, 26),
                );
                y += 26;
            }
            if !folded {
                visit(
                    Channel(i),
                    Rect::new(r.x + 8, r.y + y - self.shell.rail_y, r.width - 16, 32),
                );
                y += 32;
            }
        }
        if let Some(voice) = &self.voice
            && !voice.rooms.is_empty()
        {
            if count > 0 {
                y += 16;
            }
            visit(
                VoiceGroup,
                Rect::new(r.x + 8, r.y + y - self.shell.rail_y, r.width - 16, 26),
            );
            y += 26;
            if self.shell.voice_folded {
                return y + 12;
            }
            for i in 0..voice.rooms.len() {
                y += self.voice_row(i, y, &mut visit);
            }
        }
        y + 12
    }
    fn voice_row(&self, i: usize, y: i32, visit: &mut impl FnMut(Control, Rect)) -> i32 {
        let r = self.geometry.rail;
        let Some(voice) = &self.voice else {
            return 0;
        };
        let Some(c) = voice.rooms.get(i) else {
            return 0;
        };
        let count = voice.members.get(&c.id).map_or(0, Vec::len) as u32;
        let height = 32 + if count > 0 { 6 + 30 * count } else { 0 };
        visit(
            Voice(i),
            Rect::new(r.x + 8, r.y + y - self.shell.rail_y, r.width - 16, height),
        );
        if let Some(members) = voice.members.get(&c.id) {
            // Every seat is a control so its person menu can open, with or
            // without a server layout; dragging stays limited to yourself
            // and moderators.
            for n in 0..members.len() {
                visit(
                    Occupant(i, n),
                    Rect::new(
                        r.x + 36,
                        r.y + y + 34 + 30 * n as i32 - self.shell.rail_y,
                        r.width.saturating_sub(44),
                        30,
                    ),
                );
            }
        }
        if voice.current == Some(i)
            && let Some(members) = voice.members.get(&c.id)
        {
            for (n, m) in members.iter().enumerate() {
                if m.user_id != self.shell.me_id {
                    visit(
                        Level(n),
                        Rect::new(
                            r.x + r.width as i32 - 60,
                            r.y + y + 39 + 30 * n as i32 - self.shell.rail_y,
                            48,
                            20,
                        ),
                    );
                }
            }
        }
        height as i32
    }
    pub(super) fn controls(&self) -> Vec<(Control, Rect)> {
        let g = &self.geometry;
        let v = g.viewport;
        let end = g.end();
        let mut list = Vec::new();
        if !self.shell.drawer && !self.overlay() {
            self.header_controls(&mut list);
            if self.shell.search {
                list.push((Query, g.query));
                list.push((Prev, Rect::new(end - 106, TOP + 4, 30, 30)));
                list.push((Next, Rect::new(end - 76, TOP + 4, 30, 30)));
                list.push((Close, Rect::new(end - 44, TOP + 4, 30, 30)));
            }
            if !self.panel.reading() {
                self.bar_controls(&mut list);
            }
        }
        if self.shell.drawer || self.overlay() {
            list.push((Close, Rect::new(0, 0, g.w, g.h)))
        }
        if !self.shell.drawer && g.roster.width > 0 {
            list.push((Roster, self.roster_toggle()));
            self.roster_rows(|i, r| {
                list.push((Person(i), r));
                if let Some(more) = self.person_more(r) {
                    list.push((PersonMore(i), more));
                }
            });
        }
        if !self.overlay() && (self.shell.drawer || v.x > 0) {
            let tile = (g.servers.width as i32 - 46) / 2;
            if self.live.is_some() {
                list.push((Social, Rect::new(tile, 12, 46, 46)));
            }
            for i in 0..self.shell.servers.len() {
                let r = Rect::new(
                    (g.servers.width as i32 - 46) / 2,
                    79 + i as i32 * 56 - self.shell.server_y,
                    46,
                    46,
                );
                if r.intersection(self.server_clip()).is_some() {
                    list.push((Server(i), r))
                }
            }
            if self.live.is_some() {
                let end = g.rail.x + g.rail.width as i32;
                let bottom = g.rail.y + g.rail.height as i32 + 78 + self.footer_height() as i32;
                let launcher = Rect::new(tile, bottom - 62, 46, 46);
                list.push((Directory, launcher));
                self.launcher_controls(launcher, |c, r| list.push((c, r)));
                // As on the web: the pencil for anyone with a settings pane,
                // the plus for channel managers when sections fill the rail.
                if self.can_open_server_settings() {
                    list.push((Manage, self.header_button(1)));
                }
                if self.create_in_header() {
                    list.push((RailSettings(None), self.header_button(2)));
                }
                if self.suggestions.allowed("manageServer") {
                    list.push((Invite, self.header_button(0)));
                }
                list.push((Admin, Rect::new(end - 46, bottom - 55, 32, 32)));
                list.push((
                    AccountMenu,
                    Rect::new(g.rail.x + 6, bottom - 63, g.rail.width - 56, 48),
                ));
            }
            self.rail_activity_controls(&mut list);
            self.dock_controls(&mut list);
            let dragging = self.dragging_rail();
            // Only a hovered or focused row can show a cog, so most frames
            // skip the per-row check entirely.
            let cogs = self.suggestions.allowed("manageChannels")
                && [self.focus.hovered, self.focus.focused].iter().any(|c| {
                    matches!(
                        c,
                        Some(Channel(_) | ThreadList(_) | ChannelCog(_) | Voice(_) | VoiceCog(_))
                    )
                });
            self.nav(|c, r| {
                if dragging || r.intersection(g.rail).is_some() {
                    list.push((c, r));
                    if cogs && let Some(cog) = self.row_cog(c, r) {
                        list.push(cog);
                    }
                    if let Group(i) = c
                        && self.shell.navigation.is_some()
                        && self.suggestions.allowed("manageChannels")
                    {
                        let action = Rect::new(r.x + r.width as i32 - 46, r.y, 22, 22);
                        if action.intersection(g.rail).is_some() {
                            list.push((RailSettings(Some(i)), action));
                        }
                    }
                }
            });
        }
        if let Some(r) = self.latest_rect() {
            list.push((Latest, r));
        }
        if !self.panel.reading() && !self.shell.drawer && !self.overlay() {
            list.push((Input, g.field));
            if self.live.is_some() {
                list.push((Attach, g.lead));
            }
            list.extend(g.slots.iter().copied());
            if self.room().language().is_some() {
                list.push((Language, Rect::new(g.field.x + 10, g.field.y + 6, 86, 26)));
            } else if self.shell.format {
                list.extend(self.format_rects());
            }
            if self.show_send() {
                list.push((Send, g.send));
            }
        }
        if self.no_text() {
            list.retain(|(c, _)| {
                !matches!(
                    c,
                    Input
                        | Send
                        | History
                        | Search
                        | Attach
                        | Format
                        | Style(_)
                        | Record
                        | Gif
                        | Emoji
                        | Spoiler
                        | CodeMode
                        | Language
                )
            });
            if !self.shell.drawer && !self.overlay() {
                // The server button only for someone with settings to open.
                let manage = self.can_open_server_settings();
                let x = v.x + (v.width as i32 - if manage { 244 } else { 118 }) / 2;
                let y = self.welcome_y();
                list.push((Welcome(false), Rect::new(x, y + 72, 118, 36)));
                if manage {
                    list.push((Welcome(true), Rect::new(x + 126, y + 72, 118, 36)));
                }
            }
        }
        self.channel_menu_controls(|c, r| list.push((c, r)));
        if !self.shell.media_open {
            // The dock's panel lies over everything; its background goes first,
            // as the last control pushed takes the pointer.
            let mut pop = self.pop_buttons();
            let n = pop.len().min(1);
            pop.rotate_right(n);
            list.extend(pop.into_iter().map(|(c, r, _)| (c, r)));
        }
        list
    }
    pub(super) fn welcome_y(&self) -> i32 {
        let v = self.geometry.viewport;
        v.y + ((self.geometry.h as i32 - v.y - 112) / 2).max(0)
    }
    pub(super) fn hit(&self) -> Option<Control> {
        let (x, y) = self.pointer?;
        let g = &self.geometry;
        if self.latest_rect().is_some_and(|r| r.contains(x, y)) {
            return Some(Latest);
        }
        if let Some(i) = self.hover_row() {
            if let Some(r) = self.more_rect(i) {
                if r.contains(x, y) {
                    return Some(More(i));
                }
            } else if let Some((c, _)) = self.tools(i).find(|(_, r)| r.contains(x, y)) {
                return Some(c);
            }
            if let Some((c, _)) = self.preview_rects(i).find(|(_, r)| r.contains(x, y)) {
                return Some(c);
            }
            if let Some((c, _)) = self
                .clip_controls(i)
                .into_iter()
                .rev()
                .find(|(_, r)| r.contains(x, y))
            {
                return Some(c);
            }
            return Some(
                if self.room().messages[i].likes > 0 && self.reaction(i).contains(x, y) {
                    Reaction(i)
                } else {
                    RowAt(i)
                },
            );
        }
        self.controls().into_iter().rev().find_map(|(c, r)| {
            let ok = match c {
                ThreadList(_)
                | ThreadRow(..)
                | Channel(_)
                | Group(_)
                | VoiceGroup
                | Occupant(..)
                | Level(_)
                | ChannelCog(_)
                | VoiceCog(_)
                | RailSettings(Some(_)) => g.rail.contains(x, y),
                Voice(_) => g.rail.contains(x, y) && y < r.y + 32,
                Person(_) | PersonMore(_) => y >= self.roster_top(),
                Server(_) => self.server_clip().contains(x, y),
                Close if self.shell.drawer => x >= g.rail.x + g.rail.width as i32,
                Close if self.overlay() => x < g.roster.x,
                _ => true,
            };
            (ok && r.contains(x, y)).then_some(c)
        })
    }
    pub(super) fn next(&self, current: Option<Control>, reverse: bool) -> Option<Control> {
        let mut list = self.controls();
        list.retain(|(c, _)| *c != Call(media::Call::Pop));
        if !self.overlay() && !self.shell.drawer {
            for i in self.room().timeline.visible() {
                if let Some(r) = self.more_rect(i)
                    && r.intersection(self.geometry.viewport).is_some()
                {
                    list.push((More(i), r))
                }
                list.extend(
                    self.preview_rects(i)
                        .filter(|(_, r)| r.intersection(self.geometry.viewport).is_some()),
                );
                list.extend(
                    self.clip_controls(i)
                        .into_iter()
                        .filter(|(_, r)| r.intersection(self.geometry.viewport).is_some()),
                );
            }
        }
        // The composer keeps its place in the page; only its own controls
        // follow the web order among themselves.
        let at: Vec<usize> = (0..list.len())
            .filter(|&i| self.tab_rank(list[i].0) != usize::MAX)
            .collect();
        let mut block: Vec<_> = at.iter().map(|&i| list[i]).collect();
        block.sort_by_key(|&(c, _)| self.tab_rank(c));
        for (&i, item) in at.iter().zip(block) {
            list[i] = item;
        }
        if reverse {
            list.reverse()
        }
        let n = list
            .iter()
            .position(|(c, _)| Some(*c) == current)
            .map_or(0, |i| i + 1);
        list.get(n).or_else(|| list.first()).map(|p| p.0)
    }
    pub(super) fn scroll_panel(&mut self, d: i64) -> bool {
        let Some((x, _)) = self.pointer else {
            return false;
        };
        let g = &self.geometry;
        let server_height = self.server_clip().height;
        let roster_max = self.roster_limit();
        let (y, max) = if self.overlay() || (!self.shell.drawer && x >= g.end()) {
            let inset = if self.overlay() {
                self.voice_inset() as i32
            } else {
                0
            };
            (&mut self.shell.roster_y, roster_max + inset)
        } else if x < g.viewport.x || self.shell.drawer {
            if x < g.rail.x {
                (
                    &mut self.shell.server_y,
                    self.shell.servers.len() as i32 * 56 - server_height as i32,
                )
            } else {
                let max = self.nav(|_, _| {}) - g.rail.height as i32;
                (&mut self.shell.rail_y, max)
            }
        } else {
            return false;
        };
        *y = i64::from(*y)
            .saturating_add(d)
            .clamp(0, i64::from(max.max(0))) as i32;
        true
    }
    pub fn dismissible(&self) -> bool {
        self.shell.card.is_some()
            || self.shell.menu.is_some()
            || self.suggesting()
            || self.panel.open
            || self.emoji.is_open()
            || self.shell.format
            || self.appearance.open
            || self.sheet.open
            || self.tools.is_open()
            || self.shell.drawer
            || self.overlay()
            || self.shell.search
            || self.room().mode.is_some()
    }
    pub(super) fn dismiss(&mut self) {
        if self.sheet.open {
            return self.sheet_close_requested();
        }
        if self.shell.format && !self.shell.drawer && !self.overlay() && !self.shell.search {
            self.shell.format = false;
            self.relayout();
            return;
        }
        if self.shell.drawer {
            self.shell.drawer = false
        } else if self.overlay() {
            self.shell.roster = Some(false)
        } else if self.shell.search {
            self.shell.search = false;
            self.shell.found = None;
        } else if self
            .live
            .as_ref()
            .is_none_or(|l| l.pending[self.active].is_none())
        {
            self.rooms[self.active].cancel();
        }
        self.focus.focused = None;
        self.relayout()
    }
    /// Escape in the shell, as the web has it: it closes what lies open
    /// over the room, the sheet, a popover, a drawer or the search, and
    /// gives up an edit or a removal being confirmed. The field keeps the
    /// keyboard, and a reply stays, as the web's composer never touches
    /// either on Escape.
    pub(super) fn escape_shell(&mut self) {
        if self.sheet.open {
            return self.sheet_close_requested();
        }
        if self.shell.format && !self.shell.drawer && !self.overlay() && !self.shell.search {
            self.shell.format = false;
            self.relayout();
            return;
        }
        if self.shell.drawer || self.overlay() {
            // What was focused in the drawer goes with it.
            return self.dismiss();
        }
        if self.shell.search {
            self.shell.search = false;
            self.shell.found = None;
            if matches!(self.focus.focused, Some(Query | Prev | Next | Close)) {
                self.focus.focused = (!self.no_text()).then_some(Input);
            }
        } else if matches!(self.room().mode, Some(Mode::Edit(..) | Mode::Delete(..)))
            && self
                .live
                .as_ref()
                .is_none_or(|l| l.pending[self.active].is_none())
        {
            self.rooms[self.active].cancel();
            self.rooms[self.active].mode = None;
            // The bar's own buttons went with it; the field has the keyboard.
            if matches!(self.focus.focused, Some(Cancel | Confirm)) {
                self.focus.focused = Some(Input);
            }
        }
        self.relayout()
    }
    pub(super) fn find(&mut self, forward: bool, reset: bool) {
        let key = self.shell.query.body.to_lowercase();
        let room = &mut self.rooms[self.active];
        let n = room.messages.len();
        let start = if reset { None } else { self.shell.found }.unwrap_or(if forward {
            n.saturating_sub(1)
        } else {
            0
        });
        self.shell.found = if key.is_empty() {
            None
        } else {
            (1..=n)
                .map(|j| {
                    if forward {
                        (start + j) % n
                    } else {
                        (start + n - j) % n
                    }
                })
                .find(|&i| room.messages[i].body.to_lowercase().contains(&key))
        };
        if let Some(i) = self.shell.found {
            room.timeline
                .scroll_by(room.timeline.row_y(i) - self.geometry.viewport.height as i64 / 3)
        }
    }
}
impl ChatScene {
    pub(super) fn activate(&mut self, c: Control) {
        // The docked channel panel stays beside the conversation, as on the
        // web; the drawer below 1280 px and the thread reader close.
        let docked = self.panel.open && !self.panel.reading() && self.panel.docked(self.geometry.w);
        match c {
            Channel(i) if docked && i != self.active => self.switch_panel_channel(i),
            Reply(_) | Edit(_) | Delete(_) if docked => {}
            Channel(_) | Server(_) | Social | Search | Admin | Reply(_) | Edit(_) | Delete(_)
                if self.panel.open =>
            {
                self.close_channel_panel()
            }
            _ => {}
        }
        let a = self.active;
        let col = self.geometry.column();
        let style = self.appearance.style;
        let room = &mut self.rooms[a];
        let pending = self.live.as_ref().is_some_and(|l| l.pending[a].is_some());
        match c {
            Media | AudioPage | Tune(..) | Devices | InputRoute | OutputRoute | CameraRoute
            | VideoQuality | StopVideo | Camera | PublishCamera | Share | ShareTarget
            | ShareAudio | ConfirmShare | Tile(_) | Slot | Act(_) | Cinema | Grid | FullStage
            | Strip | Unwatch | ScreenFull | StopCamera | StopScreen | ShareVolume
            | SharePreview | ShareStop | MicToggle | SoundToggle | PopOut | Pip => {
                self.media_action(c)
            }
            Call(c) => self.call_action(c),
            Clip(i, n, part) => self.clip_activate(i, n, part),
            // The call carries on as it was, as the web's messages rail
            // leaves it: the rail holds the call's dock.
            Social => self.open_social(),
            Occupant(..) => {}
            Level(i) => {
                if let Some(v) = &mut self.voice {
                    v.cycle_level(i);
                }
            }
            Voice(i) => {
                if let Some(voice) = &mut self.voice
                    && voice.current != Some(i)
                {
                    voice.select(Some(i));
                    self.notice("");
                } else if self.voice.as_ref().is_some_and(|v| v.connected) && !self.shell.media_open
                {
                    // As on the web, the joined room's row leads to its call view.
                    self.shell.drawer = false;
                    self.media_action(Media);
                    return self.relayout();
                }
                self.shell.drawer = false;
                self.focus.focused = Some(Input);
            }
            Mute | Deafen | Hangup => {
                if let Some(voice) = &mut self.voice {
                    match c {
                        Mute => voice.mute(),
                        Deafen => voice.deafen(),
                        _ => voice.select(None),
                    }
                }
                self.focus.focused = Some(Input);
            }
            Menu => self.shell.drawer = true,
            Person(i) => self.show_card(i),
            PersonMore(i) => self.raise_row_menu(i, true),
            Roster => {
                self.shell.roster = Some(!self.expanded(self.geometry.w));
                self.shell.roster_y = 0;
            }
            Record => {
                if self.recorder_available() {
                    self.open_recorder()
                }
            }
            Gif => self.open_gifs(),
            Emoji => {
                self.focus.focused = Some(Input);
                self.emoji.open();
                if self.live.is_some() {
                    self.action = Some(Action::Social(stellarr_client::social::Op::Emoji));
                }
            }
            Spoiler => {
                self.shell.format = false;
                self.insert_spoiler()
            }
            CodeMode => self.toggle_code(),
            Language => {
                if let Some(i) = room.code.as_mut() {
                    *i = (*i + 1) % code::LANGUAGES.len()
                }
                self.focus.focused = Some(Input);
            }
            Format => {
                self.shell.format = !self.shell.format;
                self.focus.focused = Some(Input);
            }
            Style(key) => {
                self.shell.format = false;
                self.focus.focused = Some(Input);
                self.edit_key(key, false);
            }
            Welcome(true) => self.open_admin(),
            Welcome(false) => self.activate(Social),
            Notifications => self.open_notifications(),
            RailSettings(group) => self.rail_settings(group),
            Directory => self.toggle_launcher(),
            Launch(k) => self.launch_item_run(k),
            Manage => {
                self.open_server_settings(chat_ops::sheet::Pane::Overview);
            }
            Invite => self.open_server_invites(),
            ChannelCog(_) | VoiceCog(_) => self.rail_cog(c),
            RailMenu(k) => self.run_channel_item(k),
            Admin => {
                self.shell.drawer = false;
                self.open_user_settings();
            }
            Attach => self.open_attach(),
            More(i) => self.open_more(i),
            History => {
                if self.panel.open && !self.panel.reading() {
                    self.close_channel_panel()
                } else {
                    self.open_channel_panel(self.panel.last_tab())
                }
            }
            Search => {
                self.shell.search = !self.shell.search;
                self.shell.found = None;
                if self.shell.search {
                    self.focus.focused = Some(Query);
                    self.find(false, true);
                }
            }
            Query | Prev | Next => {
                self.find(c == Next, false);
                self.focus.focused = Some(Query);
            }
            Close => {
                self.dismiss();
                return;
            }
            Group(_) | VoiceGroup => {
                if c == VoiceGroup {
                    self.shell.voice_folded = !self.shell.voice_folded;
                } else if let Group(i) = c {
                    if self.shell.collapsed.contains(&i) {
                        self.shell.collapsed.retain(|&id| id != i)
                    } else {
                        self.shell.collapsed.push(i)
                    }
                }
                self.shell.rail_y = self
                    .shell
                    .rail_y
                    .min((self.nav(|_, _| {}) - self.geometry.rail.height as i32).max(0));
            }
            Server(i) => {
                if i != self.shell.server {
                    self.action = Some(Action::Server(i))
                } else {
                    self.shell.rail_y = 0;
                    room.timeline.scroll_to_end();
                    self.shell.drawer = false;
                }
            }
            ThreadList(i) => self.toggle_threads(i),
            ThreadRow(i, n) => self.choose_thread(i, n),
            Channel(i) => {
                if self.live.is_some() {
                    self.activate_live()
                } else {
                    self.active = i
                }
                self.shell.drawer = false;
                self.shell.search = false;
                self.shell.found = None;
                if self.geometry.w < 768 {
                    self.focus.focused = Some(Input)
                }
            }
            AccountMenu => {
                self.shell.drawer = false;
                self.open_account_menu();
            }
            RailActivity => self.rail_activity_press(),
            RailActivityClose => self.rail_activity_close(),
            Older => {
                self.ask_older(true);
            }
            Latest => self.catch_up(),
            ShowScheduled => self.open_scheduled(),
            Chip(n, part) => self.press_chip(n, part),
            Cancel if !pending => {
                room.cancel();
                self.focus.focused = Some(Input)
            }
            Confirm => {
                if let Some(Mode::Delete(id, _)) = room.mode.take() {
                    if self.live.is_some() {
                        self.action = Some(Action::Delete(a, id))
                    } else if let Ok(i) = id.parse::<usize>() {
                        room.messages.remove(i);
                        if i < room.messages.len() {
                            let (before, after) = room.messages.split_at_mut(i);
                            after[0].group(before.last());
                        }
                        let heights: Vec<_> =
                            room.messages.iter().map(|m| m.height(col, style)).collect();
                        let offset = room.timeline.offset();
                        let end = room.timeline.row_y(room.timeline.len())
                            <= self.geometry.viewport.height as i64;
                        room.timeline = Timeline::new(&heights, self.geometry.viewport.height);
                        if !end {
                            room.timeline.scroll_to(offset);
                        }
                    }
                    self.shell.found = None;
                }
            }
            Preview(i, n) => {
                if let Some(card) = room.messages.get(i).and_then(|row| row.cards().get(n)) {
                    let url = card.url.clone();
                    if !self.open_gif_card(&url) {
                        self.confirm_link(url);
                    }
                }
            }
            RowAt(i) => {
                if !self.follow_reply(i)
                    && !self.author_card(i)
                    && !self.activate_text(i)
                    && !self.activate_channel_card(i)
                    && !self.channel_gallery(i)
                {
                    self.focus.focused = None;
                }
            }
            Copy(i) => {
                self.focus.focused = None;
                if let Some(m) = room.messages.get(i) {
                    self.action = Some(Action::Copy(m.body.clone()))
                }
            }
            Like(i) | Reaction(i) => {
                self.focus.focused = None;
                if let Some(m) = room.messages.get_mut(i) {
                    if self.live.is_some() {
                        self.action = Some(Action::Like(a, m.id(i), !m.liked))
                    } else {
                        m.liked = !m.liked;
                        m.likes = m.likes.saturating_add_signed(if m.liked { 1 } else { -1 });
                        room.timeline.set_height(i, m.height(col, style));
                    }
                }
            }
            Reply(i) | Edit(i) | Delete(i) if !pending => {
                room.cancel();
                if let Some(m) = room.messages.get(i) {
                    let id = m.id(i);
                    let excerpt = format!("{} · {}", m.name(), m.body);
                    room.mode = match c {
                        Edit(_) if m.own() => {
                            let draft = Draft {
                                body: m.body.clone(),
                                caret: m.body.len(),
                                ..Default::default()
                            };
                            Some(Mode::Edit(id, std::mem::replace(&mut room.draft, draft)))
                        }
                        Delete(_) if m.own() => Some(Mode::Delete(id, excerpt)),
                        Reply(_) => Some(Mode::Reply(id, excerpt)),
                        _ => None,
                    };
                    self.focus.focused = if matches!(c, Delete(_)) {
                        Some(Cancel)
                    } else {
                        Some(Input)
                    };
                }
            }
            Input | Send
                if !pending
                    && (!room.draft.body.trim().is_empty()
                        || self.live.is_some()
                            && self.chips.any(a)
                            && !matches!(room.mode, Some(Mode::Edit(..))))
                    && !matches!(room.mode, Some(Mode::Delete(..))) =>
            {
                if self.live.is_some() {
                    self.activate_live()
                } else {
                    let body = room.content();
                    if room.language().is_some() {
                        room.code = None;
                    }
                    room.draft = Draft::default();
                    if let Some(Mode::Edit(id, _)) = &room.mode {
                        if let Ok(i) = id.parse::<usize>() {
                            let m = &mut room.messages[i];
                            m.rich = inline::Rich::parse(&body);
                            m.body = body;
                            m.edited = true;
                            room.timeline.set_height(i, m.height(col, style));
                        }
                    } else {
                        let reply = match &room.mode {
                            Some(Mode::Reply(_, excerpt)) => Some(excerpt.clone()),
                            _ => None,
                        };
                        let mut row = Row {
                            rich: inline::Rich::parse(&body),
                            author: 4,
                            remote: None,
                            time: "lokalnie".into(),
                            body,
                            reply,
                            edited: false,
                            likes: 0,
                            liked: false,
                            grouped: false,
                        };
                        row.group(room.messages.last());
                        room.timeline.append(&[row.height(col, style)]);
                        room.messages.push(row);
                        room.timeline.scroll_to_end();
                    }
                    room.cancel();
                    self.focus.focused = Some(Input);
                }
            }
            _ => {}
        }
        self.relayout();
    }
}

impl ChatScene {
    pub fn leave_voice(&mut self) {
        self.shell.media_open = false;
        self.shell.sound_page = None;
        self.shell.share_warning = false;
        self.shell.devices_open = false;
        self.shell.media_focus = None;
        self.shell.pop.menu = None;
        if let Some(v) = &mut self.voice {
            v.select(None);
        }
        self.relayout();
    }
    pub fn voice_update(&mut self, update: stellarr_client::voice::Update) {
        self.incoming_call(&update);
        let frame = matches!(
            update,
            stellarr_client::voice::Update::Picture(..)
                | stellarr_client::voice::Update::Preview(..)
                | stellarr_client::voice::Update::SharePreview(..)
                | stellarr_client::voice::Update::Speakers(..)
                | stellarr_client::voice::Update::Link(..)
        );
        if let Some(v) = &mut self.voice {
            let error = v.update(update);
            if frame {
                return;
            }
            if (!v.connected && v.current.is_some()) || error.is_some() {
                v.stop_probe();
                self.shell.media_open = false;
                self.shell.sound_page = None;
                self.shell.share_warning = false;
                self.shell.devices_open = false;
                self.shell.media_focus = None;
                self.voice_press = None;
                if let Some(p) = self.shell.popout.as_mut() {
                    p.shut()
                }
            }
            // The dock tells why the call stopped; a toast only where it is hidden.
            if let Some(msg) = error
                && self.dock_height() == 0
            {
                self.notice(language::worker_message(msg));
            }
            self.camera_after_join();
            self.shell.rail_y = self
                .shell
                .rail_y
                .min((self.nav(|_, _| {}) - self.geometry.rail.height as i32).max(0));
            self.relayout();
            self.sync_stage_tiles();
        }
    }
}

impl ChatScene {
    /// Keep a separate hit area above busy dialogs and outside the DM editor.
    pub(super) fn voice_overlay(&self) -> Option<Rect> {
        let h = self.voice_inset();
        // The soundboard over the dock leaves the dock's own controls in view.
        if h == 0 || self.board_anchor().is_some() && self.tools.is_open() {
            return None;
        }
        let g = &self.geometry;
        let y = if self.social.open {
            g.h.saturating_sub(h)
        } else if self.appearance.open || self.tools.is_open() {
            0
        } else if self.overlay() {
            g.h.saturating_sub(h)
        } else {
            return None;
        };
        Some(Rect::new(0, y as i32, g.w, h))
    }
    pub(super) fn voice_safety_buttons(&self, r: Rect) -> impl Iterator<Item = (Control, Rect)> {
        let mut x = r.width as i32 - 8;
        let mut buttons = vec![];
        let mut add = |c, w: u32| {
            x -= w as i32;
            buttons.push((c, Rect::new(x, r.y + 4, w, 34)));
            x -= 4;
        };
        add(Hangup, 72);
        if let Some(v) = self.voice.as_ref().filter(|v| v.connected) {
            if !v.muted {
                add(Mute, 64);
            }
            if v.source().is_some() {
                add(StopVideo, 54);
            }
            if self.social.open {
                add(Media, 48);
            }
        }
        buttons.into_iter()
    }
    pub(super) fn voice_overlay_hit(&self) -> Option<Control> {
        let (x, y) = self.pointer?;
        if self.shell.media_open {
            return self
                .media_buttons()
                .into_iter()
                .find(|(_, r, _)| r.contains(x, y))
                .map(|(c, _, _)| c);
        }
        self.voice_safety_buttons(self.voice_overlay()?)
            .find(|(_, r)| r.contains(x, y))
            .map(|(c, _)| c)
    }
    pub(super) fn voice_event(&mut self, event: &Event) -> bool {
        // An open panel closes on Escape and on a press elsewhere, which
        // still goes on to whatever is under the pointer, as on the web.
        if self.shell.pop.menu.is_some() {
            match event {
                Event::Key(Key::Escape) => {
                    self.shell.pop.menu = None;
                    return true;
                }
                Event::Down if !self.pop_holds_pointer() => self.shell.pop.menu = None,
                Event::Scroll(delta) if self.pop_scroll(*delta) => return true,
                _ => {}
            }
        }
        if let Some(v) = &mut self.voice {
            match event {
                Event::Key(Key::VoiceCommand(n)) => {
                    let free = !self.tools.is_open() && !self.social.open;
                    if v.connected {
                        match n {
                            0 if !v.muted || free && v.can_toggle_by_key() => v.mute(),
                            0 if free && !self.shell.media_open => self.media_action(Media),
                            1 if !v.deaf || free => v.deafen(),
                            2 if v.camera() => self.media_action(StopCamera),
                            2 if free
                                && !v.camera()
                                && self.shell.sound_page.is_none()
                                && !self.shell.share_warning
                                && !self.shell.devices_open =>
                            {
                                if self.parked() {
                                    // Only over the stage there; a panel in front waits.
                                    self.in_stage_window(|chat| {
                                        if chat.stage_panel() {
                                            chat.media_action(Camera)
                                        }
                                    });
                                } else if self.shell.media_open {
                                    self.media_action(Camera)
                                } else {
                                    self.media_action(Media)
                                }
                            }
                            _ => {}
                        }
                    }
                    return true;
                }
                Event::Key(Key::Talk(down)) => {
                    v.talk(*down);
                    return true;
                }
                Event::Blur => {
                    v.stop_talking();
                    v.stop_probe();
                }
                _ => {}
            }
        }
        let panel = self.shell.media_open;
        let action = match event {
            Event::Key(Key::Escape) if panel && self.shell.stage_full && self.stage_panel() => {
                FullStage
            }
            // Cinema goes first, as on the web.
            Event::Key(Key::Escape) if panel && self.cinema_shown() && self.stage_panel() => Cinema,
            Event::Key(Key::Escape) if panel => Media,
            Event::Tab { reverse } if panel => {
                let mut buttons = self.media_buttons();
                // Each pointer track has a pair of focusable step buttons.
                buttons.retain(|(control, _, _)| !matches!(control, Tune(40..=55, _)));
                // An open panel keeps the keyboard until it closes.
                let pop = self.shell.pop.menu.is_some();
                buttons.retain(|(c, _, _)| match c {
                    Call(media::Call::Pop) => false,
                    Call(media::Call::Pick(_) | media::Call::More(_) | media::Call::Footer) => true,
                    _ => !pop,
                });
                if *reverse {
                    buttons.reverse();
                }
                let idx = buttons
                    .iter()
                    .position(|(c, _, _)| Some(*c) == self.shell.media_focus)
                    .map_or(0, |i| i + 1);
                self.shell.media_focus = buttons.get(idx).or_else(|| buttons.first()).map(|b| b.0);
                return true;
            }
            Event::Key(Key::Enter) if panel => {
                let Some(c) = self.shell.media_focus else {
                    return true;
                };
                c
            }
            Event::Key(Key::VoiceMute) => Mute,
            Event::Key(Key::VoiceLeave) => Hangup,
            Event::Key(Key::VoiceStopVideo) => StopVideo,
            Event::Key(Key::VoicePanel) if !self.tools.is_open() => Media,
            Event::Key(Key::VoiceDeafen) => Deafen,
            Event::Blur | Event::Leave => {
                self.voice_press = None;
                self.pointer = None;
                return false;
            }
            Event::Move(x, y) => {
                if panel || self.voice_overlay().is_some() {
                    self.pointer = Some((*x, *y));
                    if panel {
                        self.shell.media_focus = None;
                        return true;
                    }
                }
                return false;
            }
            Event::Down => {
                self.voice_press = self.voice_overlay_hit();
                return panel || self.voice_press.is_some();
            }
            Event::Up if self.voice_press.is_some() => {
                let pressed = self.voice_press.take();
                if self.voice_overlay_hit() != pressed {
                    return true;
                }
                pressed.unwrap()
            }
            _ => return panel,
        };
        if self.voice.as_ref().is_some_and(|v| v.current.is_none())
            && matches!(action, Media | AudioPage | Tune(..))
        {
            self.media_action(action);
            return true;
        }
        // Safety shortcuts are one-way. Only explicitly activated call controls can start capture.
        if let Some(v) = &mut self.voice
            && v.current.is_some()
        {
            match action {
                Level(i) if panel => v.cycle_level(i),
                Hangup => self.leave_voice(),
                Media | AudioPage | Tune(..) | Devices | InputRoute | OutputRoute | CameraRoute
                | VideoQuality | StopVideo | Camera | PublishCamera | Share | ShareTarget
                | ShareAudio | ConfirmShare | Tile(_) | Slot | Act(_) | Cinema | Grid
                | FullStage | Strip | Unwatch | ScreenFull | StopCamera | StopScreen
                | ShareVolume | SharePreview | ShareStop | MicToggle | SoundToggle | PopOut
                | Pip | Call(_) => self.media_action(action),
                Mute if !v.muted => v.mute(),
                Deafen if !v.deaf => v.deafen(),
                _ => {}
            }
            self.focus.pressed = None;
        }
        true
    }
}
mod media;
pub(crate) use media::{ActivityBar, Call, SlotInput, SlotKey, StageActivity, ellipsize};
pub use media::{Edge, PIP_SIZE, POPOUT_SIZE, PipInput, Windows};
pub(crate) use motion::{SideKey, fade};
