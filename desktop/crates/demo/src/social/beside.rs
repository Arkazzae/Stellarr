//! What stands beside a conversation's call, as `UiProvider`'s `callSide`
//! and `DmChatPanel` have it on web: the conversation itself or the other
//! person's profile, one at a time, in the side column from 1024 px up and
//! in a drawer over the call below that.
//!
//! The call has the conversation's room, so its messages and its field are
//! on screen only while the chat is open. They are the same ones: this file
//! says where they stand, and everything that draws or reads them goes on
//! working in `social_area`. What arrives meanwhile stays unread, and the
//! chat's button in the header counts it.
use super::*;
use crate::controls::turning;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Pose};
use stellarr_ui::text::{Face, centred_in};

type Controls = Vec<(Button, Rect, &'static str)>;
/// `--cp-w`, the width of the chat's column and of its drawer.
pub(super) const CHAT: i32 = 320;
/// From this width up the side is a column, below it a drawer.
const COLUMN_FROM: u32 = 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side {
    Chat,
    Profile,
}
/// Where the conversation's messages and field stand.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Place {
    /// In the room, as always outside a call.
    #[default]
    Room,
    Column,
    Drawer,
    /// The call has the room and its chat is shut.
    Away,
}
struct Choice {
    /// The conversation whose call it was made in.
    room: String,
    /// Made while the side was a drawer. Crossing the breakpoint hides the
    /// choice and coming back shows it again.
    drawer: bool,
    side: Side,
}
/// The side of the call this device is in. It outlives the messages panel,
/// which starts afresh each time it opens, and ends with the call.
#[derive(Default)]
pub(crate) struct Beside {
    choice: Option<Choice>,
    /// The chat's field has the keyboard. Opening the chat does not take it,
    /// as on web, so a talk key goes on working.
    keys: bool,
    /// Nothing gave the conversation's field the keyboard since it came into
    /// the room.
    pub(super) rests: bool,
    /// Where the messages were when last looked at.
    place: Place,
    /// The conversation whose messages arrived out of sight.
    unseen: Option<String>,
}

