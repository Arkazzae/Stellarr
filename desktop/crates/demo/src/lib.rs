#![forbid(unsafe_code)]
//! Chat UI shared by the native window, benchmarks and image exporter.
use stellarr_client::tr;
use stellarr_ui::{
    paint::{Color, Rect, Surface},
    text::{caret_x, draw, width, wrap},
    timeline::{Tall, Timeline},
};

const SIDE: i32 = 316;
const TOP: i32 = 52;
const ROOM: Color = rgb(34, 35, 39).role(0);
const PANEL: Color = rgb(24, 24, 27).role(1);
const FIELD: Color = rgb(30, 31, 35).role(2);
const LINE: Color = rgb(41, 46, 57).role(3);
const INK: Color = rgb(243, 244, 246).role(4);
const BODY: Color = rgb(185, 190, 201).role(5);
const DIM: Color = rgb(154, 160, 173).role(6);
const BRAND: Color = rgb(111, 101, 209).role(7);
const LILAC: Color = rgb(184, 176, 255).role(8);
const MINT: Color = rgb(61, 214, 140).role(9);

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::rgb(r, g, b)
}

const OVER: Color = rgb(39, 39, 42).role(10);
const SOFT: Color = rgb(46, 43, 69).role(11);
const RED: Color = rgb(255, 131, 136).role(12);
const CANVAS: Color = rgb(9, 9, 11).role(13);
const ON_BRAND: Color = rgb(255, 255, 255).role(14);
const WHITE: Color = rgb(255, 255, 255);
#[macro_use]
pub mod language;
pub mod accessibility;
pub mod alerts;
mod appearance;
mod awake;
use appearance::{Appearance, Type};
pub use appearance::{DeviceTheme, PopupAsk, Popups, describe_app, shortcut_name};
mod channel_panel;
mod chat_ops;
mod code;
mod composer;
mod context_menu;
mod controls;
mod crop;
mod dialog;
pub mod drafts;
mod editor;
mod embeds;
mod error_notice;
mod face;
mod field_menu;
mod finger;
pub use finger::Contact;
mod fixture;
mod gifs;
mod images;
mod inline;
mod lines;
mod old_server;
mod outline;
pub use inline::mentions;
mod room_header;
mod roster;
mod shell;
mod social;
mod suggestions;
mod transcript;
mod translation;
use shell::*;
mod live;
mod outgoing;
mod reading;
mod select;
mod settings_frame;
mod settings_security;
mod smooth;
pub use settings_security::{Ceremony, Page as SecurityPage, Told as SecurityTold};
pub use smooth::smooth_scrolling;
mod typing;
mod updates;
pub use updates::UpdatePress;
mod view;
pub use live::{Action, Message};
mod login;
use editor::{Hand, band, line_on};
use fixture::PEOPLE;
pub use login::{CallAsk, CallBehind, Invite, Login, LoginAction};
pub use shell::{Edge, PIP_LEAST, PIP_SIZE, POPOUT_SIZE, PipInput, Windows};
pub use social::follow::Follow;
use stellarr_ui::input::Focus;
pub use stellarr_ui::input::{Cursor, Event, Far, Key, RawKey};

const CHANNELS: [&str; 4] = ["ogólny", "nocne-wypady", "fotografia", "giełda-sprzętu"];

struct Row {
    rich: Option<Box<inline::Rich>>,
    remote: Option<Box<live::Meta>>,
    author: usize,
    time: String,
    body: String,
    likes: u32,
    liked: bool,
    reply: Option<String>,
    edited: bool,
    grouped: bool,
    /// The message being rewritten where it sits.
    edit: Option<Box<transcript::Editing>>,
    /// What its pictures turned out to be, by file, where the message does
    /// not say or says wrong.
    measured: Vec<(String, chat_ops::parts::Shape)>,
    /// What the card of the poll it holds remembers.
    poll_card: Option<Box<chat_ops::PollCard>>,
    /// The event the message announces, as the scene knows it.
    event_card: Option<Box<chat_ops::EventCard>>,
    /// Its link cards whose video plays in their place, a bit for each.
    playing: u64,
    /// The first row while older history exists: the older-history button
    /// sits over it (`.tr-older`).
    band: bool,
    /// What stands under its words where messages are translated.
    line: translation::Line,
}

/// `.reply-line`: the answered message on one line, and the 2 px under it.
const REPLY_LINE: u32 = 25;
/// What it lacks to that, in 1/64 px.
const REPLY_REST: i32 = -13;
/// The same where it is a button for a finger.
const REPLY_TOUCH: u32 = 46;
/// `.msg-head`: the author's name, 15 px on the page's 1.6 leading.
const HEAD_LINE: u32 = 24;
/// `.msg-pinned` over a pinned message, on a line of the page's own 15 px.
const PIN_LINE: u32 = 24;
/// `.msg-used`: the command a bot's reply answers, 13 px on 1.6.
const USED_LINE: u32 = 21;
const USED_REST: i32 = -13;

