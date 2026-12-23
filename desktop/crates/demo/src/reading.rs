//! Where the reader is in a channel, as on the web transcript: the unread
//! line (`transcriptRows.ts`, `unread.ts`), the way back down
//! (`useArrivals.ts`), jumps to a message (`useJumpTo.ts`) and the page
//! before the oldest message (`useOlderHistory.ts`).
use super::*;
use live::Landed;
use smooth::Goal;
use std::cell::Cell;
use stellarr_client::chat_ops::ResultView;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Keyframes, Pose, STANDARD};
use stellarr_ui::text::{Face, LineBox};
use transcript::{Origin, Top};

/// Within this distance of the end the reader counts as reading the latest:
/// new messages are followed and the way back down is not offered.
pub(crate) const AT_BOTTOM: i64 = 48;
/// Older history is asked for once the top is this close.
pub(crate) const OLDER_MARGIN: u64 = 900;
/// Older pages one jump may load before the reader is asked to pick again.
pub(super) const JUMP_PAGES: u8 = 5;
/// `jumpFlash`: the wash on a jump's target holds, then fades out.
const FLASH: Keyframes<f32> = Keyframes::new(1200, STANDARD, 0., &[(0., 1.), (0.7, 1.), (1., 0.)]);
/// `jumpIn`: the way back down rises into its place.
const JUMP_IN: Keyframes<Pose> = Keyframes::new(
    140,
    STANDARD,
    Pose::REST,
    &[(0., Pose::faded(0.).moved(0., 6.)), (1., Pose::REST)],
);
/// Lookup tokens for older pages, apart from the panel's and the rail's.
const PAGE_TOKEN: u64 = 1 << 62;
/// `.day-sep`: 12 px on 1.6 with 18 px over it and 12 under.
pub(super) const DAY_LINE: u32 = 49;
/// What it has over that, in 1/64 px, as a browser keeps heights.
pub(super) const DAY_REST: i32 = 12;
/// `.unread-sep`, the "Nowe wiadomości" line above the first unread block:
/// 11 px on 1.6 with 10 px over it and 6 under.
pub(super) const UNREAD_LINE: u32 = 34;
pub(super) const UNREAD_REST: i32 = -26;
/// How far past the 18th pixel of it its rules are, in 1/64 px.
const UNREAD_RULE: i32 = 19;

#[derive(Default)]
pub(super) struct Reading {
    /// The worker's first loaded message after the read mark.
    boundary: Option<String>,
    /// The message whose block the unread line is drawn above.
    line: Option<String>,
    /// A message landed below while the reader was further up.
    missed: bool,
    token: u64,
    /// One older page at a time, for scrolling, the button and jumps alike.
    loading: bool,
    /// The oldest message when a page was last asked for. The same oldest
    /// message is not asked from again until the top margin is re-entered.
    asked: Option<Option<String>>,
    near: bool,
    /// A message being looked for, with the older pages it may still load.
    pub(super) jump: Option<(String, u8)>,
    flash: Option<Flash>,
}

struct Flash {
    id: String,
    rows: std::ops::Range<usize>,
    /// The clock of the first frame that showed it.
    since: Cell<Option<u64>>,
}

impl Reading {
    /// Another channel opens at its end with nothing carried over. The token
    /// survives, so a page asked for in the old channel is ignored.
    pub(super) fn leave(&mut self) {
        *self = Self {
            token: self.token,
            ..Self::default()
        };
    }
    /// The way back down names what landed there.
    pub(super) fn missed(&self) -> bool {
        self.missed
    }
    /// An older page is on its way; the header button waits for it.
    pub(super) fn loading(&self) -> bool {
        self.loading
    }
}

pub(super) fn outside() -> &'static str {
    tr!(
        "Wiadomość poza dostępną historią.",
        "Message outside available history.",
        "Nachricht außerhalb des Verlaufs."
    )
}

