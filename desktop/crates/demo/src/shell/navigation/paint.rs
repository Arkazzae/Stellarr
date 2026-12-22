//! The rail's list as the web draws it while things in it move: groups and
//! threads that fold, rows that make way for a carried one, and someone
//! carried onto a voice channel.
use super::*;
use crate::shell::scroll_bar::Scrolled;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{BASE, Calm, FAST, Keyframes, Pose, SLOW, STANDARD, Timing};
use stellarr_ui::text::{Face, LineBox};

/// `[data-drag="shifted"]`, with the web's own rule for less motion.
const ASIDE: Timing = BASE.calm(Calm::None);
/// `[data-settling]`: how much of the way back is still ahead.
const SETTLE: Keyframes<f32> =
    Keyframes::new(BASE.ms, STANDARD, 0., &[(0., 1.), (1., 0.)]).calm(Calm::None);
/// `msgIn`, for your own row when you sit down.
const ARRIVE: Keyframes<Pose> = Keyframes::new(
    200,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 8.)), (1., Pose::REST)],
);
/// The shadow under what is carried, the same in every theme.
pub(in crate::shell) const LIFTED: Color = Color::rgba(0, 0, 0, 115);
/// How soon after leaving a seat a seat elsewhere is the same person moving.
const MOVE_GAP_MS: u64 = 1500;
/// `THREAD_ROW_HEIGHT`: what the web's `max-height` eases to for a thread.
const THREAD_ROOM: f32 = 44.;

/// What folds in the rail: a group's rows or a channel's threads.
pub(super) enum Fold<'a> {
    Group(&'a SectionKey),
    Threads(usize),
}
/// The rail from the top down.
pub(super) enum Spot {
    Row(Control, Rect),
    /// The line of a section with no channels.
    Empty(usize, Rect),
    /// Why the last move failed.
    Failed(Rect),
    /// What follows, up to its `Shut`, is folding: it shows inside that box
    /// and at that opacity.
    Open,
    Shut(Rect, f32),
}
/// What was carried, on its way from where it was let go to its place.
pub(in crate::shell) struct Settle {
    pub id: String,
    /// How far below its place it was let go.
    pub from: i32,
    pub at: u64,
}
/// Your seat in the server's voice channels: sitting down plays a row's
/// entrance, changing channels doesn't.
#[derive(Default)]
pub(in crate::shell) struct Seat {
    taken: bool,
    left: Option<u64>,
    pub(super) arrived: Option<u64>,
}
/// How a row looks because of a drag.
#[derive(Clone, Copy, Default)]
pub(in crate::shell) struct Look {
    /// Lifted off its place.
    pub carried: bool,
    /// It would take what is carried.
    pub taking: bool,
}
/// Everything that moves in the list right now.
struct Flow {
    origin: i32,
    lift: Option<Lift>,
    /// The top and height of what is settling, and how far off it is.
    settle: Option<(i32, i32, i32)>,
    /// The voice channel under the person being carried.
    zone: Option<usize>,
}

/// Tells the rows apart for as long as one order of the rail lasts.
fn row_key(c: Control) -> (u8, usize, usize) {
    match c {
        Group(i) => (0, i, 0),
        Channel(i) => (1, i, 0),
        ThreadList(i) => (2, i, 0),
        ThreadRow(i, n) => (3, i, n),
        Voice(i) => (4, i, 0),
        Occupant(i, n) => (5, i, n),
        _ => (6, 0, 0),
    }
}
/// Where the fold that `spots` start in ends.
fn shut(spots: &[Spot]) -> usize {
    let mut depth = 0;
    let end = spots.iter().position(|spot| match spot {
        Spot::Open => {
            depth += 1;
            false
        }
        Spot::Shut(..) if depth > 0 => {
            depth -= 1;
            false
        }
        spot => matches!(spot, Spot::Shut(..)),
    });
    end.unwrap_or(spots.len())
}

impl Flow {
    /// Where a row that stands at `r` is drawn; none while the other pass,
    /// under or over it, draws it.
    fn place(&self, s: &mut Surface, key: (u8, usize, usize), r: Rect, over: bool) -> Option<Rect> {
        let y = r.y - self.origin;
        let by = match &self.lift {
            Some(lift) if lift.holds(y) != over => return None,
            // The pointer carries it at once, everything else slides.
            Some(lift) if over && !lift.keys => lift.moves(y),
            Some(lift) => {
                let by = s.ease_in("rail.aside", key, 0., lift.moves(y) as f32, ASIDE);
                by.round() as i32
            }
            None => match self.settle {
                Some((top, height, by)) if (top..top + height).contains(&y) => by,
                _ => 0,
            },
        };
        Some(Rect::new(r.x, r.y + by, r.width, r.height))
    }
}