impl Row {
    /// The day heading and the unread line over the message.
    fn divider_inset(&self) -> u32 {
        self.remote.as_ref().map_or(0, |meta| {
            reading::DAY_LINE * u32::from(meta.day_start)
                + reading::UNREAD_LINE * u32::from(meta.unread)
        })
    }
    /// What those lines and the button for older history are over whole
    /// pixels, or under them, in 1/64 px.
    fn divider_rest(&self) -> i32 {
        let lines = self.remote.as_ref().map_or(0, |meta| {
            reading::DAY_REST * i32::from(meta.day_start)
                + reading::UNREAD_REST * i32::from(meta.unread)
        });
        lines + transcript::OLDER_REST * i32::from(self.band)
    }
    /// The same of every line over the author's name.
    fn over_rest(&self, style: Type) -> i32 {
        let reply = !self.grouped && self.reply_line(style) == REPLY_LINE;
        let used = !self.grouped && self.used_command().is_some();
        self.divider_rest() + REPLY_REST * i32::from(reply) + USED_REST * i32::from(used)
    }
    /// The pixel in `t` that the parts of the block in row `i`, this one, are
    /// counted from: its top, moved by what the lines over the block are not
    /// whole by, so that the author's name is where the web has it.
    fn origin(&self, t: &Timeline, i: usize, style: Type) -> i64 {
        t.row_y_past(i, self.over_rest(style))
    }
    /// The padding that ends the block before this one, which the day
    /// heading and the unread line follow. A message that goes on a block
    /// has none.
    fn block_lead(&self, style: Type) -> u32 {
        let band = if self.band { transcript::OLDER_BAND } else { 0 };
        band + match self.private() {
            Some(private) => private.lead,
            None if self.grouped => 0,
            None => style.block,
        }
    }
    /// Room above the message's block: the block before it ends, then the
    /// day heading and the unread line.
    fn day_inset(&self, style: Type) -> u32 {
        self.block_lead(style) + self.divider_inset()
    }
    /// From the row's top to its `.msg-entry`: for a block's first message
    /// the block's padding, the reply line and the author line, then the
    /// line gap every message of a block has over it.
    fn head(&self, style: Type) -> u32 {
        if self.notice().is_some() {
            return self.day_inset(style);
        }
        self.day_inset(style)
            + style.gap
            + if self.grouped {
                0
            } else {
                style.block
                    + HEAD_LINE
                    + self.reply_line(style)
                    + if self.used_command().is_some() {
                        USED_LINE + style.gap
                    } else {
                        0
                    }
            }
    }
    /// The answered message over the block. One that leads to its message
    /// is as high as a finger needs where fingers are to be expected.
    fn reply_line(&self, style: Type) -> u32 {
        let opens = || self.wire().is_some_and(|m| m.reply_to.is_some());
        match self.reply {
            None => 0,
            Some(_) if style.touch && opens() => REPLY_TOUCH,
            Some(_) => REPLY_LINE,
        }
    }
    /// Where the block's own lines start, inside its padding: the reply
    /// line, then the face beside the command line and the author's name.
    fn head_top(&self, style: Type) -> u32 {
        self.day_inset(style) + if self.grouped { 0 } else { style.block }
    }
    /// The author's face, 2 px down to sit on the name's line.
    fn face_top(&self, style: Type) -> u32 {
        self.head_top(style) + self.reply_line(style) + 2
    }
    /// The author's name and the time beside it.
    fn author_top(&self, style: Type) -> u32 {
        self.head_top(style)
            + self.reply_line(style)
            + if self.used_command().is_some() {
                USED_LINE + style.gap
            } else {
                0
            }
    }
    /// The entry's padding over the message and the pin marker above it.
    fn entry_lead(&self) -> u32 {
        2 + if self.pinned() { PIN_LINE } else { 0 }
    }
    /// Where the message's text starts, from the row's top.
    fn body_top(&self, style: Type) -> u32 {
        self.head(style) + self.entry_lead()
    }
    fn pinned(&self) -> bool {
        self.remote
            .as_ref()
            .and_then(|m| m.raw.as_ref())
            .is_some_and(|m| m.pinned_at.is_some())
    }
    fn name(&self) -> &str {
        self.remote
            .as_ref()
            .map_or(PEOPLE[self.author].0, |m| &m.name)
    }
    /// A notice of the server itself, which nobody wrote.
    fn system(&self) -> bool {
        self.remote
            .as_ref()
            .is_some_and(|m| m.author_id == "system")
    }
    fn own(&self) -> bool {
        self.remote.as_ref().map_or(self.author == 4, |m| m.own)
    }
    fn has_id(&self, id: &str) -> bool {
        self.remote.as_ref().is_some_and(|m| m.id == id)
    }
    fn id(&self, i: usize) -> String {
        self.remote
            .as_ref()
            .map_or_else(|| i.to_string(), |m| m.id.clone())
    }

    /// What a conversation's row is besides its words; none on a channel's.
    fn private(&self) -> Option<&social::Private> {
        self.remote.as_ref()?.private.as_deref()
    }
    /// How tall the notice is that stands here instead of a message.
    fn notice(&self) -> Option<Tall> {
        self.private()?.notice
    }
    /// What ends a conversation under its last row.
    fn tail(&self) -> u32 {
        self.private().map_or(0, |p| p.tail)
    }

    /// How tall the row is laid out. Its lines may end between two pixels,
    /// which every row under it feels.
    fn height(&self, column: u32, style: Type) -> Tall {
        if let Some(notice) = self.notice() {
            let around = Tall::px(self.day_inset(style) + self.tail());
            return (around + notice).grown_parts(self.over_rest(style));
        }
        let body = match &self.edit {
            Some(edit) => Tall::px(edit.height()),
            None => self.body_tall(column, self.body_type(style)),
        };
        let around = self.body_top(style) + style.pad + self.tail();
        let whole = around + self.extra_height(column, style);
        let rest = self.over_rest(style) + self.material_rest(column, style);
        (body + Tall::px(whole)).grown_parts(rest)
    }
}

