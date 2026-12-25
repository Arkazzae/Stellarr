use super::*;
use crate::controls::{Button, Look, Place, State};
use Control::*;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Keyframes, Pose, SLOW, STANDARD};
use stellarr_ui::text::{Face, LineBox};
use transcript::{Front, Marks, Spot, Top};

/// `viewIn`: how the room of either side comes in.
const VIEW_IN: Keyframes<Pose> = Keyframes::new(
    SLOW.ms,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
);

// identity.ts uses twelve hue stops from 277°, with OKLCH (0.58, 0.17)
// for faces and (0.79, 0.14) for names. Store the converted sRGB pairs.
pub(super) fn identity(id: &str) -> (Color, Color) {
    const COLORS: [(Color, Color); 12] = [
        (rgb(100, 107, 220), rgb(164, 177, 255)),
        (rgb(149, 89, 199), rgb(210, 161, 255)),
        (rgb(182, 74, 158), rgb(243, 150, 219)),
        (rgb(200, 67, 105), rgb(255, 146, 171)),
        (rgb(202, 75, 35), rgb(255, 152, 120)),
        (rgb(186, 95, 0), rgb(246, 167, 76)),
        (rgb(151, 119, 0), rgb(212, 186, 64)),
        (rgb(95, 139, 0), rgb(162, 203, 99)),
        (rgb(0, 150, 79), rgb(97, 213, 150)),
        (rgb(0, 152, 139), rgb(0, 215, 202)),
        (rgb(0, 143, 187), rgb(11, 208, 245)),
        (rgb(0, 126, 216), rgb(105, 194, 255)),
    ];
    COLORS[hue_stop(id) as usize]
}
fn hue_stop(id: &str) -> u32 {
    let hash = id.encode_utf16().fold(0x811c9dc5u32, |h, c| {
        (h ^ u32::from(c)).wrapping_mul(0x01000193)
    });
    hash % 12
}
/// `hueFor`: the hue a person's colours are made of.
pub(super) fn hue(id: &str) -> u32 {
    (277 + 30 * hue_stop(id)) % 360
}
/// The day a message starts, over it. `at` is where what is so many 1/64 px
/// past the top of these lines stands, the second number, in the box of the
/// page that starts at the first.
pub(super) fn day_divider(
    s: &mut Surface,
    msg: &Row,
    v: Rect,
    at: impl Fn(i32, i32) -> Top,
    pad: i32,
    rule: Color,
) {
    if msg.remote.as_ref().is_some_and(|m| m.day_start)
        && let Some(day) = msg.time.get(..10).and_then(|iso| {
            stellarr_client::chat_ops::agenda::clock::day_heading(iso, language::current())
        })
    {
        day_line(s, &day, v, (at(0, 0), at(0, DAY_RULE)), pad, rule)
    }
}
/// `OFFLINE_AVATAR` of identity.ts: the disc behind an offline person.
pub(super) const OFFLINE_FACE: Color = rgb(75, 76, 85);
/// How far past the 27th pixel of `.day-sep` its rules are, in 1/64 px.
const DAY_RULE: i32 = 6;
/// `.day-sep`: the day between two rules of `rule`. Its words count from the
/// first of `tops` and its rules from the second.
pub(super) fn day_line(
    s: &mut Surface,
    day: &str,
    v: Rect,
    tops: (Top, Top),
    pad: i32,
    rule: Color,
) {
    let left = v.x + pad;
    let right = v.x + v.width as i32 - pad;
    let center = v.x + v.width as i32 / 2;
    let len = width(day, 12) as i32;
    let x1 = center - len / 2;
    let x2 = x1 + len;
    let (words, rules) = tops;
    let side = |x: i32, end: i32| Rect::new(x, rules.y + 27, (end - x).max(0) as u32, 1);
    s.nudged(rules.nudge, |s| {
        s.fill(side(left, x1 - 12), rule);
        s.fill(side(x2 + 12, right), rule);
    });
    let line = LineBox::below(12, 1920, words.y + 18, 0);
    s.nudged(words.nudge, |s| {
        label(s, x1.max(left), line, right, day, 12, DIM)
    });
}
pub(super) fn avatar(
    scene: &ChatScene,
    s: &mut Surface,
    x: i32,
    y: i32,
    size: u32,
    name: &str,
    status: Option<bool>,
) {
    s.rounded(
        Rect::new(x, y, size, size),
        size / 2,
        if status == Some(false) {
            OFFLINE_FACE
        } else {
            identity(name).0
        },
    );
    scene.paint_face(s, name, Rect::new(x, y, size, size));
    if let Some(online) = status {
        let x = x + size as i32 - 12;
        let y = y + size as i32 - 12;
        s.rounded(Rect::new(x, y, 14, 14), 7, PANEL);
        s.rounded(
            Rect::new(x + 2, y + 2, 10, 10),
            5,
            if online { MINT } else { DIM },
        );
    }
}
/// The web's `.pdot` riding a face of `size` at `x`, `y`: a disc while
/// online, bitten while idle, barred for do not disturb and hollow while
/// offline, in a keyline of `line` just outside the circle's lower right.
pub(super) fn presence_dot(
    s: &mut Surface,
    x: i32,
    y: i32,
    size: u32,
    presence: &str,
    line: Color,
    tones: &appearance::Tones,
) {
    let at = dot_box(x, y, size);
    let keyline = if size > 40 { 3 } else { 2 };
    presence_mark(s, (at.x, at.y), (at.width, keyline), presence, line, tones);
}
/// Where that dot lies, its keyline included.
fn dot_box(x: i32, y: i32, size: u32) -> Rect {
    // `--av-dot` for the avatar scale's steps. The settings' own face is the
    // 32 px one drawn at 36, and keeps its dot.
    let dot = match size {
        0..=24 => 8,
        25..=36 => 10,
        37..=40 => 12,
        _ => 16,
    };
    // 30% of it past the face, to the nearest pixel as Chrome lays it out.
    let by = size as i32 + (dot as i32 * 3 + 5) / 10 - dot as i32;
    Rect::new(x + by, y + by, dot, dot)
}
/// The mark itself, `dot` px across with a `keyline` of `line` in it, which
/// is also what shows through its cuts.
pub(super) fn presence_mark(
    s: &mut Surface,
    (ox, oy): (i32, i32),
    (dot, keyline): (u32, u32),
    presence: &str,
    line: Color,
    tones: &appearance::Tones,
) {
    if keyline > 0 {
        s.rounded(Rect::new(ox, oy, dot, dot), dot / 2, line);
    }
    let inner = dot - 2 * keyline;
    let (ix, iy) = (ox + keyline as i32, oy + keyline as i32);
    let part = |p: u32| (inner * p + 50) / 100;
    let away = matches!(presence, "offline" | "invisible" | "");
    let color = match presence {
        "idle" => tones.presence_idle,
        "dnd" => tones.presence_dnd,
        _ if away => tones.presence_offline,
        _ => tones.presence_online,
    };
    s.rounded(Rect::new(ix, iy, inner, inner), inner / 2, color);
    match presence {
        "idle" => {
            let (bite, over) = (part(62), part(14) as i32);
            s.rounded(
                Rect::new(ix + (inner - bite) as i32 + over, iy - over, bite, bite),
                bite / 2,
                line,
            )
        }
        "dnd" => s.rounded(
            Rect::new(
                ix + part(17) as i32,
                iy + part(38) as i32,
                inner - 2 * part(17),
                part(24).max(1),
            ),
            1,
            line,
        ),
        _ if away => {
            let k = part(24);
            s.rounded(
                Rect::new(ix + k as i32, iy + k as i32, inner - 2 * k, inner - 2 * k),
                (inner - 2 * k) / 2,
                line,
            )
        }
        _ => {}
    }
}
pub(super) fn label(
    s: &mut Surface,
    x: i32,
    y: impl Into<LineBox>,
    end: i32,
    value: &str,
    size: u32,
    color: Color,
) {
    label_face(s, x, y, end, value, Face::regular(size), color)
}
/// `label` in another face.
pub(super) fn label_face(
    s: &mut Surface,
    x: i32,
    y: impl Into<LineBox>,
    end: i32,
    value: &str,
    face: Face,
    color: Color,
) {
    label_run(s, i64::from(x) << 6, y, end, value, face, color)
}
/// `label_face` from a pen position in 1/64 pixels, for what follows other
/// words on its line: those end within a pixel, as in the browser.
pub(super) fn label_run(
    s: &mut Surface,
    pen: i64,
    y: impl Into<LineBox>,
    end: i32,
    value: &str,
    face: Face,
    color: Color,
) {
    let space = ((i64::from(end) << 6) - pen).max(0);
    // Half a pixel more passes for a box as wide as its own words.
    if face.run_advance(value) as i64 <= space + 31 {
        face.draw_run(s, pen, y, value, color);
    } else if let end @ 1.. = face.cut(value, space) {
        face.draw_run(s, pen, y, &format!("{}…", &value[..end]), color);
    }
}
/// `.msg-head`: the name at 15/600, 550 for `.sys-name`, the `.msg-tag`
/// pill at 11/600 and the time at 12 px with tabular figures.
pub(super) fn name_face(msg: &Row) -> Face {
    Face::new(15, if msg.system() { 550 } else { 600 })
}
fn tag_face() -> Face {
    Face::new(11, 600)
}
/// How wide `.msg-tag` is around `tag`: 6 px inside at both ends.
pub(super) fn tag_width(tag: &str) -> u32 {
    tag_face().width(tag) + 12
}
/// `.msg-tag`, what sent the message, from (`x`, `y`). Returns its right end.
pub(super) fn draw_tag(s: &mut Surface, x: i32, y: i32, tag: &str) -> i32 {
    let r = Rect::new(x, y, tag_width(tag), 18);
    s.rounded(r, 5, OVER);
    tag_face().draw(s, r.x + 6, r.y + 1, tag, DIM);
    r.x + r.width as i32
}
fn time_face() -> Face {
    Face::new(12, 400).tabular()
}
/// A `.react-chip` count: 12 px with tabular figures.
pub(super) fn reaction_face() -> Face {
    Face::new(12, 400).tabular()
}
/// The web's `initials`: two words' first letters, or the first two letters
/// of one.
pub(crate) fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let letters: String = match (words.next(), words.next()) {
        (None, _) => "?".into(),
        (Some(word), None) => word.chars().take(2).collect(),
        (Some(a), Some(b)) => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    letters.to_uppercase()
}
impl ChatScene {
    /// Whose name stands over a message: the server's own over its notices.
    pub(crate) fn author_of<'a>(&'a self, row: &'a Row) -> &'a str {
        if row.system() {
            let server = self.shell.servers.get(self.shell.server);
            server.map_or("", String::as_str)
        } else {
            row.name()
        }
    }
    /// The author's face, 40 px across. The server's is its icon, or its
    /// initials on a colour that is nobody's.
    pub(crate) fn author_face(&self, s: &mut Surface, x: i32, y: i32, row: &Row) {
        if !row.system() {
            let id = row.remote.as_ref().map(|m| m.author_id.as_str());
            avatar(self, s, x, y, 40, id.unwrap_or(row.name()), None);
            return;
        }
        let r = Rect::new(x, y, 40, 40);
        s.rounded(r, 20, self.appearance.tones.info_line);
        let icon = self.shell.server_icons.get(&self.shell.server);
        if !icon.is_some_and(|path| self.paint_square(s, path, r, 20)) {
            let mark = initials(self.author_of(row));
            let face = Face::new(13, 600);
            let left = x + (40 - face.width(&mark) as i32) / 2;
            let line = face.line_in(1300, y, 40);
            face.draw(s, left, line, &mark, ON_BRAND);
        }
    }
    pub fn draw_messages(&self, s: &mut Surface) {
        s.with_palette(self.appearance.colors, |s| {
            self.paint_region(s, self.front().view)
        })
    }
    pub fn scroll_and_draw(&mut self, s: &mut Surface, delta: i64) {
        let before = self.room().timeline.offset();
        self.scroll_by(delta);
        if self.appearance.open
            || self.wallpapered()
            || self.gallery_open()
            || self.suggesting()
            || self.pointer.is_some()
            || self.live.is_some()
            || self.overlay()
            || self.shell.drawer
            || self.bar_shown(shell::Scrolled::Room)
        {
            self.draw(s);
            return;
        }
        let movement = before as i64 - self.room().timeline.offset() as i64;
        let limit = self.geometry.viewport.height as i64;
        if let Some(strip) =
            s.scroll_y(self.geometry.viewport, movement.clamp(-limit, limit) as i32)
        {
            s.with_palette(self.appearance.colors, |s| self.paint_region(s, strip));
        }
    }
    /// How far down the open room's messages are scrolled, for `--pacing`.
    pub fn scrolled_to(&self) -> u64 {
        self.room().timeline.offset()
    }
    /// The open room while it has no messages, for `--pacing` to bring them.
    pub fn empty_room(&self) -> Option<usize> {
        self.room().messages.is_empty().then_some(self.active)
    }
    /// A view `--pacing` goes to, as a press brings it: a room, or the
    /// settings, which without one open or close.
    pub fn turn_view(&mut self, room: Option<usize>) {
        match room {
            Some(room) => self.go_to_channel(room),
            None if self.appearance.open => self.close_settings(),
            None => self.open_user_settings(),
        }
        self.relayout();
    }
    fn paint_region(&self, s: &mut Surface, region: Rect) {
        let front = self.front();
        let (view, v) = (front.view, front.strip());
        let washed = if front.private() {
            self.washed_private()
        } else {
            self.washed_entries()
        };
        self.note_spot();
        // What marks a message in the channel's own list, and what stands
        // over its rows, has no place over a conversation's.
        let channel = !front.private();
        let wash = channel.then(|| self.wash(s)).flatten();
        let marks = self.marks(front.list());
        s.with_clip(region, |s| {
            // The ground is behind the whole app once there is a wallpaper.
            if channel && !self.wallpapered() {
                s.fill(view, ROOM);
            }
            for i in front.timeline.visible() {
                let y = front.row_top(i);
                let end = y + front.timeline.height(i) as i32;
                if y >= region.y + region.height as i32 || end <= region.y {
                    continue;
                }
                let top = front.row_y(i) + front.messages[i].day_inset(front.style) as i32;
                let under = Rect::new(v.x, top, v.width, (end - top).max(0) as u32);
                let wash = wash.as_ref().filter(|(rows, _)| rows.contains(&i));
                let found = channel && self.shell.found == Some(i);
                if let Some(wash) = wash.map(|(_, wash)| *wash).or(found.then_some(SOFT)) {
                    s.nudged(front.row_nudge(s.scale(), i), |s| s.fill(under, wash));
                }
                self.paint_row(s, &front, i, &marks, washed.contains(&Some(i)));
            }
            if channel {
                self.paint_given(s);
                self.paint_older(s);
                self.paint_entries_over(s);
                self.paint_scroll_bar(s, shell::Scrolled::Room);
            } else {
                self.paint_private_over(s);
            }
        });
    }
    /// Row `i` of `front`, all that scrolls with it: the day and the unread
    /// line over it, the wash while it is `lit`, the lines of its block, its
    /// words with their `marks` and what lies under them.
    pub(super) fn paint_row(
        &self,
        s: &mut Surface,
        front: &Front,
        i: usize,
        marks: &Marks,
        lit: bool,
    ) {
        let (v, scale) = (front.strip(), s.scale());
        let (msg, style) = (&front.messages[i], front.style);
        let tones = &self.appearance.tones;
        let older = transcript::OLDER_REST * i32::from(msg.band);
        let over = 64 * msg.block_lead(style) as i32 + older;
        let at = |start, rest| Top {
            y: front.past(i, over + rest),
            nudge: front.nudge_in((i, over + start), scale, i, over + rest),
        };
        day_divider(s, msg, v, at, front.inset(), tones.line_subtle);
        reading::unread_line(s, msg, v, at, front.unread_inset(), tones.accent_quiet);
        let nudge = front.row_nudge(scale, i);
        if msg.notice().is_some() {
            return s.nudged(nudge, |s| self.paint_talk_notice(s, i));
        }
        self.paint_reply_line(s, front, i);
        s.nudged(nudge, |s| self.paint_message(s, front, i, marks, lit));
        self.draw_extra(s, front, i);
        if !front.private() {
            self.paint_reaction_chips(s, front, i);
        }
        self.paint_notes(s, front, i);
        if self.has_dots(msg) {
            s.nudged(nudge, |s| self.paint_dots(s, front, i));
        }
    }
    /// What of row `i` is counted from its top: all but the lines over the
    /// block and what lies under the words.
    fn paint_message(&self, s: &mut Surface, front: &Front, i: usize, marks: &Marks, lit: bool) {
        let (x, y) = (front.text(), front.row_y(i));
        let (msg, style) = (&front.messages[i], front.style);
        let key = front.key(self.active, i);
        self.paint_entry_wash(s, front.entry_rect(i), key, lit);
        if !msg.grouped {
            self.paint_block_head(s, front, i);
        }
        if msg.pinned() {
            let top = y + msg.head(style) as i32 + 2;
            stellarr_ui::icons::draw(s, "pin", x, top + 5, 12, LILAC);
            // On the baseline of the line's own 15 px, 2.2 px down.
            let line = LineBox::centred(11, top, 22);
            draw(s, x + 16, line, web!("message.pinned"), 11, LILAC);
        }
        if msg.edit.is_some() && front.thread() {
            self.paint_thread_edit(s, front, i);
        } else if msg.edit.is_some() {
            self.paint_inline_edit(s, front, i);
        } else {
            let (_, top) = front.words(i);
            let look = marks.look(&self.appearance.tones, key, i, msg);
            msg.paint_body(s, x, top, front.column, msg.body_type(style), look);
        }
    }
    /// A block's own lines over its first message: the face, the command a
    /// bot answered, the name, its tag and the time.
    fn paint_block_head(&self, s: &mut Surface, front: &Front, i: usize) {
        let spot = self.spot_over(front, i);
        let (msg, style, y) = (&front.messages[i], front.style, front.row_y(i));
        let (left, x) = (front.left(), front.text());
        let end = front.end - front.pad;
        let top = y + msg.head_top(style) as i32;
        self.author_face(s, left, y + msg.face_top(style) as i32, msg);
        if let Some(used) = msg.used_command() {
            let at = top + msg.reply_line(style) as i32;
            label(s, x, at + 2, end, &used, 13, DIM);
        }
        let top = y + msg.author_top(style) as i32;
        let stamp = msg.stamp();
        let tag = msg.tag().or(msg.event_tag());
        // `.msg-tag`: 11 px at 600, faint on the overlay.
        let badge = tag.map_or(0, tag_width);
        let span = front
            .column
            .saturating_sub(time_face().width(stamp) + 8 + badge + if badge > 0 { 8 } else { 0 });
        let (name, author) = (name_face(msg), self.author_of(msg));
        let whole = name.width(author);
        let span = whole.min(span);
        // Where it ends, in 1/64 pixels.
        let mut after = (i64::from(x) << 6)
            + if span == whole {
                name.run_advance(author) as i64
            } else {
                i64::from(span) << 6
            };
        let user_id = msg
            .remote
            .as_ref()
            .map_or_else(|| msg.name(), |m| m.author_id.as_str());
        // `--person-name`: one light tone in both themes.
        let ink = if msg.system() {
            DIM
        } else {
            identity(user_id).1
        };
        let author = shell::ellipsize_face(author, name, span);
        // `.msg-head` sets its items on one baseline, the name's.
        let line = name.line(top, 24);
        name.draw(s, x, line, &author, ink);
        if spot == Some(Spot::Name(i)) {
            // Chrome's underline: a tenth of the 15 px, one under the
            // baseline.
            let y = top + 3 + stellarr_ui::text::baseline(15);
            s.fill(Rect::new(x, y, span, 1), ink);
            let half = self.rail_tone(ink);
            let half = Color::rgba(half.r, half.g, half.b, half.a / 2);
            s.fill(Rect::new(x, y + 1, span, 1), half);
        }
        if let Some(tag) = tag {
            let at = ((after + 32) >> 6) as i32 + 8;
            after = i64::from(draw_tag(s, at, top + 3, tag)) << 6;
        }
        time_face().draw_run(s, after + (8 << 6), line, stamp, DIM);
    }
    /// A tool of the search under the header: the shared icon button.
    fn search_tool(&self, s: &mut Surface, c: Control, r: Rect, name: &str) {
        let state = State {
            hot: self.focus.hovered == Some(c),
            focus: self.keyed(self.focus.focused == Some(c)),
            ..State::default()
        };
        let tool = Button::new(Look::Quiet, "").icon(name, 18);
        self.kit(Place::Room, CANVAS).button(s, r, &tool, state)
    }
    /// `--elev-drawer` under a panel lying over the room.
    pub(super) fn drawer_shadow(&self, s: &mut Surface, r: Rect) {
        s.shadow(r, 0, 8, 24, self.appearance.tones.elev_drawer);
    }
    /// The servers and the rail, the call's dock and your own activity's
    /// row at its foot with `foot`.
    fn paint_rail(&self, s: &mut Surface, foot: bool) {
        let mut list = vec![];
        self.frame_controls(&mut list);
        let g = &self.geometry;
        let rail = g.rail;
        let x = rail.x;
        let end = x + rail.width as i32;
        // Both columns are one drawer under 768 px: a shadow in place of the
        // line at its edge.
        let drawer = g.w < 768;
        if drawer {
            self.drawer_shadow(s, Rect::new(0, 0, end as u32, g.h));
        }
        let columns = [
            (Rect::new(0, 0, x as u32, g.h), CANVAS),
            (Rect::new(x, 0, rail.width, g.h), PANEL),
        ];
        for (r, color) in columns {
            if drawer {
                s.fill(r, color)
            } else {
                self.surface(s, r, color)
            }
        }
        s.border_end(Rect::new(x - 1, 0, 1, g.h), LINE);
        if !drawer {
            s.border_end(Rect::new(end - 1, 0, 1, g.h), LINE);
        }
        if self.live.is_none() {
            icon(s, "brand", (x - 32) / 2, 19, 32, self.appearance.tones.mark);
        }
        s.fill(Rect::new((x - 28) / 2, 68, 28, 1), LINE);
        let server = self
            .live
            .as_ref()
            .map_or("Klub Nocny", |l| l.server.as_str());
        let y = LineBox::in_head(20, 2500, 0, TOP as u32);
        label(s, x + 10, y, self.header_name_end(), server, 20, INK);
        let inside = rail.width - u32::from(!drawer);
        let rule = self.appearance.tones.line_subtle;
        s.border_end(Rect::new(x, 51, inside, 1), rule);
        self.paint_account(s);
        self.paint_rail_list(s);
        for &(c, r) in &list {
            match c {
                Server(i) => self.paint_server(s, c, r, i),
                RailSettings(None) | Manage | Invite => self.paint_header_button(s, c, r),
                Social | Directory | Launch(_) => self.paint_column_tile(s, c, r),
                _ => continue,
            }
            self.rail_focus(s, c, r);
        }
        if foot {
            // Shutting the drawer takes the foot's controls away at once,
            // but not its picture, which slides out with the rail.
            let shown = self.footer_shown_at(g.w, false);
            s.again("rail foot", (), shown, |s| {
                self.paint_rail_update(s);
                self.paint_rail_activity(s);
                self.paint_dock(s);
            });
        }
        self.paint_rail_drag(s);
        self.paint_channel_menu(s);
    }
    /// Both columns in one drawer under 768 px. The rail comes out from
    /// under the servers, so the two travel different ways in the same time.
    fn paint_rail_drawer(&self, s: &mut Surface) {
        let away = s.ease(
            "rail.away",
            (),
            if self.shell.drawer { 0. } else { 1. },
            BASE,
        );
        if away >= 1. {
            return;
        }
        if away <= 0. {
            return self.paint_rail(s, true);
        }
        let g = &self.geometry;
        let (x, h) = (g.rail.x as u32, g.h);
        let rail = Rect::new(g.rail.x, 0, g.w - x, h);
        let servers = Rect::new(0, 0, x, h);
        for (part, by, foot) in [(rail, x + g.rail.width, true), (servers, x, false)] {
            let pose = Pose::REST.moved(-away * by as f32, 0.);
            s.group(pose, part, |s| {
                s.with_clip(part, |s| self.paint_rail(s, foot))
            });
        }
    }
    /// The members' drawer under 1024 px, which comes in from the right.
    fn paint_roster_drawer(&self, s: &mut Surface) {
        let away = if self.overlay() { 0. } else { 1. };
        let away = s.ease("roster.away", (), away, BASE);
        if away <= 0. {
            self.paint_roster(s)
        } else if away < 1. {
            let g = &self.geometry;
            let pose = Pose::REST.moved(away * g.roster.width as f32, 0.);
            s.group(pose, Rect::new(0, 0, g.w, g.h), |s| self.paint_roster(s));
        }
    }
    pub fn draw(&self, s: &mut Surface) {
        s.with_palette(self.appearance.colors, |s| {
            self.paint_scene(s);
            self.paint_drop_overlay(s);
            self.paint_menu(s);
            self.paint_restart(s);
            self.paint_consent(s);
            self.paint_field_menu(s);
            self.draw_incoming(s)
        })
    }
    /// What the room shows under its header: the conversation and its field.
    fn paint_room_view(&self, s: &mut Surface, list: &[(Control, Rect)]) {
        let g = &self.geometry;
        let v = g.viewport;
        let end = g.end();
        if self.shell.search {
            s.fill(Rect::new(v.x, 52, v.width, 42), PANEL);
            self.paint_draft(
                s,
                g.query,
                &self.shell.query,
                Hand::ONE,
                tr!(
                    "Szukaj w historii kanału",
                    "Search channel history",
                    "Kanal durchsuchen"
                ),
                self.focus.focused == Some(Query),
            );
            if self.shell.found.is_none() && !self.shell.query.body.is_empty() {
                icon(s, "warning", end - 125, 62, 18, RED)
            }
        }
        self.paint_old_server(s);
        self.draw_messages(s);
        self.paint_latest(s, list.iter().find(|(c, _)| *c == Latest).map(|&(_, r)| r));
        self.draw_typing(s);
        if let Some(l) = &self.live
            && !l.notice.is_empty()
        {
            let y = g.viewport.y + 2;
            s.rounded(Rect::new(g.field.x, y, g.field.width, 26), 8, PANEL);
            label(
                s,
                g.field.x + 10,
                LineBox::centred(12, y, 26),
                end - 22,
                &l.notice,
                12,
                RED,
            );
        }
        if self.no_text() {
            let y = self.welcome_y();
            let center = v.x + v.width as i32 / 2;
            for (dy, label, size, c) in [
                (
                    1,
                    tr!(
                        "Brak kanałów tekstowych",
                        "No text channels",
                        "Keine Textkanäle"
                    ),
                    18,
                    INK,
                ),
                (
                    32,
                    tr!(
                        "Nie masz tu dostępu do czatu.",
                        "You cannot chat here.",
                        "Du hast hier keinen Chat-Zugriff."
                    ),
                    14,
                    BODY,
                ),
            ] {
                draw(
                    s,
                    center - width(label, size) as i32 / 2,
                    y + dy,
                    label,
                    size,
                    c,
                );
            }
        } else {
            self.paint_composer(s, list);
        }
        for &(c, r) in list {
            match c {
                Welcome(settings) => {
                    let label = if settings {
                        web!("srv.audit.kind.server")
                    } else {
                        web!("friends.title")
                    };
                    s.rounded(r, 10, if settings { FIELD } else { BRAND });
                    if self.focus.hovered == Some(c) || self.focus.focused == Some(c) {
                        s.border(r, 10, 2, LILAC);
                    }
                    draw(
                        s,
                        r.x + (r.width as i32 - width(label, 15) as i32) / 2,
                        LineBox::centred(15, r.y, r.height),
                        label,
                        15,
                        if settings { INK } else { ON_BRAND },
                    );
                }
                Prev => self.search_tool(s, c, r, "arrowUp"),
                Next => self.search_tool(s, c, r, "arrowDown"),
                Close if r.height == 30 => self.search_tool(s, c, r, "x"),
                _ => {}
            }
        }
    }
    fn paint_scene(&self, s: &mut Surface) {
        // The channel and the call each come in anew when they take the room,
        // and a private conversation when it opens from anywhere but another;
        // one behind a picture or in full screen only waits.
        let entrance = if self.friends_shown() {
            Pose::REST
        } else {
            let private = self.social.open;
            let call = !private && self.room_in_call();
            s.play("room.view", (private, call), &VIEW_IN)
        };
        // Reserve the transient sprite atlas for live video. A gallery or
        // attachment behind the call must not displace a visible participant.
        if self.stage_fullscreen() {
            s.clear(CANVAS);
            self.paint_call_view(s);
            self.paint_activity_overlay(s);
            self.paint_share_question(s);
            return;
        }
        if let Some(pose) = self.gallery_pose(s) {
            // A video fills the window from its page.
            if self.paint_clip_viewer(s) {
                self.paint_share_question(s);
                return;
            }
            // What it opened over shows until the viewer has come in.
            if pose != Pose::REST {
                self.paint_page(s, entrance)
            }
            self.paint_gallery(s, pose);
            self.paint_share_question(s);
            return;
        }
        self.paint_page(s, entrance)
    }
    /// The program's own page, under the viewer and the stage. `entrance` is
    /// how far the room has come in.
    fn paint_page(&self, s: &mut Surface, entrance: Pose) {
        if self.paint_clip_viewer(s) {
            self.paint_share_question(s);
            return;
        }
        if self.social.open {
            self.draw_social(s, entrance);
            self.paint_words_note(s, select::List::Private);
            self.paint_code_menu(s);
            self.paint_code_list(s);
            // The dock in the messages rail opens its panels as the server
            // rail's does.
            self.paint_dock_note(s);
            self.paint_save_note(s);
            if !self.stage_shown() {
                self.paint_pop(s);
            }
            self.paint_account_panel(s);
            self.paint_frame_title(s, self.frame_title());
            self.paint_dm_title(s);
            self.paint_server_sheet(s);
            if self.tools.is_open() && !self.appearance.open {
                self.draw_tools(s);
            }
            self.paint_dm_menu(s);
            if self.appearance.open {
                self.paint_account_settings(s);
                self.paint_encryption_dialog(s);
                self.paint_security_step(s);
                self.draw_tools(s);
            }
            self.paint_crop_card(s);
            self.paint_share_question(s);
            self.paint_card(s);
            self.paint_activity_top(s);
            return;
        }
        let g = &self.geometry;
        let compact = g.viewport.x == 0;
        let list = self.room_controls();
        let members = if g.w < 1024 { 0 } else { g.roster.width };
        self.paint_ground(s, g.view.x, (g.w - members) as i32);
        self.paint_header(s, &list);
        // A thread spread over the room takes its place, and shows what is
        // behind both through a wallpaper's see-through surfaces.
        let gone = g.w >= 1280 && self.room_covered() && self.wallpapered();
        s.group(entrance, g.view, |s| {
            if self.room_in_call() {
                self.paint_call_view(s)
            } else if !gone {
                self.paint_room_view(s, &list)
            }
        });
        self.paint_activity_room(s);
        // The room's own panel, so the drawers and their dimmer go over it.
        let enlarged = self.activity_enlarged();
        if !enlarged {
            self.paint_channel_panel(s);
        }
        let covered = self.overlay() || self.shell.drawer;
        let dim = s.ease("room.dim", (), if covered { 1. } else { 0. }, BASE);
        let x = g.rail.x;
        if !compact {
            if dim > 0. {
                let servers = Rect::new(0, 0, x as u32, g.h);
                s.with_clip(servers, |s| self.paint_rail(s, false))
            } else {
                self.paint_rail(s, true)
            }
        }
        if dim > 0. {
            let all = Rect::new(0, 0, g.w, g.h);
            let scrim = self.appearance.tones.scrim;
            s.group(Pose::faded(dim), all, |s| s.fill(all, scrim));
        }
        if compact {
            self.paint_rail_drawer(s)
        } else if dim > 0. {
            // From 768 px the channels stand over the dimmer, lit and at hand
            // while the members' drawer is open; the servers lie under it.
            let channels = Rect::new(x, 0, g.w - x as u32, g.h);
            s.with_clip(channels, |s| self.paint_rail(s, true))
        }
        if g.w < 1024 {
            self.paint_roster_drawer(s)
        } else if g.roster.width > 0 && !enlarged {
            self.paint_roster(s)
        }
        self.paint_suggestions(s);
        self.paint_save_note(s);
        self.paint_words_note(s, select::List::Front);
        self.paint_words_note(s, select::List::Thread);
        self.paint_card(s);
        // The bio's and a sound's grid are drawn by their own dialogs.
        self.paint_field_emoji(s);
        self.paint_entry_layers(s);
        self.draw_gifs(s);
        self.paint_channel_timing(s);
        self.paint_account_panel(s);
        self.paint_activity_overlay(s);
        self.paint_frame_title(s, self.frame_title());
        self.paint_server_sheet(s);
        self.paint_dock_note(s);
        self.paint_box_title(s);
        if !self.stage_shown() {
            self.paint_pop(s);
        }
        if self.appearance.open {
            self.paint_account_settings(s);
            self.paint_encryption_dialog(s);
            self.paint_security_step(s);
        }
        self.paint_crop_card(s);
        self.draw_tools(s);
        self.paint_share_question(s);
    }
}
