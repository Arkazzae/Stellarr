mod access;
mod account;
mod events_row;
mod motion;
mod navigation;
pub(crate) use navigation::dashed;
mod rows;
mod scroll_bar;
mod servers;
mod title;
mod turning;
mod voice_mark;
use super::*;
use Control::*;
pub(crate) use navigation::slots;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
    Channel(usize),
    ThreadList(usize),
    ThreadRow(usize, usize),
    /// The row over the channels that opens the server's events.
    Events,
    Group(usize),
    RailSettings(Option<usize>),
    VoiceGroup,
    Server(usize),
    Older,
    Latest,
    /// Closes the notice that the server is older than the app expects.
    OldServerClose,
    Social,
    AccountMenu,
    /// The row about a new version in the rail's footer.
    RailUpdate,
    /// The cross beside that row, which puts it away.
    RailUpdateClose,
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
    Occupant(usize, usize),
    Hangup,
    Media,
    Tune(u8, bool),
    StopVideo,
    Camera,
    Share,
    ShareTarget,
    ShareAudio,
    ConfirmShare,
    Tile(usize),
    /// The "more" button of a person's tile; none for the face in the middle
    /// of a private call.
    TileMore(Option<usize>),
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
    /// The × over code: words again.
    CodeOff,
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
    /// What runs on a voice channel, at the end of its row.
    VoiceMark(usize),
    RailMenu(u8),
    Query,
    Prev,
    Next,
    Cancel,
    /// **Pokaż** on the bar of scheduled messages over the field.
    ShowScheduled,
    /// A button of a file's chip over the field, by the chip's place.
    Chip(usize, crate::composer::chips::Part),
    /// The × on the draft's time: it goes out at once again.
    DropTime,
    /// A button of the recording in the box.
    Tape(crate::composer::voice::Knob),
    /// A control of the schedule popover over the field.
    TimeSpot(crate::chat_ops::agenda::when::Spot),
    /// A row of the send button's **Wyślij później** menu.
    LaterRow(u8),
    RowAt(usize),
    Preview(usize, usize),
    /// A link, a covered spoiler or a code block's copy button in a row's
    /// words, as a keyboard stop.
    Words(usize, inline::stops::Stop),
    /// The answered message, the face or the name over a block, as a
    /// keyboard stop.
    Head(usize, transcript::HeadStop),
    /// A part of the player of a row's attachment.
    Clip(usize, usize, chat_ops::ClipPart),
    /// A picture of a row's attachments, for the pointer.
    Picture(usize, usize),
    /// The button that saves a row's file.
    Fetch(usize, usize),
    /// A part of the card of the poll a row holds.
    Poll(usize, chat_ops::PollPart),
    Meeting(usize, chat_ops::EventPart),
    /// "Zamknij" on the line of a command given to a bot, by its number.
    Given(usize),
    Reply(usize),
    Edit(usize),
    Delete(usize),
    /// One of the quick reactions on a message's toolbar.
    Quick(usize, u8),
    /// The toolbar's smiley, which opens the reaction picker.
    Pick(usize),
    Thread(usize),
    Pin(usize),
    /// The toolbar itself, between its buttons.
    Bar(usize),
    /// A reaction chip under a message.
    ReactionChip(usize, u8),
    /// An entry of the message menu.
    EntryMenu(u8),
    /// The field, Cancel and Save of a message edited in place.
    EditField(usize),
    EditCancel(usize),
    EditSave(usize),
    #[default]
    Input,
    Send,
}