impl ChatScene {
    /// Everything in the rail's list, a group's rows only as far as `open`
    /// has them: how much of their height, and how solid. Returns the
    /// height of the whole.
    pub(super) fn walk_rail(
        &self,
        nav: &Navigation,
        open: &mut dyn FnMut(Fold) -> (f32, f32),
        visit: &mut dyn FnMut(Spot),
    ) -> i32 {
        // Its height at rest says whether the scrollbar takes its room.
        let column = self.rail_column(0);
        let tall = self.walk_rows(nav, column, &mut self.at_rest(nav), &mut |_| {});
        self.walk_rows(nav, self.rail_column(tall), open, visit)
    }
    fn walk_rows(
        &self,
        nav: &Navigation,
        column: Rect,
        open: &mut dyn FnMut(Fold) -> (f32, f32),
        visit: &mut dyn FnMut(Spot),
    ) -> i32 {
        let row = |y, h| Rect::new(column.x, column.y + y, column.width, h);
        let sizes = self.rail_sizes();
        let (tall, caption) = (sizes.row, sizes.caption + 4);
        let mut y = 12;
        let events = self.events_row(row(y, tall), &mut |c, r| visit(Spot::Row(c, r)));
        y += events;
        for (i, g) in nav.groups.iter().enumerate() {
            if i > 0 || matches!(g.key, SectionKey::Section(_)) {
                // The space under the events row runs into the caption's own.
                y += if i == 0 && events > 0 { 12 } else { 16 };
            }
            visit(Spot::Row(Group(i), row(y, caption)));
            y += caption as i32;
            let (height, level) = open(Fold::Group(&g.key));
            if height <= 0. {
                continue;
            }
            let (top, still) = (y, height >= 1. && level >= 1.);
            if !still {
                visit(Spot::Open);
            }
            if g.rows.is_empty() && matches!(g.key, SectionKey::Section(_)) {
                visit(Spot::Empty(i, row(y, 29)));
                y += 29;
            }
            for &(c, _) in &g.rows {
                match c {
                    Voice(n) => {
                        y += self.voice_row(n, row(y, tall), &mut |c, r| visit(Spot::Row(c, r)))
                    }
                    Channel(n) => {
                        visit(Spot::Row(c, row(y, tall)));
                        if let Some(r) = self.thread_toggle(n, row(y, tall)) {
                            visit(Spot::Row(ThreadList(n), r));
                        }
                        y += tall as i32;
                        y += self.walk_threads(n, row(y, 0), open, visit);
                    }
                    _ => {}
                }
            }
            if !still {
                let tall = (y - top) as f32 * height;
                // The web's body is a grid row of less than 1fr in a box as
                // tall as that row: its share is taken of it once more.
                let clip = (tall * height).round() as u32;
                visit(Spot::Shut(row(top, clip), level));
                y = top + tall.round() as i32;
            }
        }
        if let Some(words) = &self.shell.move_error {
            let lines = Face::regular(12)
                .wrap(words, column.width.saturating_sub(24))
                .count() as u32;
            // 7 px over and under lines of 16.2 px.
            let at = row(y + 6, 14 + (lines * 81).div_ceil(5));
            visit(Spot::Failed(Rect::new(
                at.x + 4,
                at.y,
                at.width - 8,
                at.height,
            )));
            y += 6 + at.height as i32;
        }
        y + 12
    }
    /// The threads of channel `i` under its row, from the top of `at`.
    fn walk_threads(
        &self,
        i: usize,
        at: Rect,
        open: &mut dyn FnMut(Fold) -> (f32, f32),
        visit: &mut dyn FnMut(Spot),
    ) -> i32 {
        let count = self.thread_count(i);
        if count == 0 {
            return 0;
        }
        let (height, level) = open(Fold::Threads(i));
        if height <= 0. {
            return 0;
        }
        let still = height >= 1. && level >= 1.;
        if !still {
            visit(Spot::Open);
        }
        let sizes = self.rail_sizes();
        for n in 0..count {
            let top = sizes.threads(n);
            let r = Rect::new(
                at.x,
                at.y + top as i32,
                at.width,
                sizes.threads(n + 1) - top,
            );
            visit(Spot::Row(ThreadRow(i, n), r));
        }
        let all = sizes.threads(count);
        if still {
            return all as i32;
        }
        let shown = all.min((count as f32 * THREAD_ROOM * height).round() as u32);
        visit(Spot::Shut(Rect::new(at.x, at.y, at.width, shown), level));
        shown as i32
    }
    /// How far each fold is open once nothing moves.
    pub(super) fn at_rest(&self, nav: &Navigation) -> impl FnMut(Fold) -> (f32, f32) {
        move |fold| {
            let open = f32::from(u8::from(self.unfolded(nav, &fold)));
            (open, open)
        }
    }
    /// Whether what folds is open once it is at rest.
    pub(super) fn unfolded(&self, nav: &Navigation, fold: &Fold) -> bool {
        match fold {
            Fold::Group(key) => {
                let mut closed = self.shell.collapsed.iter();
                !closed.any(|&i| nav.groups.get(i).is_some_and(|g| g.key == **key))
            }
            Fold::Threads(i) => self.listed_threads(*i) > 0,
        }
    }

