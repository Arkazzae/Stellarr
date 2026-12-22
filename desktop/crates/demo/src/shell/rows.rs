//! Rail rows as the web draws them: the header buttons, spaced captions with
//! their carets, channel rows with unread weight, mute mark and the managers'
//! cog, and voice rooms with who is speaking, muted, on camera or live.
use super::*;
use navigation::{LIFTED, Look};
use stellarr_client::voice::{Member, Source};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST};
use stellarr_ui::text::{Face, LineBox};
use view::label_face;

/// `--on-live`, over the badge of a screen being shared.
const ON_LIVE: Color = Color::rgb(0, 28, 11);

/// `.channel-thread` for a mouse, in the 64ths of a pixel the browser counts
/// in: 5 px, a line of 12 px at 1.35, 1 px, one of 11 px at 1.3 and 5 px.
const THREAD: u32 = 11 * 64 + 1036 + 915;

/// How large the rows of the rail and their buttons are: as the web has them
/// for a mouse, or as wide as a finger under `pointer: coarse`.
#[derive(Clone, Copy)]
pub(super) struct Sizes {
    finger: bool,
    /// `.channel`.
    pub row: u32,
    /// `.rail-cap`, without the 4 px under it.
    pub caption: u32,
    /// `.ch-cog` and `.ch-threads-toggle`.
    pub button: u32,
    /// `.ch-act`.
    pub mark: u32,
}
impl Sizes {
    /// How far down the rail the first `n` threads of a channel reach. The
    /// browser rounds where each one starts.
    pub fn threads(self, n: usize) -> u32 {
        let n = n as u32;
        if self.finger {
            44 * n
        } else {
            (THREAD * n + 32) / 64
        }
    }
    /// How far from there the lines of the next one begin, in hundredths of
    /// a pixel: they are rounded on their own.
    fn thread_rest(self, n: usize) -> i32 {
        if self.finger {
            return 0;
        }
        let rest = (THREAD * n as u32 % 64) as i32;
        100 * (if rest < 32 { rest } else { rest - 64 }) / 64
    }
    /// `button.group-caption` in its row: a line of 17.6 px in the middle of
    /// 22, or a finger's target.
    pub fn caption_box(self, r: Rect) -> Rect {
        if self.finger {
            Rect::new(r.x, r.y, r.width, self.caption)
        } else {
            Rect::new(r.x, r.y + 2, r.width, 18)
        }
    }
}
/// The top of something `size` tall in the middle of `r`.
fn midway(r: Rect, size: u32) -> i32 {
    r.y + r.height.saturating_sub(size).div_ceil(2) as i32
}

/// `.ch-unread`.
const UNREAD: Face = Face::new(11, 600).tabular();
/// `.live-badge`: 10 px at 650, spaced 0.02 em.
const LIVE: Face = Face::new(10, 650).tracking(20);

/// The end of a channel's row, see `row_end`.
pub(super) struct RowEnd {
    count: Option<(Rect, String)>,
    pub bell: Option<Rect>,
    end: i32,
}
/// The end of a seat's row: its marks, and where the name has to end.
pub(super) struct SeatEnd {
    mic: Option<Rect>,
    live: Option<Rect>,
    pub camera: Option<Rect>,
    end: i32,
}
impl SeatEnd {
    fn new(r: Rect, muted: bool, marks: OccupantMarks) -> Self {
        let mut end = r.x + r.width as i32 - 4;
        let mut take = |size: u32, tall: u32, y: i32| {
            end -= size as i32;
            let at = Rect::new(end, y, size, tall);
            end -= 8;
            at
        };
        // The marks of 13 px stand half a pixel above the middle.
        let mark = r.y + (r.height as i32 - 13) / 2;
        let mic = muted.then(|| take(13, 13, mark));
        let words = web!("share.live");
        let live = marks
            .live
            .then(|| take(LIVE.width(words) + 10, 16, midway(r, 16)));
        let camera = marks.camera.then(|| take(13, 13, mark));
        SeatEnd {
            mic,
            live,
            camera,
            end,
        }
    }
}

/// The marks on a seat in the rail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OccupantMarks {
    pub speaking: bool,
    pub camera: bool,
    pub live: bool,
}