/// `.unread-sep`: a short accent rule, the label in capitals and a rule to
/// the edge, under the day heading when the block also starts a day. `at` as
/// for [view::day_divider].
#[inline]
pub(super) fn unread_line(
    s: &mut Surface,
    msg: &Row,
    v: Rect,
    at: impl Fn(i32, i32) -> Top,
    pad: i32,
    rule: Color,
) {
    if let Some(meta) = msg.remote.as_deref().filter(|m| m.unread) {
        let over = (64 * DAY_LINE as i32 + DAY_REST) * i32::from(meta.day_start);
        let tops = (at(over, over), at(over, over + UNREAD_RULE));
        paint_unread_line(s, v, tops, pad, rule)
    }
}
/// The words count from the first top and the rules from the second.
fn paint_unread_line(s: &mut Surface, v: Rect, tops: (Top, Top), pad: i32, rule: Color) {
    let left = v.x + pad;
    let right = v.x + v.width as i32 - pad;
    let text = web!("message.unread").to_uppercase();
    let face = Face::new(11, 600).tracking(60);
    let start = left + 22;
    let end = start + face.width(&text) as i32 + 10;
    let (words, rules) = tops;
    let line = LineBox::below(11, 1760, words.y + 10, 0);
    s.nudged(words.nudge, |s| {
        view::label_face(s, start, line, right, &text, face, LILAC)
    });
    let y = rules.y + 18;
    s.nudged(rules.nudge, |s| {
        s.fill(Rect::new(left, y, 12, 1), rule);
        s.fill(Rect::new(end, y, (right - end).max(0) as u32, 1), rule);
    });
}

/// `.tr-jump`: the named pill's 13/600.
fn jump_face() -> Face {
    Face::new(13, 600)
}

/// The rows of the block holding row `i`: its head and the rows grouped under it.
pub(super) fn block(rows: &[Row], i: usize) -> std::ops::Range<usize> {
    let head = (0..=i).rev().find(|&j| !rows[j].grouped).unwrap_or(0);
    let end = (i + 1..rows.len())
        .find(|&j| !rows[j].grouped)
        .unwrap_or(rows.len());
    head..end
}

/// The last row the server has: the end, but for your own message still on
/// its way.
pub(super) fn newest(rows: &[Row]) -> Option<usize> {
    rows.iter().rposition(|row| !row.outgoing())
}

pub(super) fn find(rows: &[Row], id: &str) -> Option<usize> {
    rows.iter()
        .rposition(|row| row.remote.as_ref().is_some_and(|m| m.id == id))
}

impl ChatScene {
    /// The worker's unread boundary for the open channel. The snapshot that
    /// follows places the line.
    pub fn unread_from(&mut self, index: usize, id: Option<String>) {
        if self.active == index
            && let Some(l) = &mut self.live
        {
            l.reading.boundary = id;
        }
    }

    /// Pixels of history below the viewport.
    fn below(&self) -> i64 {
        let t = &self.room().timeline;
        (t.max_offset() - t.offset()) as i64
    }
    pub(super) fn at_bottom(&self) -> bool {
        self.below() <= AT_BOTTOM
    }
    /// After a snapshot: the end for a first page, and for a new message if
    /// the reader was within reach of it (`near`), which is otherwise noted
    /// for the way back down. Whatever else changed leaves the reader where
    /// they were (`useTranscriptScroll.ts`). Then place the unread line, keep
    /// a jump and its wash on their message and ask for older history if the
    /// top is near.
    pub(super) fn settle_reading(&mut self, landed: Landed, near: bool) {
        if landed == Landed::Fresh || landed == Landed::Arrived && near {
            self.stop_glide();
            self.rooms[self.active].timeline.scroll_to_end();
        } else if landed == Landed::Arrived
            && let Some(l) = &mut self.live
        {
            l.reading.missed = true;
        }
        self.place_unread_line();
        self.follow_flash();
        self.continue_jump();
        self.check_older(false);
        self.reach_end();
    }

    /// Your own message takes the list to its end wherever the reader was,
    /// and leaves nothing above it unread.
    pub(super) fn follow_outgoing(&mut self) {
        self.stop_glide();
        self.rooms[self.active].timeline.scroll_to_end();
        self.outgoing_gone();
    }
    /// After a row went that the server never had.
    pub(super) fn outgoing_gone(&mut self) {
        self.place_unread_line();
        self.follow_flash();
        self.reach_end();
    }