pub(super) enum Mode {
    Reply(String, String),
}
impl Room {
    pub fn cancel(&mut self) {
        self.mode = None;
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
    /// The pointer in use is a finger, the web's `pointerType`.
    pub finger: bool,
    /// What the rail's last drag or move came to, for a screen reader.
    pub drag_result: Option<String>,
    moves: Vec<navigation::Move>,
    move_error: Option<String>,
    settle: Option<navigation::Settle>,
    seat: navigation::Seat,
    /// How far the rail was scrolled before its list got shorter, and since
    /// when: folding takes the scroll back as it goes.
    scrolled_from: Option<(i32, Option<u64>)>,
    navigation: Option<navigation::Navigation>,
    launcher: servers::Launcher,
    bars: scroll_bar::Bars,
    pub(crate) turning: turning::Turning,
    /// The slider under the pointer, and whether its thumb is.
    pub ranged: Option<bool>,
    /// The pointer's last move came through to the page, so nothing lies
    /// between them.
    pub page_pointed: bool,
    motion: motion::Motion,
    channel_menu: Option<navigation::ChannelMenu>,
    pub muted: std::collections::HashSet<String>,
    /// The rail's mute in flight: server, channel and its mark before.
    pub rail_quiet: Option<(usize, String, bool)>,
    pub media_open: bool,
    pub clock: media::Clock,
    pub(crate) told: media::Told,
    /// Where the pointer is on something of the frame with a `title`.
    titled: Option<Rect>,
    hush: title::Hush,
    pub pop: media::Pop,
    pub board: crate::chat_ops::Soundboard,
    pub stage_full: bool,
    /// When the settings' checks and the devices they follow are next
    /// looked at, in scene time.
    pub probe_due: Option<u64>,
    pub(crate) events: events_row::EventsRow,
    pub share_warning: bool,
    pub media_focus: Option<Control>,
    /// The main window is to come to the front.
    pub front: bool,
    pub stage: media::StageView,
    /// What stands beside a conversation's call.
    pub beside: crate::social::Beside,
    /// The stage in a window of its own.
    pub popout: Option<media::Popout>,
    /// The picture-in-picture window's pointer and size.
    pub pip: media::PipView,
    pub drawer: bool,
    pub format: bool,
    /// Escape in code mode, where Tab indents, arms the next Tab to leave
    /// the field instead, as the web's composer does.
    pub release_tab: bool,
    /// The list the language of a draft is picked from.
    pub code_list: crate::controls::Select,
    /// The guess of a long draft's language, a frame behind the typing.
    pub guess: crate::code::Trailing,
    /// The open room was lost and the scene moved to another: the app
    /// selects the room then open as soon as the action slot is free.
    pub reselect: bool,
    pub wrapped: crate::composer::LineMemo,
    /// The person's choices for the panels beside the room, and their file.
    pub layout: stellarr_client::layout::Layout,
    pub layout_file: Option<std::path::PathBuf>,
    /// The members list over the room, below 1024 px.
    pub roster_drawer: bool,
    pub search: bool,
    /// What had the keyboard as the search opened.
    pub(super) search_from: Option<Control>,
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
    /// The panel over the account row, and the status written in it.
    pub account: account::AccountPanel,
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

/// How much of the members list stands beside the room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Members {
    Open,
    /// The faces alone where the window has the room for them, else nothing.
    Folded,
    /// Nothing at any width, as in cinema.
    Gone,
}

pub(super) struct Geometry {
    pub compact_actions: bool,
    /// `--measure`: the longest line of a message, 72 of the message
    /// text's zeros.
    pub measure: u32,
    pub w: u32,
    pub h: u32,
    /// The room under its header: the window less the rails, the members and
    /// a panel docked beside it. What the web decides by the room's width
    /// (`@container room-view`) goes by this one's.
    pub view: Rect,
    /// The messages' part of the view, their scrollbar included.
    pub viewport: Rect,
    /// The card over the messages that says the server is too old.
    pub old_server: Option<Rect>,
    /// What the scrollbar takes off that, see [ChatScene::fit_room].
    pub bar: u32,
    pub field: Rect,
    pub text: Rect,
    pub send: Rect,
    /// The plus at the start of the composer row.
    pub lead: Rect,
    /// Round actions between the field and send, in web order.
    pub slots: Vec<(Control, Rect)>,
    pub query: Rect,
    /// The members beside the room, or under 1024 px their drawer's box
    /// whether it is open or not.
    pub roster: Rect,
    pub rail: Rect,
    pub servers: Rect,
}
impl Geometry {
    /// The stage's own window: the view is all of it.
    pub fn alone(w: u32, h: u32) -> Self {
        Self {
            view: Rect::new(0, 0, w, h),
            ..Self::new(w, h, Members::Gone, false, 0)
        }
    }
    /// `over` is what stands over the field, the bar of a reply.
    pub fn new(w: u32, h: u32, members: Members, search: bool, over: u32) -> Self {
        let x = if w >= 768 { SIDE } else { 0 };
        let roster = match members {
            Members::Gone => 0,
            // A drawer's own box, which it leaves and comes back to.
            _ if w < 768 => (w * 3 / 5).clamp(232.min(w), w),
            Members::Folded if w >= 1024 => 60,
            _ => 264,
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
        // `.composer`'s padding keeps the messages this far over the box.
        let gap = if w >= 768 { 4 } else { 2 };
        let foot = 66 + gap + over;
        let viewport = Rect::new(x, top, width, h.saturating_sub(top as u32 + foot));
        let (srv, rail) = if w < 360 { (60, 216) } else { (68, 248) };
        Self {
            compact_actions: false,
            measure: Type::default().line(),
            w,
            h,
            view: Rect::new(x, TOP, width, h.saturating_sub(TOP as u32)),
            viewport,
            old_server: None,
            // Most histories are longer than their room.
            bar: scroll_bar::WIDTH,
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
    /// The view takes the room of its header, as in cinema.
    pub fn without_header(&mut self) {
        self.view.height += self.view.y as u32;
        self.view.y = 0;
    }
    pub fn padding(&self) -> i32 {
        if self.viewport.x == 0 { 16 } else { 20 }
    }
    /// `.transcript`'s padding over the first block and under the last. A
    /// row brings both halves of the space between two blocks over its own
    /// (`block_lead`), so the first has one too many and the last lacks one.
    pub fn around(&self, style: Type) -> (u32, u32) {
        let (lead, tail): (u32, u32) = if self.h <= 300 {
            (8, 4)
        } else if self.w < 768 {
            (16, 8)
        } else {
            (24, 8)
        };
        (lead.saturating_sub(style.block), tail + style.block)
    }
    pub fn column(&self) -> u32 {
        self.across().min(self.measure)
    }
    /// All the width a message's block has beside the face.
    pub fn across(&self) -> u32 {
        self.viewport
            .width
            .saturating_sub(self.bar)
            .saturating_sub(52 + 2 * self.padding() as u32 + 34 * u32::from(self.compact_actions))
    }
    pub fn end(&self) -> i32 {
        self.view.x + self.view.width as i32
    }
}

impl ChatScene {
    pub fn me_id(&mut self, id: String) {
        if self.people.meet(&id) {
            self.read_words_again(None, |row| row.body.contains('@'));
        }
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
    /// The pressed tile keeps the keyboard as its server opens, unless it was
    /// in a drawer.
    pub fn keep_server_focus(&mut self, old: &Self) {
        if self.geometry.w >= 768 && matches!(old.focus.focused, Some(Server(_))) {
            self.focus.focused = Some(Server(self.shell.server))
        }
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
    #[cfg(test)]
    pub(crate) fn has_drafts(&self) -> bool {
        self.chips.places().next().is_some()
            || self.threads.has_drafts()
            || self.rooms.iter().any(|room| !room.draft.body.is_empty())
    }
    pub(super) fn channel(&self, i: usize) -> &str {
        self.live
            .as_ref()
            .map_or_else(|| CHANNELS[i], |l| l.names[i].as_str())
    }
    pub(super) fn expanded(&self, w: u32) -> bool {
        if self.cinema_here() {
            return false;
        }
        if w < 1024 {
            return self.shell.roster_drawer;
        }
        // Between 1024 and 1279 the channel panel over the room leaves the
        // list its faces only.
        !(w < 1280 && self.list_panel_open()) && self.shell.layout.roster.unwrap_or(w >= 1440)
    }
    pub(super) fn members_at(&self, w: u32) -> Members {
        if self.cinema_here() {
            Members::Gone
        } else if self.expanded(w) {
            Members::Open
        } else {
            Members::Folded
        }
    }
    pub(super) fn overlay(&self) -> bool {
        self.geometry.w < 1024 && self.expanded(self.geometry.w)
    }
    /// The members, whole or as faces: beside the room from 1024 px, in an
    /// open drawer below.
    pub(super) fn roster_shown(&self) -> bool {
        self.overlay() || self.geometry.w >= 1024 && self.geometry.roster.width > 0
    }
    /// The channels, and unless the members' drawer dims those the servers:
    /// beside the room from 768 px, in an open drawer below.
    pub(super) fn rail_shown(&self) -> bool {
        self.shell.drawer || self.geometry.viewport.x > 0
    }
    /// Keeps the panels' arrangement in `file` from now on, starting from
    /// the one it holds.
    pub fn kept_layout(&mut self, file: Option<std::path::PathBuf>) {
        if let Some(path) = &file {
            self.shell.layout = stellarr_client::layout::read(path);
            self.relayout();
        }
        self.shell.layout_file = file;
    }
    /// The list panel stands beside the room or over it; the call's view
    /// puts it aside.
    fn list_panel_open(&self) -> bool {
        self.panel.open && !self.panel.reading() && !self.room_in_call()
    }
    /// Below 1280 px the channel panel lies over the room, in the drawers'
    /// place: opening one of those puts it away.
    fn drop_panel_drawer(&mut self) {
        if self.geometry.w < 1280 && self.list_panel_open() {
            self.close_channel_panel();
        }
    }
    /// Shows or hides the members: a column the person arranges from 1024 px
    /// up, a drawer below.
    pub(super) fn show_roster(&mut self, open: bool) {
        if open {
            self.drop_panel_drawer();
        }
        if self.geometry.w < 1024 {
            self.shell.drawer &= !open;
            self.shell.roster_drawer = open;
            return;
        }
        self.shell.layout.roster = Some(open);
        self.keep_layout();
    }
    /// Writes the panels' arrangement down. One that cannot be written still
    /// holds until the app quits.
    pub(super) fn keep_layout(&self) {
        if let Some(file) = &self.shell.layout_file {
            let _ = stellarr_client::layout::keep(file, self.shell.layout);
        }
    }
    /// Puts away whatever lies over the room, as opening a channel or a
    /// window does; the columns beside it stay.
    pub(super) fn close_drawers(&mut self) {
        self.shell.drawer = false;
        self.shell.roster_drawer = false;
        self.drop_panel_drawer();
    }
    /// A window opens over the app: every drawer on either side goes, so none
    /// comes back when the window does.
    pub(super) fn clear_drawers(&mut self) {
        self.close_drawers();
        self.dm_drawer(false);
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
        let end = (self.nav(|_, _| {}) - self.geometry.rail.height as i32).max(0);
        if self.shell.rail_y > end {
            self.shell.scrolled_from = Some((self.shell.rail_y, None));
            self.shell.rail_y = end;
        }
    }
    /// What moved under a resting pointer is lit where it came to rest, but
    /// only while the page has the pointer: a window or a menu over it keeps
    /// what it lit itself, and nothing lights up behind it.
    pub(super) fn refresh(&mut self) {
        self.fit_room();
        if self.shell.page_pointed {
            if self.window_over() {
                self.leave_page()
            } else {
                self.focus.hovered = self.hit()
            }
        }
    }
    /// The pointer is on the page itself.
    pub(super) fn point_page(&mut self) {
        self.shell.page_pointed = self.pointer.is_some();
        self.focus.hovered = self.hit();
    }
    /// Where the pointer is on the page; none while something over the page
    /// has it. The conversations' page follows it by itself.
    pub(crate) fn page_pointer(&self) -> Option<(i32, i32)> {
        self.pointer
            .filter(|_| self.shell.page_pointed || self.social.open)
    }
    /// Something opened between the page and the pointer.
    pub(super) fn leave_page(&mut self) {
        self.shell.page_pointed = false;
        self.focus.hovered = None;
    }
    /// Whether something takes the whole window from the page: a dialog over a
    /// dimmer, a full view or the conversations.
    pub(super) fn window_over(&self) -> bool {
        self.appearance.open
            || self.tools.is_open()
            || self.sheet.open
            || self.social.open
            || self.gallery_open()
            || self.delete_question_open()
            || self.shell.share_warning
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
    /// The top of the channel's row `i`.
    #[cfg(test)]
    pub(super) fn row_y(&self, i: usize) -> i32 {
        self.channel_front().row_y(i)
    }
    pub(super) fn hover_row(&self) -> Option<usize> {
        let (x, y) = self.pointer?;
        let front = self.front();
        if front.private() {
            return self.private_row_at(x, y);
        }
        if !front.strip().contains(x, y)
            || self.overlay()
            || self.shell.drawer
            || self.room_in_call()
            || self.format_pop().is_some_and(|r| r.contains(x, y))
        {
            return None;
        }
        front.row_at(y)
    }
    /// The phone's dots on the channel's row `i`.
    pub(super) fn more_rect(&self, i: usize) -> Option<Rect> {
        let front = self.channel_front();
        self.has_dots(&front.messages[i]).then(|| front.dots(i))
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
    fn nav(&self, visit: impl FnMut(Control, Rect)) -> i32 {
        if let Some(nav) = &self.shell.navigation {
            return self.section_rows(nav, visit);
        }
        let tall = self.plain_rows(self.rail_column(0), |_, _| {});
        self.plain_rows(self.rail_column(tall), visit)
    }
    /// The rail without the server's own layout.
    fn plain_rows(&self, column: Rect, mut visit: impl FnMut(Control, Rect)) -> i32 {
        let row = |y, h| Rect::new(column.x, column.y + y, column.width, h);
        let sizes = self.rail_sizes();
        let (tall, caption) = (sizes.row, sizes.caption + 4);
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
                visit(Group(i), row(y, caption));
                y += caption as i32;
            }
            if !folded {
                visit(Channel(i), row(y, tall));
                y += tall as i32;
            }
        }
        if let Some(voice) = &self.voice
            && !voice.rooms.is_empty()
        {
            if count > 0 {
                y += 16;
            }
            visit(VoiceGroup, row(y, caption));
            y += caption as i32;
            if self.shell.voice_folded {
                return y + 12;
            }
            for i in 0..voice.rooms.len() {
                y += self.voice_row(i, row(y, tall), &mut visit);
            }
        }
        y + 12
    }
    /// A voice channel at `r` and the people in it under it.
    fn voice_row(&self, i: usize, r: Rect, visit: &mut impl FnMut(Control, Rect)) -> i32 {
        let Some(voice) = &self.voice else {
            return 0;
        };
        if i >= voice.rooms.len() {
            return 0;
        }
        let (seats, end) = self.voice_seats(i, r);
        visit(Voice(i), Rect::new(r.x, r.y, r.width, (end - r.y) as u32));
        // Every seat is a control so its person menu can open, with or
        // without a server layout; dragging stays limited to yourself and
        // moderators.
        for (n, seat) in seats.into_iter().enumerate() {
            visit(Occupant(i, n), seat);
        }
        end - r.y
    }
    /// The server tiles and what stands over and under the rail's list.
    pub(super) fn frame_controls(&self, all: bool, list: &mut Vec<(Control, Rect)>) {
        let g = &self.geometry;
        let tile = (g.servers.width as i32 - 46) / 2;
        if self.live.is_some() {
            list.push((Social, Rect::new(tile, 12, 46, 46)));
        }
        let shift = self.servers_shift();
        for i in 0..self.shell.servers.len() {
            let r = Rect::new(
                tile - shift,
                79 + i as i32 * 56 - self.shell.server_y,
                46,
                46,
            );
            if all || r.intersection(self.server_clip()).is_some() {
                list.push((Server(i), r))
            }
        }
        if self.live.is_some() {
            let launcher = Rect::new(tile, g.h as i32 - 62, 46, 46);
            list.push((Directory, launcher));
            self.launcher_controls(launcher, |c, r| list.push((c, r)));
            // As on the web: the pencil for anyone with a settings pane,
            // the plus for channel managers when sections fill the rail.
            if self.create_in_header() {
                list.push((RailSettings(None), self.header_button(2)));
            }
            if self.can_open_server_settings() {
                list.push((Manage, self.header_button(1)));
            }
            if self.suggestions.allowed("manageServer") {
                list.push((Invite, self.header_button(0)));
            }
        }
    }
    /// What the room shows of its own: all it paints, also while a drawer
    /// lies over it and nothing of it can be reached.
    pub(super) fn room_controls(&self) -> Vec<(Control, Rect)> {
        let mut list = vec![];
        self.room_top_controls(&mut list);
        self.room_field_controls(&mut list);
        list
    }
    /// The header, the search under it and the bars over the field.
    fn room_top_controls(&self, list: &mut Vec<(Control, Rect)>) {
        self.header_controls(list);
        // The call's view has the room: no search and no bars.
        if self.room_in_call() {
            return;
        }
        if self.shell.search {
            let end = self.geometry.end();
            list.push((Query, self.geometry.query));
            list.push((Prev, Rect::new(end - 106, TOP + 4, 30, 30)));
            list.push((Next, Rect::new(end - 76, TOP + 4, 30, 30)));
            list.push((Close, Rect::new(end - 44, TOP + 4, 30, 30)));
        }
        list.extend(self.old_server_button());
        if !self.panel.reading() {
            self.bar_controls(list);
        }
    }
    /// The jump to the newest message and the field, or what an empty server
    /// has in their place.
    fn room_field_controls(&self, list: &mut Vec<(Control, Rect)>) {
        if self.room_in_call() {
            return;
        }
        let g = &self.geometry;
        let v = g.viewport;
        if let Some(r) = self.latest_place() {
            list.push((Latest, r));
        }
        let field = !self.panel.reading();
        if field && self.taping() {
            list.extend(g.slots.iter().copied())
        } else if field {
            list.push((Input, g.field));
            let code = self.code_buttons();
            if self.live.is_some() && code.is_none() {
                list.push((Attach, g.lead));
            }
            self.channel_time_controls(list);
            list.extend(g.slots.iter().copied());
            if let Some((picker, close)) = code {
                list.push((Language, picker));
                list.extend(close.map(|r| (CodeOff, r)));
            } else if self.commanding() {
                // The command's box has its own buttons.
            } else if self.shell.format {
                list.extend(self.format_rects());
            }
            if self.show_send() && !self.commanding() {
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
                        | CodeOff
                        | Language
                )
            });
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
    pub(super) fn controls(&self) -> Vec<(Control, Rect)> {
        self.controls_of(false)
    }
    /// The controls on the screen, or with `all` the rows scrolled out of
    /// their lists too: Tab goes to every row, as in the web's page.
    fn controls_of(&self, all: bool) -> Vec<(Control, Rect)> {
        let g = &self.geometry;
        let mut list = Vec::new();
        let covered = self.shell.drawer || self.overlay();
        if covered {
            list.push((Close, Rect::new(0, 0, g.w, g.h)))
        } else {
            self.room_top_controls(&mut list);
        }
        if !self.shell.drawer && self.roster_shown() {
            list.push((Roster, self.roster_toggle()));
            self.people_rows(all, |i, r| {
                list.push((Person(i), r));
                if let Some(more) = self.person_more(r) {
                    list.push((PersonMore(i), more));
                }
            });
        }
        if self.rail_shown() {
            self.frame_controls(all, &mut list);
            if self.overlay() {
                list.retain(|(c, _)| !matches!(c, Server(_) | Social | Directory | Launch(_)));
            }
            self.rail_update_controls(&mut list);
            self.rail_activity_controls(&mut list);
            self.dock_controls(&mut list);
            if self.live.is_some() {
                self.account_controls(&mut list);
            }
            let dragging = self.dragging_rail();
            // For a mouse only a hovered or focused row can show a cog, so
            // most frames skip the per-row check entirely.
            let near = |c: &Option<Control>| {
                matches!(
                    c,
                    Some(
                        Channel(_)
                            | ThreadList(_)
                            | ChannelCog(_)
                            | Voice(_)
                            | VoiceCog(_)
                            | VoiceMark(_)
                    )
                )
            };
            let cogs = self.suggestions.allowed("manageChannels")
                && (self.shell.coarse || near(&self.focus.hovered) || near(&self.focus.focused));
            self.nav(|c, r| {
                let shown = |r: Rect| all || r.intersection(g.rail).is_some();
                if dragging || shown(r) {
                    list.push((c, r));
                    if cogs && let Some(cog) = self.row_cog(c, r) {
                        list.push(cog);
                    }
                    list.extend(self.voice_mark(c, r));
                    if let Some((button, r)) = self.caption_button(c, r)
                        && shown(r)
                    {
                        list.push((button, r));
                    }
                }
            });
        }
        if !covered {
            self.room_field_controls(&mut list);
        }
        self.channel_menu_controls(|c, r| list.push((c, r)));
        if !self.stage_shown() {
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
    /// Whether something over a message field took the keys from it: the
    /// emoji or GIFs, a menu, a question, a card, a dialog or the settings.
    /// The web moves the focus into each of them, so the field under it has
    /// no caret.
    pub(super) fn keys_over_field(&self) -> bool {
        self.gifs.open()
            || self.emoji.is_open() && !self.emoji.away()
            || self.timing_open()
            || self.shell.channel_menu.is_some()
            || self.entries.menu.is_some()
            || self.shell.code_list.is_open()
            || self.delete_question_open()
            || self.shell.card.is_some()
            || self.tools.is_open()
            || self.sheet.open
            || self.appearance.open
    }
    /// Whether a card or a menu over the lists has the keyboard, which goes
    /// back to the row it came from as that closes. The web moves the focus
    /// into it, so no list has it within meanwhile.
    pub(crate) fn keys_in_pop(&self) -> bool {
        self.shell.card.is_some()
            || self.shell.menu.is_some()
            || self.shell.channel_menu.is_some()
            || self.entries.menu.is_some()
    }
    pub(super) fn hit(&self) -> Option<Control> {
        // Everything here stands on the server's side, which the messages
        // side covers whole.
        if self.social.open {
            return None;
        }
        let (x, y) = self.pointer?;
        if self.field_pop_covers(x, y) {
            return None;
        }
        let g = &self.geometry;
        if self.latest_rect().is_some_and(|r| r.contains(x, y)) {
            return Some(Latest);
        }
        // The older-history band and a toolbar hanging over the row above
        // lie outside any row's own message.
        if let Some(c) = self.entry_hit(x, y) {
            return Some(c);
        }
        if let Some(i) = self.hover_row() {
            if self.more_rect(i).is_some_and(|r| r.contains(x, y)) {
                return Some(More(i));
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
            if let Some(c) = self.file_at(i, x, y) {
                return Some(c);
            }
            if let Some((c, _)) = (self.poll_controls(i).into_iter())
                .chain(self.event_controls(i))
                .find(|(_, r)| r.contains(x, y))
            {
                return Some(c);
            }
            return Some(RowAt(i));
        }
        self.controls().into_iter().rev().find_map(|(c, r)| {
            let ok = match c {
                Events
                | ThreadList(_)
                | ThreadRow(..)
                | Channel(_)
                | Group(_)
                | VoiceGroup
                | Occupant(..)
                | ChannelCog(_)
                | VoiceCog(_)
                | VoiceMark(_)
                | RailSettings(Some(_)) => g.rail.contains(x, y),
                Voice(_) => g.rail.contains(x, y) && y < r.y + self.rail_sizes().row as i32,
                Person(_) | PersonMore(_) => y >= self.roster_top(),
                Server(_) => self.server_clip().contains(x, y),
                Close if self.shell.drawer => x >= g.rail.x + g.rail.width as i32,
                Close if self.overlay() => x < g.roster.x && !(g.rail.x..g.viewport.x).contains(&x),
                _ => true,
            };
            (ok && r.contains(x, y)).then_some(c)
        })
    }
    /// The controls in the order of the web's page where theirs is that of
    /// drawing: the call's dock and the account stand at the rail's foot,
    /// after its channels, and the composer's own follow one another. What a
    /// panel hides whole is left out.
    pub(super) fn page_order(&self, list: &mut Vec<(Control, Rect)>) {
        use accessibility::parts::Part;
        if self.room_hidden() {
            let members = self.roster_shown();
            list.retain(|&(c, _)| Part::of(c, members) != Part::Room);
        }
        let foot = |c: Control| match c {
            Call(c) => !c.in_panel(),
            RailUpdate | RailUpdateClose => true,
            _ => matches!(c, RailActivity | RailActivityClose | AccountMenu | Admin),
        };
        if let Some(from) = list.iter().position(|&(c, _)| foot(c)) {
            let rest = &list[from..];
            let own = rest.iter().take_while(|p| foot(p.0)).count();
            let rows = (rest[own..].iter())
                .take_while(|p| !foot(p.0) && Part::of(p.0, false) == Part::Rail)
                .count();
            list[from..from + own + rows].rotate_left(own);
        }
        let at: Vec<usize> = (0..list.len())
            .filter(|&i| self.tab_rank(list[i].0) != usize::MAX)
            .collect();
        let mut block: Vec<_> = at.iter().map(|&i| list[i]).collect();
        block.sort_by_key(|&(c, _)| self.tab_rank(c));
        for (&i, item) in at.iter().zip(block) {
            list[i] = item;
        }
    }
    pub(super) fn next(&self, current: Option<Control>, reverse: bool) -> Option<Control> {
        let mut list = self.controls_of(true);
        list.retain(|&(c, _)| match c {
            VoiceMark(i) => !self.voice_mark_full(i),
            _ => !c.rests(),
        });
        self.page_order(&mut list);
        // The messages come before the pill under them and the composer, as
        // the transcript does in the web's page.
        if !self.room_hidden() {
            let mut stops = vec![];
            self.entry_stops(&mut stops);
            let at = list
                .iter()
                .position(|&(c, _)| c == Latest || self.tab_rank(c) != usize::MAX)
                .unwrap_or(list.len());
            list.splice(at..at, stops);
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
    /// Gives a control the keyboard, from Tab: a row scrolled out of its
    /// list comes into view, no further than a browser would bring it.
    pub(super) fn focus_shown(&mut self, c: Option<Control>) {
        self.focus.focused = c;
        let Some(c) = c else { return };
        let was = (self.shell.rail_y, self.shell.server_y, self.shell.roster_y);
        match c {
            Server(i) => {
                let clip = self.server_clip();
                let top = 79 + i as i32 * 56 - self.shell.server_y;
                self.shell.server_y += into_view(clip.y, clip.height as i32, top, 46);
            }
            Person(i) | PersonMore(i) => {
                let mut row = None;
                self.people_rows(true, |n, r| {
                    if n == i {
                        row = Some(r)
                    }
                });
                let Some(r) = row else { return };
                let top = self.roster_top();
                let tall = self.geometry.h as i32 - top;
                self.shell.roster_y += into_view(top, tall, r.y, r.height as i32);
            }
            RailSettings(Some(i)) => self.reveal_rail(Group(i)),
            ChannelCog(i) | ThreadList(i) => self.reveal_rail(Channel(i)),
            VoiceCog(i) | VoiceMark(i) => self.reveal_rail(Voice(i)),
            Events | VoiceGroup | Group(_) | Channel(_) | ThreadRow(..) | Voice(_)
            | Occupant(..) => self.reveal_rail(c),
            _ => return,
        }
        if was != (self.shell.rail_y, self.shell.server_y, self.shell.roster_y) {
            self.refresh();
        }
    }
    pub(super) fn scroll_panel(&mut self, d: i64) -> bool {
        let Some((x, _)) = self.pointer else {
            return false;
        };
        let g = &self.geometry;
        let server_height = self.server_clip().height;
        let roster_max = self.roster_limit();
        let covered = self.shell.drawer || self.overlay();
        let people = if self.overlay() { g.roster.x } else { g.end() };
        let (y, max) = if !self.shell.drawer && x >= people {
            (&mut self.shell.roster_y, roster_max)
        } else if self.rail_shown()
            && x < g.rail.x + g.rail.width as i32
            && !(self.overlay() && x < g.rail.x)
        {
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
            // The dimmer keeps the wheel from the room under it.
            return covered;
        };
        *y = i64::from(*y)
            .saturating_add(d)
            .clamp(0, i64::from(max.max(0))) as i32;
        true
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
            self.shell.roster_drawer = false
        } else if self.shell.search {
            self.close_search();
            return self.relayout();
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
            // Back to its button; a phone's row has none.
            if self.controls().iter().any(|(c, _)| *c == Format) {
                self.focus.focused = Some(Format)
            }
            return;
        }
        if self.shell.drawer || self.overlay() {
            // What was focused in the drawer goes with it.
            return self.dismiss();
        }
        if self.taping() {
            return self.close_tape();
        }
        if self.shell.search {
            self.close_search()
        }
        self.relayout()
    }
    /// The find closes, and the page has the keyboard where it was before,
    /// as after a browser's own.
    fn close_search(&mut self) {
        self.shell.search = false;
        self.shell.found = None;
        let from = self.shell.search_from.take();
        if matches!(self.focus.focused, Some(Query | Prev | Next | Close)) {
            let there = |c: &Control| self.controls().iter().any(|(b, _)| b == c);
            self.focus.focused = from.filter(there);
        }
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
        if matches!(c, Channel(_) | Voice(_) | Social | Server(_)) {
            self.activity_gives_way();
        }
        if matches!(c, Channel(_) | Server(_) | Social) {
            self.panel.stop_opening()
        }
        match c {
            Channel(i) if docked && i != self.active => self.switch_panel_channel(i),
            Reply(_) | Edit(_) | Delete(_) if docked => {}
            Channel(_) | Server(_) | Social | Search | Reply(_) | Edit(_) | Delete(_)
                if self.panel.open =>
            {
                self.close_channel_panel()
            }
            _ => {}
        }
        if self.activate_entry(c) {
            self.relayout();
            return;
        }
        let a = self.active;
        let col = self.geometry.column();
        let style = self.appearance.style;
        let room = &mut self.rooms[a];
        let pending = self.live.as_ref().is_some_and(|l| l.pending[a].is_some());
        match c {
            Media | Tune(..) | StopVideo | Camera | Share | ShareTarget | ShareAudio
            | ConfirmShare | Tile(_) | TileMore(_) | Slot | Act(_) | Cinema | Grid | FullStage
            | Strip | Unwatch | ScreenFull | StopScreen | ShareVolume | SharePreview
            | ShareStop | MicToggle | SoundToggle | PopOut | Pip => self.media_action(c),
            Call(c) => self.call_action(c),
            Clip(i, n, part) => self.clip_activate(i, n, part),
            Picture(i, n) => self.channel_picture(i, n),
            Fetch(i, n) => {
                if let Some(m) = self.room().messages.get(i).and_then(Row::wire).cloned() {
                    self.save_file(&m, n)
                }
            }
            Poll(i, part) => return self.poll_activate(i, part),
            Meeting(i, part) => return self.event_activate(i, part),
            // The call carries on as it was, as the web's messages rail
            // leaves it: the rail holds the call's dock.
            Social => self.open_social(),
            Occupant(..) => {}
            Voice(i) => {
                self.join_voice(i);
                self.close_drawers();
                return self.relayout();
            }
            Hangup => {
                self.leave_voice();
                // Its button goes with the call.
                if self.focus.focused == Some(Hangup) {
                    self.focus.focused = None
                }
            }
            Menu => {
                self.drop_panel_drawer();
                self.shell.roster_drawer = false;
                self.shell.drawer = true;
            }
            Person(i) => self.show_card(i),
            PersonMore(i) => self.raise_row_menu(i, true),
            Roster => {
                self.show_roster(!self.expanded(self.geometry.w));
                self.shell.roster_y = 0;
            }
            Record => self.open_recorder(),
            Tape(knob) => self.press_tape(knob),
            Gif => self.open_gifs(),
            Emoji => self.toggle_emoji(),
            Spoiler => {
                self.shell.format = false;
                self.insert_spoiler()
            }
            CodeMode => self.toggle_code(),
            CodeOff => self.write_code(false),
            Language => self.ask_language(),
            // The keyboard is on the button, as on web, until a style is
            // chosen.
            Format => self.shell.format = !self.shell.format,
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
            VoiceMark(i) => self.press_voice_mark(i),
            RailMenu(k) => self.run_channel_item(k),
            Admin => self.open_user_settings(),
            Attach => {
                if self.code_box().is_some() {
                    self.code_file()
                } else {
                    self.open_commands()
                }
            }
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
                    self.shell.search_from = self.focus.focused;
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
                self.clamp_rail_scroll();
            }
            Server(i) => {
                if i != self.shell.server {
                    self.action = Some(Action::Server(i))
                } else {
                    self.shell.drawer = false
                }
            }
            Events => self.press_events_row(),
            ThreadList(i) => self.toggle_threads(i),
            ThreadRow(i, n) => self.choose_thread(i, n),
            Channel(i) => {
                // The row leads out of a thread and of the call's view too,
                // to the channel itself.
                self.leave_call_view();
                if self.panel.reading() {
                    self.close_channel_panel();
                }
                if self.live.is_some() {
                    self.activate_live()
                } else {
                    self.active = i
                }
                self.close_drawers();
                self.shell.search = false;
                self.shell.found = None;
                // As on the web, the pressed row keeps the keyboard and the
                // field waits for a press; a drawer takes its rows with it.
                if self.geometry.w < 768 {
                    self.focus.focused = None
                }
            }
            AccountMenu => self.toggle_account(),
            RailUpdate => self.rail_update_press(),
            RailUpdateClose => self.rail_update_close(),
            RailActivity => self.rail_activity_press(),
            RailActivityClose => self.rail_activity_close(),
            Latest => self.catch_up(),
            OldServerClose => self.close_old_server(),
            ShowScheduled => self.open_scheduled(),
            DropTime => self.drop_channel_time(),
            Chip(n, part) => {
                self.press_chip(n, part);
            }
            Cancel if !pending => {
                room.cancel();
                self.focus.focused = Some(Input)
            }
            Words(i, stop) => self.press_words(i, stop),
            Head(i, stop) => self.press_head(i, stop),
            Preview(i, k) => self.press_channel_card(i, k),
            RowAt(i) => {
                if !self.follow_reply(i) && !self.author_card(i) && !self.activate_text(i) {
                    self.focus.focused = None;
                }
            }
            Reply(i) if !pending => {
                room.cancel();
                if let Some(m) = room.messages.get(i) {
                    let excerpt = format!("{} · {}", m.name(), m.body);
                    room.mode = Some(Mode::Reply(m.id(i), excerpt));
                    self.focus.focused = Some(Input);
                }
            }
            Input | Send
                if !pending
                    && (!room.draft.body.trim().is_empty()
                        || self.live.is_some() && self.chips.any(a)) =>
            {
                if self.live.is_some() {
                    self.activate_live()
                } else {
                    let body = room.draft.content();
                    room.draft = Draft {
                        code: room.draft.code.again(false),
                        ..Draft::default()
                    };
                    let reply = match &room.mode {
                        Some(Mode::Reply(_, excerpt)) => Some(excerpt.clone()),
                        _ => None,
                    };
                    let mut row = Row {
                        rich: inline::Rich::parse(&body, false),
                        author: 4,
                        remote: None,
                        time: "lokalnie".into(),
                        body,
                        reply,
                        edited: false,
                        likes: 0,
                        liked: false,
                        grouped: false,
                        edit: None,
                        measured: vec![],
                        poll_card: None,
                        event_card: None,
                        playing: 0,
                        band: false,
                        line: Default::default(),
                    };
                    row.group(room.messages.last());
                    room.timeline.append(&[row.height(col, style)]);
                    room.messages.push(row);
                    room.timeline.scroll_to_end();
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
    /// Joins a voice channel, or goes back to its call. The room follows at
    /// once: a join that fails leaves the call's view up and says why there.
    pub(crate) fn join_voice(&mut self, i: usize) {
        let Some(v) = self.voice.as_mut() else { return };
        if v.current != Some(i) {
            v.select(Some(i));
            self.notice("");
            self.drop_popout();
        }
        self.open_call_view();
    }
    pub fn leave_voice(&mut self) {
        self.shell.media_open = false;
        self.shell.share_warning = false;
        self.shell.stage_full = false;
        self.shell.media_focus = None;
        self.shell.pop.menu = None;
        if let Some(v) = &mut self.voice {
            v.select(None);
        }
        self.relayout();
    }
    /// Takes in news of the call; false when no window shows any of it.
    pub fn voice_update(&mut self, update: stellarr_client::voice::Update) -> bool {
        self.incoming_call(&update);
        let frame = matches!(
            update,
            stellarr_client::voice::Update::Picture(..)
                | stellarr_client::voice::Update::Preview(..)
                | stellarr_client::voice::Update::SharePreview(..)
                | stellarr_client::voice::Update::Speakers(..)
                | stellarr_client::voice::Update::RoomPlay(..)
                | stellarr_client::voice::Update::Link(..)
        );
        // One that waits for its time shows then; see `stage_picture_due`.
        let picture = match &update {
            stellarr_client::voice::Update::Picture(_, _, picture) => Some(picture.clone()),
            _ => None,
        };
        // A link is measured every two seconds, for the most part unseen.
        let link = matches!(update, stellarr_client::voice::Update::Link(..));
        let told = link.then(|| self.dock_note());
        let moved = matches!(update, stellarr_client::voice::Update::Moved(..));
        if media::Told::anew(&update) {
            self.shell.told = Default::default();
        }
        if let Some(v) = &mut self.voice {
            let private = v.direct().is_some();
            let room = v.current;
            let was = v.without_mic();
            let error = v.update(update);
            // The call goes on without a microphone, so this is said as well.
            let silent = v.without_mic();
            if let Some(picture) = picture {
                return v.shows_picture(&picture);
            }
            if frame {
                return told.is_none_or(|told| told != self.dock_note());
            }
            if error.is_some() {
                // A channel's call keeps its room, which says what happened.
                self.shell.media_open &= !private;
                self.shell.share_warning = false;
                self.shell.media_focus = None;
                self.voice_press = None;
                if let Some(p) = self.shell.popout.as_mut() {
                    p.shut()
                }
            }
            if moved && v.current != room {
                self.call_moved();
            }
            self.settle_call_view();
            if silent != was
                && let (Some(was), Some(l)) = (was, &mut self.live)
                && l.notice == language::worker_message(was)
            {
                l.notice.clear();
            }
            // The room or the dock tells why the call stopped; a toast only
            // where neither shows.
            if let Some(msg) = error.or(silent.filter(|_| silent != was))
                && self.dock_height() == 0
                && !self.stage_shown()
            {
                self.notice(language::worker_message(msg));
            }
            self.shell.rail_y = self
                .shell
                .rail_y
                .min((self.nav(|_, _| {}) - self.geometry.rail.height as i32).max(0));
            self.relayout();
            self.sync_stage_tiles();
        }
        true
    }
}

impl ChatScene {
    /// The answer under the pointer to the question before a share.
    pub(super) fn share_question_hit(&self) -> Option<Control> {
        let (x, y) = self.pointer.filter(|_| self.shell.share_warning)?;
        let mut answers = self.media_buttons().into_iter();
        answers.find(|(_, r, _)| r.contains(x, y)).map(|b| b.0)
    }
    /// The call's control under the pointer: of the question over the window,
    /// or of the stage.
    pub(super) fn call_hit(&self) -> Option<Control> {
        self.share_question_hit().or_else(|| self.stage_hit())
    }
    /// The keys of a person's own for the call, which hears them before
    /// anything on the screen, as the web's listeners do: the talk key is let
    /// go whatever has opened since it was pressed.
    pub(crate) fn call_key(&mut self, event: &Event) -> bool {
        let Some(v) = &mut self.voice else {
            return false;
        };
        match event {
            Event::Key(Key::VoiceCommand(n)) if v.current.is_some() => match n {
                0 => v.mute(),
                1 => v.deafen(),
                2 => v.toggle_camera(),
                _ => {}
            },
            Event::Key(Key::VoiceCommand(_)) => {}
            Event::Key(Key::Talk(down)) => v.talk(*down),
            Event::Key(Key::VoiceLeave) => self.call_press(Hangup),
            Event::Blur => {
                v.leave_window();
                return false;
            }
            _ => return false,
        }
        true
    }
    /// One of the call's shortcuts, by its place, heard while another window
    /// has the keyboard: the talk key or one of the two mutes. False when it
    /// means nothing.
    pub fn key_outside(&mut self, action: usize, down: bool) -> bool {
        use stellarr_client::voice::outside::Which;
        let key = match Which::of(action) {
            Some(Which::Talk) => Key::Talk(down),
            Some(Which::Mutes) if down => Key::VoiceCommand(action as u8),
            _ => return false,
        };
        self.call_key(&Event::Key(key))
    }
    /// The call's other keys, and the question before a share, which lies
    /// over the window. The stage in its room has `call_view_event`.
    pub(super) fn voice_event(&mut self, event: &Event) -> bool {
        // An open panel goes first.
        if self.pop_here().is_some() && self.pop_event(event) {
            return true;
        }
        // The search holds a key back in the main window alone.
        let searching = self.tools.is_open() && !self.in_popout();
        let asked = self.shell.share_warning;
        // Space presses a button as Enter does.
        let pressed = asked
            && match event {
                Event::Key(key) => *key == Key::Enter,
                Event::Text(text) => text == " ",
                _ => false,
            };
        let action = match event {
            Event::Key(Key::Escape) if asked => Media,
            Event::Tab { reverse } if asked => {
                let ring = self.media_buttons().into_iter().map(|(c, ..)| c).collect();
                self.shell.media_focus = media::ring_step(ring, self.shell.media_focus, *reverse);
                return true;
            }
            _ if pressed => {
                let Some(c) = self.shell.media_focus else {
                    return true;
                };
                c
            }
            Event::Key(Key::VoiceStopVideo) => StopVideo,
            Event::Key(Key::VoicePanel) if !searching => Media,
            Event::Blur | Event::Leave => {
                self.voice_press = None;
                self.pointer = None;
                return false;
            }
            Event::Move(x, y) => {
                if asked {
                    self.pointer = Some((*x, *y));
                    self.shell.media_focus = None;
                }
                return asked;
            }
            Event::Down => {
                self.voice_press = self.share_question_hit();
                return asked;
            }
            Event::Up if self.voice_press.is_some() => {
                let pressed = self.voice_press.take();
                if self.call_hit() != pressed {
                    return true;
                }
                pressed.unwrap()
            }
            _ => return asked,
        };
        self.call_press(action);
        true
    }
    /// A control of the call was pressed.
    pub(super) fn call_press(&mut self, action: Control) {
        if self.voice.as_ref().is_some_and(|v| v.current.is_none())
            && matches!(action, Media | Tune(..) | Call(_))
        {
            return self.media_action(action);
        }
        if self.voice.as_ref().is_some_and(|v| v.current.is_some()) {
            match action {
                Hangup => self.leave_voice(),
                Media | Tune(..) | StopVideo | Camera | Share | ShareTarget | ShareAudio
                | ConfirmShare | Tile(_) | TileMore(_) | Slot | Act(_) | Cinema | Grid
                | FullStage | Strip | Unwatch | ScreenFull | StopScreen | ShareVolume
                | SharePreview | ShareStop | MicToggle | SoundToggle | PopOut | Pip | Call(_) => {
                    self.media_action(action)
                }
                _ => {}
            }
            self.focus.pressed = None;
        }
    }
}
/// How far a list scrolls, as a browser does with `nearest`, for a box of
/// the screen at `top` to be in its view, `tall` from `from` down.
pub(super) fn into_view(from: i32, tall: i32, top: i32, height: i32) -> i32 {
    if top < from {
        top - from
    } else {
        (top + height - from - tall).max(0)
    }
}
mod media;
#[cfg(test)]
mod tests;
pub(crate) use account::Part as AccountPart;
#[cfg(test)]
pub(crate) use media::fixture_picture;
pub(crate) use media::{
    ActivityBar, Call, Hung, Menu as CallMenu, POP_RISE, SlotInput, SlotKey, StageActivity, VEIL,
    VEIL_HOT, ellipsize, ellipsize_face, link_words, mic_action, noise_hint, noise_label,
    opus_ceiling, opus_hint, opus_label, video,
};
pub use media::{Edge, PIP_LEAST, PIP_SIZE, POPOUT_SIZE, PipInput, Windows};
pub(crate) use motion::{SideKey, fade, mix};
pub(crate) use scroll_bar::{Bar, Scrolled, WIDTH as BAR, mark_in, pull, thumb_in};
pub(crate) use turning::Turned;