#[derive(Default)]
struct Draft {
    body: String,
    caret: usize,
    anchor: Option<usize>,
    /// This device could not keep the words or the files with them.
    unsaved: bool,
    view: editor::View,
    past: Option<Box<editor::Past>>,
    /// Whether it is written as code, and in which language.
    code: code::AsCode,
}
impl Draft {
    const fn new() -> Self {
        Self {
            body: String::new(),
            caret: 0,
            anchor: None,
            unsaved: false,
            view: editor::View::new(),
            past: None,
            code: code::AsCode::new(),
        }
    }
    /// Words brought back, to write on at their end.
    fn kept(text: &str) -> Self {
        Self {
            body: text.into(),
            caret: text.len(),
            ..Self::default()
        }
    }
    /// Words that are only here, which this device could not keep.
    fn unkept(&self) -> bool {
        self.unsaved && !self.body.is_empty()
    }
    /// What stands under a field with this draft: why its last message did
    /// not go, `refusal`, or that its words, or the `files` with them, are
    /// not kept here.
    fn told<'a>(&self, refusal: &'a str, files: bool) -> &'a str {
        if refusal.is_empty() && self.unsaved && (files || !self.body.is_empty()) {
            web!("pwa.draftFailed")
        } else {
            refusal
        }
    }
}

struct Room {
    messages: Vec<Row>,
    timeline: Timeline,
    draft: Draft,
    mode: Option<Mode>,
    /// Why the last message did not go, until the next one is written. See
    /// [Draft::told] for what stands under the field.
    refusal: String,
    /// When the draft goes out; without one it goes at once.
    send_at: Option<stellarr_client::chat_ops::agenda::clock::Timestamp>,
}

impl Room {
    /// Whether the reader is at the very end, which is then kept in view
    /// however the history grows.
    fn following(&self) -> bool {
        self.timeline.offset() == self.timeline.max_offset()
    }
    /// Changes what stands over a message: a day heading, the unread line,
    /// the button for older history. The first message in view keeps its
    /// words where they are, as the web holds the block and not the lines
    /// between two blocks (`scrollAnchor.ts`).
    fn set_lead(&mut self, i: usize, style: Type, change: impl FnOnce(&mut Row)) {
        let offset = self.timeline.offset();
        let held = !self.following() && self.timeline.visible().start == i;
        let row = &mut self.messages[i];
        // How tall it is, in 1/64 px, and the pixel its words are under.
        let lead = |row: &Row| {
            let whole = row.day_inset(style);
            let tall = 64 * whole as i32 + row.over_rest(style);
            let under = row.origin(&self.timeline, i, style) + i64::from(whole);
            (tall, under)
        };
        let before = lead(row);
        change(row);
        let after = lead(row);
        let height = self.timeline.tall(i);
        self.timeline
            .set_height(i, height.grown_parts(after.0 - before.0));
        if held {
            let moved = after.1 - before.1;
            self.timeline.scroll_to(offset.saturating_add_signed(moved));
        }
    }
}

pub struct ChatScene {
    pending_changes: stellarr_client::live::Changes,
    inbox_unread: u64,
    /// The inbox as it was read last, so that it opens with its rows.
    notices: Option<Box<stellarr_client::chat_ops::agenda::Inbox>>,
    /// Which of them are being marked read or deleted.
    marks: chat_ops::Marks,
    /// The author's scheduled messages, read at connect and after a
    /// reconnect and kept current by the rows the hub sends, for the bars
    /// over the fields, the inbox's tab and the scheduled lists.
    scheduled: Option<Vec<stellarr_client::chat_ops::agenda::Scheduled>>,
    /// The author's list is to be read.
    scheduled_stale: bool,
    /// While the author's list is wanted or being read, what the hub said
    /// meanwhile, applied again over the answer so the read cannot undo it.
    scheduled_heard: Option<Vec<stellarr_client::live::Queued>>,
    /// The address of the server signed in to.
    home: String,
    /// That server is older than the app expects, and the notice about it
    /// has not been closed.
    old_server: Option<old_server::OldServer>,
    /// The Discord import the person left running or unread, for the dialog
    /// to return to.
    discord_job: Option<String>,
    locale_choice: Option<language::Locale>,
    appearance: Appearance,
    account: settings_security::Pane,
    suggestions: suggestions::Suggestions,
    entries: transcript::Entries,
    panel: channel_panel::ChannelPanel,
    threads: channel_panel::Threads,
    /// Your own messages the server has not confirmed yet.
    outgoing: outgoing::Outgoing,
    typing: typing::Typing,
    emoji: social::EmojiPicker,
    pub voice: Option<stellarr_client::voice::Controller>,
    social: social::Panel,
    tools: chat_ops::Tools,
    activity: chat_ops::Activities,
    sheet: chat_ops::sheet::Sheet,
    /// The card over either settings that frames a chosen picture.
    crop: crop::Crop,
    gifs: gifs::Browser,
    /// The files waiting over the channels' fields.
    chips: composer::chips::Chips,
    tapes: composer::voice::Tapes,
    /// The schedule popover and send-later menu over the channel's field.
    timing: composer::later::Timing,
    images: images::Images,
    /// The videos and sound files that play in messages.
    clips: chat_ops::Clips,
    /// The providers' players in the cards of video links.
    players: chat_ops::Players,
    polls: chat_ops::Polls,
    /// The newest copies of the events on its cards.
    meetings: chat_ops::Meetings,
    /// The bots' commands this reader gave, and the notices they became.
    given: chat_ops::given::Given,
    rooms: Vec<Room>,
    live: Option<live::Session>,
    active: usize,
    geometry: Geometry,
    focus: Focus<Control>,
    pointer: Option<(i32, i32)>,
    voice_press: Option<Control>,
    shell: Shell,
    action: Option<Action>,
    preedit: String,
    clicks: editor::Clicks,
    /// A wheel's or a key's scroll easing to its target.
    smooth: smooth::Smooth,
    blink: editor::Blink,
    field_menu: field_menu::FieldMenu,
    /// Its paste was chosen, which the app carries out.
    pastes: bool,
    code_menu: Option<inline::CodeMenu>,
    code_thumb: Option<inline::CodeThumb>,
    code_turning: Option<inline::Turning>,
    picked: select::Picked,
    /// Whom an `@name` in a message calls on.
    people: inline::People,
    updates: updates::Updates,
    translations: translation::Translations,
}