impl ChatScene {
    pub(super) fn rail_sizes(&self) -> Sizes {
        let finger = self.shell.coarse;
        let size = |mouse, wide| if finger { wide } else { mouse };
        Sizes {
            finger,
            row: size(32, 44),
            caption: size(22, 44),
            button: size(20, 44),
            mark: size(24, 40),
        }
    }
    /// The seats of voice channel `i` under its row at `r`, and where the
    /// last one ends. One that can be dragged is as tall as a finger needs.
    pub(super) fn voice_seats(&self, i: usize, r: Rect) -> (Vec<Rect>, i32) {
        let voice = self.voice.as_ref();
        let members = voice.and_then(|v| v.members.get(&v.rooms.get(i)?.id));
        let mut y = r.y + self.rail_sizes().row as i32;
        let Some(members) = members.filter(|m| !m.is_empty()) else {
            return (vec![], y);
        };
        y += 2;
        let seats = members.iter().map(|m| {
            let tall = if self.shell.coarse && self.occupant_movable(&m.user_id) {
                44
            } else {
                30
            };
            let seat = Rect::new(r.x + 28, y, r.width.saturating_sub(32), tall);
            y += tall as i32;
            seat
        });
        (seats.collect(), y + 4)
    }
    /// Header buttons from the right: invite, edit, create, round with 4 px
    /// between them and 12 px to the rail's edge, which has a line of its own
    /// where the rail is no drawer.
    pub(super) fn header_button(&self, slot: u8) -> Rect {
        let line = i32::from(self.geometry.w >= 768);
        let end = self.geometry.rail.x + self.geometry.rail.width as i32 - line;
        let shown = [
            self.suggestions.allowed("manageServer"),
            self.can_open_server_settings(),
            self.create_in_header(),
        ];
        let before = shown[..usize::from(slot)].iter().filter(|&&b| b).count() as i32;
        let size = if self.shell.coarse { 44 } else { 32 };
        Rect::new(
            end - 12 - size - (size + 4) * before,
            (52 - size) / 2,
            size as u32,
            size as u32,
        )
    }
    /// Where the server name stops: before the leftmost header button.
    pub(crate) fn header_name_end(&self) -> i32 {
        let g = &self.geometry;
        let end = g.rail.x + g.rail.width as i32;
        if self.live.is_none() {
            return end - 12;
        }
        // Not all controls: a drawer on its way out gives none away.
        let mut list = vec![];
        self.frame_controls(false, &mut list);
        list.iter()
            .filter(|(c, _)| matches!(c, Invite | Manage | RailSettings(None)))
            .map(|(_, r)| r.x - 4)
            .min()
            .unwrap_or(end - 12)
    }
    fn rail_row_hot(&self, row: Control) -> bool {
        let hot = |c: Option<Control>| match (c, row) {
            (Some(Channel(i) | ThreadList(i) | ChannelCog(i)), Channel(j)) => i == j,
            (Some(Voice(i) | VoiceCog(i) | VoiceMark(i)), Voice(j)) => i == j,
            _ => false,
        };
        hot(self.focus.hovered) || hot(self.focus.focused)
    }
    /// The managers' cog on a hovered or focused row, at its right edge, and
    /// on every one for a finger, which hovers over none. A channel's thread
    /// toggle makes room for it.
    pub(super) fn row_cog(&self, c: Control, r: Rect) -> Option<(Control, Rect)> {
        // The cheap test first: controls() asks this for every rail row.
        let shown = self.shell.coarse || self.rail_row_hot(c);
        if !shown || !self.suggestions.allowed("manageChannels") {
            return None;
        }
        let cog = match c {
            Channel(i) => ChannelCog(i),
            Voice(i) => VoiceCog(i),
            _ => return None,
        };
        Some((cog, self.row_button(r, 0)))
    }
    /// The place of a button at the end of the row at `r`, `inset` px short
    /// of it. A voice channel's box holds its people too.
    fn row_button(&self, r: Rect, inset: i32) -> Rect {
        let Sizes { row, button, .. } = self.rail_sizes();
        let x = r.x + r.width as i32 - inset - button as i32;
        Rect::new(x, r.y + (row - button) as i32 / 2, button, button)
    }
    /// How many people sit there or how much is unread steps back for the
    /// row's cog.
    fn count_shown(&self, c: Control, r: Rect) -> bool {
        !self.rail_row_hot(c) && self.row_cog(c, r).is_none()
    }
    /// The toggle of a channel that has threads, at the row's right edge or
    /// before the cog.
    pub(super) fn thread_toggle(&self, i: usize, r: Rect) -> Option<Rect> {
        if self.thread_count(i) == 0 {
            return None;
        }
        let cog = self.row_cog(Channel(i), r);
        Some(self.row_button(r, cog.map_or(0, |(_, cog)| cog.width as i32)))
    }
    /// `.channel-main`: the row up to its buttons, which is what opens it.
    pub(super) fn row_main(&self, c: Control, r: Rect) -> Rect {
        let cog = self.row_cog(c, r).map_or(0, |(_, cog)| cog.width);
        let other = match c {
            Channel(i) => self.thread_toggle(i, r).map_or(0, |r| r.width),
            _ => self.voice_mark(c, r).map_or(0, |(_, mark)| mark.width + 2),
        };
        Rect::new(r.x, r.y, r.width - cog - other, self.rail_sizes().row)
    }
    /// The room shows this channel itself, not a thread of it nor the call.
    pub(crate) fn channel_shown(&self, i: usize) -> bool {
        i == self.active && !self.in_thread() && !self.room_in_call()
    }
    /// The room shows the call in this channel. Being in the call lights
    /// nothing by itself.
    pub(crate) fn call_shown(&self, i: usize) -> bool {
        self.stage_shown() && self.voice.as_ref().is_some_and(|v| v.current == Some(i))
    }
    pub(super) fn rail_cog(&mut self, c: Control) {
        let row = match c {
            ChannelCog(i) => Channel(i),
            VoiceCog(i) => Voice(i),
            _ => return,
        };
        if let Some(room) = self.rail_room(row) {
            self.open_channel_settings(&room.id);
        }
    }