    /// The line goes above the first block that started after the mark,
    /// never inside one. A block of the reader's own clears everything above
    /// it and server notices are not counted, as in `findFirstUnreadGroup`.
    fn place_unread_line(&mut self) {
        let Some(l) = &mut self.live else { return };
        let r = &mut l.reading;
        if r.boundary.is_none() && r.line.is_none() {
            return;
        }
        let room = &mut self.rooms[self.active];
        let target = r
            .boundary
            .as_deref()
            .and_then(|id| find(&room.messages, id))
            .and_then(|b| {
                let mut first = None;
                for (i, row) in room.messages.iter().enumerate().skip(b) {
                    match row.remote.as_ref().filter(|_| !row.grouped) {
                        Some(m) if m.own => first = None,
                        Some(_) if !row.system() => first = first.or(Some(i)),
                        _ => {}
                    }
                }
                first
            });
        let old = r.line.as_deref().and_then(|id| find(&room.messages, id));
        r.line = target.map(|i| room.messages[i].remote.as_ref().unwrap().id.clone());
        if old == target {
            return;
        }
        let style = self.appearance.style;
        for (i, on) in [(old, false), (target, true)] {
            if let Some(i) = i {
                room.set_lead(i, style, |row| row.remote.as_mut().unwrap().unread = on);
            }
        }
    }

    /// Nothing is missed once the reader is back at the end.
    fn reach_end(&mut self) {
        if self.live.as_ref().is_some_and(|l| l.reading.missed) && self.at_bottom() {
            self.live.as_mut().unwrap().reading.missed = false;
        }
    }

    /// After the reader scrolled: the way back down, and older history near
    /// the top.
    pub(super) fn scrolled(&mut self) {
        if self.live.is_some() && !self.no_text() {
            self.reach_end();
            self.check_older(true);
        }
    }

    /// The way back to the newest message, shown while the end is off screen:
    /// a round arrow, or the named pill once something arrived down there.
    pub(super) fn latest_rect(&self) -> Option<Rect> {
        self.latest_place()
            .filter(|_| !self.overlay() && !self.shell.drawer)
    }
    /// The same under a drawer, where it shows and can't be reached.
    pub(super) fn latest_place(&self) -> Option<Rect> {
        let l = self.live.as_ref()?;
        if self.no_text()
            || self.social.open
            || self.gallery_open()
            || self.room_covered()
            || self.room_in_call()
            || self.at_bottom()
        {
            return None;
        }
        Some(self.jump_place(self.geometry.viewport, l.reading.missed))
    }
    /// Where the way back down stands over the messages in `v`: in their
    /// middle, 10 px over the bottom.
    pub(crate) fn jump_place(&self, v: Rect, missed: bool) -> Rect {
        let (w, h) = self.jump_size(missed);
        let x = v.x + (v.width as i32 - w as i32) / 2;
        Rect::new(x, v.y + v.height as i32 - 10 - h as i32, w, h)
    }

    /// The way back down's size: the named pill once something arrived below,
    /// the round arrow before, and a whole touch target for a finger.
    fn jump_size(&self, missed: bool) -> (u32, u32) {
        let touch = self.shell.coarse || self.geometry.w < 768;
        let named = jump_face().width(web!("message.unread")) + 42;
        match (missed, touch) {
            (true, false) => (named, 30),
            (true, true) => (named, 44),
            (false, false) => (34, 34),
            (false, true) => (44, 44),
        }
    }

    /// `r` is the arrow's place in this frame's control list, if it has one.
    pub(super) fn paint_latest(&self, s: &mut Surface, r: Option<Rect>) {
        let Some(r) = r else { return };
        let missed = self.live.as_ref().is_some_and(|l| l.reading.missed);
        let on = [self.focus.hovered, self.focus.focused].map(|c| c == Some(Control::Latest));
        self.paint_jump(s, r, Origin::Channel, missed, on.into());
    }
    /// The way back down at `r` (`.tr-jump`) over the messages of `origin`,
    /// `lit` under the pointer and `focused` by the keyboard.
    pub(crate) fn paint_jump(
        &self,
        s: &mut Surface,
        r: Rect,
        origin: Origin,
        missed: bool,
        (lit, focused): (bool, bool),
    ) {
        let round = r.height / 2;
        let tones = &self.appearance.tones;
        // One element in the document whatever it says, so naming it does
        // not bring it in again.
        let pose = s.play("jump-in", origin, &JUMP_IN);
        s.group(pose, r, |s| {
            s.shadow(r, round, 8, 24, tones.elev_drawer);
            let caret = |s: &mut Surface, x: i32, side: u32, ink: Color| {
                let y = r.y + (r.height - side).div_ceil(2) as i32;
                icon(s, "caret", x, y, side, ink)
            };
            if missed {
                s.rounded(r, round, if lit { tones.accent_hover } else { BRAND });
                let label = web!("message.unread");
                let line = jump_face().line(r.y, r.height);
                jump_face().draw(s, r.x + 14, line, label, ON_BRAND);
                caret(s, r.x + r.width as i32 - 21, 13, ON_BRAND);
            } else {
                s.rounded(r, round, if lit { OVER } else { tones.surface_pop });
                s.border(r, round, 1, LINE);
                let x = r.x + (r.width - 15).div_ceil(2) as i32;
                caret(s, x, 15, if lit { INK } else { BODY });
            }
            if focused {
                self.rail_focus_ring(s, r, round, 2, false);
            }
        });
    }