    /// Follows your seat, and forgets what has come to rest.
    pub(super) fn list_tick(&mut self, now: u64) {
        let me = &self.shell.me_id;
        let mut seats = self.voice.iter().flat_map(|v| v.members.values()).flatten();
        let taken = seats.any(|m| m.user_id == *me);
        let seat = &mut self.shell.seat;
        if taken != seat.taken {
            seat.taken = taken;
            if !taken {
                seat.left = Some(now);
            } else if seat
                .left
                .is_none_or(|t| now.saturating_sub(t) > MOVE_GAP_MS)
            {
                seat.arrived = Some(now);
            }
        }
        let over = |at: u64, timing: Timing| now.saturating_sub(at) > u64::from(timing.ms);
        if self.shell.settle.as_ref().is_some_and(|m| over(m.at, BASE)) {
            self.shell.settle = None;
        }
        if let Some((_, at)) = &mut self.shell.scrolled_from
            && over(*at.get_or_insert(now), SLOW)
        {
            self.shell.scrolled_from = None;
        }
    }

    /// The list as it is drawn now, and how far it is scrolled.
    pub(super) fn rail_spots(&self, s: &mut Surface) -> (Vec<Spot>, i32) {
        let mut spots = vec![];
        let Some(nav) = &self.shell.navigation else {
            self.nav(|c, r| spots.push(Spot::Row(c, r)));
            return (spots, self.shell.rail_y);
        };
        let server = self.shell.server;
        let mut ease = |fold: Fold| {
            let open = f32::from(u8::from(self.unfolded(nav, &fold)));
            match fold {
                // `.collapsible`: the height and the opacity go together.
                Fold::Group(key) => {
                    let open = s.ease("rail.fold", (server, key), open, SLOW);
                    (open, open)
                }
                Fold::Threads(i) => {
                    let id = (server, self.rail_room_id(Channel(i)));
                    let level = s.ease("rail.threads.level", id, open, FAST.calm(Calm::None));
                    (
                        s.ease("rail.threads", id, open, BASE.calm(Calm::None)),
                        level,
                    )
                }
            }
        };
        let tall = self.walk_rail(nav, &mut ease, &mut |spot| spots.push(spot));
        // A list that gets shorter under the end of the scroll takes it back
        // as it shrinks, not at once.
        let mut scroll = self.shell.rail_y;
        if let Some((from, _)) = self.shell.scrolled_from {
            let end = tall - self.geometry.rail.height as i32;
            scroll = scroll.max(from.min(end));
        }
        let by = self.shell.rail_y - scroll;
        for spot in spots.iter_mut().filter(|_| by != 0) {
            match spot {
                Spot::Row(_, r) | Spot::Empty(_, r) | Spot::Failed(r) | Spot::Shut(r, _) => {
                    r.y += by
                }
                Spot::Open => {}
            }
        }
        (spots, scroll)
    }
    pub(crate) fn paint_rail_list(&self, s: &mut Surface) {
        let rail = self.geometry.rail;
        s.with_clip(rail, |s| {
            let (spots, scroll) = self.rail_spots(s);
            let settle = self.shell.settle.as_ref().and_then(|m| {
                let (top, height) = self.rail_span(&m.id)?;
                let by = m.from as f32 * s.play_from(m.at, &SETTLE);
                Some((top, height, by.round() as i32))
            });
            let flow = Flow {
                origin: rail.y - scroll,
                lift: self.rail_lift(),
                settle,
                zone: self.rail_carry().and_then(|(_, zone)| zone),
            };
            self.paint_spots(s, &spots, &flow, false);
            let Some(lift) = &flow.lift else { return };
            // `[data-drag="carried"]`: a ground of its own, so its threads
            // and people read over what they cross.
            let (top, tall) = lift.rest();
            let column = self.rail_column(self.nav(|_, _| {}));
            let at = Rect::new(column.x, flow.origin + top, column.width, tall);
            let Some(card) = flow.place(s, (8, 0, 0), at, true) else {
                return;
            };
            if matches!(lift.handle, Group(_)) {
                s.shadow(card, 6, 4, 14, LIFTED);
            }
            s.rounded(card, 6, PANEL);
            self.paint_spots(s, &spots, &flow, true);
        });
        self.paint_scroll_bar(s, Scrolled::Rail);
        self.paint_scroll_bar(s, Scrolled::Servers);
    }
    /// Draws the list without what is carried, or only that.
    fn paint_spots(&self, s: &mut Surface, spots: &[Spot], flow: &Flow, over: bool) {
        let rail = self.geometry.rail;
        let mut at = 0;
        while let Some(spot) = spots.get(at) {
            at += 1;
            match *spot {
                Spot::Open => {
                    let end = at + shut(&spots[at..]);
                    let inside = &spots[at..end];
                    at = end + 1;
                    if let Some(&Spot::Shut(clip, level)) = spots.get(end)
                        && let Some(clip) = clip.intersection(rail)
                    {
                        s.group(Pose::faded(level), clip, |s| {
                            s.with_clip(clip, |s| self.paint_spots(s, inside, flow, over))
                        });
                    }
                }
                Spot::Shut(..) => {}
                Spot::Row(c, r) => {
                    if let Some(r) = flow.place(s, row_key(c), r, over)
                        && r.intersection(rail).is_some()
                    {
                        let lift = flow.lift.as_ref();
                        let look = Look {
                            carried: lift.is_some_and(|l| l.handle == c),
                            taking: match c {
                                Group(i) => lift.is_some_and(|l| l.into == Some(i)),
                                Voice(i) => flow.zone == Some(i),
                                _ => false,
                            },
                        };
                        self.paint_rail_row(s, c, r, look);
                    }
                }
                Spot::Empty(i, r) => {
                    if let Some(r) = flow.place(s, (7, i, 0), r, over) {
                        let end = r.x + r.width as i32 - 8;
                        // 4 px over a line of 19.2 px.
                        let y = LineBox::below(12, 1920, r.y, 400);
                        view::label(s, r.x + 8, y, end, web!("section.empty"), 12, DIM);
                    }
                }
                Spot::Failed(r) => {
                    if !over {
                        self.paint_move_error(s, r);
                    }
                }
            }
        }
    }
    fn paint_rail_row(&self, s: &mut Surface, c: Control, r: Rect, look: Look) {
        match c {
            Group(_) | VoiceGroup => self.paint_caption(s, c, r, look),
            Events => self.paint_events_row(s, r),
            ThreadList(i) => self.paint_thread_toggle(s, c, r, i),
            ThreadRow(i, n) => self.paint_thread_row(s, r, i, n),
            Channel(i) => self.paint_channel(s, c, r, i, look),
            Voice(i) => self.paint_voice(s, c, r, i, look),
            _ => {}
        }
        self.rail_focus(s, c, r);
        if let Some((cog, r)) = self.row_cog(c, r) {
            self.paint_cog(s, cog, r);
            self.rail_focus(s, cog, r);
        }
        if let Voice(i) = c
            && let Some((mark, r)) = self.voice_mark(c, r)
        {
            self.paint_voice_mark(s, i, r);
            self.rail_focus(s, mark, r);
        }
        if let Some((button, r)) = self.caption_button(c, r) {
            self.paint_caption_button(s, button, r);
            self.rail_focus(s, button, r);
        }
    }
    /// `.rail-move-error`.
    fn paint_move_error(&self, s: &mut Surface, r: Rect) {
        let Some(words) = &self.shell.move_error else {
            return;
        };
        s.rounded(r, 6, self.appearance.tones.danger_soft);
        let face = Face::regular(12);
        for (n, line) in face.wrap(words, r.width - 16).enumerate() {
            let y = LineBox::below(12, 1620, r.y + 7, 1620 * n as i32);
            face.draw(s, r.x + 8, y, line, RED);
        }
    }
    /// How solid someone's row in the rail is, and where it comes from: it
    /// stands back while they are carried or on their way, and yours comes
    /// in when you sit down.
    pub(in crate::shell) fn seat_pose(&self, s: &mut Surface, user: &str) -> Pose {
        let mut pose = Pose::REST;
        if user == self.shell.me_id
            && let Some(at) = self.shell.seat.arrived
        {
            pose = s.play_from(at, &ARRIVE);
        }
        if self.rail_carry().is_some_and(|(id, _)| id == user) {
            pose.opacity *= 0.35;
        } else if self.person_moving(user) {
            pose.opacity *= 0.55;
        }
        pose
    }
    /// `.voice-channel-drop`: the ground of a channel that would take the
    /// person being carried, and over its rows the dashed outline.
    pub(in crate::shell) fn paint_zone(
        &self,
        s: &mut Surface,
        id: &str,
        r: Rect,
        taking: bool,
        rows: impl FnOnce(&mut Surface),
    ) {
        let line = self.appearance.tones.line_strong;
        let lit = |c| if taking { c } else { Color::default() };
        let ground = s.ease("rail.zone", id, lit(OVER), FAST);
        let edge = s.ease("rail.zone.edge", id, lit(line), FAST);
        if ground.a > 0 {
            s.rounded(r, 10, ground);
        }
        rows(s);
        if edge.a > 0 {
            dashed(s, r, 10, edge);
        }
    }
    /// `.caret`: a quarter back once what it opens is folded.
    pub(in crate::shell) fn paint_caret(
        &self,
        s: &mut Surface,
        c: Control,
        (x, y): (i32, i32),
        folded: bool,
        ink: Color,
    ) {
        let to = if folded { -90. } else { 0. };
        let server = self.shell.server;
        let turn = match (c, &self.shell.navigation) {
            (ThreadList(i), _) => {
                let id = (server, self.rail_room_id(Channel(i)), i);
                s.ease("rail.threads.caret", id, to, BASE.calm(Calm::None))
            }
            (Group(i), Some(nav)) => {
                let id = (server, nav.groups.get(i).map(|g| &g.key));
                s.ease("rail.caret", id, to, BASE)
            }
            _ => s.ease("rail.caret", (server, row_key(c)), to, BASE),
        };
        if turn == 0. {
            return icon(s, "caret", x, y, 10, ink);
        }
        if turn == -90. {
            return stellarr_ui::icons::draw_turned(s, "caret", x, y, 10, ink);
        }
        let turned = Pose::REST.turned(turn);
        s.group(turned, Rect::new(x, y, 10, 10), |s| {
            icon(s, "caret", x, y, 10, ink)
        });
    }
}