    pub(crate) fn paint_header_button(&self, s: &mut Surface, c: Control, r: Rect) {
        let hover = self.rail_hover(c);
        self.rail_wash(s, r, r.width / 2, OVER, hover);
        let (name, size) = match c {
            Invite => ("userAdd", 17),
            Manage => ("edit", 16),
            _ => ("plus", 16),
        };
        let ink = self.rail_lit(DIM, if c == Invite { LILAC } else { INK }, hover);
        // An odd mark is half a pixel off, which goes to the right. The
        // button starts half a pixel over its box, so down it is even.
        let (x, y) = (r.width as i32 + 1 - size, r.height as i32 - size);
        icon(s, name, r.x + x / 2, r.y + y / 2, size as u32, ink);
    }
    /// `.group-caption`: 11 px at 600, spaced 0.08 em, cut with an ellipsis.
    pub(crate) fn spaced(
        s: &mut Surface,
        x: i32,
        y: impl Into<LineBox>,
        end: i32,
        value: &str,
        color: Color,
    ) {
        let face = Face::new(11, 600).tracking(80);
        label_face(s, x, y, end, value, face, color);
    }
    /// The button over a group's caption, before its caret.
    pub(super) fn caption_button(&self, c: Control, r: Rect) -> Option<(Control, Rect)> {
        let Group(i) = c else { return None };
        let shown = self.shell.navigation.is_some() && self.suggestions.allowed("manageChannels");
        let end = r.x + r.width as i32;
        let at = if self.shell.coarse {
            Rect::new(end - 64, r.y, 44, 44)
        } else {
            Rect::new(end - 46, r.y, 22, 22)
        };
        shown.then_some((RailSettings(Some(i)), at))
    }
    /// `.rail-add` and `.rail-section-cog`: they come in with the caption's
    /// hover, and are always there for a finger.
    pub(super) fn paint_caption_button(&self, s: &mut Surface, c: Control, r: Rect) {
        let RailSettings(Some(i)) = c else { return };
        let shown = if self.shell.coarse || self.focus.focused == Some(c) {
            255
        } else {
            self.rail_row(Group(i))
        };
        if shown == 0 {
            return;
        }
        let hover = self.rail_hover(c);
        self.rail_wash(s, r, 6, OVER, hover.min(shown));
        let name = if self.section_heading(i) {
            "gear"
        } else {
            "plus"
        };
        let ink = fade(self.rail_lit(DIM, INK, hover), shown);
        let inset = (r.width as i32 - 14) / 2;
        icon(s, name, r.x + inset, r.y + inset, 14, ink);
    }
    pub(super) fn paint_caption(&self, s: &mut Surface, c: Control, r: Rect, look: Look) {
        let end = r.x + r.width as i32;
        let (title, folded, i) = match c {
            Group(i) => (self.group(i), self.shell.collapsed.contains(&i), Some(i)),
            _ => (web!("shell.voiceChannels"), self.shell.voice_folded, None),
        };
        let hover = self.focus.hovered == Some(c)
            || i.is_some_and(|i| self.focus.hovered == Some(RailSettings(Some(i))));
        let ink = match (look.taking, hover) {
            (true, _) => INK,
            (_, true) => BODY,
            _ => DIM,
        };
        let sizes = self.rail_sizes();
        if look.taking {
            s.rounded(sizes.caption_box(r), 6, OVER);
        }
        let caret = (sizes.caption as i32 - 10) / 2;
        self.paint_caret(s, c, (end - 18, r.y + caret), folded, ink);
        // The name ends 4 px short of the caret, or of the button's place.
        let room = match self.caption_button(c, r) {
            Some((_, button)) => end - button.x + 4,
            None => 22,
        };
        Self::spaced(
            s,
            r.x + 8,
            LineBox::centred(11, r.y, sizes.caption),
            end - room,
            &title.to_uppercase(),
            ink,
        );
    }
    pub(crate) fn paint_thread_toggle(&self, s: &mut Surface, c: Control, r: Rect, i: usize) {
        let hover = self.rail_hover(c);
        self.rail_wash(s, r, 6, self.appearance.tones.surface_pop, hover);
        let folded = self.listed_threads(i) == 0;
        let ink = self.rail_lit(DIM, INK, hover);
        let inset = (r.width as i32 - 10) / 2;
        self.paint_caret(s, c, (r.x + inset, r.y + inset), folded, ink);
    }
    /// The ground of a channel's row, `on` as far as it is the open one.
    fn paint_row_ground(&self, s: &mut Surface, r: Rect, on: u8, hover: u8, look: Look) {
        if look.carried {
            s.shadow(r, 6, 4, 14, LIFTED);
            s.rounded(r, 6, OVER);
        } else {
            self.paint_open(s, r, on, hover);
        }
    }
    /// The open row's ground, coming in over the pointer's.
    pub(crate) fn paint_open(&self, s: &mut Surface, r: Rect, on: u8, hover: u8) {
        match (on, hover) {
            (0, _) => self.rail_wash(s, r, 6, OVER, hover),
            (255, _) | (_, 0) => self.rail_wash(s, r, 6, ROOM, on),
            _ => {
                let under = fade(self.rail_tone(OVER), hover);
                s.rounded(r, 6, mix(under, self.rail_tone(ROOM), on));
            }
        }
    }
    pub(crate) fn paint_cog(&self, s: &mut Surface, c: Control, r: Rect) {
        let hover = self.rail_hover(c);
        let active = match c {
            ChannelCog(i) => self.channel_shown(i),
            VoiceCog(i) => self.call_shown(i),
            _ => false,
        };
        let ground = if active {
            OVER
        } else {
            self.appearance.tones.surface_pop
        };
        self.rail_wash(s, r, 6, ground, hover);
        let ink = self.rail_lit(DIM, INK, if active { 255 } else { hover });
        let inset = midway(r, 13) - r.y;
        icon(s, "gear", r.x + inset, r.y + inset, 13, ink);
    }
    fn row_unread(&self, i: usize) -> u32 {
        let unread = self.shell.unread.get(i).filter(|_| i != self.active);
        unread.copied().unwrap_or(0)
    }
    /// What stands at the end of a channel's row, from its right: how much is
    /// unread there, the crossed bell of a muted one, and where its name has
    /// to end.
    pub(super) fn row_end(&self, i: usize, r: Rect) -> RowEnd {
        let c = Channel(i);
        let main = self.row_main(c, r);
        let mut end = main.x + main.width as i32 - 8;
        let mut take = |size: u32, tall: u32| {
            end -= size as i32;
            let at = Rect::new(end, midway(r, tall), size, tall);
            end -= 8;
            at
        };
        let unread = self.row_unread(i);
        let count = (unread > 0 && self.count_shown(c, r)).then(|| {
            let n = if unread > 99 {
                "99+".to_string()
            } else {
                unread.to_string()
            };
            (take(UNREAD.width(&n).max(8) + 10, 18), n)
        });
        let muted = self
            .rail_room_id(c)
            .is_some_and(|id| self.shell.muted.contains(id));
        let bell = muted.then(|| take(13, 13));
        RowEnd { count, bell, end }
    }
    pub(super) fn paint_channel(&self, s: &mut Surface, c: Control, r: Rect, i: usize, look: Look) {
        let on = self.channel_shown(i);
        let hover = self.rail_row(c);
        let unread = self.row_unread(i);
        let id = (self.shell.server, self.rail_room_id(c), i);
        let ground = self.rail_on(s, "rail.on", id, on, FAST);
        let lit = self.rail_on(s, "rail.ink", id, on || unread > 0, FAST);
        self.paint_row_ground(s, r, ground, hover, look);
        let glyph = if on {
            INK
        } else if unread > 0 {
            BODY
        } else {
            DIM
        };
        draw(
            s,
            r.x + 8 + (16 - width("#", 13) as i32) / 2,
            LineBox::centred(13, r.y, r.height),
            "#",
            13,
            glyph,
        );
        let RowEnd { count, bell, end } = self.row_end(i, r);
        if let Some((b, n)) = count {
            s.rounded(b, 9, BRAND);
            let y = LineBox::centred(11, b.y, b.height);
            let x = b.x + (b.width - UNREAD.width(&n)) as i32 / 2;
            UNREAD.draw(s, x, y, &n, ON_BRAND);
        }
        if let Some(b) = bell {
            icon(s, "bellSlash", b.x, b.y, 13, DIM);
        }
        let ink = self.rail_lit(BODY, INK, lit.max(hover));
        let face = Face::new(13, if unread > 0 { 600 } else { 400 });
        let y = LineBox::centred(13, r.y, r.height);
        label_face(s, r.x + 32, y, end, self.channel(i), face, ink);
    }
    /// `.channel-thread`: the first message's words over who wrote it and how
    /// many answers it has.
    pub(crate) fn paint_thread_row(&self, s: &mut Surface, r: Rect, i: usize, n: usize) {
        let Some((words, about)) = self.thread_words(i, n) else {
            return;
        };
        let hover = self.rail_hover(ThreadRow(i, n));
        let root = self.thread_root(i, n);
        let shown = root.and_then(|id| self.shows_thread(i, id));
        let id = (self.shell.server, i, root);
        let tint = FAST.calm(Calm::None);
        let on = self.rail_on(s, "rail.thread.on", id, shown == Some(true), tint);
        self.paint_open(s, r, on, hover);
        // One being opened stands back until it is read.
        let back = self.rail_on(s, "rail.thread.back", id, shown == Some(false), tint);
        let level = 255 - (u32::from(back) * 115 / 255) as u8;
        let ink = |from, to| fade(self.rail_lit(from, to, on.max(hover)), level);
        let end = r.x + r.width as i32 - 8;
        icon(s, "thread", r.x + 28, r.y + 7, 13, ink(DIM, DIM));
        let face = Face::new(12, 550);
        // Two lines, 16.2 px and 14.3 px tall, 1 px apart from 5 px down.
        let rest = self.rail_sizes().thread_rest(n);
        let y = LineBox::below(12, 1620, r.y, 500 + rest);
        label_face(s, r.x + 50, y, end, &words, face, ink(BODY, INK));
        let y = LineBox::below(11, 1430, r.y, 2219 + rest);
        view::label(s, r.x + 50, y, end, &about.join(" · "), 11, ink(DIM, BODY));
    }
    /// What a seat's row marks, as the web's `VoiceOccupantRow`: someone in
    /// this client's call is drawn from their seat, anyone else from what
    /// the server says of them. The server's roster carries the microphone,
    /// the camera and a shared screen but no speech, so speaking is known
    /// only in the room this client is in, on the web as here.
    pub(crate) fn occupant_marks(&self, i: usize, n: usize) -> OccupantMarks {
        let Some(v) = &self.voice else {
            return OccupantMarks::default();
        };
        let Some(m) = v
            .rooms
            .get(i)
            .and_then(|room| v.members.get(&room.id)?.get(n))
        else {
            return OccupantMarks::default();
        };
        if v.current != Some(i) {
            return OccupantMarks {
                speaking: false,
                camera: m.camera,
                live: m.sharing,
            };
        }
        let me = m.user_id == self.shell.me_id;
        let shows = |kind: Source| {
            v.sources
                .iter()
                .any(|t| t.user == m.user_id && t.source == kind)
                || me
                    && match kind {
                        Source::Camera => v.camera(),
                        Source::Screen => v.sharing(),
                    }
        };
        OccupantMarks {
            speaking: v.speaking(&m.user_id),
            camera: shows(Source::Camera),
            live: shows(Source::Screen),
        }
    }
    /// A voice room and its occupants, with the marks of `occupant_marks`.
    pub(super) fn paint_voice(&self, s: &mut Surface, c: Control, r: Rect, i: usize, look: Look) {
        let Some(v) = &self.voice else { return };
        let room = &v.rooms[i];
        let members = v.members.get(&room.id).map_or(&[][..], Vec::as_slice);
        self.paint_zone(s, &room.id, r, look.taking, |s| {
            let head = Rect::new(r.x, r.y, r.width, self.rail_sizes().row);
            self.paint_voice_head(s, c, head, (i, &room.name, members.len()), look);
            let (seats, _) = self.voice_seats(i, r);
            for (n, (m, row)) in members.iter().zip(seats).enumerate() {
                let pose = self.seat_pose(s, &m.user_id);
                if row.intersection(self.geometry.rail).is_some() {
                    s.group(pose, row, |s| self.paint_occupant(s, row, (i, n), m));
                }
            }
        });
    }
    fn paint_voice_head(
        &self,
        s: &mut Surface,
        c: Control,
        r: Rect,
        (i, name, seated): (usize, &str, usize),
        look: Look,
    ) {
        let on = self.call_shown(i);
        let hover = self.rail_row(c);
        let id = (self.shell.server, self.rail_room_id(c), i);
        let ground = self.rail_on(s, "rail.call.on", id, on, FAST);
        let lit = self.rail_on(s, "rail.call.ink", id, on || look.taking, FAST);
        self.paint_row_ground(s, r, ground, hover, look);
        let quiet = if on { INK } else { DIM };
        icon(s, "speaker", r.x + 9, midway(r, 14), 14, quiet);
        let main = self.row_main(c, r);
        let mut end = main.x + main.width as i32 - 8;
        if seated > 0 && self.count_shown(c, r) {
            // `.channel .count`: 11 px at 500, tabular.
            let count = seated.to_string();
            let face = Face::new(11, 500).tabular();
            end -= face.width(&count) as i32;
            let y = LineBox::centred(11, r.y, r.height);
            face.draw(s, end, y, &count, quiet);
            end -= 8;
        }
        let ink = self.rail_lit(BODY, INK, lit.max(hover));
        let y = LineBox::centred(13, r.y, r.height);
        view::label(s, r.x + 32, y, end, name, 13, ink);
    }
    /// The mark of a camera that is on, in the seat's row at `r`.
    pub(super) fn seat_camera(&self, i: usize, n: usize, r: Rect) -> Option<Rect> {
        let v = self.voice.as_ref()?;
        let m = v.members.get(&v.rooms.get(i)?.id)?.get(n)?;
        SeatEnd::new(r, m.muted, self.occupant_marks(i, n)).camera
    }
    /// `VoiceOccupantRow`: someone's face, name and marks.
    fn paint_occupant(&self, s: &mut Surface, r: Rect, (i, n): (usize, usize), m: &Member) {
        let me = m.user_id == self.shell.me_id;
        let lit = self.rail_hover(Occupant(i, n));
        let wash = if self.occupant_movable(&m.user_id) {
            lit
        } else {
            0
        };
        self.rail_wash(s, r, 6, OVER, wash);
        let face = Rect::new(r.x + 4, midway(r, 24), 24, 24);
        let marks = self.occupant_marks(i, n);
        self.speaking_ring(s, "rail", face, &m.user_id, marks.speaking);
        self.person_face(s, face, &m.user_id, None, PANEL);
        if m.muted {
            s.fill(face, self.role_tint(1, 89));
        }
        let at = SeatEnd::new(r, m.muted, marks);
        if let Some(b) = at.mic {
            icon(s, "micSlash", b.x, b.y, 13, RED);
        }
        if let Some(b) = at.live {
            s.rounded(b, 4, self.appearance.tones.live_line);
            let y = LineBox::centred(10, b.y, b.height);
            LIVE.draw(s, b.x + 5, y, web!("share.live"), ON_LIVE);
        }
        if let Some(b) = at.camera {
            icon(s, "camera", b.x, b.y, 13, DIM);
        }
        let ink = if m.muted {
            self.rail_tone(DIM)
        } else {
            self.rail_lit(BODY, INK, if me { 255 } else { lit })
        };
        let y = LineBox::centred(13, r.y, r.height);
        view::label(s, r.x + 36, y, at.end, &m.display_name, 13, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stellarr_client::voice::{Roster, Update, fixture};

    fn seat(id: &str, camera: bool, sharing: bool) -> Member {
        Member {
            user_id: id.into(),
            display_name: id.into(),
            camera,
            sharing,
            ..Default::default()
        }
    }

    #[test]
    fn rooms_you_are_not_in_mark_camera_and_live_from_the_roster() {
        let mut scene = ChatScene::new(1280, 800, 12);
        scene.voice = Some(fixture());
        // The server's roster of a room nobody here sits in: one camera,
        // one share, one of neither.
        scene.voice_update(Update::Roster(Roster {
            channel_id: "Planowanie".into(),
            sequence: 1,
            participants: vec![
                seat("Ola", true, false),
                seat("Piotr", false, true),
                seat("Zosia", false, false),
            ],
        }));
        let marks = |s: &ChatScene, n| s.occupant_marks(1, n);
        let plain = OccupantMarks::default();
        assert_eq!(
            marks(&scene, 0),
            OccupantMarks {
                camera: true,
                ..plain
            }
        );
        assert_eq!(
            marks(&scene, 1),
            OccupantMarks {
                live: true,
                ..plain
            }
        );
        assert_eq!(marks(&scene, 2), plain);
        // Speech is not in the roster: a voice heard in this client's call
        // never lights a seat elsewhere.
        scene.voice_update(Update::Speakers(0, vec!["Ola".into()]));
        assert!(!marks(&scene, 0).speaking);

        // In the room this client joins, the seat speaks for itself: the
        // roster's flags give way to the streams the call receives.
        scene.activate(Voice(0));
        scene.voice_update(Update::Connected(1));
        scene.voice_update(Update::Roster(Roster {
            channel_id: "Przy ognisku".into(),
            sequence: 1,
            participants: vec![
                seat("Mira Lis", false, true),
                seat("Norbert Rak", true, false),
                seat("Stefan Król", true, true),
            ],
        }));
        let v = scene.voice.as_mut().unwrap();
        v.fixture_tracks();
        scene.voice_update(Update::Speakers(1, vec!["Norbert Rak".into()]));
        let here = |s: &ChatScene, n| s.occupant_marks(0, n);
        assert_eq!(
            here(&scene, 0),
            OccupantMarks {
                live: true,
                ..plain
            }
        );
        assert_eq!(
            here(&scene, 1),
            OccupantMarks {
                speaking: true,
                camera: true,
                live: false
            }
        );
        // The roster says Stefan has both; nothing of his arrives here.
        assert_eq!(here(&scene, 2), plain);
        // The room left behind keeps the roster's marks.
        assert!(marks(&scene, 0).camera && marks(&scene, 1).live);
    }
}