    /// The way back down: a glide to the end, where nothing is missed any
    /// more.
    pub(super) fn catch_up(&mut self) {
        self.glide_to(Goal::End);
        if let Some(l) = &mut self.live {
            l.reading.missed = false;
        }
        // The button leaves at the end, and the keyboard with it, as on web.
        if self.focus.focused == Some(Control::Latest) {
            self.focus.focused = None
        }
    }

    /// A press on the line above a reply goes to the message it answers.
    pub(super) fn follow_reply(&mut self, i: usize) -> bool {
        let Some((x, y)) = self.pointer else {
            return false;
        };
        self.answers_at(i, x, y) && self.open_answered(i)
    }
    /// Goes to the message that row `i` answers.
    pub(super) fn open_answered(&mut self, i: usize) -> bool {
        let row = &self.room().messages[i];
        let quote = row.wire().and_then(|m| m.reply_to.as_ref());
        let Some(id) = quote.map(|q| q.id.clone()) else {
            return false;
        };
        self.jump_to(self.active, id);
        true
    }

    /// Looks for a message older than the loaded history, one page at a time.
    pub(super) fn seek(&mut self, id: String) {
        let Some(l) = &mut self.live else { return };
        if !l.older {
            self.jump_failed(outside());
            return;
        }
        l.reading.jump = Some((id, JUMP_PAGES));
        self.ask_older(true);
    }

    /// A jump waiting for its channel's history or an older page.
    fn continue_jump(&mut self) {
        let Some((id, _)) = self.live.as_ref().and_then(|l| l.reading.jump.clone()) else {
            return;
        };
        if self.reveal(&id) {
            self.live.as_mut().unwrap().reading.jump = None;
            return;
        }
        let l = self.live.as_mut().unwrap();
        if l.reading.loading {
            return;
        }
        if l.older {
            self.ask_older(true);
        } else {
            l.reading.jump = None;
            self.jump_failed(outside());
        }
    }

    /// Glides to the block holding this message, which ends up in the
    /// middle, and washes it in the accent. False when the message is not
    /// loaded. A panel over the transcript closes first; one docked beside
    /// it stays, as on the web.
    pub(super) fn reveal(&mut self, id: &str) -> bool {
        let Some(i) = find(&self.room().messages, id) else {
            return false;
        };
        if self.panel.open && !self.panel.docked(self.geometry.w) {
            self.close_channel_panel();
        }
        let messages = &self.room().messages;
        let rows = block(messages, i);
        let head = messages[rows.start].remote.as_ref().unwrap().id.clone();
        self.glide_to(Goal::Message(id.to_owned(), i));
        let still = self.images.reduce;
        if let Some(l) = &mut self.live {
            l.reading.flash = (!still).then_some(Flash {
                id: head,
                rows,
                since: Cell::default(),
            });
        }
        self.shell.found = None;
        self.reach_end();
        self.refresh();
        true
    }

    /// Rows move when pages land or messages go. The wash stays on its block.
    fn follow_flash(&mut self) {
        let Some(l) = &mut self.live else { return };
        let Some(f) = &mut l.reading.flash else {
            return;
        };
        let messages = &self.rooms[self.active].messages;
        match find(messages, &f.id) {
            Some(i) => f.rows = block(messages, i),
            None => l.reading.flash = None,
        }
    }