impl ChatScene {
    pub fn new(width: u32, height: u32, rows: usize) -> Self {
        let geometry = Geometry::new(
            width,
            height,
            if width >= 1440 {
                Members::Open
            } else {
                Members::Folded
            },
            false,
            0,
        );
        let rooms = (0..4)
            .map(|id| {
                let messages = fixture::messages(id, rows);
                let heights: Vec<_> = messages
                    .iter()
                    .map(|r| r.height(geometry.column(), Type::default()))
                    .collect();
                Room {
                    messages,
                    timeline: Timeline::new(&heights, geometry.viewport.height)
                        .padded(geometry.around(Type::default())),
                    draft: Draft::default(),
                    mode: None,
                    refusal: String::new(),
                    send_at: None,
                }
            })
            .collect();
        let mut scene = Self {
            pending_changes: Default::default(),
            inbox_unread: 0,
            notices: None,
            marks: Default::default(),
            scheduled: None,
            scheduled_stale: false,
            scheduled_heard: None,
            home: String::new(),
            old_server: None,
            discord_job: None,
            locale_choice: None,
            appearance: Appearance::initial(),
            account: Default::default(),
            suggestions: Default::default(),
            entries: Default::default(),
            panel: Default::default(),
            threads: Default::default(),
            outgoing: Default::default(),
            typing: Default::default(),
            emoji: Default::default(),
            live: None,
            voice: None,
            social: Default::default(),
            tools: Default::default(),
            activity: Default::default(),
            sheet: Default::default(),
            crop: Default::default(),
            gifs: Default::default(),
            chips: Default::default(),
            tapes: Default::default(),
            timing: Default::default(),
            images: Default::default(),
            clips: Default::default(),
            players: Default::default(),
            polls: Default::default(),
            meetings: Default::default(),
            given: Default::default(),
            rooms,
            geometry,
            active: 1,
            focus: Focus::default(),
            pointer: None,
            voice_press: None,
            shell: Shell::demo(),
            action: None,
            preedit: String::new(),
            clicks: Default::default(),
            smooth: Default::default(),
            blink: Default::default(),
            field_menu: Default::default(),
            pastes: false,
            code_menu: None,
            code_thumb: None,
            code_turning: None,
            picked: Default::default(),
            people: Default::default(),
            updates: Default::default(),
            translations: Default::default(),
        };
        // Account for toolbar space and wrapped placeholders on the first frame.
        scene.resize(width, height);
        scene
    }

    fn room(&self) -> &Room {
        &self.rooms[self.active]
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) != (self.geometry.w, self.geometry.h) {
            self.cancel_rail_drag();
            self.shell.menu = None;
            self.close_channel_menu();
            self.field_menu.close();
        }
        if width >= 768 {
            self.shell.drawer = false;
        }
        let mut next = Geometry::new(
            width,
            height,
            self.members_at(width),
            self.shell.search,
            self.reply_bar(width),
        );
        // Your own activity's row and the call's dock sit between the room
        // list and the account row. This is the server rail's, kept while
        // the messages side is open and while its drawer is shut; the other
        // rail measures its own live.
        next.rail.height = next.rail.height.saturating_sub(self.rail_foot());
        next.compact_actions = self.live.is_some() && width < 768;
        next.measure = self.appearance.style.line();
        next.bar = self.geometry.bar;
        if self.header_gone() {
            next.without_header();
        }
        if !self.room_in_call() {
            self.panel.constrain(&mut next);
            self.place_old_server(&mut next);
        }
        self.shell.stage.laid_out = self.stage_shown();
        if self.panel.reading() {
            next.viewport.height = height.saturating_sub(next.viewport.y as u32);
        } else {
            self.grow_field(&mut next);
        }
        next.viewport.height = next.viewport.height.saturating_sub(self.typing.height());
        next.viewport.height = next.viewport.height.saturating_sub(self.waiting_reserve());
        let strip = self.channel_time_strip_at(next.field);
        next.viewport.height = next.viewport.height.saturating_sub(strip);
        let touch = self.compact_composer(&next);
        let chips = self.chip_strip_at(next.field, next.viewport.y, touch);
        next.viewport.height = next.viewport.height.saturating_sub(chips.height);
        // The web's rules for narrow, small and touched windows.
        let style = self.appearance.style;
        let style = style.within(controls::Screen {
            w: width,
            h: height,
            ..self.screen()
        });
        let turned = std::mem::replace(&mut self.appearance.style, style) != style;
        let again = turned || next.column() != self.geometry.column();
        let wider = next.across() != self.geometry.across();
        self.geometry = next;
        self.pad_rooms();
        if !again {
            for room in &mut self.rooms {
                let height = self.geometry.viewport.height;
                room.timeline.set_viewport_height(height);
            }
        }
        self.resize_security();
        if wider || turned {
            self.fit_inline_edit();
        }
        if again {
            self.measure_rooms();
        }
        self.fit_room();
        // A taller window, or the column of faces, may end the list sooner.
        self.shell.roster_y = self.shell.roster_y.min(self.roster_limit());
        self.reflow_thread();
        self.reflow_panel();