impl ChatScene {
    /// The call of the conversation on screen has its room.
    pub(crate) fn call_has_room(&self) -> bool {
        self.social.open && self.stage_shown()
    }
    fn side_is_drawer(&self) -> bool {
        self.geometry.w < COLUMN_FROM
    }
    /// The call's room: the conversation's under its header, less what stands
    /// beside it.
    pub(crate) fn dm_call_room(&self) -> Rect {
        let (x, end) = self.room_span();
        let head = if self.header_gone() { 0 } else { room::HEAD };
        let h = self.geometry.h.saturating_sub(head as u32);
        Rect::new(x, head, (end - x).max(0) as u32, h)
    }
    /// Something of this side lies over the call and takes the input first.
    pub(crate) fn dm_call_covered(&self) -> bool {
        self.dm_dialog_open() || self.overlay_open() || self.rail_only()
    }
    /// Something of this side that Escape closes before cinema: a step's
    /// card, a question, a picker or a menu.
    pub(crate) fn dm_dialog_open(&self) -> bool {
        let p = &self.social;
        p.security.is_some()
            || p.later.when.is_some()
            || p.later.menu.is_some()
            || p.friends.ask.is_some()
            || p.friends.menu.is_some()
            || self.dm_menu_open()
            || self.dm_sheet_open()
    }
    /// The conversation on this side whose call is on opens, as its row in
    /// the rail opens it. False while something here has to end first.
    pub(crate) fn go_to_conversation(&mut self, id: String) -> bool {
        let p = &mut self.social;
        if self.action.is_some() || p.open && (p.pending || p.security.is_some()) {
            return false;
        }
        let list = std::mem::take(&mut p.list);
        self.open_social();
        self.social.list = list;
        self.action = Some(Action::Social(Op::Read(id, None)));
        true
    }
    /// The conversations' drawer goes from over the call.
    pub(crate) fn dm_close_drawer(&mut self) {
        self.social.home.drawer = false;
    }
    /// The keyboard is on this side's own controls or in one of its fields.
    pub(crate) fn dm_has_keys(&self) -> bool {
        self.social.home.focus.is_some() || self.social_typing()
    }
    /// The call takes the keyboard from this side.
    pub(crate) fn dm_drop_keys(&mut self) {
        self.social.home.focus = None;
        self.social.home.find = false;
        self.shell.beside.keys = false;
    }
    /// The pointer went over the call.
    pub(crate) fn dm_pointer_left(&mut self) {
        self.social.hover = None;
    }
    /// What stands beside the call now.
    pub(super) fn call_side(&self) -> Option<Side> {
        let c = self.shell.beside.choice.as_ref()?;
        (self.call_has_room()
            && !self.shell.stage_full
            && !self.cinema_here()
            && c.drawer == self.side_is_drawer()
            && self.social.current().is_some_and(|d| d.id == c.room))
        .then_some(c.side)
    }
    pub(super) fn chat_open(&self) -> bool {
        self.call_side() == Some(Side::Chat)
    }
    pub(super) fn talk_place(&self) -> Place {
        if !self.call_has_room() {
            Place::Room
        } else if !self.chat_open() {
            Place::Away
        } else if self.side_is_drawer() {
            Place::Drawer
        } else {
            Place::Column
        }
    }
    /// The conversation's messages are on screen, so they count as read.
    pub(crate) fn talk_shown(&self) -> bool {
        self.talk_place() != Place::Away
    }
    pub(super) fn chat_drawer(&self) -> bool {
        self.talk_place() == Place::Drawer
    }
    /// Something lies over the conversation. The chat's own drawer carries
    /// it instead.
    pub(super) fn talk_covered(&self) -> bool {
        self.overlay_open() && !self.chat_drawer()
    }
    /// What the chat's column takes from the room.
    pub(super) fn chat_width(&self) -> i32 {
        if self.talk_place() == Place::Column {
            CHAT
        } else {
            0
        }
    }
    /// The chat's panel, while it is open.
    pub(super) fn chat_rect(&self) -> Option<Rect> {
        matches!(self.talk_place(), Place::Column | Place::Drawer).then(|| self.chat_panel())
    }
    /// Where the panel stands when it is open.
    fn chat_panel(&self) -> Rect {
        let w = self.geometry.w as i32;
        let width = if self.phone() {
            CHAT.min(w - 56).max(0)
        } else {
            CHAT
        };
        let h = self.geometry.h;
        Rect::new(w - width, 0, width as u32, h)
    }
    /// The messages' and the field's left edge and width.
    pub(super) fn talk_span(&self) -> (i32, u32) {
        let side = self.field_side();
        match self.chat_rect() {
            // The column's edge line pushes what is in it over by its own
            // width, as on web.
            Some(r) => (
                r.x + self.chat_edge() + side,
                r.width.saturating_sub(2 * side as u32),
            ),
            None => {
                let (x, end) = self.room_span();
                (x + side, (end - x - 2 * side).max(0) as u32)
            }
        }
    }
    /// What `.composer` keeps free on both sides of the field.
    pub(super) fn field_side(&self) -> i32 {
        if self.chat_rect().is_some() || self.geometry.w < 360 {
            12
        } else if self.phone() {
            16
        } else {
            20
        }
    }
    /// The chat's button and the name in the header: what is open there
    /// closes, anything else gives its place up.
    pub(super) fn toggle_side(&mut self, side: Side) {
        let open = self.call_side() == Some(side);
        let drawer = self.side_is_drawer();
        let Some(room) = self.social.current().map(|c| c.id.clone()) else {
            return;
        };
        self.shell.beside.choice = (!open).then_some(Choice { room, drawer, side });
        self.shell.beside.keys = false;
        self.settle_side();
    }
    /// The side's close button, its scrim and Escape.
    pub(super) fn close_side(&mut self) {
        self.shell.beside.choice = None;
        self.shell.beside.keys = false;
        self.settle_side();
    }
    /// Typing goes to the conversation's field while nothing else holds the
    /// focus. As on web, it takes a press on the field, or Tab, first, and
    /// an open drawer took the focus with the press that opened it. A step's
    /// card over either has the code's field.
    pub(super) fn field_has_keys(&self) -> bool {
        match self.talk_place() {
            Place::Room => {
                let rests = self.shell.beside.rests || self.floating() || self.rail_only();
                self.social.security.is_some() || !rests
            }
            Place::Away => false,
            Place::Column | Place::Drawer => self.shell.beside.keys,
        }
    }
    pub(crate) fn give_field_keys(&mut self, keys: bool) {
        let beside = &mut self.shell.beside;
        beside.keys = keys;
        beside.rests &= !keys;
    }
    /// A conversation opens, or its row is pressed again: what was pressed
    /// keeps the keyboard, never the field.
    pub(super) fn rest_field(&mut self) {
        self.shell.beside.rests = true;
    }
    /// A field of the messages side has the keyboard, so a letter is text
    /// and not a talk key.
    pub(crate) fn social_typing(&self) -> bool {
        let p = &self.social;
        p.open
            && (p.home.typing
                || p.conversation.is_some() && self.field_has_keys()
                || p.security.is_some()
                || p.home.find
                || p.later.when.is_some())
    }
    /// A press outside the chat takes the keyboard from its field.
    pub(crate) fn leave_field(&mut self) {
        if self.shell.beside.keys
            && let Some(r) = self.chat_rect()
            && self.pointer.is_some_and(|(x, y)| !r.contains(x, y))
        {
            self.shell.beside.keys = false;
        }
    }
    /// Follows the call, the window and the conversation: forgets a side
    /// whose call ended, lines the messages up with the newest when they
    /// come on screen, and marks read what arrived while they were away.
    pub(crate) fn settle_side(&mut self) {
        let in_call = |room: &str| {
            self.voice
                .as_ref()
                .is_some_and(|v| v.current.is_some() && v.direct() == Some(room))
        };
        let stale = self.shell.beside.choice.as_ref().is_some_and(|c| {
            // A drawer goes with the room it lay over; the column comes
            // back with it.
            !in_call(&c.room) || c.drawer && self.side_is_drawer() && !self.call_has_room()
        });
        if stale {
            self.shell.beside.choice = None;
        }
        let place = self.talk_place();
        let was = std::mem::replace(&mut self.shell.beside.place, place);
        if place != was {
            let p = &mut self.social;
            p.show_newest();
            if place == Place::Away {
                self.shell.beside.keys = false;
                p.later.when = None;
                p.later.menu = None;
            } else if place == Place::Room {
                self.rest_field();
            }
            self.settle_emoji();
        }
        let Some(c) = self.social.current().filter(|c| c.unread > 0) else {
            return;
        };
        let id = c.id.clone();
        if place == Place::Away {
            self.shell.beside.unseen = Some(id);
        } else if self.shell.beside.unseen.as_ref() == Some(&id)
            && self.social.legible()
            && self.quietly(Op::Mark(id.clone()))
        {
            self.shell.beside.unseen = None;
            self.social.read_local(&id);
        }
    }
    pub(super) fn chat_edge(&self) -> i32 {
        i32::from(!self.side_is_drawer())
    }
    fn chat_close(&self) -> Rect {
        let r = self.chat_panel();
        let (pad, y) = if self.phone() { (12, 12) } else { (8, 10) };
        let x = r.x + self.chat_edge() + r.width as i32 - pad - 32;
        Rect::new(x, y, 32, 32)
    }
    /// What the scrim of the chat's or the profile's drawer covers: all but
    /// the messages rail, which stays lit and in reach over it on web.
    pub(super) fn drawer_scrim(&self) -> Vec<Rect> {
        let (w, h) = (self.geometry.w, self.geometry.h);
        if self.side_width() == 0 {
            return vec![Rect::new(0, 0, w, h)];
        }
        let (x, rail) = self.dm_rail_span();
        let end = x + rail as i32;
        vec![
            Rect::new(0, 0, x as u32, h),
            Rect::new(end, 0, w.saturating_sub(end as u32), h),
        ]
    }
    /// The chat's close button and the conversation under it.
    pub(super) fn chat_controls(&self, out: &mut Controls) {
        if self.chat_open() {
            out.push((Button::HideChat, self.chat_close(), "x"));
            self.talk_controls(out);
        }
    }
    /// The drawers over the conversation and the one scrim under both, which
    /// stays while one gives its place to the other. Ask every frame, open
    /// or not: they leave as they came.
    pub(super) fn draw_side_drawers(&self, s: &mut Surface) {
        if !self.side_is_drawer() {
            return;
        }
        let open = self.profile_drawer() || self.chat_drawer();
        let dim = s.ease("dm.side.dim", (), if open { 1f32 } else { 0. }, BASE);
        if dim > 0. {
            let scrim = self.appearance.tones.scrim;
            let scrim = crate::shell::fade(scrim, (dim * 255.).round() as u8);
            for r in self.drawer_scrim() {
                s.fill(r, scrim);
            }
        }
        self.draw_profile_drawer(s);
        self.draw_chat_drawer(s);
    }
    /// The chat's drawer. It slides in with the conversation and out without
    /// it, as the web unmounts the messages at once.
    fn draw_chat_drawer(&self, s: &mut Surface) {
        let open = self.chat_drawer();
        let away = s.ease("beside.drawer", (), if open { 0. } else { 1. }, BASE);
        if away >= 1. {
            return;
        }
        let r = self.chat_panel();
        s.group(Pose::REST.moved(away * r.width as f32, 0.), r, |s| {
            self.draw_chat_panel(s);
            if open {
                // The rail stays as the layer under the scrim drew it.
                let mut talk = Controls::new();
                self.talk_controls(&mut talk);
                self.draw_talk(s, talk);
            }
        });
    }
    /// The panel as a column; a drawer waits for its scrim.
    pub(super) fn draw_chat_column(&self, s: &mut Surface) {
        if self.talk_place() == Place::Column {
            self.draw_chat_panel(s)
        }
    }
    /// The panel and its header, as `.roster` and `.roster-head` draw them.
    fn draw_chat_panel(&self, s: &mut Surface) {
        let (r, close) = (self.chat_panel(), self.chat_close());
        let drawer = self.side_is_drawer();
        if drawer {
            self.drawer_shadow(s, r);
            s.fill(r, PANEL);
        } else {
            self.surface(s, r, PANEL);
            s.border_start(Rect::new(r.x, r.y, 1, r.height), LINE);
        }
        let head = if self.phone() { 56 } else { room::HEAD };
        let rule = self.appearance.tones.line_subtle;
        s.border_end(Rect::new(r.x, head - 1, r.width, 1), rule);
        let x = r.x + self.chat_edge() + 16;
        icon(s, "thread", x, (head - 18) / 2, 18, DIM);
        view::label_face(
            s,
            x + 28,
            centred_in(18, 18 * 125, head as u32 - 1),
            close.x - 10,
            web!("dm.chat"),
            Face::new(18, 600),
            INK,
        );
        self.side_cross(s, &Button::HideChat, close);
    }
    /// The way out of a side panel: `IconButton`, quiet and 32 px. On a phone
    /// the mark is a step stronger and stays that under the pointer.
    pub(super) fn side_cross(&self, s: &mut Surface, b: &Button, r: Rect) {
        let at = self.held(b);
        let ink = match at.hot {
            _ if self.phone() => BODY,
            true => INK,
            false => DIM,
        };
        let id = std::mem::discriminant(b);
        let (ground, ink) = turning(s, "side.cross", id, at.hot.then_some(OVER), ink);
        s.rounded(r, 6, ground);
        if at.focus {
            self.focus_ring(s, r, 6);
        }
        // The mark is 7.5 px in, which goes to the right. The button starts
        // half a pixel over its box, so its mark is 7 px down in that.
        icon(s, "x", r.x + 8, r.y + 7, 17, ink);
    }
    /// `.dm-chat-toggle .ch-unread`: the count on the button's shoulder,
    /// ringed with the header's own colour.
    pub(super) fn draw_chat_count(&self, s: &mut Surface, pill: Rect) {
        let n = self.social.current().map_or(0, |c| c.unread);
        if n == 0 {
            return;
        }
        let w = friends::pill_width(n);
        let x = pill.x + pill.width as i32 + 6 - w as i32;
        let y = pill.y - 6;
        s.rounded(Rect::new(x - 2, y - 2, w + 4, 22), 11, ROOM);
        friends::pill(s, x, y, n, 160);
    }
    /// The button's name: the chat, and how much waits in it.
    pub(super) fn chat_name(&self) -> String {
        match self.social.current().map_or(0, |c| c.unread) {
            0 => web!("dm.chat").into(),
            count => tr_fmt!(
                "Czat, nieprzeczytane: {count}",
                "Chat, {count} unread",
                "Chat, {count} ungelesen"
            ),
        }
    }
}

impl Panel {
    /// The open conversation can be read here, so showing it reads it: a
    /// plain one, or an encrypted one with every message opened.
    fn legible(&self) -> bool {
        let opened = |page: &Page| {
            let read = |m: &Message| m.encrypted.is_none() || m.decrypted;
            page.messages.iter().all(read)
        };
        self.current().is_some_and(|c| {
            self.can_call(c)
                && (c.plain() || self.conversation.as_ref().is_some_and(|(_, p)| opened(p)))
        })
    }
}

#[cfg(test)]
pub(super) mod tests;