/// A dashed line 1 px wide inside a rounded box, as the browser draws one:
/// 3 px drawn and about 2 px left out, a whole number of times round it.
pub(crate) fn dashed(s: &mut Surface, r: Rect, radius: u32, color: Color) {
    use std::f32::consts::FRAC_PI_2;
    let (w, h, c) = (r.width as f32, r.height as f32, radius as f32);
    let bend = FRAC_PI_2 * (c - 0.5);
    // Clockwise from the end of the top left corner.
    let sides = [w - 2. * c, bend, h - 2. * c, bend];
    let round = 2. * sides.iter().sum::<f32>();
    let point = |mut at: f32| {
        let mut side = 0;
        while side < 7 && at >= sides[side % 4] {
            at -= sides[side % 4];
            side += 1;
        }
        let turn = (at / bend).min(1.) * FRAC_PI_2;
        let (sin, cos) = (turn.sin() * (c - 0.5), turn.cos() * (c - 0.5));
        match side {
            0 => (c + at, 0.5),
            1 => (w - c + sin, c - cos),
            2 => (w - 0.5, c + at),
            3 => (w - c + cos, h - c + sin),
            4 => (w - c - at, h - 0.5),
            5 => (c - sin, h - c + cos),
            6 => (0.5, h - c - at),
            _ => (c - cos, c - sin),
        }
    };
    let count = (round / 5.).round().max(1.);
    for n in 0..count as u32 {
        let from = n as f32 * round / count;
        let (a, b) = (point(from), point(from + 3.));
        // Along a straight side a dash has its own length and the line's
        // width; round a corner, whatever holds that much of the bend.
        let span = |a: f32, b: f32, along: bool| {
            let over = if along { 0. } else { 0.5 };
            let least = (a.min(b) - over).round() as i32;
            let most = (a.max(b) + over).round() as i32;
            (least, (most - least).max(1) as u32)
        };
        let (x, w) = span(a.0, b.0, a.1 == b.1);
        let (y, h) = span(a.1, b.1, a.0 == b.0);
        let clip = Rect::new(r.x + x, r.y + y, w, h);
        s.with_clip(clip, |s| s.border(r, radius, 1, color));
    }
}