        self.focus.pressed = None;
        self.settle_talk();
        self.refresh();
    }

    pub fn scroll_by(&mut self, delta: i64) {
        self.rooms[self.active].timeline.scroll_by(delta);
        self.scrolled();
    }

    /// The messages side is on screen, with no settings over it.
    fn direct_in_front(&self) -> bool {
        self.social.open && !self.appearance.open
    }
    pub fn cursor(&self) -> Cursor {
        let over = self.cursor_over();
        // A field's scrollbar has the arrow, as in a browser.
        let bar = self.lit_field_bar(over);
        bar.map_or(over, |_| Cursor::Default)
    }
    /// The cursor of what lies under the pointer.
    fn cursor_over(&self) -> Cursor {
        if let Some(cursor) = self.restart_cursor().filter(|_| !self.consent_open()) {
            return cursor;
        }
        if let Some(cursor) = self.field_menu_cursor() {
            return cursor;
        }
        if self.dragging_rail() {
            return Cursor::Grabbing;
        }
        if self.pick_dragging() {
            return Cursor::Text;
        }
        if let Some(cursor) = self
            .person_menu_cursor()
            .or_else(|| self.activity_cursor())
            .or_else(|| self.pop_cursor())
        {
            return cursor;
        }
        if self.banner_hover() || self.call_hit().is_some() {
            return Cursor::Pointer;
        }
        if self.gallery_open() {
            return self.gallery_cursor();
        }
        if self.gifs.open() {
            return Cursor::Pointer;
        }
        if let Some(cursor) = self.crop_cursor() {
            return cursor;
        }
        if let Some(cursor) = self.account_cursor() {
            return cursor;
        }
        if let Some(cursor) = self.agenda_cursor() {
            return cursor;
        }
        if self.appearance.open && !self.tools.is_open() {
            let step = self.security_cursor().or_else(|| self.encryption_cursor());
            let own = step.or_else(|| self.profile_cursor());
            return own.unwrap_or(self.appearance.cursor());
        }
        if self.importing() {
            return self.import_cursor();
        }
        if self.sheet.open && !self.tools.is_open() {
            return self.server_sheet_cursor();
        }
        let over = self.ask_cursor().or_else(|| self.inbox_cursor());
        if let Some(cursor) = over.or_else(|| self.card_cursor()) {
            return cursor;
        }
        if let Some(cursor) = self.emoji.field().and_then(|_| self.emoji.cursor()) {
            return cursor;
        }
        if self.direct_in_front() {
            let question = self.private_question_cursor();
            let over = question.or_else(|| self.command_cursor());
            let over = over.or_else(|| self.chip_cursor());
            let over = over.or_else(|| self.social.cursor());
            return over.unwrap_or_else(|| self.pick_cursor(select::List::Private));
        }
        let over = self.command_cursor().or_else(|| self.chip_cursor());
        let over = over.or_else(|| self.player_cursor());
        if let Some(cursor) = over.or_else(|| self.panel_cursor()) {
            return cursor;
        }
        match self.focus.hovered {
            Some(Control::Input | Control::Query | Control::EditField(_)) => Cursor::Text,
            Some(Control::Picture(..)) => Cursor::ZoomIn,
            Some(Control::RowAt(_)) if !self.head_opens() => self.pick_cursor(select::List::Front),
            Some(c) if self.carriable(c) => match self.focus.pressed {
                Some(pressed) if pressed == c => Cursor::Grabbing,
                _ => Cursor::Grab,
            },
            Some(c) if c.rests() || self.preview_rests(c) => Cursor::Default,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }

    /// Apply one input. True requests a redraw even for the final stationary frame.
    pub fn event(&mut self, event: Event, now_ms: u64) -> bool {
        let event = self.far_in_words(event);
        self.clicks.hear(&event, now_ms);
        self.shell.turning.hear(&event, now_ms);
        if let Some(redraw) = self.field_menu_event(&event, now_ms) {
            // The presses it takes are not the first of any in a field.
            self.clicks.forget();
            return redraw;
        }
        // Files held over the window have landed, taken or not.
        let landed = matches!(event, Event::Drop(_)) && std::mem::take(&mut self.chips.hover);
        self.note_input(&event);
        self.note_caret(&event, now_ms);
        if matches!(event, Event::Up | Event::Blur) {
            self.field_bar_let_go()
        }
        self.enter_field();
        if matches!(event, Event::Down) {
            self.leave_field();
        }
        let spot = self.row_spot();
        // The members list shows how far it is scrolled under the pointer.
        let listed = self.over_people();
        let pressed = matches!(event, Event::Down);
        let used = pressed || matches!(event, Event::Secondary);
        if used {
            self.hush_titles(pressed)
        }
        let let_go = matches!(event, Event::Up | Event::Leave | Event::Blur);
        let picked = self.pick_follow(&event, now_ms);
        let yields = match event {
            Event::Extend(_) if self.pick_has_keys() => None,
            Event::Down
            | Event::Extend(_)
            | Event::Text(_)
            | Event::Tab { .. }
            | Event::Key(Key::SelectAll) => Some(true),
            Event::Secondary => Some(false),
            _ => None,
        };
        // The page knows what a move over it changes. What lies over the page
        // does not say, so its moves are all drawn, and the one that leaves it.
        let moves = matches!(event, Event::Move(..));
        let leaves = matches!(event, Event::Leave);
        let over = self.window_over();
        let paged = self.shell.page_pointed;
        self.shell.page_pointed &= !(moves || leaves);
        let redraw = self.handle_event(event, now_ms)
            || landed
            || picked
            || listed != self.over_people()
            || (moves || leaves) && !paged
            || moves && !self.shell.page_pointed;
        if over && !self.window_over() {
            // It closed, and the pointer rests on the page under it.
            self.point_page()
        }
        if pressed {
            self.begin_turning(now_ms)
        }
        let redraw = self.activity_pointed() || redraw;
        let redraw = self.title_pointed() || redraw;
        self.unhush_titles(let_go);
        if let Some(field) = yields {
            self.pick_yield(field);
        }
        self.follow_field();
        self.settle_side();
        self.follow_talk();
        self.settle_emoji();
        self.settle_tape();
        self.settle_call_view();
        let redraw = redraw || spot != self.row_spot();
        self.place_activity();
        self.follow_voice_pane();
        self.settle_voice();
        self.follow_players(used) || redraw
    }
    /// Gives an open dialog its input. False leaves it to what lies under
    /// it: a press beside the inbox or the soundboard closes them and still
    /// lands, on what the pointer has come to since.
    fn dialog_event(&mut self, event: &Event, now_ms: u64) -> bool {
        let open = self.tools.is_open();
        if self.tools_event(event) {
            return true;
        }
        if open && !self.tools.is_open() {
            self.catch_up_pointer(now_ms)
        }
        false
    }
    /// What closed under the pointer heard its moves: it is over something
    /// else now.
    fn catch_up_pointer(&mut self, now_ms: u64) {
        if let Some((x, y)) = self.pointer {
            self.handle_event(Event::Move(x, y), now_ms);
        }
    }
    fn handle_event(&mut self, event: Event, now_ms: u64) -> bool {
        use Control::*;
        if self.call_key(&event)
            || self.pointer_event(&event)
            || self.escape_event(&event, now_ms)
            || self.ring_key(&event)
            || self.consent_event(&event)
            || self.restart_event(&event)
        {
            return true;
        }
        match event {
            Event::Wheel(delta) => return self.wheel(delta, false, now_ms),
            Event::WheelAside(delta) => return self.wheel(delta, true, now_ms),
            Event::WheelPage(pages) => return self.wheel_page(pages, now_ms),
            Event::Fling { at, velocity } => return self.fling(at, velocity, now_ms),
            _ => {}
        }
        if self.menu_event(&event) {
            return true;
        }
        if self.activity_event(&event, now_ms) {
            return true;
        }
        if self.banner_event(&event)
            || self.voice_event(&event)
            || self.stage_fullscreen() && self.call_view_event(&event, now_ms)
            || self.gallery_event(&event)
            || self.clip_viewer_event(&event)
            || self.full_player_event(&event)
        {
            return true;
        }
        if self.gif_event(&event, now_ms) {
            return true;
        }
        if self.crop_event(&event) {
            return true;
        }
        let Some(event) = self.account_event(event, now_ms) else {
            return true;
        };
        if self.appearance.open && !self.tools.is_open() {
            self.settings_event(event, now_ms);
            return true;
        }
        if self.import_event(&event, now_ms) {
            return true;
        }
        if !self.tools.is_open() && !self.appearance.open && self.server_sheet_event(&event, now_ms)
        {
            return true;
        }
        if self.direct_in_front() {
            if !self.tools.is_open() && self.dm_later_lets_by(&event) {
                self.catch_up_pointer(now_ms)
            }
            if !self.timing_open() && self.field_emoji_event(&event) {
                return true;
            }
            if self.code_bar_drag(&event)
                || self.code_menu_event(&event, now_ms)
                || self.code_list_event(&event, now_ms)
            {
                return true;
            }
            // A dialog this side opened lies over it and takes its input:
            // the scheduled list, the inbox.
            if self.tools.is_open() {
                if let Some(beside) = self.beside_inbox(&event) {
                    self.social_event(beside, now_ms);
                }
                if self.dialog_event(&event, now_ms) {
                    return true;
                }
            }
            if self.launcher_event(&event) {
                return true;
            }
            // A person's card takes the keyboard until it closes, and the
            // pointer where it is.
            if !self.card_event(&event)
                && !self.call_view_event(&event, now_ms)
                && !(self.talk_reachable() && (self.pick_copy(&event) || self.pick_extend(&event)))
                && !self.code_turn(&event, now_ms)
                && !self.code_key(&event, now_ms)
            {
                self.social_event(event, now_ms);
            }
            return true;
        }
        if self.card_event(&event) {
            return true;
        }
        if self.no_text() {
            if matches!(event, Event::Drop(_)) {
                return false;
            }
            if matches!(self.focus.focused, Some(Input | Query)) {
                self.focus.focused = None;
            }
        }
        if self.channel_later_lets_by(&event) {
            self.catch_up_pointer(now_ms)
        }
        if self.channel_timing_event(&event) {
            return true;
        }
        if self.field_emoji_event(&event) {
            return true;
        }
        if self.entry_layer_event(&event, now_ms) {
            return true;
        }
        if self.dialog_event(&event, now_ms)
            || self.command_event(&event, now_ms)
            || self.people_event(&event, now_ms)
        {
            return true;
        }
        // Before the press lands, on whatever takes it.
        if matches!(event, Event::Down) {
            self.close_popovers_outside()
        }
        if matches!(event, Event::Down | Event::Secondary) {
            // What lay between is gone, though the pointer has not moved.
            self.shell.page_pointed = self.pointer.is_some()
        }
        if self.carry_channel_chip(&event) || self.player_event(&event) {
            return true;
        }
        if self.rail_drag(&event, now_ms)
            || self.call_view_event(&event, now_ms)
            || self.raise_menu(&event)
            || self.raise_message_menu(&event)
        {
            return true;
        }
        if matches!(event, Event::Key(Key::Find))
            && !self.no_text()
            && !self.overlay()
            && !self.shell.drawer
            && !self.suggesting()
        {
            if self.shell.search {
                self.focus.focused = Some(Control::Query);
            } else {
                self.activate(Control::Search);
            }
            return true;
        }
        if self.pick_copy(&event)
            || self.pick_extend(&event)
            || self.clip_event(&event)
            || self.code_turn(&event, now_ms)
            || self.code_key(&event, now_ms)
        {
            return true;
        }
        if self.channel_panel_event(&event, now_ms) {
            return true;
        }
        let event = if self.focus.focused == Some(Input)
            && self.room().draft.is_code()
            && self.preedit.is_empty()
        {
            let Some(event) = self.code_typed(event) else {
                return true;
            };
            event
        } else {
            event
        };
        let event = if matches!(event, Event::Key(Key::Submit)) {
            Event::Key(Key::Enter)
        } else {
            event
        };
        if self.inline_edit_event(&event) {
            return true;
        }
        let body_changed = match event {
            Event::Text(_) => true,
            Event::Key(
                Key::Cut
                | Key::Undo
                | Key::Redo
                | Key::Bold
                | Key::Italic
                | Key::Strike
                | Key::Code,
            ) => true,
            Event::Key(key) => key.erases(),
            _ => false,
        };
        let focused = self.focus.focused;
        let editing = matches!(focused, Some(Input | Query));
        match event {
            Event::Move(..) | Event::Leave => {
                self.pointer = if let Event::Move(x, y) = event {
                    Some((x, y))
                } else {
                    None
                };
                if let Some(EditField(i)) = self.focus.pressed
                    && self.pointer.is_some()
                {
                    self.point_inline_edit(i, true);
                    return true;
                }
                if editing
                    && self.focus.pressed == focused
                    && let Some((x, y)) = self.pointer
                {
                    self.point_editor(x, y, true);
                    return true;
                }
                self.shell.page_pointed = self.pointer.is_some();
                let hit = self.hit();
                let seen = self.bars_changed() | self.range_pointed();
                if self.focus.hovered == hit {
                    return seen || self.spot_moved();
                }
                self.focus.hovered = hit;
                // A rail row shows its cog under the pointer and moves its
                // toggle aside, and a message its toolbar, so the pointer may
                // be on another of them now.
                if matches!(hit, Some(Channel(_) | Voice(_) | ThreadList(_) | RowAt(_))) {
                    self.focus.hovered = self.hit();
                }
            }
            Event::Down => {
                self.point_page();
                self.focus.press();
                if self.focus.pressed.is_some_and(Control::rests) {
                    (self.focus.focused, self.focus.pressed) = (None, None);
                }
                if matches!(self.focus.pressed, Some(RowAt(_))) {
                    if self.code_bar_press(select::List::Front) {
                        self.focus.pressed = None;
                    } else {
                        self.pick_press(select::List::Front);
                    }
                }
                if matches!(self.focus.focused, Some(Input | Query))
                    && let Some((x, y)) = self.pointer
                {
                    self.point_editor(x, y, false);
                }
                if let Some(EditField(i)) = self.focus.pressed {
                    self.point_inline_edit(i, false)
                }
            }
            Event::Up => {
                self.point_page();
                if let Some(c) = self.focus.release()
                    && !matches!(c, Input | Query)
                {
                    self.activate(c);
                }
            }
            // As in a browser, the window losing focus ends a press and a
            // hover and an unfinished composition, but the field or control
            // that had the keyboard has it again on return.
            Event::Blur => {
                self.focus.hovered = None;
                self.focus.pressed = None;
                self.pointer = None;
                self.preedit.clear();
            }
            Event::Tab { reverse } => {
                self.focus.pressed = None;
                let next = match focused {
                    // A recording took the place of the button that began it,
                    // and the keys go on from there, as in a browser.
                    None if self.taping() => {
                        let first = Some(Tape(composer::voice::Knob::Drop));
                        if reverse {
                            self.next(first, true)
                        } else {
                            first
                        }
                    }
                    _ => self.next(focused, reverse),
                };
                // Past the ring's end come the channel's panel and a call
                // that rings, in this order. They may be all there is.
                let wrapped =
                    next.is_none() || focused.is_some() && next == self.next(None, reverse);
                let further = wrapped
                    && if reverse {
                        self.tab_into_ring(true) || self.tab_into_panel(true)
                    } else {
                        self.tab_into_panel(false) || self.tab_into_ring(false)
                    };
                if !further {
                    self.focus_shown(next);
                }
            }
            Event::Scroll(delta) => {
                if self.roll_field(delta, false) || self.roll_inline_edit(delta) {
                    return true;
                }
                if self.scroll_panel(delta) {
                    self.refresh();
                    return true;
                }
                self.stop_glide();
                let before = self.room().timeline.offset();
                self.scroll_by(delta);
                self.refresh();
                return before != self.room().timeline.offset();
            }
            Event::Aside(delta) => return self.roll_field(delta, true),
            Event::Preedit(value) if editing => self.preedit = value,
            Event::Text(mut value) if editing => {
                self.preedit.clear();
                let field = focused == Some(Input);
                value = self.editor().taken(&value);
                if !field {
                    value = value.replace('\n', " ");
                }
                if !value.is_empty() {
                    let pos = self.editor().selection().start;
                    let draft = self.editor_mut();
                    if field {
                        draft.remember()
                    }
                    draft.write(&value);
                    if focused == Some(Input)
                        && self.editor().caret == pos + value.len()
                        && self.editor().anchor.is_none()
                    {
                        self.typed(now_ms);
                    }
                }
            }
            // Space presses what has the keyboard, as in a browser; a link
            // takes Enter alone.
            Event::Text(t) if t == " " => match focused {
                Some(Control::Words(_, inline::stops::Stop::Link(_))) | None => return false,
                Some(Control::Preview(i, k)) if self.preview_links(&self.front(), i, k) => {
                    return false;
                }
                Some(c) => self.activate(c),
            },
            Event::Extend(key) if editing => self.edit_key(key, true),
            Event::Key(Key::Escape) => {
                self.escape_shell();
                self.focus.pressed = None;
            }
            Event::Key(_) if !self.preedit.is_empty() => return false,
            Event::Key(Key::Enter) => {
                if let Some(c) = focused {
                    self.activate(c)
                }
            }
            Event::Key(Key::PageUp) => {
                self.key_scroll(-smooth::page_step(self.geometry.viewport.height), now_ms)
            }
            Event::Key(Key::PageDown) => {
                self.key_scroll(smooth::page_step(self.geometry.viewport.height), now_ms)
            }
            Event::Key(Key::Up) if focused == Some(Input) && self.edit_last_on_up() => {}
            Event::Key(key) if editing => self.edit_key(key, false),
            Event::Key(Key::SelectAll) => return self.pick_all(),
            Event::Key(Key::Up) => self.key_scroll(-smooth::LINE_STEP, now_ms),
            Event::Key(Key::Down) => self.key_scroll(smooth::LINE_STEP, now_ms),

            Event::Key(Key::Home) => self.key_scroll(i64::MIN, now_ms),
            Event::Key(Key::End) => self.key_scroll(i64::MAX, now_ms),
            _ => return false,
        }
        if body_changed && focused == Some(Input) {
            let room = &mut self.rooms[self.active];
            room.refusal.clear();
            self.relayout();
        }
        if self.focus.focused != focused {
            self.preedit.clear()
        }
        if self.focus.focused == Some(Query) && self.shell.last_query != self.shell.query.body {
            self.shell.last_query = self.shell.query.body.clone();
            self.find(false, true);
        }
        true
    }
    /// The settings' checks bring a level and a picture as they run, and the
    /// devices they show come and go. True when there is something to show.
    fn ask_checks(&mut self, now_ms: u64) -> bool {
        let checks = self.voice.as_mut().map(|v| v.poll_checks());
        let (changed, next) = checks.unwrap_or_default();
        self.shell.probe_due = next.map(|ms| now_ms + ms);
        changed
    }
    /// When to [ChatScene::recheck] next.
    pub fn next_check(&self) -> Option<u64> {
        let due = [self.shell.probe_due, self.clip_deadline()];
        due.into_iter().flatten().min()
    }
    /// Follows what is due to be looked at again and often brings nothing to
    /// see, so no frame is spent on it. True when the main window has
    /// something to show.
    pub fn recheck(&mut self, now_ms: u64) -> bool {
        let due = |at: Option<u64>| at.is_some_and(|at| at <= now_ms);
        let checked = due(self.shell.probe_due) && self.ask_checks(now_ms);
        let played = due(self.clip_deadline()) && self.clip_tick(now_ms) && self.clips_in_sight();
        checked || played
    }
    /// [ChatScene::advance]; true when it did anything.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        self.advance(now_ms) != Advance::default()
    }
    /// Brings the scene to `now_ms`, once for a frame of whichever window
    /// draws first then.
    pub fn advance(&mut self, now_ms: u64) -> Advance {
        if let Some(on) = self.clicks.next_move(now_ms) {
            self.event(on, now_ms);
        }
        let scrolling = self.smooth_tick(now_ms) | self.clicks.leads_on();
        self.fit_room();
        self.expire_typing(now_ms);
        self.animate_gallery(now_ms);
        self.tick_gifs(now_ms);
        self.settle_talk();
        self.tick_stills(now_ms);
        self.tick_faces();
        self.tick_translations();
        self.follow_voice_pane();
        self.settle_board();
        let checked = self.ask_checks(now_ms);
        self.sound_tick(now_ms);
        self.invite_tick(now_ms);
        self.memo_tick(now_ms);
        self.events_tick(now_ms);
        self.tick_reading(now_ms);
        let moving =
            self.rail_tick(now_ms) | self.sheet_tick(now_ms) | self.pick_tick(now_ms) | scrolling;
        let changed = checked
            | self.call_tick(now_ms)
            | self.account_tick(now_ms)
            | self.settings_tick(now_ms)
            | self.activity_tick(now_ms)
            | self.clip_tick(now_ms)
            | self.settle_players()
            | self.tick_tape(now_ms)
            | self.guess_tick(now_ms)
            | self.poll_tick(now_ms)
            | self.turning_tick(now_ms)
            | self.event_tick(now_ms)
            | self.saves_tick(now_ms);
        let (stage, apart) = (self.stage_tick(now_ms), self.parked());
        let scrolled = self.popout_tick(now_ms);
        Advance {
            moving,
            main: changed || stage && !apart,
            stage: stage && apart || scrolled,
        }
    }
}

/// What [ChatScene::advance] did. What moves by the surface's own clock is
/// not among it: each window knows that of itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Advance {
    /// Something in the main window is on its way and wants the next frame.
    pub moving: bool,
    /// The main window shows something else now, for this frame to draw.
    pub main: bool,
    /// So does the stage's own window.
    pub stage: bool,
}

#[cfg(test)]
mod tests;