    /// The rows of the block a jump goes to and their wash: `--accent-soft`,
    /// the accent at 14 % (12 % on light themes). Painting asks once a frame.
    pub(super) fn wash(&self, s: &mut Surface) -> Option<(std::ops::Range<usize>, Color)> {
        let f = self.live.as_ref()?.reading.flash.as_ref()?;
        let since = f.since.get().or(s.now())?;
        f.since.set(Some(since));
        let level = s.play_from(since, &FLASH);
        let c = self.appearance.colors[7];
        let soft = if self.appearance.light() { 31. } else { 36. };
        let alpha = (soft * level).round() as u8;
        (alpha > 0).then(|| (f.rows.clone(), Color::rgba(c.r, c.g, c.b, alpha)))
    }
    /// The message whose block the wash is on, if row `i` is in it.
    #[cfg(test)]
    pub(super) fn flash(&self, i: usize) -> Option<&str> {
        let f = self.live.as_ref()?.reading.flash.as_ref()?;
        f.rows.contains(&i).then_some(f.id.as_str())
    }

    pub(super) fn tick_reading(&mut self, now: u64) {
        self.reach_end();
        if let Some(l) = &mut self.live
            && let Some(since) = l.reading.flash.as_ref().and_then(|f| f.since.get())
            && now >= since + u64::from(FLASH.ms)
        {
            l.reading.flash = None;
        }
    }

    /// The web's `useOlderHistory`: asks on entering the top margin, and again
    /// after a page lands while the top is still near.
    fn check_older(&mut self, scrolled: bool) {
        if self.no_text() || self.geometry.viewport.height == 0 {
            return;
        }
        let near = self.room().timeline.offset() <= OLDER_MARGIN;
        let Some(l) = &mut self.live else { return };
        let r = &mut l.reading;
        if scrolled && near && !r.near {
            r.asked = None;
        }
        r.near = near;
        if near {
            self.ask_older(false);
        }
    }

    /// Asks for the page before the oldest loaded message. The button and
    /// jumps ask explicitly, which may retry from the same oldest message.
    pub(super) fn ask_older(&mut self, explicit: bool) -> bool {
        let Some(l) = &mut self.live else {
            return false;
        };
        let oldest = self.rooms[self.active]
            .messages
            .first()
            .and_then(|row| row.remote.as_ref())
            .map(|m| m.id.as_str());
        let r = &mut l.reading;
        if !l.older
            || r.loading
            || self.action.is_some()
            || !explicit && r.asked.as_ref().is_some_and(|a| a.as_deref() == oldest)
        {
            return false;
        }
        r.asked = Some(oldest.map(str::to_owned));
        r.loading = true;
        r.token = r.token.wrapping_add(1) | PAGE_TOKEN;
        self.action = Some(Action::Lookup(self.active, r.token, None));
        true
    }

    pub(super) fn older_token(&self, i: usize, token: u64) -> bool {
        i == self.active
            && self
                .live
                .as_ref()
                .is_some_and(|l| l.reading.loading && l.reading.token == token)
    }

    /// The page landed or failed. Its rows came in the snapshot before this.
    pub(super) fn older_result(&mut self, result: ResultView) {
        let l = self.live.as_mut().unwrap();
        l.reading.loading = false;
        if let Some((id, left)) = l.reading.jump.take()
            && !self.reveal(&id)
        {
            match result {
                ResultView::Done if left > 1 => {
                    let l = self.live.as_mut().unwrap();
                    l.reading.jump = Some((id, left - 1));
                    if !l.older {
                        l.reading.jump = None;
                        self.jump_failed(outside());
                    } else {
                        self.ask_older(true);
                    }
                }
                ResultView::Done => self.jump_failed(tr!(
                    "Wczytano 5 stron. Wybierz wpis ponownie.",
                    "5 pages loaded. Select the post again.",
                    "5 Seiten geladen. Beitrag erneut wählen."
                )),
                ResultView::Error(message) => self.jump_failed(language::worker_message(message)),
                _ => self.jump_failed(outside()),
            }
        }
        self.check_older(false);
    }

    #[cfg(test)]
    fn loading_older(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.reading.loading)
    }
    #[cfg(test)]
    pub(crate) fn missed(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.reading.missed)
    }
}

#[cfg(test)]
mod tests;
